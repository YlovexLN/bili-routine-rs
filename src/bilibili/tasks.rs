//! 每日任务调用：观看心跳、分享、投币、登录签到。
//!
//! 规则（详见 `.agents/rules/bilibili-api.md`）：
//! * 先查后做：每次动作前先读状态，已完成的直接跳过；
//! * 投币数量由「今日已得投币经验」推算，绝不重复投币、绝不超出每日上限或余额；
//! * CSRF 只取 Cookie 中的 `bili_jct`，不落日志；
//! * 每次请求重新随机 `dm_*` 指纹，请求间延迟由上层执行器控制。

use rand::Rng;

use crate::error::{AppError, AppResult};

use super::model::{ApiEnvelope, CoinAddResult, HeartbeatResult, ShareResult};
use super::sign::fingerprint_params;
use super::{BiliClient, CookieJar};

/// 观看心跳参数。
#[derive(Debug, Clone, Copy)]
pub struct WatchStep {
    /// 本次上报的视频进度（秒）
    pub played_time: u32,
    /// 本次上报的观看时长（秒）
    pub elapsed: u32,
    /// 视频总时长（秒）
    pub duration: u32,
}

impl WatchStep {
    /// 构造一次上报：进度按步长递增，超过总时长后取模回绕，保证不会超过视频长度。
    pub fn new(step_index: u32, step_secs: u32, duration_secs: u32) -> Self {
        let duration = duration_secs.max(step_secs).max(1);
        let elapsed = step_secs.min(duration).max(1);
        let raw = (step_index + 1).saturating_mul(elapsed);
        let played_time = raw % duration;
        Self {
            played_time,
            elapsed,
            duration,
        }
    }
}

impl BiliClient {
    /// `GET /x/click-interface/web/heartbeat` —— 模拟观看上报。
    pub async fn send_heartbeat(
        &self,
        cookie: &CookieJar,
        aid: u64,
        step: WatchStep,
    ) -> AppResult<()> {
        let csrf = cookie.csrf()?;
        let start_ts = super::sign::now_wts().saturating_sub(u64::from(step.elapsed));
        let cid_known = cid_for_aid(aid).is_some();
        // 先把随机量算完再 await：`ThreadRng` 不是 Send，不能跨 await 持有
        let last_click_time = start_ts.saturating_sub(rand::thread_rng().gen_range(1..5));
        let mut params: Vec<(&str, String)> = vec![
            ("aid", aid.to_string()),
            // 拿不到真实 cid 时留空，由 B 站按 aid 推断；不伪造一个不存在的 cid
            (
                "cid",
                cid_for_aid(aid).map(|c| c.to_string()).unwrap_or_default(),
            ),
            ("mid", cookie.dede_user_id.clone()),
            ("jsonp", "jsonp".to_string()),
            ("type", "3".to_string()),
            ("sub_type", "0".to_string()),
            ("played_time", step.played_time.to_string()),
            ("real_played_time", step.played_time.to_string()),
            ("realtime", step.elapsed.to_string()),
            ("dt", "2".to_string()),
            ("play_type", "0".to_string()),
            ("start_ts", start_ts.to_string()),
            ("csrf", csrf.to_string()),
            ("last_click_time", last_click_time.to_string()),
        ];
        if !cid_known {
            params.retain(|(k, _)| *k != "cid");
        }
        params.extend(fingerprint_params());

        let _: HeartbeatResult = self
            .post_form("/x/click-interface/web/heartbeat", &params, Some(cookie))
            .await?;
        Ok(())
    }

    /// `POST /x/web-interface/share/add` —— 分享视频（每天一次）。
    pub async fn share_video(&self, cookie: &CookieJar, aid: u64) -> AppResult<ShareResult> {
        let csrf = cookie.csrf()?;
        let params = vec![("aid", aid.to_string()), ("csrf", csrf.to_string())];
        let env: ApiEnvelope<ShareResult> = self
            .post_form("/x/web-interface/share/add", &params, Some(cookie))
            .await?;
        BiliClient::unwrap_data("/x/web-interface/share/add", env)
    }

    /// `POST /x/web-interface/coin/add` —— 给视频投币。`num` 必须由上层算好（1..=2）。
    pub async fn add_coin(
        &self,
        cookie: &CookieJar,
        aid: u64,
        num: u8,
        select_like: bool,
    ) -> AppResult<CoinAddResult> {
        if !(1..=2).contains(&num) {
            return Err(AppError::BadRequest("单次投币数量必须在 1..=2".into()));
        }
        let csrf = cookie.csrf()?;
        let mut params: Vec<(&str, String)> = vec![
            ("aid", aid.to_string()),
            ("multiply", num.to_string()),
            ("select_like", u8::from(select_like).to_string()),
            ("cross_domain", "true".to_string()),
            ("eab_x", "2".to_string()),
            ("ramval", "3".to_string()),
            ("source", "web_normal".to_string()),
            ("ga", "1".to_string()),
            ("csrf", csrf.to_string()),
        ];
        params.extend(fingerprint_params());
        let referer = format!("https://www.bilibili.com/video/av{aid}");
        let env: ApiEnvelope<CoinAddResult> = self
            .post_form_with_referer("/x/web-interface/coin/add", &params, Some(cookie), &referer)
            .await?;
        BiliClient::unwrap_data("/x/web-interface/coin/add", env)
    }
}

/// 观看默认使用一个固定的公开视频（av170001）。
pub const DEFAULT_WATCH_AID: u64 = 170_001;

/// 已知视频的 cid。未知视频返回 `None`，心跳请求将不带 cid。
fn cid_for_aid(aid: u64) -> Option<u64> {
    match aid {
        DEFAULT_WATCH_AID => Some(31_611),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn watch_step_advances() {
        let a = WatchStep::new(0, 15, 300);
        assert_eq!(a.played_time, 15);
        assert_eq!(a.elapsed, 15);
        let b = WatchStep::new(3, 15, 300);
        assert_eq!(b.played_time, 60);
    }

    #[test]
    fn watch_step_wraps_after_end() {
        let s = WatchStep::new(100, 15, 120);
        assert!(s.played_time <= s.duration);
        assert!(s.elapsed > 0);
    }

    #[test]
    fn known_cid_lookup() {
        assert_eq!(cid_for_aid(DEFAULT_WATCH_AID), Some(31_611));
        assert_eq!(cid_for_aid(42), None);
    }

    #[test]
    fn client_constructs_offline() {
        let client = BiliClient::new(
            "https://example.invalid",
            std::time::Duration::from_millis(10),
        );
        assert!(client.is_ok());
        assert_eq!(
            client.expect("client").base_url(),
            "https://example.invalid"
        );
    }
}
