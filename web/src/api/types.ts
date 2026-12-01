/**
 * 与 Rust 后端一一对应的类型。
 *
 * 每个类型都标注了来源文件，改后端时请同步改这里。
 * 约定：
 * * Rust 的 `Option<T>` → `T | null` / `T | undefined`（serde 输出 `null`，跳过序列化时缺字段）
 * * Rust 的 `i64` / `u64` → `number`（B 站 mid 与 aid 均在 2^53 以内）
 * * 时间一律是 RFC3339 字符串（`chrono::DateTime<Utc>` 的 serde 默认格式）
 */

// ------------------------------------------------------------------ 通用

/**
 * 成功响应：`src/web/api/mod.rs` 的 `ApiOk<T>`。
 * 注意后端 `ApiOk` 的外层字段只有 `ok` 与 `data`。
 */
export interface ApiOk<T> {
  ok: true;
  data: T;
}

/**
 * 失败响应：`src/web/api/mod.rs` 的 `ApiErr`。
 *
 * **与任务描述里的 `{ok:false,error:{code,message}}` 不同**：后端实际是扁平结构
 * `{ok:false, code, error}`，`error` 是可直接展示的中文文案（String）。
 */
export interface ApiErr {
  ok: false;
  code: ApiErrorCode | string;
  error: string;
}

/** `src/error.rs` 的 `AppError::code()`。UI 据此判断分支，不要匹配中文文案。 */
export type ApiErrorCode =
  | 'config_error'
  | 'unauthorized'
  | 'forbidden'
  | 'bad_request'
  | 'not_found'
  | 'conflict'
  | 'storage_error'
  | 'crypto_error'
  | 'upstream_error'
  | 'relogin_required'
  | 'not_implemented';

// ------------------------------------------------------------------ 健康检查

/** `src/web/api/health.rs` 的 `HealthReport`。注意：**没有**包在 `{ok,data}` 里。 */
export interface HealthReport {
  status: 'ok' | 'degraded';
  version: string;
  uptime_secs: number;
  db: DbHealth;
  scheduler: SchedulerHealth;
}

export interface DbHealth {
  ok: boolean;
  schema_version: number;
  error?: string;
}

export interface SchedulerHealth {
  enabled: boolean;
  running_accounts: number;
}

/** `src/web/api/health.rs` 的 `VersionInfo`。同样不包 `{ok,data}`。 */
export interface VersionInfo {
  name: string;
  version: string;
  license: string;
  source: string;
}

// ------------------------------------------------------------------ 账号

/** `src/store/account.rs` 的 `AccountStatus`。 */
export type AccountStatus = 'success' | 'partial' | 'failed' | 'relogin';

/** `src/store/account.rs` 的 `Account`（Cookie 字段被 skip_serializing，不会出现）。 */
export interface Account {
  id: number;
  name: string;
  uid: string;
  enabled: boolean;
  note: string;
  created_at: string;
  updated_at: string;
  last_run_at: string | null;
  last_status: AccountStatus | null;
  last_message: string | null;
}

/** `src/store/account.rs` 的 `AccountPatch`：省略字段 = 不修改。 */
export interface AccountPatch {
  name?: string;
  enabled?: boolean;
  note?: string;
  /** 传空字符串表示清空 Cookie */
  cookie?: string;
}

/** `POST /api/accounts` 的 body：`src/web/api/accounts.rs` 的 `CreateAccountRequest`。 */
export interface CreateAccountRequest {
  /** 用户粘贴的 Cookie 头（`a=b; c=d`）。与 `qrcode_key` 至少给一个。 */
  cookie?: string;
  /** 扫码成功后由 `/api/login/poll` 返回的一次性 key */
  qrcode_key?: string;
  name?: string;
}

/** `GET /api/accounts` 的 data。 */
export interface AccountListData {
  accounts: Account[];
}

/** `POST /api/accounts` 的 data（201 = 新建，200 = 已存在被更新）。 */
export interface CreateAccountData {
  account: Account;
  created: boolean;
}

/** `PATCH /api/accounts/:id` 的 data。 */
export interface AccountUpdateData {
  account: Account;
}

/** `DELETE /api/accounts/:id` 的 data。 */
export interface AccountDeleteData {
  deleted: number;
}

/** `src/scheduler/runner.rs` 的 `RunHandle`。 */
export interface RunHandle {
  account_id: number;
  accepted: boolean;
  message: string;
}

/**
 * `POST /api/accounts/:id/run` 的 data：
 * 单账号返回 `RunHandle`，`id=0 && all=true` 时返回 `{accepted, scope:"all"}`。
 */
export type RunAccountData =
  | RunHandle
  | { accepted: boolean; scope: 'all' };

// ------------------------------------------------------------------ 扫码登录

/** `GET /api/login/qrcode` 的 data。 */
export interface QrCodeData {
  qrcode_key: string;
  /** 二维码内容（B 站返回的 url 字段） */
  url: string;
  /** 内联 SVG，可直接 dangerouslySetInnerHTML 或转 Blob URL */
  svg: string;
  expires_in: number;
}

/** `GET /api/login/poll` 的 data。`state` 为 `success` 时才有 `uname` / `mid` / `qrcode_key`。 */
export interface QrPollData {
  state: 'waiting' | 'scanned' | 'expired' | 'success';
  /** 仅 success 时存在 */
  uname?: string;
  /** 仅 success 时存在 */
  mid?: number;
  /** 仅 success 时存在，回传 `POST /api/accounts` 用 */
  qrcode_key?: string;
}

// ------------------------------------------------------------------ 日志

/** 日志级别：`src/store/logs.rs` 的 `LogLevel`。 */
export type LogLevel = 'success' | 'failed' | 'skipped' | 'info';

/** `src/store/logs.rs` 的 `LogEntry`（`account_name` 由联表补充）。 */
export interface LogEntry {
  id: number;
  account_id: number | null;
  account_name: string | null;
  task_type: string;
  /** `LogLevel` 的四个取值。后端见 `src/store/logs.rs` 的 `LogLevel`。 */
  status: LogLevel;
  message: string;
  created_at: string;
}

/** `GET /api/logs/recent?limit=` 的 data。 */
export interface RecentLogsData {
  logs: LogEntry[];
}

// ------------------------------------------------------------------ SSE

/**
 * SSE 事件类别：`src/scheduler/event.rs` 的 `EventKind`。
 * 既是 `event:` 字段的值，也是 payload 里的 `kind`。
 */
export type EventKind =
  | 'task_log'
  | 'run_started'
  | 'run_finished'
  | 'scheduler_changed'
  | 'error';

/** `src/scheduler/event.rs` 的 `LogEvent`。 */
export interface LogEvent {
  account_id: number | null;
  task_type: string;
  /** 取值同 `LogLevel` */
  status: string;
  message: string;
}

/**
 * SSE `data:` 的 JSON 内容：`src/scheduler/event.rs` 的 `EventEnvelope`。
 *
 * 注意 `src/web/sse.rs` 的注释写着「data 为 JSON 字符串」，实际是**对象**。
 * 另外 `EventSource` 收不到自定义响应头，`Last-Event-ID` 也没有用到 —— 断开重连会丢事件。
 */
export interface EventEnvelope {
  kind: EventKind | (string & {});
  message: string;
  log?: LogEvent;
}

// ------------------------------------------------------------------ 任务状态

/** `src/scheduler/runner.rs` 的 `SchedulerStatus`。 */
export interface SchedulerStatus {
  enabled: boolean;
  cron: string;
  timezone: string;
  next_run: string | null;
  running_accounts: number[];
}

/** `src/web/api/tasks.rs` 的 `AccountTaskStatus`。 */
export interface AccountTaskStatus {
  account_id: number;
  name: string;
  enabled: boolean;
  running: boolean;
  login_check: boolean;
  watch: boolean;
  share: boolean;
  coin: boolean;
  live_medal: boolean;
  live_sign: boolean;
  last_status: AccountStatus | null;
  last_run_at: string | null;
}

/** `GET /api/tasks/status` 的 data。 */
export interface TasksStatusData {
  scheduler: SchedulerStatus;
  accounts: AccountTaskStatus[];
}

// ------------------------------------------------------------------ 任务配置

/** `src/config.rs` 的任务 id 全集（= `TasksConfig` 的字段名）。 */
export const TASK_IDS = [
  'daily',
  'live_medal',
  'live_sign',
  'live_danmaku',
  'vip_sign',
  'vip_privilege',
  'manga',
  'silver2coin',
  'unfollow',
  'charge',
] as const;

export type TaskId = (typeof TASK_IDS)[number];

/** `src/config.rs` 的 `DailyTaskSettings`。 */
export interface DailyTaskSettings {
  enabled: boolean;
  login_check: boolean;
  watch: boolean;
  share: boolean;
  coin: boolean;
  watch_duration_secs: number;
  watch_step_secs: number;
  watch_max_steps: number;
  share_aid: number;
  coin_keep_count: number;
}

/** `src/config.rs` 的 `LiveMedalTaskSettings`（`max_light` 为 0 表示全部）。 */
export interface LiveMedalTaskSettings {
  enabled: boolean;
  max_light: number;
}

/** `src/config.rs` 的 `LiveSignTaskSettings`。 */
export interface LiveSignTaskSettings {
  enabled: boolean;
}

/** `src/config.rs` 的 `LiveSignTaskSettings` 的别名，便于页面按任务 id 取名。 */
export type LiveSignTaskConfig = LiveSignTaskSettings;

/** `src/config.rs` 的 `DanmakuTaskSettings`。 */
export interface DanmakuTaskSettings {
  enabled: boolean;
  room_id: number;
  text: string;
}

/** `src/config.rs` 的 `VipSignTaskSettings`。 */
export interface VipSignTaskSettings {
  enabled: boolean;
}

/** `src/config.rs` 的 `VipPrivilegeTaskSettings`（`max_claim` 为 0 表示全部）。 */
export interface VipPrivilegeTaskSettings {
  enabled: boolean;
  max_claim: number;
}

/** `src/config.rs` 的 `MangaTaskSettings`。 */
export interface MangaTaskSettings {
  enabled: boolean;
}

/** `src/config.rs` 的 `Silver2CoinTaskSettings`。 */
export interface Silver2CoinTaskSettings {
  enabled: boolean;
}

/** `src/config.rs` 的 `UnfollowTaskSettings`（`uids` 是逗号分隔的 mid，空则不执行）。 */
export interface UnfollowTaskSettings {
  enabled: boolean;
  uids: string;
}

/** `src/config.rs` 的 `ChargeTaskSettings`（`up_mid` 为 0 不执行，`bp_num` 限 2..=9999）。 */
export interface ChargeTaskSettings {
  enabled: boolean;
  up_mid: number;
  bp_num: number;
}

/** `src/config.rs` 的 `TasksConfig`。 */
export interface TasksConfig {
  daily: DailyTaskSettings;
  live_medal: LiveMedalTaskSettings;
  live_sign: LiveSignTaskSettings;
  live_danmaku: DanmakuTaskSettings;
  vip_sign: VipSignTaskSettings;
  vip_privilege: VipPrivilegeTaskSettings;
  manga: MangaTaskSettings;
  silver2coin: Silver2CoinTaskSettings;
  unfollow: UnfollowTaskSettings;
  charge: ChargeTaskSettings;
}

/** 任务 id → 该任务的配置类型。 */
export interface TaskConfigMap {
  daily: DailyTaskSettings;
  live_medal: LiveMedalTaskSettings;
  live_sign: LiveSignTaskSettings;
  live_danmaku: DanmakuTaskSettings;
  vip_sign: VipSignTaskSettings;
  vip_privilege: VipPrivilegeTaskSettings;
  manga: MangaTaskSettings;
  silver2coin: Silver2CoinTaskSettings;
  unfollow: UnfollowTaskSettings;
  charge: ChargeTaskSettings;
}

/** `GET /api/tasks/:id` 的 data。`config` 的具体形状见 `TaskConfigMap`。 */
export interface TaskConfigData {
  task: TaskId | string;
  config: TaskConfigMap[TaskId];
}

// ------------------------------------------------------------------ 设置

/** `src/config.rs` 的 `WebConfig`。 */
export interface WebConfig {
  /** host:port */
  bind: string;
  /** 已配置时读出来是空串（后端 `mask_notify` 只遮 notify，但 token 本身也会原样下发） */
  token: string;
}

/** `src/config.rs` 的 `ScheduleConfig`（`cron` 必须是 5 段）。 */
export interface ScheduleConfig {
  enabled: boolean;
  cron: string;
  /** 1..=8 */
  max_concurrency: number;
  /** 账号整体失败后最多重试几次（0-3，上限见后端 MAX_RETRIES_LIMIT）。 */
  max_retries: number;
}

/** `src/config.rs` 的 `NetworkConfig`。 */
export interface NetworkConfig {
  delay_min_secs: number;
  delay_max_secs: number;
  base_url: string;
  live_base_url: string;
  manga_base_url: string;
}

/**
 * `src/config.rs` 的 `NotifyConfig`。
 *
 * 凭据字段（token / webhook / url / sendkey / chat_id 除外）在 `GET` 时被替换成
 * 占位符 `MASK_KEEP`，提交时：
 * * 提交 `MASK_KEEP` → 保持原值
 * * 提交空串 → 清空
 */
export interface NotifyConfig {
  channels: string;
  telegram_bot_token: string;
  telegram_chat_id: string;
  wecom_webhook: string;
  dingtalk_webhook: string;
  bark_url: string;
  pushplus_token: string;
  serverchan_sendkey: string;
  webhook_url: string;
}

/** `src/config.rs` 的 `Settings`（= `config.toml` 整体）。不含 `encryption_key_hex`。 */
export interface Settings {
  db_path: string;
  timezone: string;
  web: WebConfig;
  schedule: ScheduleConfig;
  network: NetworkConfig;
  tasks: TasksConfig;
  notify: NotifyConfig;
}

/** `GET|POST /api/settings` 的 data。 */
export interface SettingsData {
  settings: Settings;
}

// ------------------------------------------------------------------ 认证

/** `POST /auth` 的 body：`src/web/auth.rs` 的 `LoginForm`。 */
export interface LoginForm {
  token: string;
}

/**
 * `POST /auth` 的响应：**特殊**，不是 `ApiOk`，也没有 `data`，
 * 只有 `{ok:true, csrf:"..."}`；失败时走 `ApiErr`。会话与 CSRF 都落在 Cookie 里。
 */
export interface AuthSuccess {
  ok: true;
  csrf: string;
}

// ------------------------------------------------------------------ 类型守卫

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === 'object' && value !== null;
}

/** 判断是否为后端的失败响应。 */
export function isApiErr(value: unknown): value is ApiErr {
  return (
    isRecord(value) &&
    value['ok'] === false &&
    typeof value['code'] === 'string' &&
    typeof value['error'] === 'string'
  );
}

/** 判断是否为后端的成功响应。 */
export function isApiOk(value: unknown): value is ApiOk<unknown> {
  return isRecord(value) && value['ok'] === true && 'data' in value;
}

/** 判断是否为 SSE 信封。 */
export function isEventEnvelope(value: unknown): value is EventEnvelope {
  return (
    isRecord(value) &&
    typeof value['kind'] === 'string' &&
    typeof value['message'] === 'string'
  );
}

/** 判断是否为任务 id。 */
export function isTaskId(value: string): value is TaskId {
  return (TASK_IDS as readonly string[]).includes(value);
}
