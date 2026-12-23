//! `/api/login/*`：扫码登录的二维码生成与轮询。
//!
//! 服务端内存只保留 `qrcode_key → 已确认的 Cookie` 的短期映射：
//! 前端拿到 `qrcode_key` 后轮询，成功时后端顺便把 Cookie 暂存起来，
//! 前端再用一次性的 `qrcode_key` 调用 `POST /api/accounts` 落库。
//! 这样 Cookie 永远不会出现在前端 JS 可读的位置。

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use axum::extract::{Query, State};
use axum::Json;
use serde::Deserialize;

use crate::bilibili::login::LoginState;
use crate::bilibili::{BiliClient, CookieJar};
use crate::error::{AppError, AppResult};
use crate::web::api::{ok, ApiOk};
use crate::web::AppState;

/// 扫码会话有效期。
const CONFIRM_TTL: Duration = Duration::from_secs(180);

/// 扫码成功后暂存的凭据。
pub struct PendingAccount {
    pub cookie: CookieJar,
    pub created_at: Instant,
}

/// 登录状态存储（内存态）。
#[derive(Default)]
pub struct LoginStateStore {
    pending: Mutex<HashMap<String, PendingAccount>>,
}

impl LoginStateStore {
    fn put(&self, key: String, cookie: CookieJar) {
        let Ok(mut map) = self.pending.lock() else {
            return;
        };
        let now = Instant::now();
        map.retain(|_, v| now.duration_since(v.created_at) < CONFIRM_TTL);
        if map.len() >= 32 {
            // 超过上限时丢弃最旧的，避免被刷爆内存
            if let Some(oldest) = map
                .iter()
                .min_by_key(|(_, v)| v.created_at)
                .map(|(k, _)| k.clone())
            {
                map.remove(&oldest);
            }
        }
        map.insert(
            key,
            PendingAccount {
                cookie,
                created_at: now,
            },
        );
    }

    /// 一次性取出（取出即删除）。
    pub fn take_confirmed(&self, key: &str) -> AppResult<Option<PendingAccount>> {
        let mut map = self
            .pending
            .lock()
            .map_err(|_| AppError::Storage("登录状态锁被污染".into()))?;
        let now = Instant::now();
        map.retain(|_, v| now.duration_since(v.created_at) < CONFIRM_TTL);
        Ok(map.remove(key))
    }

    pub fn len(&self) -> usize {
        self.pending.lock().map(|m| m.len()).unwrap_or(0)
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

#[derive(Debug, Deserialize)]
pub struct PollQuery {
    pub qrcode_key: String,
}

/// 校验 `qrcode_key` 形态：B 站当前是 32 位十六进制，放宽到 8..=64 的 ASCII 字母数字。
fn valid_qrcode_key(key: &str) -> bool {
    (8..=64).contains(&key.len())
        && key
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

/// `GET /api/login/qrcode`
pub async fn qrcode(State(state): State<AppState>) -> AppResult<Json<ApiOk<serde_json::Value>>> {
    let client: &BiliClient = &state.client;
    let session = client.generate_qr().await?;
    let svg = qr_svg(&session.data_url)?;
    let key = session.qrcode_key.clone();
    Ok(ok(serde_json::json!({
        "qrcode_key": key,
        "url": session.data_url,
        "svg": svg,
        "expires_in": 180,
    })))
}

/// `GET /api/login/poll?qrcode_key=...`
pub async fn poll(
    State(state): State<AppState>,
    Query(query): Query<PollQuery>,
) -> AppResult<Json<ApiOk<serde_json::Value>>> {
    if !valid_qrcode_key(&query.qrcode_key) {
        return Err(AppError::BadRequest("qrcode_key 格式不正确".into()));
    }
    let outcome = state.client.poll_qr(&query.qrcode_key).await?;
    match outcome.state {
        LoginState::Success => {
            let mut cookie = outcome
                .cookie
                .ok_or_else(|| AppError::Upstream("登录成功但缺少 Cookie".into()))?;
            if let Err(err) = state.client.ensure_fingerprint(&mut cookie).await {
                tracing::warn!(error = %err, "获取设备指纹失败，登录后将在任务运行时重试");
            }
            // 用 nav 确认登录并拿到昵称
            let nav = state.client.require_login(&cookie).await?;
            state.login.put(query.qrcode_key.clone(), cookie);
            Ok(ok(serde_json::json!({
                "state": "success",
                "uname": nav.uname,
                "mid": nav.mid,
                "qrcode_key": query.qrcode_key,
            })))
        }
        other => Ok(ok(serde_json::json!({
            "state": match other {
                LoginState::Waiting => "waiting",
                LoginState::Scanned => "scanned",
                LoginState::Expired => "expired",
                LoginState::Success => "success",
            }
        }))),
    }
}

/// 把二维码内容画成 SVG（内联在页面里，不依赖外部图片服务）。
pub fn qr_svg(content: &str) -> AppResult<String> {
    if content.is_empty() || content.len() > 512 {
        return Err(AppError::Upstream("二维码内容长度异常".into()));
    }
    let code = qrcode::QrCode::with_error_correction_level(content.as_bytes(), qrcode::EcLevel::M)
        .map_err(|_| AppError::Upstream("生成二维码失败".into()))?;
    let svg = code
        .render::<qrcode::render::svg::Color>()
        .min_dimensions(220, 220)
        .dark_color(qrcode::render::svg::Color("#111111"))
        .light_color(qrcode::render::svg::Color("#ffffff"))
        .build();
    Ok(svg)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn qrcode_key_validation() {
        assert!(valid_qrcode_key("0123456789abcdef0123456789abcdef"));
        assert!(!valid_qrcode_key("short"));
        assert!(!valid_qrcode_key("0123456789abcdef0123456789abcde/"));
        assert!(!valid_qrcode_key(&"a".repeat(80)));
    }

    #[test]
    fn svg_is_generated_and_escaped() {
        let svg = qr_svg("https://example.invalid/qr?k=abc").expect("svg");
        assert!(
            svg.contains("<svg"),
            "实际输出：{}",
            svg.chars().take(80).collect::<String>()
        );
        assert!(svg.contains("</svg>"));
        assert!(!svg.contains("<script"));
    }

    #[test]
    fn svg_rejects_absurd_input() {
        assert!(qr_svg("").is_err());
        assert!(qr_svg(&"a".repeat(600)).is_err());
    }

    #[test]
    fn pending_store_is_one_shot() {
        let store = LoginStateStore::default();
        let jar = CookieJar::parse_cookie_header("SESSDATA=s; bili_jct=j; DedeUserID=1");
        store.put("0321placeholdervalue".into(), jar);
        assert_eq!(store.len(), 1);
        assert!(store
            .take_confirmed("0321placeholdervalue")
            .expect("take")
            .is_some());
        assert!(store
            .take_confirmed("0321placeholdervalue")
            .expect("take")
            .is_none());
        assert!(store.is_empty());
    }
}
