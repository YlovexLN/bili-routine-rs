/** 统一状态胶囊：语义圆点 + 文案，跨账号 / 任务 / 日志复用。 */

import * as React from 'react';

import { cn } from '@/lib/utils';

export type StatusTone = 'success' | 'warning' | 'danger' | 'info' | 'neutral' | 'brand';

const TONE_CLASS: Record<StatusTone, string> = {
  success: 'bg-success/12 text-success',
  warning: 'bg-warning/12 text-warning',
  danger: 'bg-destructive/12 text-destructive',
  info: 'bg-info/12 text-info',
  neutral: 'bg-secondary text-muted-foreground',
  brand: 'bg-brand-muted text-brand',
};

export interface StatusPillProps extends React.HTMLAttributes<HTMLSpanElement> {
  tone?: StatusTone;
  dot?: boolean;
  pulse?: boolean;
}

export function StatusPill({
  tone = 'neutral',
  dot = true,
  pulse = false,
  className,
  children,
  ...props
}: StatusPillProps) {
  return (
    <span
      className={cn(
        'inline-flex items-center gap-1.5 whitespace-nowrap rounded-full px-2 py-0.5 text-[0.6875rem] font-medium',
        TONE_CLASS[tone],
        className,
      )}
      {...props}
    >
      {dot ? (
        <span
          aria-hidden
          className={cn('size-1.5 shrink-0 rounded-full bg-current', pulse && 'animate-pulse')}
        />
      ) : null}
      {children}
    </span>
  );
}
