//! 每日任务执行器。
//!
//! 执行顺序：登录检查 → 每日任务状态查询 → 观看 → 分享 → 投币。
//! 每一步之间插入可配置的随机延迟；单账号内部串行，多账号之间由全局信号量限流。

mod coin;
mod medal;

pub use crate::bilibili::vip::privileges_to_claim;
pub use coin::{batch_sizes, plan_coins};
pub use medal::{
    filter_medals, like_batches, lit_count, medals_needing_intimacy, medals_to_light,
    parse_uid_filter,
};

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use std::collections::{HashMap, HashSet};

use rand::seq::SliceRandom;
use rand::Rng;
use serde::Serialize;
use tokio::sync::Semaphore;

use crate::bilibili::live::danmaku_skip_reason;
use crate::bilibili::model::{LiveMedalItem, DAILY_TASK_EXP_CAP, MAX_ACCOUNT_LEVEL};
use crate::bilibili::tasks::WatchStep;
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
    /// 观看与分享任务共用的视频 BV 号；留空时自动从全站排行榜随机挑选。
    pub video_bvid: String,
    /// 每日累计投币上限（0 = 跳过投币）
    pub coin_max_count: u32,
    /// 批量取关的目标 mid 列表（逗号分隔，仅 ENABLE_UNFOLLOW 打开且手动运行时生效）
    pub unfollow_uids: String,
    /// 是否给每个粉丝牌对应的直播间发弹幕
    pub danmaku_enabled: bool,
    /// 弹幕是否仅在主播未开播时发送
    pub danmaku_only_when_offline: bool,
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
    /// 未开播自动补点开关与参数（由调度器读取，任务内只记录 pending）
    pub retry_enabled: bool,
    pub retry_interval_mins: u32,
    pub retry_until: String,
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

/// 未配置固定视频时，每次观看最多从排行榜挑选的不同视频数。
const MAX_WATCH_VIDEOS: usize = 3;

/// 观看心跳需要的已解析视频目标。
struct WatchTarget {
    aid: u64,
    cid: u64,
    duration: u32,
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
    /// 本次运行存在等待开播/状态恢复的粉丝牌动作，调度器据此安排补点。
    #[serde(skip)]
    pub live_medal_pending: bool,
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

/// 同一粉丝牌直播间（roomid 相同）的多个勋章合并成一条房间记录。
#[derive(Debug, Clone)]
struct MedalRoom {
    room_id: u64,
    anchor_uid: u64,
    anchor: String,
    medal_ids: Vec<u64>,
}

/// 单个直播间一次动作的结果：Done 可记当天进度，Skipped 不记，Pending 等待补点。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RoomStep {
    Done,
    Rejected,
    Skipped,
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
        let mut cookie = secrets.cookie;
        match self.client.ensure_fingerprint(&mut cookie).await {
            Ok(true) => {
                if let Err(err) = account::save_cookie(&self.store, id, &self.crypto, &cookie) {
                    tracing::warn!(account_id = id, error = %err, "保存刷新后的设备指纹失败");
                }
            }
            Ok(false) => {}
            Err(err) => {
                tracing::warn!(account_id = id, error = %err, "获取设备指纹失败，继续使用现有 Cookie");
            }
        }
        let run_id = logs::start_run(&self.store, id, trigger)?;
        self.log(id, "run", LogLevel::Info, "开始运行");
        let _ = self
            .bus
            .publish(EventKind::RunStarted, format!("{name} 开始运行"));

        let mut results: Vec<(TaskKind, StepOutcome)> = Vec::new();
        let mut fatal = None;
        let mut live_medal_pending = false;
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
        let mut account_level = 0_i64;
        match self.client.require_login(&cookie).await {
            Ok(nav) => {
                balance = nav.money;
                account_level = nav.level_info.current_level;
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
        let mut reward_exp = 0_i64;
        let mut reward_exp_full = false;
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
                    reward_exp = status.exp;
                    reward_exp_full = status.exp_done();
                    self.log(
                        id,
                        "reward",
                        LogLevel::Info,
                        format!(
                            "每日任务状态：观看 {}，分享 {}，投币经验 {}，今日经验 {}/{}",
                            done_label(status.watch),
                            done_label(status.share),
                            status.coins,
                            status.exp,
                            DAILY_TASK_EXP_CAP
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

        // 运行前检查：账号已满级（Lv6）或今日每日任务经验已满（65）时，不再执行观看/分享/投币
        let daily_skip_reason = if account_level >= MAX_ACCOUNT_LEVEL {
            Some(format!("账号已满级（Lv{account_level}）"))
        } else if reward_exp_full {
            Some(format!(
                "今日每日任务经验已满（{reward_exp}/{DAILY_TASK_EXP_CAP}）"
            ))
        } else {
            None
        };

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
            } else if let Some(reason) = &daily_skip_reason {
                self.log(
                    id,
                    TaskKind::Watch.as_str(),
                    LogLevel::Skipped,
                    format!("{reason}，跳过观看"),
                );
                results.push((TaskKind::Watch, StepOutcome::Skipped));
            } else {
                self.sleep_step(cfg, cancelled).await;
                match self.watch(&cookie, cfg).await {
                    Ok((steps, videos)) => {
                        self.log(
                            id,
                            TaskKind::Watch.as_str(),
                            LogLevel::Success,
                            format!("已上报观看 {steps} 次（{videos} 个视频）"),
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
            } else if let Some(reason) = &daily_skip_reason {
                self.log(
                    id,
                    TaskKind::Share.as_str(),
                    LogLevel::Skipped,
                    format!("{reason}，跳过分享"),
                );
                results.push((TaskKind::Share, StepOutcome::Skipped));
            } else {
                self.sleep_step(cfg, cancelled).await;
                match self.share_video_task(&cookie, cfg).await {
                    Ok(bvid) => {
                        self.log(
                            id,
                            TaskKind::Share.as_str(),
                            LogLevel::Success,
                            format!("已分享 {bvid}"),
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
            } else if let Some(reason) = &daily_skip_reason {
                self.log(
                    id,
                    TaskKind::Coin.as_str(),
                    LogLevel::Skipped,
                    format!("{reason}，跳过投币"),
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
                    Ok((outcome, pending)) => {
                        live_medal_pending = pending;
                        results.push((TaskKind::LiveMedal, outcome));
                    }
                    Err(err) => {
                        self.log(
                            id,
                            TaskKind::LiveMedal.as_str(),
                            LogLevel::Failed,
                            format!("粉丝勋章任务失败：{err}"),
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

        let mut summary = self.finish(id, run_id, &name, results, fatal);
        summary.live_medal_pending = live_medal_pending;
        Ok(summary)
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
            live_medal_pending: false,
        }
    }

    /// 用 view 接口把 BV 号解析成心跳需要的 aid / cid / 时长。
    async fn watch_target(
        &self,
        cookie: &CookieJar,
        bvid: &str,
        fallback_duration: u32,
    ) -> AppResult<WatchTarget> {
        // 心跳接口必须带 aid 与 cid，只有 view 接口能按 BV 号解析出来
        let view = self.client.video_view(cookie, bvid).await?;
        if view.aid == 0 || view.cid == 0 {
            return Err(AppError::Upstream(format!(
                "视频 {bvid} 缺少 aid 或 cid，无法上报观看"
            )));
        }
        // 上报的总时长取视频真实时长；缺失时退回配置的观看时长
        Ok(WatchTarget {
            aid: view.aid,
            cid: view.cid,
            duration: if view.duration > 0 {
                view.duration
            } else {
                fallback_duration
            },
        })
    }

    /// 解析观看目标：配置了固定 BV 号就只观看该视频；留空则从全站排行榜随机挑最多 3 个不同视频。
    async fn watch_targets(
        &self,
        cookie: &CookieJar,
        cfg: &RunConfig,
        steps: u32,
    ) -> AppResult<Vec<WatchTarget>> {
        let configured = cfg.video_bvid.trim();
        if !configured.is_empty() {
            if !crate::bilibili::bvid::is_valid_bvid(configured) {
                return Err(AppError::Config(format!(
                    "观看视频 BV 号无效：{configured}"
                )));
            }
            let target = self
                .watch_target(cookie, configured, cfg.watch_duration_secs)
                .await?;
            return Ok(vec![target]);
        }
        let want = MAX_WATCH_VIDEOS.min(steps as usize).max(1);
        let mut videos = self.client.ranking_videos(cookie).await?;
        videos.retain(|v| v.aid > 0 && crate::bilibili::bvid::is_valid_bvid(v.bvid.trim()));
        let mut seen = HashSet::new();
        videos.retain(|v| seen.insert(v.bvid.trim().to_string()));
        videos.shuffle(&mut rand::thread_rng());
        let mut targets = Vec::with_capacity(want);
        for video in videos.iter().take(want) {
            match self
                .watch_target(cookie, video.bvid.trim(), cfg.watch_duration_secs)
                .await
            {
                Ok(target) => targets.push(target),
                Err(err) => tracing::warn!(error = %err, "排行榜视频解析失败，跳过"),
            }
        }
        if targets.is_empty() {
            return Err(AppError::Upstream(
                "/x/web-interface/ranking/v2 没有可用于观看的视频".into(),
            ));
        }
        Ok(targets)
    }

    async fn watch(&self, cookie: &CookieJar, cfg: &RunConfig) -> AppResult<(u32, usize)> {
        let step_secs = cfg.watch_step_secs.max(1);
        let steps = cfg
            .watch_max_steps
            .min(cfg.watch_duration_secs.div_ceil(step_secs))
            .max(1);
        let targets = self.watch_targets(cookie, cfg, steps).await?;
        let video_count = targets.len();
        for idx in 0..steps {
            let target = &targets[idx as usize % video_count];
            let local_idx = idx / video_count as u32;
            let step = WatchStep::new(local_idx, step_secs, target.duration);
            self.client
                .send_heartbeat(cookie, target.aid, target.cid, step)
                .await?;
            if idx + 1 < steps {
                let base = u64::from(step_secs) * 1_000;
                let jitter = rand::thread_rng().gen_range(base / 2..=base + base / 5);
                tokio::time::sleep(Duration::from_millis(jitter)).await;
            }
        }
        Ok((steps, video_count))
    }

    /// 解析分享用的 BV 号：配置了固定值就校验后使用，留空则从排行榜随机挑一个合法视频。
    async fn share_bvid(&self, cookie: &CookieJar, cfg: &RunConfig) -> AppResult<String> {
        let configured = cfg.video_bvid.trim();
        if !configured.is_empty() {
            if !crate::bilibili::bvid::is_valid_bvid(configured) {
                return Err(AppError::Config(format!(
                    "分享视频 BV 号无效：{configured}"
                )));
            }
            return Ok(configured.to_string());
        }
        let mut videos = self.client.ranking_videos(cookie).await?;
        videos.retain(|v| v.aid > 0 && crate::bilibili::bvid::is_valid_bvid(v.bvid.trim()));
        let mut seen = HashSet::new();
        videos.retain(|v| seen.insert(v.bvid.trim().to_string()));
        videos.shuffle(&mut rand::thread_rng());
        videos
            .first()
            .map(|v| v.bvid.trim().to_string())
            .ok_or_else(|| {
                AppError::Upstream("/x/web-interface/ranking/v2 没有可分享的视频".into())
            })
    }

    async fn share_video_task(&self, cookie: &CookieJar, cfg: &RunConfig) -> AppResult<String> {
        let bvid = self.share_bvid(cookie, cfg).await?;
        self.client.share_video(cookie, &bvid).await?;
        Ok(bvid)
    }

    async fn coin(
        &self,
        account_id: i64,
        cookie: &CookieJar,
        cfg: &RunConfig,
        balance: f64,
        reward_coins: i64,
    ) -> AppResult<StepOutcome> {
        if cfg.coin_max_count == 0 {
            self.log(
                account_id,
                TaskKind::Coin.as_str(),
                LogLevel::Skipped,
                "每日最多投币数为 0，跳过投币",
            );
            return Ok(StepOutcome::Skipped);
        }
        if reward_coins >= coin::DAILY_COIN_EXP_CAP {
            self.log(
                account_id,
                TaskKind::Coin.as_str(),
                LogLevel::Skipped,
                "每日任务显示投币经验已满，跳过",
            );
            return Ok(StepOutcome::Skipped);
        }
        // 先查今日投币经验，再按每日上限和余额算本次投几枚
        let today = self.client.coin_today_exp(cookie).await?;
        let plan = plan_coins(today.exp, balance, cfg.coin_max_count);
        let cap = cfg.coin_max_count.min(coin::MAX_DAILY_COINS);
        self.log(
            account_id,
            TaskKind::Coin.as_str(),
            LogLevel::Info,
            format!(
                "今日投币经验 {}（已投 {} 枚），余额 {:.0}，每日最多 {} 枚，计划投 {} 枚",
                plan.today_exp, plan.already, balance, cap, plan.to_send
            ),
        );
        if plan.to_send == 0 {
            let reason = if plan.today_exp >= coin::DAILY_COIN_EXP_CAP {
                "今日投币经验已满".to_string()
            } else if plan.remaining_cap == 0 {
                "已达到每日最多投币数".to_string()
            } else if plan.spendable == 0 {
                "硬币余额不足".to_string()
            } else {
                "无需投币".to_string()
            };
            self.log(
                account_id,
                TaskKind::Coin.as_str(),
                LogLevel::Skipped,
                format!("无需投币：{reason}"),
            );
            return Ok(StepOutcome::Skipped);
        }

        // 单视频最多 2 枚：每天要投 5 枚必须换不同视频，固定 av170001 很快会被“已投过”卡住。
        let mut videos = self.client.ranking_videos(cookie).await?;
        if videos.is_empty() {
            return Err(AppError::Upstream(
                "/x/web-interface/ranking/v2 没有返回可投币的视频".into(),
            ));
        }
        videos.shuffle(&mut rand::thread_rng());

        let mut sent = 0u8;
        let mut next_video = 0usize;
        let mut attempts = 0usize;
        let batches = batch_sizes(plan.to_send);
        for (batch_index, batch) in batches.iter().enumerate() {
            let mut batch_done = false;
            while next_video < videos.len() && attempts < MAX_COIN_VIDEO_ATTEMPTS {
                let video = &videos[next_video];
                next_video += 1;
                attempts += 1;
                match self.client.add_coin(cookie, video.aid, *batch, true).await {
                    Ok(result) => {
                        sent += *batch;
                        batch_done = true;
                        self.log(
                            account_id,
                            TaskKind::Coin.as_str(),
                            LogLevel::Info,
                            format!(
                                "已给「{}」(av{}) 投 {} 枚（同时点赞：{}）",
                                video.title, video.aid, batch, result.like
                            ),
                        );
                        break;
                    }
                    Err(err) if coin_error_code(&err) == Some(34005) => {
                        self.log(
                            account_id,
                            TaskKind::Coin.as_str(),
                            LogLevel::Skipped,
                            format!("视频 av{} 已达投币上限，换下一个", video.aid),
                        );
                        // 34005 可能是当前视频已满，也可能是今日上限；重查一次经验再决定是否结束。
                        if let Ok(latest) = self.client.coin_today_exp(cookie).await {
                            let latest_plan = plan_coins(latest.exp, balance, cfg.coin_max_count);
                            if latest.exp >= coin::DAILY_COIN_EXP_CAP
                                || latest_plan.remaining_cap == 0
                            {
                                let message = if sent > 0 {
                                    format!("今日投币已达上限，共投 {sent} 枚硬币")
                                } else {
                                    "今日投币已达上限，按已完成处理".to_string()
                                };
                                self.log(
                                    account_id,
                                    TaskKind::Coin.as_str(),
                                    if sent > 0 {
                                        LogLevel::Success
                                    } else {
                                        LogLevel::Skipped
                                    },
                                    message,
                                );
                                return Ok(if sent > 0 {
                                    StepOutcome::Success
                                } else {
                                    StepOutcome::Skipped
                                });
                            }
                        }
                        continue;
                    }
                    Err(err) if coin_error_code(&err) == Some(86002) => {
                        self.log(
                            account_id,
                            TaskKind::Coin.as_str(),
                            LogLevel::Skipped,
                            format!("视频 av{} 已投过，换下一个", video.aid),
                        );
                        continue;
                    }
                    Err(err) => return Err(err),
                }
            }
            if !batch_done {
                return Err(AppError::Upstream(format!(
                    "没有找到可投币的新视频：已投 {sent}/{} 枚",
                    plan.to_send
                )));
            }
            if batch_index + 1 < batches.len() {
                let backoff = rand::thread_rng().gen_range(800..=2_000);
                tokio::time::sleep(Duration::from_millis(backoff)).await;
            }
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
    ) -> AppResult<(StepOutcome, bool)> {
        let medals = self.client.all_medals(cookie).await?;
        if medals.is_empty() {
            self.log(
                account_id,
                TaskKind::LiveMedal.as_str(),
                LogLevel::Skipped,
                "没有可用粉丝勋章",
            );
            return Ok((StepOutcome::Skipped, false));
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
            return Ok((StepOutcome::Skipped, false));
        }

        let lit = lit_count(&selected);
        let targets = medals_to_light(&selected);
        let intimacy = medals_needing_intimacy(&selected);
        self.log(
            account_id,
            TaskKind::LiveMedal.as_str(),
            LogLevel::Info,
            format!(
                "粉丝勋章共 {} 个，命中 {} 个（规则跳过 {} 个）；B 站已点亮 {} 个，未点亮 {} 个（未点亮需开播点赞维持）",
                medals.len(),
                selected.len(),
                skipped_by_rule,
                lit,
                targets.len()
            ),
        );

        // ---- 1) 尝试佩戴未点亮的牌子（仅调用佩戴接口，不保证改变 B 站点亮状态）----
        // 上游偶发超时（-504 / 请求超时）先重试一次；仍失败只记待补点，
        // 不中断后续勋章与弹幕 / 点赞，避免一个勋章拖垮整项任务。
        let mut lit_ok = 0usize;
        let mut lit_failed = 0usize;
        let mut pending = false;
        for (idx, medal_id) in targets.iter().enumerate() {
            let mut attempt = 0u32;
            loop {
                attempt += 1;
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
                            format!("佩戴粉丝勋章「{name}」接口返回成功（medal_id={medal_id}）"),
                        );
                        break;
                    }
                    // 登录失效必须让上层把账号标成需要重新登录，不做重试
                    Err(err) if matches!(err, AppError::Relogin(_)) => {
                        self.log(
                            account_id,
                            TaskKind::LiveMedal.as_str(),
                            LogLevel::Failed,
                            format!("佩戴 medal_id={medal_id} 失败：{err}"),
                        );
                        return Err(err);
                    }
                    Err(err) if is_transient_wear_error(&err) && attempt < WEAR_MAX_ATTEMPTS => {
                        let backoff = cfg.sample_delay_ms();
                        self.log(
                            account_id,
                            TaskKind::LiveMedal.as_str(),
                            LogLevel::Info,
                            format!(
                                "佩戴 medal_id={medal_id} 遇到上游超时，{backoff}ms 后重试：{err}"
                            ),
                        );
                        tokio::time::sleep(Duration::from_millis(backoff)).await;
                    }
                    Err(err) if is_transient_wear_error(&err) => {
                        // 重试后仍超时：记为待补点，继续处理其它勋章
                        lit_failed += 1;
                        pending = true;
                        self.log(
                            account_id,
                            TaskKind::LiveMedal.as_str(),
                            LogLevel::Skipped,
                            format!("佩戴 medal_id={medal_id} 失败：{err}（稍后自动重试）"),
                        );
                        break;
                    }
                    Err(err) => {
                        self.log(
                            account_id,
                            TaskKind::LiveMedal.as_str(),
                            LogLevel::Failed,
                            format!("佩戴 medal_id={medal_id} 失败：{err}"),
                        );
                        return Err(err);
                    }
                }
            }
            if idx + 1 < targets.len() {
                let backoff = cfg.sample_delay_ms();
                tokio::time::sleep(Duration::from_millis(backoff)).await;
            }
        }

        // ---- 2) 按牌子对应的直播间发弹幕 / 点赞 ----
        // 弹幕默认只在未开播时发送（开播时跳过），点赞只在开播时有效。
        let mut danmaku_ok = 0usize;
        let mut danmaku_skip = 0usize;
        let mut like_ok = 0usize;
        let mut like_skip = 0usize;

        if cfg.danmaku_enabled && intimacy.is_empty() {
            self.log(
                account_id,
                TaskKind::LiveMedal.as_str(),
                LogLevel::Skipped,
                "所选粉丝牌今日亲密度已满，跳过弹幕",
            );
        }
        if cfg.live_like_enabled && intimacy.is_empty() {
            self.log(
                account_id,
                TaskKind::LiveMedal.as_str(),
                LogLevel::Skipped,
                "所选粉丝牌今日亲密度已满，跳过点赞",
            );
        }

        let rooms = Self::medal_rooms(&intimacy);
        if !intimacy.is_empty() {
            let day = local_day_key(&cfg.timezone)?;
            let progress =
                crate::store::live_medal::progress_for_day(&self.store, account_id, &day)?;
            let mut liked_done: HashMap<u64, bool> = HashMap::new();
            let mut danmaku_done: HashMap<u64, bool> = HashMap::new();
            for item in progress {
                let medal_id = u64::try_from(item.medal_id).unwrap_or(0);
                liked_done.insert(medal_id, item.liked);
                danmaku_done.insert(medal_id, item.danmaku);
            }
            let mut remaining_rooms = 0usize;
            for (idx, room) in rooms.iter().enumerate() {
                let want_danmaku = cfg.danmaku_enabled
                    && room
                        .medal_ids
                        .iter()
                        .any(|medal_id| !danmaku_done.get(medal_id).copied().unwrap_or(false));
                let want_like = cfg.live_like_enabled
                    && room
                        .medal_ids
                        .iter()
                        .any(|medal_id| !liked_done.get(medal_id).copied().unwrap_or(false));
                if !want_danmaku && !want_like {
                    continue;
                }
                remaining_rooms += 1;

                let need_status = want_like || (want_danmaku && cfg.danmaku_only_when_offline);
                let mut live_status: Option<i64> = None;
                if need_status {
                    match self.client.live_room_status(room.room_id).await {
                        Ok(status) => live_status = Some(status),
                        Err(err) if matches!(err, AppError::Relogin(_)) => {
                            self.log(
                                account_id,
                                TaskKind::LiveMedal.as_str(),
                                LogLevel::Failed,
                                format!(
                                    "查询直播间 {}（{}）开播状态失败：{err}",
                                    room.room_id, room.anchor
                                ),
                            );
                            return Err(err);
                        }
                        Err(err) => {
                            self.log(
                                account_id,
                                TaskKind::LiveMedal.as_str(),
                                LogLevel::Skipped,
                                format!(
                                    "查询直播间 {}（{}）开播状态失败，暂不发送：{err}",
                                    room.room_id, room.anchor
                                ),
                            );
                            pending = true;
                            if want_danmaku {
                                danmaku_skip += 1;
                            }
                            if want_like {
                                like_skip += 1;
                            }
                            if idx + 1 < rooms.len() && cfg.room_interval_ms > 0 {
                                tokio::time::sleep(Duration::from_millis(cfg.room_interval_ms))
                                    .await;
                            }
                            continue;
                        }
                    }
                }
                let is_live = live_status == Some(1);

                if want_danmaku {
                    if cfg.danmaku_only_when_offline && is_live {
                        self.log(
                            account_id,
                            TaskKind::LiveMedal.as_str(),
                            LogLevel::Skipped,
                            format!(
                                "直播间 {}（{}）正在直播，已开启仅未开播发送弹幕，跳过",
                                room.room_id, room.anchor
                            ),
                        );
                        danmaku_skip += 1;
                        pending = true;
                    } else {
                        match self.room_danmaku(account_id, cookie, cfg, room).await? {
                            RoomStep::Done => {
                                danmaku_ok += 1;
                                mark_live_medal(
                                    &self.store,
                                    account_id,
                                    &day,
                                    &room.medal_ids,
                                    false,
                                    true,
                                );
                                for medal_id in &room.medal_ids {
                                    danmaku_done.insert(*medal_id, true);
                                }
                            }
                            RoomStep::Rejected => {
                                danmaku_skip += 1;
                                mark_live_medal(
                                    &self.store,
                                    account_id,
                                    &day,
                                    &room.medal_ids,
                                    false,
                                    true,
                                );
                                for medal_id in &room.medal_ids {
                                    danmaku_done.insert(*medal_id, true);
                                }
                            }
                            RoomStep::Skipped => danmaku_skip += 1,
                        }
                    }
                }

                if want_like {
                    if !is_live {
                        self.log(
                            account_id,
                            TaskKind::LiveMedal.as_str(),
                            LogLevel::Skipped,
                            format!(
                                "直播间 {}（{}）未开播，点赞等待补点",
                                room.room_id, room.anchor
                            ),
                        );
                        like_skip += 1;
                        pending = true;
                    } else {
                        match self.room_like(account_id, cookie, cfg, room).await? {
                            RoomStep::Done => {
                                like_ok += 1;
                                mark_live_medal(
                                    &self.store,
                                    account_id,
                                    &day,
                                    &room.medal_ids,
                                    true,
                                    false,
                                );
                                for medal_id in &room.medal_ids {
                                    liked_done.insert(*medal_id, true);
                                }
                            }
                            RoomStep::Rejected | RoomStep::Skipped => like_skip += 1,
                        }
                    }
                }

                if idx + 1 < rooms.len() && cfg.room_interval_ms > 0 {
                    tokio::time::sleep(Duration::from_millis(cfg.room_interval_ms)).await;
                }
            }
            if remaining_rooms == 0
                && !rooms.is_empty()
                && (cfg.danmaku_enabled || cfg.live_like_enabled)
            {
                self.log(
                    account_id,
                    TaskKind::LiveMedal.as_str(),
                    LogLevel::Success,
                    "粉丝牌动作今日已完成，无待补点",
                );
                return Ok((StepOutcome::Success, false));
            }
        }

        // ---- 3) 汇总 ----
        let mut parts = Vec::new();
        if !targets.is_empty() && lit_ok > 0 {
            parts.push(format!("佩戴接口成功 {lit_ok} 个"));
        }
        if lit_failed > 0 {
            parts.push(format!("佩戴失败 {lit_failed} 个"));
        }
        if cfg.danmaku_enabled {
            parts.push(format!(
                "弹幕 {danmaku_ok} 个直播间，跳过 {danmaku_skip} 个"
            ));
        }
        if cfg.live_like_enabled {
            parts.push(format!("点赞 {like_ok} 个直播间，跳过 {like_skip} 个"));
        }

        if pending {
            self.log(
                account_id,
                TaskKind::LiveMedal.as_str(),
                LogLevel::Skipped,
                format!(
                    "粉丝牌待补点：{}；等待开播或状态恢复后重试",
                    parts.join("；")
                ),
            );
            return Ok((StepOutcome::Skipped, true));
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
            return Ok((StepOutcome::Skipped, false));
        }

        self.log(
            account_id,
            TaskKind::LiveMedal.as_str(),
            LogLevel::Success,
            format!("粉丝牌任务完成：{}", parts.join("；")),
        );
        Ok((StepOutcome::Success, false))
    }

    /// 从粉丝牌里取出**去重后**的直播间列表（roomid = 0 的牌子没有可用直播间）。
    fn medal_rooms(medals: &[LiveMedalItem]) -> Vec<MedalRoom> {
        let mut out: Vec<MedalRoom> = Vec::new();
        for m in medals {
            if m.roomid == 0 {
                continue;
            }
            if let Some(existing) = out.iter_mut().find(|room| room.room_id == m.roomid) {
                if !existing.medal_ids.contains(&m.medal_id) {
                    existing.medal_ids.push(m.medal_id);
                }
                continue;
            }
            out.push(MedalRoom {
                room_id: m.roomid,
                anchor_uid: m.target_id,
                anchor: m.anchor_name().to_string(),
                medal_ids: vec![m.medal_id],
            });
        }
        out
    }

    /// 给单个直播间发弹幕；明确的上游拒绝也记为当天已完成，避免后续时段反复碰撞。
    async fn room_danmaku(
        &self,
        account_id: i64,
        cookie: &CookieJar,
        cfg: &RunConfig,
        room: &MedalRoom,
    ) -> AppResult<RoomStep> {
        let text = if cfg.danmaku_text.trim().is_empty() {
            "签到"
        } else {
            cfg.danmaku_text.trim()
        };
        let times = cfg
            .danmaku_count
            .clamp(1, crate::config::MAX_LIVE_DANMAKU_COUNT);
        let mut sent_in_room = 0u32;
        let mut rejected = false;
        for n in 0..times {
            match self.client.send_danmaku(cookie, room.room_id, text).await {
                Ok(()) => sent_in_room += 1,
                Err(err) => {
                    if matches!(err, AppError::Relogin(_)) {
                        self.log(
                            account_id,
                            TaskKind::LiveMedal.as_str(),
                            LogLevel::Failed,
                            format!("发送弹幕停在直播间 {}：{err}", room.room_id),
                        );
                        return Err(err);
                    }
                    rejected = true;
                    let reason = danmaku_skip_reason_from(&err);
                    self.log(
                        account_id,
                        TaskKind::LiveMedal.as_str(),
                        LogLevel::Skipped,
                        format!("跳过直播间 {}（{}）：{reason}", room.room_id, room.anchor),
                    );
                    break;
                }
            }
            if n + 1 < times && cfg.room_interval_ms > 0 {
                tokio::time::sleep(Duration::from_millis(cfg.room_interval_ms.max(1_500))).await;
            }
        }
        if sent_in_room > 0 {
            self.log(
                account_id,
                TaskKind::LiveMedal.as_str(),
                LogLevel::Info,
                format!(
                    "已在「{}」的直播间 {} 发送 {sent_in_room}/{times} 条弹幕",
                    room.anchor, room.room_id
                ),
            );
            return Ok(RoomStep::Done);
        }
        if rejected {
            return Ok(RoomStep::Rejected);
        }
        Ok(RoomStep::Skipped)
    }

    /// 给单个直播间点赞；点赞接口文档缺失，失败一律按跳过处理，不记进度。
    async fn room_like(
        &self,
        account_id: i64,
        cookie: &CookieJar,
        cfg: &RunConfig,
        room: &MedalRoom,
    ) -> AppResult<RoomStep> {
        let target_likes = cfg
            .live_like_count
            .clamp(1, crate::config::MAX_LIVE_LIKE_COUNT);
        let batches = like_batches(target_likes);
        let mut liked_total = 0u32;
        let mut failed = false;
        for (b_idx, &clicks) in batches.iter().enumerate() {
            match self
                .client
                .like_report(cookie, room.room_id, room.anchor_uid, clicks)
                .await
            {
                Ok(()) => liked_total += clicks,
                Err(err) => {
                    if matches!(err, AppError::Relogin(_)) {
                        self.log(
                            account_id,
                            TaskKind::LiveMedal.as_str(),
                            LogLevel::Failed,
                            format!("点赞停在直播间 {}：{err}", room.room_id),
                        );
                        return Err(err);
                    }
                    failed = true;
                    self.log(
                        account_id,
                        TaskKind::LiveMedal.as_str(),
                        LogLevel::Skipped,
                        format!("点赞跳过直播间 {}（{}）：{err}", room.room_id, room.anchor),
                    );
                    break;
                }
            }
            if b_idx + 1 < batches.len() && cfg.room_interval_ms > 0 {
                tokio::time::sleep(Duration::from_millis(cfg.room_interval_ms)).await;
            }
        }
        if !failed && liked_total >= target_likes {
            self.log(
                account_id,
                TaskKind::LiveMedal.as_str(),
                LogLevel::Info,
                format!(
                    "已给「{}」的直播间 {} 点赞 {liked_total} 次",
                    room.anchor, room.room_id
                ),
            );
            return Ok(RoomStep::Done);
        }
        Ok(RoomStep::Skipped)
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

/// 配置时区下的本地自然日（YYYY-MM-DD），进度按它分桶。
fn local_day_key(timezone: &str) -> AppResult<String> {
    let tz = crate::config::parse_tz(timezone)?;
    Ok(chrono::Utc::now()
        .with_timezone(&tz)
        .format("%Y-%m-%d")
        .to_string())
}

/// 写粉丝牌当天进度；写失败只告警，不影响已经完成的动作。
fn mark_live_medal(
    store: &Store,
    account_id: i64,
    day: &str,
    medal_ids: &[u64],
    liked: bool,
    danmaku: bool,
) {
    for medal_id in medal_ids {
        if let Err(err) =
            crate::store::live_medal::mark(store, account_id, day, *medal_id, liked, danmaku)
        {
            tracing::warn!(account_id, medal_id, error = %err, "记录粉丝牌当天进度失败");
        }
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

const MAX_COIN_VIDEO_ATTEMPTS: usize = 10;

/// 佩戴粉丝勋章遇到上游超时时最多尝试的次数（首次 + 1 次重试）。
const WEAR_MAX_ATTEMPTS: u32 = 2;

/// 是否为可重试的瞬时上游错误（-504 服务调用超时、HTTP 请求超时）。
///
/// 登录失效（`Relogin`）、参数错误、风控等都不算瞬时错误：它们重试也没用，
/// 必须按原逻辑处理（`Relogin` 直接上抛让账号标成需要重新登录）。
fn is_transient_wear_error(err: &AppError) -> bool {
    match err {
        AppError::Upstream(msg) => msg.contains("-504") || msg.contains("请求超时"),
        _ => false,
    }
}

/// 从上游错误里取出 B 站业务码（投币用它区分 34005/86002）。
fn coin_error_code(err: &AppError) -> Option<i64> {
    match err {
        AppError::Upstream(msg) => msg
            .split_whitespace()
            .find_map(|t| t.trim_end_matches(':').parse::<i64>().ok()),
        _ => None,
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
            video_bvid: "BV1xx411c7mD".to_string(),
            coin_max_count: 5,
            unfollow_uids: String::new(),
            danmaku_enabled: false,
            danmaku_only_when_offline: true,
            danmaku_text: String::new(),
            danmaku_count: 1,
            live_like_enabled: false,
            live_like_count: 30,
            medal_whitelist_uids: String::new(),
            medal_blacklist_uids: String::new(),
            medal_skip_level: 0,
            room_interval_ms: 0,
            retry_enabled: true,
            retry_interval_mins: 20,
            retry_until: "23:30".to_string(),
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
    fn coin_error_code_detection() {
        assert_eq!(
            coin_error_code(&AppError::Upstream("/x: 34005 超过限制".into())),
            Some(34005)
        );
        assert_eq!(
            coin_error_code(&AppError::Upstream("/x: 86002 已投过".into())),
            Some(86002)
        );
        assert_eq!(
            coin_error_code(&AppError::Upstream("/x: -403 账号异常".into())),
            Some(-403)
        );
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
            live_medal_pending: false,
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
