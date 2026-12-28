//! 账号分组、批量导入、失败重试、执行耗时这四项后端能力的集成测试。
//!
//! 全部打到本地 mock（见 `tests/support.rs`），不访问真实 B 站。

use axum::body::Body;
use axum::http::{header, Method, Request, StatusCode};
use bili_routine_rs::bilibili::CookieJar;
use bili_routine_rs::config::Settings;
use bili_routine_rs::crypto::CryptoKey;
use bili_routine_rs::scheduler::EventBus;
use bili_routine_rs::scheduler::Scheduler;
use bili_routine_rs::store::{account, logs, AccountPatch, LogLevel, RunTrigger, Store};
use bili_routine_rs::tasks::{RunScope, TaskRunner};
use bili_routine_rs::web::{self, AppState};
use http_body_util::BodyExt;
use serde_json::json;
use std::sync::Arc;
use tower::ServiceExt;

use bili_routine_rs_tests::support::{test_cookie, EnvGuard, MockServer, MockState};

const WEBUI_TOKEN: &str = "test-webui-token-placeholder";

fn bearer() -> String {
    format!("Bearer {WEBUI_TOKEN}")
}

struct TestApp {
    router: axum::Router,
    state: AppState,
}

fn build(mock: &MockServer, dir: &tempfile::TempDir) -> TestApp {
    build_with_client(mock.client(), dir)
}

fn build_with_client(
    client: bili_routine_rs::bilibili::BiliClient,
    dir: &tempfile::TempDir,
) -> TestApp {
    let store = Arc::new(Store::open(dir.path().join("bili.db")).expect("store"));
    let crypto = Arc::new(CryptoKey::from_bytes(&[13u8; 32]).expect("key"));
    let bus = EventBus::default();
    let runner = TaskRunner::new(
        store.clone(),
        client.clone(),
        crypto.clone(),
        bus.clone(),
        1,
    );
    let scheduler = Scheduler::new(
        runner,
        store.clone(),
        bus.clone(),
        chrono_tz::Asia::Shanghai,
        1,
        None,
    );
    let settings = Settings {
        encryption_key_hex: EnvGuard::test_encryption_key(),
        web: bili_routine_rs::config::WebConfig {
            token: WEBUI_TOKEN.to_string(),
            api_enabled: true,
            ..Default::default()
        },
        // 重试测试要快：把任务间的随机延迟压到 0
        network: bili_routine_rs::config::NetworkConfig {
            delay_min_secs: 0,
            delay_max_secs: 0,
            ..Default::default()
        },
        ..Settings::default()
    };
    let state = AppState {
        store,
        crypto,
        client,
        scheduler,
        bus,
        webui_token: Arc::new(
            web::WebuiGuard::new(&settings.web.token).with_api_enabled(settings.web.api_enabled),
        ),
        settings: Arc::new(settings),
        sessions: Arc::new(web::auth::SessionStore::default()),
        login: Arc::new(web::LoginStateStore::default()),
    };
    let router = web::router(state.clone());
    TestApp { router, state }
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

async fn post_json(
    app: &TestApp,
    uri: &str,
    body: serde_json::Value,
) -> (StatusCode, serde_json::Value) {
    let response = app
        .router
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri(uri)
                .header(header::AUTHORIZATION, bearer())
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(serde_json::to_vec(&body).expect("json")))
                .expect("request"),
        )
        .await
        .expect("response");
    let status = response.status();
    (status, body_json(response).await)
}

async fn get(app: &TestApp, uri: &str) -> (StatusCode, serde_json::Value) {
    let response = app
        .router
        .clone()
        .oneshot(
            Request::builder()
                .uri(uri)
                .header(header::AUTHORIZATION, bearer())
                .body(Body::empty())
                .expect("request"),
        )
        .await
        .expect("response");
    let status = response.status();
    (status, body_json(response).await)
}

/// 把 `CONFIG_FILE` 指到临时目录的 `config/config.toml`，避免读写仓库里真实的配置。
fn isolated_env(dir: &tempfile::TempDir) -> EnvGuard {
    EnvGuard::with_vars(vec![
        (
            "CONFIG_FILE",
            dir.path().join("config/config.toml").display().to_string(),
        ),
        ("ENCRYPTION_KEY", EnvGuard::test_encryption_key()),
    ])
}

fn cookie_for(uid: &str) -> String {
    format!("SESSDATA=sess-{uid}; bili_jct=jct-{uid}; DedeUserID={uid}; buvid3=BUVID{uid}")
}

// ------------------------------------------------------------------ 账号分组

#[tokio::test]
async fn account_group_round_trips_through_the_api() {
    let mock = MockServer::start().await;
    let dir = bili_routine_rs_tests::support::project_temp_dir("t");
    let _env = isolated_env(&dir);
    let app = build(&mock, &dir);

    let (status, body) = post_json(
        &app,
        "/api/accounts",
        json!({ "cookie": test_cookie(), "name": "分组账号", "group": "  主力  " }),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "创建失败：{body}");
    let id = body["data"]["account"]["id"].as_i64().expect("id");
    assert_eq!(body["data"]["account"]["group"], "主力", "分组要去空白");

    // 列表里带 group
    let (_, list) = get(&app, "/api/accounts").await;
    assert_eq!(list["data"]["accounts"][0]["group"], "主力");

    // PATCH 改分组
    let response = app
        .router
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::PATCH)
                .uri(format!("/api/accounts/{id}"))
                .header(header::AUTHORIZATION, bearer())
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(r#"{"group":"备用"}"#))
                .expect("request"),
        )
        .await
        .expect("response");
    assert_eq!(response.status(), StatusCode::OK);
    let body = body_json(response).await;
    assert_eq!(body["data"]["account"]["group"], "备用");

    // PATCH 只改别的字段：分组不能被动过
    let response = app
        .router
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::PATCH)
                .uri(format!("/api/accounts/{id}"))
                .header(header::AUTHORIZATION, bearer())
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(r#"{"note":"只改备注"}"#))
                .expect("request"),
        )
        .await
        .expect("response");
    let body = body_json(response).await;
    assert_eq!(
        body["data"]["account"]["group"], "备用",
        "未提交 group 时不应改动"
    );

    // 传空串 = 移出分组
    let response = app
        .router
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::PATCH)
                .uri(format!("/api/accounts/{id}"))
                .header(header::AUTHORIZATION, bearer())
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(r#"{"group":""}"#))
                .expect("request"),
        )
        .await
        .expect("response");
    let body = body_json(response).await;
    assert_eq!(body["data"]["account"]["group"], "");
}

fn temp_store() -> (Store, tempfile::TempDir) {
    let dir = bili_routine_rs_tests::support::project_temp_dir("t");
    let store = Store::open(dir.path().join("bili.db")).expect("store");
    (store, dir)
}

#[tokio::test]
async fn account_medals_endpoint_returns_anchor_choices_without_cookie() {
    let mock = MockServer::start_with(MockState {
        medals: vec![(1, 0), (2, 1)],
        ..MockState::default()
    })
    .await;
    let dir = bili_routine_rs_tests::support::project_temp_dir("t");
    let _env = isolated_env(&dir);
    let app = build(&mock, &dir);

    let (status, body) = post_json(
        &app,
        "/api/accounts",
        json!({ "cookie": test_cookie(), "name": "名单账号" }),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "创建失败：{body}");
    let id = body["data"]["account"]["id"].as_i64().expect("id");

    let (status, body) = get(&app, &format!("/api/accounts/{id}/medals")).await;
    assert_eq!(status, StatusCode::OK, "读取失败：{body}");
    let medals = body["data"]["medals"].as_array().expect("medals array");
    assert_eq!(medals.len(), 2);
    assert_eq!(medals[0]["uid"], "9001");
    assert_eq!(medals[0]["name"], "主播1");
    assert_eq!(medals[0]["level"], 5);
    assert_eq!(medals[0]["is_lighted"], false);
    assert_eq!(medals[1]["uid"], "9002");
    assert_eq!(medals[1]["is_lighted"], true);
    let text = body.to_string().to_lowercase();
    assert!(!text.contains("sessdata"), "响应不得包含 Cookie 字段");
    assert!(!text.contains("cookie"), "响应不得包含 Cookie 字段");

    let (status, _) = get(&app, "/api/accounts/999999/medals").await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[test]
fn group_is_capped_and_stripped_of_control_chars() {
    let long = "组".repeat(50);
    let cleaned = account::sanitize_group(&long);
    assert_eq!(cleaned.chars().count(), account::MAX_GROUP_LEN);
    assert_eq!(account::sanitize_group("a\r\nb"), "ab");
    assert_eq!(account::sanitize_group("   "), "");
}

#[test]
fn group_is_written_to_the_database_not_just_the_view() {
    let (store, _dir) = temp_store();
    let key = CryptoKey::from_bytes(&[21u8; 32]).expect("key");
    let jar = CookieJar::parse_cookie_header(&cookie_for("20001"));
    let created = account::insert_with_cookie(&store, &key, "落库账号", &jar, Some("落库组"))
        .expect("insert");
    assert_eq!(created.group, "落库组");

    let id = created.id;
    let stored: String = store
        .with_conn(move |conn| {
            Ok(conn.query_row(
                "SELECT \"group\" FROM accounts WHERE id = ?1",
                [id],
                |row| row.get(0),
            )?)
        })
        .expect("read");
    assert_eq!(stored, "落库组");
}

// ------------------------------------------------------------------ 批量导入

#[tokio::test]
async fn import_creates_multiple_accounts_and_keeps_cookies_secret() {
    let mock = MockServer::start().await;
    let dir = bili_routine_rs_tests::support::project_temp_dir("t");
    let _env = isolated_env(&dir);
    let app = build(&mock, &dir);

    let (status, body) = post_json(
        &app,
        "/api/accounts/import",
        json!({
            "accounts": [
                { "name": "账号甲", "cookie": cookie_for("30001"), "group": "甲组" },
                { "name": "账号乙", "cookie": cookie_for("30002"), "group": "乙组" },
                { "name": "账号丙", "cookie": cookie_for("30003") }
            ]
        }),
    )
    .await;

    assert_eq!(status, StatusCode::OK, "导入失败：{body}");
    assert_eq!(body["ok"], true);
    assert_eq!(body["data"]["imported"], 3);
    assert_eq!(body["data"]["created"], 3);
    assert_eq!(body["data"]["failed"].as_array().expect("array").len(), 0);

    // 响应里绝不能出现任何 Cookie 片段
    let text = body.to_string();
    assert!(!text.contains("sess-30001"), "响应泄露了 Cookie：{text}");
    assert!(!text.contains("jct-"), "响应泄露了 bili_jct：{text}");

    // 三个账号都落库了，分组也一并写进去
    let accounts = account::list(&app.state.store).expect("list");
    assert_eq!(accounts.len(), 3);
    let mut groups: Vec<String> = accounts.iter().map(|a| a.group.clone()).collect();
    groups.sort();
    assert_eq!(
        groups,
        vec!["", "乙组", "甲组"],
        "空串表示未分组，排在字典序最前"
    );

    // 库里全是密文
    let raw: Vec<String> = app
        .state
        .store
        .with_conn(|conn| {
            let mut stmt = conn.prepare("SELECT cookie_encrypted FROM accounts")?;
            let rows = stmt
                .query_map([], |row| row.get::<_, String>(0))?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            Ok(rows)
        })
        .expect("read raw");
    assert_eq!(raw.len(), 3);
    for cipher in &raw {
        assert!(!cipher.contains("sess-"), "数据库里出现了明文 Cookie");
        assert!(!cipher.contains("jct-"), "数据库里出现了明文 bili_jct");
    }
}

#[tokio::test]
async fn import_does_not_abort_on_a_bad_entry() {
    // 第二个 Cookie 被 mock 判为登录失效
    let initial = bili_routine_rs_tests::support::MockState {
        nav_relogin_cookies: vec!["sess-bad".to_string()],
        ..Default::default()
    };
    let mock = MockServer::start_with(initial).await;
    let dir = bili_routine_rs_tests::support::project_temp_dir("t");
    let _env = isolated_env(&dir);
    let app = build(&mock, &dir);

    let (status, body) = post_json(
        &app,
        "/api/accounts/import",
        json!({
            "accounts": [
                { "name": "好账号", "cookie": cookie_for("40001") },
                { "name": "坏账号", "cookie": "SESSDATA=sess-bad; bili_jct=j; DedeUserID=40002" },
                { "name": "缺字段", "cookie": "SESSDATA=only-sess; bili_jct=j" }
            ]
        }),
    )
    .await;

    assert_eq!(status, StatusCode::OK, "单条失败不该让整个请求失败：{body}");
    assert_eq!(body["data"]["imported"], 1);
    assert_eq!(body["data"]["created"], 1);

    let failed = body["data"]["failed"].as_array().expect("failed array");
    assert_eq!(failed.len(), 2, "应有两条失败：{failed:?}");
    assert_eq!(failed[0]["index"], 1);
    assert_eq!(failed[0]["name"], "坏账号");
    assert_eq!(failed[0]["code"], "relogin_required");
    assert_eq!(failed[1]["index"], 2);
    assert_eq!(failed[1]["code"], "relogin_required");

    // 失败原因里不能出现 Cookie 值
    let text = body.to_string();
    assert!(!text.contains("sess-bad"), "失败原因泄露了 Cookie：{text}");
    assert!(!text.contains("only-sess"), "失败原因泄露了 Cookie：{text}");

    // 只有好的那条落库
    assert_eq!(account::list(&app.state.store).expect("list").len(), 1);
}

#[tokio::test]
async fn import_rejects_empty_and_oversized_batches() {
    let mock = MockServer::start().await;
    let dir = bili_routine_rs_tests::support::project_temp_dir("t");
    let _env = isolated_env(&dir);
    let app = build(&mock, &dir);

    let (status, body) = post_json(&app, "/api/accounts/import", json!({ "accounts": [] })).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(body["code"], "bad_request");

    let too_many: Vec<serde_json::Value> = (0
        ..bili_routine_rs::web::api::accounts::MAX_IMPORT_BATCH + 1)
        .map(|i| json!({ "cookie": cookie_for(&format!("5{i:04}")) }))
        .collect();
    let (status, body) = post_json(
        &app,
        "/api/accounts/import",
        json!({ "accounts": too_many }),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert!(
        body["error"]
            .as_str()
            .unwrap_or_default()
            .contains(&bili_routine_rs::web::api::accounts::MAX_IMPORT_BATCH.to_string()),
        "错误信息应说明上限：{body}"
    );
    // 超限时一条都不该写入
    assert!(account::list(&app.state.store).expect("list").is_empty());
}

// ------------------------------------------------------------------ 失败重试

/// 写一份临时 config.toml：延迟压到 0（否则重试要跑几十秒），并设置 `max_retries`。
fn write_config(retries: u32) {
    let mut settings = Settings {
        encryption_key_hex: EnvGuard::test_encryption_key(),
        ..Settings::default()
    };
    settings.network.delay_min_secs = 0;
    settings.network.delay_max_secs = 0;
    settings.schedule.max_retries = retries;
    settings.save().expect("save config");
}

/// 一个「连不上」的上游：先占用端口拿到地址，再把它释放掉。
async fn dead_base_url() -> String {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind probe");
    let addr = listener.local_addr().expect("addr");
    drop(listener);
    format!("http://{addr}")
}

/// 等该账号跑完。
///
/// 不能在 `run_now` 返回后立刻轮询 `running().contains()`：`run_now` 是 spawn 的，
/// `try_begin` 发生在 spawn 之后的第一次 poll 里，刚返回时集合还是空的——
/// 直接轮询会“看到空闲”而误判成已完成。
///
/// 所以调用方必须**在 `run_now` 之前**拿到 receiver 再传进来：先等 `run_started`
/// 确认真的开跑了，再等 `running()` 清空。
async fn wait_for_run_to_finish(
    rx: &mut tokio::sync::broadcast::Receiver<bili_routine_rs::scheduler::EventEnvelope>,
    app: &TestApp,
    account_id: i64,
) {
    let started = tokio::time::timeout(std::time::Duration::from_secs(20), async {
        loop {
            match rx.recv().await {
                Ok(event) if event.kind == "run_started" => return,
                Ok(_) | Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
                Err(_) => return,
            }
        }
    })
    .await;
    assert!(started.is_ok(), "20 秒内没有看到 run_started 事件");

    for _ in 0..800 {
        if !app.state.scheduler.running().contains(account_id) {
            // 集合清空在 spawn 的最后一行，再等一拍让落库完成
            tokio::time::sleep(std::time::Duration::from_millis(100)).await;
            return;
        }
        tokio::time::sleep(std::time::Duration::from_millis(25)).await;
    }
    let dbg_runs = logs::recent_runs(&app.state.store, 20).unwrap_or_default();
    let dbg_logs = logs::recent(&app.state.store, 40).unwrap_or_default();
    panic!(
        "账号 {account_id} 的运行没有在预期时间内结束；runs={:?} logs={:?}",
        dbg_runs
            .iter()
            .map(|r| (r.id, r.status.clone(), r.duration_ms()))
            .collect::<Vec<_>>(),
        dbg_logs
            .iter()
            .map(|l| l.message.clone())
            .collect::<Vec<_>>()
    );
}

/// 「上游连不上」得到 `Upstream`（不是 `Relogin`），最终状态是 `failed`，
/// 这正是重试该生效的场景。这里让整个客户端指向一个已关闭的端口。
#[tokio::test]
async fn failure_is_retried_max_retries_times() {
    let dir = bili_routine_rs_tests::support::project_temp_dir("t");
    let _env = isolated_env(&dir);
    write_config(2);

    let client = bili_routine_rs::bilibili::BiliClient::new(
        dead_base_url().await,
        std::time::Duration::from_secs(2),
    )
    .expect("client");
    let app = build_with_client(client, &dir);
    let jar = CookieJar::parse_cookie_header(&test_cookie());
    let acc =
        account::insert_with_cookie(&app.state.store, &app.state.crypto, "重试账号", &jar, None)
            .expect("insert");

    let mut rx = app.state.bus.subscribe();
    app.state
        .scheduler
        .run_now(acc.id, RunTrigger::Manual)
        .await
        .expect("run_now");
    wait_for_run_to_finish(&mut rx, &app, acc.id).await;

    // 首次 + 2 次重试 = 3 条 run 记录（每次尝试都独立落一条）
    let runs = logs::recent_runs(&app.state.store, 50).expect("runs");
    assert_eq!(
        runs.len(),
        3,
        "max_retries=2 时应有 1 次原始尝试 + 2 次重试，实际 {} 条",
        runs.len()
    );
    assert!(runs.iter().all(|r| r.status == "failed"));

    // 每次重试都有一条 Info 日志说明是第几次
    let entries = logs::recent(&app.state.store, 100).expect("logs");
    let retry_lines: Vec<&str> = entries
        .iter()
        .filter(|e| e.message.contains("次重试"))
        .map(|e| e.message.as_str())
        .collect();
    assert_eq!(retry_lines.len(), 2, "应恰好两条重试日志：{retry_lines:?}");
    assert!(
        retry_lines.iter().any(|m| m.contains("第 1/2 次")),
        "缺少第 1 次重试的日志：{retry_lines:?}"
    );
    assert!(
        retry_lines.iter().any(|m| m.contains("第 2/2 次")),
        "缺少第 2 次重试的日志：{retry_lines:?}"
    );

    let refreshed = account::get(&app.state.store, acc.id)
        .expect("get")
        .expect("exists");
    assert_eq!(
        refreshed.last_status.map(|s| s.as_str().to_string()),
        Some("failed".to_string())
    );
}

#[tokio::test]
async fn max_retries_zero_means_a_single_attempt() {
    let dir = bili_routine_rs_tests::support::project_temp_dir("t");
    let _env = isolated_env(&dir);
    write_config(0);

    let client = bili_routine_rs::bilibili::BiliClient::new(
        dead_base_url().await,
        std::time::Duration::from_secs(2),
    )
    .expect("client");
    let app = build_with_client(client, &dir);
    let jar = CookieJar::parse_cookie_header(&test_cookie());
    let acc = account::insert_with_cookie(
        &app.state.store,
        &app.state.crypto,
        "不重试账号",
        &jar,
        None,
    )
    .expect("insert");

    let mut rx = app.state.bus.subscribe();
    app.state
        .scheduler
        .run_now(acc.id, RunTrigger::Manual)
        .await
        .expect("run_now");
    wait_for_run_to_finish(&mut rx, &app, acc.id).await;

    let runs = logs::recent_runs(&app.state.store, 50).expect("runs");
    assert_eq!(runs.len(), 1, "max_retries=0 时只应尝试一次");
    let entries = logs::recent(&app.state.store, 100).expect("logs");
    assert!(
        !entries.iter().any(|e| e.message.contains("次重试")),
        "max_retries=0 不应产生重试日志"
    );
}

#[tokio::test]
async fn relogin_is_not_retried() {
    let mock = MockServer::start().await;
    let dir = bili_routine_rs_tests::support::project_temp_dir("t");
    let _env = isolated_env(&dir);
    write_config(3);
    assert_eq!(
        Settings::load().expect("reload").schedule.max_retries,
        3,
        "配置应能热读回 max_retries"
    );

    let app = build(&mock, &dir);
    let jar = CookieJar::parse_cookie_header(&test_cookie());
    let acc =
        account::insert_with_cookie(&app.state.store, &app.state.crypto, "过期账号", &jar, None)
            .expect("insert");

    // nav 返回 -101 → Relogin
    mock.set(|s| s.logged_in = false);

    let mut rx = app.state.bus.subscribe();
    app.state
        .scheduler
        .run_now(acc.id, RunTrigger::Manual)
        .await
        .expect("run");
    wait_for_run_to_finish(&mut rx, &app, acc.id).await;

    let latest = logs::latest_run_for(&app.state.store, acc.id)
        .expect("query")
        .expect("run record");
    assert_eq!(latest.status, "relogin", "应被判为需要重新登录");

    // 只有一次尝试：Relogin 不重试
    let runs = logs::recent_runs(&app.state.store, 50).expect("runs");
    assert_eq!(runs.len(), 1, "需要重新登录时不应重试");

    // nav 也只被打了一次
    let nav_calls = mock.count("/x/web-interface/nav");
    assert_eq!(
        nav_calls, 1,
        "需要重新登录时不应重试，实际调用 {nav_calls} 次"
    );

    let entries = logs::recent(&app.state.store, 100).expect("logs");
    assert!(
        !entries.iter().any(|e| e.message.contains("次重试")),
        "Relogin 不应产生重试日志"
    );

    let refreshed = account::get(&app.state.store, acc.id)
        .expect("get")
        .expect("exists");
    assert_eq!(
        refreshed.last_status.map(|s| s.as_str().to_string()),
        Some("relogin".to_string())
    );
}

// ------------------------------------------------------------------ 执行耗时

#[tokio::test]
async fn run_records_expose_duration_ms() {
    let mock = MockServer::start().await;
    let dir = bili_routine_rs_tests::support::project_temp_dir("t");
    let _env = isolated_env(&dir);
    let app = build(&mock, &dir);

    // runs.account_id 有外键约束，先建一个真账号
    let jar = CookieJar::parse_cookie_header(&test_cookie());
    let acc =
        account::insert_with_cookie(&app.state.store, &app.state.crypto, "耗时账号", &jar, None)
            .expect("insert");

    // 直接往库里造两条运行记录：一条已结束、一条还在跑
    let finished = logs::start_run(&app.state.store, acc.id, RunTrigger::Manual).expect("start");
    logs::finish_run(&app.state.store, finished, "success", "完成").expect("finish");
    let _running = logs::start_run(&app.state.store, acc.id, RunTrigger::Schedule).expect("start");

    let (status, body) = get(&app, "/api/logs/runs?limit=10").await;
    assert_eq!(status, StatusCode::OK, "请求失败：{body}");

    let runs = body["data"]["runs"].as_array().expect("runs array");
    assert_eq!(runs.len(), 2);

    // 最新的是那条未结束的
    assert_eq!(runs[0]["status"], "running");
    assert!(
        runs[0]["duration_ms"].is_null(),
        "未结束的运行 duration_ms 应为 null：{}",
        runs[0]
    );

    let done = runs
        .iter()
        .find(|r| r["status"] == "success")
        .expect("已结束的运行");
    let duration = done["duration_ms"]
        .as_i64()
        .unwrap_or_else(|| panic!("已结束的运行应有 duration_ms：{done}"));
    assert!(duration >= 0, "耗时为负：{duration}");
    assert!(done["finished_at"].is_string());
    assert!(done["started_at"].is_string());

    // 原有 /api/logs/recent 的形状保持不变（只加不改）
    let (status, recent) = get(&app, "/api/logs/recent?limit=10").await;
    assert_eq!(status, StatusCode::OK);
    assert!(recent["data"]["logs"].is_array());
}

#[test]
fn duration_is_measured_in_milliseconds_and_never_negative() {
    let (store, _dir) = temp_store();
    let key = CryptoKey::from_bytes(&[37u8; 32]).expect("key");
    let jar = CookieJar::parse_cookie_header(&cookie_for("60002"));
    let acc = account::insert_with_cookie(&store, &key, "耗时", &jar, None).expect("insert");

    let id = logs::start_run(&store, acc.id, RunTrigger::Manual).expect("start");
    logs::finish_run(&store, id, "success", "完成").expect("finish");
    let record = logs::latest_run_for(&store, acc.id)
        .expect("query")
        .expect("record");
    let ms = record.duration_ms().expect("已结束的运行应有耗时");
    // 刚跑完，必然是毫秒量级（不到一分钟）
    assert!((0..60_000).contains(&ms), "耗时异常：{ms}");
    assert!(record.finished_at.expect("finished") >= record.started_at);
}

#[test]
fn patch_group_reaches_the_row() {
    let (store, _dir) = temp_store();
    let key = CryptoKey::from_bytes(&[31u8; 32]).expect("key");
    let jar = CookieJar::parse_cookie_header(&cookie_for("60001"));
    let acc = account::insert_with_cookie(&store, &key, "patch", &jar, None).expect("insert");
    let updated = account::update(
        &store,
        acc.id,
        AccountPatch {
            group: Some("patch 组".into()),
            ..Default::default()
        },
        &key,
    )
    .expect("update");
    assert_eq!(updated.group, "patch 组");
}

// ------------------------------------------------------------------ 账号头像

#[tokio::test]
async fn account_face_is_exposed_and_backfilled() {
    let mock = MockServer::start().await;
    let dir = bili_routine_rs_tests::support::project_temp_dir("t");
    let _env = isolated_env(&dir);
    let app = build(&mock, &dir);

    // 模拟升级前的老账号：库里有记录但 face 是空串
    let key = CryptoKey::from_bytes(&[41u8; 32]).expect("key");
    let jar = CookieJar::parse_cookie_header(&cookie_for("70001"));
    let acc =
        account::insert_with_cookie(&app.state.store, &key, "老账号", &jar, None).expect("insert");
    assert_eq!(acc.face, "");

    let (_, list) = get(&app, "/api/accounts").await;
    assert_eq!(list["data"]["accounts"][0]["face"], "");

    // 回填只打公开 card 接口，不碰 Cookie
    bili_routine_rs::web::api::accounts::backfill_faces(app.state.clone()).await;
    assert_eq!(mock.count("/x/web-interface/card"), 1);
    let (_, list) = get(&app, "/api/accounts").await;
    assert_eq!(
        list["data"]["accounts"][0]["face"],
        "https://i0.hdslb.com/bfs/face/test-70001.jpg"
    );

    // 已有点赞头像的账号再次回填不应重复请求
    bili_routine_rs::web::api::accounts::backfill_faces(app.state.clone()).await;
    assert_eq!(mock.count("/x/web-interface/card"), 1);
}

#[tokio::test]
async fn new_account_gets_face_from_nav() {
    let mock = MockServer::start().await;
    let dir = bili_routine_rs_tests::support::project_temp_dir("t");
    let _env = isolated_env(&dir);
    let app = build(&mock, &dir);

    let (status, body) = post_json(
        &app,
        "/api/accounts",
        json!({ "cookie": cookie_for("70002") }),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "创建失败：{body}");
    assert_eq!(
        body["data"]["account"]["face"],
        "https://i0.hdslb.com/bfs/face/test-70002.jpg"
    );

    let (_, list) = get(&app, "/api/accounts").await;
    assert_eq!(
        list["data"]["accounts"][0]["face"],
        "https://i0.hdslb.com/bfs/face/test-70002.jpg"
    );
}

#[tokio::test]
async fn user_face_rejects_zero_mid_and_uses_card_api() {
    let mock = MockServer::start().await;
    let client = mock.client();
    assert!(client.user_face(0).await.is_err());
    let face = client.user_face(10086).await.expect("card");
    assert_eq!(face, "https://i0.hdslb.com/bfs/face/test-10086.jpg");
    assert_eq!(mock.count("/x/web-interface/card"), 1);
}

#[tokio::test]
async fn run_endpoint_can_target_single_task() {
    let mock = MockServer::start_with(MockState {
        manga_status: 0,
        ..MockState::default()
    })
    .await;
    let dir = bili_routine_rs_tests::support::project_temp_dir("t");
    let _env = isolated_env(&dir);
    write_config(0);
    let app = build(&mock, &dir);
    let jar = CookieJar::parse_cookie_header(&test_cookie());
    let acc = account::insert_with_cookie(
        &app.state.store,
        &app.state.crypto,
        "单任务账号",
        &jar,
        None,
    )
    .expect("insert");

    // 未知任务必须拒绝，避免静默退化成整轮
    let (status, body) = post_json(
        &app,
        &format!("/api/accounts/{}/run", acc.id),
        json!({ "task": "nope" }),
    )
    .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(body["code"], "bad_request");

    let mut rx = app.state.bus.subscribe();
    let (status, body) = post_json(
        &app,
        &format!("/api/accounts/{}/run", acc.id),
        json!({ "task": "manga" }),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "运行失败：{body}");
    assert_eq!(body["data"]["accepted"], true);
    assert_eq!(body["data"]["task"], "manga");
    wait_for_run_to_finish(&mut rx, &app, acc.id).await;

    assert_eq!(mock.count("/twirp/activity.v1.Activity/ClockIn"), 1);
    for path in [
        "/x/click-interface/web/heartbeat",
        "/x/web-interface/share/add",
        "/x/web-interface/coin/add",
        "/x/member/web/exp/reward",
    ] {
        assert_eq!(mock.count(path), 0, "{path} 不应被调用");
    }

    // running_tasks 让前端只点亮正在运行的那一行（null 表示整轮）
    assert!(app
        .state
        .scheduler
        .running()
        .try_begin(acc.id, RunScope::Manga));
    let (status, body) = get(&app, "/api/tasks/status").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        body["data"]["scheduler"]["running_tasks"][0]["task"],
        "manga"
    );
    assert_eq!(
        body["data"]["scheduler"]["running_accounts"][0],
        json!(acc.id)
    );
    app.state.scheduler.running().end(acc.id);

    // 服务端按 task_type 聚合：单任务跑完后结果直接可见，不依赖日志列表窗口
    assert_eq!(body["data"]["tasks"]["manga_sign"]["status"], "success");
    assert!(
        body["data"]["tasks"]["manga_sign"]["success_today"]
            .as_u64()
            .unwrap_or(0)
            >= 1
    );
    assert!(body["data"]["tasks"]["manga_sign"]["latest_failed"].is_null());
    assert_eq!(body["data"]["tasks"]["manga_sign"]["needs_relogin"], false);

    // 登录失效的失败日志要标成需要重新登录
    logs::insert(
        &app.state.store,
        Some(acc.id),
        "login_check",
        LogLevel::Failed,
        "登录检查失败：账号需要重新登录：cookie 已失效",
    )
    .expect("insert failed log");
    let (_, body) = get(&app, "/api/tasks/status").await;
    assert_eq!(body["data"]["tasks"]["login_check"]["status"], "failed");
    assert_eq!(body["data"]["tasks"]["login_check"]["needs_relogin"], true);
}
