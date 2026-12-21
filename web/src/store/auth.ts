/** WebUI 认证状态探测与登录/登出 hook（HttpOnly 会话靠请求 `/api/accounts` 是否 401 判定）。 */

import { useCallback, useEffect, useMemo, useState } from 'react';

import { authApi, systemApi } from '@/api/endpoints';
import type { HealthReport } from '@/api/types';
import { ApiError, UnauthorizedError, NetworkError, getCsrfToken } from '@/api/client';

export type AuthStatus = 'unknown' | 'authenticated' | 'anonymous' | 'error';

export interface AuthState {
  status: AuthStatus;
  tokenRequired: boolean;
  error: string | null;
  health: HealthReport | null;
  refresh: () => Promise<void>;
  login: (token: string) => Promise<void>;
  logout: () => Promise<void>;
  markUnauthorized: () => void;
}

async function detect(): Promise<Pick<AuthState, 'status' | 'tokenRequired' | 'error' | 'health'>> {
  let health: HealthReport | null = null;
  try {
    health = await systemApi.health();
  } catch {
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

/** 区分 WebUI 登录失效与 B 站账号 `relogin_required`（后者也是 401）。 */
export function isAuthError(error: unknown): boolean {
  if (error instanceof UnauthorizedError) {
    return error.code !== 'relogin_required';
  }
  return error instanceof ApiError && error.status === 401 && error.code !== 'relogin_required';
}

export function isReloginError(error: unknown): boolean {
  return error instanceof ApiError && error.code === 'relogin_required';
}
