//! 运行结果推送：Telegram / 企业微信 / 钉钉 / Bark / PushPlus / Server 酱 / 自定义 Webhook / Milky。
//!
//! 设计约束：
//! * 推送内容只包含「账号名 + 每步结果 + 错误摘要」，**绝不**包含 Cookie、`bili_jct`、密钥；
//!   文本统一再走一次 [`crate::redact::scrub`]。
//! * 推送失败不影响任务结果，只记一条 warn 日志。
//! * 所有请求都有超时；URL 来自配置，必须是 http(s)，避免 `file://` 之类的协议注入。

use std::time::Duration;

use reqwest::Client;
use serde::Serialize;

use crate::error::{AppError, AppResult};

/// 支持的渠道。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Channel {
    Telegram,
    Wecom,
    Dingtalk,
    Bark,
    Pushplus,
    Serverchan,
    Webhook,
    Milky,
}

impl Channel {
    pub fn parse(name: &str) -> Option<Self> {
        match name.trim().to_ascii_lowercase().as_str() {
            "telegram" | "tg" => Some(Channel::Telegram),
            "wecom" | "weixin" | "qywx" => Some(Channel::Wecom),
            "dingtalk" | "dingding" => Some(Channel::Dingtalk),
            "bark" => Some(Channel::Bark),
            "pushplus" | "push_plus" => Some(Channel::Pushplus),
            "serverchan" | "server_chan" | "sct" => Some(Channel::Serverchan),
            "webhook" | "custom" => Some(Channel::Webhook),
            "milky" => Some(Channel::Milky),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Channel::Telegram => "telegram",
            Channel::Wecom => "wecom",
            Channel::Dingtalk => "dingtalk",
            Channel::Bark => "bark",
            Channel::Pushplus => "pushplus",
            Channel::Serverchan => "serverchan",
            Channel::Webhook => "webhook",
            Channel::Milky => "milky",
        }
    }
}

/// 单个渠道的凭据。缺失对应字段时该渠道会被跳过（不报错）。
#[derive(Debug, Clone, Default)]
pub struct ChannelConfig {
    pub telegram_bot_token: String,
    pub telegram_chat_id: String,
    pub wecom_webhook: String,
    pub dingtalk_webhook: String,
    pub bark_url: String,
    pub pushplus_token: String,
    pub serverchan_sendkey: String,
    pub webhook_url: String,
    pub webhook_token: String,
    pub milky_url: String,
    pub milky_token: String,
    pub milky_group_id: String,
    pub milky_user_id: String,
}

impl ChannelConfig {
    /// 该渠道是否配置完整。完整与否只影响“发不发”，不影响启动。
    pub fn ready(&self, channel: Channel) -> bool {
        match channel {
            Channel::Telegram => {
                !self.telegram_bot_token.is_empty() && !self.telegram_chat_id.is_empty()
            }
            Channel::Wecom => !self.wecom_webhook.is_empty(),
            Channel::Dingtalk => !self.dingtalk_webhook.is_empty(),
            Channel::Bark => !self.bark_url.is_empty(),
            Channel::Pushplus => !self.pushplus_token.is_empty(),
            Channel::Serverchan => !self.serverchan_sendkey.is_empty(),
            Channel::Webhook => !self.webhook_url.is_empty(),
            Channel::Milky => {
                !self.milky_url.is_empty()
                    && (!self.milky_group_id.is_empty() || !self.milky_user_id.is_empty())
            }
        }
    }
}

/// 一条推送消息。
#[derive(Debug, Clone, Serialize)]
pub struct Notice {
    pub title: String,
    pub body: String,
}

impl Notice {
    pub fn new(title: impl Into<String>, body: impl Into<String>) -> Self {
        Self {
            title: crate::redact::scrub(&title.into()),
            body: crate::redact::scrub(&body.into()),
        }
    }

    /// 纯文本形式（部分渠道只接受一个文本字段）。
    fn plain(&self) -> String {
        format!("{}\n\n{}", self.title, self.body)
    }
}

/// 一次发送的结果，便于日志与测试。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeliveryResult {
    pub channel: &'static str,
    pub ok: bool,
    pub detail: String,
}

#[derive(Clone)]
pub struct Notifier {
    client: Client,
    channels: Vec<Channel>,
    config: ChannelConfig,
}

impl std::fmt::Debug for Notifier {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Notifier")
            .field("channels", &self.channels)
            .finish_non_exhaustive()
    }
}

impl Notifier {
    pub fn new(channels: Vec<Channel>, config: ChannelConfig) -> AppResult<Self> {
        let client = Client::builder()
            .timeout(Duration::from_secs(10))
            .connect_timeout(Duration::from_secs(5))
            .build()
            .map_err(|e| AppError::Config(format!("初始化推送 HTTP 客户端失败：{e}")))?;
        Ok(Self {
            client,
            channels,
            config,
        })
    }

    /// 从 `config.toml` 的 `[notify]` 段构造。未配置渠道时返回 `None`。
    ///
    /// 每次运行都会重新读配置，所以 WebUI 改完推送设置无需重启。
    pub fn from_config(cfg: &crate::config::NotifyConfig) -> AppResult<Option<Self>> {
        Self::build(
            &cfg.channels,
            ChannelConfig {
                telegram_bot_token: cfg.telegram_bot_token.trim().to_string(),
                telegram_chat_id: cfg.telegram_chat_id.trim().to_string(),
                wecom_webhook: cfg.wecom_webhook.trim().to_string(),
                dingtalk_webhook: cfg.dingtalk_webhook.trim().to_string(),
                bark_url: cfg.bark_url.trim().to_string(),
                pushplus_token: cfg.pushplus_token.trim().to_string(),
                serverchan_sendkey: cfg.serverchan_sendkey.trim().to_string(),
                webhook_url: cfg.webhook_url.trim().to_string(),
                webhook_token: cfg.webhook_token.trim().to_string(),
                milky_url: cfg.milky_url.trim().to_string(),
                milky_token: cfg.milky_token.trim().to_string(),
                milky_group_id: cfg.milky_group_id.trim().to_string(),
                milky_user_id: cfg.milky_user_id.trim().to_string(),
            },
        )
    }

    /// 从环境变量构造（兼容旧部署，已弃用；新配置请写 `config.toml`）。
    pub fn from_env() -> AppResult<Option<Self>> {
        let raw = match std::env::var("NOTIFY_CHANNELS") {
            Ok(v) => v,
            Err(_) => return Ok(None),
        };
        Self::build(
            &raw,
            ChannelConfig {
                telegram_bot_token: env_of("TELEGRAM_BOT_TOKEN"),
                telegram_chat_id: env_of("TELEGRAM_CHAT_ID"),
                wecom_webhook: env_of("WECOM_WEBHOOK"),
                dingtalk_webhook: env_of("DINGTALK_WEBHOOK"),
                bark_url: env_of("BARK_URL"),
                pushplus_token: env_of("PUSHPLUS_TOKEN"),
                serverchan_sendkey: env_of("SERVERCHAN_SENDKEY"),
                webhook_url: env_of("WEBHOOK_URL"),
                ..ChannelConfig::default()
            },
        )
    }

    /// 解析渠道列表并构造。`raw` 是逗号分隔的渠道名。
    pub fn build(raw: &str, config: ChannelConfig) -> AppResult<Option<Self>> {
        let mut channels = Vec::new();
        for name in raw.split(',').map(str::trim).filter(|s| !s.is_empty()) {
            match Channel::parse(name) {
                Some(channel) => channels.push(channel),
                None => {
                    return Err(AppError::Config(format!(
"notify.channels 里有未知渠道 `{name}`，可选：telegram/wecom/dingtalk/bark/pushplus/serverchan/webhook/milky"
                    )))
                }
            }
        }
        if channels.is_empty() {
            return Ok(None);
        }
        Ok(Some(Self::new(channels, config)?))
    }

    pub fn channels(&self) -> &[Channel] {
        &self.channels
    }

    /// 向所有已配置渠道推送。单渠道失败不影响其它渠道。
    pub async fn send(&self, notice: &Notice) -> Vec<DeliveryResult> {
        let mut results = Vec::new();
        for channel in &self.channels {
            if !self.config.ready(*channel) {
                results.push(DeliveryResult {
                    channel: channel.as_str(),
                    ok: false,
                    detail: "未配置（已跳过）".to_string(),
                });
                continue;
            }
            let outcome = self.deliver(*channel, notice).await;
            results.push(DeliveryResult {
                channel: channel.as_str(),
                ok: outcome.is_ok(),
                detail: match outcome {
                    Ok(()) => "已发送".to_string(),
                    Err(err) => crate::redact::scrub(&err.to_string()),
                },
            });
        }
        results
    }

    async fn deliver(&self, channel: Channel, notice: &Notice) -> AppResult<()> {
        let spec = build_request(channel, &self.config, notice)?;
        let mut request = match spec.method {
            Method::Get => self.client.get(&spec.url),
            Method::PostForm => self.client.post(&spec.url).form(&spec.form),
            Method::PostJson => self
                .client
                .post(&spec.url)
                .header(reqwest::header::CONTENT_TYPE, "application/json")
                .body(spec.body),
        };
        if !spec.bearer.is_empty() {
            request = request.bearer_auth(&spec.bearer);
        }
        let response = request.send().await?;
        let status = response.status();
        if status.is_success() {
            if channel == Channel::Milky {
                let body = response.text().await.unwrap_or_default();
                return check_milky_response(&body);
            }
            Ok(())
        } else {
            Err(AppError::Upstream(format!(
                "{} 返回 HTTP {status}",
                channel.as_str()
            )))
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Method {
    Get,
    PostForm,
    PostJson,
}

/// 组装好的一次请求。抽成纯函数，方便单测（不联网）。
#[derive(Debug, Clone)]
pub struct RequestSpec {
    pub method: Method,
    pub url: String,
    pub form: Vec<(String, String)>,
    pub body: String,
    pub bearer: String,
}

/// 只接受 http(s)，避免配置里塞进奇怪协议。
fn checked_url(raw: &str, field: &str) -> AppResult<String> {
    let trimmed = raw.trim();
    if !(trimmed.starts_with("http://") || trimmed.starts_with("https://")) {
        return Err(AppError::Config(format!("{field} 必须是 http(s) 地址")));
    }
    Ok(trimmed.to_string())
}

/// 按渠道生成请求。纯函数：不读环境、不发网络。
pub fn build_request(
    channel: Channel,
    config: &ChannelConfig,
    notice: &Notice,
) -> AppResult<RequestSpec> {
    let plain = notice.plain();
    match channel {
        Channel::Telegram => {
            let url = checked_url(
                &format!(
                    "https://api.telegram.org/bot{}/sendMessage",
                    config.telegram_bot_token.trim()
                ),
                "TELEGRAM_BOT_TOKEN",
            )?;
            Ok(RequestSpec {
                method: Method::PostForm,
                url,
                form: vec![
                    ("chat_id".into(), config.telegram_chat_id.trim().to_string()),
                    ("text".into(), plain),
                    ("disable_web_page_preview".into(), "true".into()),
                ],
                body: String::new(),
                bearer: String::new(),
            })
        }
        Channel::Wecom => Ok(RequestSpec {
            method: Method::PostJson,
            url: checked_url(&config.wecom_webhook, "WECOM_WEBHOOK")?,
            form: Vec::new(),
            body: serde_json::json!({
                "msgtype": "text",
                "text": { "content": plain }
            })
            .to_string(),
            bearer: String::new(),
        }),
        Channel::Dingtalk => Ok(RequestSpec {
            method: Method::PostJson,
            url: checked_url(&config.dingtalk_webhook, "DINGTALK_WEBHOOK")?,
            form: Vec::new(),
            body: serde_json::json!({
                "msgtype": "text",
                "text": { "content": plain }
            })
            .to_string(),
            bearer: String::new(),
        }),
        Channel::Bark => {
            let base = checked_url(&config.bark_url, "BARK_URL")?;
            let url = format!(
                "{}/{}",
                base.trim_end_matches('/'),
                urlencode(&notice.title)
            );
            Ok(RequestSpec {
                method: Method::PostJson,
                url,
                form: Vec::new(),
                body: serde_json::json!({ "body": notice.body }).to_string(),
                bearer: String::new(),
            })
        }
        Channel::Pushplus => Ok(RequestSpec {
            method: Method::PostJson,
            url: "https://www.pushplus.plus/send".to_string(),
            form: Vec::new(),
            body: serde_json::json!({
                "token": config.pushplus_token.trim(),
                "title": notice.title,
                "content": notice.body,
                "template": "txt"
            })
            .to_string(),
            bearer: String::new(),
        }),
        Channel::Serverchan => {
            let key = config.serverchan_sendkey.trim();
            // Server 酱有 sctapi.ftqq.com 与 sc.ftqq.com 两种域名，sendkey 以 sctp 开头的是新版
            let host = if key.starts_with("sctp") {
                "https://sctapi.ftqq.com"
            } else {
                "https://sc.ftqq.com"
            };
            Ok(RequestSpec {
                method: Method::PostForm,
                url: format!("{host}/{key}.send"),
                form: vec![
                    ("title".into(), notice.title.clone()),
                    ("desp".into(), notice.body.clone()),
                ],
                body: String::new(),
                bearer: String::new(),
            })
        }
        Channel::Webhook => Ok(RequestSpec {
            method: Method::PostJson,
            url: checked_url(&config.webhook_url, "WEBHOOK_URL")?,
            form: Vec::new(),
            body: serde_json::json!({
                "title": notice.title,
                "body": notice.body,
                "source": "bili-routine-rs"
            })
            .to_string(),
            bearer: config.webhook_token.trim().to_string(),
        }),
        Channel::Milky => {
            let base = milky_base(&config.milky_url)?;
            let (is_group, id) = milky_target(config)?;
            let api = if is_group {
                "send_group_message"
            } else {
                "send_private_message"
            };
            let key = if is_group { "group_id" } else { "user_id" };
            let body = serde_json::json!({
                key: id,
                "message": [{ "type": "text", "data": { "text": plain } }]
            });
            Ok(RequestSpec {
                method: Method::PostJson,
                url: format!("{base}/api/{api}"),
                form: Vec::new(),
                body: body.to_string(),
                bearer: config.milky_token.trim().to_string(),
            })
        }
    }
}

/// 组装 Milky 的 `POST /api/:api` 基础地址（允许配置里带尾部 `/` 或 `/api`）。
fn milky_base(raw: &str) -> AppResult<String> {
    let base = checked_url(raw, "MILKY_URL")?;
    let base = base.trim_end_matches('/');
    let base = base.strip_suffix("/api").unwrap_or(base);
    Ok(base.trim_end_matches('/').to_string())
}

/// 解析 Milky 目标：群号与 QQ 号必须且只能填一个，返回 (是否群聊, id)。
fn milky_target(config: &ChannelConfig) -> AppResult<(bool, u64)> {
    let group = config.milky_group_id.trim();
    let user = config.milky_user_id.trim();
    let parse = |raw: &str, field: &str| -> AppResult<u64> {
        raw.parse::<u64>()
            .ok()
            .filter(|v| *v > 0)
            .ok_or_else(|| AppError::Config(format!("{field} 必须是正整数")))
    };
    match (group.is_empty(), user.is_empty()) {
        (false, false) => Err(AppError::Config(
            "MILKY_GROUP_ID 与 MILKY_USER_ID 只能填一个".into(),
        )),
        (true, true) => Err(AppError::Config(
            "Milky 需要配置 MILKY_GROUP_ID 或 MILKY_USER_ID".into(),
        )),
        (false, true) => Ok((true, parse(group, "MILKY_GROUP_ID")?)),
        (true, false) => Ok((false, parse(user, "MILKY_USER_ID")?)),
    }
}

/// Milky 的 HTTP 200 不代表成功：必须 `status == "ok"` 且 `retcode == 0`。
fn check_milky_response(body: &str) -> AppResult<()> {
    let value: serde_json::Value = serde_json::from_str(body)
        .map_err(|_| AppError::Upstream("milky 返回了非 JSON 响应".into()))?;
    let ok = value.get("status").and_then(|v| v.as_str()) == Some("ok")
        && value.get("retcode").and_then(|v| v.as_i64()) == Some(0);
    if ok {
        return Ok(());
    }
    let retcode = value.get("retcode").and_then(|v| v.as_i64()).unwrap_or(0);
    let message = value.get("message").and_then(|v| v.as_str()).unwrap_or("");
    Err(AppError::Upstream(format!(
        "milky 返回 retcode={retcode}：{}",
        crate::redact::scrub(message)
    )))
}

fn urlencode(raw: &str) -> String {
    urlencoding::encode(raw).into_owned()
}

fn env_of(name: &str) -> String {
    std::env::var(name).unwrap_or_default().trim().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cfg() -> ChannelConfig {
        ChannelConfig {
            telegram_bot_token: "test-bot-token".into(),
            telegram_chat_id: "12345".into(),
            wecom_webhook: "https://qyapi.weixin.qq.com/cgi-bin/webhook/send?key=test".into(),
            dingtalk_webhook: "https://oapi.dingtalk.com/robot/send?access_token=test".into(),
            bark_url: "https://api.day.app/testkey".into(),
            pushplus_token: "test-pushplus".into(),
            serverchan_sendkey: "sctptestkey".into(),
            webhook_url: "https://example.invalid/hook".into(),
            webhook_token: "hook-token".into(),
            milky_url: "http://127.0.0.1:3000".into(),
            milky_token: "milky-token".into(),
            milky_group_id: "123456".into(),
            milky_user_id: String::new(),
        }
    }

    fn notice() -> Notice {
        Notice::new("B站每日任务", "账号A：3 项完成")
    }

    #[test]
    fn channel_parsing() {
        assert_eq!(Channel::parse("TG"), Some(Channel::Telegram));
        assert_eq!(Channel::parse("wecom"), Some(Channel::Wecom));
        assert_eq!(Channel::parse(" server_chan "), Some(Channel::Serverchan));
        assert_eq!(Channel::parse("milky"), Some(Channel::Milky));
        assert_eq!(Channel::parse("nope"), None);
    }

    #[test]
    fn webhook_bearer_token_is_optional() {
        let spec = build_request(Channel::Webhook, &cfg(), &notice()).expect("hook");
        assert_eq!(spec.bearer, "hook-token");
        let mut plain = cfg();
        plain.webhook_token = String::new();
        let spec = build_request(Channel::Webhook, &plain, &notice()).expect("hook");
        assert!(spec.bearer.is_empty(), "未配置 token 时不应带认证头");
    }

    #[test]
    fn milky_group_message_uses_group_api() {
        let spec = build_request(Channel::Milky, &cfg(), &notice()).expect("milky");
        assert_eq!(spec.method, Method::PostJson);
        assert_eq!(spec.url, "http://127.0.0.1:3000/api/send_group_message");
        assert_eq!(spec.bearer, "milky-token");
        let json: serde_json::Value = serde_json::from_str(&spec.body).expect("json");
        assert_eq!(json["group_id"], 123456);
        assert_eq!(json["message"][0]["type"], "text");
        assert!(json["message"][0]["data"]["text"]
            .as_str()
            .expect("text")
            .contains("账号A"));
    }

    #[test]
    fn milky_private_message_uses_user_api() {
        let mut c = cfg();
        c.milky_group_id = String::new();
        c.milky_user_id = "987654".into();
        let spec = build_request(Channel::Milky, &c, &notice()).expect("milky");
        assert_eq!(spec.url, "http://127.0.0.1:3000/api/send_private_message");
        let json: serde_json::Value = serde_json::from_str(&spec.body).expect("json");
        assert_eq!(json["user_id"], 987654);
    }

    #[test]
    fn milky_target_must_be_exclusive_and_valid() {
        let mut both = cfg();
        both.milky_user_id = "987654".into();
        assert!(build_request(Channel::Milky, &both, &notice()).is_err());

        let mut none = cfg();
        none.milky_group_id = String::new();
        assert!(build_request(Channel::Milky, &none, &notice()).is_err());

        let mut bad = cfg();
        bad.milky_group_id = "0".into();
        assert!(build_request(Channel::Milky, &bad, &notice()).is_err());

        let mut bad_url = cfg();
        bad_url.milky_url = "file:///etc/passwd".into();
        assert!(build_request(Channel::Milky, &bad_url, &notice()).is_err());
    }

    #[test]
    fn milky_response_requires_ok_retcode() {
        assert!(check_milky_response(r#"{"status":"ok","retcode":0,"data":{}}"#).is_ok());
        let err = check_milky_response(
            r#"{"status":"failed","retcode":-403,"message":"未处于登录状态"}"#,
        )
        .expect_err("failed");
        assert!(err.to_string().contains("-403"));
        assert!(check_milky_response("not json").is_err());
    }

    #[test]
    fn telegram_uses_bot_token_and_chat_id() {
        let spec = build_request(Channel::Telegram, &cfg(), &notice()).expect("spec");
        assert_eq!(spec.method, Method::PostForm);
        assert!(spec.url.contains("test-bot-token"));
        assert!(spec.url.ends_with("/sendMessage"));
        assert!(spec
            .form
            .iter()
            .any(|(k, v)| k == "chat_id" && v == "12345"));
    }

    #[test]
    fn wecom_and_dingtalk_send_text_payload() {
        let wecom = build_request(Channel::Wecom, &cfg(), &notice()).expect("wecom");
        assert_eq!(wecom.method, Method::PostJson);
        let json: serde_json::Value = serde_json::from_str(&wecom.body).expect("json");
        assert_eq!(json["msgtype"], "text");
        assert!(json["text"]["content"].as_str().unwrap().contains("账号A"));

        let ding = build_request(Channel::Dingtalk, &cfg(), &notice()).expect("ding");
        let json: serde_json::Value = serde_json::from_str(&ding.body).expect("json");
        assert_eq!(json["msgtype"], "text");
    }

    #[test]
    fn bark_puts_title_in_path_and_encodes_it() {
        let spec = build_request(Channel::Bark, &cfg(), &notice()).expect("bark");
        assert!(spec.url.starts_with("https://api.day.app/testkey/"));
        // 中文标题必须被百分号编码，不能直接拼进 URL
        assert!(!spec.url.contains('每'));
    }

    #[test]
    fn serverchan_picks_host_by_key_prefix() {
        let spec = build_request(Channel::Serverchan, &cfg(), &notice()).expect("sct");
        assert!(spec.url.starts_with("https://sctapi.ftqq.com/"));
        assert!(spec.url.ends_with(".send"));

        let mut legacy = cfg();
        legacy.serverchan_sendkey = "SCT123legacy".into();
        let spec = build_request(Channel::Serverchan, &legacy, &notice()).expect("sct");
        assert!(spec.url.starts_with("https://sc.ftqq.com/"));
    }

    #[test]
    fn webhook_payload_has_source() {
        let spec = build_request(Channel::Webhook, &cfg(), &notice()).expect("webhook");
        let json: serde_json::Value = serde_json::from_str(&spec.body).expect("json");
        assert_eq!(json["source"], "bili-routine-rs");
        assert!(json["body"].as_str().unwrap().contains("账号A"));
    }

    #[test]
    fn rejects_non_http_urls() {
        let mut bad = cfg();
        bad.webhook_url = "file:///etc/passwd".into();
        assert!(build_request(Channel::Webhook, &bad, &notice()).is_err());

        let mut bad = cfg();
        bad.wecom_webhook = "javascript:alert(1)".into();
        assert!(build_request(Channel::Wecom, &bad, &notice()).is_err());
    }

    #[test]
    fn notice_text_is_scrubbed() {
        let n = Notice::new(
            "标题 SESSDATA=canary-sessdata-value",
            "正文 bili_jct=canary-jct",
        );
        assert!(!n.title.contains("canary-sessdata-value"));
        assert!(!n.body.contains("canary-jct"));
    }

    #[test]
    fn plain_puts_project_name_on_its_own_line() {
        let n = Notice::new("bili-routine-rs", "定时运行 · 1 个账号");
        assert_eq!(n.plain(), "bili-routine-rs\n\n定时运行 · 1 个账号");
    }

    #[test]
    fn unconfigured_channel_is_not_ready() {
        let empty = ChannelConfig::default();
        for ch in [
            Channel::Telegram,
            Channel::Wecom,
            Channel::Dingtalk,
            Channel::Bark,
            Channel::Pushplus,
            Channel::Serverchan,
            Channel::Webhook,
        ] {
            assert!(!empty.ready(ch), "{} 不应就绪", ch.as_str());
            assert!(cfg().ready(ch), "{} 应就绪", ch.as_str());
        }
    }
}
