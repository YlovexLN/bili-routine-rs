//! 推送的端到端测试：起一个本地回环 HTTP 服务收通知，验证真的发出去了。
//!
//! 全部请求只打到 `127.0.0.1`，不出网。

use std::sync::{Arc, Mutex};

use axum::extract::State;
use axum::routing::post;
use axum::Router;
use bili_routine_rs::notify::{build_request, Channel, ChannelConfig, Notice, Notifier};

/// 收到的请求体与 Authorization 头。
type Captured = Arc<Mutex<Vec<(String, String)>>>;

async fn spawn_recorder() -> (String, Captured) {
    let captured: Captured = Arc::new(Mutex::new(Vec::new()));
    let state = (captured.clone(),);

    let app = Router::new()
        .route(
            "/hook",
            post(
                |State((cap,)): State<(Captured,)>, uri: axum::http::Uri, body: String| async move {
                    cap.lock()
                        .expect("capture")
                        .push((uri.path().to_string(), body));
                    "ok"
                },
            ),
        )
        .route(
            "/form",
            post(
                |State((cap,)): State<(Captured,)>, uri: axum::http::Uri, body: String| async move {
                    cap.lock()
                        .expect("capture")
                        .push((uri.path().to_string(), body));
                    ""
                },
            ),
        )
        .with_state(state);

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
    assert_eq!(got[0].0, "/hook");
    let json: serde_json::Value = serde_json::from_str(&got[0].1).expect("json");
    assert_eq!(json["source"], "bili-routine-rs");
    assert!(json["body"].as_str().expect("body").contains("账号A"));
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
        ..Default::default()
    };
    let spec = build_request(Channel::Webhook, &config, &notice).expect("spec");
    assert!(!spec.body.contains("canary-sessdata-value"));
    assert!(!spec.body.contains("canary-jct-value"));
}
