/** 按资源分组的后端 API 端点函数。 */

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
  ImportAccountsRequest,
  ImportAccountsResult,
  LogEntry,
  LoginForm,
  MedalsData,
  NotifyConfig,
  QrCodeData,
  QrPollData,
  RecentLogsData,
  RecentRunsData,
  RunAccountData,
  RunRecord,
  Settings,
  SettingsData,
  TaskConfigData,
  TaskConfigMap,
  TaskId,
  TasksStatusData,
  VersionInfo,
} from './types';

export const systemApi = {
  health: (signal?: AbortSignal) => http.get<HealthReport>('/health', { signal }),
  version: (signal?: AbortSignal) => http.get<VersionInfo>('/version', { signal }),
};
export const accountsApi = {
  list: async (signal?: AbortSignal): Promise<Account[]> =>
    (await http.get<AccountListData>('/accounts', { signal })).accounts,
  create: (body: CreateAccountRequest) => http.post<CreateAccountData>('/accounts', body),
  import: (body: ImportAccountsRequest) =>
    http.post<ImportAccountsResult>('/accounts/import', body),
  update: (id: number, patch: AccountPatch) =>
    http.patch<AccountUpdateData>(`/accounts/${id}`, patch),
  remove: (id: number) => http.delete<AccountDeleteData>(`/accounts/${id}`),
  /** 账号已在运行或已禁用时仍返回 200 + `accepted: false`。 */
  run: (id: number, task?: TaskId) =>
    http.post<RunAccountData>(`/accounts/${id}/run`, task ? { task } : undefined),
  runAll: () => http.post<RunAccountData>('/accounts/0/run', { all: true }),
  setEnabled: (id: number, enabled: boolean) =>
    accountsApi.update(id, { enabled }),
  rename: (id: number, name: string) => accountsApi.update(id, { name }),
  /** 该账号已有粉丝牌对应的主播，用于设置页的粉丝牌名单选择器。 */
  medals: async (id: number, signal?: AbortSignal): Promise<MedalsData['medals']> =>
    (await http.get<MedalsData>(`/accounts/${id}/medals`, { signal })).medals,
};
export const loginApi = {
  qrcode: (signal?: AbortSignal) => http.get<QrCodeData>('/login/qrcode', { signal }),
  poll: (qrcodeKey: string, signal?: AbortSignal) =>
    http.get<QrPollData>('/login/poll', { query: { qrcode_key: qrcodeKey }, signal }),
};
export const logsApi = {
  recent: async (limit?: number, signal?: AbortSignal): Promise<LogEntry[]> =>
    (await http.get<RecentLogsData>('/logs/recent', { query: { limit }, signal })).logs,
  runs: async (limit?: number, signal?: AbortSignal): Promise<RunRecord[]> =>
    (await http.get<RecentRunsData>('/logs/runs', { query: { limit }, signal })).runs,
};
export const tasksApi = {
  status: (signal?: AbortSignal) => http.get<TasksStatusData>('/tasks/status', { signal }),
  config: async <K extends TaskId>(
    id: K,
    signal?: AbortSignal,
  ): Promise<TaskConfigMap[K]> => {
    const data = await http.get<TaskConfigData>(`/tasks/${id}`, { signal });
    return data.config as TaskConfigMap[K];
  },
  /** 浅合并更新单个任务配置。 */
  save: async <K extends TaskId>(
    id: K,
    patch: Partial<TaskConfigMap[K]>,
  ): Promise<TaskConfigMap[K]> => {
    const data = await http.post<TaskConfigData>(`/tasks/${id}`, patch);
    return data.config as TaskConfigMap[K];
  },
  setEnabled: async (id: TaskId, enabled: boolean) => tasksApi.save(id, { enabled }),
  saveDaily: (patch: Partial<DailyTaskSettings>) => tasksApi.save('daily', patch),
};
/** 脱敏凭据占位符：提交它表示保持原值，空串表示清空。 */
export const MASK_KEEP = '__KEEP__';
export const settingsApi = {
  get: async (signal?: AbortSignal): Promise<Settings> =>
    (await http.get<SettingsData>('/settings', { signal })).settings,
  /** 需提交完整 `Settings` 对象，凭据字段保留 `MASK_KEEP` 才不会被清空。 */
  save: (settings: Settings) => http.post<SettingsData>('/settings', settings),
  saveNotify: async (patch: Partial<NotifyConfig>): Promise<Settings> => {
    const current = await settingsApi.get();
    return (await settingsApi.save({ ...current, notify: { ...current.notify, ...patch } }))
      .settings;
  },
};
export const authApi = {
  hasCsrfCookie: (): boolean => readCookie('bili_csrf') !== null,
  hasSessionCookie: (): boolean => readCookie(SESSION_COOKIE) !== null,
  login: (token: string) =>
    request<AuthSuccess>('/auth', {
      method: 'POST',
      body: { token } satisfies LoginForm,
      csrf: false,
      rootPath: true,
    }),
  /** 不跟随 303 重定向，避免 SPA 被整页跳转打断。 */
  logout: async (): Promise<void> => {
    await fetch('/logout', {
      method: 'POST',
      credentials: 'same-origin',
      redirect: 'manual',
    });
  },
};
