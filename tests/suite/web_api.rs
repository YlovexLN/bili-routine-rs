//! Web 层集成测试：认证、CSRF、账号 CRUD、健康检查、SSE 不阻塞。
//!
//! 使用 `tower::ServiceExt::oneshot` 直接驱动路由，不起真实端口。

use axum::body::Body;
use axum::http::{header, Method, Request, StatusCode};
use bili_routine_rs::bilibili::BiliClient;
use bili_routine_rs::config::Settings;
use bili_routine_rs::crypto::CryptoKey;
use bili_routine_rs::scheduler::{EventBus, Scheduler};
use bili_routine_rs::store::{account, Store};
use bili_routine_rs::tasks::TaskRunner;
use bili_routine_rs::web::{self, AppState};
use http_body_util::BodyExt;
use serde_json::json;
use tower::ServiceExt;

use bili_routine_rs_tests::support::{EnvGuard, MockServer};

const WEBUI_TOKEN: &str = "test-webui-token-placeholder";

struct TestApp {
    router: axum::Router,
    state: AppState,
}

/// 构造一个测试用 AppState。`token` 为空表示 `web.token` 未配置（免登录）。
fn build_with(mock: &MockServer, dir: &tempfile::TempDir, token: &str) -> TestApp {
    build_with_api(mock, dir, token, !token.is_empty())
}

/// 构造测试用 AppState，并显式指定 `web.api_enabled`。
fn build_with_api(
    mock: &MockServer,
    dir: &tempfile::TempDir,
    token: &str,
    api_enabled: bool,
) -> TestApp {
    let store = std::sync::Arc::new(Store::open(dir.path().join("bili.db")).expect("store"));
    let crypto = std::sync::Arc::new(CryptoKey::from_bytes(&[11u8; 32]).expect("key"));
    let bus = EventBus::default();
    let client = mock.client();
    let runner = TaskRunner::new(
        store.clone(),
        client.clone(),
        crypto.clone(),
        bus.clone(),
        1,
    );
    let tz = chrono_tz::Asia::Shanghai;
    let scheduler = Scheduler::new(runner, store.clone(), bus.clone(), tz, 1, None);
    let settings = Settings {
        encryption_key_hex: EnvGuard::test_encryption_key(),
        // 新语义：访问令牌来自 web.token，留空即关闭校验
        web: bili_routine_rs::config::WebConfig {
            token: token.to_string(),
            api_enabled,
            ..Default::default()
        },
        ..Settings::default()
    };
    let state = AppState {
        store,
        crypto,
        client: client as BiliClient,
        scheduler,
        bus,
        webui_token: std::sync::Arc::new(
            web::WebuiGuard::new(&settings.web.token).with_api_enabled(settings.web.api_enabled),
        ),
        settings: std::sync::Arc::new(settings),
        sessions: std::sync::Arc::new(web::auth::SessionStore::default()),
        login: std::sync::Arc::new(web::LoginStateStore::default()),
    };
    let router = web::router(state.clone());
    TestApp { router, state }
}

/// 配置了 `web.token` 的应用（大部分需要认证的用例用它）。
fn build(mock: &MockServer) -> (TestApp, tempfile::TempDir) {
    let dir = bili_routine_rs_tests::support::project_temp_dir("t");
    let app = build_with(mock, &dir, WEBUI_TOKEN);
    (app, dir)
}

async fn body_json(response: axum::response::Response) -> serde_json::Value {
    let bytes = response
        .into_body()
        .collect()
        .await
        .expect("body")
        .to_bytes();
    serde_json::from_slice(&bytes).unwrap_or(serde_json::Value::Null)
}

fn bearer(value: &str) -> String {
    format!("Bearer {value}")
}

#[tokio::test]
async fn health_is_public_and_reports_db() {
    let mock = MockServer::start().await;
    let (app, _dir) = build(&mock);
    let response = app
        .router
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/health")
                .body(Body::empty())
                .expect("request"),
        )
        .await
        .expect("response");
    assert_eq!(response.status(), StatusCode::OK);
    let json = body_json(response).await;
    assert_eq!(json["status"], "ok");
    assert_eq!(json["db"]["ok"], true);
    assert_eq!(json["version"], env!("CARGO_PKG_VERSION"));
}

#[tokio::test]
async fn protected_api_requires_auth() {
    let mock = MockServer::start().await;
    let (app, _dir) = build(&mock);
    let response = app
        .router
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/accounts")
                .body(Body::empty())
                .expect("request"),
        )
        .await
        .expect("response");
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    let json = body_json(response).await;
    assert_eq!(json["ok"], false);
}

#[tokio::test]
async fn pages_redirect_to_login_when_anonymous() {
    let mock = MockServer::start().await;
    let (app, _dir) = build(&mock);
    let response = app
        .router
        .clone()
        .oneshot(
            Request::builder()
                .uri("/")
                .body(Body::empty())
                .expect("request"),
        )
        .await
        .expect("response");
    assert_eq!(response.status(), StatusCode::SEE_OTHER);
    assert_eq!(
        response
            .headers()
            .get(header::LOCATION)
            .and_then(|v| v.to_str().ok()),
        Some("/login")
    );

    // 登录页本身可匿名访问
    let login = app
        .router
        .clone()
        .oneshot(
            Request::builder()
                .uri("/login")
                .body(Body::empty())
                .expect("request"),
        )
        .await
        .expect("response");
    assert_eq!(login.status(), StatusCode::OK);
}

#[tokio::test]
async fn csp_allows_bilibili_avatar_cdn_only() {
    let mock = MockServer::start().await;
    let (app, _dir) = build(&mock);
    let response = app
        .router
        .clone()
        .oneshot(
            Request::builder()
                .uri("/login")
                .body(Body::empty())
                .expect("request"),
        )
        .await
        .expect("response");
    assert_eq!(response.status(), StatusCode::OK);
    let csp = response
        .headers()
        .get(header::CONTENT_SECURITY_POLICY)
        .and_then(|v| v.to_str().ok())
        .expect("CSP header missing");
    assert!(
        csp.contains("img-src 'self' data: https://*.hdslb.com"),
        "CSP 应允许 B 站头像 CDN：{csp}"
    );
    assert!(csp.contains("script-src 'self'"), "脚本来源不应放宽：{csp}");
    assert!(
        csp.contains("connect-src 'self'"),
        "接口来源不应放宽：{csp}"
    );
    assert!(csp.contains("frame-ancestors 'none'"), "CSP：{csp}");
}

#[tokio::test]
async fn token_auth_works_and_wrong_token_fails() {
    let mock = MockServer::start().await;
    let (app, _dir) = build(&mock);

    let bad = app
        .router
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/accounts")
                .header(header::AUTHORIZATION, bearer("wrong-token"))
                .body(Body::empty())
                .expect("request"),
        )
        .await
        .expect("response");
    assert_eq!(bad.status(), StatusCode::UNAUTHORIZED);

    let good = app
        .router
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/accounts")
                .header(header::AUTHORIZATION, bearer(WEBUI_TOKEN))
                .body(Body::empty())
                .expect("request"),
        )
        .await
        .expect("response");
    assert_eq!(good.status(), StatusCode::OK);
    let json = body_json(good).await;
    assert_eq!(json["ok"], true);
    assert_eq!(json["data"]["accounts"].as_array().expect("array").len(), 0);
}

#[tokio::test]
async fn session_login_sets_cookies_and_requires_csrf() {
    let mock = MockServer::start().await;
    // 这个用例会真的 POST /api/settings，服务端要 Settings::load() + save()。
    // 用隔离的 CONFIG_FILE/ENCRYPTION_KEY，否则在干净检出（CI 没有 config.toml、
    // 也没导出 ENCRYPTION_KEY）时 load 直接失败，返回 500 而不是预期的 4xx。
    let dir = bili_routine_rs_tests::support::project_temp_dir("t");
    let _env = isolated_env(&dir, Some(WEBUI_TOKEN));
    let app = build_with(&mock, &dir, WEBUI_TOKEN);

    let response = app
        .router
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/auth")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(format!(r#"{{"token":"{WEBUI_TOKEN}"}}"#)))
                .expect("request"),
        )
        .await
        .expect("response");
    assert_eq!(response.status(), StatusCode::OK);
    let json = body_json(response).await;
    let csrf = json["csrf"].as_str().expect("csrf").to_string();
    assert_eq!(csrf.len(), 48);

    // 服务端确实登记了会话
    assert!(app.state.sessions.count() >= 1);

    // 没有 CSRF 头的写请求被拒
    let (sid, session) = app.state.sessions.create();
    let cookies = format!("bili_session={sid}; bili_csrf={}", session.csrf);
    let no_csrf = app
        .router
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/api/settings")
                .header(header::COOKIE, &cookies)
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from("{}"))
                .expect("request"),
        )
        .await
        .expect("response");
    assert_eq!(no_csrf.status(), StatusCode::FORBIDDEN);

    // 带上 CSRF 头即可写入：新配置模型下整份 Settings 就是 /api/settings 的载荷
    let ok = app
        .router
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/api/settings")
                .header(header::COOKIE, &cookies)
                .header("x-csrf-token", &session.csrf)
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    serde_json::to_vec(app.state.settings.as_ref()).expect("json"),
                ))
                .expect("request"),
        )
        .await
        .expect("response");
    // 保存成功会返回 200；落盘失败时必须仍是 4xx 的明确拒绝，而不是 500
    if ok.status() != StatusCode::OK {
        assert_eq!(ok.status(), StatusCode::BAD_REQUEST);
        let json = body_json(ok).await;
        assert_eq!(json["ok"], false);
    }
}

#[tokio::test]
async fn account_crud_via_api() {
    let mock = MockServer::start().await;
    let (app, _dir) = build(&mock);
    let auth = bearer(WEBUI_TOKEN);

    // 用测试 Cookie 添加账号（nav 会走 mock）
    let create = app
        .router
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/api/accounts")
                .header(header::AUTHORIZATION, &auth)
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({
                        "cookie": bili_routine_rs_tests::support::test_cookie(),
                        "name": "集成测试账号"
                    })
                    .to_string(),
                ))
                .expect("request"),
        )
        .await
        .expect("response");
    assert_eq!(create.status(), StatusCode::CREATED);
    let json = body_json(create).await;
    let id = json["data"]["account"]["id"].as_i64().expect("id");
    assert_eq!(json["data"]["created"], true);
    // 响应里不允许出现 Cookie
    assert!(!json.to_string().contains("test-sessdata-placeholder"));

    // 库里是密文
    let raw: String = app
        .state
        .store
        .with_conn(move |conn| {
            Ok(conn.query_row(
                "SELECT cookie_encrypted FROM accounts WHERE id = ?1",
                [id],
                |row| row.get(0),
            )?)
        })
        .expect("raw");
    assert!(!raw.contains("test-sessdata-placeholder"));

    let list = app
        .router
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/accounts")
                .header(header::AUTHORIZATION, &auth)
                .body(Body::empty())
                .expect("request"),
        )
        .await
        .expect("response");
    let json = body_json(list).await;
    assert_eq!(json["data"]["accounts"].as_array().expect("array").len(), 1);

    let patch = app
        .router
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::PATCH)
                .uri(format!("/api/accounts/{id}"))
                .header(header::AUTHORIZATION, &auth)
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(r#"{"enabled":false}"#))
                .expect("request"),
        )
        .await
        .expect("response");
    assert_eq!(patch.status(), StatusCode::OK);

    let delete = app
        .router
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::DELETE)
                .uri(format!("/api/accounts/{id}"))
                .header(header::AUTHORIZATION, &auth)
                .body(Body::empty())
                .expect("request"),
        )
        .await
        .expect("response");
    assert_eq!(delete.status(), StatusCode::OK);
    assert!(account::list(&app.state.store).expect("list").is_empty());
}

#[tokio::test]
async fn settings_validation_rejects_bad_cron() {
    let mock = MockServer::start().await;
    // 同上：这里也要先 current() 读配置，干净检出下必须给隔离的 CONFIG_FILE。
    let dir = bili_routine_rs_tests::support::project_temp_dir("t");
    let _env = isolated_env(&dir, Some(WEBUI_TOKEN));
    let app = build_with(&mock, &dir, WEBUI_TOKEN);
    // 新语义：/api/settings 的载荷就是整份 Settings，cron 在 settings.schedule.cron
    let mut payload = Settings::clone(&app.state.settings);
    payload.schedule.cron = "not a cron".into();

    let response = app
        .router
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/api/settings")
                .header(header::AUTHORIZATION, bearer(WEBUI_TOKEN))
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(serde_json::to_vec(&payload).expect("json")))
                .expect("request"),
        )
        .await
        .expect("response");
    // 新语义：非法 cron 由 Settings::validate 拒绝，映射为 config_error（500），
    // 而不是旧 RuntimeSettings 路径的 bad_request（400）。关键是“拒绝且不落盘”。
    assert_eq!(response.status(), StatusCode::INTERNAL_SERVER_ERROR);
    let json = body_json(response).await;
    assert_eq!(json["ok"], false);
    assert_eq!(json["code"], "config_error");
    assert!(
        json["error"].as_str().unwrap_or_default().contains("cron"),
        "错误信息应指明 cron：{json}"
    );
    // 被拒绝的配置不得写回：app.state.settings 仍是合法的默认 cron
    assert_eq!(app.state.settings.schedule.cron, "0 9 * * *");
}

#[tokio::test]
async fn api_disabled_rejects_bearer_but_keeps_session_access() {
    let mock = MockServer::start().await;
    let dir = bili_routine_rs_tests::support::project_temp_dir("t");
    let _env = isolated_env(&dir, Some(WEBUI_TOKEN));
    let app = build_with_api(&mock, &dir, WEBUI_TOKEN, false);

    // 外部令牌调用被拒绝
    let bearer_resp = app
        .router
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/accounts")
                .header(header::AUTHORIZATION, bearer(WEBUI_TOKEN))
                .body(Body::empty())
                .expect("request"),
        )
        .await
        .expect("response");
    assert_eq!(bearer_resp.status(), StatusCode::FORBIDDEN);
    let json = body_json(bearer_resp).await;
    assert_eq!(json["ok"], false);
    assert!(json["error"]
        .as_str()
        .unwrap_or_default()
        .contains("HTTP API"));

    // 浏览器登录会话仍然可用，否则 WebUI 自身无法工作
    let (sid, session) = app.state.sessions.create();
    let cookies = format!("bili_session={sid}; bili_csrf={}", session.csrf);
    let session_resp = app
        .router
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/accounts")
                .header(header::COOKIE, &cookies)
                .body(Body::empty())
                .expect("request"),
        )
        .await
        .expect("response");
    assert_eq!(session_resp.status(), StatusCode::OK);
}

#[tokio::test]
async fn enabling_api_without_token_is_rejected_and_toggle_hot_reloads() {
    let mock = MockServer::start().await;
    let dir = bili_routine_rs_tests::support::project_temp_dir("t");
    let _env = isolated_env(&dir, Some(WEBUI_TOKEN));
    let app = build_with_api(&mock, &dir, WEBUI_TOKEN, false);
    let (sid, session) = app.state.sessions.create();
    let cookies = format!("bili_session={sid}; bili_csrf={}", session.csrf);

    // 1) 清空令牌同时开启 API：拒绝且不落盘
    let mut bad = Settings::clone(&app.state.settings);
    bad.web.token = String::new();
    bad.web.api_enabled = true;
    let resp = app
        .router
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/api/settings")
                .header(header::COOKIE, &cookies)
                .header("x-csrf-token", &session.csrf)
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(serde_json::to_vec(&bad).expect("json")))
                .expect("request"),
        )
        .await
        .expect("response");
    assert_eq!(resp.status(), StatusCode::INTERNAL_SERVER_ERROR);
    let json = body_json(resp).await;
    assert_eq!(json["code"], "config_error");
    assert!(json["error"]
        .as_str()
        .unwrap_or_default()
        .contains("HTTP API"));

    // 2) 保留令牌并开启 API：保存成功，且无需重启即可用 Bearer 调用
    let mut good = Settings::clone(&app.state.settings);
    good.web.api_enabled = true;
    let resp = app
        .router
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/api/settings")
                .header(header::COOKIE, &cookies)
                .header("x-csrf-token", &session.csrf)
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(serde_json::to_vec(&good).expect("json")))
                .expect("request"),
        )
        .await
        .expect("response");
    assert_eq!(resp.status(), StatusCode::OK);

    let after = app
        .router
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/accounts")
                .header(header::AUTHORIZATION, bearer(WEBUI_TOKEN))
                .body(Body::empty())
                .expect("request"),
        )
        .await
        .expect("response");
    assert_eq!(after.status(), StatusCode::OK);
}

#[tokio::test]
async fn static_assets_are_embedded_and_traversal_blocked() {
    let mock = MockServer::start().await;
    let (app, _dir) = build(&mock);

    // 前端已迁移为 React SPA：入口是 index.html，它引用带 hash 的 css/js。
    // 直接读嵌入资源拿到 HTML（走 "/" 会被认证中间件 303 到 /login，
    // 那个行为另有测试覆盖），再解析出真实资源路径去请求。
    let html = String::from_utf8(
        bili_routine_rs::web::embed::StaticAssets::get("index.html")
            .expect("static/index.html 缺失")
            .data
            .into_owned(),
    )
    .expect("index.html 不是合法 UTF-8");
    let css_path = html
        .split("/assets/")
        .skip(1)
        .map(|s| s.split(['"', '\'', '?']).next().unwrap_or(""))
        .find(|name| name.ends_with(".css"))
        .expect("index.html 未引用任何 css")
        .to_string();

    let css = app
        .router
        .clone()
        .oneshot(
            Request::builder()
                .uri(format!("/assets/{css_path}"))
                .body(Body::empty())
                .expect("request"),
        )
        .await
        .expect("response");
    assert_eq!(css.status(), StatusCode::OK);
    assert_eq!(
        css.headers()
            .get(header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok()),
        Some("text/css; charset=utf-8")
    );

    let traversal = app
        .router
        .clone()
        .oneshot(
            Request::builder()
                .uri("/assets/..%2f..%2fCargo.toml")
                .body(Body::empty())
                .expect("request"),
        )
        .await
        .expect("response");
    assert_eq!(traversal.status(), StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn sse_stream_does_not_block_tasks() {
    let mock = MockServer::start().await;
    let (app, _dir) = build(&mock);
    // 订阅后即使不读取，publish 也应立即返回
    let _rx = app.state.bus.subscribe();
    for i in 0..10_000 {
        app.state.bus.publish(
            bili_routine_rs::scheduler::EventKind::TaskLog,
            format!("line {i}"),
        );
    }
    assert!(app.state.bus.receiver_count() >= 1);
}

// ---------------------------------------------------------------- config.toml 相关

/// 环境变量作用域：把 `CONFIG_FILE` 指到一个不存在的路径，密钥走环境变量。
///
/// 等价于「首次启动、本机还没有 config.toml」，且不会读写仓库里真实的 config.toml。
fn isolated_env(dir: &tempfile::TempDir, token: Option<&str>) -> EnvGuard {
    let config_file = dir.path().join("absent.toml").display().to_string();
    let mut vars = vec![
        ("CONFIG_FILE", config_file),
        ("ENCRYPTION_KEY", EnvGuard::test_encryption_key()),
    ];
    if let Some(token) = token {
        vars.push(("WEBUI_TOKEN", token.to_string()));
    }
    EnvGuard::with_vars(vars)
}

#[tokio::test]
async fn starts_with_defaults_when_config_toml_is_absent() {
    let mock = MockServer::start().await;
    let dir = bili_routine_rs_tests::support::project_temp_dir("t");
    let _env = isolated_env(&dir, None);

    // 没有 config.toml：自动生成默认配置并继续使用内置默认值 —— 端口 23386、无访问令牌
    let settings = Settings::load().expect("load defaults");
    assert_eq!(settings.web.bind, "0.0.0.0:23386");
    assert!(settings.web.token.is_empty(), "默认不要求令牌");
    assert!(!settings.token_required());
    assert_eq!(settings.schedule.cron, "0 9 * * *");
    assert!(settings.schedule.enabled);
    assert!(settings.db_path.ends_with("bili.db"));
    // 首次启动会自动把默认配置写到 CONFIG_FILE 指向的位置
    assert!(dir.path().join("absent.toml").exists());

    // 免登录：未带任何凭据也能直接访问受保护接口
    let app = build_with(&mock, &dir, "");
    let accounts = app
        .router
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/accounts")
                .body(Body::empty())
                .expect("request"),
        )
        .await
        .expect("response");
    assert_eq!(accounts.status(), StatusCode::OK);

    let health = app
        .router
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/health")
                .body(Body::empty())
                .expect("request"),
        )
        .await
        .expect("response");
    assert_eq!(health.status(), StatusCode::OK);
    let json = body_json(health).await;
    assert_eq!(json["status"], "ok");
    assert_eq!(json["scheduler"]["enabled"], true);
}

#[tokio::test]
async fn missing_config_file_plus_env_webui_token_is_enforced() {
    let dir = bili_routine_rs_tests::support::project_temp_dir("t");
    let _env = isolated_env(&dir, Some("env-provided-webui-token"));

    // 环境变量只做 Docker 覆盖：没有 config.toml 时 WEBUI_TOKEN 依然生效
    let settings = Settings::load().expect("load");
    assert_eq!(settings.web.token, "env-provided-webui-token");
    assert!(settings.token_required());
    // 环境变量提供密钥时优先使用，不读取/生成密钥文件
    assert_eq!(settings.encryption_key_hex, EnvGuard::test_encryption_key());
}

#[tokio::test]
async fn first_start_generates_config_and_encryption_key() {
    let dir = bili_routine_rs_tests::support::project_temp_dir("t");
    let config_file = dir.path().join("cfg/config.toml");
    let db_path = dir.path().join("data/bili.db");
    let _env = EnvGuard::with_vars(vec![
        ("CONFIG_FILE", config_file.display().to_string()),
        ("DB_PATH", db_path.display().to_string()),
    ]);

    let settings = Settings::load().expect("load");
    assert!(config_file.exists(), "首次启动应生成 config.toml");
    assert_eq!(settings.encryption_key_hex.len(), 64);
    assert!(settings
        .encryption_key_hex
        .chars()
        .all(|c| c.is_ascii_hexdigit()));

    let key_file = dir.path().join("data/encryption.key");
    assert!(key_file.exists(), "首次启动应生成 encryption.key");
    let file_key = std::fs::read_to_string(&key_file).expect("read key");
    assert_eq!(file_key.trim(), settings.encryption_key_hex);

    // 再次加载复用同一密钥，不会重新生成
    let again = Settings::load().expect("reload");
    assert_eq!(again.encryption_key_hex, settings.encryption_key_hex);

    // 自动生成的配置可被再次解析，且不包含密钥
    let raw = std::fs::read_to_string(&config_file).expect("read config");
    assert!(!raw.contains(&settings.encryption_key_hex));
    assert!(raw.contains("db_path"));
}

#[tokio::test]
async fn env_encryption_key_takes_precedence_over_key_file() {
    let dir = bili_routine_rs_tests::support::project_temp_dir("t");
    let _env = EnvGuard::with_vars(vec![
        (
            "CONFIG_FILE",
            dir.path().join("config.toml").display().to_string(),
        ),
        (
            "DB_PATH",
            dir.path().join("data/bili.db").display().to_string(),
        ),
        ("ENCRYPTION_KEY", EnvGuard::test_encryption_key()),
    ]);

    let settings = Settings::load().expect("load");
    assert_eq!(settings.encryption_key_hex, EnvGuard::test_encryption_key());
    assert!(
        !dir.path().join("data/encryption.key").exists(),
        "环境变量提供密钥时不应创建密钥文件"
    );
    assert!(dir.path().join("config.toml").exists());
}

#[tokio::test]
async fn invalid_key_file_is_rejected_without_leaking_content() {
    let dir = bili_routine_rs_tests::support::project_temp_dir("t");
    let data = dir.path().join("data");
    std::fs::create_dir_all(&data).expect("mkdir");
    std::fs::write(data.join("encryption.key"), "not-a-valid-key").expect("write key");
    let _env = EnvGuard::with_vars(vec![
        (
            "CONFIG_FILE",
            dir.path().join("config.toml").display().to_string(),
        ),
        ("DB_PATH", data.join("bili.db").display().to_string()),
    ]);

    let err = Settings::load().expect_err("invalid key file must fail");
    let text = err.to_string();
    assert!(
        text.contains("encryption.key"),
        "错误信息应包含密钥文件路径：{text}"
    );
    assert!(
        !text.contains("not-a-valid-key"),
        "错误信息不得回显密钥内容"
    );
}

#[tokio::test]
async fn api_accounts_requires_token_when_web_token_configured() {
    let mock = MockServer::start().await;
    let dir = bili_routine_rs_tests::support::project_temp_dir("t");
    let _env = isolated_env(&dir, Some(WEBUI_TOKEN));

    // 配置了 web.token → 未带令牌访问 /api/accounts 必须 401
    let app = build_with(&mock, &dir, WEBUI_TOKEN);
    let anonymous = app
        .router
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/accounts")
                .body(Body::empty())
                .expect("request"),
        )
        .await
        .expect("response");
    assert_eq!(anonymous.status(), StatusCode::UNAUTHORIZED);
    let json = body_json(anonymous).await;
    assert_eq!(json["ok"], false);
    assert_eq!(json["code"], "unauthorized");

    // 带正确令牌则放行
    let authorized = app
        .router
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/accounts")
                .header(header::AUTHORIZATION, bearer(WEBUI_TOKEN))
                .body(Body::empty())
                .expect("request"),
        )
        .await
        .expect("response");
    assert_eq!(authorized.status(), StatusCode::OK);
}

#[tokio::test]
async fn api_accounts_is_public_when_web_token_is_empty() {
    let mock = MockServer::start().await;
    let dir = bili_routine_rs_tests::support::project_temp_dir("t");
    let _env = isolated_env(&dir, None);

    // 未配置 web.token → 免登录，同一请求返回 200
    let app = build_with(&mock, &dir, "");
    let anonymous = app
        .router
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/accounts")
                .body(Body::empty())
                .expect("request"),
        )
        .await
        .expect("response");
    assert_eq!(anonymous.status(), StatusCode::OK);
    let json = body_json(anonymous).await;
    assert_eq!(json["ok"], true);
    assert_eq!(json["data"]["accounts"].as_array().expect("array").len(), 0);
}
