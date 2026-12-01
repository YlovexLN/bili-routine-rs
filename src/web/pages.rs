//! 与页面无关的少量服务端辅助逻辑。
//!
//! 前端已经迁移成 React SPA（见 [`crate::web::spa`]），Askama 模板层已移除。
//! 这里只保留三类仍被后端使用的东西：
//! * [`logout`] —— 清 Cookie 的重定向动作
//! * [`masked`] / [`unmask`] —— 凭据脱敏与还原（设置 API 用）
//! * 任务字段的元数据已迁到前端，但字段的**语义**（哪些是凭据、哪些要脱敏）
//!   仍需服务端掌握，见 [`crate::web::api::settings`]。

use axum::http::{header, StatusCode};
use axum::response::{IntoResponse, Response};

use crate::web::{CSRF_COOKIE, SESSION_COOKIE};

/// 已配置的凭据在 API 响应里只返回该占位符，绝不回显明文。
/// 空值返回空串，表示"未配置"。
pub fn masked(value: &str) -> String {
    if value.trim().is_empty() {
        String::new()
    } else {
        "__KEEP__".to_string()
    }
}

/// 表单/JSON 提交的凭据：`__KEEP__` 表示不修改，空串表示清空，其它为新的值。
pub fn unmask(submitted: &str, current: &str) -> String {
    match submitted.trim() {
        "__KEEP__" => current.to_string(),
        other => other.to_string(),
    }
}

/// `POST /logout` —— 清除会话 Cookie 并回到 SPA 的登录页。
pub async fn logout() -> Response {
    let mut response = (StatusCode::SEE_OTHER, [(header::LOCATION, "/login")]).into_response();
    for name in [SESSION_COOKIE, CSRF_COOKIE] {
        if let Ok(value) = header::HeaderValue::from_str(&format!(
            "{name}=; Path=/; HttpOnly; SameSite=Lax; Max-Age=0"
        )) {
            response.headers_mut().append(header::SET_COOKIE, value);
        }
    }
    response
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn masked_never_returns_plaintext() {
        assert_eq!(masked("secret-token"), "__KEEP__");
        assert_eq!(masked(""), "");
        assert_eq!(masked("   "), "");
    }

    #[test]
    fn unmask_keeps_when_placeholder_submitted() {
        assert_eq!(unmask("__KEEP__", "old-secret"), "old-secret");
        assert_eq!(unmask("new-secret", "old-secret"), "new-secret");
        assert_eq!(unmask("", "old-secret"), "");
    }
}
