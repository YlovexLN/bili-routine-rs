/**
 * 统一的 fetch 封装。
 *
 * * 所有请求带 `credentials: 'same-origin'`（会话 Cookie 是 HttpOnly，JS 读不到也不需要读）。
 * * 写操作自动从可读的 `bili_csrf` Cookie 取值，写进 `X-CSRF-Token` 头（双提交）。
 * * 解析后端的 `{ok:true,data}` / `{ok:false,code,error}`，失败抛 `ApiError`。
 * * 401 抛 `UnauthorizedError`，上层据此跳 `/login`。
 */

import type { ApiErr, ApiErrorCode, ApiOk } from './types';
import { isApiErr, isApiOk } from './types';

/** CSRF Cookie 名，见 `src/web/mod.rs` 的 `CSRF_COOKIE`。 */
export const CSRF_COOKIE = 'bili_csrf';
/** CSRF 请求头，见 `src/web/mod.rs` 的 `CSRF_HEADER`。 */
export const CSRF_HEADER = 'X-CSRF-Token';
/** 会话 Cookie 名（HttpOnly），见 `src/web/mod.rs` 的 `SESSION_COOKIE`。 */
export const SESSION_COOKIE = 'bili_session';

/** API 根路径。`vite.config.ts` 的 `base` 是 `/assets/`，接口仍在站点根。 */
export const API_BASE = '/api';

/** 统一错误。`message` 来自后端 `error` 字段，已经是可展示的中文。 */
export class ApiError extends Error {
  /** 后端稳定错误码，UI 用它判断分支，不要匹配中文文案。 */
  readonly code: ApiErrorCode | string;
  /** HTTP 状态码；网络层失败时为 0。 */
  readonly status: number;

  constructor(code: ApiErrorCode | string, message: string, status: number) {
    super(message);
    this.name = 'ApiError';
    this.code = code;
    this.status = status;
  }

  /** 凭据无效（需要重新登录）。 */
  get isUnauthorized(): boolean {
    return this.status === 401 || this.code === 'unauthorized';
  }
}

/** 401 / 会话失效。单独成类，便于 `instanceof` 判断后跳登录。 */
export class UnauthorizedError extends ApiError {
  constructor(message = '需要登录', code: ApiErrorCode | string = 'unauthorized') {
    super(code, message, 401);
    this.name = 'UnauthorizedError';
  }
}

/** CSRF 校验失败（403 + `forbidden`）。通常意味着会话已过期或被替换。 */
export class CsrfError extends ApiError {
  constructor(message = '缺少或无效的 CSRF 令牌') {
    super('forbidden', message, 403);
    this.name = 'CsrfError';
  }
}

/** 网络层失败（断网、DNS、CORS），没有后端错误码。 */
export class NetworkError extends ApiError {
  constructor(message = '网络请求失败') {
    super('network_error', message, 0);
    this.name = 'NetworkError';
  }
}

export type HttpMethod = 'GET' | 'POST' | 'PATCH' | 'DELETE';

export interface RequestOptions {
  method?: HttpMethod;
  /** 会被 JSON.stringify；GET 时忽略。 */
  body?: unknown;
  /** 附加查询参数，值为 `undefined` / `null` 的键会被丢掉。 */
  query?: Record<string, string | number | boolean | null | undefined>;
  /** 外部取消信号。 */
  signal?: AbortSignal;
  /** 额外请求头。 */
  headers?: Record<string, string>;
  /** 是否写 `X-CSRF-Token`，默认按方法自动判断。 */
  csrf?: boolean;
  /**
   * 不加 `/api` 前缀，按原样请求。
   *
   * 用于 `/auth`、`/logout` 这类挂在根路径下的端点——它们不在 `/api` 下，
   * 之前漏配这个开关会导致请求打到不存在的 `/api/auth` 并收到 401。
   */
  rootPath?: boolean;
}

const WRITE_METHODS: ReadonlySet<HttpMethod> = new Set<HttpMethod>([
  'POST',
  'PATCH',
  'DELETE',
]);

/** 读取一个 Cookie 的值；读不到返回 `null`（`document.cookie` 不暴露 HttpOnly）。 */
export function readCookie(name: string): string | null {
  if (typeof document === 'undefined' || !document.cookie) return null;
  for (const part of document.cookie.split(';')) {
    const index = part.indexOf('=');
    if (index < 0) continue;
    if (part.slice(0, index).trim() !== name) continue;
    return decodeURIComponent(part.slice(index + 1).trim());
  }
  return null;
}

/** 当前 CSRF 令牌；未登录（Cookie 不存在）时为 `null`。 */
export function getCsrfToken(): string | null {
  const value = readCookie(CSRF_COOKIE);
  return value && value.length > 0 ? value : null;
}

function buildUrl(
  path: string,
  query?: RequestOptions['query'],
  rootPath?: boolean,
): string {
  const url =
    rootPath || path.startsWith('/api/') || path === API_BASE ? path : `${API_BASE}${path}`;
  if (!query) return url;
  const params = new URLSearchParams();
  for (const [key, value] of Object.entries(query)) {
    if (value === undefined || value === null) continue;
    params.append(key, String(value));
  }
  const search = params.toString();
  return search ? `${url}?${search}` : url;
}

async function parseBody(response: Response): Promise<unknown> {
  const text = await response.text();
  if (!text) return null;
  try {
    return JSON.parse(text) as unknown;
  } catch {
    return text;
  }
}

/** 把失败响应转成 `ApiError`。后端 `error` 是中文文案，可直接展示。 */
function toApiError(payload: unknown, status: number): ApiError {
  if (isApiErr(payload)) {
    const err: ApiErr = payload;
    if (status === 401 || err.code === 'unauthorized') {
      return new UnauthorizedError(err.error, err.code);
    }
    if (status === 403 && err.code === 'forbidden') {
      return new CsrfError(err.error);
    }
    return new ApiError(err.code, err.error, status);
  }
  if (typeof payload === 'string' && payload.trim()) {
    return new ApiError(`http_${status}`, payload.trim(), status);
  }
  return new ApiError(`http_${status}`, `请求失败（HTTP ${status}）`, status);
}

/**
 * 发起一次 API 请求并解包 `{ok:true,data}`。
 *
 * 成功返回 `data` 字段；失败抛 `ApiError` 子类。`T` 由调用方按 `api/types.ts` 指定，
 * 这是唯一一处「信任后端形状」的地方 —— 边界校验在 `endpoints.ts` 的具体调用里按需做。
 */
export async function request<T>(path: string, options: RequestOptions = {}): Promise<T> {
  const { method = 'GET', body, query, signal, headers, csrf, rootPath } = options;
  const isWrite = WRITE_METHODS.has(method);
  const shouldSendCsrf = csrf ?? isWrite;

  const finalHeaders: Record<string, string> = { Accept: 'application/json' };
  if (body !== undefined) finalHeaders['Content-Type'] = 'application/json';
  if (shouldSendCsrf) {
    const token = getCsrfToken();
    // 令牌缺失也照发：未配置 WEBUI_TOKEN 的后端不校验，配置了则后端会回 403 中文提示
    if (token) finalHeaders[CSRF_HEADER] = token;
  }
  Object.assign(finalHeaders, headers);

  let response: Response;
  try {
    response = await fetch(buildUrl(path, query, rootPath), {
      method,
      credentials: 'same-origin',
      headers: finalHeaders,
      body: body === undefined ? undefined : JSON.stringify(body),
      signal,
      cache: 'no-store',
    });
  } catch (error) {
    if (error instanceof DOMException && error.name === 'AbortError') throw error;
    const detail = error instanceof Error ? error.message : String(error);
    throw new NetworkError(`网络请求失败：${detail}`);
  }

  const payload = await parseBody(response);

  if (!response.ok) throw toApiError(payload, response.status);

  if (isApiOk(payload)) {
    return (payload as ApiOk<T>).data;
  }

  // 少数端点（`/api/health`、`/api/version`）直接返回裸对象，不带 `{ok,data}` 包装
  return payload as T;
}

/** 便捷方法。 */
export const http = {
  get: <T>(path: string, options?: Omit<RequestOptions, 'method' | 'body'>) =>
    request<T>(path, { ...options, method: 'GET' }),
  post: <T>(path: string, body?: unknown, options?: Omit<RequestOptions, 'method' | 'body'>) =>
    request<T>(path, { ...options, method: 'POST', body }),
  patch: <T>(path: string, body?: unknown, options?: Omit<RequestOptions, 'method' | 'body'>) =>
    request<T>(path, { ...options, method: 'PATCH', body }),
  delete: <T>(path: string, options?: Omit<RequestOptions, 'method' | 'body'>) =>
    request<T>(path, { ...options, method: 'DELETE' }),
};

/** 把任意异常转成可展示的文案。 */
export function errorMessage(error: unknown): string {
  if (error instanceof ApiError) return error.message;
  if (error instanceof Error) return error.message;
  return String(error);
}
