/**
 * 指标卡。
 *
 * 规格要求「禁止彩色数据卡片堆砌」，所以默认外观是**中性**的：`bg-card` + 1px 边框，
 * 数值用 `text-foreground`。颜色只通过 `tone` 落到很小的面积上（图标、数值或趋势文字），
 * 只有 `tone="brand"` 时才把数值染成品牌粉 —— 留给真正「重要数据」用。
 *
 * ```tsx
 * <StatCard label="已启用账号" value={3} total={5} icon={Users} />
 * <StatCard label="今日完成" value="86%" tone="success" trend="up" hint="较昨日 +4%" />
 * ```
 */

import * as React from 'react';
import type { LucideIcon } from 'lucide-react';
import { ArrowDownRight, ArrowUpRight, Minus } from 'lucide-react';

import { cn } from '@/lib/utils';

export type StatTone = 'neutral' | 'brand' | 'success' | 'warning' | 'destructive' | 'info';

export interface StatCardProps {
  label: string;
  /** 主数值。数字会自动加千分位。 */
  value: React.ReactNode;
  /** 分母（如账号总数），展示为 `value / total`。 */
  total?: number | string;
  /** 单位后缀，如 `个`、`次`。 */
  unit?: string;
  /** 左上角图标，16-20px。 */
  icon?: LucideIcon;
  /**
   * 强调色。默认 `neutral`（中性）；只有 `brand` 会把数值染成品牌粉，
   * 其他色调只染图标与趋势文字。
   */
  tone?: StatTone;
  trend?: 'up' | 'down' | 'flat';
  /** 趋势旁边的说明，如 `较昨日 +4%`。 */
  hint?: React.ReactNode;
  /** 右上角的额外元素（如状态点、小 badge）。 */
  extra?: React.ReactNode;
  /** 底部附加内容（如进度条）。 */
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
            'tabular text-[1.875rem] font-semibold leading-none tracking-[-0.02em]',
            VALUE_TONE[tone],
          )}
        >
          {typeof value === 'number' ? formatNumber(value) : value}
        </span>
        {total !== undefined ? (
          <span className="tabular text-[0.875rem] font-medium text-subtle-foreground">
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

/** 指标卡容器：统一卡片间距 16-20px 与响应式列数。 */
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
