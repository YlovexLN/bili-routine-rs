//! 调度与事件总线。
//!
//! * [`EventBus`]：任务 → WebUI 的广播通道，SSE 从这里取事件；用 `broadcast` 实现，
//!   发送端永远不会因为某个浏览器标签页慢而阻塞任务执行。
//! * [`Scheduler`]：按 Cron 触发每日任务，Cron 时区由配置的 `TZ` 决定。

pub mod event;
pub mod runner;

pub use event::{EventBus, EventEnvelope, EventKind, LogEvent};
pub use runner::{RunHandle, RunningTask, Scheduler, SchedulerStatus};

use crate::error::{AppError, AppResult};

/// 把 WebUI 传来的 5 段 Cron 交给 `tokio-cron-scheduler` 的解析器校验。
pub fn validate_cron(expression: &str) -> AppResult<()> {
    use tokio_cron_scheduler::Job;
    let six = to_six_field(expression)?;
    Job::new_async_tz(&six, chrono_tz::UTC, |_uuid, _lock| Box::pin(async {}))
        .map(|_| ())
        .map_err(|e| AppError::BadRequest(format!("Cron 表达式无效：{e}")))
}

/// 把 5 段 Cron 转成 `tokio-cron-scheduler` 需要的 6 段（补秒字段）。
pub fn to_six_field(expression: &str) -> AppResult<String> {
    let trimmed = expression.trim();
    if trimmed.split_whitespace().count() != 5 {
        return Err(AppError::BadRequest("Cron 表达式必须是 5 段".into()));
    }
    Ok(format!("0 {trimmed}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn valid_cron_passes() {
        assert!(validate_cron("0 9 * * *").is_ok());
        assert!(validate_cron("30 7 * * 1-5").is_ok());
        assert!(validate_cron("*/15 * * * *").is_ok());
    }

    #[test]
    fn invalid_cron_rejected() {
        assert!(validate_cron("").is_err());
        assert!(validate_cron("0 9 * *").is_err());
        assert!(validate_cron("99 99 * * *").is_err());
    }

    #[test]
    fn converts_to_six_fields() {
        assert_eq!(to_six_field("0 9 * * *").unwrap(), "0 0 9 * * *");
        assert!(to_six_field("0 9 * *").is_err());
    }
}
