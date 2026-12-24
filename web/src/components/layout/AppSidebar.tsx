/** 应用侧边栏（桌面展开 / 桌面折叠 / 移动端抽屉）。 */

import * as React from 'react';
import { ChevronLeft, ChevronRight, ExternalLink, Github } from 'lucide-react';

import { findActiveNav, NAV_SECTIONS } from '@/components/layout/navigation';
import { usePathname, useNavigate } from '@/components/layout/router';
import { Button } from '@/components/ui/button';
import { Tooltip, TooltipContent, TooltipTrigger } from '@/components/ui/tooltip';
import type { NavItem } from '@/components/layout/navigation';
import { cn } from '@/lib/utils';

export interface RuntimeSummary {
  running: number;
  schedulerEnabled: boolean;
  version: string | null;
}

interface NavButtonProps {
  item: NavItem;
  active: boolean;
  collapsed: boolean;
  onNavigate?: () => void;
}

function NavButton({ item, active, collapsed, onNavigate }: NavButtonProps) {
  const nav = useNavigate();
  const Icon = item.icon;

  const button = (
    <button
      type="button"
      onClick={() => {
        nav(item.to);
        onNavigate?.();
      }}
      aria-current={active ? 'page' : undefined}
      aria-label={collapsed ? item.label : undefined}
      className={cn(
        'group relative flex h-9 w-full items-center gap-2.5 rounded-md text-[0.8125rem] font-medium',
        'transition-[background-color,color,box-shadow] duration-150 ease-[var(--ease-out-quint)] outline-none',
        'focus-visible:ring-2 focus-visible:ring-brand focus-visible:ring-offset-2 focus-visible:ring-offset-sidebar',
        collapsed ? 'justify-center px-0' : 'px-2.5',
        active
          ? 'bg-brand-muted text-foreground shadow-2xs'
          : 'text-muted-foreground hover:bg-secondary hover:text-foreground',
      )}
    >
      <span
        aria-hidden
        className={cn(
          'absolute left-0 top-1/2 h-5 w-[3px] -translate-y-1/2 rounded-r-full bg-brand shadow-[0_0_10px_var(--brand)] transition-opacity duration-150',
          active ? 'opacity-100' : 'opacity-0',
        )}
      />
      <Icon
        aria-hidden
        className={cn(
          'size-[1.0625rem] shrink-0 transition-colors duration-150',
          active ? 'text-brand' : 'text-subtle-foreground group-hover:text-foreground',
        )}
      />
      {collapsed ? null : <span className="truncate">{item.label}</span>}
    </button>
  );

  if (!collapsed) return button;

  return (
    <Tooltip>
      <TooltipTrigger asChild>{button}</TooltipTrigger>
      <TooltipContent side="right">{item.label}</TooltipContent>
    </Tooltip>
  );
}

function Brand({ collapsed }: { collapsed: boolean }) {
  return (
    <div
      className={cn(
        'flex h-14 shrink-0 items-center gap-2.5 border-b border-border',
        collapsed ? 'justify-center px-0' : 'px-4',
      )}
    >
      <img
        src={`${import.meta.env.BASE_URL}icon-128.png`}
        alt="bili-routine-rs"
        width={28}
        height={28}
        className="size-7 shrink-0 object-contain"
      />
      {collapsed ? null : (
        <span className="min-w-0">
          <span className="block truncate text-[0.84375rem] font-semibold leading-tight tracking-tight text-foreground">
            bili-routine-rs
          </span>
        </span>
      )}
    </div>
  );
}

function NavList({
  collapsed,
  onNavigate,
}: {
  collapsed: boolean;
  onNavigate?: () => void;
}) {
  const pathname = usePathname();
  const active = findActiveNav(pathname);

  return (
    <nav aria-label="主导航" className="flex flex-1 flex-col gap-5 overflow-y-auto px-2 py-3">
      {NAV_SECTIONS.map((section, index) => (
        <div key={section.title ?? `section-${index}`} className="flex flex-col gap-0.5">
          {section.title && !collapsed ? (
            <p className="mb-1.5 px-2.5 text-[0.6875rem] font-semibold uppercase tracking-[0.08em] text-subtle-foreground">
              {section.title}
            </p>
          ) : null}
          {section.items.map((item) => (
            <NavButton
              key={item.to}
              item={item}
              active={item === active}
              collapsed={collapsed}
              onNavigate={onNavigate}
            />
          ))}
        </div>
      ))}
    </nav>
  );
}

function versionLabel(version: string | null): string {
  return version ? `v${version.replace(/^v/, '')}` : '—';
}

function runtimeState(runtime: RuntimeSummary): { dotClass: string; statusText: string } {
  const { running, schedulerEnabled } = runtime;
  const dotClass =
    running > 0 ? 'bg-info' : schedulerEnabled ? 'bg-success' : 'bg-subtle-foreground';
  const statusText =
    running > 0 ? `${running} 个账号运行中` : schedulerEnabled ? '调度已启用' : '调度已暂停';
  return { dotClass, statusText };
}

function RepoLink() {
  return (
    <a
      href="https://github.com/YlovexLN/bili-routine-rs"
      target="_blank"
      rel="noreferrer noopener"
      className={cn(
        'group flex h-8 items-center gap-2 rounded-md px-2 text-[0.75rem] text-muted-foreground',
        'transition-colors duration-150 ease-[var(--ease-out-quint)] outline-none',
        'hover:bg-foreground/[0.05] hover:text-foreground',
        'focus-visible:ring-2 focus-visible:ring-brand focus-visible:ring-offset-2 focus-visible:ring-offset-sidebar',
      )}
    >
      <Github aria-hidden className="size-[0.9375rem] shrink-0" />
      <span className="min-w-0 flex-1 truncate">源码与文档</span>
      <ExternalLink
        aria-hidden
        className="size-3 shrink-0 opacity-0 transition-opacity duration-150 group-hover:opacity-70 group-focus-visible:opacity-70"
      />
    </a>
  );
}

function RuntimeStatus({ runtime }: { runtime: RuntimeSummary }) {
  const { running } = runtime;
  const { dotClass, statusText } = runtimeState(runtime);

  return (
    <div className="px-2 pb-1 pt-1.5">
      <div className="flex items-center gap-2 text-[0.75rem] text-muted-foreground">
        <span
          aria-hidden
          className={cn('size-1.5 shrink-0 rounded-full', dotClass, running > 0 && 'animate-pulse')}
        />
        <span className="truncate">{statusText}</span>
      </div>
      <div className="mt-1.5 flex items-center justify-between gap-2">
        <span className="font-mono text-[0.6875rem] text-subtle-foreground">
          {versionLabel(runtime.version)}
        </span>
        <span className="text-[0.6875rem] text-subtle-foreground">AGPL-3.0</span>
      </div>
    </div>
  );
}

function CollapsedRuntime({ runtime }: { runtime: RuntimeSummary }) {
  const { running, version } = runtime;
  const { dotClass, statusText } = runtimeState(runtime);

  return (
    <div className="flex flex-col items-center gap-2">
      <Tooltip>
        <TooltipTrigger asChild>
          <a
            href="https://github.com/YlovexLN/bili-routine-rs"
            target="_blank"
            rel="noreferrer noopener"
            aria-label="源码与文档"
            className={cn(
              'grid size-9 place-items-center rounded-md border border-border/70 bg-secondary/50 text-muted-foreground',
              'transition-colors duration-150 ease-[var(--ease-out-quint)] outline-none',
              'hover:bg-foreground/[0.05] hover:text-foreground',
              'focus-visible:ring-2 focus-visible:ring-brand focus-visible:ring-offset-2 focus-visible:ring-offset-sidebar',
            )}
          >
            <Github aria-hidden className="size-4 shrink-0" />
          </a>
        </TooltipTrigger>
        <TooltipContent side="right">源码与文档</TooltipContent>
      </Tooltip>
      <Tooltip>
        <TooltipTrigger asChild>
          <span
            className="grid size-9 place-items-center rounded-md border border-border/70 bg-secondary/50"
            aria-label={statusText}
          >
            <span
              aria-hidden
              className={cn('size-2 rounded-full', dotClass, running > 0 && 'animate-pulse')}
            />
          </span>
        </TooltipTrigger>
        <TooltipContent side="right">{statusText}</TooltipContent>
      </Tooltip>
      {version ? (
        <span className="font-mono text-[0.625rem] text-subtle-foreground">
          {versionLabel(version)}
        </span>
      ) : null}
    </div>
  );
}

function SidebarFooter({
  collapsed,
  runtime,
}: {
  collapsed: boolean;
  runtime: RuntimeSummary;
}) {
  return (
    <div className="mt-auto border-t border-border/70 px-3 py-2.5">
      {collapsed ? (
        <CollapsedRuntime runtime={runtime} />
      ) : (
        <div className="rounded-lg border border-border/70 bg-secondary/50 p-1.5">
          <RepoLink />
          <div className="-mx-1.5 my-1 border-t border-border/60" />
          <RuntimeStatus runtime={runtime} />
        </div>
      )}
    </div>
  );
}

export interface SidebarProps {
  /** 桌面端是否折叠。 */
  collapsed: boolean;
  onToggleCollapse: () => void;
  /** 移动端抽屉是否打开。 */
  mobileOpen: boolean;
  onCloseMobile: () => void;
  runtime: RuntimeSummary;
}

export function Sidebar({
  collapsed,
  onToggleCollapse,
  mobileOpen,
  onCloseMobile,
  runtime,
}: SidebarProps) {
  const desktopToggleRef = React.useRef<HTMLButtonElement>(null);
  const mobileCloseRef = React.useRef<HTMLButtonElement>(null);

  // 抽屉打开时把焦点移进去，关闭时还给触发按钮；否则 Tab 会跑到遮罩后面的内容上
  React.useEffect(() => {
    if (mobileOpen) {
      mobileCloseRef.current?.focus();
      return;
    }
    if (document.activeElement === document.body) return;
    desktopToggleRef.current?.blur();
  }, [mobileOpen]);

  return (
    <>
      {/* 桌面：固定侧栏 */}
      <aside
        className={cn(
          'fixed inset-y-0 left-0 z-40 hidden flex-col border-r border-border bg-sidebar lg:flex',
          'transition-[width] duration-200',
          collapsed ? 'w-16' : 'w-60',
        )}
      >
        <Brand collapsed={collapsed} />
        <NavList collapsed={collapsed} />
        <SidebarFooter collapsed={collapsed} runtime={runtime} />

        <div className="border-t border-border p-2">
          <Button
            ref={desktopToggleRef}
            type="button"
            variant="ghost"
            size="icon-sm"
            onClick={onToggleCollapse}
            aria-label={collapsed ? '展开侧边栏' : '折叠侧边栏'}
            className={cn(
              'w-full text-subtle-foreground hover:text-foreground',
              collapsed ? 'justify-center' : 'justify-end',
            )}
          >
            {collapsed ? (
              <ChevronRight className="size-4" />
            ) : (
              <ChevronLeft className="size-4" />
            )}
          </Button>
        </div>
      </aside>

      {/* 移动端：抽屉 + 遮罩 */}
      <div
        className={cn('fixed inset-0 z-50 lg:hidden', mobileOpen ? '' : 'pointer-events-none')}
        aria-hidden={!mobileOpen}
      >
        <div
          onClick={onCloseMobile}
          className={cn(
            'absolute inset-0 bg-black/50 transition-opacity duration-200',
            mobileOpen ? 'opacity-100' : 'opacity-0',
          )}
        />
        <aside
          role="dialog"
          aria-modal="true"
          aria-label="导航菜单"
          className={cn(
            'absolute inset-y-0 left-0 flex w-60 flex-col border-r border-border bg-sidebar shadow-xl',
            'transition-transform duration-200',
            mobileOpen ? 'translate-x-0' : '-translate-x-full',
          )}
        >
          <div className="relative">
            <Brand collapsed={false} />
            <Button
              ref={mobileCloseRef}
              type="button"
              variant="ghost"
              size="icon-sm"
              onClick={onCloseMobile}
              aria-label="关闭菜单"
              className="absolute right-2 top-1/2 -translate-y-1/2 text-subtle-foreground"
            >
              <ChevronLeft className="size-4" />
            </Button>
          </div>
          <NavList collapsed={false} onNavigate={onCloseMobile} />
          <SidebarFooter collapsed={false} runtime={runtime} />
        </aside>
      </div>
    </>
  );
}
