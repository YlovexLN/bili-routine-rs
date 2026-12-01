//! 事件总线：任务执行 → SSE 推送。

use serde::Serialize;
use tokio::sync::broadcast;

/// 事件类别，用于让前端区分“日志行”和“状态变更提示”。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum EventKind {
    TaskLog,
    RunStarted,
    RunFinished,
    SchedulerChanged,
    Error,
}

impl EventKind {
    pub fn as_str(self) -> &'static str {
        match self {
            EventKind::TaskLog => "task_log",
            EventKind::RunStarted => "run_started",
            EventKind::RunFinished => "run_finished",
            EventKind::SchedulerChanged => "scheduler_changed",
            EventKind::Error => "error",
        }
    }
}

/// 一条任务日志事件（同时推给 SSE 与前端）。
#[derive(Debug, Clone, Serialize)]
pub struct LogEvent {
    pub account_id: Option<i64>,
    pub task_type: String,
    pub status: String,
    pub message: String,
}

/// 推给 SSE 的外层信封。`data` 为 JSON 字符串，前端按需解析。
#[derive(Debug, Clone, Serialize)]
pub struct EventEnvelope {
    pub kind: String,
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub log: Option<LogEvent>,
}

/// 广播总线。容量固定，慢客户端只会丢事件，不会拖慢任务。
#[derive(Clone)]
pub struct EventBus {
    tx: broadcast::Sender<EventEnvelope>,
}

impl Default for EventBus {
    fn default() -> Self {
        Self::new(256)
    }
}

impl EventBus {
    pub fn new(capacity: usize) -> Self {
        let (tx, _rx) = broadcast::channel(capacity.max(1));
        Self { tx }
    }

    pub fn subscribe(&self) -> broadcast::Receiver<EventEnvelope> {
        self.tx.subscribe()
    }

    pub fn publish(&self, kind: EventKind, message: impl Into<String>) -> usize {
        self.tx
            .send(EventEnvelope {
                kind: kind.as_str().to_string(),
                message: crate::redact::scrub(&message.into()),
                log: None,
            })
            .unwrap_or(0)
    }

    pub fn send_log(&self, mut log: LogEvent) -> usize {
        log.message = crate::redact::scrub(&log.message);
        let message = format!("[{}] {}", log.task_type, log.message);
        self.tx
            .send(EventEnvelope {
                kind: EventKind::TaskLog.as_str().to_string(),
                message,
                log: Some(log),
            })
            .unwrap_or(0)
    }

    pub fn receiver_count(&self) -> usize {
        self.tx.receiver_count()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn publish_and_receive() {
        let bus = EventBus::new(8);
        let mut rx = bus.subscribe();
        bus.publish(EventKind::RunStarted, "开始");
        let got = rx.recv().await.expect("event");
        assert_eq!(got.kind, "run_started");
        assert_eq!(got.message, "开始");
    }

    #[tokio::test]
    async fn log_events_are_scrubbed() {
        let bus = EventBus::new(8);
        let mut rx = bus.subscribe();
        bus.send_log(LogEvent {
            account_id: Some(1),
            task_type: "coin".into(),
            status: "info".into(),
            message: "SESSDATA=test-placeholder-value".into(),
        });
        let got = rx.recv().await.expect("event");
        assert!(!got.message.contains("test-placeholder-value"));
        assert!(got.log.is_some());
    }

    #[test]
    fn publish_without_subscribers_is_fine() {
        let bus = EventBus::default();
        assert_eq!(bus.publish(EventKind::Error, "x"), 0);
    }
}
