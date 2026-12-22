//! 认证。
//!
//! * WebUI 令牌由配置项 `web.token`（或环境变量 `WEBUI_TOKEN`）提供，**可选**；
//!   配置了就强制校验，没配置则直接放行（仅建议本机）。内存里只存摘要，比较用常量时间实现。
//! * 浏览器登录后拿到 `HttpOnly` 的会话 Cookie；同时下发一个可读的 CSRF Cookie，
//!   所有写操作必须带 `x-csrf-token` 头（双提交模式）。
//! * `Authorization: Bearer <token>` 与 `X-Webui-Token` 供脚本/CLI 使用。

use std::sync::RwLock;

use axum::extract::{Request, State};
use axum::http::{header, HeaderMap, Method};
use axum::middleware::Next;
use axum::response::{IntoResponse, Redirect, Response};
use axum::Json;
use chrono::{Duration, Utc};
use rand::RngCore;
use serde::Deserialize;
use sha2::{Digest, Sha256};

use crate::error::{AppError, AppResult};
use crate::web::{AppState, CSRF_COOKIE, CSRF_HEADER, SESSION_COOKIE};

const SESSION_TTL_HOURS: i64 = 24 * 7;

/// 可选 WebUI 访问令牌的摘要（未配置时为空，表示不校验）。
pub struct WebuiToken {
    digest: [u8; 32],
}

impl std::fmt::Debug for WebuiToken {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("WebuiToken(<redacted>)")
    }
}

impl WebuiToken {
    pub fn new(raw: &str) -> Self {
        let mut hasher = Sha256::new();
        hasher.update(b"bili-routine-rs/webui-token/v1");
        hasher.update(raw.trim().as_bytes());
        let digest: [u8; 32] = hasher.finalize().into();
        Self { digest }
    }

    pub fn verify(&self, candidate: &str) -> bool {
        let candidate = Self::new(candidate);
        constant_time_eq(&self.digest, &candidate.digest)
    }
}

fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (x, y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

/// 会话记录。
#[derive(Debug, Clone)]
pub struct Session {
    pub csrf: String,
    pub expires_at: chrono::DateTime<Utc>,
}

/// 会话表（内存态：重启后需要重新登录，属于可接受的安全取舍）。
#[derive(Default)]
pub struct SessionStore {
    sessions: std::sync::Mutex<std::collections::HashMap<String, Session>>,
}

impl SessionStore {
    pub fn create(&self) -> (String, Session) {
        let mut rng = rand::thread_rng();
        let mut id_bytes = [0u8; 32];
        rng.fill_bytes(&mut id_bytes);
        let mut csrf_bytes = [0u8; 24];
        rng.fill_bytes(&mut csrf_bytes);
        let session = Session {
            csrf: hex::encode(csrf_bytes),
            expires_at: Utc::now() + Duration::hours(SESSION_TTL_HOURS),
        };
        let id = hex::encode(id_bytes);
        if let Ok(mut map) = self.sessions.lock() {
            map.retain(|_, s| s.expires_at > Utc::now());
            map.insert(id.clone(), session.clone());
        }
        (id, session)
    }

    pub fn get(&self, id: &str) -> Option<Session> {
        let map = self.sessions.lock().ok()?;
        map.get(id).filter(|s| s.expires_at > Utc::now()).cloned()
    }

    pub fn remove(&self, id: &str) {
        if let Ok(mut map) = self.sessions.lock() {
            map.remove(id);
        }
    }

    pub fn count(&self) -> usize {
        self.sessions.lock().map(|m| m.len()).unwrap_or(0)
    }
}

/// 从请求中提取会被信任的凭据来源。
enum Credential {
    Session(Session),
    Token,
    None,
}

fn bearer_token(headers: &HeaderMap) -> Option<String> {
    if let Some(value) = headers
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
    {
        let value = value.trim();
        if let Some(rest) = value.strip_prefix("Bearer ") {
            return Some(rest.trim().to_string());
        }
    }
    headers
        .get("x-webui-token")
        .and_then(|v| v.to_str().ok())
        .map(|v| v.trim().to_string())
}

fn cookie_value(headers: &HeaderMap, name: &str) -> Option<String> {
    let raw = headers.get(header::COOKIE)?.to_str().ok()?;
    for part in raw.split(';') {
        let (k, v) = part.trim().split_once('=')?;
        if k.trim() == name {
            return Some(v.trim().to_string());
        }
    }
    None
}

fn credential(state: &AppState, headers: &HeaderMap) -> Credential {
    // 未配置 WEBUI_TOKEN 时直接放行（本机自用场景）
    if !state.webui_token.required() {
        return Credential::Token;
    }
    if let Some(token) = bearer_token(headers) {
        if state.webui_token.verify(&token) {
            return Credential::Token;
        }
        return Credential::None;
    }
    if let Some(sid) = cookie_value(headers, SESSION_COOKIE) {
        if let Some(session) = state.sessions.get(&sid) {
            return Credential::Session(session);
        }
    }
    Credential::None
}

/// 写操作需要 CSRF 双提交：Cookie 里的 csrf 与请求头一致，且会话有效。
fn csrf_ok(session: &Session, headers: &HeaderMap) -> bool {
    let header = headers
        .get(CSRF_HEADER)
        .and_then(|v| v.to_str().ok())
        .unwrap_or_default();
    let cookie = cookie_value(headers, CSRF_COOKIE).unwrap_or_default();
    !header.is_empty()
        && constant_time_eq(header.as_bytes(), cookie.as_bytes())
        && constant_time_eq(header.as_bytes(), session.csrf.as_bytes())
}

fn wants_json(headers: &HeaderMap, api_path: bool) -> bool {
    api_path
        || headers
            .get(header::ACCEPT)
            .and_then(|v| v.to_str().ok())
            .map(|v| v.contains("application/json"))
            .unwrap_or(false)
}

fn client_ip_hint(headers: &HeaderMap) -> String {
    headers
        .get("x-forwarded-for")
        .and_then(|v| v.to_str().ok())
        .map(crate::redact::scrub)
        .unwrap_or_default()
}

/// JSON API 认证中间件：认证通过后把 `Authenticated` 放进 extensions。
pub async fn require_api_auth(
    State(state): State<AppState>,
    mut request: Request,
    next: Next,
) -> Response {
    let method = request.method().clone();
    let headers = request.headers().clone();
    match credential(&state, &headers) {
        Credential::Token => {
            // 配置了令牌但未开启外部 API：拒绝 Bearer / X-Webui-Token，
            // 浏览器登录会话仍走下面的 Session 分支，避免 WebUI 整体失效。
            if state.webui_token.required() && !state.webui_token.api_enabled() {
                return AppError::Forbidden(
                    "HTTP API 未开启：请在系统设置中开启后再用令牌访问".into(),
                )
                .into_response();
            }
        }
        Credential::Session(session) => {
            if method != Method::GET && method != Method::HEAD && !csrf_ok(&session, &headers) {
                tracing::warn!(ip = %client_ip_hint(&headers), "拒绝缺少 CSRF 头的写请求");
                return AppError::Forbidden("缺少或无效的 CSRF 令牌".into()).into_response();
            }
        }
        Credential::None => {
            return AppError::Unauthorized("需要登录或提供有效的 WEBUI_TOKEN".into())
                .into_response();
        }
    }
    request.extensions_mut().insert(Authenticated);
    next.run(request).await
}

/// 页面认证中间件：未登录直接重定向到 /login。
pub async fn require_page_auth(
    State(state): State<AppState>,
    mut request: Request,
    next: Next,
) -> Response {
    let path = request.uri().path().to_string();
    let headers = request.headers();
    match credential(&state, headers) {
        Credential::Token => {
            request.extensions_mut().insert(Authenticated);
            next.run(request).await
        }
        Credential::Session(session) => {
            if request.method() == Method::POST && !csrf_ok(&session, headers) {
                return AppError::Forbidden("缺少或无效的 CSRF 令牌".into()).into_response();
            }
            request.extensions_mut().insert(Authenticated);
            next.run(request).await
        }
        Credential::None => {
            if wants_json(headers, false) {
                return AppError::Unauthorized("需要登录".into()).into_response();
            }
            tracing::debug!(path = %path, "未登录访问页面，跳转 /login");
            Redirect::to("/login").into_response()
        }
    }
}

/// 认证通过标记（放进 request extensions）。
#[derive(Debug, Clone, Copy)]
pub struct Authenticated;

#[derive(Debug, Deserialize)]
pub struct LoginForm {
    pub token: String,
}

/// `POST /auth`：校验 WebUI 令牌并下发会话 Cookie。
pub async fn login(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(form): Json<LoginForm>,
) -> Response {
    if form.token.trim().is_empty() {
        return AppError::BadRequest("令牌不能为空".into()).into_response();
    }
    if !state.webui_token.verify(&form.token) {
        tracing::warn!(ip = %client_ip_hint(&headers), "WebUI 令牌校验失败");
        return AppError::Unauthorized("令牌错误".into()).into_response();
    }
    let (session_id, session) = state.sessions.create();
    let secure = headers
        .get("x-forwarded-proto")
        .and_then(|v| v.to_str().ok())
        .map(|v| v.eq_ignore_ascii_case("https"))
        .unwrap_or(false);
    let secure_flag = if secure { "; Secure" } else { "" };
    let cookies = vec![
        format!(
            "{SESSION_COOKIE}={session_id}; Path=/; HttpOnly; SameSite=Lax; Max-Age={}{secure_flag}",
            SESSION_TTL_HOURS * 3600
        ),
        format!(
            "{CSRF_COOKIE}={}; Path=/; SameSite=Lax; Max-Age={}{secure_flag}",
            session.csrf,
            SESSION_TTL_HOURS * 3600
        ),
    ];
    let mut response =
        Json(serde_json::json!({ "ok": true, "csrf": session.csrf })).into_response();
    for cookie in cookies {
        if let Ok(value) = header::HeaderValue::from_str(&cookie) {
            response.headers_mut().append(header::SET_COOKIE, value);
        }
    }
    response
}

/// 供测试与工具使用：构造一个带会话的 Cookie 头。
pub fn build_session_cookies(sid: &str, csrf: &str) -> String {
    format!("{SESSION_COOKIE}={sid}; {CSRF_COOKIE}={csrf}")
}

/// 便捷函数：脚本调用 API 时使用的头（`Authorization: Bearer <token>`）。
pub fn bearer_headers(token: &str) -> AppResult<String> {
    if token.trim().is_empty() {
        return Err(AppError::Unauthorized("令牌为空".into()));
    }
    Ok(format!("Bearer {token}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn token_verify() {
        let t = WebuiToken::new("test-admin-token-placeholder");
        assert!(t.verify("test-admin-token-placeholder"));
        assert!(!t.verify("wrong"));
        assert!(!t.verify(""));
        assert_eq!(format!("{t:?}"), "WebuiToken(<redacted>)");
    }

    #[test]
    fn sessions_expire_and_remove() {
        let store = SessionStore::default();
        let (sid, session) = store.create();
        assert!(store.get(&sid).is_some());
        assert_eq!(session.csrf.len(), 48);
        store.remove(&sid);
        assert!(store.get(&sid).is_none());
    }

    #[test]
    fn constant_time_eq_works() {
        assert!(constant_time_eq(b"abc", b"abc"));
        assert!(!constant_time_eq(b"abc", b"abd"));
        assert!(!constant_time_eq(b"abc", b"ab"));
    }
}

/// 可选的 WebUI 访问令牌守卫。
///
/// * 未配置令牌 → 内部为 `None`，任何请求直接放行（仅适合本机使用）；
/// * 已配置 → 内部保存摘要，必须通过令牌或会话校验。
/// * 支持通过 [`WebuiGuard::update`] 在 WebUI 保存设置后热生效。
#[derive(Debug)]
struct GuardState {
    token: Option<std::sync::Arc<WebuiToken>>,
    api_enabled: bool,
}

#[derive(Debug)]
pub struct WebuiGuard {
    inner: RwLock<GuardState>,
}

impl WebuiGuard {
    pub fn new(token: &str) -> Self {
        Self {
            inner: RwLock::new(GuardState {
                token: Self::build(token),
                api_enabled: false,
            }),
        }
    }

    /// 设置初始 API 开关（用于启动时从配置接线）。
    pub fn with_api_enabled(self, api_enabled: bool) -> Self {
        self.set_api_enabled(api_enabled);
        self
    }

    fn build(token: &str) -> Option<std::sync::Arc<WebuiToken>> {
        let trimmed = token.trim();
        if trimmed.is_empty() {
            None
        } else {
            Some(std::sync::Arc::new(WebuiToken::new(trimmed)))
        }
    }

    pub fn required(&self) -> bool {
        self.inner
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .token
            .is_some()
    }

    /// 外部 API（Bearer / X-Webui-Token）是否开放。
    pub fn api_enabled(&self) -> bool {
        self.inner
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .api_enabled
    }

    pub fn verify(&self, candidate: &str) -> bool {
        let guard = self.inner.read().unwrap_or_else(|e| e.into_inner());
        match guard.token.as_ref() {
            None => true,
            Some(t) => t.verify(candidate),
        }
    }

    /// 热更新访问令牌（传空串表示切换为免登录）。
    pub fn update(&self, token: &str) {
        let mut guard = self.inner.write().unwrap_or_else(|e| e.into_inner());
        guard.token = Self::build(token);
    }

    /// 热更新外部 API 开关。
    pub fn set_api_enabled(&self, enabled: bool) {
        let mut guard = self.inner.write().unwrap_or_else(|e| e.into_inner());
        guard.api_enabled = enabled;
    }
}

#[cfg(test)]
mod guard_tests {
    use super::*;

    #[test]
    fn empty_token_disables_auth() {
        let g = WebuiGuard::new("   ");
        assert!(!g.required());
        assert!(g.verify("anything"), "未配置令牌时任何输入都放行");
    }

    #[test]
    fn configured_token_is_enforced() {
        let g = WebuiGuard::new("my-webui-token");
        assert!(g.required());
        assert!(g.verify("my-webui-token"));
        assert!(!g.verify("wrong"));
        assert!(!g.verify(""));
    }

    #[test]
    fn api_flag_defaults_off_and_hot_updates() {
        let g = WebuiGuard::new("my-webui-token");
        assert!(!g.api_enabled());
        g.set_api_enabled(true);
        assert!(g.api_enabled());
        // 更新令牌不应重置 API 开关
        g.update("another-token-value");
        assert!(g.api_enabled());
        assert!(g.verify("another-token-value"));
        let g = WebuiGuard::new("my-webui-token").with_api_enabled(true);
        assert!(g.api_enabled());
    }
}
