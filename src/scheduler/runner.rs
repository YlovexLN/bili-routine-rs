//! 调度器：按 Cron 触发所有启用账号，支持运行中抑制重复触发、手动运行不排队。

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use chrono::Timelike;
use serde::Serialize;
use tokio::sync::Mutex as AsyncMutex;
use tokio_cron_scheduler::{Job, JobScheduler};

use crate::config::{parse_extra_run_times, parse_hhmm, Settings, MAX_RETRIES_LIMIT};
use crate::error::{AppError, AppResult};
use crate::scheduler::{to_six_field, EventBus, EventKind};
use crate::store::{self, AccountStatus, RunTrigger};
use crate::tasks::{RunConfig, RunScope, RunSummary, TaskRunner};

/// 运行中的账号集合：防止手动与定时任务同时跑同一个账号。
#[derive(Default)]
pub struct RunningSet {
    inner: Mutex<HashMap<i64, RunScope>>,
}

impl RunningSet {
    pub fn try_begin(&self, id: i64, scope: RunScope) -> bool {
        let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        if guard.contains_key(&id) {
            return false;
        }
        guard.insert(id, scope);
        true
    }

    pub fn end(&self, id: i64) {
        let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        guard.remove(&id);
    }

    pub fn contains(&self, id: i64) -> bool {
        let guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        guard.contains_key(&id)
    }

    pub fn snapshot(&self) -> Vec<i64> {
        let guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        let mut ids: Vec<i64> = guard.keys().copied().collect();
        ids.sort_unstable();
        ids
    }

    /// 正在运行的任务（按账号），供任务页只点亮对应的那一行。
    pub fn tasks(&self) -> Vec<RunningTask> {
        let guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        let mut items: Vec<RunningTask> = guard
            .iter()
            .map(|(account_id, scope)| RunningTask {
                account_id: *account_id,
                task: match scope {
                    RunScope::All => None,
                    other => Some(other.label().to_string()),
                },
            })
            .collect();
        items.sort_by_key(|item| item.account_id);
        items
    }
}

/// 一条正在运行的任务记录：整轮运行时 task 字段为 None。
#[derive(Debug, Clone, Serialize)]
pub struct RunningTask {
    pub account_id: i64,
    pub task: Option<String>,
}

/// 一次手动/定时运行的句柄。
#[derive(Debug, Clone, Serialize)]
pub struct RunHandle {
    pub account_id: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub task: Option<String>,
    pub accepted: bool,
    pub message: String,
}

/// 调度器状态快照，供 `/api/tasks/status` 与页面展示。
#[derive(Debug, Clone, Serialize)]
pub struct SchedulerStatus {
    pub enabled: bool,
    pub cron: String,
    pub timezone: String,
    pub next_run: Option<String>,
    pub running_accounts: Vec<i64>,
    /// 每个账号当前运行的任务；task 为 null 表示整轮运行。
    pub running_tasks: Vec<RunningTask>,
}

#[derive(Clone)]
pub struct Scheduler {
    runner: TaskRunner,
    store: Arc<store::Store>,
    bus: EventBus,
    running: Arc<RunningSet>,
    state: Arc<AsyncMutex<Option<JobScheduler>>>,
    job_id: Arc<AsyncMutex<Option<uuid::Uuid>>>,
    cron: Arc<AsyncMutex<String>>,
    tz: chrono_tz::Tz,
    concurrency: usize,
    notifier: Option<crate::notify::Notifier>,
    retry_tokens: Arc<Mutex<HashMap<i64, u64>>>,
    next_retry_token: Arc<AtomicU64>,
}

impl Scheduler {
    pub fn new(
        runner: TaskRunner,
        store: Arc<store::Store>,
        bus: EventBus,
        tz: chrono_tz::Tz,
        concurrency: usize,
        notifier: Option<crate::notify::Notifier>,
    ) -> Self {
        Self {
            runner,
            store,
            bus,
            running: Arc::new(RunningSet::default()),
            state: Arc::new(AsyncMutex::new(None)),
            job_id: Arc::new(AsyncMutex::new(None)),
            cron: Arc::new(AsyncMutex::new(String::new())),
            tz,
            concurrency: concurrency.max(1),
            notifier,
            retry_tokens: Arc::new(Mutex::new(HashMap::new())),
            next_retry_token: Arc::new(AtomicU64::new(0)),
        }
    }

    /// 推送一次运行汇总（未配置任何渠道时是空操作）。
    ///
    /// 优先从最新 `config.toml` 的 `[notify]` 构造，保证 WebUI 保存后无需重启即热生效；
    /// 若配置未启用渠道则回退到构造时注入的 notifier（测试或旧环境变量场景）。
    async fn notify_summary(&self, trigger: RunTrigger, summaries: &[RunSummary]) {
        if summaries.is_empty() {
            return;
        }
        let configured = match Settings::load() {
            Ok(settings) => match crate::notify::Notifier::from_config(&settings.notify) {
                Ok(opt) => opt,
                Err(err) => {
                    tracing::warn!(error = %err, "解析推送配置失败，本次跳过推送");
                    None
                }
            },
            Err(_) => None,
        };
        let fallback = self.notifier.clone();
        let Some(notifier) = configured.or(fallback) else {
            return;
        };
        let notice = summary_notice(trigger, summaries);
        for result in notifier.send(&notice).await {
            if result.ok {
                tracing::info!(channel = result.channel, "推送成功");
            } else {
                tracing::warn!(channel = result.channel, detail = %result.detail, "推送未成功");
            }
        }
    }

    pub fn running(&self) -> &Arc<RunningSet> {
        &self.running
    }

    pub async fn status(&self) -> SchedulerStatus {
        let cron = self.cron.lock().await.clone();
        let job_id = *self.job_id.lock().await;
        let mut guard = self.state.lock().await;
        let enabled = guard.is_some();
        let next_run = match (guard.as_mut(), job_id) {
            (Some(sched), Some(id)) => sched
                .next_tick_for_job(id)
                .await
                .ok()
                .flatten()
                .map(|t| t.to_rfc3339()),
            _ => None,
        };
        SchedulerStatus {
            enabled,
            cron,
            timezone: self.tz.name().to_string(),
            next_run,
            running_accounts: self.running.snapshot(),
            running_tasks: self.running.tasks(),
        }
    }

    /// 启动或重载调度。`schedule.enabled=false` 时只停掉定时任务。
    pub async fn reload(&self, settings: &Settings) -> AppResult<()> {
        let enabled = settings.schedule.enabled;
        let cron = settings.schedule.cron.as_str();
        {
            let mut guard = self.state.lock().await;
            if let Some(mut sched) = guard.take() {
                sched.shutdown().await.ok();
            }
            *self.cron.lock().await = cron.to_string();
        }

        if !enabled {
            self.bus
                .publish(EventKind::SchedulerChanged, "定时调度已停用".to_string());
            return Ok(());
        }

        let six = to_six_field(cron)?;
        let sched = JobScheduler::new()
            .await
            .map_err(|e| AppError::Config(format!("初始化调度器失败：{e}")))?;
        let this = self.clone();
        let job = Job::new_async_tz(&six, self.tz, move |_uuid, _lock| {
            let this = this.clone();
            Box::pin(async move {
                this.run_all(RunTrigger::Schedule).await;
            })
        })
        .map_err(|e| AppError::BadRequest(format!("Cron 表达式无效：{e}")))?;
        let job_id = sched
            .add(job)
            .await
            .map_err(|e| AppError::Config(format!("注册定时任务失败：{e}")))?;
        for extra in extra_run_crons(settings)? {
            let this = self.clone();
            let job = Job::new_async_tz(&extra, self.tz, move |_uuid, _lock| {
                let this = this.clone();
                Box::pin(async move {
                    this.run_all_scoped(RunTrigger::Schedule, RunScope::LiveMedal)
                        .await;
                })
            })
            .map_err(|e| AppError::BadRequest(format!("Cron 表达式无效：{e}")))?;
            sched
                .add(job)
                .await
                .map_err(|e| AppError::Config(format!("注册补跑定时任务失败：{e}")))?;
        }
        sched
            .start()
            .await
            .map_err(|e| AppError::Config(format!("启动调度器失败：{e}")))?;

        *self.job_id.lock().await = Some(job_id);
        *self.state.lock().await = Some(sched);
        self.bus.publish(
            EventKind::SchedulerChanged,
            format!("定时调度已启用（{cron}，时区 {}）", self.tz.name()),
        );
        Ok(())
    }

    pub async fn shutdown(&self) {
        let mut guard = self.state.lock().await;
        if let Some(mut sched) = guard.take() {
            sched.shutdown().await.ok();
        }
    }

    /// 每次运行都重新读配置，保证 WebUI 上改完立刻生效。
    /// 返回值带 `max_retries`：重试策略同样随配置热生效。
    fn run_config(&self) -> AppResult<(RunConfig, u32)> {
        let settings = Settings::load()?;
        let max_retries = settings.schedule.max_retries.min(MAX_RETRIES_LIMIT);
        Ok((run_config_from(&settings), max_retries))
    }

    /// 串行跑所有启用账号（受全局并发信号量限制）。失败不 panic。
    pub async fn run_all(&self, trigger: RunTrigger) {
        self.run_all_scoped(trigger, RunScope::All).await;
    }

    /// 按任务范围跑所有启用账号；额外补跑时间点只跑 `LiveMedal`，不推送汇总。
    pub async fn run_all_scoped(&self, trigger: RunTrigger, scope: RunScope) {
        let accounts = match store::account::enabled(&self.store) {
            Ok(list) => list,
            Err(err) => {
                tracing::warn!(error = %err, "读取账号列表失败");
                self.bus
                    .publish(EventKind::Error, format!("读取账号列表失败：{err}"));
                return;
            }
        };
        if accounts.is_empty() {
            self.bus
                .publish(EventKind::TaskLog, "没有启用的账号".to_string());
            return;
        }
        let (cfg, max_retries) = match self.run_config() {
            Ok(pair) => pair,
            Err(err) => {
                self.bus
                    .publish(EventKind::Error, format!("读取设置失败：{err}"));
                return;
            }
        };
        self.bus.publish(
            EventKind::TaskLog,
            format!("开始 {} 个账号的每日任务", accounts.len()),
        );

        let mut joins = Vec::new();
        let limiter = Arc::new(tokio::sync::Semaphore::new(self.concurrency));
        for account in accounts {
            if !self.running.try_begin(account.id, scope) {
                continue;
            }
            let this = self.clone();
            let cfg = cfg.clone();
            let permit = match limiter.clone().acquire_owned().await {
                Ok(permit) => permit,
                Err(_) => {
                    this.running.end(account.id);
                    break;
                }
            };
            joins.push(tokio::spawn(async move {
                let _permit = permit;
                let result = this
                    .run_one(account.id, cfg, trigger, max_retries, scope)
                    .await;
                this.running.end(account.id);
                result
            }));
        }
        let mut summaries = Vec::new();
        for join in joins {
            match join.await {
                Ok(Ok(summary)) => summaries.push(summary),
                Ok(Err(err)) => tracing::warn!(error = %err, "任务执行失败"),
                Err(err) => tracing::warn!(error = %err, "任务线程异常"),
            }
        }
        if scope == RunScope::All {
            self.notify_summary(trigger, &summaries).await;
        }
    }

    /// 触发单个账号。已在运行则拒绝（返回 accepted=false），避免重复投币等浪费。
    pub async fn run_now(&self, account_id: i64, trigger: RunTrigger) -> AppResult<RunHandle> {
        self.run_now_scoped(account_id, RunScope::All, trigger)
            .await
    }

    /// 按任务范围触发单个账号；scope 为 All 时跑整轮。
    pub async fn run_now_scoped(
        &self,
        account_id: i64,
        scope: RunScope,
        trigger: RunTrigger,
    ) -> AppResult<RunHandle> {
        let account = store::account::get(&self.store, account_id)?
            .ok_or_else(|| AppError::NotFound("账号不存在".into()))?;
        if !account.enabled {
            return Ok(RunHandle {
                account_id,
                task: task_label(scope),
                accepted: false,
                message: "账号已禁用，未运行".to_string(),
            });
        }
        if !self.running.try_begin(account_id, scope) {
            return Ok(RunHandle {
                account_id,
                task: task_label(scope),
                accepted: false,
                message: "该账号正在运行中".to_string(),
            });
        }
        let (cfg, max_retries) = match self.run_config() {
            Ok(pair) => pair,
            Err(err) => {
                self.running.end(account_id);
                return Err(err);
            }
        };
        let this = self.clone();
        tokio::spawn(async move {
            let result = this
                .run_one(account_id, cfg, trigger, max_retries, scope)
                .await;
            this.running.end(account_id);
            match result {
                Ok(summary) => this.notify_summary(trigger, &[summary]).await,
                Err(err) => tracing::warn!(error = %err, account_id, "手动运行失败"),
            }
        });
        Ok(RunHandle {
            account_id,
            task: task_label(scope),
            accepted: true,
            message: "已开始运行".to_string(),
        })
    }

    async fn run_one(
        &self,
        account_id: i64,
        cfg: RunConfig,
        trigger: RunTrigger,
        max_retries: u32,
        scope: RunScope,
    ) -> AppResult<RunSummary> {
        let mut summary = self.run_attempt(account_id, &cfg, trigger, scope).await?;
        let mut attempt = 0;
        // 只有「整体失败」才重试：partial 说明已经做成了事，再跑一遍意义不大且可能重复请求；
        // relogin 说明 Cookie 已失效，重试也只会再失败一次。
        while summary.status == AccountStatus::Failed && attempt < max_retries {
            attempt += 1;
            let current = store::account::get(&self.store, account_id)?
                .ok_or_else(|| AppError::NotFound("账号不存在".into()))?;
            let message = format!(
                "{} 第 {}/{} 次重试（上次：{}）",
                current.name, attempt, max_retries, summary.message
            );
            store::logs::insert(
                &self.store,
                Some(account_id),
                "run",
                store::LogLevel::Info,
                &message,
            )?;
            self.bus.publish(EventKind::TaskLog, message);
            summary = self.run_attempt(account_id, &cfg, trigger, scope).await?;
        }
        if summary.live_medal_pending && cfg.retry_enabled {
            self.spawn_live_medal_retry(account_id).await;
        }
        Ok(summary)
    }

    async fn run_attempt(
        &self,
        account_id: i64,
        cfg: &RunConfig,
        trigger: RunTrigger,
        scope: RunScope,
    ) -> AppResult<RunSummary> {
        let _permit = self.runner.acquire().await?;
        let cancelled = AtomicBool::new(false);
        let summary = self
            .runner
            .run_account_scoped(account_id, cfg, trigger, &cancelled, scope)
            .await?;
        if summary.status == AccountStatus::Relogin {
            self.bus.publish(
                EventKind::Error,
                format!("{} 的登录已失效，请重新扫码", summary.account_name),
            );
        }
        Ok(summary)
    }

    /// 当前补点令牌是否仍有效（新补点会覆盖旧令牌）。
    fn retry_token_current(&self, account_id: i64, token: u64) -> bool {
        let guard = self.retry_tokens.lock().unwrap_or_else(|e| e.into_inner());
        guard.get(&account_id).copied() == Some(token)
    }

    /// 进程内补点循环：未开播导致的 pending 会按配置间隔重跑 `live_medal`，直到完成或过窗口。
    async fn spawn_live_medal_retry(&self, account_id: i64) {
        let token = self.next_retry_token.fetch_add(1, Ordering::Relaxed) + 1;
        {
            let mut guard = self.retry_tokens.lock().unwrap_or_else(|e| e.into_inner());
            guard.insert(account_id, token);
        }
        let this = self.clone();
        tokio::spawn(async move {
            loop {
                if !this.retry_token_current(account_id, token) {
                    return;
                }
                let settings = match Settings::load() {
                    Ok(settings) => settings,
                    Err(err) => {
                        tracing::warn!(error = %err, account_id, "读取配置失败，停止粉丝牌补点");
                        break;
                    }
                };
                let live_medal = &settings.tasks.live_medal;
                if !live_medal.enabled || !live_medal.retry_enabled {
                    break;
                }
                if !retry_window_open(&settings.timezone, &live_medal.retry_until) {
                    break;
                }
                let interval = live_medal.retry_interval_mins.clamp(
                    crate::config::MIN_LIVE_MEDAL_RETRY_INTERVAL_MINS,
                    crate::config::MAX_LIVE_MEDAL_RETRY_INTERVAL_MINS,
                ) as u64;
                tokio::time::sleep(std::time::Duration::from_secs(interval * 60)).await;
                if !this.retry_token_current(account_id, token) {
                    return;
                }
                let settings = match Settings::load() {
                    Ok(settings) => settings,
                    Err(err) => {
                        tracing::warn!(error = %err, account_id, "读取配置失败，停止粉丝牌补点");
                        break;
                    }
                };
                let live_medal = &settings.tasks.live_medal;
                if !live_medal.enabled || !live_medal.retry_enabled {
                    break;
                }
                if !retry_window_open(&settings.timezone, &live_medal.retry_until) {
                    break;
                }
                if !this.running.try_begin(account_id, RunScope::LiveMedal) {
                    continue;
                }
                let cfg = run_config_from(&settings);
                let result = this
                    .run_attempt(account_id, &cfg, RunTrigger::Schedule, RunScope::LiveMedal)
                    .await;
                this.running.end(account_id);
                match result {
                    Ok(summary) if !summary.live_medal_pending => break,
                    Ok(_) => continue,
                    Err(err) => {
                        tracing::warn!(error = %err, account_id, "粉丝牌自动补点失败");
                        break;
                    }
                }
            }
            let mut guard = this.retry_tokens.lock().unwrap_or_else(|e| e.into_inner());
            if guard.get(&account_id).copied() == Some(token) {
                guard.remove(&account_id);
            }
        });
    }

    /// 启动时按当前配置起调度。
    pub async fn bootstrap(&self, settings: &Settings) -> AppResult<()> {
        self.reload(settings).await
    }
}

/// 整轮运行的 RunHandle 不带 task；单任务运行带上任务 id。
fn task_label(scope: RunScope) -> Option<String> {
    match scope {
        RunScope::All => None,
        other => Some(other.label().to_string()),
    }
}

/// 账号状态的中文标签，用于推送正文。
fn status_label(status: AccountStatus) -> &'static str {
    match status {
        AccountStatus::Success => "全部完成",
        AccountStatus::Partial => "部分完成",
        AccountStatus::Failed => "失败",
        AccountStatus::Relogin => "需要重新登录",
    }
}

/// 运行汇总推送：项目英文名作为标题，正文按运行类型与账号分块排版。
fn summary_notice(trigger: RunTrigger, summaries: &[RunSummary]) -> crate::notify::Notice {
    let trigger_label = match trigger {
        RunTrigger::Manual => "手动运行",
        RunTrigger::Schedule => "定时运行",
    };
    let mut body = format!("{trigger_label} · {} 个账号", summaries.len());
    for (index, summary) in summaries.iter().enumerate() {
        body.push_str(&format!(
            "\n\n{}. {}\n   结果：{}\n   详情：{}",
            index + 1,
            summary.account_name,
            status_label(summary.status),
            summary.message,
        ));
    }
    crate::notify::Notice::new("bili-routine-rs", body)
}

/// 把 `config.toml` 里的任务分组展开成执行器需要的扁平参数。
pub fn run_config_from(settings: &Settings) -> RunConfig {
    let t = &settings.tasks;
    RunConfig {
        delay_min_ms: settings.network.delay_min_secs * 1_000,
        delay_max_ms: settings.network.delay_max_secs * 1_000,
        timezone: settings.timezone.clone(),
        watch_duration_secs: t.daily.watch_duration_secs,
        watch_step_secs: t.daily.watch_step_secs,
        watch_max_steps: t.daily.watch_max_steps,
        video_bvid: t.daily.video_bvid.clone(),
        coin_max_count: t.daily.coin_max_count,
        unfollow_uids: t.unfollow.uids.clone(),
        danmaku_enabled: t.live_medal.danmaku,
        danmaku_text: t.live_medal.danmaku_text.clone(),
        danmaku_count: t.live_medal.danmaku_count,
        live_like_enabled: t.live_medal.like,
        live_like_count: t.live_medal.like_count,
        medal_whitelist_uids: t.live_medal.whitelist_uids.clone(),
        medal_blacklist_uids: t.live_medal.blacklist_uids.clone(),
        medal_skip_level: t.live_medal.skip_level,
        room_interval_ms: t.live_medal.room_interval_ms,
        danmaku_only_when_offline: t.live_medal.danmaku_only_when_offline,
        retry_enabled: t.live_medal.retry_enabled,
        retry_interval_mins: t.live_medal.retry_interval_mins,
        retry_until: t.live_medal.retry_until.clone(),
        charge_up_mid: t.charge.up_mid,
        charge_bp_num: t.charge.bp_num,
        tasks: t.switches(),
    }
}

/// 额外补跑时间点生成的 5 段 Cron；开关关闭或时间点为空时返回空列表。
fn extra_run_crons(settings: &Settings) -> AppResult<Vec<String>> {
    let live_medal = &settings.tasks.live_medal;
    if !live_medal.enabled || !live_medal.extra_runs_enabled {
        return Ok(Vec::new());
    }
    Ok(parse_extra_run_times(&live_medal.extra_run_times)?
        .into_iter()
        .map(|(hour, minute)| format!("0 {minute} {hour} * * *"))
        .collect())
}

/// 当前配置时区下是否还在补点截止时间之前。
fn retry_window_open(timezone: &str, retry_until: &str) -> bool {
    let Ok(tz) = crate::config::parse_tz(timezone) else {
        return false;
    };
    let Some((until_hour, until_minute)) = parse_hhmm(retry_until) else {
        return false;
    };
    let now = chrono::Utc::now().with_timezone(&tz);
    let now_minutes = now.hour() * 60 + now.minute();
    now_minutes < until_hour * 60 + until_minute
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn running_set_prevents_duplicates() {
        let set = RunningSet::default();
        assert!(set.try_begin(1, RunScope::All));
        assert!(!set.try_begin(1, RunScope::Manga));
        assert!(set.contains(1));
        set.end(1);
        assert!(!set.contains(1));
        assert_eq!(set.snapshot(), Vec::<i64>::new());
    }

    #[test]
    fn running_set_reports_task_scope() {
        let set = RunningSet::default();
        assert!(set.try_begin(1, RunScope::Manga));
        assert!(set.try_begin(2, RunScope::All));
        let tasks = set.tasks();
        assert_eq!(tasks.len(), 2);
        assert_eq!(tasks[0].account_id, 1);
        assert_eq!(tasks[0].task.as_deref(), Some("manga"));
        assert_eq!(tasks[1].account_id, 2);
        assert_eq!(tasks[1].task, None);
    }

    #[test]
    fn extra_run_crons_are_built_only_when_enabled() {
        let mut settings = Settings::default();
        settings.tasks.live_medal.extra_run_times = "10:00,22:30".into();
        let crons = extra_run_crons(&settings).expect("crons");
        assert_eq!(crons, vec!["0 0 10 * * *", "0 30 22 * * *"]);

        settings.tasks.live_medal.extra_runs_enabled = false;
        assert!(extra_run_crons(&settings).expect("crons").is_empty());

        settings.tasks.live_medal.extra_runs_enabled = true;
        settings.tasks.live_medal.enabled = false;
        assert!(extra_run_crons(&settings).expect("crons").is_empty());
    }

    #[test]
    fn summary_notice_uses_project_name_and_account_blocks() {
        let summaries = vec![
            RunSummary {
                account_id: 1,
                account_name: "账号A".into(),
                status: AccountStatus::Partial,
                results: Vec::new(),
                message: "完成 2 项，失败 1 项".into(),
                live_medal_pending: false,
            },
            RunSummary {
                account_id: 2,
                account_name: "账号B".into(),
                status: AccountStatus::Success,
                results: Vec::new(),
                message: "3 项任务完成".into(),
                live_medal_pending: false,
            },
        ];
        let notice = summary_notice(RunTrigger::Schedule, &summaries);
        assert_eq!(notice.title, "bili-routine-rs");
        assert_eq!(
            notice.body,
            "定时运行 · 2 个账号\n\n1. 账号A\n   结果：部分完成\n   详情：完成 2 项，失败 1 项\n\n2. 账号B\n   结果：全部完成\n   详情：3 项任务完成"
        );

        let manual = summary_notice(RunTrigger::Manual, &summaries[..1]);
        assert!(manual.body.starts_with("手动运行 · 1 个账号"));
    }
}
