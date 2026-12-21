//! `/api/health`、`/api/version`、`/healthz`。

use axum::extract::State;
use axum::Json;
use serde::Serialize;

use crate::web::AppState;

#[derive(Debug, Serialize)]
pub struct HealthReport {
    pub status: &'static str,
    pub version: &'static str,
    pub uptime_secs: u64,
    pub db: DbHealth,
    pub scheduler: SchedulerHealth,
}

#[derive(Debug, Serialize)]
pub struct DbHealth {
    pub ok: bool,
    pub schema_version: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct SchedulerHealth {
    pub enabled: bool,
    pub running_accounts: usize,
}

/// 进程启动时间的近似值（用于 uptime）。
static START: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();

pub fn mark_started() {
    START.get_or_init(std::time::Instant::now);
}

fn uptime_secs() -> u64 {
    START.get().map(|s| s.elapsed().as_secs()).unwrap_or(0)
}

/// `GET /api/health` —— 无需认证，不含任何敏感信息。
pub async fn health(State(state): State<AppState>) -> Json<HealthReport> {
    let (db, status) = match state.store.health() {
        Ok((_, version)) => (
            DbHealth {
                ok: true,
                schema_version: version,
                error: None,
            },
            "ok",
        ),
        Err(err) => (
            DbHealth {
                ok: false,
                schema_version: 0,
                error: Some(crate::redact::scrub(&err.to_string())),
            },
            "degraded",
        ),
    };
    let scheduler_status = state.scheduler.status().await;
    // 未曾调用 reload/bootstrap（例如单测中直接构造 Scheduler）时，cron 为空，回退到配置默认值
    let scheduler_enabled = if scheduler_status.cron.is_empty() {
        state.settings.schedule.enabled
    } else {
        scheduler_status.enabled
    };
    Json(HealthReport {
        status,
        version: crate::VERSION,
        uptime_secs: uptime_secs(),
        db,
        scheduler: SchedulerHealth {
            enabled: scheduler_enabled,
            running_accounts: scheduler_status.running_accounts.len(),
        },
    })
}

/// `GET /healthz` —— 仅用于容器健康检查，返回极简文本。
pub async fn liveness() -> &'static str {
    "ok"
}

#[derive(Debug, Serialize)]
pub struct VersionInfo {
    pub name: &'static str,
    pub version: &'static str,
    pub license: &'static str,
    pub source: &'static str,
}

/// `GET /api/version`
pub async fn version() -> Json<VersionInfo> {
    Json(VersionInfo {
        name: "bili-routine-rs",
        version: crate::VERSION,
        license: "AGPL-3.0",
        source: env!("CARGO_PKG_REPOSITORY"),
    })
}
