//! `/api/tasks/status`：调度状态 + 每个账号今日任务完成情况。

use axum::extract::State;
use axum::Json;
use chrono::Utc;
use serde::Serialize;

use crate::config::Settings;
use crate::error::AppResult;
use crate::store::{account, logs};
use crate::web::api::{ok, ApiOk};
use crate::web::AppState;

#[derive(Debug, Serialize)]
pub struct AccountTaskStatus {
    pub account_id: i64,
    pub name: String,
    pub enabled: bool,
    pub running: bool,
    pub login_check: bool,
    pub watch: bool,
    pub share: bool,
    pub coin: bool,
    pub live_medal: bool,
    pub vip_sign: bool,
    pub vip_privilege: bool,
    pub manga_sign: bool,
    pub silver2coin: bool,
    pub unfollow: bool,
    pub charge: bool,
    pub last_status: Option<String>,
    pub last_run_at: Option<String>,
}

/// `GET /api/tasks/status`
pub async fn status(State(state): State<AppState>) -> AppResult<Json<ApiOk<serde_json::Value>>> {
    let scheduler = state.scheduler.status().await;
    let accounts = account::list(&state.store)?;
    let running = state.scheduler.running().snapshot();
    let tz = Settings::load()?.tz()?;
    let (day_start, day_end) = logs::local_day_bounds(tz, Utc::now())?;

    let mut items = Vec::with_capacity(accounts.len());
    for a in accounts {
        let done = logs::completed_today(&state.store, a.id, day_start, day_end)?;
        items.push(AccountTaskStatus {
            account_id: a.id,
            name: a.name,
            enabled: a.enabled,
            running: running.contains(&a.id),
            login_check: done.iter().any(|t| t == "login_check"),
            watch: done.iter().any(|t| t == "watch"),
            share: done.iter().any(|t| t == "share"),
            coin: done.iter().any(|t| t == "coin"),
            live_medal: done.iter().any(|t| t == "live_medal"),
            vip_sign: done.iter().any(|t| t == "vip_sign"),
            vip_privilege: done.iter().any(|t| t == "vip_privilege"),
            manga_sign: done.iter().any(|t| t == "manga_sign"),
            silver2coin: done.iter().any(|t| t == "silver2coin"),
            unfollow: done.iter().any(|t| t == "unfollow"),
            charge: done.iter().any(|t| t == "charge"),
            last_status: a.last_status.map(|s| s.as_str().to_string()),
            last_run_at: a.last_run_at.map(|t| t.to_rfc3339()),
        });
    }

    let task_results = logs::latest_by_task(&state.store, day_start, day_end)?;
    let tasks: serde_json::Map<String, serde_json::Value> = task_results
        .into_iter()
        .map(|t| {
            // 登录失效的失败日志由 AppError::Relogin 的 Display 文案带出；不另加日志级别。
            let needs_relogin = t.status == "failed" && t.message.contains("账号需要重新登录");
            let latest_failed = t
                .latest_failed
                .map(|f| serde_json::json!({ "message": f.message, "created_at": f.created_at }));
            (
                t.task_type,
                serde_json::json!({
                    "status": t.status,
                    "message": t.message,
                    "created_at": t.created_at,
                    "success_today": t.success_today,
                    "needs_relogin": needs_relogin,
                    "latest_failed": latest_failed,
                }),
            )
        })
        .collect();

    Ok(ok(serde_json::json!({
        "scheduler": scheduler,
        "accounts": items,
        "tasks": tasks,
    })))
}
