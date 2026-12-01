/**
 * 认证状态。
 *
 * 关键约束（来自 `src/web/auth.rs`）：
 * * 会话 Cookie `bili_session` 是 `HttpOnly`，**JS 读不到**；
 * * 只有 CSRF Cookie `bili_csrf` 可读；
 * * 未配置 `WEBUI_TOKEN` 的后端根本不发这两个 Cookie，所有 `/api/*` 直接放行。
 *
 * 所以「是否需要登录」不能靠 Cookie 判断，只能「试着调一次 API，看是不是 401」。
 * 见 {@link probe}。
 */

import { useCallback, useEffect, useMemo, useState } from 'react';

import { authApi, systemApi } from '@/api/endpoints';
import type { HealthReport } from '@/api/types';
import { ApiError, UnauthorizedError, NetworkError, getCsrfToken } from '@/api/client';

/** `unknown` = 还没探测过。 */
export type AuthStatus = 'unknown' | 'authenticated' | 'anonymous' | 'error';

export interface AuthState {
  status: AuthStatus;
  /** 后端是否配置了 WebUI 令牌（配置了才可能需要登录）。 */
  tokenRequired: boolean;
  /** 探测失败时的说明。 */
  error: string | null;
  /** 最近一次健康检查结果。 */
  health: HealthReport | null;
  /** 重新探测。 */
  refresh: () => Promise<void>;
  /** 令牌登录；成功后刷新状态。 */
  login: (token: string) => Promise<void>;
  /** 登出并刷新状态。 */
  logout: () => Promise<void>;
  /** 上层拿到 401 时调用，直接把状态置为 `anonymous`。 */
  markUnauthorized: () => void;
}

/**
 * 探测过程：
 * 1. 读 `bili_csrf`：没有 CSRF Cookie 说明**大概率**免登录（或会话已失效）。
 * 2. 调一次 `GET /api/accounts`：200 说明已认证；401 说明需要登录。
 *
 * 之所以不直接用 `/api/health` 判断：它**免认证**，永远返回 200，说明不了登录态。
 */
async function detect(): Promise<Pick<AuthState, 'status' | 'tokenRequired' | 'error' | 'health'>> {
  let health: HealthReport | null = null;
  try {
    health = await systemApi.health();
  } catch {
    // 健康检查失败不致命，继续探测登录态
  }

  const hasCsrf = getCsrfToken() !== null;

  try {
    const response = await fetch('/api/accounts', {
      credentials: 'same-origin',
      headers: { Accept: 'application/json' },
      cache: 'no-store',
    });
    if (response.status === 401) {
      return { status: 'anonymous', tokenRequired: true, error: null, health };
    }
    if (!response.ok) {
      return {
        status: 'error',
        // 认证已过（否则是 401），说明令牌已配置或本就免登录；只能用 CSRF 区分
        tokenRequired: hasCsrf,
        error: `探测登录态失败（HTTP ${response.status}）`,
        health,
      };
    }
    return { status: 'authenticated', tokenRequired: hasCsrf, error: null, health };
  } catch (error) {
    const message =
      error instanceof NetworkError
        ? error.message
        : error instanceof Error
          ? error.message
          : '网络请求失败';
    return { status: 'error', tokenRequired: hasCsrf, error: message, health };
  }
}

/**
 * 认证状态 hook。
 *
 * ```tsx
 * const auth = useAuth();
 * if (auth.status === 'anonymous') return <LoginPage />;
 * ```
 */
export function useAuth(): AuthState {
  const [status, setStatus] = useState<AuthStatus>('unknown');
  const [tokenRequired, setTokenRequired] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [health, setHealth] = useState<HealthReport | null>(null);

  const refresh = useCallback(async () => {
    const result = await detect();
    setStatus(result.status);
    setTokenRequired(result.tokenRequired);
    setError(result.error);
    setHealth(result.health);
  }, []);

  const login = useCallback(
    async (token: string) => {
      await authApi.login(token);
      await refresh();
    },
    [refresh],
  );

  const logout = useCallback(async () => {
    await authApi.logout();
    setStatus('anonymous');
  }, []);

  const markUnauthorized = useCallback(() => {
    setStatus('anonymous');
    setTokenRequired(true);
  }, []);

  useEffect(() => {
    void refresh();
  }, [refresh]);

  return useMemo(
    () => ({ status, tokenRequired, error, health, refresh, login, logout, markUnauthorized }),
    [status, tokenRequired, error, health, refresh, login, logout, markUnauthorized],
  );
}

/**
 * 判断一个异常是否代表「需要登录」。
 *
 * `client.ts` 在 401 时抛 {@link UnauthorizedError}；`relogin_required` 也是 401，
 * 但它表示**B 站账号**的 Cookie 失效（要重新扫码），不是 WebUI 登录，
 * 所以这里排除掉它，交给页面显示「账号需重新登录」。
 */
export function isAuthError(error: unknown): boolean {
  if (error instanceof UnauthorizedError) {
    return error.code !== 'relogin_required';
  }
  return error instanceof ApiError && error.status === 401 && error.code !== 'relogin_required';
}

/**
 * 账户 Cookie 失效（需要重新扫码登录 B 站账号）。
 */
export function isReloginError(error: unknown): boolean {
  return error instanceof ApiError && error.code === 'relogin_required';
}
