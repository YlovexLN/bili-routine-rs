/** 添加 B 站账号对话框（扫码 / 粘贴 Cookie）。 */

import { useCallback, useEffect, useRef, useState } from 'react';
import { Check, Cookie, Loader2, QrCode, RefreshCw, TriangleAlert } from 'lucide-react';

import { ApiError, errorMessage } from '@/api/client';
import { accountsApi, loginApi } from '@/api/endpoints';
import type { QrPollData } from '@/api/types';
import { Badge } from '@/components/ui/badge';
import { Button } from '@/components/ui/button';
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogHeader,
  DialogTitle,
} from '@/components/ui/dialog';
import { Input } from '@/components/ui/input';
import { Label } from '@/components/ui/label';
import { Tabs, TabsContent, TabsList, TabsTrigger } from '@/components/ui/tabs';
import { useToast } from '@/hooks/useToast';
import { cn } from '@/lib/utils';

const POLL_INTERVAL_MS = 2_000;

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

type QrPhase = 'idle' | 'loading' | 'waiting' | 'scanned' | 'expired' | 'done' | 'error';

export interface AddAccountDialogProps {
  open: boolean;
  onOpenChange: (open: boolean) => void;
  onAdded?: () => void;
}

export function AddAccountDialog({ open, onOpenChange, onAdded }: AddAccountDialogProps) {
  const { toast } = useToast();
  const [tab, setTab] = useState<'qrcode' | 'cookie'>('qrcode');

  const [qrPhase, setQrPhase] = useState<QrPhase>('idle');
  const [qrSvg, setQrSvg] = useState<string | null>(null);
  const [qrKey, setQrKey] = useState<string | null>(null);
  const [qrError, setQrError] = useState<string | null>(null);
  const [qrMessage, setQrMessage] = useState<string | null>(null);
  const pollTimer = useRef<number | null>(null);
  /** 关闭对话框 / 换二维码后作废在途的轮询 */
  const qrGeneration = useRef(0);

  const [cookieText, setCookieText] = useState('');
  const [cookieName, setCookieName] = useState('');
  const [cookieGroup, setCookieGroup] = useState('');
  const [cookiePending, setCookiePending] = useState(false);
  const [cookieError, setCookieError] = useState<string | null>(null);

  const stopPolling = useCallback(() => {
    if (pollTimer.current !== null) {
      window.clearTimeout(pollTimer.current);
      pollTimer.current = null;
    }
  }, []);

  const resetQr = useCallback(() => {
    stopPolling();
    qrGeneration.current += 1;
    setQrPhase('idle');
    setQrSvg(null);
    setQrKey(null);
    setQrError(null);
    setQrMessage(null);
  }, [stopPolling]);

  const finishQrLogin = useCallback(
    async (qrcodeKey: string, uname: string | undefined, mid: number | undefined) => {
      try {
        await accountsApi.create({ qrcode_key: qrcodeKey });
        const who = uname ?? (mid !== undefined ? String(mid) : '账号');
        setQrPhase('done');
        setQrMessage(`已添加 ${who}`);
        toast.success(`扫码成功，已添加 ${who}`);
        onAdded?.();
        onOpenChange(false);
      } catch (error) {
        setQrPhase('error');
        setQrError(errorMessage(error));
      }
    },
    [onAdded, onOpenChange, toast],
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

  // 仅在关闭对话框时停止轮询并重置状态；不自动请求二维码，由用户点击「获取二维码」主动触发
  useEffect(() => {
    if (!open) {
      resetQr();
      setTab('qrcode');
      setCookieText('');
      setCookieName('');
      setCookieGroup('');
      setCookieError(null);
      return;
    }
    return stopPolling;
  }, [open, resetQr, stopPolling]);

  const handleTabChange = useCallback(
    (value: string) => {
      const next = value === 'cookie' ? 'cookie' : 'qrcode';
      setTab(next);
      if (next === 'cookie') {
        resetQr();
      }
    },
    [resetQr],
  );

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
        const result = await accountsApi.create({
          cookie: cookieText.trim(),
          name: cookieName.trim() || undefined,
          group: cookieGroup.trim() || undefined,
        });
        const who = result.account?.name ?? '账号';
        toast.success(
          result.created ? `已添加 ${who}` : `已更新 ${who} 的 Cookie`,
        );
        setCookieText('');
        setCookieName('');
        setCookieGroup('');
        onAdded?.();
        onOpenChange(false);
      } catch (error) {
        setCookieError(error instanceof ApiError ? errorMessage(error) : errorMessage(error));
      } finally {
        setCookiePending(false);
      }
    },
    [cookieGroup, cookieName, cookiePending, cookieText, onAdded, onOpenChange, toast],
  );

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
    <Dialog open={open} onOpenChange={onOpenChange}>
      <DialogContent className="max-w-lg">
        <DialogHeader>
          <DialogTitle>添加账号</DialogTitle>
          <DialogDescription>
            扫码用哔哩哔哩 App 登录，或直接粘贴浏览器里的 Cookie。凭据加密存储，不会显示明文。
          </DialogDescription>
        </DialogHeader>

        <Tabs value={tab} onValueChange={handleTabChange}>
          <TabsList className="grid w-full grid-cols-2">
            <TabsTrigger value="qrcode">
              <QrCode aria-hidden />
              扫码
            </TabsTrigger>
            <TabsTrigger value="cookie">
              <Cookie aria-hidden />
              Cookie
            </TabsTrigger>
          </TabsList>

          {/* ------------------------------------------------ 扫码 */}
          <TabsContent value="qrcode">
            <div className="flex flex-col items-center gap-4 pt-2">
              <div className="grid size-[232px] place-items-center rounded-lg border border-border bg-white">
                {qrSvg && (qrPhase === 'waiting' || qrPhase === 'scanned') ? (
                  // 后端 qr_svg() 生成纯静态 SVG（无 script、无外链），CSP 已限制注入面
                  <div
                    className="size-[220px] [&>svg]:size-full"
                    // eslint-disable-next-line react/no-danger
                    dangerouslySetInnerHTML={{ __html: qrSvg }}
                    aria-label="B 站登录二维码"
                  />
                ) : (
                  <div className="flex flex-col items-center gap-2 px-6 text-center">
                    {qrPhase === 'loading' ? (
                      <Loader2 className="size-6 animate-spin text-subtle-foreground" aria-hidden />
                    ) : qrPhase === 'done' ? (
                      <Check className="size-8 text-success" aria-hidden />
                    ) : (
                      <QrCode className="size-8 text-subtle-foreground" aria-hidden />
                    )}
                    <span className="text-[0.75rem] text-muted-foreground">
                      {qrStatus.text || '点击下方按钮获取二维码'}
                    </span>
                  </div>
                )}
              </div>

              {qrPhase === 'scanned' ? (
                <Badge variant="secondary" className="gap-1">
                  <Loader2 className="size-3 animate-spin" aria-hidden />
                  等待手机确认
                </Badge>
              ) : null}

              <p
                className={cn(
                  'text-center text-[0.8125rem]',
                  qrStatus.tone === 'success' && 'text-success',
                  qrStatus.tone === 'warn' && 'text-warning',
                  qrStatus.tone === 'danger' && 'text-destructive',
                  qrStatus.tone === 'info' && 'text-info',
                  qrStatus.tone === 'muted' && 'text-muted-foreground',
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
                <RefreshCw className={cn(qrPhase === 'loading' && 'animate-spin')} aria-hidden />
                {qrKey ? '换一张' : '获取二维码'}
              </Button>

              <p className="text-center text-[0.75rem] text-muted-foreground">
                二维码约 3 分钟内有效。Cookie 只保存在服务端加密数据库里，不会回传浏览器。
              </p>
            </div>
          </TabsContent>

          {/* ------------------------------------------------ 粘贴 Cookie */}
          <TabsContent value="cookie">
            <form onSubmit={handleCookieSubmit} className="flex flex-col gap-4 pt-2">
              <div>
                <Label htmlFor="add-cookie" className="text-[0.8125rem] font-medium">
                  Cookie
                </Label>
                <p className="mt-1 text-[0.75rem] leading-relaxed text-muted-foreground">
                  从浏览器开发者工具复制 <code className="tabular-nums font-mono">cookie</code> 请求头，
                  必须 <code className="tabular-nums font-mono">SESSDATA</code> 与{' '}
                  <code className="tabular-nums font-mono">bili_jct</code> 齐全的一行文本。
                  Cookie 等同于账号凭据，请勿分享。
                </p>
              </div>
              <textarea
                id="add-cookie"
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
                aria-describedby={cookieError ? 'add-cookie-error' : undefined}
                className={cn(
                  'flex w-full resize-y rounded-md border border-input bg-card px-3 py-2',
                  'font-mono text-[0.75rem] text-foreground shadow-2xs',
                  'placeholder:text-subtle-foreground focus-visible:outline-none focus-visible:ring-2',
                  'focus-visible:ring-ring focus-visible:ring-offset-2 focus-visible:ring-offset-background',
                  'disabled:cursor-not-allowed disabled:opacity-50',
                  cookieError && 'border-destructive',
                )}
              />
              {cookieError ? (
                <p
                  id="add-cookie-error"
                  role="alert"
                  className="flex items-center gap-1.5 text-[0.8125rem] text-destructive"
                >
                  <TriangleAlert className="size-4 shrink-0" aria-hidden />
                  {cookieError}
                </p>
              ) : null}

              <div>
                <Label htmlFor="add-cookie-name" className="text-[0.8125rem] font-medium">
                  备注名 <span className="text-subtle-foreground">（可选）</span>
                </Label>
                <Input
                  id="add-cookie-name"
                  value={cookieName}
                  disabled={cookiePending}
                  onChange={(event) => setCookieName(event.target.value)}
                  placeholder="留空则使用 B 站昵称"
                  className="mt-1.5 max-w-[20rem]"
                  maxLength={64}
                />
              </div>

              <div>
                <Label htmlFor="add-cookie-group" className="text-[0.8125rem] font-medium">
                  分组 <span className="text-subtle-foreground">（可选）</span>
                </Label>
                <Input
                  id="add-cookie-group"
                  value={cookieGroup}
                  disabled={cookiePending}
                  onChange={(event) => setCookieGroup(event.target.value)}
                  placeholder="留空则归入未分组"
                  className="mt-1.5 max-w-[20rem]"
                  maxLength={32}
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
              <p className="text-center text-[0.75rem] text-muted-foreground">
                保存后后端会立刻调用一次登录态接口校验，无效的 Cookie 不会被写入。
              </p>
            </form>
          </TabsContent>
        </Tabs>
      </DialogContent>
    </Dialog>
  );
}
