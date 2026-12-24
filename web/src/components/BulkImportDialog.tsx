/**
 * 批量导入账号对话框（对接 `POST /api/accounts/import`）。
 *
 * 支持粘贴 JSON 数组或按行文本，最多 50 条（与后端 `MAX_IMPORT_BATCH` 一致）。
 * 凭据只随请求发给后端，提交完成或关闭对话框立即清空，不做前端持久化。
 */

import * as React from 'react';
import { CheckCircle2, Loader2, ShieldAlert, TriangleAlert, Upload } from 'lucide-react';

import { errorMessage } from '@/api/client';
import { accountsApi } from '@/api/endpoints';
import type { ImportAccountItem, ImportAccountsResult } from '@/api/types';
import { Badge } from '@/components/ui/badge';
import { Button } from '@/components/ui/button';
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from '@/components/ui/dialog';
import { Input } from '@/components/ui/input';
import { Label } from '@/components/ui/label';
import { useToast } from '@/hooks/useToast';
import { cn } from '@/lib/utils';

/** 与后端 `src/web/api/accounts.rs` 的 `MAX_IMPORT_BATCH` 一致。 */
const MAX_BATCH = 50;

interface ParseOutcome {
  items: ImportAccountItem[];
  error: string | null;
}

function parseImportText(raw: string, defaultGroup: string): ParseOutcome {
  const text = raw.trim();
  if (!text) return { items: [], error: null };

  const fallbackGroup = defaultGroup.trim() || undefined;

  // 1) JSON 数组格式：[{"cookie":"...","name":"...","group":"..."}]
  if (text.startsWith('[')) {
    let parsed: unknown;
    try {
      parsed = JSON.parse(text);
    } catch {
      return { items: [], error: 'JSON 格式无效，请检查括号与引号' };
    }
    if (!Array.isArray(parsed)) {
      return { items: [], error: 'JSON 顶层必须是数组' };
    }
    const items: ImportAccountItem[] = [];
    for (let i = 0; i < parsed.length; i += 1) {
      const entry: unknown = parsed[i];
      if (typeof entry !== 'object' || entry === null) {
        return { items: [], error: `第 ${i + 1} 项不是对象` };
      }
      const rec = entry as Record<string, unknown>;
      const cookie = typeof rec['cookie'] === 'string' ? rec['cookie'].trim() : '';
      if (!cookie) {
        return { items: [], error: `第 ${i + 1} 项缺少 cookie 字段` };
      }
      const name = typeof rec['name'] === 'string' ? rec['name'].trim() || undefined : undefined;
      const group =
        typeof rec['group'] === 'string' && rec['group'].trim()
          ? rec['group'].trim()
          : fallbackGroup;
      items.push({ cookie, name, group });
    }
    if (items.length > MAX_BATCH) {
      return { items, error: `单次最多导入 ${MAX_BATCH} 条，当前 ${items.length} 条` };
    }
    return { items, error: null };
  }

  // 2) 按行文本：支持 `Cookie` / `名称 | Cookie` / `名称 | 分组 | Cookie`
  const lines = text
    .split(/\r?\n/)
    .map((line) => line.trim())
    .filter((line) => line.length > 0 && !line.startsWith('#'));

  const items: ImportAccountItem[] = [];
  for (let i = 0; i < lines.length; i += 1) {
    const line = lines[i] ?? '';
    const parts = line.split('|').map((p) => p.trim());
    let name: string | undefined;
    let group: string | undefined = fallbackGroup;
    let cookie = '';

    if (parts.length === 1) {
      cookie = parts[0] ?? '';
    } else if (parts.length === 2) {
      name = parts[0] || undefined;
      cookie = parts[1] ?? '';
    } else {
      name = parts[0] || undefined;
      group = parts[1] || fallbackGroup;
      cookie = parts.slice(2).join('|').trim();
    }

    if (!cookie || !cookie.includes('=')) {
      return { items: [], error: `第 ${i + 1} 行缺少有效的 Cookie（需包含键值等号）` };
    }
    items.push({ cookie, name, group });
  }

  if (items.length > MAX_BATCH) {
    return { items, error: `单次最多导入 ${MAX_BATCH} 条，当前 ${items.length} 条` };
  }
  return { items, error: null };
}

export interface BulkImportDialogProps {
  open: boolean;
  onOpenChange: (open: boolean) => void;
  onImported?: () => void;
}

export function BulkImportDialog({ open, onOpenChange, onImported }: BulkImportDialogProps) {
  const { toast } = useToast();
  const [rawText, setRawText] = React.useState('');
  const [defaultGroup, setDefaultGroup] = React.useState('');
  const [submitting, setSubmitting] = React.useState(false);
  const [submitError, setSubmitError] = React.useState<string | null>(null);
  const [result, setResult] = React.useState<ImportAccountsResult | null>(null);

  React.useEffect(() => {
    if (!open) {
      setRawText('');
      setDefaultGroup('');
      setSubmitError(null);
      setResult(null);
    }
  }, [open]);

  const parsed = React.useMemo(
    () => parseImportText(rawText, defaultGroup),
    [rawText, defaultGroup],
  );

  const canSubmit = !submitting && parsed.items.length > 0 && parsed.error === null;

  const handleSubmit = React.useCallback(async () => {
    if (!canSubmit) return;
    setSubmitting(true);
    setSubmitError(null);
    setResult(null);
    try {
      const res = await accountsApi.import({ accounts: parsed.items });
      setResult(res);
      // 提交完成后立即清空包含 Cookie 的输入区
      setRawText('');
      if (res.imported > 0) {
        onImported?.();
      }
      if (res.failed.length === 0) {
        toast.success(`成功导入 ${res.imported} 个账号`, {
          description: `新建 ${res.created} 个，更新 ${res.imported - res.created} 个`,
        });
      } else {
        toast.info(`导入完成：成功 ${res.imported} 个，失败 ${res.failed.length} 个`, {
          description: '请查看下方失败原因列表',
        });
      }
    } catch (error) {
      setSubmitError(errorMessage(error));
    } finally {
      setSubmitting(false);
    }
  }, [canSubmit, onImported, parsed.items, toast]);

  return (
    <Dialog
      open={open}
      onOpenChange={(next) => {
        if (!next && submitting) return;
        onOpenChange(next);
      }}
    >
      <DialogContent className="max-w-xl">
        <DialogHeader>
          <DialogTitle className="flex items-center gap-2">
            <Upload aria-hidden className="size-4 text-brand" />
            批量导入账号
          </DialogTitle>
          <DialogDescription>
            单次最多 {MAX_BATCH} 条；后端会逐条校验 Cookie 并插入 1–2 秒随机延迟，已存在 UID 会更新凭据。
          </DialogDescription>
        </DialogHeader>

        <div className="flex flex-col gap-4">
          <div className="flex flex-col gap-1.5">
            <Label htmlFor="import-default-group">默认分组（可选）</Label>
            <Input
              id="import-default-group"
              value={defaultGroup}
              disabled={submitting}
              maxLength={32}
              placeholder="例如「小号」；单条未指定分组时自动归入此分组"
              onChange={(event) => setDefaultGroup(event.target.value)}
              className="max-w-[20rem]"
            />
          </div>

          <div className="flex flex-col gap-1.5">
            <div className="flex items-center justify-between gap-2">
              <Label htmlFor="import-payload">账号数据</Label>
              <span className="tabular-nums text-[0.75rem] text-muted-foreground">
                已识别 {parsed.items.length} / {MAX_BATCH} 条
              </span>
            </div>
            <p className="text-[0.75rem] leading-relaxed text-muted-foreground">
              每行一条，支持 <code className="tabular-nums font-mono">Cookie</code>、
              <code className="tabular-nums font-mono">名称 | Cookie</code> 或{' '}
              <code className="tabular-nums font-mono">名称 | 分组 | Cookie</code>（<code className="tabular-nums font-mono">#</code> 开头为注释）；
              也支持直接粘贴 JSON 数组 <code className="tabular-nums font-mono">[{`{"cookie":"...","name":"...","group":"..."}`}]</code>。
            </p>
            <textarea
              id="import-payload"
              value={rawText}
              disabled={submitting}
              onChange={(event) => {
                setRawText(event.target.value);
                setSubmitError(null);
              }}
              rows={7}
              spellCheck={false}
              placeholder={'主号 | 默认 | SESSDATA=...; bili_jct=...; DedeUserID=...\nSESSDATA=...; bili_jct=...; DedeUserID=...'}
              aria-invalid={Boolean(parsed.error || submitError)}
              className={cn(
                'flex w-full resize-y rounded-md border border-input bg-card px-3 py-2',
                'font-mono text-[0.75rem] text-foreground shadow-2xs',
                'placeholder:text-subtle-foreground focus-visible:outline-none focus-visible:ring-2',
                'focus-visible:ring-ring focus-visible:ring-offset-2 focus-visible:ring-offset-background',
                'disabled:cursor-not-allowed disabled:opacity-50',
                (parsed.error || submitError) && 'border-destructive',
              )}
            />
            {parsed.error ? (
              <p role="alert" className="flex items-center gap-1.5 text-[0.75rem] text-destructive">
                <TriangleAlert aria-hidden className="size-3.5 shrink-0" />
                {parsed.error}
              </p>
            ) : null}
            {submitError ? (
              <p role="alert" className="flex items-center gap-1.5 text-[0.75rem] text-destructive">
                <TriangleAlert aria-hidden className="size-3.5 shrink-0" />
                {submitError}
              </p>
            ) : null}
          </div>

          {result ? (
            <div className="flex flex-col gap-2 rounded-lg border border-border bg-secondary/40 p-3">
              <div className="flex flex-wrap items-center gap-2">
                <CheckCircle2 aria-hidden className="size-4 text-success" />
                <span className="text-[0.8125rem] font-medium text-foreground">
                  成功 {result.imported} 条（新建 {result.created} / 更新 {result.imported - result.created}）
                </span>
                {result.failed.length > 0 ? (
                  <Badge variant="destructive" className="tabular-nums">
                    失败 {result.failed.length} 条
                  </Badge>
                ) : null}
              </div>
              {result.failed.length > 0 ? (
                <ul className="max-h-40 divide-y divide-border overflow-y-auto rounded-md border border-border bg-card text-[0.75rem]">
                  {result.failed.map((item) => (
                    <li key={`${item.index}-${item.code}`} className="flex items-start gap-2 px-2.5 py-1.5">
                      <span className="tabular-nums shrink-0 font-mono text-subtle-foreground">
                        #{item.index + 1}
                      </span>
                      {item.name ? (
                        <span className="max-w-[8rem] shrink-0 truncate font-medium text-foreground">
                          {item.name}
                        </span>
                      ) : null}
                      <span className="min-w-0 flex-1 text-destructive">{item.reason}</span>
                    </li>
                  ))}
                </ul>
              ) : null}
            </div>
          ) : null}

          <div className="flex items-center gap-2 rounded-md border border-border bg-secondary/60 px-3 py-2">
            <ShieldAlert aria-hidden className="size-4 shrink-0 text-subtle-foreground" />
            <p className="text-[0.75rem] text-muted-foreground">
              Cookie 经 AEAD 加密入库；提交后输入区立即清空，响应与错误均不回显 Cookie 明文。
            </p>
          </div>
        </div>

        <DialogFooter>
          <Button variant="outline" onClick={() => onOpenChange(false)} disabled={submitting}>
            {result ? '关闭' : '取消'}
          </Button>
          <Button onClick={() => void handleSubmit()} disabled={!canSubmit} loading={submitting}>
            {submitting ? <Loader2 aria-hidden className="animate-spin" /> : <Upload aria-hidden />}
            {submitting ? '校验并导入中…' : `开始导入（${parsed.items.length}）`}
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}
