//! SPA 外壳：把 Vite 构建出的 `index.html` 作为前端入口返回。
//!
//! 前端是纯客户端路由，所以任何「不像静态资源、也不像 API」的路径都回退到
//! `index.html`，由 React Router 接管。`/assets/*` 走 [`crate::web::embed`]，
//! `/api/*` 走 JSON 处理器，两者都不会落到这里。

use axum::http::{header, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};

use crate::web::embed::StaticAssets;

/// 前端入口文件名（Vite 的 `build.outDir` 指向 `static/`）。
const SPA_INDEX: &str = "index.html";

fn index_response() -> Response {
    match StaticAssets::get(SPA_INDEX) {
        Some(file) => {
            let mut headers = header::HeaderMap::new();
            headers.insert(
                header::CONTENT_TYPE,
                HeaderValue::from_static("text/html; charset=utf-8"),
            );
            // 入口文件不缓存：它引用带 hash 的 JS/CSS，页面本身变了要立刻生效
            headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-cache"));
            (StatusCode::OK, headers, file.data.into_owned()).into_response()
        }
        None => (
            StatusCode::SERVICE_UNAVAILABLE,
            [(header::CONTENT_TYPE, "text/plain; charset=utf-8")],
            "前端资源未构建。请在 web/ 目录执行 pnpm build 后重新编译二进制。",
        )
            .into_response(),
    }
}

/// 根路径与所有前端路由的兜底。
pub async fn spa_index() -> Response {
    index_response()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn index_is_embedded() {
        // 构建产物缺失时 rust-embed 会编译失败，所以这里只断言常量与资源名一致
        assert_eq!(SPA_INDEX, "index.html");
        assert!(
            StaticAssets::get(SPA_INDEX).is_some(),
            "static/index.html 缺失：请先在 web/ 执行 pnpm build"
        );
    }
}
