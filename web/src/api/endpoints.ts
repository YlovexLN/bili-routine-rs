/**
 * 按资源分组的端点函数。
 *
 * 与 `src/web/mod.rs` 的 `router()` 一一对应；路径都在 `/api` 下（`/auth`、`/logout` 除外）。
 */

import { http, readCookie, request, SESSION_COOKIE } from './client';
import type {
  Account,
  AccountDeleteData,
  AccountListData,
  AccountPatch,
  AccountUpdateData,
  AuthSuccess,
  CreateAccountData,
  CreateAccountRequest,
  DailyTaskSettings,
  HealthReport,
  LogEntry,
  LoginForm,
  NotifyConfig,
  QrCodeData,
  QrPollData,
  RecentLogsData,
  RunAccountData,
  Settings,
  SettingsData,
  TaskConfigData,
  TaskConfigMap,
  TaskId,
  TasksStatusData,
  VersionInfo,
} from './types';

// ------------------------------------------------------------------ 运维

export const systemApi = {
  /**
   * `GET /api/health` —— 免认证，返回**裸对象**（不是 `{ok,data}`）。
   * 可用于探测「是否需要登录」之外的存活状态。
   */
  health: (signal?: AbortSignal) => http.get<HealthReport>('/health', { signal }),

  /** `GET /api/version` —— 免认证，同样是裸对象。 */
  version: (signal?: AbortSignal) => http.get<VersionInfo>('/version', { signal }),
};

// ------------------------------------------------------------------ 账号

export const accountsApi = {
  /** `GET /api/accounts` */
  list: async (signal?: AbortSignal): Promise<Account[]> =>
    (await http.get<AccountListData>('/accounts', { signal })).accounts,

  /** `POST /api/accounts` —— 用 Cookie 或扫码结果添加账号；已存在时更新（200）。 */
  create: (body: CreateAccountRequest) => http.post<CreateAccountData>('/accounts', body),

  /** `PATCH /api/accounts/:id` —— 改名 / 启停 / 改备注 / 换 Cookie。 */
  update: (id: number, patch: AccountPatch) =>
    http.patch<AccountUpdateData>(`/accounts/${id}`, patch),

  /** `DELETE /api/accounts/:id` */
  remove: (id: number) => http.delete<AccountDeleteData>(`/accounts/${id}`),

  /**
   * `POST /api/accounts/:id/run` —— 手动运行单个账号。
   * 后端「已在运行」「账号已禁用」也返回 200 + `accepted:false`，看 `accepted` 判断。
   */
  run: (id: number) => http.post<RunAccountData>(`/accounts/${id}/run`),

  /** 运行全部启用账号：等价于 `POST /api/accounts/0/run` + `{all:true}`。 */
  runAll: () => http.post<RunAccountData>('/accounts/0/run', { all: true }),

  /** 启用 / 禁用。 */
  setEnabled: (id: number, enabled: boolean) =>
    accountsApi.update(id, { enabled }),

  /** 改名。 */
  rename: (id: number, name: string) => accountsApi.update(id, { name }),
};

// ------------------------------------------------------------------ 扫码登录

export const loginApi = {
  /** `GET /api/login/qrcode` —— 返回 `svg`（内联 SVG 字符串）与 `qrcode_key`。 */
  qrcode: (signal?: AbortSignal) => http.get<QrCodeData>('/login/qrcode', { signal }),

  /**
   * `GET /api/login/poll?qrcode_key=`
   *
   * 成功时后端把 Cookie 暂存内存，前端只拿 `qrcode_key`，
   * 再调用 `accountsApi.create({qrcode_key})` 落库。
   */
  poll: (qrcodeKey: string, signal?: AbortSignal) =>
    http.get<QrPollData>('/login/poll', { query: { qrcode_key: qrcodeKey }, signal }),
};

// ------------------------------------------------------------------ 日志

export const logsApi = {
  /** `GET /api/logs/recent?limit=` —— `limit` 后端会 clamp 到 1..=500，默认 100。 */
  recent: async (limit?: number, signal?: AbortSignal): Promise<LogEntry[]> =>
    (await http.get<RecentLogsData>('/logs/recent', { query: { limit }, signal })).logs,
};

// ------------------------------------------------------------------ 任务状态

export const tasksApi = {
  /** `GET /api/tasks/status` —— 调度器快照 + 每个账号今日完成情况。 */
  status: (signal?: AbortSignal) => http.get<TasksStatusData>('/tasks/status', { signal }),

  /**
   * `GET /api/tasks/:id` —— 单任务配置。
   * 后端返回 `{task, config}`，`config` 形状由 `id` 决定。
   */
  config: async <K extends TaskId>(
    id: K,
    signal?: AbortSignal,
  ): Promise<TaskConfigMap[K]> => {
    const data = await http.get<TaskConfigData>(`/tasks/${id}`, { signal });
    return data.config as TaskConfigMap[K];
  },

  /**
   * `POST /api/tasks/:id` —— **浅合并**，只覆盖提交的字段，返回合并后的完整配置。
   */
  save: async <K extends TaskId>(
    id: K,
    patch: Partial<TaskConfigMap[K]>,
  ): Promise<TaskConfigMap[K]> => {
    const data = await http.post<TaskConfigData>(`/tasks/${id}`, patch);
    return data.config as TaskConfigMap[K];
  },

  /** 便捷：只切开关。 */
  setEnabled: async (id: TaskId, enabled: boolean) => tasksApi.save(id, { enabled }),

  /** 便捷：每日任务（含 watch/share/coin 子开关与时长参数）。 */
  saveDaily: (patch: Partial<DailyTaskSettings>) => tasksApi.save('daily', patch),
};

// ------------------------------------------------------------------ 设置

/**
 * 凭据占位符：`src/web/pages.rs` 的 `masked()` / `unmask()`。
 *
 * `GET /api/settings` 时后端把已配置的推送凭据替换成它；提交它表示「保持原值」，
 * 提交空串表示「清空」。
 */
export const MASK_KEEP = '__KEEP__';

/** 一次 `GET /api/settings`，不缓存。 */
export const settingsApi = {
  /** `GET /api/settings` —— 整份 `config.toml`，推送凭据被替换成 `MASK_KEEP`。 */
  get: async (signal?: AbortSignal): Promise<Settings> =>
    (await http.get<SettingsData>('/settings', { signal })).settings,

  /**
   * `POST /api/settings` —— 整份覆盖 `config.toml` 并热重载调度器。
   *
   * 后端要求提交**完整** `Settings`（`Json<Settings>`，所有字段 `#[serde(default)]` 但
   * 整体结构必须对得上）；少字段会被当成默认值写盘，所以请把 `get()` 的结果改完再提交。
   * 推送凭据字段请原样保留 `MASK_KEEP`，否则会被清空。
   */
  save: (settings: Settings) => http.post<SettingsData>('/settings', settings),

  /** 只改 `notify`：把 `current` 打开、合并 `patch` 后整份提交。 */
  saveNotify: async (patch: Partial<NotifyConfig>): Promise<Settings> => {
    const current = await settingsApi.get();
    return (await settingsApi.save({ ...current, notify: { ...current.notify, ...patch } }))
      .settings;
  },
};

// ------------------------------------------------------------------ 认证

/**
 * Session 状态。
 *
 * 注意：会话 Cookie `bili_session` 是 `HttpOnly`，JS **读不到**；
 * 能读到的只有 `bili_csrf`。所以「是否已登录」只能靠 `csrf` 存在 + 一次 API 调用是否 401
 * 来推断，见 `store/auth.ts`。
 */
export const authApi = {
  /**
   * 是否「可能」已登录：CSRF Cookie 存在即认为会话可能在。
   * 未配置 `WEBUI_TOKEN` 的后端从不下发 CSRF Cookie，此时永远是 `false` —— 调用方要用
   * `health()` 或任意 API 的 401 判断实际状态。
   */
  hasCsrfCookie: (): boolean => readCookie('bili_csrf') !== null,

  /** 会话 Cookie 是否可见。`HttpOnly` 下恒为 `false`，仅用于调试展示。 */
  hasSessionCookie: (): boolean => readCookie(SESSION_COOKIE) !== null,

  /**
   * `POST /auth` —— 令牌登录，成功后服务端 `Set-Cookie` 下发会话与 CSRF。
   * 响应是 `{ok:true, csrf}`，**没有** `data`，所以走 `request` 的原样返回分支。
   */
  login: (token: string) =>
    request<AuthSuccess>('/auth', {
      method: 'POST',
      body: { token } satisfies LoginForm,
      // 登录时还没有 CSRF Cookie，这一步必须不带头
      csrf: false,
      // `/auth` 挂在根路径下，不能加 `/api` 前缀
      rootPath: true,
    }),

  /**
   * `POST /logout` —— 清会话，后端回 303 → `/login`。
   * 用 `fetch` 不跟随跳转，避免 SPA 被重定向打断。
   */
  logout: async (): Promise<void> => {
    await fetch('/logout', {
      method: 'POST',
      credentials: 'same-origin',
      redirect: 'manual',
    });
  },
};
