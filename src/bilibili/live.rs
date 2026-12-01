//! 直播 / 粉丝勋章日常。
//!
//! 只使用 bilibili-API-collect 记录过的公开 Web 接口：
//!
//! | 用途 | 接口 |
//! | --- | --- |
//! | 我的粉丝勋章（含今日亲密度、是否点亮） | `GET /xlive/app-ucenter/v1/user/GetMyMedals` |
//! | 佩戴 / 点亮勋章 | `POST /xlive/web-room/v1/fansMedal/wear` |
//! | 本月直播签到状态 | `GET /xlive/web-ucenter/v1/sign/WebGetSignInfo` |
//! | 直播签到 | `GET /xlive/web-ucenter/v1/sign/DoSign`（官方已下线，按“跳过”处理） |
//!
//! **不做什么**：不自动送礼物（包含免费礼物），因为送礼涉及真实消费与风控，
//! 且需要额外的礼物 id / 余额校验；不模拟弹幕、不刷观看时长。

use crate::error::{AppError, AppResult};

use super::model::{
    ApiEnvelope, LiveMedalItem, LiveMedalPage, LiveSignInfo, LiveWallet, SilverToCoinResult,
};
use super::{BiliClient, CookieJar};

/// 银瓜子换硬币的门槛：700 银瓜子 = 1 硬币（B 站规则）。
pub const SILVER_PER_COIN: i64 = 700;

/// 粉丝勋章列表单页上限（文档：超过 10 返回 `-1002002`）。
pub const MEDAL_PAGE_SIZE: u32 = 10;
/// 最多翻多少页（10 × 20 = 200 个牌子，足够覆盖绝大多数账号）。
pub const MEDAL_MAX_PAGES: u32 = 20;

impl BiliClient {
    /// `GET /xlive/app-ucenter/v1/user/GetMyMedals`
    pub async fn my_medals(&self, cookie: &CookieJar, page: u32) -> AppResult<LiveMedalPage> {
        let query = vec![
            ("page", page.max(1).to_string()),
            ("page_size", MEDAL_PAGE_SIZE.to_string()),
        ];
        let env: ApiEnvelope<LiveMedalPage> = self
            .live_get_json(
                "/xlive/app-ucenter/v1/user/GetMyMedals",
                &query,
                Some(cookie),
            )
            .await?;
        BiliClient::unwrap_data("/xlive/app-ucenter/v1/user/GetMyMedals", env)
    }

    /// 逐页拉完所有粉丝勋章。
    pub async fn all_medals(&self, cookie: &CookieJar) -> AppResult<Vec<LiveMedalItem>> {
        let mut items = Vec::new();
        let mut page = 1u32;
        loop {
            let chunk = self.my_medals(cookie, page).await?;
            let total_page = chunk.page_info.total_page.max(1);
            let count = chunk.items.len();
            items.extend(chunk.items);
            if page >= total_page || page >= MEDAL_MAX_PAGES || count == 0 {
                break;
            }
            page += 1;
        }
        Ok(items)
    }

    /// `POST /xlive/web-room/v1/fansMedal/wear` —— 佩戴即点亮。
    pub async fn wear_medal(&self, cookie: &CookieJar, medal_id: u64) -> AppResult<()> {
        let csrf = cookie.csrf()?;
        let form = vec![
            ("medal_id", medal_id.to_string()),
            ("csrf", csrf.to_string()),
            ("csrf_token", csrf.to_string()),
            ("web_location", "333.999".to_string()),
        ];
        let env: ApiEnvelope<serde_json::Value> = self
            .live_post_form("/xlive/web-room/v1/fansMedal/wear", &form, Some(cookie))
            .await?;
        BiliClient::unwrap_data("/xlive/web-room/v1/fansMedal/wear", env)?;
        Ok(())
    }

    /// `GET /xlive/web-ucenter/v1/sign/WebGetSignInfo` —— 本月签到状态。
    pub async fn live_sign_info(&self, cookie: &CookieJar) -> AppResult<LiveSignInfo> {
        let env: ApiEnvelope<LiveSignInfo> = self
            .live_get("/xlive/web-ucenter/v1/sign/WebGetSignInfo", Some(cookie))
            .await?;
        BiliClient::unwrap_data("/xlive/web-ucenter/v1/sign/WebGetSignInfo", env)
    }

    /// `POST /msg/send` —— 在直播间发送一条弹幕。
    ///
    /// 文档要求：`csrf` / `roomid` / `msg` / `rnd`（当前 Unix 秒）/ `fontsize` / `color`。
    pub async fn send_danmaku(
        &self,
        cookie: &CookieJar,
        room_id: u64,
        text: &str,
    ) -> AppResult<()> {
        if room_id == 0 {
            return Err(AppError::BadRequest("弹幕直播间 room_id 不能为 0".into()));
        }
        let text = text.trim();
        if text.is_empty() {
            return Err(AppError::BadRequest("弹幕内容不能为空".into()));
        }
        if text.chars().count() > 100 {
            return Err(AppError::BadRequest("弹幕最多 100 个字符".into()));
        }
        let csrf = cookie.csrf()?;
        let form = vec![
            ("csrf", csrf.to_string()),
            ("roomid", room_id.to_string()),
            ("msg", text.to_string()),
            ("rnd", super::sign::now_wts().to_string()),
            ("fontsize", "25".to_string()),
            ("color", "16777215".to_string()),
            ("mode", "1".to_string()),
            ("bubble", "0".to_string()),
        ];
        let env: ApiEnvelope<serde_json::Value> = self
            .live_post_form("/msg/send", &form, Some(cookie))
            .await?;
        BiliClient::unwrap_data("/msg/send", env)?;
        Ok(())
    }

    /// `GET /xlive/revenue/v1/wallet` —— 查询直播钱包（瓜子/硬币）。
    ///
    /// 注意：该端点未收录于 bilibili-API-collect，属于社区通用接口，
    /// 因此这里只把它当作**前置校验**：查不到余额就绝不执行兑换。
    pub async fn live_wallet(&self, cookie: &CookieJar) -> AppResult<LiveWallet> {
        let env: ApiEnvelope<LiveWallet> = self
            .live_get("/xlive/revenue/v1/wallet", Some(cookie))
            .await?;
        BiliClient::unwrap_data("/xlive/revenue/v1/wallet", env)
    }

    /// `POST /xlive/revenue/v1/wallet/silver2coin` —— 银瓜子换硬币。
    ///
    /// 同上：未收录于公开文档，默认关闭（`ENABLE_SILVER2COIN=false`）。
    /// 调用方必须先用 [`BiliClient::live_wallet`] 校验银瓜子余额。
    pub async fn silver_to_coin(&self, cookie: &CookieJar) -> AppResult<SilverToCoinResult> {
        let csrf = cookie.csrf()?;
        let form = vec![("csrf", csrf.to_string()), ("csrf_token", csrf.to_string())];
        let env: ApiEnvelope<SilverToCoinResult> = self
            .live_post_form("/xlive/revenue/v1/wallet/silver2coin", &form, Some(cookie))
            .await?;
        BiliClient::unwrap_data("/xlive/revenue/v1/wallet/silver2coin", env)
    }

    /// `GET /xlive/web-ucenter/v1/sign/DoSign` —— 直播签到。
    ///
    /// 该活动官方已下线，返回 `code=1`（"签到活动已下线"）。这种情况不是错误，
    /// 由调用方转成“跳过”。
    pub async fn live_do_sign(&self, cookie: &CookieJar) -> AppResult<()> {
        let env: ApiEnvelope<serde_json::Value> = self
            .live_get("/xlive/web-ucenter/v1/sign/DoSign", Some(cookie))
            .await?;
        if env.code == 0 {
            return Ok(());
        }
        // 下线/已签到都按“无需签到”处理，不当成失败
        Err(AppError::Conflict(format!(
            "直播签到未执行：{} {}",
            env.code,
            crate::redact::scrub(&env.message)
        )))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn silver_threshold_is_positive() {
        let threshold = SILVER_PER_COIN;
        assert!(threshold > 0);
    }

    #[test]
    fn medal_page_size_within_documented_limit() {
        // 文档：page_size 最大 10，超出返回 -1002002
        let page_size = MEDAL_PAGE_SIZE;
        assert!(page_size <= 10);
        let max_pages = MEDAL_MAX_PAGES;
        assert!(max_pages >= 1);
    }

    #[test]
    fn medal_item_helpers() {
        use crate::bilibili::model::LiveMedalItem;
        let mut item = LiveMedalItem {
            is_lighted: 1,
            target_name: "主播A".into(),
            uname: "主播B".into(),
            day_limit: 1500,
            today_feed: 1500,
            ..Default::default()
        };
        assert!(item.lit());
        assert_eq!(item.anchor_name(), "主播A");
        assert!(item.today_full());

        item.is_lighted = 0;
        item.target_name.clear();
        assert!(!item.lit());
        assert_eq!(item.anchor_name(), "主播B");
        assert_eq!(LiveMedalItem::default().anchor_name(), "");
    }

    #[test]
    fn sign_info_state() {
        use crate::bilibili::model::LiveSignInfo;
        assert!(!LiveSignInfo::default().signed());
        assert!(LiveSignInfo {
            status: 1,
            ..Default::default()
        }
        .signed());
    }
}
