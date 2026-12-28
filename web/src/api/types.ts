/** 与后端接口对应的 TypeScript 类型定义。 */

export interface ApiOk<T> {
  ok: true;
  data: T;
}

export interface ApiErr {
  ok: false;
  code: ApiErrorCode | string;
  error: string;
}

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

export interface VersionInfo {
  name: string;
  version: string;
  license: string;
  source: string;
}

export type AccountStatus = 'success' | 'partial' | 'failed' | 'relogin';

export interface Account {
  id: number;
  name: string;
  uid: string;
  /** B 站头像地址（https）；空串表示尚未获取，回退首字母。 */
  face: string;
  group: string;
  enabled: boolean;
  note: string;
  created_at: string;
  updated_at: string;
  last_run_at: string | null;
  last_status: AccountStatus | null;
  last_message: string | null;
}

export interface AccountPatch {
  name?: string;
  enabled?: boolean;
  note?: string;
  group?: string;
  cookie?: string;
}

/** 粉丝牌名单选择器中的主播（来自账号已有粉丝牌）。 */
export interface MedalAnchor {
  uid: string;
  name: string;
  level: number;
  roomid: number;
  is_lighted: boolean;
}

export interface MedalsData {
  medals: MedalAnchor[];
}

export interface CreateAccountRequest {
  cookie?: string;
  qrcode_key?: string;
  name?: string;
  group?: string;
}

export interface ImportAccountItem {
  name?: string;
  cookie: string;
  group?: string;
}

export interface ImportAccountsRequest {
  accounts: ImportAccountItem[];
}

export interface ImportAccountFailure {
  index: number;
  name: string;
  code: ApiErrorCode | string;
  reason: string;
}

export interface ImportAccountsResult {
  imported: number;
  created: number;
  failed: ImportAccountFailure[];
}

export interface AccountListData {
  accounts: Account[];
}

export interface CreateAccountData {
  account: Account;
  created: boolean;
}

export interface AccountUpdateData {
  account: Account;
}

export interface AccountDeleteData {
  deleted: number;
}

export interface RunHandle {
  account_id: number;
  /** 单任务运行时为任务 id；整轮运行时省略。 */
  task?: string | null;
  accepted: boolean;
  message: string;
}

export type RunAccountData =
  | RunHandle
  | { accepted: boolean; scope: 'all' };

export interface QrCodeData {
  qrcode_key: string;
  url: string;
  svg: string;
  expires_in: number;
}

export interface QrPollData {
  state: 'waiting' | 'scanned' | 'expired' | 'success';
  uname?: string;
  mid?: number;
  qrcode_key?: string;
}

export type LogLevel = 'success' | 'failed' | 'skipped' | 'info';

export interface LogEntry {
  id: number;
  account_id: number | null;
  account_name: string | null;
  task_type: string;
  status: LogLevel;
  message: string;
  created_at: string;
}

export interface RecentLogsData {
  logs: LogEntry[];
}

export interface RunRecord {
  id: number;
  account_id: number | null;
  trigger: 'manual' | 'schedule' | (string & {});
  status: AccountStatus | 'running' | (string & {});
  started_at: string;
  finished_at: string | null;
  duration_ms: number | null;
  message: string;
}

export interface RecentRunsData {
  runs: RunRecord[];
}

export type EventKind =
  | 'task_log'
  | 'run_started'
  | 'run_finished'
  | 'scheduler_changed'
  | 'error';

export interface LogEvent {
  account_id: number | null;
  task_type: string;
  status: string;
  message: string;
}

export interface EventEnvelope {
  kind: EventKind | (string & {});
  message: string;
  log?: LogEvent;
}

export interface RunningTaskEntry {
  account_id: number;
  /** null 表示整轮运行（全部任务）。 */
  task: string | null;
}

export interface SchedulerStatus {
  enabled: boolean;
  cron: string;
  timezone: string;
  next_run: string | null;
  running_accounts: number[];
  running_tasks: RunningTaskEntry[];
}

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
  vip_sign: boolean;
  vip_privilege: boolean;
  manga_sign: boolean;
  silver2coin: boolean;
  unfollow: boolean;
  charge: boolean;
  last_status: AccountStatus | null;
  last_run_at: string | null;
}

export interface TaskLatestStatus {
  status: string;
  message: string;
  created_at: string;
  success_today: number;
  needs_relogin: boolean;
  latest_failed: { message: string; created_at: string } | null;
}

export interface TasksStatusData {
  scheduler: SchedulerStatus;
  accounts: AccountTaskStatus[];
  tasks: Record<string, TaskLatestStatus>;
}

export const TASK_IDS = [
  'daily',
  'live_medal',
  'vip_sign',
  'vip_privilege',
  'manga',
  'silver2coin',
  'unfollow',
  'charge',
] as const;

export type TaskId = (typeof TASK_IDS)[number];

export interface DailyTaskSettings {
  enabled: boolean;
  login_check: boolean;
  watch: boolean;
  share: boolean;
  coin: boolean;
  watch_duration_secs: number;
  watch_step_secs: number;
  watch_max_steps: number;
  video_bvid: string;
  coin_max_count: number;
}

export interface LiveMedalTaskSettings {
  enabled: boolean;
  danmaku: boolean;
  danmaku_only_when_offline: boolean;
  danmaku_text: string;
  danmaku_count: number;
  like: boolean;
  like_count: number;
  whitelist_uids: string;
  blacklist_uids: string;
  skip_level: number;
  room_interval_ms: number;
  retry_enabled: boolean;
  retry_interval_mins: number;
  retry_until: string;
  extra_runs_enabled: boolean;
  extra_run_times: string;
}

export interface VipSignTaskSettings {
  enabled: boolean;
}

export interface VipPrivilegeTaskSettings {
  enabled: boolean;
}

export interface MangaTaskSettings {
  enabled: boolean;
}

export interface Silver2CoinTaskSettings {
  enabled: boolean;
}

export interface UnfollowTaskSettings {
  enabled: boolean;
  uids: string;
}

export interface ChargeTaskSettings {
  enabled: boolean;
  up_mid: number;
  bp_num: number;
}

export interface TasksConfig {
  daily: DailyTaskSettings;
  live_medal: LiveMedalTaskSettings;
  vip_sign: VipSignTaskSettings;
  vip_privilege: VipPrivilegeTaskSettings;
  manga: MangaTaskSettings;
  silver2coin: Silver2CoinTaskSettings;
  unfollow: UnfollowTaskSettings;
  charge: ChargeTaskSettings;
}

export interface TaskConfigMap {
  daily: DailyTaskSettings;
  live_medal: LiveMedalTaskSettings;
  vip_sign: VipSignTaskSettings;
  vip_privilege: VipPrivilegeTaskSettings;
  manga: MangaTaskSettings;
  silver2coin: Silver2CoinTaskSettings;
  unfollow: UnfollowTaskSettings;
  charge: ChargeTaskSettings;
}

export interface TaskConfigData {
  task: TaskId | string;
  config: TaskConfigMap[TaskId];
}

export interface WebConfig {
  bind: string;
  /** 已配置时 GET 返回 `MASK_KEEP`；提交 `MASK_KEEP` 保持原值，空串清空。 */
  token: string;
  /** 是否允许外部通过 Bearer / X-Webui-Token 访问 /api；开启前必须有 token。 */
  api_enabled: boolean;
}

export interface ScheduleConfig {
  enabled: boolean;
  cron: string;
  max_concurrency: number;
  max_retries: number;
}

export interface NetworkConfig {
  delay_min_secs: number;
  delay_max_secs: number;
  base_url: string;
  live_base_url: string;
  manga_base_url: string;
  passport_base_url: string;
}

/** 凭据字段在 GET 时返回 `MASK_KEEP`；提交 `MASK_KEEP` 保持原值，空串清空。 */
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
  /** 通用 Webhook 校验 token；非空时请求头带 Authorization: Bearer */
  webhook_token: string;
  /** Milky 协议端地址，如 http://127.0.0.1:3000 */
  milky_url: string;
  milky_token: string;
  /** 群号与好友 QQ 号二选一 */
  milky_group_id: string;
  milky_user_id: string;
}

export interface McpConfig {
  /** 是否启用 /mcp 端点（开启前必须已配置 WEBUI_TOKEN） */
  enabled: boolean;
  /** 允许运行单个 / 全部账号的任务 */
  allow_run_tasks: boolean;
  /** 允许修改任务配置 */
  allow_task_config: boolean;
  /** 允许启用 / 禁用账号 */
  allow_account_toggle: boolean;
  /** 允许删除账号（不可撤销） */
  allow_delete_account: boolean;
}

export interface Settings {
  db_path: string;
  timezone: string;
  web: WebConfig;
  schedule: ScheduleConfig;
  network: NetworkConfig;
  tasks: TasksConfig;
  notify: NotifyConfig;
  mcp: McpConfig;
}

export interface SettingsData {
  settings: Settings;
}

export interface LoginForm {
  token: string;
}

/** `POST /auth` 响应（不包裹在 `ApiOk` 中）。 */
export interface AuthSuccess {
  ok: true;
  csrf: string;
}

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === 'object' && value !== null;
}

export function isApiErr(value: unknown): value is ApiErr {
  return (
    isRecord(value) &&
    value['ok'] === false &&
    typeof value['code'] === 'string' &&
    typeof value['error'] === 'string'
  );
}

export function isApiOk(value: unknown): value is ApiOk<unknown> {
  return isRecord(value) && value['ok'] === true && 'data' in value;
}

export function isEventEnvelope(value: unknown): value is EventEnvelope {
  return (
    isRecord(value) &&
    typeof value['kind'] === 'string' &&
    typeof value['message'] === 'string'
  );
}

export function isTaskId(value: string): value is TaskId {
  return (TASK_IDS as readonly string[]).includes(value);
}
