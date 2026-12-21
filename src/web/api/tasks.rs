//! `/api/tasks/status`：调度状态 + 每个账号今日任务完成情况。

use axum::extract::State;
use axum::Json;
use chrono::{DateTime, TimeZone, Utc};
use chrono_tz::Tz;
use serde::Serialize;

use crate::config::Settings;
use crate::error::{AppError, AppResult};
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

/// 计算 `now` 在指定时区下所在自然日的 UTC 半开区间 `[day_start, day_end)`。
///
/// “今日已完成”必须按配置时区的本地日界统计，而不是 UTC 日界；
/// 否则在本地 00:00–08:00（如 Asia/Shanghai）会查到前一天的记录。
fn local_day_bounds(tz: Tz, now: DateTime<Utc>) -> AppResult<(DateTime<Utc>, DateTime<Utc>)> {
    let today = now.with_timezone(&tz).date_naive();
    let next = today
        .succ_opt()
        .ok_or_else(|| AppError::Config("无法计算本地日期".into()))?;
    let day_start = tz
        .from_local_datetime(&today.and_time(chrono::NaiveTime::MIN))
        .earliest()
        .ok_or_else(|| AppError::Config("无法计算本地日界".into()))?;
    let day_end = tz
        .from_local_datetime(&next.and_time(chrono::NaiveTime::MIN))
        .earliest()
        .ok_or_else(|| AppError::Config("无法计算本地日界".into()))?;
    Ok((day_start.with_timezone(&Utc), day_end.with_timezone(&Utc)))
}

/// `GET /api/tasks/status`
pub async fn status(State(state): State<AppState>) -> AppResult<Json<ApiOk<serde_json::Value>>> {
    let scheduler = state.scheduler.status().await;
    let accounts = account::list(&state.store)?;
    let running = state.scheduler.running().snapshot();
    let tz = Settings::load()?.tz()?;
    let (day_start, day_end) = local_day_bounds(tz, Utc::now())?;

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

    Ok(ok(serde_json::json!({
        "scheduler": scheduler,
        "accounts": items,
    })))
}
