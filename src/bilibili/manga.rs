//! 哔哩哔哩漫画：签到。
//!
//! 文档：
//! * 查询签到状态 `POST https://manga.bilibili.com/twirp/activity.v1.Activity/GetClockInInfo`
//! * 签到 `POST https://manga.bilibili.com/twirp/activity.v1.Activity/ClockIn`（form: `platform=android`）
//!
//! 注意：漫画接口的 `code` 可能是数字 `0`，也可能是字符串 `"invalid_argument"`（今日已签到），
//! 因此这里按 `serde_json::Value` 解析后再判断。

use crate::error::{AppError, AppResult};

use super::{BiliClient, CookieJar};

/// 漫画接口的返回信封（`code` 可能是 num 或 str）。
#[derive(Debug, Clone, Default, serde::Deserialize)]
pub struct MangaEnvelope<T> {
    #[serde(default)]
    pub code: serde_json::Value,
    #[serde(default)]
    pub msg: String,
    #[serde(default)]
    pub data: T,
}

impl<T> MangaEnvelope<T> {
    /// `code` 为 0（数字或字符串 "0"）才算成功。
    pub fn ok(&self) -> bool {
        match &self.code {
            serde_json::Value::Number(n) => n.as_i64() == Some(0),
            serde_json::Value::String(s) => s == "0",
            _ => false,
        }
    }

    /// 今日已签到（`invalid_argument` + "duplicate"）。
    pub fn already_clocked_in(&self) -> bool {
        let msg = self.msg.to_ascii_lowercase();
        msg.contains("duplicate") || msg.contains("已签到")
    }
}

/// 签到状态。
#[derive(Debug, Clone, Default, serde::Deserialize)]
pub struct MangaClockInInfo {
    /// 连续签到天数
    #[serde(default)]
    pub day_count: i64,
    /// 0 未签到，1 已签到
    #[serde(default)]
    pub status: i64,
}

impl MangaClockInInfo {
    pub fn signed(&self) -> bool {
        self.status == 1
    }
}

impl BiliClient {
    /// 查询漫画签到状态。
    pub async fn manga_clock_in_info(&self, cookie: &CookieJar) -> AppResult<MangaClockInInfo> {
        let env: MangaEnvelope<MangaClockInInfo> = self
            .manga_post_form(
                "/twirp/activity.v1.Activity/GetClockInInfo",
                &[],
                Some(cookie),
            )
            .await?;
        if !env.ok() {
            return Err(AppError::Upstream(format!(
                "漫画签到状态查询失败：{} {}",
                env.code,
                crate::redact::scrub(&env.msg)
            )));
        }
        Ok(env.data)
    }

    /// 执行漫画签到。返回 `Ok(true)` 表示本次签到成功，`Ok(false)` 表示今日已签到。
    pub async fn manga_clock_in(&self, cookie: &CookieJar) -> AppResult<bool> {
        let form = vec![("platform", "android".to_string())];
        let env: MangaEnvelope<serde_json::Value> = self
            .manga_post_form("/twirp/activity.v1.Activity/ClockIn", &form, Some(cookie))
            .await?;
        if env.ok() {
            return Ok(true);
        }
        if env.already_clocked_in() {
            return Ok(false);
        }
        Err(AppError::Upstream(format!(
            "漫画签到失败：{} {}",
            env.code,
            crate::redact::scrub(&env.msg)
        )))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_numeric_and_string_codes() {
        let ok_num: MangaEnvelope<serde_json::Value> =
            serde_json::from_str(r#"{"code":0,"msg":"","data":{}}"#).expect("num");
        assert!(ok_num.ok());

        let ok_str: MangaEnvelope<serde_json::Value> =
            serde_json::from_str(r#"{"code":"0","msg":"","data":{}}"#).expect("str");
        assert!(ok_str.ok());

        let dup: MangaEnvelope<serde_json::Value> = serde_json::from_str(
            r#"{"code":"invalid_argument","msg":"clockin clockin is duplicate","meta":{"argument":"clockin"}}"#,
        )
        .expect("dup");
        assert!(!dup.ok());
        assert!(dup.already_clocked_in());
    }

    #[test]
    fn parses_clock_in_info() {
        let info: MangaEnvelope<MangaClockInInfo> =
            serde_json::from_str(r#"{"code":0,"msg":"","data":{"day_count":58,"status":1}}"#)
                .expect("info");
        assert!(info.data.signed());
        assert_eq!(info.data.day_count, 58);

        let not: MangaEnvelope<MangaClockInInfo> =
            serde_json::from_str(r#"{"code":0,"msg":"","data":{"day_count":0,"status":0}}"#)
                .expect("info");
        assert!(!not.data.signed());
    }
}
