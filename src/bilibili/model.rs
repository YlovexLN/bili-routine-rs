//! B 站 Web API 的响应类型。字段名与官方文档一致，全部 `#[serde(default)]` 容忍缺字段，
//! 避免上游加字段就把整个任务打挂。

use serde::{Deserialize, Serialize};

/// 通用信封 `{ code, message, data }`。
///
/// 上游失败时经常把 `data` 写成 `null`；直接按 `T` 反序列化会让调用方
/// 看不到真正的错误码，所以这里把缺失或 `null` 都落回 `T::default()`。
#[derive(Debug, Clone)]
pub struct ApiEnvelope<T> {
    pub code: i64,
    pub message: String,
    pub data: T,
}

impl<'de, T> Deserialize<'de> for ApiEnvelope<T>
where
    T: Deserialize<'de> + Default,
{
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        #[derive(Deserialize)]
        struct Raw<T> {
            #[serde(default)]
            code: i64,
            #[serde(default)]
            message: String,
            #[serde(default)]
            data: Option<T>,
        }
        let raw = Raw::<T>::deserialize(deserializer)?;
        Ok(Self {
            code: raw.code,
            message: raw.message,
            data: raw.data.unwrap_or_default(),
        })
    }
}

/// 部分接口直接返回 `{ code, message, data: T }`，另一部分直接平铺字段；
/// 这个包装用于 `data` 可能缺失的情况。
#[derive(Debug, Clone, Default, Deserialize)]
pub struct EmptyData {}

/// `GET /x/web-interface/nav`
#[derive(Debug, Clone, Deserialize)]
pub struct NavResponse {
    #[serde(default)]
    pub code: i64,
    #[serde(default)]
    pub message: String,
    #[serde(default)]
    pub data: NavUserInfo,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct NavUserInfo {
    #[serde(default, rename = "isLogin")]
    pub is_login: bool,
    #[serde(default)]
    pub mid: u64,
    #[serde(default)]
    pub uname: String,
    /// 头像地址（https），未登录时可缺失。
    #[serde(default)]
    pub face: String,
    #[serde(default)]
    pub vip_status: i64,
    #[serde(default)]
    pub money: f64,
    #[serde(default)]
    pub level_info: LevelInfo,
}

impl NavUserInfo {
    pub fn uid_string(&self) -> String {
        if self.mid == 0 {
            String::new()
        } else {
            self.mid.to_string()
        }
    }
}

/// `GET /x/frontend/finger/spi` —— 浏览器设备指纹（buvid3/buvid4）。
#[derive(Debug, Clone, Default, Deserialize)]
pub struct FingerSpi {
    #[serde(default)]
    pub b_3: String,
    #[serde(default)]
    pub b_4: String,
}

/// `GET /x/web-interface/ranking/v2?rid=0&type=all` 的条目（只取投币需要的字段）。
#[derive(Debug, Clone, Default, Deserialize)]
pub struct RankingVideo {
    #[serde(default)]
    pub aid: u64,
    #[serde(default)]
    pub bvid: String,
    #[serde(default)]
    pub title: String,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct RankingData {
    #[serde(default)]
    pub list: Vec<RankingVideo>,
}
/// `GET /x/web-interface/card?mid=...`
#[derive(Debug, Clone, Default, Deserialize)]
pub struct CardData {
    #[serde(default)]
    pub card: CardInfo,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct CardInfo {
    /// 真实响应里 mid 是字符串，这里只取头像，不解析其他字段避免类型不匹配。
    #[serde(default)]
    pub face: String,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct LevelInfo {
    #[serde(default)]
    pub current_level: i64,
}

/// B 站账号最高等级（Lv6）。
pub const MAX_ACCOUNT_LEVEL: i64 = 6;

/// 每日任务经验上限：登录 5 + 观看 5 + 分享 5 + 投币 50。
pub const DAILY_TASK_EXP_CAP: i64 = 65;

/// `GET /x/member/web/exp/reward`
#[derive(Debug, Clone, Default, Deserialize, Serialize)]
pub struct RewardStatus {
    /// 每日登录：true 表示已完成
    #[serde(default)]
    pub login: bool,
    /// 每日观看：true 表示已完成
    #[serde(default)]
    pub watch: bool,
    /// 每日投币获得的经验（上限 50，即投币任务已完成的表现之一）
    #[serde(default)]
    pub coins: i64,
    /// 每日分享：true 表示已完成
    #[serde(default)]
    pub share: bool,
    /// 今日已获得的经验合计
    #[serde(default)]
    pub exp: i64,
    /// 距离升级还需的经验
    #[serde(default)]
    pub h6_exp: i64,
}

impl RewardStatus {
    /// 投币任务是否已完成：投币获得 50 经验即达标。
    pub fn coin_done(&self) -> bool {
        self.coins >= 50
    }

    /// 每日任务经验是否已拿满（65）。
    pub fn exp_done(&self) -> bool {
        self.exp >= DAILY_TASK_EXP_CAP
    }
}

/// `GET /x/web-interface/coin/today/exp`
///
/// 上游现在把 `data` 直接返回为数字（投币经验），旧格式是 `{ "exp": 数字 }`；
/// 两种都要接受，缺失/`null` 按 0 处理。
#[derive(Debug, Clone, Default)]
pub struct CoinTodayExp {
    /// 今日通过投币已获得的经验：每投 1 枚 +10，上限 50
    pub exp: i64,
}

impl<'de> serde::Deserialize<'de> for CoinTodayExp {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let value = serde_json::Value::deserialize(deserializer)?;
        let exp = match value {
            serde_json::Value::Number(n) => n
                .as_i64()
                .or_else(|| n.as_f64().map(|v| v as i64))
                .unwrap_or(0),
            serde_json::Value::String(s) => s.trim().parse().unwrap_or(0),
            serde_json::Value::Object(map) => map
                .get("exp")
                .and_then(|v| {
                    v.as_i64()
                        .or_else(|| v.as_str().and_then(|s| s.parse().ok()))
                })
                .unwrap_or(0),
            _ => 0,
        };
        Ok(Self { exp })
    }
}

impl CoinTodayExp {
    /// 今日还需再投几枚硬币才能拿满投币任务。
    pub fn remaining_coins(&self) -> u8 {
        let gained = self.exp.max(0);
        if gained >= 50 {
            0
        } else {
            // 每枚 10 经验，向上取整
            ((50 - gained) as f64 / 10.0).ceil() as u8
        }
    }
}

/// `POST /x/web-interface/share/add`
#[derive(Debug, Clone, Default, Deserialize)]
pub struct ShareResult {
    #[serde(default)]
    pub share_id: serde_json::Value,
}

/// `POST /x/web-interface/coin/add`
#[derive(Debug, Clone, Default, Deserialize)]
pub struct CoinAddResult {
    #[serde(default)]
    pub like: bool,
}

/// `GET /x/click-interface/web/heartbeat`
#[derive(Debug, Clone, Default, Deserialize)]
pub struct HeartbeatResult {}

/// `GET /x/web-interface/view` 的 `data`（只取观看心跳需要的字段）
#[derive(Debug, Clone, Default, Deserialize)]
pub struct VideoView {
    #[serde(default)]
    pub aid: u64,
    #[serde(default)]
    pub cid: u64,
    #[serde(default)]
    pub duration: u32,
}

// ---------------------------------------------------------------- 直播 / 粉丝勋章

/// `GET /xlive/app-ucenter/v1/user/GetMyMedals` 的 `data`
#[derive(Debug, Clone, Default, Deserialize)]
pub struct LiveMedalPage {
    #[serde(default)]
    pub count: i64,
    #[serde(default)]
    pub items: Vec<LiveMedalItem>,
    #[serde(default)]
    pub page_info: LiveMedalPageInfo,
}

#[derive(Debug, Clone, Deserialize)]
pub struct LiveMedalPageInfo {
    #[serde(default)]
    pub total_page: u32,
    #[serde(default)]
    pub cur_page: u32,
}

impl Default for LiveMedalPageInfo {
    fn default() -> Self {
        Self {
            total_page: 1,
            cur_page: 1,
        }
    }
}

/// 一枚粉丝勋章。
#[derive(Debug, Clone, Default, Deserialize)]
pub struct LiveMedalItem {
    #[serde(default)]
    pub medal_id: u64,
    #[serde(default)]
    pub medal_name: String,
    /// 是否点亮：0 未点亮，1 已点亮（大小写两种上游写法都接受）
    #[serde(default, alias = "isLight")]
    pub is_lighted: i64,
    #[serde(default)]
    pub level: i64,
    /// 当前亲密度
    #[serde(default)]
    pub intimacy: i64,
    /// 升级所需亲密度
    #[serde(default)]
    pub next_intimacy: i64,
    /// 今日已获得亲密度
    #[serde(default)]
    pub today_feed: i64,
    /// 每日亲密度上限
    #[serde(default)]
    pub day_limit: i64,
    /// 主播直播间房间号
    #[serde(default)]
    pub roomid: u64,
    /// 主播 uid
    #[serde(default)]
    pub target_id: u64,
    #[serde(default)]
    pub target_name: String,
    #[serde(default)]
    pub uname: String,
}

impl LiveMedalItem {
    pub fn lit(&self) -> bool {
        self.is_lighted == 1
    }

    /// 展示用主播名：`target_name` 与 `uname` 都可能为空。
    pub fn anchor_name(&self) -> &str {
        if !self.target_name.is_empty() {
            &self.target_name
        } else {
            &self.uname
        }
    }

    /// 今日亲密度是否达到上限。
    pub fn today_full(&self) -> bool {
        self.day_limit > 0 && self.today_feed >= self.day_limit
    }
}

/// `GET /xlive/web-ucenter/v1/sign/WebGetSignInfo`
#[derive(Debug, Clone, Default, Deserialize)]
pub struct LiveSignInfo {
    /// 今日签到奖励描述
    #[serde(default)]
    pub text: String,
    /// 0 未签到，1 已签到
    #[serde(default)]
    pub status: i64,
    #[serde(default, alias = "hadSignDays")]
    pub had_sign_days: i64,
    #[serde(default, alias = "allDays")]
    pub all_days: i64,
}

impl LiveSignInfo {
    pub fn signed(&self) -> bool {
        self.status == 1
    }
}

/// 扫码登录：`GET /x/passport-login/web/qrcode/generate`
#[derive(Debug, Clone, Default, Deserialize)]
pub struct QrGenerate {
    pub url: String,
    #[serde(default)]
    pub qrcode_key: String,
}

/// 扫码登录：`GET /x/passport-login/web/qrcode/poll`
#[derive(Debug, Clone, Default, Deserialize)]
pub struct QrPollData {
    pub url: String,
    #[serde(default)]
    pub refresh_token: String,
    #[serde(default)]
    pub timestamp: i64,
    /// 0=登录成功 86101=未扫码 86090=已扫码未确认 86038=二维码失效
    #[serde(default)]
    pub code: i64,
    #[serde(default)]
    pub message: String,
}

/// 扫码成功后返回的跨域跳转地址里携带的 Cookie 键值对。
pub fn parse_login_cookie(url: &str) -> Vec<(String, String)> {
    let query = match url.split_once('?') {
        Some((_, q)) => q,
        None => return Vec::new(),
    };
    query
        .split('&')
        .filter_map(|pair| pair.split_once('='))
        .map(|(k, v)| {
            (
                k.to_string(),
                percent_encoding::percent_decode_str(v)
                    .decode_utf8_lossy()
                    .to_string(),
            )
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_nav_logged_in() {
        let raw = r#"{"code":0,"message":"0","data":{"isLogin":true,"mid":123456,"uname":"测试","vipStatus":0,"money":12.5,"level_info":{"current_level":5}}}"#;
        let nav: NavResponse = serde_json::from_str(raw).expect("nav");
        assert_eq!(nav.code, 0);
        assert!(nav.data.is_login);
        assert_eq!(nav.data.uid_string(), "123456");
        assert_eq!(nav.data.level_info.current_level, 5);
    }

    #[test]
    fn parses_nav_logged_out() {
        let raw = r#"{"code":-101,"message":"账号未登录","data":{"isLogin":false}}"#;
        let nav: NavResponse = serde_json::from_str(raw).expect("nav");
        assert_eq!(nav.code, -101);
        assert!(!nav.data.is_login);
        assert!(nav.data.uname.is_empty());
    }

    #[test]
    fn parses_reward_status() {
        let raw = r#"{"code":0,"message":"0","data":{"login":true,"watch":false,"coins":10,"share":true,"exp":25,"h6_exp":100}}"#;
        let env: ApiEnvelope<RewardStatus> = serde_json::from_str(raw).expect("reward");
        assert_eq!(env.code, 0);
        let reward = env.data;
        assert!(reward.login);
        assert!(!reward.watch);
        assert!(!reward.coin_done());
        assert_eq!(reward.exp, 25);
    }

    #[test]
    fn coin_exp_remaining_calculation() {
        assert_eq!(CoinTodayExp { exp: 0 }.remaining_coins(), 5);
        assert_eq!(CoinTodayExp { exp: 10 }.remaining_coins(), 4);
        assert_eq!(CoinTodayExp { exp: 45 }.remaining_coins(), 1);
        assert_eq!(CoinTodayExp { exp: 50 }.remaining_coins(), 0);
        assert_eq!(CoinTodayExp { exp: 99 }.remaining_coins(), 0);
        assert_eq!(CoinTodayExp { exp: -5 }.remaining_coins(), 5);
    }

    #[test]
    fn parses_coin_exp_number_object_and_null() {
        let number: ApiEnvelope<CoinTodayExp> =
            serde_json::from_str(r#"{"code":0,"message":"OK","data":0}"#).expect("number");
        assert_eq!(number.data.exp, 0);
        let object: ApiEnvelope<CoinTodayExp> =
            serde_json::from_str(r#"{"code":0,"data":{"exp":30}}"#).expect("object");
        assert_eq!(object.data.exp, 30);
        let null: ApiEnvelope<CoinTodayExp> =
            serde_json::from_str(r#"{"code":0,"data":null}"#).expect("null");
        assert_eq!(null.data.exp, 0);
    }

    #[test]
    fn parses_qr_poll() {
        let ok = r#"{"code":0,"message":"0","data":{"url":"https://passport.bilibili.com/x/passport-login/web/crossDomain?DedeUserID=42&SESSDATA=test-ph&bili_jct=abc","refresh_token":"test-refresh","timestamp":1700000000,"code":0,"message":""}}"#;
        let env: ApiEnvelope<QrPollData> = serde_json::from_str(ok).expect("poll");
        assert_eq!(env.data.code, 0);
        let pairs = parse_login_cookie(&env.data.url);
        let map: std::collections::HashMap<_, _> = pairs.into_iter().collect();
        assert_eq!(map.get("DedeUserID").map(String::as_str), Some("42"));
        assert_eq!(map.get("SESSDATA").map(String::as_str), Some("test-ph"));
        assert_eq!(map.get("bili_jct").map(String::as_str), Some("abc"));

        let waiting = r#"{"code":0,"message":"0","data":{"url":"","refresh_token":"","timestamp":0,"code":86101,"message":"未扫码"}}"#;
        let env: ApiEnvelope<QrPollData> = serde_json::from_str(waiting).expect("poll");
        assert_eq!(env.data.code, 86101);
        assert!(env.data.url.is_empty());
    }

    #[test]
    fn tolerates_missing_fields() {
        let reward: RewardStatus = serde_json::from_str("{}").expect("empty reward");
        assert!(!reward.login);
        assert_eq!(reward.coins, 0);
        let coin: CoinTodayExp = serde_json::from_str("{}").expect("empty coin exp");
        assert_eq!(coin.exp, 0);
        assert_eq!(coin.remaining_coins(), 5);
    }
}

// ---------------------------------------------------------------- 大会员权益

/// `GET /x/vip/privilege/my` 的 `data`
#[derive(Debug, Clone, Default, Deserialize)]
pub struct VipPrivilegeData {
    #[serde(default)]
    pub list: Vec<VipPrivilegeItem>,
    #[serde(default)]
    pub is_vip: bool,
    /// 0 无 / 1 月大会员 / 2 年度及以上
    #[serde(default)]
    pub vip_type: i64,
    #[serde(default)]
    pub vip_is_annual: bool,
    #[serde(default)]
    pub vip_status: i64,
}

/// 一项可领取的权益。
#[derive(Debug, Clone, Default, Deserialize)]
pub struct VipPrivilegeItem {
    /// 1 B币券 / 2 会员购优惠券 / 3 漫画福利券 / 4 会员购包邮券 /
    /// 5 漫画商城优惠券 / 6 装扮体验卡 / 7 课堂优惠券 / 8 游戏礼盒 / 9 每日经验
    #[serde(default, rename = "type")]
    pub kind: i64,
    /// 0 未兑换 / 1 已兑换 / 2 未完成
    #[serde(default)]
    pub state: i64,
    /// 距下一轮兑换剩余天数
    #[serde(default)]
    pub next_receive_days: i64,
}

/// `GET /x/vip/vip_center/sign_in/three_days_sign` 的 `data`。
#[derive(Debug, Clone, Default, Deserialize)]
pub struct VipSignInfoData {
    #[serde(default)]
    pub three_day_sign: VipThreeDaySign,
}

/// 大会员三日签到状态。
#[derive(Debug, Clone, Default, Deserialize)]
pub struct VipThreeDaySign {
    /// 今日是否已签到
    #[serde(default)]
    pub signed: bool,
    #[serde(default)]
    pub count: i64,
    #[serde(default)]
    pub duration: i64,
}

impl VipPrivilegeItem {
    /// 可以领取：未兑换，且不是「需要先完成前置任务」的类型。
    pub fn claimable(&self) -> bool {
        self.state == 0 && self.kind > 0
    }

    /// 权益的中文名，用于日志。
    pub fn label(&self) -> &'static str {
        match self.kind {
            1 => "B币券",
            2 => "会员购优惠券",
            3 => "漫画福利券（漫读券）",
            4 => "会员购包邮券",
            5 => "漫画商城优惠券",
            6 => "装扮体验卡",
            7 => "课堂优惠券",
            8 => "游戏礼盒",
            9 => "每日经验",
            _ => "其他权益",
        }
    }
}

/// 直播钱包（瓜子 / 硬币）。
#[derive(Debug, Clone, Default, Deserialize)]
pub struct LiveWallet {
    #[serde(default)]
    pub gold: i64,
    #[serde(default)]
    pub silver: i64,
    #[serde(default)]
    pub coin: i64,
}

/// `GET /room/v1/Room/get_info?room_id=...` —— 直播间信息（只关心开播状态）。
#[derive(Debug, Clone, Default, Deserialize)]
pub struct LiveRoomInfo {
    /// 0 未开播、1 直播中、2 轮播
    #[serde(default)]
    pub live_status: i64,
}

/// 银瓜子换硬币的结果。
#[derive(Debug, Clone, Default, Deserialize)]
pub struct SilverToCoinResult {
    #[serde(default)]
    pub coin: i64,
    #[serde(default)]
    pub silver: i64,
}
