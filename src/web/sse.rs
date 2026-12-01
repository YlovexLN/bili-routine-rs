//! SSE：把任务日志实时推给浏览器。
//!
//! 实现约定：
//! * 用 `broadcast` 订阅，**不阻塞**任务执行；客户端慢只会丢事件。
//! * 只推送脱敏后的消息（入库前已 scrubbed）。
//! * 心跳每 15 秒一次，避免反代超时断开。

use std::time::Duration;

use axum::extract::State;
use axum::response::sse::{Event, KeepAlive, Sse};
use futures_core::Stream;
use tokio_stream::wrappers::BroadcastStream;
use tokio_stream::StreamExt;

use crate::scheduler::EventEnvelope;
use crate::web::AppState;

/// `GET /api/logs/stream`
pub async fn stream(
    State(state): State<AppState>,
) -> Sse<impl Stream<Item = Result<Event, axum::Error>>> {
    let receiver = state.bus.subscribe();
    let stream = BroadcastStream::new(receiver).filter_map(|result| match result {
        Ok(envelope) => Some(Ok(to_event(&envelope))),
        // 落后者会收到 Lagged，直接跳过即可
        Err(_) => None,
    });

    Sse::new(stream).keep_alive(
        KeepAlive::new()
            .interval(Duration::from_secs(15))
            .text("ping"),
    )
}

fn to_event(envelope: &EventEnvelope) -> Event {
    let event = Event::default().event(envelope.kind.as_str());
    match serde_json::to_string(envelope) {
        Ok(json) => event.data(json),
        Err(_) => event.data("{\"kind\":\"error\",\"message\":\"编码失败\"}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scheduler::EventKind;

    #[test]
    fn envelope_serializes_kind() {
        let envelope = EventEnvelope {
            kind: EventKind::TaskLog.as_str().to_string(),
            message: "x".into(),
            log: None,
        };
        let json = serde_json::to_string(&envelope).expect("json");
        assert!(json.contains("task_log"));
    }
}
