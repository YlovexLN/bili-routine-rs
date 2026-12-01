//! 静态资源：模板与 CSS/JS 通过 `rust-embed` 编译进二进制，运行时零磁盘依赖。

use axum::extract::Path;
use axum::http::{header, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};

#[derive(rust_embed::RustEmbed)]
#[folder = "../static/"]
pub struct StaticAssets;

/// 把扩展名映射到 Content-Type（白名单，未知一律 `application/octet-stream`）。
fn content_type(path: &str) -> &'static str {
    match path
        .rsplit('.')
        .next()
        .unwrap_or_default()
        .to_ascii_lowercase()
        .as_str()
    {
        "css" => "text/css; charset=utf-8",
        "js" => "text/javascript; charset=utf-8",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "ico" => "image/x-icon",
        "woff2" => "font/woff2",
        "txt" => "text/plain; charset=utf-8",
        _ => "application/octet-stream",
    }
}

/// 路径校验：只允许 `a-z0-9-_./`，禁止 `..`、反斜杠、绝对路径。
pub fn sanitize_asset_path(raw: &str) -> Option<String> {
    let decoded = percent_encoding::percent_decode_str(raw)
        .decode_utf8()
        .ok()?;
    let decoded = decoded.as_ref();
    if decoded.is_empty() || decoded.len() > 128 {
        return None;
    }
    if decoded.contains("..") || decoded.contains('\\') || decoded.starts_with('/') {
        return None;
    }
    if !decoded
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | '/'))
    {
        return None;
    }
    Some(decoded.to_string())
}

fn serve(path: &str) -> Response {
    match StaticAssets::get(path) {
        Some(file) => {
            let mut headers = header::HeaderMap::new();
            headers.insert(
                header::CONTENT_TYPE,
                HeaderValue::from_static(content_type(path)),
            );
            headers.insert(
                header::CACHE_CONTROL,
                HeaderValue::from_static("public, max-age=3600"),
            );
            (StatusCode::OK, headers, file.data.into_owned()).into_response()
        }
        None => (StatusCode::NOT_FOUND, "not found").into_response(),
    }
}

pub async fn static_asset(Path(path): Path<String>) -> Response {
    match sanitize_asset_path(&path) {
        Some(safe) => serve(&safe),
        None => (StatusCode::BAD_REQUEST, "bad path").into_response(),
    }
}

pub async fn favicon() -> Response {
    serve("favicon.ico")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_traversal() {
        assert!(sanitize_asset_path("../etc/passwd").is_none());
        assert!(sanitize_asset_path("%2e%2e%2fsecret").is_none());
        assert!(sanitize_asset_path("a\\b.css").is_none());
        assert!(sanitize_asset_path("/abs.css").is_none());
        assert!(sanitize_asset_path("a b.css").is_none());
    }

    #[test]
    fn accepts_normal_names() {
        assert_eq!(sanitize_asset_path("app.css").as_deref(), Some("app.css"));
        assert_eq!(
            sanitize_asset_path("vendor/htmx.min.js").as_deref(),
            Some("vendor/htmx.min.js")
        );
    }

    #[test]
    fn content_types() {
        assert_eq!(content_type("a.css"), "text/css; charset=utf-8");
        assert_eq!(content_type("a.js"), "text/javascript; charset=utf-8");
        assert_eq!(content_type("a.unknown"), "application/octet-stream");
    }

    #[test]
    fn spa_entry_and_its_assets_are_embedded() {
        // 前端已迁移为 React SPA：入口是 index.html，它引用带 hash 的 js/css。
        // 这里断言入口存在，且它引用的每个 /assets/* 都真的被打进了二进制。
        let index = StaticAssets::get("index.html").expect("static/index.html 缺失");
        let html = String::from_utf8_lossy(&index.data).to_string();

        let mut referenced = Vec::new();
        for cap in regex_lite_paths(&html) {
            referenced.push(cap);
        }
        assert!(
            !referenced.is_empty(),
            "index.html 未引用任何 /assets/ 资源"
        );

        for rel in referenced {
            assert!(
                StaticAssets::get(&rel).is_some(),
                "index.html 引用了 {rel}，但它不在嵌入资源里"
            );
        }
        assert!(StaticAssets::get("favicon.ico").is_some());
    }

    /// 从 HTML 中提取 `/assets/<file>` 形式的资源路径（去掉前导斜杠）。
    fn regex_lite_paths(html: &str) -> Vec<String> {
        let mut out = Vec::new();
        let mut rest = html;
        while let Some(pos) = rest.find("/assets/") {
            rest = &rest[pos + "/assets/".len()..];
            let end = rest.find(['"', '\'', ' ', '?', '>']).unwrap_or(rest.len());
            let name = &rest[..end];
            if !name.is_empty() {
                out.push(name.to_string());
            }
        }
        out
    }
}
