/**
 * 应用外壳：Sidebar + Header + Main。
 *
 * 布局约束：
 * * Sidebar 固定定位，宽 240px（折叠 64px）；主区域用 `padding-left` 让位，
 *   而不是 `margin` —— 这样内部 `sticky` 的 Header 能贴着滚动容器顶端。
 * * Main 统一左右内边距：移动端 16px、平板 24px、桌面 32px；内容最大宽 1280px 居中，
 *   避免超宽屏上表格被拉成一条线。
 * * 页面只负责内容，标题区用 `PageHeader`，结构由各页自己保持一致。
 */

import * as React from 'react';

import { AppHeader } from '@/components/layout/AppHeader';
import { Sidebar as AppSidebar, type RuntimeSummary } from '@/components/layout/AppSidebar';
import { SIDEBAR_COLLAPSED_KEY } from '@/components/layout/navigation';
import { useNavigate } from '@/components/layout/router';
import { TooltipProvider } from '@/components/ui/tooltip';
import { authApi, systemApi, tasksApi } from '@/api/endpoints';
import type { AccountTaskStatus, TasksStatusData } from '@/api/types';
import { cn } from '@/lib/utils';

export interface AppLayoutProps {
  children: React.ReactNode;
  /** 页头标题，由路由决定。 */
  title: string;
  /** 页头副标题（如「管理 / 账号管理」）。 */
  subtitle?: string;
  /** 外部注入的状态（一般来自页面已缓存的 `/api/tasks/status`）。不传则内部自己拉。 */
  status?: TasksStatusData | null;
}

function readCollapsed(): boolean {
  try {
    return window.localStorage.getItem(SIDEBAR_COLLAPSED_KEY) === '1';
  } catch {
    return false;
  }
}

function summarize(
  status: TasksStatusData | null,
  version: string | null,
): RuntimeSummary & { problems: number } {
  if (!status) {
    return { running: 0, schedulerEnabled: false, version, problems: 0 };
  }
  const running = status.scheduler.running_accounts.length;
  const problems = status.accounts.filter(
    (account: AccountTaskStatus) =>
      account.enabled && (account.last_status === 'failed' || account.last_status === 'relogin'),
  ).length;
  return {
    running,
    schedulerEnabled: status.scheduler.enabled,
    version,
    problems,
  };
}

/** `/api/version` 免认证，成功一次就不再变，挂载时拉取即可。 */
function useVersion(): string | null {
  const [version, setVersion] = React.useState<string | null>(null);
  React.useEffect(() => {
    let alive = true;
    systemApi
      .version()
      .then((info) => {
        if (alive) setVersion(info.version);
      })
      .catch(() => {
        // 拿不到版本就不显示，状态条不因此报错
      });
    return () => {
      alive = false;
    };
  }, []);
  return version;
}

/**
 * 兜底拉取 `/api/tasks/status`。页面上（用 TanStack Query）已有缓存时由页面传入 `status`，
 * 这里的请求只在注入缺失时兜底，失败静默 —— 状态条不该把页面搞挂。
 */
function useRuntimeStatus(injected: TasksStatusData | null | undefined): TasksStatusData | null {
  const [status, setStatus] = React.useState<TasksStatusData | null>(null);

  React.useEffect(() => {
    if (injected !== undefined) return;
    let alive = true;
    tasksApi
      .status()
      .then((data) => {
        if (alive) setStatus(data);
      })
      .catch(() => {
        // 未登录 / 网络异常：状态条保持「已暂停」，页面自己有错误态
      });
    return () => {
      alive = false;
    };
  }, [injected]);

  return injected === undefined ? status : injected;
}

export function AppLayout({ children, title, subtitle, status }: AppLayoutProps) {
  const nav = useNavigate();
  const resolvedStatus = useRuntimeStatus(status);
  const [collapsed, setCollapsed] = React.useState<boolean>(readCollapsed);
  const [mobileOpen, setMobileOpen] = React.useState(false);

  const toggleCollapse = React.useCallback(() => {
    setCollapsed((previous) => {
      const next = !previous;
      try {
        window.localStorage.setItem(SIDEBAR_COLLAPSED_KEY, next ? '1' : '0');
      } catch {
        // 存不进去只影响下次打开
      }
      return next;
    });
  }, []);

  const closeMobile = React.useCallback(() => setMobileOpen(false), []);

  // 抽屉打开时锁滚动 + Esc 关闭
  React.useEffect(() => {
    if (!mobileOpen) return;
    const previousOverflow = document.body.style.overflow;
    document.body.style.overflow = 'hidden';
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key === 'Escape') setMobileOpen(false);
    };
    window.addEventListener('keydown', onKeyDown);
    return () => {
      document.body.style.overflow = previousOverflow;
      window.removeEventListener('keydown', onKeyDown);
    };
  }, [mobileOpen]);

  const version = useVersion();
  const summary = React.useMemo(
    () => summarize(resolvedStatus, version),
    [resolvedStatus, version],
  );

  const logout = React.useCallback(() => {
    void authApi.logout().finally(() => nav('/login', { replace: true }));
  }, [nav]);

  return (
    <TooltipProvider delayDuration={200}>
      <div className="min-h-screen bg-background text-foreground">
        <AppSidebar
          collapsed={collapsed}
          onToggleCollapse={toggleCollapse}
          mobileOpen={mobileOpen}
          onCloseMobile={closeMobile}
          runtime={summary}
        />

        <div
          className={cn(
            'flex min-h-screen flex-col',
            'transition-[padding] duration-200',
            collapsed ? 'lg:pl-16' : 'lg:pl-60',
          )}
        >
          <AppHeader
            title={title}
            subtitle={subtitle}
            runtime={summary}
            onOpenMobileMenu={() => setMobileOpen(true)}
            onOpenNotifications={() => nav('/logs')}
            onLogout={logout}
          />

          <main className="mx-auto w-full max-w-[1280px] flex-1 px-4 py-6 sm:px-6 lg:px-8">
            {children}
          </main>
        </div>
      </div>
    </TooltipProvider>
  );
}
