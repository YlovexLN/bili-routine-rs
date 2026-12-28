//! Web 层：认证、页面、JSON API、SSE。

pub mod api;
pub mod auth;
pub mod embed;
pub mod pages;
pub mod spa;
pub mod sse;

use std::sync::Arc;

use axum::extract::DefaultBodyLimit;
use axum::routing::{delete, get, post};
use axum::Router;
use tower_http::compression::CompressionLayer;
use tower_http::set_header::SetResponseHeaderLayer;

use crate::bilibili::BiliClient;
use crate::config::Settings;
use crate::crypto::CryptoKey;
use crate::scheduler::EventBus;
use crate::scheduler::Scheduler;
use crate::store::Store;

/// 应用共享状态。所有 handler 从这里取依赖，不引入全局单例。
#[derive(Clone)]
pub struct AppState {
    pub store: Arc<Store>,
    pub crypto: Arc<CryptoKey>,
    pub client: BiliClient,
    pub scheduler: Scheduler,
    pub bus: EventBus,
    /// 可选的 WebUI 令牌守卫（未配置则关闭校验）。
    pub webui_token: Arc<auth::WebuiGuard>,
    pub settings: Arc<Settings>,
    pub sessions: Arc<auth::SessionStore>,
    pub login: Arc<api::login::LoginStateStore>,
}

impl std::fmt::Debug for AppState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AppState")
            .field("store", &self.store.path())
            .finish_non_exhaustive()
    }
}

pub use api::login::LoginStateStore;
pub use auth::{WebuiGuard, WebuiToken};

pub fn router(state: AppState) -> Router {
    let protected_api = Router::new()
        .route(
            "/accounts",
            get(api::accounts::list).post(api::accounts::create),
        )
        .route(
            "/accounts/:id",
            delete(api::accounts::delete).patch(api::accounts::patch),
        )
        .route("/accounts/:id/run", post(api::accounts::run))
        .route("/accounts/:id/medals", get(api::accounts::medals))
        .route("/accounts/import", post(api::accounts::import))
        .route("/login/qrcode", get(api::login::qrcode))
        .route("/login/poll", get(api::login::poll))
        .route("/logs/stream", get(sse::stream))
        .route("/logs/recent", get(api::logs::recent))
        .route("/logs/runs", get(api::logs::runs))
        .route("/tasks/status", get(api::tasks::status))
        .route(
            "/settings",
            get(api::settings::show).post(api::settings::save),
        )
        .route(
            "/tasks/:id",
            get(api::settings::show_task).post(api::settings::save_task),
        )
        .fallback(api::not_found);

    // 前端是 React SPA（客户端路由），服务端只提供入口 HTML。
    // /logout 保留为服务端动作，清 Cookie 后 302 回首页。
    let protected_pages = Router::new()
        .route("/", get(spa::spa_index))
        .route("/tasks", get(spa::spa_index))
        .route("/logs", get(spa::spa_index))
        .route("/accounts", get(spa::spa_index))
        .route("/schedule", get(spa::spa_index))
        .route("/settings", get(spa::spa_index))
        .route("/logout", post(pages::logout))
        .fallback(spa::spa_index);

    Router::new()
        // SPA 入口必须公开：否则未登录时连登录页都打不开。
        .route("/login", get(spa::spa_index))
        .route("/auth", post(auth::login))
        .route("/api/health", get(api::health::health))
        .route("/api/version", get(api::health::version))
        .route("/healthz", get(api::health::liveness))
        .route("/assets/*path", get(embed::static_asset))
        .route("/favicon.ico", get(embed::favicon))
        .route(
            "/mcp",
            post(api::mcp::handle)
                .get(api::mcp::method_not_allowed)
                .delete(api::mcp::delete_session),
        )
        .nest(
            "/api",
            protected_api.layer(axum::middleware::from_fn_with_state(
                state.clone(),
                auth::require_api_auth,
            )),
        )
        .merge(protected_pages.layer(axum::middleware::from_fn_with_state(
            state.clone(),
            auth::require_page_auth,
        )))
        .layer(DefaultBodyLimit::max(64 * 1024))
        .layer(CompressionLayer::new())
        .layer(SetResponseHeaderLayer::overriding(
            axum::http::header::X_CONTENT_TYPE_OPTIONS,
            axum::http::HeaderValue::from_static("nosniff"),
        ))
        .layer(SetResponseHeaderLayer::overriding(
            axum::http::header::X_FRAME_OPTIONS,
            axum::http::HeaderValue::from_static("DENY"),
        ))
        .layer(SetResponseHeaderLayer::overriding(
            axum::http::header::REFERRER_POLICY,
            axum::http::HeaderValue::from_static("no-referrer"),
        ))
        .layer(SetResponseHeaderLayer::overriding(
            axum::http::header::CONTENT_SECURITY_POLICY,
            axum::http::HeaderValue::from_static(
                // 头像来自 i0/i1/i2.hdslb.com；只放开图片域名，脚本与接口来源保持 'self'
                "default-src 'self'; img-src 'self' data: https://*.hdslb.com; style-src 'self'; script-src 'self'; connect-src 'self'; frame-ancestors 'none'; base-uri 'none'; form-action 'self'",
            ),
        ))
        .with_state(state)
}

pub const SESSION_COOKIE: &str = "bili_session";
pub const CSRF_COOKIE: &str = "bili_csrf";
pub const CSRF_HEADER: &str = "x-csrf-token";
