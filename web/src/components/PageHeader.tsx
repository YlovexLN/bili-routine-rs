/** 统一页面标题区。 */

import * as React from 'react';
import type { LucideIcon } from 'lucide-react';

import { cn } from '@/lib/utils';

export interface PageHeaderProps {
  title: string;
  description?: React.ReactNode;
  icon?: LucideIcon;
  badge?: React.ReactNode;
  actions?: React.ReactNode;
  children?: React.ReactNode;
  bordered?: boolean;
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
      <div className="flex flex-col gap-3 sm:flex-row sm:flex-wrap sm:items-start sm:justify-between sm:gap-x-4">
        <div className="min-w-0 flex-1">
          <div className="flex min-w-0 items-center gap-2.5">
            {Icon ? (
              <Icon aria-hidden className="size-5 shrink-0 text-muted-foreground" />
            ) : null}
            <Heading className="text-pretty truncate text-[1.25rem] font-semibold leading-[1.35] tracking-[-0.015em] text-foreground">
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
          <div className="flex flex-wrap items-center gap-2 sm:shrink-0">{actions}</div>
        ) : null}
      </div>
      {children}
    </div>
  );
}
