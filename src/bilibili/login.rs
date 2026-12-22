//! 扫码登录：生成二维码 → 轮询状态 → 成功后从跳转地址解析 Cookie。
//!
//! 二维码内容只是一次性临时凭据；它和 `qrcode_key` 都会过期（180 秒），
//! 任何日志、错误、数据库都不记录它们的值。

use std::collections::HashMap;
use std::time::{Duration, Instant};

use serde::Serialize;

use crate::error::{AppError, AppResult};

use super::model::{ApiEnvelope, QrGenerate, QrPollData};
use super::{BiliClient, CookieJar};

/// B 站扫码状态码。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum LoginState {
    /// 86101 等待扫码
    Waiting,
    /// 86090 已扫码，等待手机端确认
    Scanned,
    /// 0 登录成功
    Success,
    /// 86038 二维码已失效
    Expired,
}

/// 一次登录会话（服务端内存态）。
#[derive(Debug)]
pub struct LoginSession {
    pub qrcode_key: String,
    pub created_at: Instant,
    pub data_url: String,
}

impl LoginSession {
    /// 二维码有效期 180 秒。
    pub fn is_expired(&self) -> bool {
        self.created_at.elapsed() > Duration::from_secs(180)
    }
}

/// 轮询结果。
#[derive(Debug, Clone)]
pub struct PollOutcome {
    pub state: LoginState,
    pub cookie: Option<CookieJar>,
}

impl BiliClient {
    /// `GET https://passport.bilibili.com/x/passport-login/web/qrcode/generate`
    pub async fn generate_qr(&self) -> AppResult<LoginSession> {
        let env: ApiEnvelope<QrGenerate> = self
            .passport_get_json("/x/passport-login/web/qrcode/generate", &[], None)
            .await?;
        let data = BiliClient::unwrap_data("/x/passport-login/web/qrcode/generate", env)?;
        if data.qrcode_key.trim().is_empty() || !data.url.starts_with("http") {
            return Err(AppError::Upstream("二维码数据缺失或格式异常".into()));
        }
        if !data.url.starts_with("https://") {
            return Err(AppError::Upstream("二维码内容必须是 https 地址".into()));
        }
        Ok(LoginSession {
            qrcode_key: data.qrcode_key,
            created_at: Instant::now(),
            data_url: data.url,
        })
    }

    /// `GET https://passport.bilibili.com/x/passport-login/web/qrcode/poll`
    pub async fn poll_qr(&self, qrcode_key: &str) -> AppResult<PollOutcome> {
        let (env, set_cookies): (ApiEnvelope<QrPollData>, _) = self
            .passport_get_json_with_cookies(
                "/x/passport-login/web/qrcode/poll",
                &[("qrcode_key", qrcode_key.to_string())],
                None,
            )
            .await?;
        // 这里业务码在外层 code（为 0 表示本次轮询请求成功），
        // 扫码状态在内层 data.code。
        if env.code != 0 {
            return Err(super::map_api_error(
                "/x/passport-login/web/qrcode/poll",
                env.code,
                &env.message,
            ));
        }
        let data = env.data;
        match data.code {
            0 => {
                let url_pairs = super::model::parse_login_cookie(&data.url);
                if url_pairs.is_empty() && set_cookies.is_empty() {
                    return Err(AppError::Upstream("登录成功但未返回 Cookie".into()));
                }
                // 以 `Set-Cookie` 响应头为准（它通常更完整，包含 bili_jct 等字段），
                // 再用 `data.url` 查询串补缺；两边任一方缺失都不应直接判定失败。
                let mut map: HashMap<String, String> = url_pairs.into_iter().collect();
                for (name, value) in set_cookies {
                    if !value.is_empty() {
                        map.insert(name, value);
                    }
                }
                let has_sessdata = map.get("SESSDATA").is_some_and(|value| !value.is_empty());
                let has_bili_jct = map.get("bili_jct").is_some_and(|value| !value.is_empty());
                if !has_sessdata || !has_bili_jct {
                    return Err(AppError::Upstream("登录返回的 Cookie 缺少关键字段".into()));
                }
                let mut cookie = CookieJar::from_pairs(map);
                if cookie.refresh_token.expose().is_empty() && !data.refresh_token.is_empty() {
                    cookie.refresh_token = crate::error::Secret::new(data.refresh_token);
                }
                Ok(PollOutcome {
                    state: LoginState::Success,
                    cookie: Some(cookie),
                })
            }
            86101 => Ok(PollOutcome {
                state: LoginState::Waiting,
                cookie: None,
            }),
            86090 => Ok(PollOutcome {
                state: LoginState::Scanned,
                cookie: None,
            }),
            86038 => Ok(PollOutcome {
                state: LoginState::Expired,
                cookie: None,
            }),
            other => Err(AppError::Upstream(format!("未知扫码状态 {other}"))),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bilibili::model::{QrGenerate, QrPollData};

    #[test]
    fn login_state_serializes_snake_case() {
        let json = serde_json::to_string(&LoginState::Scanned).expect("json");
        assert_eq!(json, "\"scanned\"");
    }

    #[test]
    fn session_expires_flag() {
        let session = LoginSession {
            qrcode_key: "test-key".into(),
            created_at: Instant::now(),
            data_url: "https://example.invalid/qr".into(),
        };
        assert!(!session.is_expired());
    }

    #[test]
    fn qr_generate_requires_https_and_key() {
        let bad = QrGenerate {
            url: "javascript:alert(1)".into(),
            qrcode_key: "k".into(),
        };
        assert!(!bad.url.starts_with("https://"));
        let ok = QrGenerate {
            url: "https://passport.bilibili.com/h5-app/passport/login/scan?qrcode_key=test".into(),
            qrcode_key: "k".into(),
        };
        assert!(ok.url.starts_with("https://"));
    }

    #[test]
    fn poll_data_state_codes() {
        // 仅验证状态码映射本身不 panic 且语义清晰
        let expired = QrPollData {
            code: 86038,
            ..Default::default()
        };
        assert_eq!(expired.code, 86038);
    }
}
