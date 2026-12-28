//! 运行期配置：以 `config/config.toml` 为唯一真实来源。
//!
//! 持久化目录固定，不提供配置项修改：
//! * 配置：`config/config.toml`（容器内 `/config/config.toml`）
//! * 数据：与配置目录同级的 `data/`，存放 `bili.db` 与 `encryption.key`
//!
//! 优先级（后者覆盖前者）：
//! 1. 内置默认值（端口 23386 等）
//! 2. `config.toml`（WebUI 设置页写入的也是它）
//! 3. 环境变量（仅用于 Docker 部署覆盖，见 [`Settings::apply_env_overrides`]）
//!
//! `ENCRYPTION_KEY` 是唯一不写进 `config.toml` 的秘密：留在环境变量里，
//! 避免明文密钥随配置文件一起被提交。

use std::path::PathBuf;

use chrono_tz::Tz;
use serde::{Deserialize, Serialize};

use crate::error::{AppError, AppResult};

/// 配置目录（容器内 `/config`）。
pub const CONFIG_DIR: &str = "config";
/// 数据目录（容器内 `/data`）：数据库与加密密钥都固定放这里。
pub const DATA_DIR: &str = "data";
/// 数据目录下的数据库文件名。
pub const DB_FILE_NAME: &str = "bili.db";
/// 默认配置文件：`config/config.toml`（可用 `CONFIG_FILE` 覆盖）。
pub const DEFAULT_CONFIG_FILE: &str = "config/config.toml";
pub const DEFAULT_PORT: u16 = 23386;
/// B 站每日投币硬上限（每日投币经验 50、每枚 10 经验）。
pub const MAX_DAILY_COINS: u32 = 5;

/// 每日任务内各步骤的随机延迟区间（毫秒）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct DelayRange {
    pub min_ms: u64,
    pub max_ms: u64,
}

impl DelayRange {
    pub fn from_secs(min: u64, max: u64) -> Self {
        let (lo, hi) = if min <= max { (min, max) } else { (max, min) };
        Self {
            min_ms: lo * 1_000,
            max_ms: hi * 1_000,
        }
    }

    pub fn min_secs(&self) -> u64 {
        self.min_ms / 1_000
    }

    pub fn max_secs(&self) -> u64 {
        self.max_ms / 1_000
    }

    /// 在区间内均匀取一个延迟时长（毫秒）。
    pub fn sample_ms(&self) -> u64 {
        if self.max_ms <= self.min_ms {
            self.min_ms
        } else {
            rand::Rng::gen_range(&mut rand::thread_rng(), self.min_ms..=self.max_ms)
        }
    }
}

impl Default for DelayRange {
    fn default() -> Self {
        Self::from_secs(3, 10)
    }
}

/// 单个任务的配置：开关 + 该任务专属的参数。
///
/// 所有任务在 WebUI 的 `/tasks` 页统一配置（行内开关 + 展开行编辑参数），
/// 表单直接映射到这里的字段。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct TaskSettings {
    pub enabled: bool,
}

/// 每日任务（看视频 / 分享 / 投币 / 登录检查）的专属参数。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct DailyTaskSettings {
    pub enabled: bool,
    pub login_check: bool,
    pub watch: bool,
    pub share: bool,
    pub coin: bool,
    pub watch_duration_secs: u32,
    pub watch_step_secs: u32,
    pub watch_max_steps: u32,
    /// 观看与分享任务共用的视频 BV 号（只接受 BV 号）。
    /// 留空表示自动从全站排行榜随机挑视频，避免写死某个第三方视频；填写则固定使用。
    pub video_bvid: String,
    /// 每日累计投币上限（0 = 跳过投币），不得超过 B 站硬上限 5 枚。
    pub coin_max_count: u32,
}

impl Default for DailyTaskSettings {
    fn default() -> Self {
        Self {
            enabled: true,
            login_check: true,
            watch: true,
            share: true,
            coin: true,
            watch_duration_secs: 300,
            watch_step_secs: 15,
            watch_max_steps: 20,
            video_bvid: String::new(),
            coin_max_count: MAX_DAILY_COINS,
        }
    }
}

/// 直播粉丝牌任务的专属参数。
///
/// 签到与发弹幕不是独立任务：要操作的直播间就是账号已有粉丝牌对应的那些，
/// 所以三者（点亮 / 弹幕 / 点赞）共用同一个开关与同一份粉丝牌列表。
///
/// 名单过滤：填写 `whitelist_uids` 后仅处理白名单内的主播（黑名单失效）；
/// 否则处理全部粉丝牌并跳过 `blacklist_uids` 中的主播。
/// 等级过滤：`skip_level` 大于 0 时自动跳过等级达到该值及以上的粉丝牌（如 21 级）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct LiveMedalTaskSettings {
    pub enabled: bool,
    /// 是否给每个牌子对应的直播间发送弹幕（默认关闭）
    pub danmaku: bool,
    /// 弹幕是否只在主播未开播时发送（默认开启，开播时跳过）
    #[serde(default = "default_true")]
    pub danmaku_only_when_offline: bool,
    /// 弹幕内容；留空时用「签到」
    pub danmaku_text: String,
    /// 每个直播间发送弹幕条数（1..=10，默认 1；非大航海点亮通常需 10 条或点赞 30 次）
    pub danmaku_count: u32,
    /// 是否给每个牌子对应的直播间点赞（默认关闭；单直播间点赞 ≥30 次可点亮灯牌）
    pub like: bool,
    /// 每个直播间点赞总次数（1..=1000，默认 30；分批上报，每批最多 50 次）
    pub like_count: u32,
    /// 主播 UID 白名单（逗号分隔）；非空时仅处理白名单内的粉丝牌，黑名单不再生效
    pub whitelist_uids: String,
    /// 主播 UID 黑名单（逗号分隔）；白名单为空时跳过这些主播的粉丝牌
    pub blacklist_uids: String,
    /// 自动跳过达到该等级及以上的粉丝牌（0 = 不限制；例如 21 表示跳过 ≥21 级）
    pub skip_level: u32,
    /// 每个直播间请求之间的额外等待（毫秒），避免一秒内打满多个房间
    pub room_interval_ms: u64,
    /// 未开播时自动补点点赞（当天按间隔轮询到开播或截止时间）
    pub retry_enabled: bool,
    /// 补点轮询间隔（分钟，5–120）
    pub retry_interval_mins: u32,
    /// 补点截止时间（配置时区，HH:MM）
    pub retry_until: String,
    /// 多时段定时运行（每天额外几个时间点只跑粉丝牌任务）
    pub extra_runs_enabled: bool,
    /// 额外运行时间点（HH:MM，逗号分隔，最多 12 个）
    pub extra_run_times: String,
}

/// 单个粉丝牌直播间每日自动点赞次数上限。
pub const MAX_LIVE_LIKE_COUNT: u32 = 1_000;
/// 单个粉丝牌直播间单次运行弹幕条数上限。
pub const MAX_LIVE_DANMAKU_COUNT: u32 = 10;
/// 补点轮询间隔范围（分钟）。
pub const MIN_LIVE_MEDAL_RETRY_INTERVAL_MINS: u32 = 5;
pub const MAX_LIVE_MEDAL_RETRY_INTERVAL_MINS: u32 = 120;
/// 额外运行时间点数量上限。
pub const MAX_LIVE_MEDAL_EXTRA_RUNS: usize = 12;

fn default_true() -> bool {
    true
}

impl Default for LiveMedalTaskSettings {
    fn default() -> Self {
        Self {
            enabled: true,
            danmaku: false,
            danmaku_only_when_offline: true,
            danmaku_text: "签到".to_string(),
            danmaku_count: 1,
            like: false,
            like_count: 30,
            whitelist_uids: String::new(),
            blacklist_uids: String::new(),
            skip_level: 0,
            room_interval_ms: 800,
            retry_enabled: true,
            retry_interval_mins: 20,
            retry_until: "23:30".to_string(),
            extra_runs_enabled: true,
            extra_run_times: "10:00,15:00,20:00,22:00".to_string(),
        }
    }
}

/// 解析 `HH:MM`（00:00–23:59）；非法返回 None。
pub fn parse_hhmm(raw: &str) -> Option<(u32, u32)> {
    let raw = raw.trim();
    let (hour, minute) = raw.split_once(':')?;
    if hour.len() != 2 || minute.len() != 2 {
        return None;
    }
    let hour: u32 = hour.parse().ok()?;
    let minute: u32 = minute.parse().ok()?;
    if hour > 23 || minute > 59 {
        return None;
    }
    Some((hour, minute))
}

/// 解析额外运行时间点列表（逗号/分号/空格分隔，忽略空项，最多 12 个）。
pub fn parse_extra_run_times(raw: &str) -> AppResult<Vec<(u32, u32)>> {
    let mut times = Vec::new();
    for token in raw.split([',', '，', ';', '；', ' ', '\n', '\r', '\t']) {
        let token = token.trim();
        if token.is_empty() {
            continue;
        }
        let parsed = parse_hhmm(token).ok_or_else(|| {
            AppError::Config(format!(
                "tasks.live_medal.extra_run_times 时间无效：`{token}`，应为 HH:MM"
            ))
        })?;
        if times.contains(&parsed) {
            return Err(AppError::Config(format!(
                "tasks.live_medal.extra_run_times 时间重复：`{token}`"
            )));
        }
        times.push(parsed);
    }
    if times.len() > MAX_LIVE_MEDAL_EXTRA_RUNS {
        return Err(AppError::Config(format!(
            "tasks.live_medal.extra_run_times 最多 {} 个时间点",
            MAX_LIVE_MEDAL_EXTRA_RUNS
        )));
    }
    Ok(times)
}

impl LiveMedalTaskSettings {
    /// 校验粉丝牌专属配置；保存任务卡与整体配置时共用。
    pub fn validate(&self) -> AppResult<()> {
        if !(1..=MAX_LIVE_LIKE_COUNT).contains(&self.like_count) {
            return Err(AppError::Config(format!(
                "tasks.live_medal.like_count 必须在 1..={} 之间",
                MAX_LIVE_LIKE_COUNT
            )));
        }
        if !(1..=MAX_LIVE_DANMAKU_COUNT).contains(&self.danmaku_count) {
            return Err(AppError::Config(format!(
                "tasks.live_medal.danmaku_count 必须在 1..={} 之间",
                MAX_LIVE_DANMAKU_COUNT
            )));
        }
        if self.skip_level > 120 {
            return Err(AppError::Config(
                "tasks.live_medal.skip_level 必须在 0..=120 之间".into(),
            ));
        }
        crate::tasks::parse_uid_filter(&self.whitelist_uids)
            .map_err(|e| AppError::Config(format!("tasks.live_medal.whitelist_uids 无效：{e}")))?;
        crate::tasks::parse_uid_filter(&self.blacklist_uids)
            .map_err(|e| AppError::Config(format!("tasks.live_medal.blacklist_uids 无效：{e}")))?;
        if !(MIN_LIVE_MEDAL_RETRY_INTERVAL_MINS..=MAX_LIVE_MEDAL_RETRY_INTERVAL_MINS)
            .contains(&self.retry_interval_mins)
        {
            return Err(AppError::Config(format!(
                "tasks.live_medal.retry_interval_mins 必须在 {}..={} 之间",
                MIN_LIVE_MEDAL_RETRY_INTERVAL_MINS, MAX_LIVE_MEDAL_RETRY_INTERVAL_MINS
            )));
        }
        if parse_hhmm(&self.retry_until).is_none() {
            return Err(AppError::Config(
                "tasks.live_medal.retry_until 必须是 HH:MM（00:00–23:59）".into(),
            ));
        }
        parse_extra_run_times(&self.extra_run_times)?;
        Ok(())
    }
}

/// 大会员大积分签到任务。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct VipSignTaskSettings {
    pub enabled: bool,
}

impl Default for VipSignTaskSettings {
    fn default() -> Self {
        Self { enabled: true }
    }
}

/// 大会员权益领取任务。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct VipPrivilegeTaskSettings {
    pub enabled: bool,
}

impl Default for VipPrivilegeTaskSettings {
    fn default() -> Self {
        Self { enabled: true }
    }
}

/// 漫画签到任务。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct MangaTaskSettings {
    pub enabled: bool,
}

impl Default for MangaTaskSettings {
    fn default() -> Self {
        Self { enabled: true }
    }
}

/// 银瓜子换硬币任务。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Silver2CoinTaskSettings {
    pub enabled: bool,
}

impl Default for Silver2CoinTaskSettings {
    fn default() -> Self {
        Self { enabled: true }
    }
}

/// 批量取关任务（默认关，仅手动运行）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct UnfollowTaskSettings {
    pub enabled: bool,
    /// 逗号分隔的 mid 列表；留空则永不执行
    pub uids: String,
}

impl Default for UnfollowTaskSettings {
    /// 注意：`enabled` 默认为 `false`（破坏性任务），不能 derive。
    fn default() -> Self {
        Self {
            enabled: false,
            uids: String::new(),
        }
    }
}

/// B 币券充电任务（默认关；没有可用券就跳过）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ChargeTaskSettings {
    pub enabled: bool,
    /// 充电对象 UP 主 mid；0 表示不执行
    pub up_mid: u64,
    /// 每次充电贝壳数（2..=9999）
    pub bp_num: u32,
}

impl Default for ChargeTaskSettings {
    fn default() -> Self {
        Self {
            enabled: false,
            up_mid: 0,
            bp_num: 5,
        }
    }
}

/// 所有任务的设置集合。每个字段对应一个独立的任务页面。
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct TasksConfig {
    pub daily: DailyTaskSettings,
    pub live_medal: LiveMedalTaskSettings,
    pub vip_sign: VipSignTaskSettings,
    pub vip_privilege: VipPrivilegeTaskSettings,
    pub manga: MangaTaskSettings,
    pub silver2coin: Silver2CoinTaskSettings,
    pub unfollow: UnfollowTaskSettings,
    pub charge: ChargeTaskSettings,
}

impl TasksConfig {
    /// 兼容旧调用方的扁平视图（调度器构造 RunConfig 时使用）。
    /// 这是「把嵌套结构压平」，不是 Default 语义，因此不能用 derive。
    #[allow(clippy::derivable_impls)]
    pub fn switches(&self) -> crate::config::TaskSwitches {
        TaskSwitches {
            login_check: self.daily.login_check,
            watch: self.daily.watch,
            share: self.daily.share,
            coin: self.daily.coin,
            live_medal: self.live_medal.enabled,
            vip_sign: self.vip_sign.enabled,
            manga_sign: self.manga.enabled,
            vip_privilege: self.vip_privilege.enabled,
            silver2coin: self.silver2coin.enabled,
            unfollow: self.unfollow.enabled,
            charge: self.charge.enabled,
        }
    }
}

/// 扁平任务开关（内部使用，保持执行器签名稳定）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TaskSwitches {
    pub login_check: bool,
    pub watch: bool,
    pub share: bool,
    pub coin: bool,
    pub live_medal: bool,
    pub vip_sign: bool,
    pub manga_sign: bool,
    pub vip_privilege: bool,
    pub silver2coin: bool,
    pub unfollow: bool,
    pub charge: bool,
}

/// WebUI 相关设置。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct WebConfig {
    /// 监听地址（host:port）
    pub bind: String,
    /// 可选的 WebUI 访问令牌；留空表示不校验（仅建议本机使用）
    pub token: String,
    /// 是否允许外部通过 HTTP API（Bearer / X-Webui-Token）访问；
    /// 开启前必须配置非空的 `token`。关闭时仅浏览器登录会话可访问 `/api`。
    pub api_enabled: bool,
}

impl Default for WebConfig {
    fn default() -> Self {
        Self {
            bind: format!("0.0.0.0:{DEFAULT_PORT}"),
            token: String::new(),
            api_enabled: false,
        }
    }
}

/// MCP 服务设置（HTTP `/mcp`）。
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct McpConfig {
    /// 是否启用 `/mcp` 端点；开启前必须设置 WEBUI_TOKEN。
    pub enabled: bool,
    /// 允许运行单个 / 全部账号的任务。
    pub allow_run_tasks: bool,
    /// 允许修改任务配置。
    pub allow_task_config: bool,
    /// 允许启用 / 禁用账号。
    pub allow_account_toggle: bool,
    /// 允许删除账号（不可撤销）。
    pub allow_delete_account: bool,
}

/// 调度设置。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ScheduleConfig {
    pub enabled: bool,
    pub cron: String,
    pub max_concurrency: u32,
    /// 账号整体失败后最多重试几次（0 = 不重试，上限见 [`MAX_RETRIES_LIMIT`]）。
    /// 只对 `failed` 生效：`relogin` 重试没有意义，直接返回。
    pub max_retries: u32,
}

/// `schedule.max_retries` 的上限。重试是给偶发网络抖动用的，
/// 不允许调大到这里之外——否则一次定时任务可能拖很久，还会加重风控风险。
pub const MAX_RETRIES_LIMIT: u32 = 3;

impl Default for ScheduleConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            cron: "0 9 * * *".to_string(),
            max_concurrency: 1,
            max_retries: 0,
        }
    }
}

/// 网络 / 请求节奏设置。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct NetworkConfig {
    pub delay_min_secs: u64,
    pub delay_max_secs: u64,
    pub base_url: String,
    pub live_base_url: String,
    pub manga_base_url: String,
    pub passport_base_url: String,
}

impl Default for NetworkConfig {
    fn default() -> Self {
        Self {
            delay_min_secs: 3,
            delay_max_secs: 10,
            base_url: "https://api.bilibili.com".to_string(),
            live_base_url: crate::bilibili::DEFAULT_LIVE_BASE_URL.to_string(),
            manga_base_url: crate::bilibili::DEFAULT_MANGA_BASE_URL.to_string(),
            passport_base_url: crate::bilibili::DEFAULT_PASSPORT_BASE_URL.to_string(),
        }
    }
}

/// 推送设置。
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct NotifyConfig {
    /// 逗号分隔的渠道名
    pub channels: String,
    pub telegram_bot_token: String,
    pub telegram_chat_id: String,
    pub wecom_webhook: String,
    pub dingtalk_webhook: String,
    pub bark_url: String,
    pub pushplus_token: String,
    pub serverchan_sendkey: String,
    pub webhook_url: String,
    /// 自定义 Webhook 的校验 token（非空时带 `Authorization: Bearer`）
    pub webhook_token: String,
    /// Milky 协议端地址，如 http://127.0.0.1:3000
    pub milky_url: String,
    /// Milky access_token，可留空
    pub milky_token: String,
    /// Milky 群号（与 milky_user_id 二选一）
    pub milky_group_id: String,
    /// Milky 好友 QQ 号（与 milky_group_id 二选一）
    pub milky_user_id: String,
}

/// 完整配置（= `config.toml` 的内容）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub timezone: String,
    pub web: WebConfig,
    pub schedule: ScheduleConfig,
    pub network: NetworkConfig,
    pub tasks: TasksConfig,
    pub notify: NotifyConfig,
    pub mcp: McpConfig,
    /// 由环境变量注入，不写回 `config.toml`
    #[serde(skip)]
    pub encryption_key_hex: String,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            timezone: "Asia/Shanghai".to_string(),
            web: WebConfig::default(),
            schedule: ScheduleConfig::default(),
            network: NetworkConfig::default(),
            tasks: TasksConfig::default(),
            notify: NotifyConfig::default(),
            mcp: McpConfig::default(),
            encryption_key_hex: String::new(),
        }
    }
}

const MIN_WEBUI_TOKEN_LEN: usize = 8;

impl Settings {
    /// 读取配置：`config.toml`（不存在则自动写入默认配置）+ 环境变量覆盖。
    ///
    /// 加密密钥优先取 `ENCRYPTION_KEY`；否则读取或自动生成数据库同目录的 `encryption.key`。
    pub fn load() -> AppResult<Self> {
        let path = config_path();
        let mut settings = if path.exists() {
            let raw = std::fs::read_to_string(&path).map_err(|e| {
                AppError::Config(format!("读取配置文件 {} 失败：{e}", path.display()))
            })?;
            toml::from_str(&raw).map_err(|e| {
                AppError::Config(format!("配置文件 {} 格式错误：{e}", path.display()))
            })?
        } else {
            // 首次启动：把默认配置落盘，之后用户可以直接编辑或由 WebUI 保存。
            // 在应用环境变量覆盖之前写入，避免把 WEBUI_TOKEN 等秘密写进配置文件。
            let defaults = Settings::default();
            match defaults.save_to(&path) {
                Ok(()) => tracing::info!(path = %path.display(), "未找到配置文件，已生成默认配置"),
                Err(err) => tracing::warn!(
                    path = %path.display(),
                    %err,
                    "自动生成配置文件失败，将使用内置默认值运行"
                ),
            }
            defaults
        };
        settings.apply_env_overrides()?;
        settings.ensure_encryption_key()?;
        settings.validate()?;
        Ok(settings)
    }

    /// 从环境变量构造（测试与容器内使用）。不读文件。
    pub fn from_env() -> AppResult<Self> {
        let mut settings = Settings::default();
        settings.apply_env_overrides()?;
        settings.validate()?;
        Ok(settings)
    }

    /// 环境变量覆盖：只覆盖 Docker 部署真正需要的少数几项。
    fn apply_env_overrides(&mut self) -> AppResult<()> {
        if let Some(v) = env_str("ENCRYPTION_KEY")? {
            self.encryption_key_hex = v;
        }
        if let Some(v) = env_str("WEBUI_TOKEN")? {
            self.web.token = v;
        }
        if let Some(v) = env_str("BIND_ADDR")? {
            self.web.bind = v;
        }
        if let Some(v) = env_u64("PORT")? {
            let host = self
                .web
                .bind
                .rsplit_once(':')
                .map(|(h, _)| h.to_string())
                .unwrap_or_else(|| "0.0.0.0".to_string());
            self.web.bind = format!("{host}:{v}");
        }
        if let Some(v) = env_str("TZ")? {
            self.timezone = v;
        }
        // 注意：CONFIG_FILE 决定配置文件位置，由 config_path() 统一处理，
        // 不能放在这里被覆盖逻辑吞掉，否则「读 A 写 B」。
        Ok(())
    }

    /// 写回 `config.toml`（WebUI 设置页保存时调用）。不含密钥。
    pub fn save(&self) -> AppResult<()> {
        self.save_to(&config_path())
    }

    fn save_to(&self, path: &std::path::Path) -> AppResult<()> {
        let body = toml::to_string_pretty(self)
            .map_err(|e| AppError::Config(format!("序列化配置失败：{e}")))?;
        let header = "# bili-routine-rs 配置文件（WebUI 保存会覆盖本文件）\n\
                      # 数据目录固定为同级的 data/（数据库 bili.db 与密钥 encryption.key）。\n\
                      # Cookie 加密密钥不在本文件里，也可用环境变量 ENCRYPTION_KEY 覆盖。\n\n";
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                std::fs::create_dir_all(parent).ok();
            }
        }
        std::fs::write(path, format!("{header}{body}"))
            .map_err(|e| AppError::Config(format!("写入 {} 失败：{e}", path.display())))
    }

    /// 数据库文件路径：固定为数据目录下的 `bili.db`。
    pub fn db_path(&self) -> PathBuf {
        data_dir().join(DB_FILE_NAME)
    }

    /// 加密密钥文件路径：与数据库放在同一目录，方便一起备份。
    pub fn encryption_key_path(&self) -> PathBuf {
        data_dir().join("encryption.key")
    }

    /// 确保有可用的 Cookie 加密密钥：
    /// 1. `ENCRYPTION_KEY` 环境变量优先（不读写密钥文件）；
    /// 2. 否则读取数据库同目录的 `encryption.key`；
    /// 3. 文件不存在时自动生成并写入（Unix 权限 0600）。
    fn ensure_encryption_key(&mut self) -> AppResult<()> {
        if !self.encryption_key_hex.trim().is_empty() {
            return Ok(());
        }
        let path = self.encryption_key_path();
        if path.exists() {
            let raw = std::fs::read_to_string(&path).map_err(|e| {
                AppError::Config(format!("读取密钥文件 {} 失败：{e}", path.display()))
            })?;
            let key = raw.trim();
            if key.len() != 64 || !key.chars().all(|c| c.is_ascii_hexdigit()) {
                return Err(AppError::Config(format!(
                    "密钥文件 {} 内容无效（应为 64 位十六进制）。可删除该文件重新生成（已保存的 Cookie 将无法解密），或改用 ENCRYPTION_KEY 环境变量",
                    path.display()
                )));
            }
            self.encryption_key_hex = key.to_string();
            return Ok(());
        }
        let key = crate::crypto::generate_hex_key();
        write_private_key_file(&path, &key)?;
        tracing::info!(path = %path.display(), "首次启动已自动生成 Cookie 加密密钥，请与数据库一起备份");
        self.encryption_key_hex = key;
        Ok(())
    }

    pub fn tz(&self) -> AppResult<Tz> {
        parse_tz(&self.timezone)
    }

    pub fn delay(&self) -> DelayRange {
        DelayRange::from_secs(self.network.delay_min_secs, self.network.delay_max_secs)
    }

    pub fn db_path_display(&self) -> String {
        self.db_path().display().to_string()
    }

    /// 是否启用了 WebUI 令牌校验。
    pub fn token_required(&self) -> bool {
        !self.web.token.trim().is_empty()
    }

    pub fn validate(&self) -> AppResult<()> {
        if self.encryption_key_hex.trim().is_empty() {
            return Err(AppError::Config(
                "缺少加密密钥：请设置环境变量 ENCRYPTION_KEY，或确保数据库目录可写以自动生成 encryption.key"
                    .into(),
            ));
        }
        crate::crypto::CryptoKey::from_hex(&self.encryption_key_hex)?;

        if self.token_required() && self.web.token.trim().len() < MIN_WEBUI_TOKEN_LEN {
            return Err(AppError::Config(format!(
                "WEBUI_TOKEN 太短，至少需要 {MIN_WEBUI_TOKEN_LEN} 个字符（不配置则关闭校验）"
            )));
        }
        if self.web.api_enabled && !self.token_required() {
            return Err(AppError::Config(
                "启用 HTTP API 前必须设置 WEBUI_TOKEN（至少 8 个字符）".into(),
            ));
        }
        if self.mcp.enabled && !self.token_required() {
            return Err(AppError::Config(
                "启用 MCP 服务前必须设置 WEBUI_TOKEN（至少 8 个字符）".into(),
            ));
        }
        if !self.web.bind.contains(':') {
            return Err(AppError::Config(
                "web.bind 必须是 host:port 形式，如 0.0.0.0:23386".into(),
            ));
        }
        if let Some(port) = self.web.bind.rsplit_once(':').map(|(_, p)| p) {
            if port.parse::<u16>().is_err() {
                return Err(AppError::Config(format!("web.bind 端口无效：{port}")));
            }
        }
        if self.schedule.cron.split_whitespace().count() != 5 {
            return Err(AppError::Config(
                "schedule.cron 必须是 5 段 Cron 表达式（分 时 日 月 星期）".into(),
            ));
        }
        if !(1..=8).contains(&self.schedule.max_concurrency) {
            return Err(AppError::Config(
                "schedule.max_concurrency 必须在 1..=8 之间".into(),
            ));
        }
        if self.schedule.max_retries > MAX_RETRIES_LIMIT {
            return Err(AppError::Config(format!(
                "schedule.max_retries 必须在 0..={MAX_RETRIES_LIMIT} 之间"
            )));
        }
        if self.network.delay_min_secs > self.network.delay_max_secs {
            return Err(AppError::Config(
                "network.delay_min_secs 不能大于 delay_max_secs".into(),
            ));
        }
        for (label, url) in [
            ("network.base_url", &self.network.base_url),
            ("network.live_base_url", &self.network.live_base_url),
            ("network.manga_base_url", &self.network.manga_base_url),
            ("network.passport_base_url", &self.network.passport_base_url),
        ] {
            if !url.starts_with("http") {
                return Err(AppError::Config(format!("{label} 必须是 http(s) 地址")));
            }
        }
        if self.tasks.charge.bp_num < 2 || self.tasks.charge.bp_num > 9999 {
            return Err(AppError::Config(
                "tasks.charge.bp_num 必须在 2..=9999 之间".into(),
            ));
        }
        if self.tasks.daily.coin_max_count > MAX_DAILY_COINS {
            return Err(AppError::Config(format!(
                "tasks.daily.coin_max_count 必须在 0..={MAX_DAILY_COINS} 之间"
            )));
        }
        let video_bvid = self.tasks.daily.video_bvid.trim();
        if !video_bvid.is_empty() && !crate::bilibili::bvid::is_valid_bvid(video_bvid) {
            return Err(AppError::Config(
                "tasks.daily.video_bvid 必须是 BV 号，如 BV1bT421e7zF".into(),
            ));
        }
        self.tasks.live_medal.validate()?;
        Ok(())
    }
}

/// 配置文件路径：`CONFIG_FILE` 环境变量优先，否则工作目录下的 `config/config.toml`。
pub fn config_path() -> PathBuf {
    match std::env::var("CONFIG_FILE") {
        Ok(v) if !v.trim().is_empty() => PathBuf::from(v),
        _ => PathBuf::from(DEFAULT_CONFIG_FILE),
    }
}

/// 数据目录：固定为配置文件所在目录的同级 `data/`，不提供配置项修改。
///
/// 默认 `config/config.toml` → `data/`；容器内 `/config/config.toml` → `/data/`。
pub fn data_dir() -> PathBuf {
    let config = config_path();
    let config_dir = config.parent().filter(|p| !p.as_os_str().is_empty());
    match config_dir {
        Some(dir) => match dir.parent() {
            Some(base) if !base.as_os_str().is_empty() => base.join(DATA_DIR),
            _ => PathBuf::from(DATA_DIR),
        },
        None => PathBuf::from(DATA_DIR),
    }
}

/// 写入仅当前用户可读写的密钥文件（Unix 下权限 0600）。
fn write_private_key_file(path: &std::path::Path, key: &str) -> AppResult<()> {
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent).map_err(|e| {
                AppError::Config(format!("创建密钥目录 {} 失败：{e}", parent.display()))
            })?;
        }
    }
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options.open(path).map_err(|e| {
        AppError::Config(format!(
            "写入密钥文件 {} 失败：{e}。可设置 ENCRYPTION_KEY 环境变量，或确保数据目录可写",
            path.display()
        ))
    })?;
    use std::io::Write;
    file.write_all(key.as_bytes())
        .and_then(|_| file.write_all(b"\n"))
        .map_err(|e| AppError::Config(format!("写入密钥文件 {} 失败：{e}", path.display())))
}

pub fn parse_tz(value: &str) -> AppResult<Tz> {
    value.trim().parse::<Tz>().map_err(|_| {
        AppError::Config(format!(
            "无法识别时区 `{value}`，请使用 IANA 名称，如 Asia/Shanghai"
        ))
    })
}

fn env_str(name: &str) -> AppResult<Option<String>> {
    match std::env::var(name) {
        Ok(v) if v.trim().is_empty() => Ok(None),
        Ok(v) => Ok(Some(v.trim().to_string())),
        Err(std::env::VarError::NotPresent) => Ok(None),
        Err(std::env::VarError::NotUnicode(_)) => {
            Err(AppError::Config(format!("环境变量 {name} 不是合法 UTF-8")))
        }
    }
}

fn env_u64(name: &str) -> AppResult<Option<u64>> {
    match env_str(name)? {
        None => Ok(None),
        Some(raw) => raw
            .parse::<u64>()
            .map(Some)
            .map_err(|_| AppError::Config(format!("环境变量 {name} 必须是正整数"))),
    }
}

/// 供测试使用：把一份配置序列化成 TOML 再解析回来，验证往返一致。
pub fn roundtrip_toml(settings: &Settings) -> AppResult<Settings> {
    let body = toml::to_string_pretty(settings)
        .map_err(|e| AppError::Config(format!("序列化失败：{e}")))?;
    toml::from_str(&body).map_err(|e| AppError::Config(format!("解析失败：{e}")))
}

/// 供测试使用：从 TOML 文本解析。
pub fn parse_toml(raw: &str) -> AppResult<Settings> {
    toml::from_str(raw).map_err(|e| AppError::Config(format!("配置格式错误：{e}")))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn valid() -> Settings {
        Settings {
            encryption_key_hex: "ab".repeat(32),
            ..Settings::default()
        }
    }

    #[test]
    fn defaults_use_port_23386_and_no_token() {
        let s = Settings::default();
        assert_eq!(s.web.bind, "0.0.0.0:23386");
        assert!(s.web.token.is_empty());
        assert!(!s.token_required());
        assert!(!s.web.api_enabled);
        assert!(s.db_path().ends_with("data/bili.db"));
    }

    #[test]
    fn token_is_optional_but_validated_when_set() {
        let mut s = valid();
        assert!(s.validate().is_ok(), "不配 token 应允许启动");

        s.web.token = "short".into();
        assert!(s.validate().is_err(), "过短的 token 应拒绝");

        s.web.token = "long-enough-token".into();
        assert!(s.validate().is_ok());
        assert!(s.token_required());
    }

    #[test]
    fn api_enabled_requires_token() {
        let mut s = valid();
        s.web.api_enabled = true;
        assert!(s.validate().is_err(), "没有令牌时不允许开启 API");

        s.web.token = "long-enough-token".into();
        assert!(s.validate().is_ok());
    }

    #[test]
    fn mcp_enabled_requires_token() {
        let mut s = valid();
        s.mcp.enabled = true;
        assert!(s.validate().is_err(), "没有令牌时不允许开启 MCP");

        s.web.token = "long-enough-token".into();
        assert!(s.validate().is_ok());
    }

    #[test]
    fn requires_encryption_key() {
        let s = Settings::default();
        assert!(s.validate().is_err());
        assert!(valid().validate().is_ok());
    }

    #[test]
    fn port_is_customizable() {
        let mut s = valid();
        s.web.bind = "127.0.0.1:18080".into();
        assert!(s.validate().is_ok());

        s.web.bind = "no-port".into();
        assert!(s.validate().is_err());
    }

    #[test]
    fn toml_roundtrip_preserves_everything() {
        let mut s = valid();
        s.tasks.charge.enabled = true;
        s.tasks.charge.up_mid = 42;
        s.tasks.unfollow.uids = "1,2,3".into();
        s.web.token = "custom-token-value".into();
        s.web.api_enabled = true;
        s.schedule.cron = "30 7 * * *".into();

        let back = roundtrip_toml(&s).expect("roundtrip");
        assert_eq!(back.web.token, "custom-token-value");
        assert!(back.web.api_enabled);
        assert_eq!(back.schedule.cron, "30 7 * * *");
        assert!(back.tasks.charge.enabled);
        assert_eq!(back.tasks.charge.up_mid, 42);
        assert_eq!(back.tasks.unfollow.uids, "1,2,3");
        // 密钥不参与序列化
        assert!(back.encryption_key_hex.is_empty());
    }

    #[test]
    fn parses_partial_toml_with_defaults() {
        let raw = r#"
[web]
bind = "127.0.0.1:24000"
token = "my-secret-token"

[tasks.daily]
watch_duration_secs = 600
"#;
        let s = parse_toml(raw).expect("parse");
        assert_eq!(s.web.bind, "127.0.0.1:24000");
        assert_eq!(s.web.token, "my-secret-token");
        assert!(!s.web.api_enabled);
        assert_eq!(s.tasks.daily.watch_duration_secs, 600);
        // 未写的字段走默认
        assert_eq!(s.tasks.daily.watch_step_secs, 15);
        assert!(s.tasks.manga.enabled);
        assert!(!s.tasks.charge.enabled);
    }

    #[test]
    fn delay_range_normalizes_and_samples() {
        let r = DelayRange::from_secs(10, 3);
        assert_eq!(r, DelayRange::from_secs(3, 10));
        for _ in 0..64 {
            let v = r.sample_ms();
            assert!((3_000..=10_000).contains(&v));
        }
        assert_eq!(DelayRange::from_secs(5, 5).sample_ms(), 5_000);
    }

    #[test]
    fn rejects_bad_values() {
        let mut s = valid();
        s.schedule.cron = "0 9 * *".into();
        assert!(s.validate().is_err());

        let mut s = valid();
        s.schedule.max_concurrency = 0;
        assert!(s.validate().is_err());

        let mut s = valid();
        s.schedule.max_retries = MAX_RETRIES_LIMIT + 1;
        assert!(s.validate().is_err());

        let mut s = valid();
        s.network.delay_min_secs = 20;
        s.network.delay_max_secs = 10;
        assert!(s.validate().is_err());

        let mut s = valid();
        s.tasks.charge.bp_num = 1;
        assert!(s.validate().is_err());

        let mut s = valid();
        s.tasks.daily.coin_max_count = MAX_DAILY_COINS + 1;
        assert!(s.validate().is_err());
    }

    #[test]
    fn daily_coin_max_defaults_to_five_and_old_keep_key_is_ignored() {
        assert_eq!(DailyTaskSettings::default().coin_max_count, 5);
        for value in 0..=MAX_DAILY_COINS {
            let mut s = valid();
            s.tasks.daily.coin_max_count = value;
            assert!(s.validate().is_ok(), "coin_max_count={value} 应合法");
        }
        // 旧配置没有这个键时回落到默认 5；已删除的 coin_keep_count 作为未知键被忽略
        let legacy = "[tasks.daily]\ncoin_keep_count = 2\n";
        let parsed = parse_toml(legacy).expect("parse legacy");
        assert_eq!(parsed.tasks.daily.coin_max_count, 5);
    }

    #[test]
    fn video_bvid_defaults_to_empty_and_old_keys_are_ignored() {
        assert!(DailyTaskSettings::default().video_bvid.is_empty());
        let parsed = parse_toml("[tasks.daily]\nvideo_bvid = \"BV1xx411c7mD\"\n").expect("parse");
        assert_eq!(parsed.tasks.daily.video_bvid, "BV1xx411c7mD");
        // 旧键 share_aid / 未发布的 share_bvid 都是未知字段，忽略后回落空值（未配置）
        for legacy in [
            "[tasks.daily]\nshare_aid = 1705676063\n",
            "[tasks.daily]\nshare_bvid = \"BV1xx411c7mD\"\n",
        ] {
            let parsed = parse_toml(legacy).expect("parse legacy");
            assert!(parsed.tasks.daily.video_bvid.is_empty());
        }
    }

    #[test]
    fn video_bvid_must_be_a_valid_bv_id() {
        let mut s = valid();
        s.tasks.daily.video_bvid = "BV1xx411c7mD".to_string();
        assert!(s.validate().is_ok());
        // 留空表示未配置，允许启动（观看/分享运行时会跳过）
        s.tasks.daily.video_bvid = String::new();
        assert!(s.validate().is_ok());
        for bad in ["1705676063", "av1705676063", "BV1xx411c7m", "BV1xx411c7m!"] {
            let mut s = valid();
            s.tasks.daily.video_bvid = bad.to_string();
            assert!(s.validate().is_err(), "{bad:?} 应被拒绝");
        }
    }

    #[test]
    fn max_retries_defaults_to_zero_and_accepts_the_whole_range() {
        assert_eq!(ScheduleConfig::default().max_retries, 0);
        for value in 0..=MAX_RETRIES_LIMIT {
            let mut s = valid();
            s.schedule.max_retries = value;
            assert!(s.validate().is_ok(), "max_retries={value} 应合法");
        }
    }

    #[test]
    fn max_retries_survives_toml_roundtrip_and_old_files_use_default() {
        let mut s = valid();
        s.schedule.max_retries = 2;
        let back = roundtrip_toml(&s).expect("roundtrip");
        assert_eq!(back.schedule.max_retries, 2);

        // 老配置里没有这个键时回落默认值 0，不影响已有部署
        let raw = "[schedule]\ncron = \"0 9 * * *\"\nmax_concurrency = 2\n";
        let parsed = parse_toml(raw).expect("parse legacy");
        assert_eq!(parsed.schedule.max_retries, 0);
        assert_eq!(parsed.schedule.max_concurrency, 2);
    }

    #[test]
    fn live_medal_retry_settings_validate_and_parse() {
        let mut s = valid();
        assert_eq!(s.tasks.live_medal.retry_interval_mins, 20);
        assert_eq!(s.tasks.live_medal.retry_until, "23:30");
        assert!(s.tasks.live_medal.danmaku_only_when_offline);
        assert!(s.tasks.live_medal.retry_enabled);
        assert!(s.tasks.live_medal.extra_runs_enabled);
        assert!(s.validate().is_ok());

        s.tasks.live_medal.retry_interval_mins = 4;
        assert!(s.validate().is_err());
        s.tasks.live_medal.retry_interval_mins = 20;
        s.tasks.live_medal.retry_until = "24:00".into();
        assert!(s.validate().is_err());
        s.tasks.live_medal.retry_until = "23:30".into();
        s.tasks.live_medal.extra_run_times = "10:00,25:00".into();
        assert!(s.validate().is_err());
        s.tasks.live_medal.extra_run_times = "10:00,15:00".into();
        assert!(s.validate().is_ok());
    }

    #[test]
    fn extra_run_times_parse_common_separators() {
        assert_eq!(
            parse_extra_run_times("10:00,15:00; 20:00  22:00").expect("parse"),
            vec![(10, 0), (15, 0), (20, 0), (22, 0)]
        );
        assert!(parse_extra_run_times("").expect("empty").is_empty());
        assert!(parse_extra_run_times("10:00,10:00").is_err());
        assert!(parse_extra_run_times("9:00").is_err());
    }

    #[test]
    fn parses_timezone() {
        assert_eq!(
            parse_tz("Asia/Shanghai").unwrap(),
            chrono_tz::Asia::Shanghai
        );
        assert!(parse_tz("Mars/Olympus").is_err());
    }
}
