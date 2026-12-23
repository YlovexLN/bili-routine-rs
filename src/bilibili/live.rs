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
    ApiEnvelope, LiveMedalItem, LiveMedalPage, LiveRoomInfo, LiveSignInfo, LiveWallet,
    SilverToCoinResult,
};
use super::{BiliClient, CookieJar};

/// 发弹幕时属于「可预期拒绝」的业务码：这类结果应当跳过这个直播间，
/// 而不是记成任务失败，更不能中断整批。
///
/// 注意：`/msg/send` 的已知错误码只有 `-101 / -111 / -400 / 1003212（超长） / 10031（过快）`
/// （bilibili-API-collect 关停前的文档），**没有**「已禁言 / 已拉黑 / 房间隐藏」这类专用码。
/// 所以判断必须同时看数字码与上游文案，且未知码一律按「跳过」处理：
/// 宁可少发一条弹幕，也不能让某个房间的问题中断整批。
pub fn danmaku_skip_reason(code: i64, message: &str) -> Option<String> {
    let msg = message.trim();
    match code {
        -101 => return Some("账号未登录".to_string()),
        10031 => return Some("发送频率过快".to_string()),
        1003212 => return Some("弹幕超出长度限制".to_string()),
        _ => {}
    }
    let keywords: [(&str, &str); 8] = [
        ("禁言", "该直播间已禁言"),
        ("拉黑", "已被主播拉黑"),
        ("黑名单", "已被主播拉黑"),
        ("屏蔽", "该直播间已屏蔽"),
        ("未开播", "该直播间未开播"),
        ("不存在", "直播间不存在"),
        ("无权限", "无发言权限"),
        ("房间未开放", "直播间未开放"),
    ];
    if let Some((_, reason)) = keywords.iter().find(|(kw, _)| msg.contains(kw)) {
        return Some((*reason).to_string());
    }
    // 未知码：安全侧跳过，并带上原始码方便排查
    Some(format!("上游拒绝（code={code}）"))
}

/// 银瓜子换硬币的门槛：700 银瓜子 = 1 硬币（B 站规则）。
pub const SILVER_PER_COIN: i64 = 700;

/// 粉丝勋章列表单页上限（文档：超过 10 返回 `-1002002`）。
pub const MEDAL_PAGE_SIZE: u32 = 10;
/// 最多翻多少页（10 × 20 = 200 个牌子，足够覆盖绝大多数账号）。
pub const MEDAL_MAX_PAGES: u32 = 20;

impl BiliClient {
    /// `GET /room/v1/Room/get_info?room_id=...` —— 直播间当前状态。
    ///
    /// 返回 `live_status`：1 直播中，0 未开播，2 轮播。该接口是公开接口，无需 Cookie。
    pub async fn live_room_status(&self, room_id: u64) -> AppResult<i64> {
        if room_id == 0 {
            return Err(AppError::BadRequest(
                "查询开播状态的 room_id 不能为 0".into(),
            ));
        }
        let query = vec![("room_id", room_id.to_string())];
        let env: ApiEnvelope<LiveRoomInfo> = self
            .live_get_json("/room/v1/Room/get_info", &query, None)
            .await?;
        let data = BiliClient::unwrap_data("/room/v1/Room/get_info", env)?;
        Ok(data.live_status)
    }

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

    /// `POST /xlive/app-ucenter/v1/like_info_v3/like/likeReportV3` —— 给直播间点赞。
    ///
    /// **文档缺失说明**：bilibili-API-collect 已于 2026-01 关停，该接口没有权威文档。
    /// 路径与参数由项目所有者提供，并与社区书签脚本（zkl2333/bilibili-live-like-bookmarklet）一致：
    ///
    /// | 参数 | 含义 |
    /// | --- | --- |
    /// | `click_time` | 点赞次数（网页端一次点 50） |
    /// | `room_id` | 直播间 ID |
    /// | `uid` | 当前登录账号 UID（取自 Cookie 的 DedeUserID） |
    /// | `anchor_id` | 主播 UID（取自粉丝牌的 target_id） |
    /// | `csrf_token` / `csrf` | Cookie 里 bili_jct 的值 |
    ///
    /// 已用无凭据请求核实路径存在（返回 `-352` 风控校验而非 404，GET 请求返回 405）。
    /// **没有用真实账号验证过成功点赞**，因此调用方必须把失败当作「跳过」而不是「失败」。
    pub async fn like_report(
        &self,
        cookie: &CookieJar,
        room_id: u64,
        anchor_id: u64,
        click_time: u32,
    ) -> AppResult<()> {
        if room_id == 0 {
            return Err(AppError::BadRequest("点赞的直播间 room_id 不能为 0".into()));
        }
        let csrf = cookie.csrf()?;
        // uid 必须是当前登录账号的 UID：DedeUserID 解析不出来就不要发请求，
        // 传 0 只会被上游当成无效请求，白白消耗一次风控配额。
        let uid: u64 = cookie
            .dede_user_id
            .trim()
            .parse()
            .map_err(|_| AppError::Relogin("Cookie 的 DedeUserID 不是有效 UID".into()))?;
        if anchor_id == 0 {
            return Err(AppError::BadRequest("点赞的主播 UID 不能为 0".into()));
        }
        let form = vec![
            ("click_time", click_time.max(1).to_string()),
            ("room_id", room_id.to_string()),
            ("uid", uid.to_string()),
            ("anchor_id", anchor_id.to_string()),
            ("csrf", csrf.to_string()),
            ("csrf_token", csrf.to_string()),
            ("visit_id", String::new()),
        ];
        let env: ApiEnvelope<serde_json::Value> = self
            .live_post_form(
                "/xlive/app-ucenter/v1/like_info_v3/like/likeReportV3",
                &form,
                Some(cookie),
            )
            .await?;
        BiliClient::unwrap_data("/xlive/app-ucenter/v1/like_info_v3/like/likeReportV3", env)?;
        Ok(())
    }

    /// `GET /xlive/revenue/v1/wallet/getStatus` —— 查询直播钱包（瓜子/硬币）。
    ///
    /// 注意：该端点未收录于 bilibili-API-collect，属于社区通用接口，
    /// 因此这里只把它当作**前置校验**：查不到余额就绝不执行兑换。
    pub async fn live_wallet(&self, cookie: &CookieJar) -> AppResult<LiveWallet> {
        let path = "/xlive/revenue/v1/wallet/getStatus";
        let env: ApiEnvelope<LiveWallet> = self.live_get(path, Some(cookie)).await?;
        BiliClient::unwrap_data(path, env)
    }

    /// `POST /xlive/revenue/v1/wallet/silver2coin` —— 银瓜子换硬币。
    ///
    /// 调用方必须先用 [`BiliClient::live_wallet`] 校验银瓜子余额。
    pub async fn silver_to_coin(&self, cookie: &CookieJar) -> AppResult<SilverToCoinResult> {
        let csrf = cookie.csrf()?;
        let form = vec![
            ("csrf", csrf.to_string()),
            ("csrf_token", csrf.to_string()),
            ("visit_id", String::new()),
        ];
        let path = "/xlive/revenue/v1/wallet/silver2coin";
        let env: ApiEnvelope<SilverToCoinResult> =
            self.live_post_form(path, &form, Some(cookie)).await?;
        BiliClient::unwrap_data(path, env)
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
