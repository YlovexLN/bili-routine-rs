//! B 站 Web API 客户端。只调用公开的官方 Web 接口，
//! 不做验证码/风控绕过；请求之间由上层任务执行器加入随机延迟。

pub mod bvid;
mod cookie;
pub mod electric;
pub mod live;
pub mod login;
pub mod manga;
pub mod model;
pub mod nav;
pub mod relation;
pub mod sign;
pub mod tasks;
pub mod vip;

pub use cookie::{looks_fabricated_buvid3, CookieJar};

use std::time::Duration;

use reqwest::header::{
    HeaderMap, HeaderValue, ACCEPT, ACCEPT_LANGUAGE, COOKIE, ORIGIN, REFERER, SET_COOKIE,
    USER_AGENT,
};
use reqwest::Client;

use crate::error::{AppError, AppResult};
use model::ApiEnvelope;

/// 一个足够真实、可配置的桌面 Chrome UA。B 站 Web 接口对 UA 有基本校验，
/// 但这里不是“反风控”手段，只是避免把请求伪装成自动化工具。
pub const DEFAULT_USER_AGENT: &str =
    "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/124.0.0.0 Safari/537.36";
pub const WEB_REFERER: &str = "https://www.bilibili.com/";
pub const WEB_ORIGIN: &str = "https://www.bilibili.com/";
pub const LIVE_REFERER: &str = "https://live.bilibili.com/";
pub const LIVE_ORIGIN: &str = "https://live.bilibili.com";
pub const MANGA_REFERER: &str = "https://manga.bilibili.com/";
pub const MANGA_ORIGIN: &str = "https://manga.bilibili.com";

/// 直播相关接口的主机名与主站不同，单独记一个 base。
pub const DEFAULT_LIVE_BASE_URL: &str = "https://api.live.bilibili.com";
/// 漫画（哔哩哔哩漫画）接口主机。
pub const DEFAULT_MANGA_BASE_URL: &str = "https://manga.bilibili.com";
/// 扫码登录等通行证接口主机（不能打到 api.bilibili.com，否则 404）。
pub const DEFAULT_PASSPORT_BASE_URL: &str = "https://passport.bilibili.com";

#[derive(Clone)]
pub struct BiliClient {
    http: Client,
    base_url: String,
    live_base_url: String,
    manga_base_url: String,
    passport_base_url: String,
    user_agent: String,
}

impl std::fmt::Debug for BiliClient {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // 不输出默认 header（可能含 Cookie）
        f.debug_struct("BiliClient")
            .field("base_url", &self.base_url)
            .field("live_base_url", &self.live_base_url)
            .field("passport_base_url", &self.passport_base_url)
            .finish()
    }
}

impl BiliClient {
    pub fn new(base_url: impl Into<String>, timeout: Duration) -> AppResult<Self> {
        let http = Client::builder()
            .timeout(timeout)
            .connect_timeout(Duration::from_secs(10))
            .user_agent(DEFAULT_USER_AGENT)
            .gzip(true)
            .build()
            .map_err(|e| AppError::Upstream(format!("初始化 HTTP 客户端失败：{e}")))?;
        Ok(Self {
            http,
            base_url: base_url.into().trim_end_matches('/').to_string(),
            live_base_url: DEFAULT_LIVE_BASE_URL.to_string(),
            manga_base_url: DEFAULT_MANGA_BASE_URL.to_string(),
            passport_base_url: DEFAULT_PASSPORT_BASE_URL.to_string(),
            user_agent: DEFAULT_USER_AGENT.to_string(),
        })
    }

    pub fn with_live_base_url(mut self, url: impl Into<String>) -> Self {
        self.live_base_url = url.into().trim_end_matches('/').to_string();
        self
    }

    pub fn with_manga_base_url(mut self, url: impl Into<String>) -> Self {
        self.manga_base_url = url.into().trim_end_matches('/').to_string();
        self
    }

    pub fn with_passport_base_url(mut self, url: impl Into<String>) -> Self {
        self.passport_base_url = url.into().trim_end_matches('/').to_string();
        self
    }

    pub fn with_user_agent(mut self, ua: impl Into<String>) -> Self {
        self.user_agent = ua.into();
        self
    }

    pub fn base_url(&self) -> &str {
        &self.base_url
    }

    pub fn live_base_url(&self) -> &str {
        &self.live_base_url
    }

    pub fn passport_base_url(&self) -> &str {
        &self.passport_base_url
    }

    fn url(&self, path: &str) -> String {
        format!("{}{}", self.base_url, path)
    }

    fn live_url(&self, path: &str) -> String {
        format!("{}{}", self.live_base_url, path)
    }

    fn manga_url(&self, path: &str) -> String {
        format!("{}{}", self.manga_base_url, path)
    }

    fn passport_url(&self, path: &str) -> String {
        format!("{}{}", self.passport_base_url, path)
    }

    fn headers(&self, cookie: Option<&CookieJar>) -> AppResult<HeaderMap> {
        let mut headers = HeaderMap::new();
        headers.insert(
            USER_AGENT,
            HeaderValue::from_str(&self.user_agent)
                .map_err(|_| AppError::Config("User-Agent 含非法字符".into()))?,
        );
        headers.insert(REFERER, HeaderValue::from_static(WEB_REFERER));
        headers.insert(ORIGIN, HeaderValue::from_static(WEB_ORIGIN));
        headers.insert(
            ACCEPT,
            HeaderValue::from_static("application/json, text/plain, */*"),
        );
        headers.insert(
            ACCEPT_LANGUAGE,
            HeaderValue::from_static("zh-CN,zh;q=0.9,en;q=0.8"),
        );
        if let Some(jar) = cookie {
            let value = jar.header_value()?;
            headers.insert(
                COOKIE,
                HeaderValue::from_str(&value)
                    .map_err(|_| AppError::BadRequest("Cookie 含非法字符".into()))?,
            );
        }
        Ok(headers)
    }

    pub(crate) async fn get_json<T: serde::de::DeserializeOwned>(
        &self,
        path: &str,
        query: &[(&str, String)],
        cookie: Option<&CookieJar>,
    ) -> AppResult<T> {
        let headers = self.headers(cookie)?;
        let response = self
            .http
            .get(self.url(path))
            .headers(headers)
            .query(query)
            .send()
            .await?;
        Self::decode::<T>(path, response).await
    }

    pub(crate) async fn post_form<T: serde::de::DeserializeOwned>(
        &self,
        path: &str,
        form: &[(&str, String)],
        cookie: Option<&CookieJar>,
    ) -> AppResult<T> {
        let headers = self.headers(cookie)?;
        let response = self
            .http
            .post(self.url(path))
            .headers(headers)
            .form(form)
            .send()
            .await?;
        Self::decode::<T>(path, response).await
    }

    /// 带自定义 Referer 的表单 POST（例如投币需要视频页 Referer）。
    pub(crate) async fn post_form_with_referer<T: serde::de::DeserializeOwned>(
        &self,
        path: &str,
        form: &[(&str, String)],
        cookie: Option<&CookieJar>,
        referer: &str,
    ) -> AppResult<T> {
        let mut headers = self.headers(cookie)?;
        headers.insert(
            REFERER,
            HeaderValue::from_str(referer)
                .map_err(|_| AppError::Config("Referer 含非法字符".into()))?,
        );
        let response = self
            .http
            .post(self.url(path))
            .headers(headers)
            .form(form)
            .send()
            .await?;
        Self::decode::<T>(path, response).await
    }
    /// 带自定义 Referer / Origin 的 GET（大会员大积分等子站接口）。
    pub(crate) async fn get_json_with_origin<T: serde::de::DeserializeOwned>(
        &self,
        path: &str,
        query: &[(&str, String)],
        referer: &'static str,
        origin: &'static str,
        cookie: Option<&CookieJar>,
    ) -> AppResult<T> {
        let mut headers = self.headers(cookie)?;
        headers.insert(REFERER, HeaderValue::from_static(referer));
        headers.insert(ORIGIN, HeaderValue::from_static(origin));
        let response = self
            .http
            .get(self.url(path))
            .headers(headers)
            .query(query)
            .send()
            .await?;
        Self::decode::<T>(path, response).await
    }

    /// 带自定义 Referer / Origin、查询参数和 JSON body 的 POST。
    pub(crate) async fn post_json_with_origin<T: serde::de::DeserializeOwned>(
        &self,
        path: &str,
        query: &[(&str, String)],
        body: &serde_json::Value,
        referer: &'static str,
        origin: &'static str,
        cookie: Option<&CookieJar>,
    ) -> AppResult<T> {
        let mut headers = self.headers(cookie)?;
        headers.insert(REFERER, HeaderValue::from_static(referer));
        headers.insert(ORIGIN, HeaderValue::from_static(origin));
        let response = self
            .http
            .post(self.url(path))
            .headers(headers)
            .query(query)
            .json(body)
            .send()
            .await?;
        Self::decode::<T>(path, response).await
    }

    /// 直播接口（`api.live.bilibili.com`）。
    pub(crate) async fn live_get_json<T: serde::de::DeserializeOwned>(
        &self,
        path: &str,
        query: &[(&str, String)],
        cookie: Option<&CookieJar>,
    ) -> AppResult<T> {
        let mut headers = self.headers(cookie)?;
        headers.insert(REFERER, HeaderValue::from_static(LIVE_REFERER));
        headers.insert(ORIGIN, HeaderValue::from_static(LIVE_ORIGIN));
        let response = self
            .http
            .get(self.live_url(path))
            .headers(headers)
            .query(query)
            .send()
            .await?;
        Self::decode::<T>(path, response).await
    }

    /// 直播接口的 GET（无查询参数版本）。
    pub(crate) async fn live_get<T: serde::de::DeserializeOwned>(
        &self,
        path: &str,
        cookie: Option<&CookieJar>,
    ) -> AppResult<T> {
        self.live_get_json(path, &[], cookie).await
    }

    pub(crate) async fn live_post_form<T: serde::de::DeserializeOwned>(
        &self,
        path: &str,
        form: &[(&str, String)],
        cookie: Option<&CookieJar>,
    ) -> AppResult<T> {
        let mut headers = self.headers(cookie)?;
        headers.insert(REFERER, HeaderValue::from_static(LIVE_REFERER));
        headers.insert(ORIGIN, HeaderValue::from_static(LIVE_ORIGIN));
        let response = self
            .http
            .post(self.live_url(path))
            .headers(headers)
            .form(form)
            .send()
            .await?;
        Self::decode::<T>(path, response).await
    }

    /// 漫画接口（`manga.bilibili.com`）：POST 空 body，返回状态码与响应体。
    ///
    /// Twirp 在“今日已签到”等场景会返回 HTTP 400，但响应体仍是可解析的信封；
    /// 所以这里不把非 2xx 直接当错误，交给调用方按信封判断。
    pub(crate) async fn manga_post(
        &self,
        path: &str,
        query: &[(&str, String)],
        cookie: Option<&CookieJar>,
    ) -> AppResult<(reqwest::StatusCode, String)> {
        let mut headers = self.headers(cookie)?;
        headers.insert(REFERER, HeaderValue::from_static(MANGA_REFERER));
        headers.insert(ORIGIN, HeaderValue::from_static(MANGA_ORIGIN));
        let response = self
            .http
            .post(self.manga_url(path))
            .headers(headers)
            .query(query)
            .send()
            .await?;
        let status = response.status();
        let body = response
            .text()
            .await
            .map_err(|_| AppError::Upstream(format!("{path} 读取响应体失败")))?;
        Ok((status, body))
    }

    /// 通行证接口（`passport.bilibili.com`），用于扫码登录二维码生成与轮询。
    pub(crate) async fn passport_get_json<T: serde::de::DeserializeOwned>(
        &self,
        path: &str,
        query: &[(&str, String)],
        cookie: Option<&CookieJar>,
    ) -> AppResult<T> {
        let (data, _) = self
            .passport_get_json_with_cookies(path, query, cookie)
            .await?;
        Ok(data)
    }

    /// 通行证接口，同时返回响应头里的 `Set-Cookie` 名值对。
    ///
    /// 扫码登录成功时，B 站可能只把部分 Cookie（例如 `bili_jct`）放在
    /// `Set-Cookie` 响应头里，`data.url` 的查询串并不完整；两者要合并使用。
    pub(crate) async fn passport_get_json_with_cookies<T: serde::de::DeserializeOwned>(
        &self,
        path: &str,
        query: &[(&str, String)],
        cookie: Option<&CookieJar>,
    ) -> AppResult<(T, Vec<(String, String)>)> {
        let headers = self.headers(cookie)?;
        let response = self
            .http
            .get(self.passport_url(path))
            .headers(headers)
            .query(query)
            .send()
            .await?;
        let set_cookies = parse_set_cookie_pairs(response.headers());
        let data = Self::decode::<T>(path, response).await?;
        Ok((data, set_cookies))
    }

    async fn decode<T: serde::de::DeserializeOwned>(
        path: &str,
        response: reqwest::Response,
    ) -> AppResult<T> {
        let status = response.status();
        let body = response
            .text()
            .await
            .map_err(|_| AppError::Upstream(format!("{path} 读取响应体失败")))?;
        if !status.is_success() {
            // 不回显响应体（可能包含回显的 Cookie）
            return Err(AppError::Upstream(format!("{path} 返回 HTTP {status}")));
        }
        serde_json::from_str(&body).map_err(|e| {
            let truncated: String = body.chars().take(120).collect();
            AppError::Upstream(format!(
                "{path} 响应无法解析为 JSON（{:?}，开头：{}）",
                e.classify(),
                crate::redact::scrub(&truncated)
            ))
        })
    }

    /// 解析通用信封：`{ code, message, data }`，`code != 0` 一律转为错误。
    pub(crate) fn unwrap_data<T>(path: &str, envelope: ApiEnvelope<T>) -> AppResult<T> {
        if envelope.code == 0 {
            Ok(envelope.data)
        } else {
            Err(map_api_error(path, envelope.code, &envelope.message))
        }
    }
}

/// 从响应的 `Set-Cookie` 头里提取 `name=value` 对（只取分号前的部分，忽略
/// `Path` / `Domain` 等属性）。值保留上游原样，不做百分号解码，方便直接拼回 Cookie 头。
fn parse_set_cookie_pairs(headers: &HeaderMap) -> Vec<(String, String)> {
    headers
        .get_all(SET_COOKIE)
        .iter()
        .filter_map(|value| value.to_str().ok())
        .filter_map(|raw| raw.split(';').next())
        .filter_map(|pair| pair.trim().split_once('='))
        .map(|(name, value)| (name.trim().to_string(), value.trim().to_string()))
        .filter(|(name, _)| !name.is_empty())
        .collect()
}

/// 把 B 站业务码映射为领域错误。登录失效（-101 / -111）需要重新扫码。
pub fn map_api_error(path: &str, code: i64, message: &str) -> AppError {
    let msg = crate::redact::scrub(message.trim());
    match code {
        -101 | -111 => AppError::Relogin(format!("{path}: {code} {msg}")),
        -400 => AppError::Upstream(format!("{path}: -400 {msg}（请求参数错误）")),
        -403 => AppError::Upstream(format!(
            "{path}: -403 {msg}（账号异常或权限不足，请确认账号状态与设备指纹）"
        )),
        -352 | -412 | -799 => AppError::Upstream(format!(
            "{path}: {code} {msg}（触发风控或请求过快，请增大延迟后重试）"
        )),
        // -504 是上游服务端超时（非登录失效、非参数错误），通常重试即可恢复
        -504 => AppError::Upstream(format!(
            "{path}: {code} {msg}（上游服务超时，稍后会自动重试）"
        )),
        -509 => AppError::Upstream(format!("{path}: {code} 请求过于频繁，请稍后再试")),
        other => AppError::Upstream(format!("{path}: {other} {msg}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_relogin_codes() {
        assert!(matches!(
            map_api_error("/nav", -101, "x"),
            AppError::Relogin(_)
        ));
        assert!(matches!(
            map_api_error("/nav", -111, "x"),
            AppError::Relogin(_)
        ));
        // -403 是账号异常/权限不足，不是登录失效；不能把账号误标成 relogin
        assert!(matches!(
            map_api_error("/coin/add", -403, "账号异常,操作失败"),
            AppError::Upstream(_)
        ));
        assert!(matches!(
            map_api_error("/coin/add", -400, "请求错误"),
            AppError::Upstream(_)
        ));
        assert!(matches!(
            map_api_error("/x", -509, "x"),
            AppError::Upstream(_)
        ));
        // -504 是上游超时，必须保留原始业务码与文案，且不能误判成登录失效
        match map_api_error("/xlive/web-room/v1/fansMedal/wear", -504, "服务调用超时") {
            AppError::Upstream(text) => {
                assert!(text.contains("-504"), "应保留业务码：{text}");
                assert!(text.contains("服务调用超时"), "应保留上游文案：{text}");
                assert!(text.contains("上游服务超时"), "应补充可读提示：{text}");
            }
            other => panic!("-504 应映射为 Upstream，实际：{other:?}"),
        }
        assert!(matches!(
            map_api_error("/x", 12345, "x"),
            AppError::Upstream(_)
        ));
    }

    #[test]
    fn unwrap_data_success_and_failure() {
        let ok: ApiEnvelope<serde_json::Value> =
            serde_json::from_str(r#"{"code":0,"message":"0","data":{"a":1}}"#).expect("parse");
        assert!(BiliClient::unwrap_data("/p", ok).is_ok());

        let bad: ApiEnvelope<serde_json::Value> =
            serde_json::from_str(r#"{"code":-101,"message":"账号未登录"}"#).expect("parse");
        assert!(matches!(
            BiliClient::unwrap_data("/p", bad),
            Err(AppError::Relogin(_))
        ));
    }

    #[test]
    fn parses_set_cookie_headers() {
        let mut headers = HeaderMap::new();
        headers.append(
            SET_COOKIE,
            HeaderValue::from_static("bili_jct=test-jct-placeholder; Path=/; Domain=bilibili.com"),
        );
        headers.append(
            SET_COOKIE,
            HeaderValue::from_static("SESSDATA=test-sessdata%2Cplaceholder; HttpOnly"),
        );
        let pairs = parse_set_cookie_pairs(&headers);
        let map: std::collections::HashMap<_, _> = pairs.into_iter().collect();
        assert_eq!(
            map.get("bili_jct").map(String::as_str),
            Some("test-jct-placeholder")
        );
        assert_eq!(
            map.get("SESSDATA").map(String::as_str),
            Some("test-sessdata%2Cplaceholder")
        );
    }
}
