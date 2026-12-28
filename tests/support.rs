//! 集成测试公共设施：一个**本地** mock B 站服务端（监听 127.0.0.1，随机端口）。
//!
//! 约束（见 AGENTS.md）：
//! * 测试**绝不**访问真实 B 站接口；所有对外请求都被指向 mock。
//! * mock 会记录收到的请求，便于断言“先查后做”“不重复投币”。

use std::sync::{Arc, Mutex};

use axum::extract::State;
use axum::http::header::SET_COOKIE;
use axum::http::{HeaderMap, HeaderValue, Uri};
use axum::response::IntoResponse;
use axum::routing::{get, post};
use axum::{Json, Router};
use bili_routine_rs::bilibili::BiliClient;
use serde_json::{json, Value};

/// 所有会被 [`EnvGuard`] 接管、测试运行期间必须处于已知状态的环境变量。
const MANAGED_ENV: [&str; 6] = [
    "CONFIG_FILE",
    "ENCRYPTION_KEY",
    "WEBUI_TOKEN",
    "BIND_ADDR",
    "PORT",
    "TZ",
];

/// 测试用环境变量作用域：构造时清空并加锁，析构时恢复原值。
///
/// `cargo test` 的每个测试都在独立线程里跑，而环境变量是进程级全局状态，
/// 所以这里既要在作用域内独占（交叉持锁），也要在退出时把原值放回去，
/// 避免污染同一进程里的其它测试。
pub struct EnvGuard {
    saved: Vec<(&'static str, Option<String>)>,
    _lock: std::sync::MutexGuard<'static, ()>,
}

impl EnvGuard {
    /// 清空所有托管变量：进程看到的配置完全来自默认值 / 测试自己写入的文件。
    pub fn clean() -> Self {
        Self::with(|env| {
            for name in MANAGED_ENV {
                env.remove_var(name);
            }
        })
    }

    /// 只设置给定变量，其余托管变量清空。
    pub fn with_vars<K, V, I>(vars: I) -> Self
    where
        I: IntoIterator<Item = (K, V)>,
        K: AsRef<str>,
        V: AsRef<str>,
    {
        Self::with(|env| {
            for name in MANAGED_ENV {
                env.remove_var(name);
            }
            for (key, value) in vars {
                env.set_var(key.as_ref(), value.as_ref());
            }
        })
    }

    fn with(f: impl FnOnce(&mut Self)) -> Self {
        static ENV_LOCK: Mutex<()> = Mutex::new(());
        // 某个测试 panic 不会中毒化后续测试：锁只是用来串行化，不承载数据
        let lock = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let saved = MANAGED_ENV
            .iter()
            .map(|name| (*name, std::env::var(name).ok()))
            .collect();
        let mut guard = Self { saved, _lock: lock };
        f(&mut guard);
        guard
    }

    fn set_var(&mut self, name: &str, value: &str) {
        std::env::set_var(name, value);
    }

    fn remove_var(&mut self, name: &str) {
        std::env::remove_var(name);
    }

    /// 生成一份 `ENCRYPTION_KEY`（64 位十六进制，仅测试用）。
    pub fn test_encryption_key() -> String {
        "ab".repeat(32)
    }
}

/// 测试专用临时目录，**落在项目内**（`<项目>/.tools/tmp/tests`）。
///
/// 规则见 AGENTS.md「测试产物与临时文件」：测试生成的文件只能写在项目目录里，
/// 不得写到系统临时目录。`TempDir` 的 Drop 会把它删掉，所以一次性产物自动清理。
pub fn project_temp_dir(tag: &str) -> tempfile::TempDir {
    let base = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join(".tools")
        .join("tmp")
        .join("tests");
    std::fs::create_dir_all(&base).expect("创建项目内测试临时目录");
    tempfile::Builder::new()
        .prefix(tag)
        .tempdir_in(&base)
        .expect("在项目内创建临时目录")
}

impl Drop for EnvGuard {
    fn drop(&mut self) {
        for (name, value) in &self.saved {
            match value {
                Some(v) => std::env::set_var(name, v),
                None => std::env::remove_var(name),
            }
        }
    }
}

/// mock 服务端的可调状态。
#[derive(Debug, Clone)]
pub struct MockState {
    /// nav 是否返回登录态
    pub logged_in: bool,
    /// 今日投币经验
    pub coin_exp: i64,
    /// 硬币余额
    pub money: f64,
    /// nav 返回的账号等级
    pub nav_level: i64,
    /// reward 返回的今日已获得经验
    pub reward_exp: i64,
    /// 每日任务：观看是否已完成
    pub reward_watch: bool,
    /// 每日任务：分享是否已完成
    pub reward_share: bool,
    /// 收到 coin/add 的次数
    pub coin_add_calls: u32,
    /// 收到的 coin/add 请求 `(aid, multiply)`
    pub coin_adds: Vec<(u64, u8)>,
    /// 收到的 share/add 请求里的 bvid
    pub share_bvids: Vec<String>,
    /// `/x/web-interface/view` 返回的 aid / cid / 视频时长
    pub view_aid: u64,
    pub view_cid: u64,
    pub view_duration: u32,
    /// 收到的 view 请求里的 bvid
    pub view_bvids: Vec<String>,
    /// 收到的心跳请求 `(aid, cid)`
    pub heartbeats: Vec<(u64, u64)>,
    /// 是否让所有视频的 coin/add 都返回 34005（模拟连续命中视频上限）
    pub coin_limit_reached: bool,
    /// 这些视频的 coin/add 返回 34005（该视频已达投币上限）
    pub coin_video_limit_aids: Vec<u64>,
    /// 让 coin/add 返回指定错误码（例如 -403 账号异常）
    pub coin_reject_code: Option<i64>,
    /// 这些视频的 coin/add 返回 86002（兼容旧上游的已投过分支）
    pub coin_already_aids: Vec<u64>,
    /// `/x/web-interface/ranking/v2` 返回的视频 aid 列表
    pub ranking_aids: Vec<u64>,
    /// 粉丝勋章：要返回的列表（`(medal_id, is_lighted)`）
    pub medals: Vec<(u64, i64)>,
    /// 直播间开播状态覆盖：`(room_id, live_status)`；未列出的房间默认 0（未开播）
    pub live_rooms: Vec<(u64, i64)>,
    /// 今日亲密度已满的粉丝勋章 id（mock 返回 `today_feed = day_limit`）
    pub medal_today_full: Vec<u64>,
    /// 收到 wear 请求时记录的 medal_id
    pub wear_calls: Vec<u64>,
    /// 这些 medal_id 的 wear 请求一律返回 -504（服务调用超时）
    pub wear_reject_medals: Vec<u64>,
    /// 这些 medal_id 第一次 wear 返回 -504，之后成功（验证瞬时超时可重试）
    pub wear_fail_once_medals: Vec<u64>,
    /// 每次 wear 请求的 medal_id（含重试与失败，用于断言尝试次数）
    pub wear_attempts: Vec<u64>,
    /// 直播签到状态：0 未签到，1 已签到
    pub live_sign_status: i64,
    /// DoSign 是否已下线（返回 code=1）
    pub live_sign_offline: bool,
    /// 大会员签到：是否返回“已签到”
    pub vip_already_signed: bool,
    /// 漫画签到状态：0 未签到，1 已签到
    pub manga_status: i64,
    /// 是否大会员
    pub vip_is_vip: bool,
    /// 大会员权益列表 `(type, state)`
    pub vip_privileges: Vec<(i64, i64)>,
    /// 无论列表状态如何，领取接口都返回 69801（模拟竞态）
    pub vip_receive_already: bool,
    /// 直播钱包银瓜子余额
    pub silver: i64,
    /// 银瓜子换硬币被调用的次数
    pub silver_convert_calls: u32,
    /// 收到的权益领取 type
    pub privilege_claims: Vec<i64>,
    /// 收到的取关 fid
    pub unfollowed: Vec<u64>,
    /// 收到的弹幕 `(roomid, msg)`
    pub danmaku_sent: Vec<(u64, String)>,
    /// 该房间号发弹幕时返回「禁言」（验证单房间被拒绝只跳过）
    pub danmaku_reject_room: u64,
    /// 点赞接口是否一律返回错误（该接口文档缺失，失败必须按跳过处理）
    pub like_reject: bool,
    /// 收到的充电请求 `(up_mid, bp_num)`
    pub charge_calls: Vec<(u64, u32)>,
    /// 充电返回的 status（4 成功 / -4 B币不足 / -2 低于下限）
    pub charge_status: i64,
    /// nav 对该 Cookie 直接返回未登录（用于模拟「导入时部分 Cookie 已失效」）。
    /// 命中的请求不会被计入 [`MockState::logged_in`] 的默认分支。
    pub nav_relogin_cookies: Vec<String>,
    /// `/x/web-interface/card` 返回的头像地址模板，`{mid}` 会替换成请求的 mid。
    /// 空串表示返回空头像（模拟接口没给头像）。
    pub card_face_template: String,
}

impl Default for MockState {
    fn default() -> Self {
        Self {
            logged_in: true,
            coin_exp: 0,
            money: 10.0,
            nav_level: 4,
            reward_exp: 5,
            reward_watch: false,
            reward_share: false,
            coin_add_calls: 0,
            coin_adds: Vec::new(),
            share_bvids: Vec::new(),
            view_aid: 170_001,
            view_cid: 31_611,
            view_duration: 300,
            view_bvids: Vec::new(),
            heartbeats: Vec::new(),
            coin_limit_reached: false,
            coin_video_limit_aids: Vec::new(),
            coin_reject_code: None,
            coin_already_aids: Vec::new(),
            ranking_aids: vec![2001, 2002, 2003, 2004, 2005],
            medals: Vec::new(),
            live_rooms: Vec::new(),
            medal_today_full: Vec::new(),
            wear_calls: Vec::new(),
            wear_reject_medals: Vec::new(),
            wear_fail_once_medals: Vec::new(),
            wear_attempts: Vec::new(),
            live_sign_status: 1,
            live_sign_offline: false,
            vip_already_signed: false,
            manga_status: 1,
            vip_is_vip: true,
            vip_privileges: Vec::new(),
            vip_receive_already: false,
            silver: 0,
            silver_convert_calls: 0,
            privilege_claims: Vec::new(),
            unfollowed: Vec::new(),
            danmaku_sent: Vec::new(),
            danmaku_reject_room: 0,
            like_reject: false,
            charge_calls: Vec::new(),
            charge_status: 4,
            nav_relogin_cookies: Vec::new(),
            card_face_template: "https://i0.hdslb.com/bfs/face/test-{mid}.jpg".to_string(),
        }
    }
}

/// 一条被 mock 记录的请求。
#[derive(Debug, Clone)]
pub struct RecordedRequest {
    pub method: String,
    pub path: String,
    pub query: String,
    pub headers: HeaderMap,
}

/// 启动后的 mock 句柄。
pub struct MockServer {
    pub base_url: String,
    pub state: Arc<Mutex<MockState>>,
    pub requests: Arc<Mutex<Vec<RecordedRequest>>>,
}

type Shared = (Arc<Mutex<MockState>>, Arc<Mutex<Vec<RecordedRequest>>>);

impl MockServer {
    pub async fn start() -> Self {
        Self::start_with(MockState::default()).await
    }

    pub async fn start_with(initial: MockState) -> Self {
        let state = Arc::new(Mutex::new(initial));
        let requests: Arc<Mutex<Vec<RecordedRequest>>> = Arc::new(Mutex::new(Vec::new()));

        let app = Router::new()
            .route("/x/web-interface/nav", get(nav))
            .route("/x/web-interface/card", get(card))
            .route("/x/member/web/exp/reward", get(reward))
            .route("/x/web-interface/coin/today/exp", get(coin_today_exp))
            .route("/x/web-interface/coin/add", post(coin_add))
            .route("/x/frontend/finger/spi", get(finger_spi))
            .route("/x/web-interface/ranking/v2", get(ranking_v2))
            .route("/x/web-interface/share/add", post(share_add))
            .route("/x/web-interface/view", get(video_view))
            .route("/x/click-interface/web/heartbeat", post(heartbeat))
            .route("/x/passport-login/web/qrcode/generate", get(qr_generate))
            .route("/x/passport-login/web/qrcode/poll", get(qr_poll))
            .route("/xlive/app-ucenter/v1/user/GetMyMedals", get(live_medals))
            .route("/room/v1/Room/get_info", get(live_room_info))
            .route("/xlive/web-room/v1/fansMedal/wear", post(live_wear))
            .route(
                "/xlive/web-ucenter/v1/sign/WebGetSignInfo",
                get(live_sign_info),
            )
            .route("/xlive/web-ucenter/v1/sign/DoSign", get(live_do_sign))
            .route("/x/relation/modify", post(relation_modify))
            .route("/msg/send", post(live_send_danmaku))
            .route(
                "/xlive/app-ucenter/v1/like_info_v3/like/likeReportV3",
                post(live_like_report),
            )
            .route("/x/ugcpay/web/v2/trade/elec/pay/quick", post(charge_up))
            .route("/x/vip/privilege/my", get(vip_privilege_my))
            .route("/x/vip/privilege/receive", post(vip_privilege_receive))
            .route("/xlive/revenue/v1/wallet/getStatus", get(live_wallet))
            .route(
                "/xlive/revenue/v1/wallet/silver2coin",
                post(live_silver2coin),
            )
            .route(
                "/x/vip/vip_center/sign_in/three_days_sign",
                get(vip_sign_info),
            )
            .route("/pgc/activity/score/task/sign2", post(vip_sign))
            .route(
                "/twirp/activity.v1.Activity/GetClockInInfo",
                post(manga_clock_info),
            )
            .route("/twirp/activity.v1.Activity/ClockIn", post(manga_clock_in))
            .with_state((state.clone(), requests.clone()));

        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind mock server");
        let addr = listener.local_addr().expect("local addr");
        tokio::spawn(async move {
            let _ = axum::serve(listener, app).await;
        });

        Self {
            base_url: format!("http://{addr}"),
            state,
            requests,
        }
    }

    pub fn client(&self) -> BiliClient {
        BiliClient::new(self.base_url.clone(), std::time::Duration::from_secs(5))
            .expect("mock client")
            // 直播与漫画接口也指向同一个 mock，测试永远不出网
            .with_live_base_url(self.base_url.clone())
            .with_manga_base_url(self.base_url.clone())
            .with_passport_base_url(self.base_url.clone())
    }

    pub fn paths(&self) -> Vec<String> {
        self.requests
            .lock()
            .expect("requests")
            .iter()
            .map(|r| r.path.clone())
            .collect()
    }

    pub fn count(&self, path: &str) -> usize {
        self.paths().iter().filter(|p| p.as_str() == path).count()
    }

    pub fn set(&self, f: impl FnOnce(&mut MockState)) {
        let mut guard = self.state.lock().expect("state");
        f(&mut guard);
    }

    pub fn snapshot(&self) -> MockState {
        self.state.lock().expect("state").clone()
    }
}

fn record(shared: &Shared, method: &str, uri: &Uri, headers: &HeaderMap) {
    let mut list = shared.1.lock().expect("requests");
    list.push(RecordedRequest {
        method: method.to_string(),
        path: uri.path().to_string(),
        query: uri.query().unwrap_or_default().to_string(),
        headers: headers.clone(),
    });
}

/// 一个固定的测试 Cookie（占位符，不是真实凭据）。
pub fn test_cookie() -> String {
    "SESSDATA=test-sessdata-placeholder; bili_jct=test-jct-placeholder; DedeUserID=10086; buvid3=TESTBUVID3PLACEHOLDER; buvid4=TEST-BUVID4-PLACEHOLDER"
        .to_string()
}

async fn nav(State(shared): State<Shared>, uri: Uri, headers: HeaderMap) -> Json<Value> {
    record(&shared, "GET", &uri, &headers);
    let cookie = headers
        .get("cookie")
        .and_then(|v| v.to_str().ok())
        .unwrap_or_default()
        .to_string();
    let (logged_in, money, forced_relogin, nav_level) = {
        let s = shared.0.lock().expect("state");
        (
            s.logged_in,
            s.money,
            s.nav_relogin_cookies
                .iter()
                .any(|marker| cookie.contains(marker.as_str())),
            s.nav_level,
        )
    };
    if !logged_in || forced_relogin {
        return Json(json!({
            "code": -101,
            "message": "账号未登录",
            "data": {"isLogin": false}
        }));
    }
    // 不同 Cookie 返回不同 mid，方便断言「按 uid 去重 / 导入多账号」
    let mid = if cookie.contains("DedeUserID=10086") {
        10086
    } else {
        cookie
            .split(';')
            .filter_map(|pair| pair.trim().split_once('='))
            .find(|(k, _)| k.eq_ignore_ascii_case("DedeUserID"))
            .and_then(|(_, v)| v.trim().parse::<u64>().ok())
            .unwrap_or(10086)
    };
    Json(json!({
        "code": 0,
        "message": "0",
        "data": {
            "isLogin": true,
            "mid": mid,
            "uname": format!("测试账号{mid}"),
            "face": card_face(&shared, mid),
            "vipStatus": 0,
            "money": money,
            "level_info": {"current_level": nav_level}
        }
    }))
}

fn card_face(shared: &Shared, mid: u64) -> String {
    let template = shared.0.lock().expect("state").card_face_template.clone();
    template.replace("{mid}", &mid.to_string())
}

async fn live_room_info(State(shared): State<Shared>, uri: Uri, headers: HeaderMap) -> Json<Value> {
    record(&shared, "GET", &uri, &headers);
    let room_id = uri
        .query()
        .and_then(|q| q.split('&').find_map(|pair| pair.strip_prefix("room_id=")))
        .and_then(|v| v.trim().parse::<u64>().ok())
        .unwrap_or(0);
    let live_status = shared
        .0
        .lock()
        .expect("state")
        .live_rooms
        .iter()
        .rev()
        .find(|(room, _)| *room == room_id)
        .map(|(_, status)| *status)
        .unwrap_or(0);
    if room_id == 0 {
        return Json(json!({ "code": -400, "message": "参数错误" }));
    }
    Json(json!({
        "code": 0,
        "message": "0",
        "ttl": 1,
        "data": { "room_id": room_id, "live_status": live_status }
    }))
}

async fn card(State(shared): State<Shared>, uri: Uri, headers: HeaderMap) -> Json<Value> {
    record(&shared, "GET", &uri, &headers);
    let mid = uri
        .query()
        .and_then(|q| q.split('&').find_map(|p| p.strip_prefix("mid=")))
        .and_then(|v| v.parse::<u64>().ok())
        .unwrap_or(0);
    Json(json!({
        "code": 0,
        "message": "0",
        "data": {
            "card": {
                // 真实接口里 mid 是字符串，不要按数字 mock，否则解析问题测不出来
                "mid": mid.to_string(),
                "name": format!("测试账号{mid}"),
                "face": card_face(&shared, mid)
            }
        }
    }))
}

async fn reward(State(shared): State<Shared>, uri: Uri, headers: HeaderMap) -> Json<Value> {
    record(&shared, "GET", &uri, &headers);
    let (watch, share, coins, exp) = {
        let s = shared.0.lock().expect("state");
        (s.reward_watch, s.reward_share, s.coin_exp, s.reward_exp)
    };
    Json(json!({
        "code": 0,
        "message": "0",
        "data": {
            "login": true,
            "watch": watch,
            "coins": coins,
            "share": share,
            "exp": exp,
            "h6_exp": 100
        }
    }))
}

async fn coin_today_exp(State(shared): State<Shared>, uri: Uri, headers: HeaderMap) -> Json<Value> {
    record(&shared, "GET", &uri, &headers);
    let exp = shared.0.lock().expect("state").coin_exp;
    Json(json!({ "code": 0, "message": "OK", "ttl": 1, "data": exp }))
}

async fn coin_add(
    State(shared): State<Shared>,
    uri: Uri,
    headers: HeaderMap,
    body: String,
) -> Json<Value> {
    record(&shared, "POST", &uri, &headers);
    let form: std::collections::HashMap<String, String> = body
        .split('&')
        .filter_map(|pair| pair.split_once('='))
        .map(|(k, v)| (percent_decode(k), percent_decode(v)))
        .collect();
    let aid = form
        .get("aid")
        .and_then(|v| v.parse::<u64>().ok())
        .unwrap_or(0);
    let multiply = form
        .get("multiply")
        .and_then(|v| v.parse::<u8>().ok())
        .unwrap_or(0);
    let mut s = shared.0.lock().expect("state");
    if s.coin_limit_reached || s.coin_video_limit_aids.contains(&aid) {
        return Json(json!({ "code": 34005, "message": "超过投币上限", "data": null }));
    }
    if let Some(code) = s.coin_reject_code {
        return Json(json!({
            "code": code,
            "message": if code == -403 { "账号异常,操作失败" } else { "模拟错误" },
            "data": null
        }));
    }
    if !(1..=2).contains(&multiply) {
        return Json(json!({ "code": -400, "message": "投币数量错误", "data": null }));
    }
    if s.coin_already_aids.contains(&aid) {
        return Json(json!({ "code": 86002, "message": "已投过该视频", "data": null }));
    }
    s.coin_add_calls += 1;
    s.coin_adds.push((aid, multiply));
    s.coin_exp = (s.coin_exp + 10 * i64::from(multiply)).min(50);
    Json(json!({ "code": 0, "message": "0", "data": { "like": true } }))
}

async fn finger_spi(State(shared): State<Shared>, uri: Uri, headers: HeaderMap) -> Json<Value> {
    record(&shared, "GET", &uri, &headers);
    Json(json!({
        "code": 0,
        "message": "ok",
        "data": {
            "b_3": "11111111-2222-3333-4444-55555555555541362infoc",
            "b_4": "TEST-BUVID4-PLACEHOLDER"
        }
    }))
}

async fn ranking_v2(State(shared): State<Shared>, uri: Uri, headers: HeaderMap) -> Json<Value> {
    record(&shared, "GET", &uri, &headers);
    let list: Vec<Value> = shared
        .0
        .lock()
        .expect("state")
        .ranking_aids
        .iter()
        .map(|aid| {
            json!({
                "aid": aid,
                "bvid": mock_bvid(*aid),
                "title": format!("视频{aid}")
            })
        })
        .collect();
    Json(json!({ "code": 0, "message": "0", "data": { "list": list } }))
}

/// 按 aid 生成合法格式的 mock BV 号，供排行榜与 view mock 在测试里互相对应。
pub fn mock_bvid(aid: u64) -> String {
    const ALPHABET: &[u8] = b"FcwAPNKTMug3GV5Lj7EJnHpWsx4tb8haYeviqBz6rkCy12mUSDQX9RdoZf";
    let mut out = String::from("BV1");
    let mut n = aid;
    for _ in 0..9 {
        out.push(ALPHABET[(n % ALPHABET.len() as u64) as usize] as char);
        n /= ALPHABET.len() as u64;
    }
    out
}

async fn share_add(
    State(shared): State<Shared>,
    uri: Uri,
    headers: HeaderMap,
    body: String,
) -> Json<Value> {
    record(&shared, "POST", &uri, &headers);
    let form: std::collections::HashMap<String, String> = body
        .split('&')
        .filter_map(|pair| pair.split_once('='))
        .map(|(k, v)| (percent_decode(k), percent_decode(v)))
        .collect();
    if let Some(bvid) = form.get("bvid") {
        shared
            .0
            .lock()
            .expect("state")
            .share_bvids
            .push(bvid.clone());
    }
    Json(json!({ "code": 0, "message": "0", "data": { "share_id": 1 } }))
}

async fn video_view(State(shared): State<Shared>, uri: Uri, headers: HeaderMap) -> Json<Value> {
    record(&shared, "GET", &uri, &headers);
    let bvid = uri
        .query()
        .unwrap_or_default()
        .split('&')
        .filter_map(|pair| pair.split_once('='))
        .find(|(k, _)| *k == "bvid")
        .map(|(_, v)| percent_decode(v))
        .unwrap_or_default();
    let (aid, cid, duration) = {
        let mut s = shared.0.lock().expect("state");
        s.view_bvids.push(bvid.clone());
        // 请求的是排行榜里的视频时，返回该视频自己的 aid/cid；否则按配置的固定视频返回
        if let Some(ranking_aid) = s
            .ranking_aids
            .iter()
            .copied()
            .find(|aid| mock_bvid(*aid) == bvid)
        {
            (ranking_aid, ranking_aid * 10 + 1, s.view_duration)
        } else {
            (s.view_aid, s.view_cid, s.view_duration)
        }
    };
    Json(json!({
        "code": 0,
        "message": "0",
        "data": { "aid": aid, "cid": cid, "duration": duration }
    }))
}

async fn heartbeat(
    State(shared): State<Shared>,
    uri: Uri,
    headers: HeaderMap,
    body: String,
) -> Json<Value> {
    record(&shared, "POST", &uri, &headers);
    let form: std::collections::HashMap<String, String> = body
        .split('&')
        .filter_map(|pair| pair.split_once('='))
        .map(|(k, v)| (percent_decode(k), percent_decode(v)))
        .collect();
    let aid = form.get("aid").and_then(|v| v.parse().ok()).unwrap_or(0);
    let cid = form.get("cid").and_then(|v| v.parse().ok()).unwrap_or(0);
    shared.0.lock().expect("state").heartbeats.push((aid, cid));
    Json(json!({ "code": 0, "message": "0", "data": {} }))
}

async fn qr_generate(State(shared): State<Shared>, uri: Uri, headers: HeaderMap) -> Json<Value> {
    record(&shared, "GET", &uri, &headers);
    Json(json!({
        "code": 0,
        "message": "0",
        "data": {
            "url": "https://passport.bilibili.com/h5-app/passport/login/scan?qrcode_key=testqrcodekeyplaceholdervalue0",
            "qrcode_key": "testqrcodekeyplaceholdervalue0"
        }
    }))
}

async fn qr_poll(State(shared): State<Shared>, uri: Uri, headers: HeaderMap) -> impl IntoResponse {
    record(&shared, "GET", &uri, &headers);
    // 模拟上游现状：`bili_jct` 只在 Set-Cookie 响应头里，`data.url` 中缺失。
    let resp_headers = [(
        SET_COOKIE,
        HeaderValue::from_static("bili_jct=test-jct-placeholder; Path=/; Domain=bilibili.com"),
    )];
    let body = Json(json!({
        "code": 0,
        "message": "0",
        "data": {
            "url": "https://passport.bilibili.com/x/passport-login/web/crossDomain?DedeUserID=10086&SESSDATA=test-sessdata-placeholder&Buvid3=TESTBUVID3PLACEHOLDER",
            "refresh_token": "test-refresh-token-placeholder",
            "timestamp": 1700000000,
            "code": 0,
            "message": ""
        }
    }));
    (resp_headers, body)
}

async fn live_medals(State(shared): State<Shared>, uri: Uri, headers: HeaderMap) -> Json<Value> {
    record(&shared, "GET", &uri, &headers);
    let (medals, full) = {
        let s = shared.0.lock().expect("state");
        (s.medals.clone(), s.medal_today_full.clone())
    };
    let items: Vec<Value> = medals
        .iter()
        .enumerate()
        .map(|(idx, (id, lit))| {
            json!({
                "medal_id": id,
                "medal_name": format!("测试牌子{id}"),
                "is_lighted": lit,
                "level": 5 + idx as i64,
                "intimacy": 100,
                "next_intimacy": 200,
                "today_feed": if full.contains(id) { 1500 } else { 0 },
                "day_limit": 1500,
                "roomid": 1000 + id,
                "target_id": 9000 + id,
                "target_name": format!("主播{id}"),
                "uname": format!("主播{id}")
            })
        })
        .collect();
    Json(json!({
        "code": 0,
        "message": "0",
        "ttl": 1,
        "data": {
            "count": items.len(),
            "items": items,
            "page_info": { "total_page": 1, "cur_page": 1 }
        }
    }))
}

async fn live_wear(
    State(shared): State<Shared>,
    uri: Uri,
    headers: HeaderMap,
    body: String,
) -> Json<Value> {
    record(&shared, "POST", &uri, &headers);
    let form: std::collections::HashMap<String, String> = body
        .split('&')
        .filter_map(|pair| pair.split_once('='))
        .map(|(k, v)| (percent_decode(k), percent_decode(v)))
        .collect();
    let medal_id = form
        .get("medal_id")
        .and_then(|v| v.parse::<u64>().ok())
        .unwrap_or(0);
    // csrf 必须来自 Cookie 里的 bili_jct
    let csrf_ok = form
        .get("csrf")
        .map(|v| v == "test-jct-placeholder")
        .unwrap_or(false);
    let mut s = shared.0.lock().expect("state");
    if !csrf_ok {
        return Json(json!({ "code": -111, "message": "csrf 校验失败", "ttl": 1, "data": null }));
    }
    s.wear_calls.push(medal_id);
    s.wear_attempts.push(medal_id);
    // 持续超时：模拟上游该勋章一直返回 -504
    if s.wear_reject_medals.contains(&medal_id) {
        return Json(json!({ "code": -504, "message": "服务调用超时", "ttl": 1, "data": null }));
    }
    // 首次超时：模拟上游瞬时 -504，第二次请求恢复
    if s.wear_fail_once_medals.contains(&medal_id)
        && s.wear_attempts.iter().filter(|id| **id == medal_id).count() == 1
    {
        return Json(json!({ "code": -504, "message": "服务调用超时", "ttl": 1, "data": null }));
    }
    Json(json!({ "code": 0, "message": "佩戴成功", "ttl": 1, "data": {} }))
}

/// 极简的 `application/x-www-form-urlencoded` 解码（只处理 `+` 与 `%XX`）。
fn percent_decode(raw: &str) -> String {
    let bytes = raw.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'+' => {
                out.push(b' ');
                i += 1;
            }
            b'%' if i + 2 < bytes.len() => {
                let hex = std::str::from_utf8(&bytes[i + 1..i + 3]).unwrap_or("");
                match u8::from_str_radix(hex, 16) {
                    Ok(byte) => {
                        out.push(byte);
                        i += 3;
                    }
                    Err(_) => {
                        out.push(bytes[i]);
                        i += 1;
                    }
                }
            }
            byte => {
                out.push(byte);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

async fn live_sign_info(State(shared): State<Shared>, uri: Uri, headers: HeaderMap) -> Json<Value> {
    record(&shared, "GET", &uri, &headers);
    let status = shared.0.lock().expect("state").live_sign_status;
    Json(json!({
        "code": 0,
        "message": "0",
        "ttl": 1,
        "data": {
            "text": "3000点用户经验",
            "specialText": "",
            "status": status,
            "allDays": 30,
            "curMonth": 11,
            "curYear": 2026,
            "curDay": 30,
            "hadSignDays": 3,
            "newTask": 0,
            "signDaysList": [1, 2, 3],
            "signBonusDaysList": []
        }
    }))
}

async fn live_do_sign(State(shared): State<Shared>, uri: Uri, headers: HeaderMap) -> Json<Value> {
    record(&shared, "GET", &uri, &headers);
    let offline = shared.0.lock().expect("state").live_sign_offline;
    if offline {
        return Json(json!({
            "code": 1,
            "message": "签到活动已下线，无法使用。",
            "ttl": 1,
            "data": null
        }));
    }
    let mut s = shared.0.lock().expect("state");
    s.live_sign_status = 1;
    Json(json!({ "code": 0, "message": "3000点用户经验", "ttl": 1, "data": {} }))
}

fn big_referer_matches(headers: &HeaderMap, expected: &str) -> bool {
    headers
        .get("referer")
        .and_then(|value| value.to_str().ok())
        .map(|value| value == expected)
        .unwrap_or(false)
}

fn manga_headers_ok(headers: &HeaderMap) -> bool {
    headers
        .get("origin")
        .and_then(|value| value.to_str().ok())
        .map(|value| value == "https://manga.bilibili.com")
        .unwrap_or(false)
        && big_referer_matches(headers, "https://manga.bilibili.com/")
}

fn query_has(uri: &Uri, expected: &str) -> bool {
    uri.query()
        .unwrap_or_default()
        .split('&')
        .any(|pair| pair == expected)
}

async fn vip_sign_info(State(shared): State<Shared>, uri: Uri, headers: HeaderMap) -> Json<Value> {
    record(&shared, "GET", &uri, &headers);
    let query_ok = query_has(&uri, "csrf=test-jct-placeholder")
        && query_has(&uri, "mobi_app=android")
        && query_has(&uri, "platform=android");
    if !query_ok || !big_referer_matches(&headers, "https://big.bilibili.com/mobile/bigPoint/task")
    {
        return Json(json!({ "code": -400, "message": "参数或来源错误" }));
    }
    let already = shared.0.lock().expect("state").vip_already_signed;
    Json(json!({
        "code": 0,
        "message": "OK",
        "ttl": 1,
        "data": {
            "big_point": { "point": 0, "expire_point": 0, "expire_time": 0, "expire_days": 0 },
            "three_day_sign": { "signed": already, "count": 1, "duration": 3 }
        }
    }))
}

async fn vip_sign(
    State(shared): State<Shared>,
    uri: Uri,
    headers: HeaderMap,
    body: String,
) -> Json<Value> {
    record(&shared, "POST", &uri, &headers);
    let query_ok = query_has(&uri, "csrf=test-jct-placeholder")
        && query_has(&uri, "mobi_app=android")
        && query_has(&uri, "platform=android");
    let body_ok = serde_json::from_str::<Value>(&body)
        .map(|value| {
            value.get("device").and_then(|v| v.as_str()) == Some("phone")
                && value.get("t").and_then(|v| v.as_i64()).is_some()
                && value.get("ts").and_then(|v| v.as_i64()).is_some()
        })
        .unwrap_or(false);
    if !query_ok
        || !body_ok
        || !big_referer_matches(&headers, "https://big.bilibili.com/mobile/index")
    {
        return Json(json!({ "code": -400, "message": "参数错误" }));
    }
    let already = shared.0.lock().expect("state").vip_already_signed;
    if already {
        return Json(json!({ "code": -1014, "message": "今日已签到" }));
    }
    Json(json!({ "code": 0, "message": "success" }))
}

async fn manga_clock_info(
    State(shared): State<Shared>,
    uri: Uri,
    headers: HeaderMap,
) -> (axum::http::StatusCode, Json<Value>) {
    record(&shared, "POST", &uri, &headers);
    if !manga_headers_ok(&headers) {
        return (
            axum::http::StatusCode::BAD_REQUEST,
            Json(json!({ "code": "invalid_argument", "msg": "origin or referer rejected" })),
        );
    }
    let status = shared.0.lock().expect("state").manga_status;
    let body = Json(json!({
        "code": 0,
        "msg": "",
        "data": {
            "day_count": 58,
            "status": status,
            "points": [10, 20, 20],
            "point_infos": [
                { "point": 10, "origin_point": 10, "is_activity": false, "title": "10积分" }
            ]
        }
    }));
    (axum::http::StatusCode::OK, body)
}

async fn manga_clock_in(
    State(shared): State<Shared>,
    uri: Uri,
    headers: HeaderMap,
) -> (axum::http::StatusCode, Json<Value>) {
    record(&shared, "POST", &uri, &headers);
    if !manga_headers_ok(&headers) || !query_has(&uri, "platform=android") {
        return (
            axum::http::StatusCode::BAD_REQUEST,
            Json(json!({ "code": "invalid_argument", "msg": "参数错误" })),
        );
    }
    let mut s = shared.0.lock().expect("state");
    if s.manga_status == 1 {
        // 已签到时上游返回字符串 code，正好覆盖解析分支
        return (
            axum::http::StatusCode::BAD_REQUEST,
            Json(json!({
                "code": "invalid_argument",
                "msg": "clockin clockin is duplicate",
                "meta": { "argument": "clockin" }
            })),
        );
    }
    s.manga_status = 1;
    (
        axum::http::StatusCode::OK,
        Json(json!({ "code": 0, "msg": "", "data": {} })),
    )
}

async fn vip_privilege_my(
    State(shared): State<Shared>,
    uri: Uri,
    headers: HeaderMap,
) -> Json<Value> {
    record(&shared, "GET", &uri, &headers);
    let (is_vip, list) = {
        let s = shared.0.lock().expect("state");
        (s.vip_is_vip, s.vip_privileges.clone())
    };
    let items: Vec<Value> = list
        .iter()
        .map(|(kind, state)| {
            json!({
                "type": kind,
                "state": state,
                "expire_time": 0,
                "vip_type": 2,
                "next_receive_days": if *state == 0 { 12 } else { 0 },
                "period_end_unix": 0,
                "is_count": true
            })
        })
        .collect();
    Json(json!({
        "code": 0,
        "message": "0",
        "ttl": 1,
        "data": {
            "list": items,
            "is_vip": is_vip,
            "vip_type": if is_vip { 2 } else { 0 },
            "vip_is_annual": is_vip,
            "vip_status": if is_vip { 1 } else { 0 }
        }
    }))
}

async fn vip_privilege_receive(
    State(shared): State<Shared>,
    uri: Uri,
    headers: HeaderMap,
    body: String,
) -> Json<Value> {
    record(&shared, "POST", &uri, &headers);
    let form: std::collections::HashMap<String, String> = body
        .split('&')
        .filter_map(|pair| pair.split_once('='))
        .map(|(k, v)| (percent_decode(k), percent_decode(v)))
        .collect();
    // csrf 必须来自 Cookie 里的 bili_jct
    if form.get("csrf").map(|v| v.as_str()) != Some("test-jct-placeholder") {
        return Json(json!({ "code": -111, "message": "csrf 校验失败", "ttl": 1 }));
    }
    let kind: i64 = form.get("type").and_then(|v| v.parse().ok()).unwrap_or(-1);
    let mut s = shared.0.lock().expect("state");
    s.privilege_claims.push(kind);
    if s.vip_receive_already {
        return Json(json!({ "code": 69801, "message": "你已领取过该权益", "ttl": 1 }));
    }
    // 把列表中对应项标记为已兑换，重复领取会返回 69801
    let mut already = false;
    for (k, state) in s.vip_privileges.iter_mut() {
        if *k == kind {
            if *state == 1 {
                already = true;
            } else {
                *state = 1;
            }
        }
    }
    if already {
        return Json(json!({ "code": 69801, "message": "你已领取过该权益", "ttl": 1 }));
    }
    Json(json!({ "code": 0, "message": "0", "ttl": 1 }))
}

async fn live_wallet(State(shared): State<Shared>, uri: Uri, headers: HeaderMap) -> Json<Value> {
    record(&shared, "GET", &uri, &headers);
    let silver = shared.0.lock().expect("state").silver;
    Json(json!({
        "code": 0,
        "message": "0",
        "ttl": 1,
        "data": { "gold": 0, "silver": silver, "coin": 5 }
    }))
}

async fn live_silver2coin(
    State(shared): State<Shared>,
    uri: Uri,
    headers: HeaderMap,
    body: String,
) -> Json<Value> {
    record(&shared, "POST", &uri, &headers);
    let form: std::collections::HashMap<String, String> = body
        .split('&')
        .filter_map(|pair| pair.split_once('='))
        .map(|(k, v)| (percent_decode(k), percent_decode(v)))
        .collect();
    if form.get("csrf").map(|v| v.as_str()) != Some("test-jct-placeholder") {
        return Json(json!({ "code": -111, "message": "csrf 校验失败", "ttl": 1 }));
    }
    if !form.contains_key("visit_id") {
        return Json(json!({ "code": -400, "message": "缺少 visit_id", "ttl": 1 }));
    }
    let mut s = shared.0.lock().expect("state");
    s.silver_convert_calls += 1;
    s.silver -= 700;
    Json(json!({
        "code": 0,
        "message": "0",
        "ttl": 1,
        "data": { "coin": 6, "silver": s.silver }
    }))
}

async fn relation_modify(
    State(shared): State<Shared>,
    uri: Uri,
    headers: HeaderMap,
    body: String,
) -> Json<Value> {
    record(&shared, "POST", &uri, &headers);
    let form: std::collections::HashMap<String, String> = body
        .split('&')
        .filter_map(|pair| pair.split_once('='))
        .map(|(k, v)| (percent_decode(k), percent_decode(v)))
        .collect();
    if form.get("csrf").map(|v| v.as_str()) != Some("test-jct-placeholder") {
        return Json(json!({ "code": -111, "message": "csrf 校验失败", "ttl": 1 }));
    }
    // 只接受取关（act=2），其他操作直接报错，防止误测成关注
    if form.get("act").map(|v| v.as_str()) != Some("2") {
        return Json(json!({ "code": -400, "message": "测试仅支持 act=2", "ttl": 1 }));
    }
    let fid: u64 = form.get("fid").and_then(|v| v.parse().ok()).unwrap_or(0);
    let mut s = shared.0.lock().expect("state");
    s.unfollowed.push(fid);
    Json(json!({ "code": 0, "message": "0", "ttl": 1 }))
}

async fn live_send_danmaku(
    State(shared): State<Shared>,
    uri: Uri,
    headers: HeaderMap,
    body: String,
) -> Json<Value> {
    record(&shared, "POST", &uri, &headers);
    let form: std::collections::HashMap<String, String> = body
        .split('&')
        .filter_map(|pair| pair.split_once('='))
        .map(|(k, v)| (percent_decode(k), percent_decode(v)))
        .collect();
    if form.get("csrf").map(|v| v.as_str()) != Some("test-jct-placeholder") {
        return Json(json!({ "code": -111, "message": "csrf failed", "ttl": 1 }));
    }
    let room = form
        .get("roomid")
        .and_then(|v| v.parse::<u64>().ok())
        .unwrap_or(0);
    let msg = form.get("msg").cloned().unwrap_or_default();
    let mut s = shared.0.lock().expect("state");
    if s.danmaku_reject_room != 0 && s.danmaku_reject_room == room {
        return Json(json!({ "code": 10031, "message": "你被禁言了", "ttl": 1 }));
    }
    s.danmaku_sent.push((room, msg));
    Json(json!({ "code": 0, "message": "", "msg": "", "data": { "mode_info": {}, "dm_v2": null } }))
}

async fn live_like_report(
    State(shared): State<Shared>,
    uri: Uri,
    headers: HeaderMap,
    body: String,
) -> Json<Value> {
    record(&shared, "POST", &uri, &headers);
    let form: std::collections::HashMap<String, String> = body
        .split('&')
        .filter_map(|pair| pair.split_once('='))
        .map(|(k, v)| (percent_decode(k), percent_decode(v)))
        .collect();
    if form.get("csrf").map(|v| v.as_str()) != Some("test-jct-placeholder") {
        return Json(json!({ "code": -111, "message": "csrf failed", "ttl": 1 }));
    }
    if shared.0.lock().expect("state").like_reject {
        // 真实网页端裸请求就是 -352 风控校验
        return Json(json!({ "code": -352, "message": "风控校验失败", "ttl": 1 }));
    }
    Json(json!({ "code": 0, "message": "0", "ttl": 1, "data": {} }))
}

async fn charge_up(
    State(shared): State<Shared>,
    uri: Uri,
    headers: HeaderMap,
    body: String,
) -> Json<Value> {
    record(&shared, "POST", &uri, &headers);
    let form: std::collections::HashMap<String, String> = body
        .split('&')
        .filter_map(|pair| pair.split_once('='))
        .map(|(k, v)| (percent_decode(k), percent_decode(v)))
        .collect();
    if form.get("csrf").map(|v| v.as_str()) != Some("test-jct-placeholder") {
        return Json(json!({ "code": -111, "message": "csrf failed", "ttl": 1 }));
    }
    let up_mid = form
        .get("up_mid")
        .and_then(|v| v.parse::<u64>().ok())
        .unwrap_or(0);
    let bp_num = form
        .get("bp_num")
        .and_then(|v| v.parse::<u32>().ok())
        .unwrap_or(0);
    let mut s = shared.0.lock().expect("state");
    s.charge_calls.push((up_mid, bp_num));
    let status = s.charge_status;
    let msg = if status == 4 { "" } else { "B 币余额不足" };
    Json(json!({
        "code": 0,
        "message": "0",
        "ttl": 1,
        "data": {
            "mid": 1,
            "up_mid": if status == 4 { up_mid } else { 0 },
            "order_no": "TESTORDER",
            "bp_num": if status == 4 { bp_num.to_string() } else { "0".into() },
            "exp": if status == 4 { 1 } else { 0 },
            "status": status,
            "msg": msg
        }
    }))
}
