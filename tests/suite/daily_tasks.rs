//! 姣忔棩浠诲姟娴佺▼鐨勯泦鎴愭祴璇曪細鍏ㄩ儴鎵撳埌鏈湴 mock锛屼笉璁块棶鐪熷疄 B 绔欍€?
use std::sync::atomic::AtomicBool;
use std::sync::Arc;
use std::time::Duration;

use bili_routine_rs::config::TaskSwitches;
use bili_routine_rs::crypto::CryptoKey;
use bili_routine_rs::scheduler::EventBus;
use bili_routine_rs::store::{account, logs, LogLevel, RunTrigger, Store};
use bili_routine_rs::tasks::{RunConfig, RunScope, StepOutcome, TaskRunner};
use bili_routine_rs_tests::support::*;

fn run_config() -> RunConfig {
    RunConfig {
        // 测试里把延迟压到 0，否则一次运行要几十秒
        delay_min_ms: 0,
        delay_max_ms: 0,
        timezone: "Asia/Shanghai".to_string(),
        watch_duration_secs: 30,
        watch_step_secs: 15,
        watch_max_steps: 2,
        share_aid: 2,
        coin_max_count: 5,
        unfollow_uids: String::new(),
        danmaku_enabled: false,
        danmaku_only_when_offline: true,
        danmaku_text: String::new(),
        danmaku_count: 1,
        live_like_enabled: false,
        live_like_count: 30,
        medal_whitelist_uids: String::new(),
        medal_blacklist_uids: String::new(),
        medal_skip_level: 0,
        room_interval_ms: 0,
        retry_enabled: true,
        retry_interval_mins: 20,
        retry_until: "23:30".to_string(),
        charge_up_mid: 0,
        charge_bp_num: 5,
        tasks: TaskSwitches {
            login_check: true,
            watch: true,
            share: true,
            coin: true,
            live_medal: true,
            vip_sign: true,
            manga_sign: true,
            vip_privilege: true,
            silver2coin: true,
            unfollow: false,
            charge: false,
        },
    }
}

struct Harness {
    store: Arc<Store>,
    runner: TaskRunner,
    account_id: i64,
    crypto: Arc<CryptoKey>,
    _dir: tempfile::TempDir,
}

async fn harness(mock: &MockServer) -> Harness {
    let dir = project_temp_dir("t");
    let store = Arc::new(Store::open(dir.path().join("bili.db")).expect("store"));
    let crypto = Arc::new(CryptoKey::from_bytes(&[5u8; 32]).expect("key"));
    let jar = bili_routine_rs::bilibili::CookieJar::parse_cookie_header(&test_cookie());
    let account =
        account::insert_with_cookie(&store, &crypto, "娴嬭瘯璐﹀彿", &jar, None).expect("insert");
    let runner = TaskRunner::new(
        store.clone(),
        mock.client(),
        crypto.clone(),
        EventBus::default(),
        1,
    );
    Harness {
        store,
        runner,
        account_id: account.id,
        crypto: crypto.clone(),
        _dir: dir,
    }
}

fn outcome_of(summary: &bili_routine_rs::tasks::RunSummary, task: &str) -> Option<StepOutcome> {
    summary.outcome(task)
}

#[tokio::test]
async fn full_run_sends_heartbeats_shares_and_coins() {
    let mock = MockServer::start().await;
    let h = harness(&mock).await;
    let cancelled = AtomicBool::new(false);

    let summary = h
        .runner
        .run_account(h.account_id, &run_config(), RunTrigger::Manual, &cancelled)
        .await
        .expect("run");

    assert_eq!(summary.status.as_str(), "success");
    assert_eq!(
        outcome_of(&summary, "login_check"),
        Some(StepOutcome::Success)
    );
    assert_eq!(outcome_of(&summary, "watch"), Some(StepOutcome::Success));
    assert_eq!(outcome_of(&summary, "share"), Some(StepOutcome::Success));
    assert_eq!(outcome_of(&summary, "coin"), Some(StepOutcome::Success));

    // 鍏堟煡鍚庡仛锛氱姸鎬佹煡璇㈠繀椤诲彂鐢熷湪鍔ㄤ綔涔嬪墠
    let paths = mock.paths();
    let pos = |p: &str| paths.iter().position(|x| x == p).expect("path missing");
    assert!(pos("/x/web-interface/nav") < pos("/x/click-interface/web/heartbeat"));
    assert!(pos("/x/member/web/exp/reward") < pos("/x/web-interface/share/add"));
    assert!(pos("/x/web-interface/coin/today/exp") < pos("/x/web-interface/coin/add"));

    assert_eq!(mock.count("/x/click-interface/web/heartbeat"), 2);
    assert_eq!(mock.count("/x/web-interface/share/add"), 1);
    assert_eq!(
        mock.count("/x/web-interface/coin/add"),
        3,
        "5 枚需要 2+2+1 三次请求"
    );
    let coin_adds = mock.snapshot().coin_adds;
    assert_eq!(coin_adds.len(), 3);
    assert_eq!(coin_adds.iter().map(|(_, m)| *m).sum::<u8>(), 5);
    assert!(coin_adds.iter().all(|(_, m)| *m <= 2), "单视频最多 2 枚");
    let mut aids: Vec<u64> = coin_adds.iter().map(|(aid, _)| *aid).collect();
    aids.sort_unstable();
    aids.dedup();
    assert_eq!(aids.len(), 3, "每个批次应使用不同视频");

    // 璇锋眰閮藉甫浜?Cookie锛屼笖 CSRF 鍙傛暟鏉ヨ嚜 bili_jct
    let coin_req = mock
        .requests
        .lock()
        .expect("requests")
        .iter()
        .find(|r| r.path == "/x/web-interface/coin/add")
        .cloned()
        .expect("coin request");
    let cookie = coin_req
        .headers
        .get("cookie")
        .and_then(|v| v.to_str().ok())
        .unwrap_or_default()
        .to_string();
    assert!(cookie.contains("bili_jct=test-jct-placeholder"));
    assert_eq!(coin_req.method, "POST");

    // 库里留下了任务日志与账号状态
    let recent = logs::recent(&h.store, 50).expect("logs");
    assert!(recent
        .iter()
        .any(|l| l.task_type == "watch" && l.status == "success"));
    assert!(recent
        .iter()
        .any(|l| l.task_type == "coin" && l.status == "success"));
    let stored = account::get(&h.store, h.account_id)
        .expect("get")
        .expect("account");
    assert!(stored.last_run_at.is_some());
}

#[tokio::test]
async fn coins_are_skipped_when_daily_exp_full() {
    let mock = MockServer::start_with(MockState {
        coin_exp: 50,
        reward_watch: true,
        reward_share: true,
        ..MockState::default()
    })
    .await;
    let h = harness(&mock).await;
    let cancelled = AtomicBool::new(false);

    let summary = h
        .runner
        .run_account(
            h.account_id,
            &run_config(),
            RunTrigger::Schedule,
            &cancelled,
        )
        .await
        .expect("run");

    assert_eq!(outcome_of(&summary, "coin"), Some(StepOutcome::Skipped));
    assert_eq!(outcome_of(&summary, "watch"), Some(StepOutcome::Skipped));
    assert_eq!(outcome_of(&summary, "share"), Some(StepOutcome::Skipped));
    // 宸插畬鎴愮殑浠诲姟涓嶅簲浜х敓浠讳綍鍔ㄤ綔璇锋眰
    assert_eq!(mock.count("/x/web-interface/coin/add"), 0);
    assert_eq!(mock.count("/x/click-interface/web/heartbeat"), 0);
    assert_eq!(mock.count("/x/web-interface/share/add"), 0);
    assert_eq!(mock.snapshot().coin_add_calls, 0);
}

#[tokio::test]
async fn coin_amount_is_limited_by_balance_and_can_spend_to_zero() {
    // 今日已得 30 经验（还差 2 枚），余额正好 2 枚：全部投出，允许余额变 0
    let mock = MockServer::start_with(MockState {
        coin_exp: 30,
        money: 2.0,
        reward_watch: true,
        reward_share: true,
        ..MockState::default()
    })
    .await;
    let h = harness(&mock).await;
    let cancelled = AtomicBool::new(false);

    let summary = h
        .runner
        .run_account(h.account_id, &run_config(), RunTrigger::Manual, &cancelled)
        .await
        .expect("run");

    assert_eq!(outcome_of(&summary, "coin"), Some(StepOutcome::Success));
    let coin_calls = mock.count("/x/web-interface/coin/add");
    assert_eq!(coin_calls, 1);
    let adds = mock.snapshot().coin_adds;
    assert_eq!(adds.len(), 1);
    assert_eq!(adds[0].1, 2, "余额 2 枚时应投 2 枚");
    let text = logs::recent(&h.store, 50)
        .expect("logs")
        .into_iter()
        .map(|l| l.message)
        .collect::<Vec<_>>()
        .join("\n");
    assert!(text.contains("计划投"), "实际日志：{text}");
    assert!(text.contains("共投 2 枚"), "实际日志：{text}");
}

#[tokio::test]
async fn legacy_fake_buvid_is_refreshed_and_persisted() {
    let mock = MockServer::start_with(MockState {
        coin_exp: 50,
        reward_watch: true,
        reward_share: true,
        ..MockState::default()
    })
    .await;
    let h = harness(&mock).await;
    let cancelled = AtomicBool::new(false);
    // 旧版本会随机拼一个 37 位十六进制 + infoc 的 buvid3，真实 B 站会判成账号异常
    let legacy = "SESSDATA=test-sessdata-placeholder; bili_jct=test-jct-placeholder; DedeUserID=10086; buvid3=0123456789ABCDEF0123456789ABCDEF01234infoc";
    account::update(
        &h.store,
        h.account_id,
        account::AccountPatch {
            cookie: Some(legacy.to_string()),
            ..Default::default()
        },
        &h.crypto,
    )
    .expect("update legacy cookie");

    let first = h
        .runner
        .run_account(h.account_id, &run_config(), RunTrigger::Manual, &cancelled)
        .await
        .expect("first run");
    assert!(!first.live_medal_pending);
    assert_eq!(mock.count("/x/frontend/finger/spi"), 1);

    // 刷新结果需要加密写回：第二次运行不再请求 finger/spi
    let second = h
        .runner
        .run_account(h.account_id, &run_config(), RunTrigger::Manual, &cancelled)
        .await
        .expect("second run");
    assert_eq!(second.status.as_str(), "success");
    assert_eq!(mock.count("/x/frontend/finger/spi"), 1);

    let text = logs::recent(&h.store, 200)
        .expect("logs")
        .into_iter()
        .map(|l| l.message)
        .collect::<Vec<_>>()
        .join("\n");
    assert!(!text.contains("0123456789ABCDEF0123456789ABCDEF01234infoc"));
    assert!(!text.contains("11111111-2222-3333-4444-55555555555541362infoc"));
}

#[tokio::test]
async fn coin_403_is_reported_as_account_error_not_relogin() {
    let mock = MockServer::start_with(MockState {
        coin_reject_code: Some(-403),
        reward_watch: true,
        reward_share: true,
        ..MockState::default()
    })
    .await;
    let h = harness(&mock).await;
    let cancelled = AtomicBool::new(false);

    let summary = h
        .runner
        .run_account(h.account_id, &run_config(), RunTrigger::Manual, &cancelled)
        .await
        .expect("run");

    assert_eq!(outcome_of(&summary, "coin"), Some(StepOutcome::Failed));
    assert_eq!(summary.status.as_str(), "partial");
    assert_eq!(mock.count("/x/web-interface/coin/add"), 1);
    let text = logs::recent(&h.store, 200)
        .expect("logs")
        .into_iter()
        .map(|l| l.message)
        .collect::<Vec<_>>()
        .join("\n");
    assert!(text.contains("-403 账号异常,操作失败"), "实际日志：{text}");
    assert!(!text.contains("账号需要重新登录"), "实际日志：{text}");
}

#[tokio::test]
async fn coin_skips_already_coined_video_and_tries_next() {
    let mock = MockServer::start_with(MockState {
        coin_exp: 30,
        ranking_aids: vec![3001, 3002, 3003, 3004],
        coin_already_aids: vec![3001, 3002, 3003],
        reward_watch: true,
        reward_share: true,
        ..MockState::default()
    })
    .await;
    let h = harness(&mock).await;
    let cancelled = AtomicBool::new(false);

    let summary = h
        .runner
        .run_account(h.account_id, &run_config(), RunTrigger::Manual, &cancelled)
        .await
        .expect("run");

    assert_eq!(outcome_of(&summary, "coin"), Some(StepOutcome::Success));
    assert_eq!(mock.snapshot().coin_adds, vec![(3004u64, 2u8)]);
    assert!(mock.count("/x/web-interface/coin/add") >= 1);
}

#[tokio::test]
async fn coin_34005_on_one_video_skips_to_next() {
    let mock = MockServer::start_with(MockState {
        coin_exp: 30,
        ranking_aids: vec![3001, 3002, 3003, 3004],
        coin_video_limit_aids: vec![3001, 3002, 3003],
        reward_watch: true,
        reward_share: true,
        ..MockState::default()
    })
    .await;
    let h = harness(&mock).await;
    let cancelled = AtomicBool::new(false);

    let summary = h
        .runner
        .run_account(h.account_id, &run_config(), RunTrigger::Manual, &cancelled)
        .await
        .expect("run");

    assert_eq!(outcome_of(&summary, "coin"), Some(StepOutcome::Success));
    assert_eq!(mock.snapshot().coin_adds, vec![(3004u64, 2u8)]);
    assert!(mock.count("/x/web-interface/coin/add") >= 1);
    let text = logs::recent(&h.store, 200)
        .expect("logs")
        .into_iter()
        .map(|l| l.message)
        .collect::<Vec<_>>()
        .join("\n");
    assert!(text.contains("已达投币上限，换下一个"), "实际日志：{text}");
}

#[tokio::test]
async fn coin_all_videos_34005_returns_upstream_error() {
    let mock = MockServer::start_with(MockState {
        coin_limit_reached: true,
        reward_watch: true,
        reward_share: true,
        ..MockState::default()
    })
    .await;
    let h = harness(&mock).await;
    let cancelled = AtomicBool::new(false);

    let summary = h
        .runner
        .run_account(h.account_id, &run_config(), RunTrigger::Manual, &cancelled)
        .await
        .expect("run");

    assert_eq!(outcome_of(&summary, "coin"), Some(StepOutcome::Failed));
    assert_eq!(summary.status.as_str(), "partial");
    assert_eq!(mock.count("/x/web-interface/coin/add"), 5);
    let text = logs::recent(&h.store, 200)
        .expect("logs")
        .into_iter()
        .map(|l| l.message)
        .collect::<Vec<_>>()
        .join("\n");
    assert!(
        text.contains("没有找到可投币的新视频：已投 0/5 枚"),
        "实际日志：{text}"
    );
}

#[tokio::test]
async fn coin_daily_max_count_limits_total() {
    let mock = MockServer::start_with(MockState {
        coin_exp: 0,
        money: 10.0,
        reward_watch: true,
        reward_share: true,
        ..MockState::default()
    })
    .await;
    let h = harness(&mock).await;
    let cancelled = AtomicBool::new(false);
    let mut cfg = run_config();
    cfg.coin_max_count = 3;

    let summary = h
        .runner
        .run_account(h.account_id, &cfg, RunTrigger::Manual, &cancelled)
        .await
        .expect("run");

    assert_eq!(outcome_of(&summary, "coin"), Some(StepOutcome::Success));
    let adds = mock.snapshot().coin_adds;
    assert_eq!(adds.iter().map(|(_, m)| u32::from(*m)).sum::<u32>(), 3);
    assert_eq!(adds.len(), 2);
    assert!(adds.iter().all(|(_, m)| *m <= 2), "每批最多 2 枚：{adds:?}");
    let mut aids: Vec<u64> = adds.iter().map(|(aid, _)| *aid).collect();
    aids.sort_unstable();
    aids.dedup();
    assert_eq!(aids.len(), 2, "每批应换不同视频：{adds:?}");
}

#[tokio::test]
async fn coin_daily_max_count_counts_already_coined() {
    let mock = MockServer::start_with(MockState {
        coin_exp: 30,
        money: 10.0,
        reward_watch: true,
        reward_share: true,
        ..MockState::default()
    })
    .await;
    let h = harness(&mock).await;
    let cancelled = AtomicBool::new(false);
    let mut cfg = run_config();
    cfg.coin_max_count = 3;

    let summary = h
        .runner
        .run_account(h.account_id, &cfg, RunTrigger::Manual, &cancelled)
        .await
        .expect("run");

    assert_eq!(outcome_of(&summary, "coin"), Some(StepOutcome::Skipped));
    assert_eq!(mock.count("/x/web-interface/coin/add"), 0);
    let text = logs::recent(&h.store, 200)
        .expect("logs")
        .into_iter()
        .map(|l| l.message)
        .collect::<Vec<_>>()
        .join("\n");
    assert!(text.contains("已达到每日最多投币数"), "实际日志：{text}");
}

#[tokio::test]
async fn coin_daily_max_count_zero_skips_without_query() {
    let mock = MockServer::start_with(MockState {
        coin_exp: 0,
        reward_watch: true,
        reward_share: true,
        ..MockState::default()
    })
    .await;
    let h = harness(&mock).await;
    let cancelled = AtomicBool::new(false);
    let mut cfg = run_config();
    cfg.coin_max_count = 0;

    let summary = h
        .runner
        .run_account(h.account_id, &cfg, RunTrigger::Manual, &cancelled)
        .await
        .expect("run");

    assert_eq!(outcome_of(&summary, "coin"), Some(StepOutcome::Skipped));
    assert_eq!(mock.count("/x/web-interface/coin/add"), 0);
    assert_eq!(mock.count("/x/web-interface/coin/today/exp"), 0);
    let text = logs::recent(&h.store, 200)
        .expect("logs")
        .into_iter()
        .map(|l| l.message)
        .collect::<Vec<_>>()
        .join("\n");
    assert!(text.contains("每日最多投币数为 0"), "实际日志：{text}");
}
#[tokio::test]
async fn expired_login_marks_account_relogin() {
    let mock = MockServer::start_with(MockState {
        logged_in: false,
        ..MockState::default()
    })
    .await;
    let h = harness(&mock).await;
    let cancelled = AtomicBool::new(false);

    let summary = h
        .runner
        .run_account(h.account_id, &run_config(), RunTrigger::Manual, &cancelled)
        .await
        .expect("run");

    assert_eq!(summary.status.as_str(), "relogin");
    assert_eq!(
        outcome_of(&summary, "login_check"),
        Some(StepOutcome::Failed)
    );
    // 登录失效后不应再发任何动作请求
    assert_eq!(mock.count("/x/web-interface/coin/add"), 0);
    assert_eq!(mock.count("/x/click-interface/web/heartbeat"), 0);
}

#[tokio::test]
async fn cancelled_run_stops_early() {
    let mock = MockServer::start().await;
    let h = harness(&mock).await;
    let cancelled = AtomicBool::new(true);

    let summary = h
        .runner
        .run_account(h.account_id, &run_config(), RunTrigger::Manual, &cancelled)
        .await
        .expect("run");

    assert_eq!(summary.status.as_str(), "failed");
    assert!(summary.results.is_empty());
    assert_eq!(mock.count("/x/web-interface/nav"), 0);
}

#[tokio::test]
async fn qr_login_flow_yields_cookie() {
    let mock = MockServer::start().await;
    let client = mock.client();
    let session = client.generate_qr().await.expect("generate");
    assert_eq!(session.qrcode_key, "testqrcodekeyplaceholdervalue0");

    let outcome = client.poll_qr(&session.qrcode_key).await.expect("poll");
    assert!(matches!(
        outcome.state,
        bili_routine_rs::bilibili::login::LoginState::Success
    ));
    let cookie = outcome.cookie.expect("cookie");
    assert_eq!(cookie.dede_user_id, "10086");
    // bili_jct 来自响应头 Set-Cookie（data.url 里没有）
    let cookie_header = cookie.header_value().expect("cookie header");
    assert!(cookie_header.contains("bili_jct=test-jct-placeholder"));
    // 解出的 Cookie 能直接用于 nav
    let nav = client.require_login(&cookie).await.expect("nav");
    assert_eq!(nav.mid, 10086);
}

#[tokio::test]
async fn logs_are_written_without_secrets() {
    let mock = MockServer::start().await;
    let h = harness(&mock).await;
    let cancelled = AtomicBool::new(false);
    let _ = h
        .runner
        .run_account(h.account_id, &run_config(), RunTrigger::Manual, &cancelled)
        .await
        .expect("run");

    let text = logs::recent(&h.store, 200)
        .expect("logs")
        .into_iter()
        .map(|l| l.message)
        .collect::<Vec<_>>()
        .join("\n");
    assert!(!text.contains("test-sessdata-placeholder"));
    assert!(!text.contains("test-jct-placeholder"));
    // 至少有一条成功日志
    let has_success = logs::recent(&h.store, 200)
        .expect("logs")
        .iter()
        .any(|l| l.status == LogLevel::Success.as_str());
    assert!(has_success);
}

#[tokio::test]
async fn run_is_recorded_in_runs_table() {
    let mock = MockServer::start().await;
    let h = harness(&mock).await;
    let cancelled = AtomicBool::new(false);
    let _ = h
        .runner
        .run_account(h.account_id, &run_config(), RunTrigger::Manual, &cancelled)
        .await
        .expect("run");

    tokio::time::sleep(Duration::from_millis(50)).await;
    let latest = logs::latest_run_for(&h.store, h.account_id)
        .expect("latest")
        .expect("run row");
    assert_eq!(latest.trigger, "manual");
    assert_eq!(latest.status, "success");
    assert!(latest.finished_at.is_some());
}

#[tokio::test]
async fn live_medal_lights_only_unlit_ones() {
    // 3 个牌子：1 已点亮，2/3 未点亮 → 只应 wear 2 次，且是 2 和 3
    let mock = MockServer::start_with(MockState {
        medals: vec![(1, 1), (2, 0), (3, 0)],
        reward_watch: true,
        reward_share: true,
        coin_exp: 50,
        ..MockState::default()
    })
    .await;
    let h = harness(&mock).await;
    let cancelled = AtomicBool::new(false);

    let summary = h
        .runner
        .run_account(h.account_id, &run_config(), RunTrigger::Manual, &cancelled)
        .await
        .expect("run");

    assert_eq!(
        outcome_of(&summary, "live_medal"),
        Some(StepOutcome::Success)
    );
    let wear = mock.snapshot().wear_calls;
    assert_eq!(wear, vec![2, 3], "只应点亮未点亮的牌子，实际：{wear:?}");
    assert_eq!(mock.count("/xlive/web-room/v1/fansMedal/wear"), 2);
    // 勋章查询发生在 wear 之前（先查后做）
    let paths = mock.paths();
    let first_medals = paths
        .iter()
        .position(|p| p == "/xlive/app-ucenter/v1/user/GetMyMedals")
        .expect("medals query");
    let first_wear = paths
        .iter()
        .position(|p| p == "/xlive/web-room/v1/fansMedal/wear")
        .expect("wear");
    assert!(first_medals < first_wear);
}

#[tokio::test]
async fn live_medal_all_lit_is_skipped() {
    let mock = MockServer::start_with(MockState {
        medals: vec![(1, 1), (2, 1)],
        reward_watch: true,
        reward_share: true,
        coin_exp: 50,
        ..MockState::default()
    })
    .await;
    let h = harness(&mock).await;
    let cancelled = AtomicBool::new(false);

    let summary = h
        .runner
        .run_account(h.account_id, &run_config(), RunTrigger::Manual, &cancelled)
        .await
        .expect("run");

    assert_eq!(
        outcome_of(&summary, "live_medal"),
        Some(StepOutcome::Skipped)
    );
    assert_eq!(mock.count("/xlive/web-room/v1/fansMedal/wear"), 0);
}

#[tokio::test]
async fn live_medal_lights_every_unlit_medal() {
    let mock = MockServer::start_with(MockState {
        medals: vec![(10, 0), (11, 0), (12, 0)],
        reward_watch: true,
        reward_share: true,
        coin_exp: 50,
        ..MockState::default()
    })
    .await;
    let h = harness(&mock).await;
    let cancelled = AtomicBool::new(false);
    let cfg = run_config();

    let summary = h
        .runner
        .run_account(h.account_id, &cfg, RunTrigger::Manual, &cancelled)
        .await
        .expect("run");

    assert_eq!(
        outcome_of(&summary, "live_medal"),
        Some(StepOutcome::Success)
    );
    // 不再有「单次最多点亮」上限：未点亮的牌子全部点亮
    assert_eq!(mock.snapshot().wear_calls, vec![10, 11, 12]);
}

#[tokio::test]
async fn live_tasks_can_be_disabled() {
    let mock = MockServer::start_with(MockState {
        medals: vec![(1, 0)],
        live_sign_status: 0,
        reward_watch: true,
        reward_share: true,
        coin_exp: 50,
        ..MockState::default()
    })
    .await;
    let h = harness(&mock).await;
    let cancelled = AtomicBool::new(false);
    let mut cfg = run_config();
    cfg.tasks.live_medal = false;

    let summary = h
        .runner
        .run_account(h.account_id, &cfg, RunTrigger::Manual, &cancelled)
        .await
        .expect("run");

    assert_eq!(outcome_of(&summary, "live_medal"), None);
    assert_eq!(mock.count("/xlive/app-ucenter/v1/user/GetMyMedals"), 0);
}

#[tokio::test]
async fn vip_sign_success_then_already_signed() {
    let mock = MockServer::start().await;
    let h = harness(&mock).await;
    let cancelled = AtomicBool::new(false);

    let summary = h
        .runner
        .run_account(h.account_id, &run_config(), RunTrigger::Manual, &cancelled)
        .await
        .expect("run");
    assert_eq!(outcome_of(&summary, "vip_sign"), Some(StepOutcome::Success));
    assert_eq!(mock.count("/x/vip/vip_center/sign_in/three_days_sign"), 1);
    assert_eq!(mock.count("/pgc/activity/score/task/sign2"), 1);

    // 第二次运行时上游返回“已签到” → 记为跳过而不是失败
    mock.set(|s| s.vip_already_signed = true);
    let summary = h
        .runner
        .run_account(h.account_id, &run_config(), RunTrigger::Manual, &cancelled)
        .await
        .expect("run");
    assert_eq!(outcome_of(&summary, "vip_sign"), Some(StepOutcome::Skipped));
    // 已签到时先查接口就会跳过，不应再次调用 sign2
    assert_eq!(mock.count("/pgc/activity/score/task/sign2"), 1);
}

#[tokio::test]
async fn manga_sign_skips_when_already_signed() {
    let mock = MockServer::start_with(MockState {
        manga_status: 1,
        reward_watch: true,
        reward_share: true,
        coin_exp: 50,
        ..MockState::default()
    })
    .await;
    let h = harness(&mock).await;
    let cancelled = AtomicBool::new(false);

    let summary = h
        .runner
        .run_account(h.account_id, &run_config(), RunTrigger::Manual, &cancelled)
        .await
        .expect("run");

    assert_eq!(
        outcome_of(&summary, "manga_sign"),
        Some(StepOutcome::Skipped)
    );
    assert_eq!(mock.count("/twirp/activity.v1.Activity/GetClockInInfo"), 1);
    // 已签到不应再发签到请求
    assert_eq!(mock.count("/twirp/activity.v1.Activity/ClockIn"), 0);
}

#[tokio::test]
async fn manga_sign_does_clock_in_when_needed() {
    let mock = MockServer::start_with(MockState {
        manga_status: 0,
        reward_watch: true,
        reward_share: true,
        coin_exp: 50,
        ..MockState::default()
    })
    .await;
    let h = harness(&mock).await;
    let cancelled = AtomicBool::new(false);

    let summary = h
        .runner
        .run_account(h.account_id, &run_config(), RunTrigger::Manual, &cancelled)
        .await
        .expect("run");

    assert_eq!(
        outcome_of(&summary, "manga_sign"),
        Some(StepOutcome::Success)
    );
    assert_eq!(mock.count("/twirp/activity.v1.Activity/ClockIn"), 1);
    // 签到后 mock 状态变为已签到，重复运行应跳过
    assert_eq!(mock.snapshot().manga_status, 1);
}

#[tokio::test]
async fn manga_clock_in_http_400_duplicate_is_treated_as_already_signed() {
    let mock = MockServer::start_with(MockState {
        manga_status: 1,
        ..MockState::default()
    })
    .await;
    let cookie = bili_routine_rs::bilibili::CookieJar::parse_cookie_header(&test_cookie());
    let done = mock
        .client()
        .manga_clock_in(&cookie)
        .await
        .expect("duplicate HTTP 400 should be handled");
    assert!(!done);
    assert_eq!(mock.count("/twirp/activity.v1.Activity/ClockIn"), 1);
}

#[tokio::test]
async fn vip_privilege_claims_only_unclaimed() {
    let mock = MockServer::start_with(MockState {
        vip_privileges: vec![(1, 0), (3, 0), (2, 1), (9, 0)],
        reward_watch: true,
        reward_share: true,
        coin_exp: 50,
        ..MockState::default()
    })
    .await;
    let h = harness(&mock).await;
    let cancelled = AtomicBool::new(false);

    let summary = h
        .runner
        .run_account(h.account_id, &run_config(), RunTrigger::Manual, &cancelled)
        .await
        .expect("run");

    assert_eq!(
        outcome_of(&summary, "vip_privilege"),
        Some(StepOutcome::Success)
    );
    // 已兑换的 type=2 与每日经验 type=9 都不领
    assert_eq!(mock.snapshot().privilege_claims, vec![1, 3]);
    assert_eq!(mock.count("/x/vip/privilege/receive"), 2);
}

#[tokio::test]
async fn vip_privilege_skipped_for_non_vip() {
    let mock = MockServer::start_with(MockState {
        vip_is_vip: false,
        vip_privileges: vec![(1, 0)],
        reward_watch: true,
        reward_share: true,
        coin_exp: 50,
        ..MockState::default()
    })
    .await;
    let h = harness(&mock).await;
    let cancelled = AtomicBool::new(false);

    let summary = h
        .runner
        .run_account(h.account_id, &run_config(), RunTrigger::Manual, &cancelled)
        .await
        .expect("run");

    assert_eq!(
        outcome_of(&summary, "vip_privilege"),
        Some(StepOutcome::Skipped)
    );
    assert_eq!(mock.count("/x/vip/privilege/receive"), 0);
}

#[tokio::test]
async fn vip_privilege_all_claimed_is_skipped() {
    let mock = MockServer::start_with(MockState {
        vip_privileges: vec![(1, 1), (2, 1), (3, 1)],
        reward_watch: true,
        reward_share: true,
        coin_exp: 50,
        ..MockState::default()
    })
    .await;
    let h = harness(&mock).await;
    let cancelled = AtomicBool::new(false);

    let summary = h
        .runner
        .run_account(h.account_id, &run_config(), RunTrigger::Manual, &cancelled)
        .await
        .expect("run");

    assert_eq!(
        outcome_of(&summary, "vip_privilege"),
        Some(StepOutcome::Skipped)
    );
    assert_eq!(mock.count("/x/vip/privilege/receive"), 0);
}

#[tokio::test]
async fn silver2coin_skipped_without_enough_silver() {
    let mock = MockServer::start_with(MockState {
        silver: 699,
        reward_watch: true,
        reward_share: true,
        coin_exp: 50,
        ..MockState::default()
    })
    .await;
    let h = harness(&mock).await;
    let cancelled = AtomicBool::new(false);
    let mut cfg = run_config();
    cfg.tasks.silver2coin = true;

    let summary = h
        .runner
        .run_account(h.account_id, &cfg, RunTrigger::Manual, &cancelled)
        .await
        .expect("run");

    assert_eq!(
        outcome_of(&summary, "silver2coin"),
        Some(StepOutcome::Skipped)
    );
    // 余额不足时绝不能调用兑换接口
    assert_eq!(mock.snapshot().silver_convert_calls, 0);
    assert_eq!(mock.count("/xlive/revenue/v1/wallet/getStatus"), 1);
}

#[tokio::test]
async fn silver2coin_converts_when_balance_enough() {
    let mock = MockServer::start_with(MockState {
        silver: 1400,
        reward_watch: true,
        reward_share: true,
        coin_exp: 50,
        ..MockState::default()
    })
    .await;
    let h = harness(&mock).await;
    let cancelled = AtomicBool::new(false);
    let mut cfg = run_config();
    cfg.tasks.silver2coin = true;

    let summary = h
        .runner
        .run_account(h.account_id, &cfg, RunTrigger::Manual, &cancelled)
        .await
        .expect("run");

    assert_eq!(
        outcome_of(&summary, "silver2coin"),
        Some(StepOutcome::Success)
    );
    assert_eq!(mock.snapshot().silver_convert_calls, 1);
    assert_eq!(mock.snapshot().silver, 700);
}

#[tokio::test]
async fn unfollow_only_runs_on_manual_and_only_listed_uids() {
    let mock = MockServer::start_with(MockState {
        reward_watch: true,
        reward_share: true,
        coin_exp: 50,
        ..MockState::default()
    })
    .await;
    let h = harness(&mock).await;
    let cancelled = AtomicBool::new(false);
    let mut cfg = run_config();
    cfg.tasks.unfollow = true;
    cfg.unfollow_uids = "22, 11".to_string();

    // 1) 定时运行：跳过，不发任何取关请求
    let summary = h
        .runner
        .run_account(h.account_id, &cfg, RunTrigger::Schedule, &cancelled)
        .await
        .expect("run");
    assert_eq!(outcome_of(&summary, "unfollow"), Some(StepOutcome::Skipped));
    assert!(mock.snapshot().unfollowed.is_empty());

    // 2) 手动运行：按排序后的列表取关
    let summary = h
        .runner
        .run_account(h.account_id, &cfg, RunTrigger::Manual, &cancelled)
        .await
        .expect("run");
    assert_eq!(outcome_of(&summary, "unfollow"), Some(StepOutcome::Success));
    assert_eq!(mock.snapshot().unfollowed, vec![11, 22]);
}

#[tokio::test]
async fn unfollow_skips_when_uids_empty() {
    let mock = MockServer::start_with(MockState {
        reward_watch: true,
        reward_share: true,
        coin_exp: 50,
        ..MockState::default()
    })
    .await;
    let h = harness(&mock).await;
    let cancelled = AtomicBool::new(false);
    let mut cfg = run_config();
    cfg.tasks.unfollow = true;
    // 只开开关不给名单 → 绝不能“取关全部”
    cfg.unfollow_uids = String::new();

    let summary = h
        .runner
        .run_account(h.account_id, &cfg, RunTrigger::Manual, &cancelled)
        .await
        .expect("run");
    assert_eq!(outcome_of(&summary, "unfollow"), Some(StepOutcome::Skipped));
    assert_eq!(mock.count("/x/relation/modify"), 0);
}

#[tokio::test]
async fn live_medal_sends_danmaku_to_every_medal_room() {
    // 两个牌子 → 两个直播间（mock 里 roomid = 1000 + medal_id）
    let mock = MockServer::start_with(MockState {
        medals: vec![(1, 1), (2, 1)],
        reward_watch: true,
        reward_share: true,
        coin_exp: 50,
        ..MockState::default()
    })
    .await;
    let h = harness(&mock).await;
    let cancelled = AtomicBool::new(false);
    let mut cfg = run_config();
    cfg.danmaku_enabled = true;
    cfg.danmaku_text = "test-danmaku".to_string();

    let summary = h
        .runner
        .run_account(h.account_id, &cfg, RunTrigger::Manual, &cancelled)
        .await
        .expect("run");

    assert_eq!(
        outcome_of(&summary, "live_medal"),
        Some(StepOutcome::Success)
    );
    let sent = mock.snapshot().danmaku_sent;
    let rooms: Vec<u64> = sent.iter().map(|(r, _)| *r).collect();
    assert_eq!(rooms, vec![1001u64, 1002u64]);
    assert!(sent.iter().all(|(_, t)| t == "test-danmaku"));
}

#[tokio::test]
async fn live_medal_skips_room_that_rejects_danmaku() {
    // 房间 1001 被“禁言”，1002 正常：被拒绝的房间跳过，整批不中断、不记失败
    let mock = MockServer::start_with(MockState {
        medals: vec![(1, 1), (2, 1)],
        danmaku_reject_room: 1001,
        reward_watch: true,
        reward_share: true,
        coin_exp: 50,
        ..MockState::default()
    })
    .await;
    let h = harness(&mock).await;
    let cancelled = AtomicBool::new(false);
    let mut cfg = run_config();
    cfg.danmaku_enabled = true;

    let summary = h
        .runner
        .run_account(h.account_id, &cfg, RunTrigger::Manual, &cancelled)
        .await
        .expect("run");

    // 1002 发成功了，所以整体仍是 Success；1001 只留下一条日志
    assert_eq!(
        outcome_of(&summary, "live_medal"),
        Some(StepOutcome::Success)
    );
    let sent: Vec<u64> = mock
        .snapshot()
        .danmaku_sent
        .iter()
        .map(|(r, _)| *r)
        .collect();
    assert_eq!(sent, vec![1002u64]);
}

#[tokio::test]
async fn live_medal_like_failure_is_not_a_task_failure() {
    // 点赞接口文档缺失，失败必须按跳过处理，不能把粉丝牌任务判成失败
    let mock = MockServer::start_with(MockState {
        medals: vec![(1, 1)],
        like_reject: true,
        live_rooms: vec![(1001, 1)],
        reward_watch: true,
        reward_share: true,
        coin_exp: 50,
        ..MockState::default()
    })
    .await;
    let h = harness(&mock).await;
    let cancelled = AtomicBool::new(false);
    let mut cfg = run_config();
    cfg.live_like_enabled = true;

    let summary = h
        .runner
        .run_account(h.account_id, &cfg, RunTrigger::Manual, &cancelled)
        .await
        .expect("run");

    assert_ne!(
        outcome_of(&summary, "live_medal"),
        Some(StepOutcome::Failed)
    );
    assert_eq!(
        mock.count("/xlive/app-ucenter/v1/like_info_v3/like/likeReportV3"),
        1
    );
}

#[tokio::test]
async fn live_medal_offline_defers_like_and_retries_when_live() {
    let mock = MockServer::start_with(MockState {
        medals: vec![(1, 1)],
        reward_watch: true,
        reward_share: true,
        coin_exp: 50,
        ..MockState::default()
    })
    .await;
    let h = harness(&mock).await;
    let cancelled = AtomicBool::new(false);
    let mut cfg = run_config();
    cfg.danmaku_enabled = true;
    cfg.live_like_enabled = true;
    cfg.live_like_count = 1;

    // 未开播：弹幕照发，点赞等待补点，不写成功日志
    let first = h
        .runner
        .run_account_scoped(
            h.account_id,
            &cfg,
            RunTrigger::Manual,
            &cancelled,
            RunScope::LiveMedal,
        )
        .await
        .expect("first run");
    assert_eq!(outcome_of(&first, "live_medal"), Some(StepOutcome::Skipped));
    assert!(first.live_medal_pending);
    assert_eq!(mock.snapshot().danmaku_sent.len(), 1);
    assert_eq!(
        mock.count("/xlive/app-ucenter/v1/like_info_v3/like/likeReportV3"),
        0
    );

    // 开播后补点：弹幕不重复，只补点赞
    mock.set(|s| s.live_rooms = vec![(1001, 1)]);
    let second = h
        .runner
        .run_account_scoped(
            h.account_id,
            &cfg,
            RunTrigger::Manual,
            &cancelled,
            RunScope::LiveMedal,
        )
        .await
        .expect("second run");
    assert_eq!(
        outcome_of(&second, "live_medal"),
        Some(StepOutcome::Success)
    );
    assert!(!second.live_medal_pending);
    assert_eq!(mock.snapshot().danmaku_sent.len(), 1);
    assert_eq!(
        mock.count("/xlive/app-ucenter/v1/like_info_v3/like/likeReportV3"),
        1
    );

    // 当天已成功：第三次运行直接跳过，不再请求
    let third = h
        .runner
        .run_account_scoped(
            h.account_id,
            &cfg,
            RunTrigger::Manual,
            &cancelled,
            RunScope::LiveMedal,
        )
        .await
        .expect("third run");
    assert!(!third.live_medal_pending);
    assert_eq!(mock.snapshot().danmaku_sent.len(), 1);
    assert_eq!(
        mock.count("/xlive/app-ucenter/v1/like_info_v3/like/likeReportV3"),
        1
    );
}

#[tokio::test]
async fn live_medal_danmaku_only_when_offline_skips_live_room() {
    let mock = MockServer::start_with(MockState {
        medals: vec![(1, 1)],
        live_rooms: vec![(1001, 1)],
        reward_watch: true,
        reward_share: true,
        coin_exp: 50,
        ..MockState::default()
    })
    .await;
    let h = harness(&mock).await;
    let cancelled = AtomicBool::new(false);
    let mut cfg = run_config();
    cfg.danmaku_enabled = true;

    let first = h
        .runner
        .run_account_scoped(
            h.account_id,
            &cfg,
            RunTrigger::Manual,
            &cancelled,
            RunScope::LiveMedal,
        )
        .await
        .expect("first run");
    assert!(first.live_medal_pending);
    assert_eq!(outcome_of(&first, "live_medal"), Some(StepOutcome::Skipped));
    assert!(mock.snapshot().danmaku_sent.is_empty());

    // 关闭「仅未开播」后，开播中也照常发送
    cfg.danmaku_only_when_offline = false;
    let second = h
        .runner
        .run_account_scoped(
            h.account_id,
            &cfg,
            RunTrigger::Manual,
            &cancelled,
            RunScope::LiveMedal,
        )
        .await
        .expect("second run");
    assert_eq!(
        outcome_of(&second, "live_medal"),
        Some(StepOutcome::Success)
    );
    assert!(!second.live_medal_pending);
    assert_eq!(mock.snapshot().danmaku_sent.len(), 1);
}

#[tokio::test]
async fn charge_skipped_without_coupon() {
    // 是大会员，但权益列表里根本没有 B 币券（type=1）→ 必须跳过
    let mock = MockServer::start_with(MockState {
        vip_privileges: vec![(2, 1), (3, 1)],
        reward_watch: true,
        reward_share: true,
        coin_exp: 50,
        ..MockState::default()
    })
    .await;
    let h = harness(&mock).await;
    let cancelled = AtomicBool::new(false);
    let mut cfg = run_config();
    cfg.tasks.charge = true;
    cfg.tasks.vip_privilege = false;
    cfg.charge_up_mid = 90001;
    cfg.charge_bp_num = 5;

    let summary = h
        .runner
        .run_account(h.account_id, &cfg, RunTrigger::Manual, &cancelled)
        .await
        .expect("run");

    assert_eq!(outcome_of(&summary, "charge"), Some(StepOutcome::Skipped));
    assert!(mock.snapshot().charge_calls.is_empty());
}

#[tokio::test]
async fn charge_runs_when_coupon_ready() {
    let mock = MockServer::start_with(MockState {
        vip_privileges: vec![(1, 1), (2, 1)],
        reward_watch: true,
        reward_share: true,
        coin_exp: 50,
        ..MockState::default()
    })
    .await;
    let h = harness(&mock).await;
    let cancelled = AtomicBool::new(false);
    let mut cfg = run_config();
    cfg.tasks.charge = true;
    cfg.charge_up_mid = 90001;
    cfg.charge_bp_num = 5;

    let summary = h
        .runner
        .run_account(h.account_id, &cfg, RunTrigger::Manual, &cancelled)
        .await
        .expect("run");

    assert_eq!(outcome_of(&summary, "charge"), Some(StepOutcome::Success));
    assert_eq!(mock.snapshot().charge_calls, vec![(90001u64, 5u32)]);
}

#[tokio::test]
async fn charge_insufficient_is_skipped_not_failed() {
    let mock = MockServer::start_with(MockState {
        vip_privileges: vec![(1, 1)],
        charge_status: -4,
        reward_watch: true,
        reward_share: true,
        coin_exp: 50,
        ..MockState::default()
    })
    .await;
    let h = harness(&mock).await;
    let cancelled = AtomicBool::new(false);
    let mut cfg = run_config();
    cfg.tasks.charge = true;
    cfg.charge_up_mid = 90001;

    let summary = h
        .runner
        .run_account(h.account_id, &cfg, RunTrigger::Manual, &cancelled)
        .await
        .expect("run");

    // status=-4（B币不足）属于“没做成”，记 skipped 而不是 failed
    assert_eq!(outcome_of(&summary, "charge"), Some(StepOutcome::Skipped));
}

#[tokio::test]
async fn live_medal_danmaku_skips_full_intimacy_rooms() {
    let mock = MockServer::start_with(MockState {
        medals: vec![(1, 1), (2, 1)],
        medal_today_full: vec![1],
        reward_watch: true,
        reward_share: true,
        coin_exp: 50,
        ..MockState::default()
    })
    .await;
    let h = harness(&mock).await;
    let cancelled = AtomicBool::new(false);
    let mut cfg = run_config();
    cfg.danmaku_enabled = true;

    let summary = h
        .runner
        .run_account(h.account_id, &cfg, RunTrigger::Manual, &cancelled)
        .await
        .expect("run");
    assert_eq!(
        outcome_of(&summary, "live_medal"),
        Some(StepOutcome::Success)
    );
    let rooms: Vec<u64> = mock
        .snapshot()
        .danmaku_sent
        .iter()
        .map(|(r, _)| *r)
        .collect();
    assert_eq!(rooms, vec![1002u64], "亲密度已满的牌子不应再发弹幕");
}

#[tokio::test]
async fn live_medal_all_rooms_full_is_skipped() {
    let mock = MockServer::start_with(MockState {
        medals: vec![(1, 1), (2, 1)],
        medal_today_full: vec![1, 2],
        reward_watch: true,
        reward_share: true,
        coin_exp: 50,
        ..MockState::default()
    })
    .await;
    let h = harness(&mock).await;
    let cancelled = AtomicBool::new(false);
    let mut cfg = run_config();
    cfg.danmaku_enabled = true;

    let summary = h
        .runner
        .run_account(h.account_id, &cfg, RunTrigger::Manual, &cancelled)
        .await
        .expect("run");
    assert_eq!(
        outcome_of(&summary, "live_medal"),
        Some(StepOutcome::Skipped)
    );
    assert_eq!(mock.count("/msg/send"), 0);
}

#[tokio::test]
async fn vip_privilege_race_already_claimed_is_skipped() {
    let mock = MockServer::start_with(MockState {
        vip_privileges: vec![(1, 0)],
        vip_receive_already: true,
        reward_watch: true,
        reward_share: true,
        coin_exp: 50,
        ..MockState::default()
    })
    .await;
    let h = harness(&mock).await;
    let cancelled = AtomicBool::new(false);

    let summary = h
        .runner
        .run_account(h.account_id, &run_config(), RunTrigger::Manual, &cancelled)
        .await
        .expect("run");
    assert_eq!(
        outcome_of(&summary, "vip_privilege"),
        Some(StepOutcome::Skipped)
    );
    assert_eq!(mock.snapshot().privilege_claims, vec![1]);
}

#[tokio::test]
async fn silver2coin_not_converted_twice_same_day() {
    let mock = MockServer::start_with(MockState {
        silver: 1400,
        reward_watch: true,
        reward_share: true,
        coin_exp: 50,
        ..MockState::default()
    })
    .await;
    let h = harness(&mock).await;
    let cancelled = AtomicBool::new(false);

    let first = h
        .runner
        .run_account(h.account_id, &run_config(), RunTrigger::Manual, &cancelled)
        .await
        .expect("first");
    assert_eq!(
        outcome_of(&first, "silver2coin"),
        Some(StepOutcome::Success)
    );
    assert_eq!(mock.snapshot().silver_convert_calls, 1);
    assert_eq!(mock.count("/xlive/revenue/v1/wallet/getStatus"), 1);

    let second = h
        .runner
        .run_account(h.account_id, &run_config(), RunTrigger::Manual, &cancelled)
        .await
        .expect("second");
    assert_eq!(
        outcome_of(&second, "silver2coin"),
        Some(StepOutcome::Skipped)
    );
    assert_eq!(
        mock.snapshot().silver_convert_calls,
        1,
        "同一天不应重复兑换"
    );
    assert_eq!(
        mock.count("/xlive/revenue/v1/wallet/getStatus"),
        1,
        "本地跳过不应再查钱包"
    );
}

#[tokio::test]
async fn second_run_same_day_skips_completed_tasks() {
    let mock = MockServer::start_with(MockState {
        medals: vec![(1, 0)],
        vip_privileges: vec![(1, 0)],
        manga_status: 0,
        silver: 700,
        ..MockState::default()
    })
    .await;
    let h = harness(&mock).await;
    let cancelled = AtomicBool::new(false);
    let cfg = run_config();

    let first = h
        .runner
        .run_account(h.account_id, &cfg, RunTrigger::Manual, &cancelled)
        .await
        .expect("first");
    for task in [
        "watch",
        "share",
        "coin",
        "live_medal",
        "vip_sign",
        "manga_sign",
        "vip_privilege",
        "silver2coin",
    ] {
        assert_eq!(
            outcome_of(&first, task),
            Some(StepOutcome::Success),
            "首跑 {task} 应成功"
        );
    }
    let paths = [
        "/x/click-interface/web/heartbeat",
        "/x/web-interface/share/add",
        "/x/web-interface/coin/add",
        "/xlive/web-room/v1/fansMedal/wear",
        "/pgc/activity/score/task/sign2",
        "/twirp/activity.v1.Activity/ClockIn",
        "/x/vip/privilege/receive",
        "/xlive/revenue/v1/wallet/silver2coin",
        "/x/member/web/exp/reward",
    ];
    let before: Vec<usize> = paths.iter().map(|p| mock.count(p)).collect();

    let second = h
        .runner
        .run_account(h.account_id, &cfg, RunTrigger::Manual, &cancelled)
        .await
        .expect("second");
    for task in [
        "watch",
        "share",
        "coin",
        "live_medal",
        "vip_sign",
        "manga_sign",
        "vip_privilege",
        "silver2coin",
    ] {
        assert_eq!(
            outcome_of(&second, task),
            Some(StepOutcome::Skipped),
            "次跑 {task} 应跳过"
        );
    }
    let after: Vec<usize> = paths.iter().map(|p| mock.count(p)).collect();
    assert_eq!(before, after, "同日次跑不应再发业务请求");
}

#[tokio::test]
async fn scoped_run_only_executes_selected_task() {
    let mock = MockServer::start_with(MockState {
        manga_status: 0,
        ..MockState::default()
    })
    .await;
    let h = harness(&mock).await;
    let cancelled = AtomicBool::new(false);

    let summary = h
        .runner
        .run_account_scoped(
            h.account_id,
            &run_config(),
            RunTrigger::Manual,
            &cancelled,
            RunScope::Manga,
        )
        .await
        .expect("run");

    assert_eq!(
        outcome_of(&summary, "manga_sign"),
        Some(StepOutcome::Success)
    );
    assert_eq!(outcome_of(&summary, "login_check"), None);
    for task in [
        "watch",
        "share",
        "coin",
        "live_medal",
        "vip_sign",
        "vip_privilege",
        "silver2coin",
    ] {
        assert_eq!(outcome_of(&summary, task), None, "{task} 不应执行");
    }

    assert_eq!(mock.count("/x/web-interface/nav"), 1, "登录检查仍应执行");
    assert_eq!(mock.count("/twirp/activity.v1.Activity/ClockIn"), 1);
    for path in [
        "/x/click-interface/web/heartbeat",
        "/x/web-interface/share/add",
        "/x/web-interface/coin/add",
        "/x/member/web/exp/reward",
        "/xlive/app-ucenter/v1/user/GetMyMedals",
        "/pgc/activity/score/task/sign2",
        "/x/vip/privilege/receive",
        "/xlive/revenue/v1/wallet/getStatus",
    ] {
        assert_eq!(mock.count(path), 0, "{path} 不应被调用");
    }
}

#[tokio::test]
async fn daily_scope_skips_other_tasks() {
    let mock = MockServer::start_with(MockState {
        manga_status: 0,
        medals: vec![(1, 0)],
        vip_privileges: vec![(1, 0)],
        silver: 700,
        ..MockState::default()
    })
    .await;
    let h = harness(&mock).await;
    let cancelled = AtomicBool::new(false);
    let mut cfg = run_config();
    cfg.watch_step_secs = 1;
    cfg.watch_max_steps = 1;

    let summary = h
        .runner
        .run_account_scoped(
            h.account_id,
            &cfg,
            RunTrigger::Manual,
            &cancelled,
            RunScope::Daily,
        )
        .await
        .expect("run");

    for task in ["login_check", "watch", "share", "coin"] {
        assert_eq!(summary.outcome(task), Some(StepOutcome::Success), "{task}");
    }
    for task in [
        "live_medal",
        "vip_sign",
        "manga_sign",
        "vip_privilege",
        "silver2coin",
    ] {
        assert_eq!(outcome_of(&summary, task), None, "{task} 不应执行");
    }

    assert_eq!(mock.count("/x/click-interface/web/heartbeat"), 1);
    assert_eq!(mock.count("/twirp/activity.v1.Activity/ClockIn"), 0);
    assert_eq!(mock.count("/xlive/web-room/v1/fansMedal/wear"), 0);
    assert_eq!(mock.count("/pgc/activity/score/task/sign2"), 0);
    assert_eq!(mock.count("/x/vip/privilege/receive"), 0);
    assert_eq!(mock.count("/xlive/revenue/v1/wallet/silver2coin"), 0);
}
