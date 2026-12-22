//! 推送的端到端测试：起一个本地回环 HTTP 服务收通知，验证真的发出去了。
//!
//! 全部请求只打到 `127.0.0.1`，不出网。

use std::sync::{Arc, Mutex};

use axum::extract::State;
use axum::http::{header::AUTHORIZATION, HeaderMap, Uri};
use axum::routing::post;
use axum::Router;
use bili_routine_rs::notify::{build_request, Channel, ChannelConfig, Notice, Notifier};

/// 一条被记录的请求：路径、请求体与 Authorization 头。
#[derive(Debug, Clone)]
struct Captured {
    path: String,
    body: String,
    auth: String,
}

type Recorder = Arc<Mutex<Vec<Captured>>>;

fn record(cap: &Recorder, uri: &Uri, headers: &HeaderMap, body: &str) {
    let auth = headers
        .get(AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .unwrap_or_default()
        .to_string();
    cap.lock().expect("capture").push(Captured {
        path: uri.path().to_string(),
        body: body.to_string(),
        auth,
    });
}

async fn plain(State(cap): State<Recorder>, uri: Uri, headers: HeaderMap, body: String) -> String {
    record(&cap, &uri, &headers, &body);
    "ok".to_string()
}

async fn milky_ok(
    State(cap): State<Recorder>,
    uri: Uri,
    headers: HeaderMap,
    body: String,
) -> axum::Json<serde_json::Value> {
    record(&cap, &uri, &headers, &body);
    axum::Json(serde_json::json!({ "status": "ok", "retcode": 0, "data": {} }))
}

async fn milky_failed(
    State(cap): State<Recorder>,
    uri: Uri,
    headers: HeaderMap,
    body: String,
) -> axum::Json<serde_json::Value> {
    record(&cap, &uri, &headers, &body);
    axum::Json(serde_json::json!({
        "status": "failed",
        "retcode": -403,
        "message": "未处于登录状态"
    }))
}

async fn spawn_recorder() -> (String, Recorder) {
    let captured: Recorder = Arc::new(Mutex::new(Vec::new()));
    let app = Router::new()
        .route("/hook", post(plain))
        .route("/form", post(plain))
        .route("/api/send_group_message", post(milky_ok))
        .route("/api/send_private_message", post(milky_ok))
        .route("/fail/api/send_group_message", post(milky_failed))
        .route("/fail/api/send_private_message", post(milky_failed))
        .with_state(captured.clone());

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind");
    let addr = listener.local_addr().expect("addr");
    tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });
    (format!("http://{addr}"), captured)
}

#[tokio::test]
async fn webhook_channel_delivers_payload() {
    let (base, captured) = spawn_recorder().await;
    let config = ChannelConfig {
        webhook_url: format!("{base}/hook"),
        ..Default::default()
    };
    let notifier = Notifier::new(vec![Channel::Webhook], config).expect("notifier");
    let results = notifier
        .send(&Notice::new("每日任务", "账号A：3 项完成"))
        .await;

    assert_eq!(results.len(), 1);
    assert!(results[0].ok, "推送应成功：{:?}", results[0]);

    let got = captured.lock().expect("capture").clone();
    assert_eq!(got.len(), 1);
    assert_eq!(got[0].path, "/hook");
    assert!(got[0].auth.is_empty(), "未配置 token 时不应带认证头");
    let json: serde_json::Value = serde_json::from_str(&got[0].body).expect("json");
    assert_eq!(json["source"], "bili-routine-rs");
    assert!(json["body"].as_str().expect("body").contains("账号A"));
}

#[tokio::test]
async fn webhook_sends_bearer_token_when_configured() {
    let (base, captured) = spawn_recorder().await;
    let config = ChannelConfig {
        webhook_url: format!("{base}/hook"),
        webhook_token: "hook-secret".into(),
        ..Default::default()
    };
    let notifier = Notifier::new(vec![Channel::Webhook], config).expect("notifier");
    let results = notifier.send(&Notice::new("t", "b")).await;
    assert!(results[0].ok, "推送应成功：{:?}", results[0]);

    let got = captured.lock().expect("capture").clone();
    assert_eq!(got[0].auth, "Bearer hook-secret");
}

#[tokio::test]
async fn milky_group_channel_sends_message_with_token() {
    let (base, captured) = spawn_recorder().await;
    let config = ChannelConfig {
        milky_url: base.clone(),
        milky_token: "milky-secret".into(),
        milky_group_id: "123456".into(),
        ..Default::default()
    };
    let notifier = Notifier::new(vec![Channel::Milky], config).expect("notifier");
    let results = notifier
        .send(&Notice::new("每日任务", "账号A：3 项完成"))
        .await;
    assert!(results[0].ok, "推送应成功：{:?}", results[0]);

    let got = captured.lock().expect("capture").clone();
    assert_eq!(got[0].path, "/api/send_group_message");
    assert_eq!(got[0].auth, "Bearer milky-secret");
    let json: serde_json::Value = serde_json::from_str(&got[0].body).expect("json");
    assert_eq!(json["group_id"], 123456);
    assert_eq!(json["message"][0]["type"], "text");
    assert!(json["message"][0]["data"]["text"]
        .as_str()
        .expect("text")
        .contains("账号A"));
}

#[tokio::test]
async fn milky_private_channel_uses_user_id() {
    let (base, captured) = spawn_recorder().await;
    let config = ChannelConfig {
        milky_url: base.clone(),
        milky_user_id: "987654".into(),
        ..Default::default()
    };
    let notifier = Notifier::new(vec![Channel::Milky], config).expect("notifier");
    let results = notifier.send(&Notice::new("t", "b")).await;
    assert!(results[0].ok, "推送应成功：{:?}", results[0]);

    let got = captured.lock().expect("capture").clone();
    assert_eq!(got[0].path, "/api/send_private_message");
    assert!(got[0].auth.is_empty(), "未配置 token 时不应带认证头");
    let json: serde_json::Value = serde_json::from_str(&got[0].body).expect("json");
    assert_eq!(json["user_id"], 987654);
}

#[tokio::test]
async fn milky_failed_retcode_is_reported() {
    let (base, _captured) = spawn_recorder().await;
    // HTTP 200 但 status=failed → 必须按失败上报，不能当成已发送
    let config = ChannelConfig {
        milky_url: format!("{base}/fail"),
        milky_group_id: "123456".into(),
        ..Default::default()
    };
    let notifier = Notifier::new(vec![Channel::Milky], config).expect("notifier");
    let results = notifier.send(&Notice::new("t", "b")).await;
    assert_eq!(results.len(), 1);
    assert!(!results[0].ok, "retcode 非 0 必须判失败");
    assert!(
        results[0].detail.contains("-403"),
        "实际：{}",
        results[0].detail
    );
}

#[tokio::test]
async fn unconfigured_channel_is_skipped_not_failed_loudly() {
    let (base, captured) = spawn_recorder().await;
    let config = ChannelConfig {
        webhook_url: format!("{base}/hook"),
        ..Default::default()
    };
    // 同时启用 wecom 但没给地址 → 应报“未配置（已跳过）”，且 webhook 照发
    let notifier = Notifier::new(vec![Channel::Webhook, Channel::Wecom], config).expect("ok");
    let results = notifier.send(&Notice::new("t", "b")).await;

    assert_eq!(results.len(), 2);
    let wecom = results
        .iter()
        .find(|r| r.channel == "wecom")
        .expect("wecom result");
    assert!(!wecom.ok);
    assert!(wecom.detail.contains("未配置"));
    let webhook = results
        .iter()
        .find(|r| r.channel == "webhook")
        .expect("webhook result");
    assert!(webhook.ok);
    assert_eq!(captured.lock().expect("capture").len(), 1);
}

#[tokio::test]
async fn server_error_is_reported_per_channel() {
    let (base, _captured) = spawn_recorder().await;
    // 不存在的路径 → 404，应被记为失败但不 panic
    let config = ChannelConfig {
        webhook_url: format!("{base}/missing"),
        ..Default::default()
    };
    let notifier = Notifier::new(vec![Channel::Webhook], config).expect("ok");
    let results = notifier.send(&Notice::new("t", "b")).await;
    assert_eq!(results.len(), 1);
    assert!(!results[0].ok);
    assert!(
        results[0].detail.contains("404"),
        "实际：{}",
        results[0].detail
    );
}

#[test]
fn request_building_never_leaks_secrets() {
    // 即便误把敏感串塞进标题，通知文本也已被脱敏
    let notice = Notice::new(
        "SESSDATA=canary-sessdata-value",
        "bili_jct=canary-jct-value",
    );
    let config = ChannelConfig {
        webhook_url: "https://example.invalid/hook".into(),
        milky_url: "https://example.invalid".into(),
        milky_group_id: "123456".into(),
        ..Default::default()
    };
    let spec = build_request(Channel::Webhook, &config, &notice).expect("spec");
    assert!(!spec.body.contains("canary-sessdata-value"));
    assert!(!spec.body.contains("canary-jct-value"));

    let milky = build_request(Channel::Milky, &config, &notice).expect("milky");
    assert!(!milky.body.contains("canary-sessdata-value"));
    assert!(!milky.body.contains("canary-jct-value"));
}
