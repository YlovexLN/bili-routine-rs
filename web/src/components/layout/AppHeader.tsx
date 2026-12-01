/**
 * 顶栏：移动端菜单键 + 页面标题 + 全局运行状态 + 通知 + 主题 + 系统菜单。
 *
 * 保持「一条 56px 的横线」：不堆图标，右侧只放三个必要入口。
 * 运行状态来自 `/api/tasks/status`，由 `AppShell` 传入，避免每个页面各自请求。
 */

import { Bell, LogOut, Menu, Monitor, Moon, Settings2, Sun } from 'lucide-react';
import type { LucideIcon } from 'lucide-react';

import { ThemeToggle } from '@/components/ThemeToggle';
import { useNavigate } from '@/components/layout/router';
import { Badge } from '@/components/ui/badge';
import { Button } from '@/components/ui/button';
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuLabel,
  DropdownMenuSeparator,
  DropdownMenuTrigger,
} from '@/components/ui/dropdown-menu';
import { Tooltip, TooltipContent, TooltipTrigger } from '@/components/ui/tooltip';
import { useTheme, type ThemeMode } from '@/hooks/useTheme';
import { cn } from '@/lib/utils';

const MODE_META: Record<ThemeMode, { label: string; icon: LucideIcon }> = {
  light: { label: '亮色', icon: Sun },
  dark: { label: '暗色', icon: Moon },
  system: { label: '跟随系统', icon: Monitor },
};

export interface HeaderRuntime {
  running: number;
  schedulerEnabled: boolean;
  /** 最近一次失败的账号数，用于通知入口的红点。 */
  problems: number;
}

export interface AppHeaderProps {
  title: string;
  /** 标题下方的面包屑/上级分组，可选。 */
  subtitle?: string;
  runtime: HeaderRuntime;
  onOpenMobileMenu: () => void;
  onOpenNotifications: () => void;
  onLogout?: () => void;
}

function RuntimeBadge({ runtime }: { runtime: HeaderRuntime }) {
  const { running, schedulerEnabled } = runtime;
  const runningNow = running > 0;
  return (
    <Badge
      variant="outline"
      className={cn(
        'hidden h-7 gap-1.5 border-border px-2.5 text-[11.5px] font-medium sm:inline-flex',
        runningNow ? 'text-info' : 'text-muted-foreground',
      )}
      title={runningNow ? '正在执行任务的账号数' : schedulerEnabled ? '调度已启用，空闲中' : '调度已暂停'}
    >
      <span
        aria-hidden
        className={cn(
          'size-1.5 rounded-full',
          runningNow ? 'animate-pulse bg-info' : schedulerEnabled ? 'bg-success' : 'bg-subtle-foreground',
        )}
      />
      {runningNow ? `运行中 ${running}` : schedulerEnabled ? '空闲' : '已暂停'}
    </Badge>
  );
}

export function AppHeader({
  title,
  subtitle,
  runtime,
  onOpenMobileMenu,
  onOpenNotifications,
  onLogout,
}: AppHeaderProps) {
  const nav = useNavigate();
  const { mode, setMode } = useTheme();
  const ActiveModeIcon = MODE_META[mode].icon;
  const hasProblems = runtime.problems > 0;

  return (
    <header className="sticky top-0 z-30 flex h-14 shrink-0 items-center gap-3 border-b border-border bg-background/85 px-4 backdrop-blur-sm sm:px-6">
      <Button
        type="button"
        variant="ghost"
        size="icon-sm"
        onClick={onOpenMobileMenu}
        aria-label="打开菜单"
        className="text-muted-foreground lg:hidden"
      >
        <Menu className="size-4" />
      </Button>

      <div className="min-w-0 flex-1">
        {subtitle ? (
          <p className="truncate text-[11px] leading-tight text-subtle-foreground">{subtitle}</p>
        ) : null}
        {/* 移动端抽屉里没有品牌标识，把产品名挂在标题上方，避免首屏只剩「总览」两个字 */}
        {subtitle ? null : (
          <p className="truncate text-[11px] leading-tight text-subtle-foreground lg:hidden">
            bili-routine-rs
          </p>
        )}
        <h2 className="truncate text-[14px] font-semibold leading-tight tracking-tight text-foreground">
          {title}
        </h2>
      </div>

      <div className="flex shrink-0 items-center gap-1">
        <RuntimeBadge runtime={runtime} />

        <Tooltip>
          <TooltipTrigger asChild>
            <Button
              type="button"
              variant="ghost"
              size="icon"
              onClick={onOpenNotifications}
              aria-label={hasProblems ? `通知：${runtime.problems} 个异常` : '通知'}
              className="relative text-muted-foreground hover:text-foreground"
            >
              <Bell className="size-4" />
              {hasProblems ? (
                <span
                  aria-hidden
                  className="absolute right-2 top-2 size-1.5 rounded-full bg-destructive ring-2 ring-background"
                />
              ) : null}
            </Button>
          </TooltipTrigger>
          <TooltipContent side="bottom">
            {hasProblems ? `${runtime.problems} 个账号最近一次执行异常` : '没有新通知'}
          </TooltipContent>
        </Tooltip>

        <ThemeToggle />

        <DropdownMenu>
          <DropdownMenuTrigger asChild>
            <Button
              type="button"
              variant="ghost"
              size="icon"
              aria-label="系统菜单"
              className="text-muted-foreground hover:text-foreground"
            >
              <Settings2 className="size-4" />
            </Button>
          </DropdownMenuTrigger>
          <DropdownMenuContent align="end" className="min-w-[11rem]">
            <DropdownMenuLabel>主题</DropdownMenuLabel>
            {(Object.keys(MODE_META) as ThemeMode[]).map((value) => {
              const meta = MODE_META[value];
              const Icon = meta.icon;
              const active = mode === value;
              return (
                <DropdownMenuItem
                  key={value}
                  onSelect={() => setMode(value)}
                  className={cn(
                    'gap-2',
                    active && 'bg-brand-muted text-brand focus:bg-brand-muted focus:text-brand',
                  )}
                >
                  <Icon className="size-4" />
                  <span className="flex-1">{meta.label}</span>
                  {active ? <span className="size-1.5 rounded-full bg-brand" aria-hidden /> : null}
                </DropdownMenuItem>
              );
            })}
            <DropdownMenuSeparator />
            <DropdownMenuLabel>当前主题</DropdownMenuLabel>
            <div className="flex items-center gap-2 px-2 pb-1.5 text-[12.5px] text-muted-foreground">
              <ActiveModeIcon className="size-3.5" />
              {MODE_META[mode].label}
            </div>
            <DropdownMenuSeparator />
            <DropdownMenuItem onSelect={() => nav('/settings')} className="gap-2">
              <Settings2 className="size-4" />
              系统设置
            </DropdownMenuItem>
            {onLogout ? (
              <DropdownMenuItem
                onSelect={onLogout}
                className="gap-2 text-destructive focus:text-destructive"
              >
                <LogOut className="size-4" />
                退出登录
              </DropdownMenuItem>
            ) : null}
          </DropdownMenuContent>
        </DropdownMenu>
      </div>
    </header>
  );
}
