//! 领域错误。对外只回显安全信息，绝不带出 Cookie / 密钥 / CSRF。

use std::fmt;

/// Cookie 与密钥的一次性包装：`Debug` 与 `Display` 都只输出占位符。
/// 任何 `tracing` 宏、`anyhow` 链、错误响应都无法把它原样打出来，
/// 只有显式调用 [`Secret::expose`] 才能取得明文。默认值为空串。
#[derive(Clone, Default)]
pub struct Secret(String);

impl Secret {
    pub fn new(value: impl Into<String>) -> Self {
        Self(value.into())
    }

    pub fn expose(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for Secret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Secret(<redacted>)")
    }
}

impl fmt::Display for Secret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("<redacted>")
    }
}

#[derive(Debug, thiserror::Error)]
pub enum AppError {
    #[error("配置错误：{0}")]
    Config(String),

    #[error("凭据无效：{0}")]
    Unauthorized(String),

    #[error("权限不足：{0}")]
    Forbidden(String),

    #[error("请求参数错误：{0}")]
    BadRequest(String),

    #[error("资源不存在：{0}")]
    NotFound(String),

    #[error("操作被拒绝：{0}")]
    Conflict(String),

    #[error("存储错误：{0}")]
    Storage(String),

    #[error("加密错误：{0}")]
    Crypto(String),

    #[error("上游接口错误：{0}")]
    Upstream(String),

    #[error("账号需要重新登录：{0}")]
    Relogin(String),

    #[error("未实现：{0}")]
    NotImplemented(String),
}

impl AppError {
    /// 映射到 HTTP 状态码。新增变体时必须在这里给出明确映射。
    pub fn status(&self) -> u16 {
        match self {
            AppError::BadRequest(_) => 400,
            AppError::Unauthorized(_) => 401,
            AppError::Forbidden(_) => 403,
            AppError::NotFound(_) => 404,
            AppError::Conflict(_) => 409,
            AppError::Storage(_) | AppError::Crypto(_) | AppError::Upstream(_) => 502,
            AppError::Relogin(_) => 401,
            AppError::Config(_) | AppError::NotImplemented(_) => 500,
        }
    }

    /// 返回给调用方的稳定错误码（前端/脚本据此判断，而非匹配中文文案）。
    pub fn code(&self) -> &'static str {
        match self {
            AppError::Config(_) => "config_error",
            AppError::Unauthorized(_) => "unauthorized",
            AppError::Forbidden(_) => "forbidden",
            AppError::BadRequest(_) => "bad_request",
            AppError::NotFound(_) => "not_found",
            AppError::Conflict(_) => "conflict",
            AppError::Storage(_) => "storage_error",
            AppError::Crypto(_) => "crypto_error",
            AppError::Upstream(_) => "upstream_error",
            AppError::Relogin(_) => "relogin_required",
            AppError::NotImplemented(_) => "not_implemented",
        }
    }
}

pub type AppResult<T> = Result<T, AppError>;

impl From<rusqlite::Error> for AppError {
    fn from(err: rusqlite::Error) -> Self {
        // 只保留 SQLite 的错误类型，不带出可能有值的参数绑定信息
        match err {
            rusqlite::Error::QueryReturnedNoRows => AppError::NotFound("记录不存在".into()),
            rusqlite::Error::SqliteFailure(e, _) => {
                AppError::Storage(format!("sqlite 错误码 {}", e.extended_code))
            }
            other => AppError::Storage(format!("sqlite: {other}")),
        }
    }
}

impl From<tokio::task::JoinError> for AppError {
    fn from(err: tokio::task::JoinError) -> Self {
        if err.is_panic() {
            AppError::Storage("后台任务异常退出".into())
        } else {
            AppError::Storage("后台任务被取消".into())
        }
    }
}

impl From<reqwest::Error> for AppError {
    fn from(err: reqwest::Error) -> Self {
        // reqwest 的 Display 不含请求体，但可能带 URL；这里只保留错误分类
        let kind = if err.is_timeout() {
            "请求超时"
        } else if err.is_connect() {
            "连接失败"
        } else if err.is_decode() {
            "响应解析失败"
        } else {
            "HTTP 请求失败"
        };
        AppError::Upstream(format!(
            "{kind}（{}）",
            err.status().map_or("无状态码".into(), |s| s.to_string())
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn secret_never_prints_plaintext() {
        let secret = Secret::new("SESSDATA=deadbeef");
        assert_eq!(format!("{secret:?}"), "Secret(<redacted>)");
        assert_eq!(format!("{secret}"), "<redacted>");
        assert_eq!(secret.expose(), "SESSDATA=deadbeef");
    }

    #[test]
    fn error_status_mapping_is_explicit() {
        assert_eq!(AppError::BadRequest("x".into()).status(), 400);
        assert_eq!(AppError::Unauthorized("x".into()).status(), 401);
        assert_eq!(AppError::Relogin("x".into()).status(), 401);
        assert_eq!(AppError::Forbidden("x".into()).status(), 403);
        assert_eq!(AppError::NotFound("x".into()).status(), 404);
        assert_eq!(AppError::Conflict("x".into()).status(), 409);
        assert_eq!(AppError::Storage("x".into()).status(), 502);
        assert_eq!(AppError::Config("x".into()).status(), 500);
        assert_eq!(AppError::Unauthorized("x".into()).code(), "unauthorized");
    }
}
