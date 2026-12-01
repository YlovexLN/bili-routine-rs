/**
 * 登录页：令牌登录 / 扫码添加账号 / 手动粘贴 Cookie。
 *
 * 后端契约：
 * * `POST /auth` -- `{token}`，成功后服务端 `Set-Cookie` 下发会话（HttpOnly）与 CSRF
 *   （`src/web/auth.rs` 的 `login()`）。响应是 `{ok:true, csrf}`，没有 `data`。
 * * `GET /api/login/qrcode` -- 返回内联 `svg` 与一次性 `qrcode_key`
 * * `GET /api/login/poll?qrcode_key=` -- `state` 为 `waiting | scanned | expired | success`
 * * 扫码成功后 Cookie 暂存在服务端内存，前端只拿 `qrcode_key`，
 *   再调 `POST /api/accounts {qrcode_key}` 落库（Cookie 永远不进前端 JS）。
 *
 * 注意：**未配置 `WEBUI_TOKEN` 时后端免登录**，`/login` 下发的会话是直接可用的。
 * 这时令牌区显示「免登录」提示，但扫码 / 粘贴 Cookie 依然可用（它们是添加账号，不是登录）。
 */

import { useCallback, useEffect, useRef, useState } from 'react';
import {
  Check,
  Cookie,
  ExternalLink,
  KeyRound,
  Loader2,
  QrCode,
  RefreshCw,
  ShieldCheck,
  TriangleAlert,
} from 'lucide-react';

import { ApiError, errorMessage } from '@/api/client';
import { accountsApi, authApi, loginApi } from '@/api/endpoints';
import type { QrPollData } from '@/api/types';
import { Badge } from '@/components/ui/badge';
import { Button } from '@/components/ui/button';
import { Card, CardDescription, CardFooter } from '@/components/ui/card';
import { Input } from '@/components/ui/input';
import { Label } from '@/components/ui/label';
import { Tabs, TabsContent, TabsList, TabsTrigger } from '@/components/ui/tabs';
import { useToast } from '@/hooks/useToast';
import { cn } from '@/lib/utils';
import { navigate } from '@/components/layout/router';

/** 轮询间隔（毫秒）。B 站二维码约 180 秒过期，2 秒一次足够及时。 */
const POLL_INTERVAL_MS = 2_000;

/**
 * 校验粘贴的 Cookie 串。
 *
 * 只做形态校验（`前端仅负责拦住明显错误`，真正的校验靠后端调 `/x/web-interface/nav`）：
 * 必须是 `k=v; k=v` 形式，且至少带 `SESSDATA`。
 */
function validateCookie(raw: string): string | null {
  const text = raw.trim();
  if (!text) return '请粘贴 Cookie';
  if (/[\r\n]/.test(text)) return 'Cookie 不能跨行，请粘贴成一行';
  const pairs = text.split(';').map((part) => part.trim()).filter(Boolean);
  const names = new Set<string>();
  for (const pair of pairs) {
    const index = pair.indexOf('=');
    if (index <= 0) return `Cookie 片段「${pair.slice(0, 20)}」缺少等号`;
    names.add(pair.slice(0, index).trim());
  }
  if (!names.has('SESSDATA')) return 'Cookie 里缺少 SESSDATA，无法登录';
  if (!names.has('bili_jct')) return 'Cookie 里缺少 bili_jct，无法执行写操作';
  return null;
}

/** 扫码轮询的状态机。 */
type QrPhase = 'idle' | 'loading' | 'waiting' | 'scanned' | 'expired' | 'done' | 'error';

export default function LoginPage() {
  const { toast } = useToast();

  // ---------- 令牌登录
  const [token, setToken] = useState('');
  const [tokenPending, setTokenPending] = useState(false);
  const [tokenError, setTokenError] = useState<string | null>(null);

  // ---------- 扫码
  const [qrPhase, setQrPhase] = useState<QrPhase>('idle');
  const [qrSvg, setQrSvg] = useState<string | null>(null);
  const [qrKey, setQrKey] = useState<string | null>(null);
  const [qrError, setQrError] = useState<string | null>(null);
  const [qrMessage, setQrMessage] = useState<string | null>(null);
  const pollTimer = useRef<number | null>(null);
  /** 组件卸载 / 切换二维码后作废在途的轮询 */
  const qrGeneration = useRef(0);

  // ---------- 粘贴 Cookie
  const [cookieText, setCookieText] = useState('');
  const [cookieName, setCookieName] = useState('');
  const [cookiePending, setCookiePending] = useState(false);
  const [cookieError, setCookieError] = useState<string | null>(null);

  const stopPolling = useCallback(() => {
    if (pollTimer.current !== null) {
      window.clearTimeout(pollTimer.current);
      pollTimer.current = null;
    }
  }, []);

  useEffect(() => stopPolling, [stopPolling]);

  // ---------------------------------------------------------------- 令牌登录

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
          error instanceof ApiError && error.status === 401
            ? '令牌错误'
            : errorMessage(error),
        );
      } finally {
        setTokenPending(false);
      }
    },
    [token, tokenPending, toast],
  );

  // ---------------------------------------------------------------- 扫码

  /** 用一次性 `qrcode_key` 把 Cookie 落库成账号。 */
  const finishQrLogin = useCallback(
    async (qrcodeKey: string, uname: string | undefined, mid: number | undefined) => {
      try {
        // 不传 name，让后端用 nav 拿到的昵称
        await accountsApi.create({ qrcode_key: qrcodeKey });
        setQrPhase('done');
        const who = uname ?? (mid !== undefined ? String(mid) : '账号');
        setQrMessage(`已添加 ${who}`);
        toast.success(`扫码成功，已添加 ${who}`);
        navigate('/', { replace: true });
      } catch (error) {
        setQrPhase('error');
        setQrError(errorMessage(error));
      }
    },
    [toast],
  );

  const pollOnce = useCallback(
    async (key: string, generation: number) => {
      if (generation !== qrGeneration.current) return;
      let data: QrPollData;
      try {
        data = await loginApi.poll(key);
      } catch (error) {
        if (generation !== qrGeneration.current) return;
        setQrPhase('error');
        setQrError(errorMessage(error));
        return;
      }
      if (generation !== qrGeneration.current) return;

      switch (data.state) {
        case 'success': {
          stopPolling();
          setQrPhase('done');
          await finishQrLogin(data.qrcode_key ?? key, data.uname, data.mid);
          return;
        }
        case 'scanned':
          setQrPhase('scanned');
          break;
        case 'expired':
          stopPolling();
          setQrPhase('expired');
          setQrError('二维码已过期，请刷新');
          return;
        case 'waiting':
        default:
          setQrPhase('waiting');
          break;
      }
      pollTimer.current = window.setTimeout(() => {
        void pollOnce(key, generation);
      }, POLL_INTERVAL_MS);
    },
    [finishQrLogin, stopPolling],
  );

  const startQr = useCallback(async () => {
    stopPolling();
    qrGeneration.current += 1;
    const generation = qrGeneration.current;

    setQrPhase('loading');
    setQrError(null);
    setQrMessage(null);
    setQrSvg(null);
    setQrKey(null);

    try {
      const data = await loginApi.qrcode();
      if (generation !== qrGeneration.current) return;
      setQrSvg(data.svg);
      setQrKey(data.qrcode_key);
      setQrPhase('waiting');
      void pollOnce(data.qrcode_key, generation);
    } catch (error) {
      if (generation !== qrGeneration.current) return;
      setQrPhase('error');
      setQrError(errorMessage(error));
    }
  }, [pollOnce, stopPolling]);

  // 切到扫码 Tab 时自动拉起二维码（只拉一次，避免反复请求上游）
  const qrStarted = useRef(false);
  const handleTabChange = useCallback(
    (value: string) => {
      if (value === 'qrcode' && !qrStarted.current) {
        qrStarted.current = true;
        void startQr();
      }
    },
    [startQr],
  );

  // ---------------------------------------------------------------- 粘贴 Cookie

  const handleCookieSubmit = useCallback(
    async (event: React.FormEvent<HTMLFormElement>) => {
      event.preventDefault();
      if (cookiePending) return;
      const problem = validateCookie(cookieText);
      if (problem) {
        setCookieError(problem);
        return;
      }
      setCookiePending(true);
      setCookieError(null);
      try {
        const name = cookieName.trim();
        const result = await accountsApi.create(
          name ? { cookie: cookieText.trim(), name } : { cookie: cookieText.trim() },
        );
        const who = result.account.name || result.account.uid || '账号';
        setCookieText('');
        setCookieName('');
        toast.success(
          result.created ? `已添加 ${who}` : `已更新 ${who} 的 Cookie`,
        );
        navigate('/', { replace: true });
      } catch (error) {
        setCookieError(errorMessage(error));
      } finally {
        setCookiePending(false);
      }
    },
    [cookieName, cookiePending, cookieText, toast],
  );

  // ---------------------------------------------------------------- 渲染

  const qrStatus = (() => {
    switch (qrPhase) {
      case 'loading':
        return { tone: 'muted' as const, text: '正在获取二维码...' };
      case 'waiting':
        return { tone: 'muted' as const, text: '请用哔哩哔哩 App 扫码' };
      case 'scanned':
        return { tone: 'info' as const, text: '已扫码，请在手机上确认登录' };
      case 'done':
        return { tone: 'success' as const, text: qrMessage ?? '已登录' };
      case 'expired':
        return { tone: 'warn' as const, text: '二维码已过期' };
      case 'error':
        return { tone: 'danger' as const, text: qrError ?? '获取二维码失败' };
      default:
        return { tone: 'muted' as const, text: '' };
    }
  })();

  return (
    <div className="flex min-h-screen items-center justify-center bg-slate-50 px-4 py-10 dark:bg-slate-950">
      <div className="w-full max-w-lg">
        {/* 品牌区 */}
        <div className="mb-6 text-center">
          <div className="mx-auto grid size-12 place-items-center rounded-xl bg-brand-400 text-white dark:text-slate-900">
            <ShieldCheck className="size-6" aria-hidden />
          </div>
          <h1 className="mt-4 text-2xl font-bold text-slate-900 dark:text-slate-100">
            bili-routine-rs
          </h1>
          <p className="mt-1 text-sm text-slate-500 dark:text-slate-400">
            每日任务自动化的 Web 控制台
          </p>
        </div>

        <Card className="bg-white p-6 dark:bg-slate-900">
          <Tabs defaultValue="token" onValueChange={handleTabChange}>
            <TabsList className="grid w-full grid-cols-3 bg-slate-100 dark:bg-slate-800/60">
              <TabsTrigger value="token">
                <KeyRound aria-hidden />
                令牌
              </TabsTrigger>
              <TabsTrigger value="qrcode">
                <QrCode aria-hidden />
                扫码
              </TabsTrigger>
              <TabsTrigger value="cookie">
                <Cookie aria-hidden />
                Cookie
              </TabsTrigger>
            </TabsList>

            {/* ------------------------------------------------ 令牌登录 */}
            <TabsContent value="token">
              <form onSubmit={handleTokenLogin} className="flex flex-col gap-4 pt-2">
                <div>
                  <Label htmlFor="login-token" className="text-sm font-medium">
                    WebUI 访问令牌
                  </Label>
                  <p className="mt-1 text-xs text-slate-500 dark:text-slate-400">
                    对应环境变量 <code className="font-mono">WEBUI_TOKEN</code>。
                    未配置令牌时本实例免登录，可直接访问首页。
                  </p>
                </div>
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
                  placeholder="粘贴 WEBUI_TOKEN"
                  aria-invalid={tokenError ? true : undefined}
                  aria-describedby={tokenError ? 'login-token-error' : undefined}
                  className="font-mono"
                  spellCheck={false}
                />
                {tokenError ? (
                  <p
                    id="login-token-error"
                    role="alert"
                    className="flex items-center gap-1.5 text-sm text-red-600 dark:text-red-400"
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
                <p className="text-center text-xs text-slate-500 dark:text-slate-400">
                  登录状态保存在 HttpOnly 会话 Cookie 中，有效期 7 天。
                </p>
              </form>
            </TabsContent>

            {/* ------------------------------------------------ 扫码添加账号 */}
            <TabsContent value="qrcode">
              <div className="flex flex-col items-center gap-4 pt-2">
                <CardDescription className="text-center">
                  扫码登录的是 <strong>B 站账号</strong>，用于执行每日任务；
                  登录成功后账号会自动保存。
                </CardDescription>

                {/* 二维码容器：固定尺寸，避免加载时布局跳动 */}
                <div className="grid size-[232px] place-items-center rounded-xl border border-dashed border-slate-300 bg-white dark:border-slate-700 dark:bg-white">
                  {qrSvg && (qrPhase === 'waiting' || qrPhase === 'scanned') ? (
                    // 后端 `qr_svg()` 生成的是纯静态 SVG（无 script、无外链），
                    // 且 CSP 为 `img-src 'self' data:`、`script-src 'self'`，注入风险已受控。
                    <div
                      className="size-[220px] [&>svg]:size-full"
                      // eslint-disable-next-line react/no-danger
                      dangerouslySetInnerHTML={{ __html: qrSvg }}
                      aria-label="B 站登录二维码"
                      role="img"
                    />
                  ) : (
                    <div className="flex flex-col items-center gap-2 px-6 text-center">
                      {qrPhase === 'loading' ? (
                        <Loader2
                          className="size-6 animate-spin text-slate-400"
                          aria-hidden
                        />
                      ) : qrPhase === 'done' ? (
                        <Check
                          className="size-8 text-emerald-600 dark:text-emerald-400"
                          aria-hidden
                        />
                      ) : (
                        <QrCode className="size-8 text-slate-400" aria-hidden />
                      )}
                      <span className="text-xs text-slate-500 dark:text-slate-400">
                        {qrStatus.text || '点击下方按钮获取二维码'}
                      </span>
                    </div>
                  )}
                </div>

                {/* 扫码后遮住二维码的提示 */}
                {qrPhase === 'scanned' ? (
                  <Badge variant="secondary" className="gap-1">
                    <Loader2 className="size-3 animate-spin" aria-hidden />
                    等待手机确认
                  </Badge>
                ) : null}

                <p
                  className={cn(
                    'text-center text-sm',
                    qrStatus.tone === 'success' &&
                      'text-emerald-600 dark:text-emerald-400',
                    qrStatus.tone === 'warn' && 'text-amber-600 dark:text-amber-400',
                    qrStatus.tone === 'danger' && 'text-red-600 dark:text-red-400',
                    qrStatus.tone === 'info' && 'text-sky-600 dark:text-sky-400',
                    qrStatus.tone === 'muted' && 'text-slate-500 dark:text-slate-400',
                  )}
                  role={qrStatus.tone === 'danger' ? 'alert' : undefined}
                >
                  {qrStatus.text}
                </p>

                <Button
                  variant="outline"
                  size="sm"
                  onClick={() => void startQr()}
                  disabled={qrPhase === 'loading'}
                >
                  <RefreshCw
                    className={cn(qrPhase === 'loading' && 'animate-spin')}
                    aria-hidden
                  />
                  {qrKey ? '换一张' : '获取二维码'}
                </Button>

                <p className="text-center text-xs text-slate-500 dark:text-slate-400">
                  二维码约 3 分钟内有效。Cookie 只保存在服务端加密数据库里，不会回传浏览器。
                </p>
              </div>
            </TabsContent>

            {/* ------------------------------------------------ 粘贴 Cookie */}
            <TabsContent value="cookie">
              <form onSubmit={handleCookieSubmit} className="flex flex-col gap-4 pt-2">
                <div>
                  <Label htmlFor="login-cookie" className="text-sm font-medium">
                    Cookie
                  </Label>
                  <p className="mt-1 text-xs text-slate-500 dark:text-slate-400">
                    从浏览器开发者工具复制 <code className="font-mono">cookie</code> 请求头，
                    必须是 <code className="font-mono">SESSDATA</code> 与{' '}
                    <code className="font-mono">bili_jct</code> 齐全的一行文本。
                    Cookie 等同于账号凭据，请勿分享。
                  </p>
                </div>
                <textarea
                  id="login-cookie"
                  value={cookieText}
                  disabled={cookiePending}
                  onChange={(event) => {
                    setCookieText(event.target.value);
                    setCookieError(null);
                  }}
                  rows={4}
                  spellCheck={false}
                  placeholder="SESSDATA=...; bili_jct=...; DedeUserID=..."
                  aria-invalid={cookieError ? true : undefined}
                  aria-describedby={cookieError ? 'login-cookie-error' : undefined}
                  className={cn(
                    'flex w-full resize-y rounded-md border border-slate-300 bg-white px-3 py-2',
                    'font-mono text-xs text-slate-900 shadow-sm',
                    'placeholder:text-slate-400 focus-visible:outline-none focus-visible:ring-2',
                    'focus-visible:ring-brand-400 focus-visible:ring-offset-2',
                    'focus-visible:ring-offset-white disabled:cursor-not-allowed disabled:opacity-50',
                    'dark:border-slate-700 dark:bg-slate-950 dark:text-slate-100',
                    'dark:placeholder:text-slate-600 dark:focus-visible:ring-offset-slate-900',
                    cookieError &&
                      'border-red-400 dark:border-red-500/60',
                  )}
                />
                {cookieError ? (
                  <p
                    id="login-cookie-error"
                    role="alert"
                    className="flex items-center gap-1.5 text-sm text-red-600 dark:text-red-400"
                  >
                    <TriangleAlert className="size-4 shrink-0" aria-hidden />
                    {cookieError}
                  </p>
                ) : null}

                <div>
                  <Label htmlFor="login-cookie-name" className="text-sm font-medium">
                    备注名 <span className="text-slate-400">（可选）</span>
                  </Label>
                  <Input
                    id="login-cookie-name"
                    value={cookieName}
                    disabled={cookiePending}
                    onChange={(event) => setCookieName(event.target.value)}
                    placeholder="留空则使用 B 站昵称"
                    className="mt-1.5 max-w-[20rem]"
                    maxLength={64}
                  />
                </div>

                <Button type="submit" disabled={cookiePending} className="w-full">
                  {cookiePending ? (
                    <Loader2 className="animate-spin" aria-hidden />
                  ) : (
                    <Cookie aria-hidden />
                  )}
                  {cookiePending ? '校验并保存中...' : '校验并保存'}
                </Button>
                <p className="text-center text-xs text-slate-500 dark:text-slate-400">
                  保存后后端会立刻调用一次登录态接口校验，无效的 Cookie 不会被写入。
                </p>
              </form>
            </TabsContent>
          </Tabs>

          <CardFooter className="mt-6 flex flex-wrap items-center justify-between gap-2 border-t border-slate-200 px-0 pb-0 pt-4 dark:border-slate-800">
            <Badge variant="secondary">AGPL-3.0-only</Badge>
            <a
              href="https://github.com/bili-routine-rs"
              target="_blank"
              rel="noreferrer noopener"
              className="inline-flex items-center gap-1 text-xs text-slate-500 hover:text-brand-600 dark:text-slate-400 dark:hover:text-brand-300"
            >
              开源项目 · 非官方
              <ExternalLink className="size-3" aria-hidden />
            </a>
          </CardFooter>
        </Card>

        <p className="mt-4 text-center text-xs text-slate-400 dark:text-slate-600">
          本项目为非官方工具，使用风险自负。请遵守 B 站用户协议。
        </p>
      </div>
    </div>
  );
}
