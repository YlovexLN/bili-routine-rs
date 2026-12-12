/**
 * 页面标题区。
 *
 * 所有页面共用同一套结构，保证切换页面时标题、说明、操作按钮的位置不跳动：
 *
 * ```
 * ┌ 标题（可选图标·状态徽标）              [次要操作] [主要操作] ┐
 * │ 一句话说明                                                 │
 * └ 分隔线（默认有）                                           ┘
 * ```
 *
 * 标题用 `<h1>`；如果页面外层已经有 `<h1>`，传 `as="h2"`。
 */

import * as React from 'react';
import type { LucideIcon } from 'lucide-react';

import { cn } from '@/lib/utils';

export interface PageHeaderProps {
  title: string;
  description?: React.ReactNode;
  /** 标题左侧的小图标，16-20px。 */
  icon?: LucideIcon;
  /** 跟在标题后面的徽标/标签（如「已暂停」）。 */
  badge?: React.ReactNode;
  /** 右侧操作区，一般是按钮组。 */
  actions?: React.ReactNode;
  /** 标题下方的附加内容（如筛选条、Tabs），占满整行。 */
  children?: React.ReactNode;
  /** 是否绘制底部收尾线，默认 `true`。与 Tabs 搭配时通常关掉。 */
  bordered?: boolean;
  /** 标题标签，默认 `h1`。 */
  as?: 'h1' | 'h2';
  className?: string;
}

export function PageHeader({
  title,
  description,
  icon: Icon,
  badge,
  actions,
  children,
  bordered = true,
  as: Heading = 'h1',
  className,
}: PageHeaderProps) {
  return (
    <div
      className={cn(
        'flex flex-col gap-4',
        bordered && 'border-b border-border/80 pb-5',
        className,
      )}
    >
      <div className="flex flex-wrap items-start justify-between gap-x-4 gap-y-3">
        <div className="min-w-0 flex-1">
          <div className="flex min-w-0 items-center gap-2.5">
            {Icon ? (
              <Icon aria-hidden className="size-5 shrink-0 text-muted-foreground" />
            ) : null}
            <Heading className="truncate text-[1.25rem] font-semibold leading-[1.35] tracking-[-0.015em] text-foreground">
              {title}
            </Heading>
            {badge ? <span className="shrink-0">{badge}</span> : null}
          </div>
          {description ? (
            <p className="mt-1.5 max-w-[68ch] text-[0.8125rem] leading-relaxed text-muted-foreground">
              {description}
            </p>
          ) : null}
        </div>
        {actions ? (
          <div className="flex shrink-0 flex-wrap items-center gap-2">{actions}</div>
        ) : null}
      </div>
      {children}
    </div>
  );
}
