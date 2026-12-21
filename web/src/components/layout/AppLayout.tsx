/** 应用外壳：侧边栏 + 顶栏 + 主内容区。 */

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

function useVersion(): string | null {
  const [version, setVersion] = React.useState<string | null>(null);
  React.useEffect(() => {
    let alive = true;
    systemApi
      .version()
      .then((info) => {
        if (alive) setVersion(info.version);
      })
      .catch(() => {});
    return () => {
      alive = false;
    };
  }, []);
  return version;
}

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
      .catch(() => {});
    return () => {
      alive = false;
    };
  }, [injected]);

  return injected === undefined ? status : injected;
}

export function AppLayout({ children, status }: AppLayoutProps) {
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
        // ignore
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
            runtime={summary}
            onOpenMobileMenu={() => setMobileOpen(true)}
            onOpenNotifications={() => nav('/logs')}
            onLogout={logout}
          />

          <main className="mx-auto w-full max-w-[1280px] min-w-0 flex-1 overflow-x-clip px-4 py-5 sm:px-6 sm:py-7 lg:px-8">
            {children}
          </main>
        </div>
      </div>
    </TooltipProvider>
  );
}
