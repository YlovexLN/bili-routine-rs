/** 中性指标卡（仅 `tone="brand"` 将数值染为品牌粉）。 */

import * as React from 'react';
import type { LucideIcon } from 'lucide-react';
import { ArrowDownRight, ArrowUpRight, Minus } from 'lucide-react';

import { cn } from '@/lib/utils';

export type StatTone = 'neutral' | 'brand' | 'success' | 'warning' | 'destructive' | 'info';

export interface StatCardProps {
  label: string;
  value: React.ReactNode;
  total?: number | string;
  unit?: string;
  icon?: LucideIcon;
  tone?: StatTone;
  trend?: 'up' | 'down' | 'flat';
  hint?: React.ReactNode;
  extra?: React.ReactNode;
  children?: React.ReactNode;
  className?: string;
}

const ICON_TONE: Record<StatTone, string> = {
  neutral: 'text-muted-foreground',
  brand: 'text-brand',
  success: 'text-success',
  warning: 'text-warning',
  destructive: 'text-destructive',
  info: 'text-info',
};

const VALUE_TONE: Record<StatTone, string> = {
  neutral: 'text-foreground',
  brand: 'text-brand',
  success: 'text-foreground',
  warning: 'text-foreground',
  destructive: 'text-foreground',
  info: 'text-foreground',
};

const TREND_ICON = {
  up: ArrowUpRight,
  down: ArrowDownRight,
  flat: Minus,
} as const;

const TREND_TONE: Record<'up' | 'down' | 'flat', string> = {
  up: 'text-success',
  down: 'text-destructive',
  flat: 'text-subtle-foreground',
};

function formatNumber(value: number | string): string {
  if (typeof value !== 'number') return value;
  return value.toLocaleString('zh-CN');
}

export function StatCard({
  label,
  value,
  total,
  unit,
  icon: Icon,
  tone = 'neutral',
  trend,
  hint,
  extra,
  children,
  className,
}: StatCardProps) {
  const TrendIcon = trend ? TREND_ICON[trend] : null;

  return (
    <div
      className={cn(
        'group flex flex-col rounded-lg border border-border bg-card p-5 shadow-2xs',
        'transition-[border-color,box-shadow,transform] duration-200',
        'hover:-translate-y-px hover:border-border-hover hover:shadow-sm',
        className,
      )}
    >
      <div className="flex items-start justify-between gap-3">
        <div className="flex min-w-0 items-center gap-2.5">
          {Icon ? (
            <span
              className={cn(
                'grid size-8 shrink-0 place-items-center rounded-md bg-secondary',
                'transition-colors duration-200 group-hover:bg-brand-muted',
              )}
            >
              <Icon aria-hidden className={cn('size-4', ICON_TONE[tone])} />
            </span>
          ) : null}
          <span className="truncate text-[0.75rem] font-medium tracking-[0.01em] text-muted-foreground">
            {label}
          </span>
        </div>
        {extra ? <div className="shrink-0">{extra}</div> : null}
      </div>

      <div className="mt-2.5 flex flex-wrap items-baseline gap-x-1.5">
        <span
          className={cn(
            'tabular-nums text-[1.875rem] font-semibold leading-none tracking-[-0.02em]',
            VALUE_TONE[tone],
          )}
        >
          {typeof value === 'number' ? formatNumber(value) : value}
        </span>
        {total !== undefined ? (
          <span className="tabular-nums text-[0.875rem] font-medium text-subtle-foreground">
            / {formatNumber(total)}
          </span>
        ) : null}
        {unit ? (
          <span className="text-[0.78125rem] font-medium text-muted-foreground">{unit}</span>
        ) : null}
      </div>

      {trend || hint ? (
        <div className="mt-2 flex items-center gap-1 text-[0.75rem]">
          {TrendIcon && trend ? (
            <TrendIcon aria-hidden className={cn('size-3.5 shrink-0', TREND_TONE[trend])} />
          ) : null}
          {hint ? <span className="truncate text-muted-foreground">{hint}</span> : null}
        </div>
      ) : null}

      {children ? <div className="mt-3">{children}</div> : null}
    </div>
  );
}

export function StatGrid({
  children,
  className,
  columns = 4,
}: {
  children: React.ReactNode;
  className?: string;
  columns?: 2 | 3 | 4;
}) {
  const cols =
    columns === 2
      ? 'sm:grid-cols-2'
      : columns === 3
        ? 'sm:grid-cols-2 lg:grid-cols-3'
        : 'sm:grid-cols-2 lg:grid-cols-4';
  return <div className={cn('grid grid-cols-1 gap-5', cols, className)}>{children}</div>;
}
