/** 统一 fetch 封装：同源 Cookie、双提交 CSRF、解包 `{ok, data}` 与统一 `ApiError`。 */

import type { ApiErr, ApiErrorCode, ApiOk } from './types';
import { isApiErr, isApiOk } from './types';

export const CSRF_COOKIE = 'bili_csrf';
export const CSRF_HEADER = 'X-CSRF-Token';
export const SESSION_COOKIE = 'bili_session';
export const API_BASE = '/api';

export class ApiError extends Error {
  readonly code: ApiErrorCode | string;
  readonly status: number;

  constructor(code: ApiErrorCode | string, message: string, status: number) {
    super(message);
    this.name = 'ApiError';
    this.code = code;
    this.status = status;
  }

  get isUnauthorized(): boolean {
    return this.status === 401 || this.code === 'unauthorized';
  }
}

export class UnauthorizedError extends ApiError {
  constructor(message = '需要登录', code: ApiErrorCode | string = 'unauthorized') {
    super(code, message, 401);
    this.name = 'UnauthorizedError';
  }
}

export class CsrfError extends ApiError {
  constructor(message = '缺少或无效的 CSRF 令牌') {
    super('forbidden', message, 403);
    this.name = 'CsrfError';
  }
}

export class NetworkError extends ApiError {
  constructor(message = '网络请求失败') {
    super('network_error', message, 0);
    this.name = 'NetworkError';
  }
}

export type HttpMethod = 'GET' | 'POST' | 'PATCH' | 'DELETE';

export interface RequestOptions {
  method?: HttpMethod;
  body?: unknown;
  query?: Record<string, string | number | boolean | null | undefined>;
  signal?: AbortSignal;
  headers?: Record<string, string>;
  csrf?: boolean;
  /** 不加 `/api` 前缀（用于 `/auth`、`/logout` 等根路径端点）。 */
  rootPath?: boolean;
}

const WRITE_METHODS: ReadonlySet<HttpMethod> = new Set<HttpMethod>([
  'POST',
  'PATCH',
  'DELETE',
]);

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

/** 发起 API 请求并解包 `{ok: true, data}`；`/api/health` 等裸对象端点原样返回。 */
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

  return payload as T;
}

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

export function errorMessage(error: unknown): string {
  if (error instanceof ApiError) return error.message;
  if (error instanceof Error) return error.message;
  return String(error);
}
