//! `/api/logs/*`：近期日志与运行记录（SSE 见 `web::sse`）。

use axum::extract::{Query, State};
use axum::Json;
use serde::{Deserialize, Serialize};

use crate::error::AppResult;
use crate::store::logs::{self, RunRecord};
use crate::web::api::{ok, ApiOk};
use crate::web::AppState;

#[derive(Debug, Deserialize)]
pub struct RecentQuery {
    #[serde(default)]
    pub limit: Option<u32>,
}

/// `GET /api/logs/recent?limit=100`
pub async fn recent(
    State(state): State<AppState>,
    Query(query): Query<RecentQuery>,
) -> AppResult<Json<ApiOk<serde_json::Value>>> {
    let limit = query.limit.unwrap_or(100).clamp(1, 500);
    let entries = logs::recent(&state.store, limit)?;
    Ok(ok(serde_json::json!({ "logs": entries })))
}

/// 运行记录 + 耗时。前端要展示「执行耗时」，因此把 `duration_ms`
/// 显式算好一起返回，避免前端自己解析两个时间戳。
#[derive(Debug, Serialize)]
pub struct RunView {
    pub id: i64,
    pub account_id: Option<i64>,
    pub trigger: String,
    pub status: String,
    pub started_at: chrono::DateTime<chrono::Utc>,
    /// 未结束的运行是 `null`。
    pub finished_at: Option<chrono::DateTime<chrono::Utc>>,
    /// `finished_at - started_at` 的毫秒数；未结束或时间戳异常时为 `null`。
    pub duration_ms: Option<i64>,
    pub message: String,
}

impl From<RunRecord> for RunView {
    fn from(record: RunRecord) -> Self {
        Self {
            duration_ms: record.duration_ms(),
            id: record.id,
            account_id: record.account_id,
            trigger: record.trigger,
            status: record.status,
            started_at: record.started_at,
            finished_at: record.finished_at,
            message: record.message,
        }
    }
}

/// `GET /api/logs/runs?limit=50` —— 最近的运行记录（含耗时）。
pub async fn runs(
    State(state): State<AppState>,
    Query(query): Query<RecentQuery>,
) -> AppResult<Json<ApiOk<serde_json::Value>>> {
    let limit = query.limit.unwrap_or(50).clamp(1, 200);
    let entries: Vec<RunView> = logs::recent_runs(&state.store, limit)?
        .into_iter()
        .map(RunView::from)
        .collect();
    Ok(ok(serde_json::json!({ "runs": entries })))
}
