//! 每日任务执行器。
//!
//! 执行顺序：登录检查 → 每日任务状态查询 → 观看 → 分享 → 投币。
//! 每一步之间插入可配置的随机延迟；单账号内部串行，多账号之间由全局信号量限流。

mod coin;
mod medal;

pub use crate::bilibili::vip::privileges_to_claim;
pub use coin::{batch_sizes, coins_to_send};
pub use medal::{
    filter_medals, like_batches, lit_count, medals_needing_intimacy, medals_to_light,
    parse_uid_filter,
};

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use rand::Rng;
use serde::Serialize;
use tokio::sync::Semaphore;

use crate::bilibili::live::danmaku_skip_reason;
use crate::bilibili::model::LiveMedalItem;
use crate::bilibili::tasks::{WatchStep, DEFAULT_WATCH_AID};
use crate::bilibili::{BiliClient, CookieJar};
use crate::config::TaskSwitches;
use crate::crypto::CryptoKey;
use crate::error::{AppError, AppResult};
use crate::scheduler::{EventBus, EventKind, LogEvent};
use crate::store::{account, logs, Account, AccountStatus, LogLevel, RunTrigger, Store};

/// 一次运行所用的参数（设置页保存后的快照）。
#[derive(Debug, Clone)]
pub struct RunConfig {
    pub delay_min_ms: u64,
    pub delay_max_ms: u64,
    /// 配置时区（IANA 名称），用于按本地日界判断「今日已完成」。
    pub timezone: String,
    pub watch_duration_secs: u32,
    pub watch_step_secs: u32,
    pub watch_max_steps: u32,
    pub share_aid: u64,
    pub coin_keep_count: u32,
    /// 批量取关的目标 mid 列表（逗号分隔，仅 ENABLE_UNFOLLOW 打开且手动运行时生效）
    pub unfollow_uids: String,
    /// 是否给每个粉丝牌对应的直播间发弹幕
    pub danmaku_enabled: bool,
    /// 弹幕文本
    pub danmaku_text: String,
    /// 每个直播间发送弹幕条数（1..=10）
    pub danmaku_count: u32,
    /// 是否给每个粉丝牌对应的直播间点赞
    pub live_like_enabled: bool,
    /// 每个直播间点赞总次数（1..=1000）
    pub live_like_count: u32,
    /// 主播 UID 白名单（逗号分隔；非空时仅处理白名单内主播）
    pub medal_whitelist_uids: String,
    /// 主播 UID 黑名单（逗号分隔；白名单为空时跳过）
    pub medal_blacklist_uids: String,
    /// 跳过达到该等级及以上的粉丝牌（0 = 不限制）
    pub medal_skip_level: u32,
    /// 每个直播间请求之间的额外等待（毫秒）
    pub room_interval_ms: u64,
    /// 充电对象 UP 主 mid（0 = 不执行）
    pub charge_up_mid: u64,
    /// 每次充电的贝壳数
    pub charge_bp_num: u32,
    pub tasks: TaskSwitches,
}

impl RunConfig {
    fn sample_delay_ms(&self) -> u64 {
        if self.delay_max_ms <= self.delay_min_ms {
            self.delay_min_ms
        } else {
            rand::thread_rng().gen_range(self.delay_min_ms..=self.delay_max_ms)
        }
    }
}

/// 任务类型，同时作为 `task_logs.task_type`。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TaskKind {
    LoginCheck,
    Watch,
    Share,
    Coin,
    LiveMedal,
    VipSign,
    MangaSign,
    VipPrivilege,
    Silver2Coin,
    Unfollow,
    Charge,
}

impl TaskKind {
    pub fn as_str(self) -> &'static str {
        match self {
            TaskKind::LoginCheck => "login_check",
            TaskKind::Watch => "watch",
            TaskKind::Share => "share",
            TaskKind::Coin => "coin",
            TaskKind::LiveMedal => "live_medal",
            TaskKind::VipSign => "vip_sign",
            TaskKind::MangaSign => "manga_sign",
            TaskKind::VipPrivilege => "vip_privilege",
            TaskKind::Silver2Coin => "silver2coin",
            TaskKind::Unfollow => "unfollow",
            TaskKind::Charge => "charge",
        }
    }
}

/// 单次运行的范围：整轮全部任务，或只跑某个任务页对应的任务组。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RunScope {
    All,
    Daily,
    LiveMedal,
    VipSign,
    VipPrivilege,
    Manga,
    Silver2Coin,
    Unfollow,
    Charge,
}

impl RunScope {
    /// 解析 WebUI 任务卡 id；未知 id 返回 None。
    pub fn parse(raw: &str) -> Option<Self> {
        match raw {
            "all" => Some(Self::All),
            "daily" => Some(Self::Daily),
            "live_medal" => Some(Self::LiveMedal),
            "vip_sign" => Some(Self::VipSign),
            "vip_privilege" => Some(Self::VipPrivilege),
            "manga" => Some(Self::Manga),
            "silver2coin" => Some(Self::Silver2Coin),
            "unfollow" => Some(Self::Unfollow),
            "charge" => Some(Self::Charge),
            _ => None,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::All => "all",
            Self::Daily => "daily",
            Self::LiveMedal => "live_medal",
            Self::VipSign => "vip_sign",
            Self::VipPrivilege => "vip_privilege",
            Self::Manga => "manga",
            Self::Silver2Coin => "silver2coin",
            Self::Unfollow => "unfollow",
            Self::Charge => "charge",
        }
    }

    pub fn includes(self, kind: TaskKind) -> bool {
        match self {
            Self::All => true,
            Self::Daily => matches!(
                kind,
                TaskKind::LoginCheck | TaskKind::Watch | TaskKind::Share | TaskKind::Coin
            ),
            Self::LiveMedal => kind == TaskKind::LiveMedal,
            Self::VipSign => kind == TaskKind::VipSign,
            Self::VipPrivilege => kind == TaskKind::VipPrivilege,
            Self::Manga => kind == TaskKind::MangaSign,
            Self::Silver2Coin => kind == TaskKind::Silver2Coin,
            Self::Unfollow => kind == TaskKind::Unfollow,
            Self::Charge => kind == TaskKind::Charge,
        }
    }
}

/// 单步结果。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum StepOutcome {
    Success,
    Skipped,
    Failed,
}

/// 一次运行的汇总。
#[derive(Debug, Clone, Serialize)]
pub struct RunSummary {
    pub account_id: i64,
    pub account_name: String,
    pub status: AccountStatus,
    pub results: Vec<(String, StepOutcome)>,
    pub message: String,
}

impl RunSummary {
    pub fn succeeded(&self) -> usize {
        self.results
            .iter()
            .filter(|(_, o)| *o == StepOutcome::Success)
            .count()
    }

    pub fn failed(&self) -> usize {
        self.results
            .iter()
            .filter(|(_, o)| *o == StepOutcome::Failed)
            .count()
    }

    pub fn outcome(&self, task: &str) -> Option<StepOutcome> {
        self.results
            .iter()
            .find(|(name, _)| name == task)
            .map(|(_, outcome)| *outcome)
    }
}

/// 共享的任务执行上下文。
#[derive(Clone)]
pub struct TaskRunner {
    pub store: Arc<Store>,
    pub client: BiliClient,
    pub crypto: Arc<CryptoKey>,
    pub bus: EventBus,
    semaphore: Arc<Semaphore>,
}

impl TaskRunner {
    pub fn new(
        store: Arc<Store>,
        client: BiliClient,
        crypto: Arc<CryptoKey>,
        bus: EventBus,
        max_concurrency: usize,
    ) -> Self {
        Self {
            store,
            client,
            crypto,
            bus,
            semaphore: Arc::new(Semaphore::new(max_concurrency.max(1))),
        }
    }

    /// 获取全局并发许可（多账号之间限流）。
    pub async fn acquire(&self) -> AppResult<tokio::sync::OwnedSemaphorePermit> {
        self.semaphore
            .clone()
            .acquire_owned()
            .await
            .map_err(|_| AppError::Storage("并发控制已关闭".into()))
    }

    async fn sleep_step(&self, cfg: &RunConfig, cancelled: &AtomicBool) {
        let mut left = cfg.sample_delay_ms();
        while left > 0 {
            if cancelled.load(Ordering::Relaxed) {
                return;
            }
            let slice = left.min(200);
            tokio::time::sleep(Duration::from_millis(slice)).await;
            left -= slice;
        }
    }

    /// 跑一个账号的全部任务。调用方负责先调用 [`TaskRunner::acquire`]。
    pub async fn run_account(
        &self,
        account_id: i64,
        cfg: &RunConfig,
        trigger: RunTrigger,
        cancelled: &AtomicBool,
    ) -> AppResult<RunSummary> {
        self.run_account_scoped(account_id, cfg, trigger, cancelled, RunScope::All)
            .await
    }

    /// 按任务范围运行：整轮或只跑某一个任务页对应的任务。
    pub async fn run_account_scoped(
        &self,
        account_id: i64,
        cfg: &RunConfig,
        trigger: RunTrigger,
        cancelled: &AtomicBool,
        scope: RunScope,
    ) -> AppResult<RunSummary> {
        let secrets = account::load_secrets(&self.store, &self.crypto, account_id)?;
        let Account { id, name, .. } = secrets.account.clone();
        let cookie = secrets.cookie;
        let run_id = logs::start_run(&self.store, id, trigger)?;
        self.log(id, "run", LogLevel::Info, "开始运行");
        let _ = self
            .bus
            .publish(EventKind::RunStarted, format!("{name} 开始运行"));

        let mut results: Vec<(TaskKind, StepOutcome)> = Vec::new();
        let mut fatal = None;
        // 当日已成功完成的任务：再次运行时直接跳过，不再发业务请求。
        // 读取失败只告警，不影响本次运行（仍走上游「先查后做」）。
        let done_today = match crate::config::parse_tz(&cfg.timezone)
            .and_then(|tz| logs::local_day_bounds(tz, chrono::Utc::now()))
            .and_then(|(day_start, day_end)| {
                logs::completed_today(&self.store, id, day_start, day_end)
            }) {
            Ok(list) => list,
            Err(err) => {
                tracing::warn!(error = %err, "读取今日已完成任务失败，将不使用本地跳过");
                Vec::new()
            }
        };
        let done = |kind: TaskKind| done_today.iter().any(|t| t == kind.as_str());

        if cancelled.load(Ordering::Relaxed) {
            return Ok(self.finish(
                id,
                run_id,
                &name,
                results,
                Some(AppError::Conflict("已取消".into())),
            ));
        }

        // 1) 登录检查，同时拿到硬币余额
        let mut balance = 0.0_f64;
        match self.client.require_login(&cookie).await {
            Ok(nav) => {
                balance = nav.money;
                // 顺带刷新头像：回填失败或用户换过头像时，下次运行登录检查会补齐
                if !nav.face.trim().is_empty() {
                    if let Err(err) = account::set_face(&self.store, id, &nav.face) {
                        tracing::warn!(account_id = id, %err, "更新账号头像失败");
                    }
                }
                // 单任务运行只把登录检查当认证前置，不计入该任务的执行结果
                let record_login = scope.includes(TaskKind::LoginCheck);
                if record_login && cfg.tasks.login_check {
                    self.log(
                        id,
                        TaskKind::LoginCheck.as_str(),
                        LogLevel::Success,
                        format!(
                            "登录有效：Lv{}，硬币 {:.0}",
                            nav.level_info.current_level, nav.money
                        ),
                    );
                }
                if record_login {
                    results.push((TaskKind::LoginCheck, StepOutcome::Success));
                }
            }
            Err(err) => {
                self.log(
                    id,
                    TaskKind::LoginCheck.as_str(),
                    LogLevel::Failed,
                    format!("登录检查失败：{err}"),
                );
                results.push((TaskKind::LoginCheck, StepOutcome::Failed));
                fatal = Some(err);
            }
        }

        // 2) 每日任务状态（先查后做的依据）
        let mut reward_watch = false;
        let mut reward_share = false;
        let mut reward_coins = 0_i64;
        let need_reward =
            (scope.includes(TaskKind::Watch) && cfg.tasks.watch && !done(TaskKind::Watch))
                || (scope.includes(TaskKind::Share) && cfg.tasks.share && !done(TaskKind::Share))
                || (scope.includes(TaskKind::Coin) && cfg.tasks.coin && !done(TaskKind::Coin));
        if fatal.is_none() && need_reward {
            match self.client.reward_status(&cookie).await {
                Ok(status) => {
                    reward_watch = status.watch;
                    reward_share = status.share;
                    reward_coins = status.coins;
                    self.log(
                        id,
                        "reward",
                        LogLevel::Info,
                        format!(
                            "每日任务状态：观看 {}，分享 {}，投币经验 {}",
                            done_label(status.watch),
                            done_label(status.share),
                            status.coins
                        ),
                    );
                }
                Err(err) => {
                    self.log(
                        id,
                        "reward",
                        LogLevel::Failed,
                        format!("查询每日任务状态失败：{err}"),
                    );
                    if matches!(err, AppError::Relogin(_)) {
                        fatal = Some(err);
                    }
                }
            }
        }

        // 3) 观看
        if fatal.is_none() && scope.includes(TaskKind::Watch) && cfg.tasks.watch {
            if done(TaskKind::Watch) {
                self.log(
                    id,
                    TaskKind::Watch.as_str(),
                    LogLevel::Skipped,
                    "今日已完成（本地记录），跳过",
                );
                results.push((TaskKind::Watch, StepOutcome::Skipped));
            } else if reward_watch {
                self.log(
                    id,
                    TaskKind::Watch.as_str(),
                    LogLevel::Skipped,
                    "今日观看任务已完成，跳过",
                );
                results.push((TaskKind::Watch, StepOutcome::Skipped));
            } else {
                self.sleep_step(cfg, cancelled).await;
                match self.watch(&cookie, cfg).await {
                    Ok(steps) => {
                        self.log(
                            id,
                            TaskKind::Watch.as_str(),
                            LogLevel::Success,
                            format!("已上报观看 {steps} 次"),
                        );
                        results.push((TaskKind::Watch, StepOutcome::Success));
                    }
                    Err(err) => {
                        self.log(
                            id,
                            TaskKind::Watch.as_str(),
                            LogLevel::Failed,
                            format!("观看失败：{err}"),
                        );
                        results.push((TaskKind::Watch, StepOutcome::Failed));
                    }
                }
            }
        }

        // 4) 分享
        if fatal.is_none() && scope.includes(TaskKind::Share) && cfg.tasks.share {
            if done(TaskKind::Share) {
                self.log(
                    id,
                    TaskKind::Share.as_str(),
                    LogLevel::Skipped,
                    "今日已完成（本地记录），跳过",
                );
                results.push((TaskKind::Share, StepOutcome::Skipped));
            } else if reward_share {
                self.log(
                    id,
                    TaskKind::Share.as_str(),
                    LogLevel::Skipped,
                    "今日分享任务已完成，跳过",
                );
                results.push((TaskKind::Share, StepOutcome::Skipped));
            } else {
                self.sleep_step(cfg, cancelled).await;
                match self.client.share_video(&cookie, cfg.share_aid).await {
                    Ok(_) => {
                        self.log(
                            id,
                            TaskKind::Share.as_str(),
                            LogLevel::Success,
                            format!("已分享 av{}", cfg.share_aid),
                        );
                        results.push((TaskKind::Share, StepOutcome::Success));
                    }
                    Err(err) => {
                        self.log(
                            id,
                            TaskKind::Share.as_str(),
                            LogLevel::Failed,
                            format!("分享失败：{err}"),
                        );
                        results.push((TaskKind::Share, StepOutcome::Failed));
                    }
                }
            }
        }

        // 5) 投币
        if fatal.is_none() && scope.includes(TaskKind::Coin) && cfg.tasks.coin {
            if done(TaskKind::Coin) {
                self.log(
                    id,
                    TaskKind::Coin.as_str(),
                    LogLevel::Skipped,
                    "今日已完成（本地记录），跳过",
                );
                results.push((TaskKind::Coin, StepOutcome::Skipped));
            } else {
                self.sleep_step(cfg, cancelled).await;
                match self.coin(id, &cookie, cfg, balance, reward_coins).await {
                    Ok(outcome) => results.push((TaskKind::Coin, outcome)),
                    Err(err) => {
                        self.log(
                            id,
                            TaskKind::Coin.as_str(),
                            LogLevel::Failed,
                            format!("投币失败：{err}"),
                        );
                        results.push((TaskKind::Coin, StepOutcome::Failed));
                    }
                }
            }
        }

        // 6) 直播粉丝牌：点亮 / 弹幕 / 点赞（直播间来自账号已有粉丝牌）
        if fatal.is_none() && scope.includes(TaskKind::LiveMedal) && cfg.tasks.live_medal {
            if done(TaskKind::LiveMedal) {
                self.log(
                    id,
                    TaskKind::LiveMedal.as_str(),
                    LogLevel::Skipped,
                    "今日已完成（本地记录），跳过",
                );
                results.push((TaskKind::LiveMedal, StepOutcome::Skipped));
            } else {
                self.sleep_step(cfg, cancelled).await;
                match self.live_medal(id, &cookie, cfg).await {
                    Ok(outcome) => results.push((TaskKind::LiveMedal, outcome)),
                    Err(err) => {
                        self.log(
                            id,
                            TaskKind::LiveMedal.as_str(),
                            LogLevel::Failed,
                            format!("点亮粉丝勋章失败：{err}"),
                        );
                        results.push((TaskKind::LiveMedal, StepOutcome::Failed));
                    }
                }
            }
        }

        // 7) 大会员：大积分签到
        if fatal.is_none() && scope.includes(TaskKind::VipSign) && cfg.tasks.vip_sign {
            if done(TaskKind::VipSign) {
                self.log(
                    id,
                    TaskKind::VipSign.as_str(),
                    LogLevel::Skipped,
                    "今日已完成（本地记录），跳过",
                );
                results.push((TaskKind::VipSign, StepOutcome::Skipped));
            } else {
                self.sleep_step(cfg, cancelled).await;
                match self.vip_sign(id, &cookie).await {
                    Ok(outcome) => results.push((TaskKind::VipSign, outcome)),
                    Err(err) => {
                        self.log(
                            id,
                            TaskKind::VipSign.as_str(),
                            LogLevel::Failed,
                            format!("大会员签到失败：{err}"),
                        );
                        results.push((TaskKind::VipSign, StepOutcome::Failed));
                    }
                }
            }
        }

        // 8) 哔哩哔哩漫画：每日签到
        if fatal.is_none() && scope.includes(TaskKind::MangaSign) && cfg.tasks.manga_sign {
            if done(TaskKind::MangaSign) {
                self.log(
                    id,
                    TaskKind::MangaSign.as_str(),
                    LogLevel::Skipped,
                    "今日已完成（本地记录），跳过",
                );
                results.push((TaskKind::MangaSign, StepOutcome::Skipped));
            } else {
                self.sleep_step(cfg, cancelled).await;
                match self.manga_sign(id, &cookie).await {
                    Ok(outcome) => results.push((TaskKind::MangaSign, outcome)),
                    Err(err) => {
                        self.log(
                            id,
                            TaskKind::MangaSign.as_str(),
                            LogLevel::Failed,
                            format!("漫画签到失败：{err}"),
                        );
                        results.push((TaskKind::MangaSign, StepOutcome::Failed));
                    }
                }
            }
        }

        // 9) 大会员：领取月度权益（B币券、漫画福利券等）
        if fatal.is_none() && scope.includes(TaskKind::VipPrivilege) && cfg.tasks.vip_privilege {
            if done(TaskKind::VipPrivilege) {
                self.log(
                    id,
                    TaskKind::VipPrivilege.as_str(),
                    LogLevel::Skipped,
                    "今日已完成（本地记录），跳过",
                );
                results.push((TaskKind::VipPrivilege, StepOutcome::Skipped));
            } else {
                self.sleep_step(cfg, cancelled).await;
                match self.vip_privilege(id, &cookie, cfg).await {
                    Ok(outcome) => results.push((TaskKind::VipPrivilege, outcome)),
                    Err(err) => {
                        self.log(
                            id,
                            TaskKind::VipPrivilege.as_str(),
                            LogLevel::Failed,
                            format!("领取大会员权益失败：{err}"),
                        );
                        results.push((TaskKind::VipPrivilege, StepOutcome::Failed));
                    }
                }
            }
        }

        // 10) 银瓜子换硬币（默认关闭，且必须先查到余额）
        if fatal.is_none() && scope.includes(TaskKind::Silver2Coin) && cfg.tasks.silver2coin {
            if done(TaskKind::Silver2Coin) {
                self.log(
                    id,
                    TaskKind::Silver2Coin.as_str(),
                    LogLevel::Skipped,
                    "今日已完成（本地记录），跳过",
                );
                results.push((TaskKind::Silver2Coin, StepOutcome::Skipped));
            } else {
                self.sleep_step(cfg, cancelled).await;
                match self.silver2coin(id, &cookie).await {
                    Ok(outcome) => results.push((TaskKind::Silver2Coin, outcome)),
                    Err(err) => {
                        self.log(
                            id,
                            TaskKind::Silver2Coin.as_str(),
                            LogLevel::Failed,
                            format!("银瓜子换硬币失败：{err}"),
                        );
                        results.push((TaskKind::Silver2Coin, StepOutcome::Failed));
                    }
                }
            }
        }

        // 11) 批量取关：只在手动运行时执行，且只动配置里显式列出的 mid
        if fatal.is_none() && scope.includes(TaskKind::Unfollow) && cfg.tasks.unfollow {
            if trigger == RunTrigger::Manual {
                self.sleep_step(cfg, cancelled).await;
                match self.unfollow(id, &cookie, cfg).await {
                    Ok(outcome) => results.push((TaskKind::Unfollow, outcome)),
                    Err(err) => {
                        self.log(
                            id,
                            TaskKind::Unfollow.as_str(),
                            LogLevel::Failed,
                            format!("批量取关失败：{err}"),
                        );
                        results.push((TaskKind::Unfollow, StepOutcome::Failed));
                    }
                }
            } else {
                self.log(
                    id,
                    TaskKind::Unfollow.as_str(),
                    LogLevel::Skipped,
                    "批量取关只在手动运行时执行，定时任务跳过",
                );
                results.push((TaskKind::Unfollow, StepOutcome::Skipped));
            }
        }

        // 12) B 币券充电（默认关；没有可用券就跳过）
        if fatal.is_none() && scope.includes(TaskKind::Charge) && cfg.tasks.charge {
            if done(TaskKind::Charge) {
                self.log(
                    id,
                    TaskKind::Charge.as_str(),
                    LogLevel::Skipped,
                    "今日已完成（本地记录），跳过",
                );
                results.push((TaskKind::Charge, StepOutcome::Skipped));
            } else {
                self.sleep_step(cfg, cancelled).await;
                match self.charge(id, &cookie, cfg).await {
                    Ok(outcome) => results.push((TaskKind::Charge, outcome)),
                    Err(err) => {
                        self.log(
                            id,
                            TaskKind::Charge.as_str(),
                            LogLevel::Failed,
                            format!("充电失败：{err}"),
                        );
                        results.push((TaskKind::Charge, StepOutcome::Failed));
                    }
                }
            }
        }

        Ok(self.finish(id, run_id, &name, results, fatal))
    }

    fn finish(
        &self,
        id: i64,
        run_id: i64,
        name: &str,
        results: Vec<(TaskKind, StepOutcome)>,
        fatal: Option<AppError>,
    ) -> RunSummary {
        let failed = results
            .iter()
            .filter(|(_, o)| *o == StepOutcome::Failed)
            .count();
        let succeeded = results
            .iter()
            .filter(|(_, o)| *o == StepOutcome::Success)
            .count();
        let cancelled = matches!(fatal, Some(AppError::Conflict(_)));
        let status = if matches!(fatal, Some(AppError::Relogin(_))) {
            AccountStatus::Relogin
        } else if cancelled {
            AccountStatus::Failed
        } else if failed == 0 {
            AccountStatus::Success
        } else if succeeded > 0 {
            AccountStatus::Partial
        } else {
            AccountStatus::Failed
        };
        let message = if cancelled {
            "运行已取消".to_string()
        } else {
            match &fatal {
                Some(err) => format!("失败：{err}"),
                None if failed == 0 => format!("{succeeded} 项任务完成"),
                None => format!("完成 {succeeded} 项，失败 {failed} 项"),
            }
        };

        self.log(id, "run", LogLevel::Info, format!("运行结束：{message}"));
        if let Err(err) = logs::finish_run(&self.store, run_id, status.as_str(), &message) {
            tracing::warn!(error = %err, "写入运行记录失败");
        }
        if let Err(err) = account::record_run(&self.store, id, status, &message) {
            tracing::warn!(error = %err, "更新账号状态失败");
        }
        let _ = self
            .bus
            .publish(EventKind::RunFinished, format!("{name}：{message}"));

        RunSummary {
            account_id: id,
            account_name: name.to_string(),
            status,
            results: results
                .into_iter()
                .map(|(k, o)| (k.as_str().to_string(), o))
                .collect(),
            message,
        }
    }

    async fn watch(&self, cookie: &CookieJar, cfg: &RunConfig) -> AppResult<u32> {
        let step_secs = cfg.watch_step_secs.max(1);
        let steps = cfg
            .watch_max_steps
            .min(cfg.watch_duration_secs.div_ceil(step_secs))
            .max(1);
        for idx in 0..steps {
            let step = WatchStep::new(idx, step_secs, cfg.watch_duration_secs);
            self.client
                .send_heartbeat(cookie, DEFAULT_WATCH_AID, step)
                .await?;
            if idx + 1 < steps {
                let base = u64::from(step_secs) * 1_000;
                let jitter = rand::thread_rng().gen_range(base / 2..=base + base / 5);
                tokio::time::sleep(Duration::from_millis(jitter)).await;
            }
        }
        Ok(steps)
    }

    async fn coin(
        &self,
        account_id: i64,
        cookie: &CookieJar,
        cfg: &RunConfig,
        balance: f64,
        reward_coins: i64,
    ) -> AppResult<StepOutcome> {
        if reward_coins >= coin::DAILY_COIN_EXP_CAP {
            self.log(
                account_id,
                TaskKind::Coin.as_str(),
                LogLevel::Skipped,
                "每日任务显示投币经验已满，跳过",
            );
            return Ok(StepOutcome::Skipped);
        }
        // 先查今日投币经验，再决定投几枚
        let today = self.client.coin_today_exp(cookie).await?;
        let needed = coins_to_send(today.exp, balance, cfg.coin_keep_count);
        self.log(
            account_id,
            TaskKind::Coin.as_str(),
            LogLevel::Info,
            format!(
                "今日投币经验 {}，余额 {:.0}，计划投 {} 枚",
                today.exp, balance, needed
            ),
        );
        if needed == 0 {
            self.log(
                account_id,
                TaskKind::Coin.as_str(),
                LogLevel::Skipped,
                "无需投币（已拿满经验或余额不足）",
            );
            return Ok(StepOutcome::Skipped);
        }

        let mut sent = 0u8;
        for batch in batch_sizes(needed) {
            match self
                .client
                .add_coin(cookie, DEFAULT_WATCH_AID, batch, true)
                .await
            {
                Ok(result) => {
                    sent += batch;
                    self.log(
                        account_id,
                        TaskKind::Coin.as_str(),
                        LogLevel::Info,
                        format!("已投 {batch} 枚（同时点赞：{}）", result.like),
                    );
                }
                Err(err) if is_already_done(&err) => {
                    self.log(
                        account_id,
                        TaskKind::Coin.as_str(),
                        LogLevel::Skipped,
                        "该视频今日不可再投币，按已完成处理",
                    );
                    return Ok(StepOutcome::Skipped);
                }
                Err(err) => return Err(err),
            }
            let backoff = rand::thread_rng().gen_range(800..=2_000);
            tokio::time::sleep(Duration::from_millis(backoff)).await;
        }
        self.log(
            account_id,
            TaskKind::Coin.as_str(),
            LogLevel::Success,
            format!("共投 {sent} 枚硬币"),
        );
        Ok(StepOutcome::Success)
    }

    /// 直播粉丝牌：点亮未点亮的牌子，并按牌子对应的直播间发弹幕 / 点赞。
    ///
    /// 三个动作共用同一份粉丝牌列表——要操作的直播间就是账号已有的牌子，
    /// 不需要另外配置房间号。单个直播间的拒绝（被禁言、被拉黑、房间隐藏/未开播、
    /// 上游未知码）只跳过该房间，不记失败、不中断整批。
    async fn live_medal(
        &self,
        account_id: i64,
        cookie: &CookieJar,
        cfg: &RunConfig,
    ) -> AppResult<StepOutcome> {
        let medals = self.client.all_medals(cookie).await?;
        if medals.is_empty() {
            self.log(
                account_id,
                TaskKind::LiveMedal.as_str(),
                LogLevel::Skipped,
                "没有可用粉丝勋章",
            );
            return Ok(StepOutcome::Skipped);
        }

        let whitelist = parse_uid_filter(&cfg.medal_whitelist_uids)?;
        let blacklist = parse_uid_filter(&cfg.medal_blacklist_uids)?;
        let selected = filter_medals(&medals, &whitelist, &blacklist, cfg.medal_skip_level);
        let skipped_by_rule = medals.len().saturating_sub(selected.len());

        if selected.is_empty() {
            self.log(
                account_id,
                TaskKind::LiveMedal.as_str(),
                LogLevel::Skipped,
                format!(
                    "粉丝勋章共 {} 个，按黑白名单 / 等级规则全部跳过",
                    medals.len()
                ),
            );
            return Ok(StepOutcome::Skipped);
        }

        let lit = lit_count(&selected);
        let targets = medals_to_light(&selected);
        let intimacy = medals_needing_intimacy(&selected);
        self.log(
            account_id,
            TaskKind::LiveMedal.as_str(),
            LogLevel::Info,
            format!(
                "粉丝勋章共 {} 个，命中 {} 个（规则跳过 {} 个），已点亮 {} 个，待点亮 {} 个",
                medals.len(),
                selected.len(),
                skipped_by_rule,
                lit,
                targets.len()
            ),
        );

        // ---- 1) 点亮未点亮的牌子 ----
        let mut lit_ok = 0usize;
        for (idx, medal_id) in targets.iter().enumerate() {
            match self.client.wear_medal(cookie, *medal_id).await {
                Ok(()) => {
                    lit_ok += 1;
                    let name = medals
                        .iter()
                        .find(|m| m.medal_id == *medal_id)
                        .map(|m| m.medal_name.clone())
                        .unwrap_or_default();
                    self.log(
                        account_id,
                        TaskKind::LiveMedal.as_str(),
                        LogLevel::Info,
                        format!("已点亮粉丝勋章「{name}」（medal_id={medal_id}）"),
                    );
                }
                Err(err) => {
                    self.log(
                        account_id,
                        TaskKind::LiveMedal.as_str(),
                        LogLevel::Failed,
                        format!("点亮 medal_id={medal_id} 失败：{err}"),
                    );
                    return Err(err);
                }
            }
            if idx + 1 < targets.len() {
                let backoff = cfg.sample_delay_ms();
                tokio::time::sleep(Duration::from_millis(backoff)).await;
            }
        }

        // ---- 2) 按牌子对应的直播间发弹幕 / 点赞 ----
        let (danmaku_ok, danmaku_skip) = if cfg.danmaku_enabled {
            if intimacy.is_empty() {
                self.log(
                    account_id,
                    TaskKind::LiveMedal.as_str(),
                    LogLevel::Skipped,
                    "所选粉丝牌今日亲密度已满，跳过弹幕",
                );
                (0, 0)
            } else {
                self.medal_rooms_danmaku(account_id, cookie, cfg, &intimacy)
                    .await
            }
        } else {
            (0, 0)
        };
        let (like_ok, like_skip) = if cfg.live_like_enabled {
            if intimacy.is_empty() {
                self.log(
                    account_id,
                    TaskKind::LiveMedal.as_str(),
                    LogLevel::Skipped,
                    "所选粉丝牌今日亲密度已满，跳过点赞",
                );
                (0, 0)
            } else {
                self.medal_rooms_like(account_id, cookie, cfg, &intimacy)
                    .await
            }
        } else {
            (0, 0)
        };

        // ---- 3) 汇总 ----
        let mut parts = Vec::new();
        if !targets.is_empty() && lit_ok > 0 {
            parts.push(format!("点亮 {lit_ok} 个"));
        }
        if cfg.danmaku_enabled {
            parts.push(format!(
                "弹幕 {danmaku_ok} 个直播间，跳过 {danmaku_skip} 个"
            ));
        }
        if cfg.live_like_enabled {
            parts.push(format!("点赞 {like_ok} 个直播间，跳过 {like_skip} 个"));
        }

        let nothing_done = lit_ok == 0 && danmaku_ok == 0 && like_ok == 0;
        if parts.is_empty() || nothing_done {
            self.log(
                account_id,
                TaskKind::LiveMedal.as_str(),
                LogLevel::Skipped,
                if parts.is_empty() {
                    "所有粉丝勋章已点亮，且未开启弹幕 / 点赞，跳过".to_string()
                } else {
                    format!("没有实际执行成功：{}", parts.join("；"))
                },
            );
            return Ok(StepOutcome::Skipped);
        }

        self.log(
            account_id,
            TaskKind::LiveMedal.as_str(),
            LogLevel::Success,
            format!("粉丝牌任务完成：{}", parts.join("；")),
        );
        Ok(StepOutcome::Success)
    }

    /// 从粉丝牌里取出**去重后**的直播间列表（roomid = 0 的牌子没有可用直播间）。
    fn medal_rooms(medals: &[LiveMedalItem]) -> Vec<(u64, u64, String)> {
        let mut out: Vec<(u64, u64, String)> = Vec::new();
        for m in medals {
            if m.roomid == 0 {
                continue;
            }
            if out.iter().any(|(room, _, _)| *room == m.roomid) {
                continue;
            }
            out.push((m.roomid, m.target_id, m.anchor_name().to_string()));
        }
        out
    }

    /// 给每个牌子对应的直播间发一条弹幕；单房间被拒绝只记跳过。
    async fn medal_rooms_danmaku(
        &self,
        account_id: i64,
        cookie: &CookieJar,
        cfg: &RunConfig,
        medals: &[LiveMedalItem],
    ) -> (usize, usize) {
        let text = if cfg.danmaku_text.trim().is_empty() {
            "签到"
        } else {
            cfg.danmaku_text.trim()
        };
        let times = cfg
            .danmaku_count
            .clamp(1, crate::config::MAX_LIVE_DANMAKU_COUNT);
        let rooms = Self::medal_rooms(medals);
        self.log(
            account_id,
            TaskKind::LiveMedal.as_str(),
            LogLevel::Info,
            format!(
                "将向 {} 个粉丝牌直播间各发送 {} 条弹幕「{}」",
                rooms.len(),
                times,
                text
            ),
        );

        let mut ok = 0usize;
        let mut skip = 0usize;
        for (idx, (room_id, _anchor_uid, anchor)) in rooms.iter().enumerate() {
            let mut sent_in_room = 0u32;
            let mut skipped_room = false;
            for n in 0..times {
                match self.client.send_danmaku(cookie, *room_id, text).await {
                    Ok(()) => {
                        sent_in_room += 1;
                    }
                    Err(err) => {
                        // 登录失效要立刻停止：后面的房间也一定发不出去
                        if matches!(err, AppError::Relogin(_)) {
                            self.log(
                                account_id,
                                TaskKind::LiveMedal.as_str(),
                                LogLevel::Failed,
                                format!("发送弹幕停在直播间 {room_id}：{err}"),
                            );
                            return (ok, skip);
                        }
                        skipped_room = true;
                        let reason = danmaku_skip_reason_from(&err);
                        self.log(
                            account_id,
                            TaskKind::LiveMedal.as_str(),
                            LogLevel::Skipped,
                            format!("跳过直播间 {room_id}（{anchor}）：{reason}"),
                        );
                        break;
                    }
                }
                if n + 1 < times && cfg.room_interval_ms > 0 {
                    tokio::time::sleep(Duration::from_millis(cfg.room_interval_ms.max(1_500)))
                        .await;
                }
            }
            if sent_in_room > 0 {
                ok += 1;
                self.log(
                    account_id,
                    TaskKind::LiveMedal.as_str(),
                    LogLevel::Info,
                    format!(
                        "已在「{anchor}」的直播间 {room_id} 发送 {sent_in_room}/{times} 条弹幕"
                    ),
                );
            } else if skipped_room {
                skip += 1;
            }
            if idx + 1 < rooms.len() {
                tokio::time::sleep(Duration::from_millis(cfg.room_interval_ms)).await;
            }
        }
        (ok, skip)
    }

    /// 给每个牌子对应的直播间点赞；该接口文档缺失，失败一律按跳过处理。
    /// 点赞总数上限 1000 次，按每批最多 50 次分批上报（点赞 30 次即可点亮灯牌）。
    async fn medal_rooms_like(
        &self,
        account_id: i64,
        cookie: &CookieJar,
        cfg: &RunConfig,
        medals: &[LiveMedalItem],
    ) -> (usize, usize) {
        let rooms = Self::medal_rooms(medals);
        let target_likes = cfg
            .live_like_count
            .clamp(1, crate::config::MAX_LIVE_LIKE_COUNT);
        let batches = like_batches(target_likes);
        self.log(
            account_id,
            TaskKind::LiveMedal.as_str(),
            LogLevel::Info,
            format!(
                "将给 {} 个粉丝牌直播间各点赞 {} 次（分 {} 批）",
                rooms.len(),
                target_likes,
                batches.len()
            ),
        );

        let mut ok = 0usize;
        let mut skip = 0usize;
        for (idx, (room_id, anchor_uid, anchor)) in rooms.iter().enumerate() {
            let mut liked_total = 0u32;
            let mut skipped_room = false;
            for (b_idx, &clicks) in batches.iter().enumerate() {
                match self
                    .client
                    .like_report(cookie, *room_id, *anchor_uid, clicks)
                    .await
                {
                    Ok(()) => {
                        liked_total += clicks;
                    }
                    Err(err) => {
                        if matches!(err, AppError::Relogin(_)) {
                            self.log(
                                account_id,
                                TaskKind::LiveMedal.as_str(),
                                LogLevel::Failed,
                                format!("点赞停在直播间 {room_id}：{err}"),
                            );
                            return (ok, skip);
                        }
                        skipped_room = true;
                        self.log(
                            account_id,
                            TaskKind::LiveMedal.as_str(),
                            LogLevel::Skipped,
                            format!("点赞跳过直播间 {room_id}（{anchor}）：{err}"),
                        );
                        break;
                    }
                }
                if b_idx + 1 < batches.len() && cfg.room_interval_ms > 0 {
                    tokio::time::sleep(Duration::from_millis(cfg.room_interval_ms)).await;
                }
            }
            if liked_total > 0 {
                ok += 1;
                self.log(
                    account_id,
                    TaskKind::LiveMedal.as_str(),
                    LogLevel::Info,
                    format!("已给「{anchor}」的直播间 {room_id} 点赞 {liked_total} 次"),
                );
            } else if skipped_room {
                skip += 1;
            }
            if idx + 1 < rooms.len() {
                tokio::time::sleep(Duration::from_millis(cfg.room_interval_ms)).await;
            }
        }
        (ok, skip)
    }

    /// 大会员大积分签到：非大会员 / 已签到都按跳过处理。
    async fn vip_sign(&self, account_id: i64, cookie: &CookieJar) -> AppResult<StepOutcome> {
        match self.client.vip_score_sign(cookie).await {
            Ok(true) => {
                self.log(
                    account_id,
                    TaskKind::VipSign.as_str(),
                    LogLevel::Success,
                    "大会员大积分签到成功",
                );
                Ok(StepOutcome::Success)
            }
            Ok(false) => {
                self.log(
                    account_id,
                    TaskKind::VipSign.as_str(),
                    LogLevel::Skipped,
                    "大会员签到跳过（已签到或非大会员）",
                );
                Ok(StepOutcome::Skipped)
            }
            Err(err) => Err(err),
        }
    }

    /// 漫画签到：先查状态，已签到则跳过。
    async fn manga_sign(&self, account_id: i64, cookie: &CookieJar) -> AppResult<StepOutcome> {
        let info = self.client.manga_clock_in_info(cookie).await?;
        if info.signed() {
            self.log(
                account_id,
                TaskKind::MangaSign.as_str(),
                LogLevel::Skipped,
                format!("漫画今日已签到（连续 {} 天）", info.day_count),
            );
            return Ok(StepOutcome::Skipped);
        }
        if self.client.manga_clock_in(cookie).await? {
            self.log(
                account_id,
                TaskKind::MangaSign.as_str(),
                LogLevel::Success,
                format!("漫画签到成功（连续 {} 天将 +1）", info.day_count),
            );
            Ok(StepOutcome::Success)
        } else {
            self.log(
                account_id,
                TaskKind::MangaSign.as_str(),
                LogLevel::Skipped,
                "漫画签到跳过（今日已签到）",
            );
            Ok(StepOutcome::Skipped)
        }
    }

    /// 领取大会员月度权益：先查 `privilege/my`，只领未兑换的 type 1..=7。
    async fn vip_privilege(
        &self,
        account_id: i64,
        cookie: &CookieJar,
        cfg: &RunConfig,
    ) -> AppResult<StepOutcome> {
        let data = self.client.vip_privileges(cookie).await?;
        if !data.is_vip {
            self.log(
                account_id,
                TaskKind::VipPrivilege.as_str(),
                LogLevel::Skipped,
                "非大会员，跳过权益领取",
            );
            return Ok(StepOutcome::Skipped);
        }
        let kinds = privileges_to_claim(&data.list);
        if kinds.is_empty() {
            self.log(
                account_id,
                TaskKind::VipPrivilege.as_str(),
                LogLevel::Skipped,
                "本月权益都已领取，跳过",
            );
            return Ok(StepOutcome::Skipped);
        }

        let mut claimed = 0usize;
        for (idx, kind) in kinds.iter().enumerate() {
            let label = data
                .list
                .iter()
                .find(|i| i.kind == *kind)
                .map(|i| i.label())
                .unwrap_or("权益");
            match self.client.vip_privilege_receive(cookie, *kind).await {
                Ok(true) => {
                    claimed += 1;
                    self.log(
                        account_id,
                        TaskKind::VipPrivilege.as_str(),
                        LogLevel::Info,
                        format!("已领取「{label}」（type={kind}）"),
                    );
                }
                Ok(false) => {
                    self.log(
                        account_id,
                        TaskKind::VipPrivilege.as_str(),
                        LogLevel::Info,
                        format!("「{label}」此前已领取，跳过"),
                    );
                }
                Err(err) => {
                    self.log(
                        account_id,
                        TaskKind::VipPrivilege.as_str(),
                        LogLevel::Failed,
                        format!("领取「{label}」失败：{err}"),
                    );
                    return Err(err);
                }
            }
            if idx + 1 < kinds.len() {
                let backoff = cfg.sample_delay_ms();
                tokio::time::sleep(Duration::from_millis(backoff)).await;
            }
        }

        if claimed == 0 {
            self.log(
                account_id,
                TaskKind::VipPrivilege.as_str(),
                LogLevel::Skipped,
                "权益此前已领取，跳过",
            );
            return Ok(StepOutcome::Skipped);
        }
        self.log(
            account_id,
            TaskKind::VipPrivilege.as_str(),
            LogLevel::Success,
            format!("本次领取 {claimed} 项大会员权益"),
        );
        Ok(StepOutcome::Success)
    }

    /// 银瓜子换硬币：先查钱包余额，够 700 才换。
    ///
    /// 这个端点不在公开文档里，所以默认关闭，并且查不到余额就中止。
    async fn silver2coin(&self, account_id: i64, cookie: &CookieJar) -> AppResult<StepOutcome> {
        let wallet = self.client.live_wallet(cookie).await?;
        if wallet.silver < bilibili_silver_threshold() {
            self.log(
                account_id,
                TaskKind::Silver2Coin.as_str(),
                LogLevel::Skipped,
                format!(
                    "银瓜子不足（{} / 需要 {}），跳过",
                    wallet.silver,
                    bilibili_silver_threshold()
                ),
            );
            return Ok(StepOutcome::Skipped);
        }
        let result = self.client.silver_to_coin(cookie).await?;
        self.log(
            account_id,
            TaskKind::Silver2Coin.as_str(),
            LogLevel::Success,
            format!(
                "银瓜子已换硬币（现有硬币 {}，银瓜子 {}）",
                result.coin, result.silver
            ),
        );
        Ok(StepOutcome::Success)
    }

    /// 批量取关：只处理 `unfollow_uids` 里显式列出的目标。
    async fn unfollow(
        &self,
        account_id: i64,
        cookie: &CookieJar,
        cfg: &RunConfig,
    ) -> AppResult<StepOutcome> {
        let targets = crate::bilibili::relation::parse_unfollow_uids(&cfg.unfollow_uids)?;
        if targets.is_empty() {
            self.log(
                account_id,
                TaskKind::Unfollow.as_str(),
                LogLevel::Skipped,
                "未配置 UNFOLLOW_UIDS，跳过批量取关",
            );
            return Ok(StepOutcome::Skipped);
        }
        self.log(
            account_id,
            TaskKind::Unfollow.as_str(),
            LogLevel::Info,
            format!("准备取关 {} 个目标：{:?}", targets.len(), targets),
        );

        let mut done = 0usize;
        for (idx, fid) in targets.iter().enumerate() {
            match self.client.unfollow(cookie, *fid).await {
                Ok(()) => {
                    done += 1;
                    self.log(
                        account_id,
                        TaskKind::Unfollow.as_str(),
                        LogLevel::Info,
                        format!("已取关 mid={fid}"),
                    );
                }
                Err(err) => {
                    // 单个失败不影响后续目标，但记录下来
                    self.log(
                        account_id,
                        TaskKind::Unfollow.as_str(),
                        LogLevel::Failed,
                        format!("取关 mid={fid} 失败：{err}"),
                    );
                }
            }
            if idx + 1 < targets.len() {
                let backoff = cfg.sample_delay_ms();
                tokio::time::sleep(Duration::from_millis(backoff)).await;
            }
        }

        if done == 0 {
            return Ok(StepOutcome::Failed);
        }
        self.log(
            account_id,
            TaskKind::Unfollow.as_str(),
            LogLevel::Success,
            format!("共取关 {done} / {} 个目标", targets.len()),
        );
        Ok(StepOutcome::Success)
    }

    /// B 币券充电：先确认本月 B 币券可用，没有就跳过（不动真实余额）。
    async fn charge(
        &self,
        account_id: i64,
        cookie: &CookieJar,
        cfg: &RunConfig,
    ) -> AppResult<StepOutcome> {
        if cfg.charge_up_mid == 0 {
            self.log(
                account_id,
                TaskKind::Charge.as_str(),
                LogLevel::Skipped,
                "未配置 CHARGE_UP_MID，跳过充电",
            );
            return Ok(StepOutcome::Skipped);
        }

        // 先查券：type=1 是 B 币券。state=1 表示本月已领取到账，
        // state=0 表示还没领（交给权益任务去领，本次先跳过，下次运行再充）。
        // 注意：该接口只反映“领没领”，不反映“用没用完”，所以真正的兜底是
        // 上游返回 status=-4（B 币不足）——那种情况不会产生任何扣款。
        let data = self.client.vip_privileges(cookie).await?;
        if !data.is_vip {
            self.log(
                account_id,
                TaskKind::Charge.as_str(),
                LogLevel::Skipped,
                "非大会员，没有 B 币券，跳过充电",
            );
            return Ok(StepOutcome::Skipped);
        }
        let coupon_ready = data
            .list
            .iter()
            .any(|item| item.kind == 1 && item.state == 1);
        if !coupon_ready {
            self.log(
                account_id,
                TaskKind::Charge.as_str(),
                LogLevel::Skipped,
                "本月没有可用的 B 币券，跳过充电（不会动用真实余额）",
            );
            return Ok(StepOutcome::Skipped);
        }

        let outcome = self
            .client
            .charge_up(cookie, cfg.charge_up_mid, cfg.charge_bp_num)
            .await?;
        if outcome.succeeded() {
            self.log(
                account_id,
                TaskKind::Charge.as_str(),
                LogLevel::Success,
                format!(
                    "已向 UP {} 充电 {} 贝壳（+{} 经验）",
                    cfg.charge_up_mid, cfg.charge_bp_num, outcome.exp
                ),
            );
            return Ok(StepOutcome::Success);
        }
        if outcome.insufficient() {
            self.log(
                account_id,
                TaskKind::Charge.as_str(),
                LogLevel::Skipped,
                format!("充电未执行：{}", outcome.msg),
            );
            return Ok(StepOutcome::Skipped);
        }
        self.log(
            account_id,
            TaskKind::Charge.as_str(),
            LogLevel::Failed,
            format!("充电失败：status={} {}", outcome.status, outcome.msg),
        );
        Ok(StepOutcome::Failed)
    }

    fn log(&self, account_id: i64, kind: &str, level: LogLevel, message: impl Into<String>) {
        let message = message.into();
        if let Err(err) = logs::insert(&self.store, Some(account_id), kind, level, &message) {
            tracing::warn!(error = %err, "写入任务日志失败");
        }
        // 走脱敏函数后再进 tracing，双保险
        tracing::info!(
            account_id,
            task = kind,
            status = level.as_str(),
            "任务步骤：{}",
            crate::redact::scrub(&message)
        );
        let _ = self.bus.send_log(LogEvent {
            account_id: Some(account_id),
            task_type: kind.to_string(),
            status: level.as_str().to_string(),
            message,
        });
    }
}

/// 银瓜子换硬币的门槛（与 `bilibili::live::SILVER_PER_COIN` 保持一致）。
fn bilibili_silver_threshold() -> i64 {
    crate::bilibili::live::SILVER_PER_COIN
}

fn done_label(done: bool) -> &'static str {
    if done {
        "已完成"
    } else {
        "未完成"
    }
}

/// 把发弹幕失败转成给人看的一句话原因，供日志与跳过判定使用。
fn danmaku_skip_reason_from(err: &AppError) -> String {
    match err {
        // 上游返回的业务码包装在 AppError::Upstream("<path>: <code> <msg>") 里
        AppError::Upstream(msg) => {
            let code = msg
                .split_whitespace()
                .find_map(|t| t.trim_end_matches(':').parse::<i64>().ok())
                .unwrap_or(0);
            danmaku_skip_reason(code, msg).unwrap_or_else(|| msg.clone())
        }
        other => other.to_string(),
    }
}

fn is_already_done(err: &AppError) -> bool {
    match err {
        AppError::Upstream(msg) => msg.contains("34005") || msg.contains("86002"),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cfg() -> RunConfig {
        RunConfig {
            delay_min_ms: 0,
            delay_max_ms: 0,
            timezone: "Asia/Shanghai".to_string(),
            watch_duration_secs: 60,
            watch_step_secs: 15,
            watch_max_steps: 10,
            share_aid: 1,
            coin_keep_count: 1,
            unfollow_uids: String::new(),
            danmaku_enabled: false,
            danmaku_text: String::new(),
            danmaku_count: 1,
            live_like_enabled: false,
            live_like_count: 30,
            medal_whitelist_uids: String::new(),
            medal_blacklist_uids: String::new(),
            medal_skip_level: 0,
            room_interval_ms: 0,
            charge_up_mid: 0,
            charge_bp_num: 5,
            tasks: TaskSwitches {
                login_check: true,
                watch: true,
                share: true,
                coin: true,
                live_medal: true,
                vip_sign: true,
                manga_sign: true,
                vip_privilege: true,
                silver2coin: true,
                unfollow: false,
                charge: false,
            },
        }
    }

    #[test]
    fn delay_sampling_respects_bounds() {
        let c = RunConfig {
            delay_min_ms: 100,
            delay_max_ms: 200,
            ..cfg()
        };
        for _ in 0..32 {
            let v = c.sample_delay_ms();
            assert!((100..=200).contains(&v));
        }
    }

    #[test]
    fn already_done_detection() {
        assert!(is_already_done(&AppError::Upstream(
            "/x: 34005 超过限制".into()
        )));
        assert!(!is_already_done(&AppError::Upstream("/x: -101".into())));
    }

    #[test]
    fn summary_helpers() {
        let summary = RunSummary {
            account_id: 1,
            account_name: "a".into(),
            status: AccountStatus::Partial,
            results: vec![
                ("watch".to_string(), StepOutcome::Success),
                ("coin".to_string(), StepOutcome::Failed),
                ("share".to_string(), StepOutcome::Skipped),
            ],
            message: "x".into(),
        };
        assert_eq!(summary.succeeded(), 1);
        assert_eq!(summary.failed(), 1);
        assert_eq!(summary.outcome("share"), Some(StepOutcome::Skipped));
        assert_eq!(summary.outcome("login_check"), None);
    }

    #[test]
    fn run_scope_parses_and_filters() {
        assert_eq!(RunScope::parse("manga"), Some(RunScope::Manga));
        assert_eq!(RunScope::parse("live_medal"), Some(RunScope::LiveMedal));
        assert_eq!(RunScope::parse("nope"), None);
        assert!(RunScope::Daily.includes(TaskKind::Coin));
        assert!(!RunScope::Daily.includes(TaskKind::MangaSign));
        assert!(RunScope::Manga.includes(TaskKind::MangaSign));
        assert!(!RunScope::Manga.includes(TaskKind::LoginCheck));
        assert!(RunScope::All.includes(TaskKind::Charge));
        assert_eq!(RunScope::Silver2Coin.label(), "silver2coin");
    }
}
