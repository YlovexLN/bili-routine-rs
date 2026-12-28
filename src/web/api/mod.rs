//! JSON API。错误统一转成 `{ "ok": false, "code": ..., "error": ... }`。

pub mod accounts;
pub mod health;
pub mod login;
pub mod logs;
pub mod mcp;
pub mod settings;
pub mod tasks;

use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use serde::Serialize;

use crate::error::AppError;

/// 统一成功响应。
#[derive(Debug, Serialize)]
pub struct ApiOk<T> {
    pub ok: bool,
    pub data: T,
}

pub fn ok<T: Serialize>(data: T) -> Json<ApiOk<T>> {
    Json(ApiOk { ok: true, data })
}

/// 统一失败响应。
#[derive(Debug, Serialize)]
pub struct ApiErr {
    pub ok: bool,
    pub code: &'static str,
    pub error: String,
}

impl IntoResponse for AppError {
    fn into_response(self) -> Response {
        let status =
            StatusCode::from_u16(self.status()).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
        // 错误信息已在构造时只包含安全内容；这里再兜底脱敏一次
        let body = ApiErr {
            ok: false,
            code: self.code(),
            error: crate::redact::scrub(&self.to_string()),
        };
        (status, Json(body)).into_response()
    }
}

/// `/api/*` 下的未知路径返回 JSON，而不是空 body。
pub async fn not_found() -> Response {
    (
        StatusCode::NOT_FOUND,
        Json(ApiErr {
            ok: false,
            code: "not_found",
            error: "接口不存在".to_string(),
        }),
    )
        .into_response()
}
