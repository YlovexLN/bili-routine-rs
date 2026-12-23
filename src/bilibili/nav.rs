//! 账号状态查询：登录态与每日任务进度。

use crate::error::{AppError, AppResult};

use super::model::{
    ApiEnvelope, CardData, CoinTodayExp, FingerSpi, NavResponse, NavUserInfo, RankingData,
    RankingVideo, RewardStatus,
};
use super::{BiliClient, CookieJar};

impl BiliClient {
    /// `GET /x/frontend/finger/spi` —— 获取浏览器设备指纹（buvid3/buvid4）。
    pub async fn finger_spi(&self) -> AppResult<FingerSpi> {
        let env: ApiEnvelope<FingerSpi> =
            self.get_json("/x/frontend/finger/spi", &[], None).await?;
        let data = BiliClient::unwrap_data("/x/frontend/finger/spi", env)?;
        if data.b_3.trim().is_empty() || data.b_4.trim().is_empty() {
            return Err(AppError::Upstream(
                "/x/frontend/finger/spi 返回的设备指纹不完整".into(),
            ));
        }
        Ok(data)
    }

    /// 缺失或仍是旧版伪造指纹时，用 finger/spi 的真实值补齐。
    pub async fn ensure_fingerprint(&self, cookie: &mut CookieJar) -> AppResult<bool> {
        if !cookie.needs_fingerprint_refresh() {
            return Ok(false);
        }
        let data = self.finger_spi().await?;
        cookie.apply_fingerprint(&data.b_3, &data.b_4);
        Ok(true)
    }

    /// `GET /x/web-interface/ranking/v2?rid=0&type=all` —— 全站排行榜视频。
    pub async fn ranking_videos(&self, cookie: &CookieJar) -> AppResult<Vec<RankingVideo>> {
        let query = vec![("rid", "0".to_string()), ("type", "all".to_string())];
        let env: ApiEnvelope<RankingData> = self
            .get_json("/x/web-interface/ranking/v2", &query, Some(cookie))
            .await?;
        let data = BiliClient::unwrap_data("/x/web-interface/ranking/v2", env)?;
        Ok(data.list.into_iter().filter(|v| v.aid > 0).collect())
    }
    /// `GET /x/web-interface/nav` —— 登录状态与用户信息。
    pub async fn nav(&self, cookie: Option<&CookieJar>) -> AppResult<NavResponse> {
        self.get_json("/x/web-interface/nav", &[], cookie).await
    }

    /// 严格版本的 nav：未登录 / code != 0 直接返回 `Relogin`。
    pub async fn require_login(&self, cookie: &CookieJar) -> AppResult<NavUserInfo> {
        let nav = self.nav(Some(cookie)).await?;
        if nav.code != 0 {
            return Err(super::map_api_error(
                "/x/web-interface/nav",
                nav.code,
                &nav.message,
            ));
        }
        if !nav.data.is_login || nav.data.mid == 0 {
            return Err(AppError::Relogin("登录态已失效，请重新扫码登录".into()));
        }
        Ok(nav.data)
    }

    /// `GET /x/member/web/exp/reward` —— 每日任务进度。
    pub async fn reward_status(&self, cookie: &CookieJar) -> AppResult<RewardStatus> {
        let env: ApiEnvelope<RewardStatus> = self
            .get_json("/x/member/web/exp/reward", &[], Some(cookie))
            .await?;
        BiliClient::unwrap_data("/x/member/web/exp/reward", env)
    }

    /// `GET /x/web-interface/coin/today/exp` —— 今日投币经验。
    pub async fn coin_today_exp(&self, cookie: &CookieJar) -> AppResult<CoinTodayExp> {
        let env: ApiEnvelope<CoinTodayExp> = self
            .get_json("/x/web-interface/coin/today/exp", &[], Some(cookie))
            .await?;
        BiliClient::unwrap_data("/x/web-interface/coin/today/exp", env)
    }

    /// `GET /x/web-interface/card?mid=...` —— 公开接口，用 mid 换取头像地址。
    ///
    /// 不依赖 Cookie，因此可用于给已有账号补齐头像。
    pub async fn user_face(&self, mid: u64) -> AppResult<String> {
        if mid == 0 {
            return Err(AppError::BadRequest("mid 必须大于 0".into()));
        }
        let env: ApiEnvelope<CardData> = self
            .get_json("/x/web-interface/card", &[("mid", mid.to_string())], None)
            .await?;
        let data = BiliClient::unwrap_data("/x/web-interface/card", env)?;
        Ok(data.card.face)
    }
}
