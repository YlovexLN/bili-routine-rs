/**
 * 空状态 / 错误状态。
 *
 * 三种语气复用一个组件：`tone="neutral"` 正常空列表、`error` 加载失败、
 * `warning` 需要用户处理（如账号 Cookie 失效）。图标默认中性灰，
 * 错误用 `--destructive`，只有 `tone="brand"` 才是品牌粉。
 */

import * as React from 'react';
import type { LucideIcon } from 'lucide-react';
import { Inbox } from 'lucide-react';

import { cn } from '@/lib/utils';

export type EmptyTone = 'neutral' | 'brand' | 'warning' | 'error';

export interface EmptyStateProps {
  title: string;
  description?: React.ReactNode;
  /** 图标，16-20px；默认 `Inbox`。 */
  icon?: LucideIcon;
  tone?: EmptyTone;
  /** 主操作按钮。 */
  action?: React.ReactNode;
  /** 次要操作 / 帮助链接。 */
  secondaryAction?: React.ReactNode;
  /** `compact` 用于嵌在卡片内部的小块区域。 */
  size?: 'default' | 'compact';
  className?: string;
  children?: React.ReactNode;
}

const TONE_ICON_BOX: Record<EmptyTone, string> = {
  neutral: 'border-border bg-secondary text-subtle-foreground',
  brand: 'border-brand/30 bg-brand-muted text-brand',
  warning: 'border-warning/30 bg-warning/10 text-warning',
  error: 'border-destructive/30 bg-destructive/10 text-destructive',
};

export function EmptyState({
  title,
  description,
  icon: Icon = Inbox,
  tone = 'neutral',
  action,
  secondaryAction,
  size = 'default',
  className,
  children,
}: EmptyStateProps) {
  const compact = size === 'compact';

  return (
    <div
      className={cn(
        'flex flex-col items-center justify-center rounded-lg border border-border/70 text-center',
        'bg-[radial-gradient(120%_120%_at_50%_0%,var(--muted)_0%,transparent_60%)]',
        compact ? 'gap-2 px-4 py-6' : 'gap-3.5 px-6 py-14',
        className,
      )}
    >
      <span
        aria-hidden
        className={cn(
          'grid place-items-center rounded-full border shadow-2xs',
          compact ? 'size-9' : 'size-12',
          TONE_ICON_BOX[tone],
        )}
      >
        <Icon className={compact ? 'size-4' : 'size-5'} strokeWidth={1.75} />
      </span>
      <div className="flex flex-col gap-1">
        <p
          className={cn(
            'font-medium text-foreground',
            compact ? 'text-[0.8125rem]' : 'text-[0.875rem]',
          )}
        >
          {title}
        </p>
        {description ? (
          <p className="mx-auto max-w-[46ch] text-[0.78125rem] leading-relaxed text-muted-foreground">
            {description}
          </p>
        ) : null}
      </div>
      {children}
      {action || secondaryAction ? (
        <div className="mt-1 flex flex-wrap items-center justify-center gap-2">
          {action}
          {secondaryAction}
        </div>
      ) : null}
    </div>
  );
}
