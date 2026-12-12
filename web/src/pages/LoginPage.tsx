/**
 * WebUI 登录页：只做一件事——用访问令牌换取会话。
 *
 * 添加 B 站账号（扫码 / Cookie）不属于登录，放在「账号管理」页的对话框里。
 *
 * 协议：`POST /auth` -- `{token}`，成功后服务端 `Set-Cookie` 下发会话（HttpOnly）与 CSRF。
 *
 * 注意：**未配置 `WEBUI_TOKEN` 时后端免登录**，`/login` 下发的会话是直接可用的。
 */

import { useCallback, useState } from 'react';
import { ExternalLink, KeyRound, Loader2, TriangleAlert } from 'lucide-react';

import { ApiError, errorMessage } from '@/api/client';
import { authApi } from '@/api/endpoints';
import { Badge } from '@/components/ui/badge';
import { Button } from '@/components/ui/button';
import { Card, CardFooter } from '@/components/ui/card';
import { Input } from '@/components/ui/input';
import { Label } from '@/components/ui/label';
import { navigate } from '@/components/layout/router';
import { useToast } from '@/hooks/useToast';

export default function LoginPage() {
  const { toast } = useToast();
  const [token, setToken] = useState('');
  const [tokenPending, setTokenPending] = useState(false);
  const [tokenError, setTokenError] = useState<string | null>(null);

  const handleTokenLogin = useCallback(
    async (event: React.FormEvent<HTMLFormElement>) => {
      event.preventDefault();
      if (tokenPending) return;
      const trimmed = token.trim();
      if (!trimmed) {
        setTokenError('请输入访问令牌');
        return;
      }
      setTokenPending(true);
      setTokenError(null);
      try {
        await authApi.login(trimmed);
        toast.success('登录成功');
        // 登录页不该留在历史栈里，否则后退又回到登录页
        navigate('/', { replace: true });
      } catch (error) {
        setTokenError(
          error instanceof ApiError && error.status === 401 ? '令牌错误' : errorMessage(error),
        );
      } finally {
        setTokenPending(false);
      }
    },
    [token, tokenPending, toast],
  );

  return (
    <div className="flex min-h-screen items-center justify-center bg-background px-4 py-10">
      <div className="w-full max-w-md">
        {/* 品牌区 */}
        <div className="mb-6 text-center">
          <img
            src={`${import.meta.env.BASE_URL}icon-256.png`}
            alt="bili-routine-rs"
            width={128}
            height={128}
            className="mx-auto block size-32 object-contain"
          />
          <h1 className="mt-4 text-[1.5rem] font-semibold tracking-tight text-foreground">
            bili-routine-rs
          </h1>
          <p className="mt-1 text-[0.875rem] text-muted-foreground">每日任务自动化的 Web 控制台</p>
        </div>

        <Card className="p-6">
          <form onSubmit={handleTokenLogin} className="flex flex-col gap-4">
            <Label htmlFor="login-token" className="text-[0.875rem] font-medium">
              WebUI 访问令牌
            </Label>
            <Input
              id="login-token"
              type="password"
              autoComplete="current-password"
              autoFocus
              value={token}
              disabled={tokenPending}
              onChange={(event) => {
                setToken(event.target.value);
                setTokenError(null);
              }}
              placeholder="粘贴访问令牌"
              aria-invalid={tokenError ? true : undefined}
              aria-describedby={tokenError ? 'login-token-error' : undefined}
              className="font-mono"
              spellCheck={false}
            />
            {tokenError ? (
              <p
                id="login-token-error"
                role="alert"
                className="flex items-center gap-1.5 text-[0.8125rem] text-destructive"
              >
                <TriangleAlert className="size-4 shrink-0" aria-hidden />
                {tokenError}
              </p>
            ) : null}
            <Button type="submit" disabled={tokenPending} className="w-full">
              {tokenPending ? (
                <Loader2 className="animate-spin" aria-hidden />
              ) : (
                <KeyRound aria-hidden />
              )}
              {tokenPending ? '登录中...' : '登录'}
            </Button>
            <p className="text-center text-[0.75rem] text-muted-foreground">
              登录状态保存在 HttpOnly 会话 Cookie 中，有效期 7 天。
            </p>
          </form>

          <CardFooter className="mt-6 flex flex-wrap items-center justify-between gap-2 border-t border-border px-0 pb-0 pt-4">
            <Badge variant="secondary">AGPL-3.0</Badge>
            <a
              href="https://github.com/YlovexLN/bili-routine-rs"
              target="_blank"
              rel="noreferrer noopener"
              className="inline-flex items-center gap-1 text-[0.75rem] text-muted-foreground transition-colors hover:text-brand"
            >
              开源项目 · 非官方
              <ExternalLink className="size-3" aria-hidden />
            </a>
          </CardFooter>
        </Card>

        <p className="mt-4 text-center text-[0.75rem] text-subtle-foreground">
          本项目为非官方工具，使用风险自负。请遵守 B 站用户协议。
        </p>
      </div>
    </div>
  );
}
