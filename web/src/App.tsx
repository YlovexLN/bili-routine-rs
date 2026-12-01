/**
 * 路由表 + 全局 Provider。
 *
 * 不引入 react-router：路由由 `@/components/layout/router` 的极简 history 实现接管。
 * 服务端 `src/web/spa.rs` 对任何非 `/api`、非 `/assets` 的路径回退 `index.html`。
 *
 * Provider 顺序（从外到内）：
 * `RouterProvider` → `QueryClientProvider` → `ToastProvider` → 页面
 * 路由在最外层，因为页面标题、导航选中态都要读 pathname。
 */

import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { AlertTriangle } from 'lucide-react';

import { EmptyState } from '@/components/EmptyState';
import { AppLayout } from '@/components/layout/AppLayout';
import { findActiveNav } from '@/components/layout/navigation';
import { RouterProvider, usePathname, useNavigate } from '@/components/layout/router';
import { Button } from '@/components/ui/button';
import { ToastProvider } from '@/hooks/useToast';
import { ApiError } from '@/api/client';
import AccountsPage from '@/pages/AccountsPage';
import DashboardPage from '@/pages/DashboardPage';
import LoginPage from '@/pages/LoginPage';
import LogsPage from '@/pages/LogsPage';
import SettingsPage from '@/pages/SettingsPage';
import SchedulePage from '@/pages/SchedulePage';
import TasksPage from '@/pages/TasksPage';

const queryClient = new QueryClient({
  defaultOptions: {
    queries: {
      // 本地单用户后台：切页面回来不该再转一次圈
      staleTime: 10_000,
      refetchOnWindowFocus: false,
      retry: (failureCount, error) => {
        // 401/403 重试没意义（要重新登录或补 CSRF），网络抖动才重试
        if (error instanceof ApiError && error.status >= 400 && error.status < 500) return false;
        return failureCount < 2;
      },
    },
    mutations: { retry: false },
  },
});

/** 未匹配路径的兜底页。 */
function NotFoundPage() {
  const nav = useNavigate();
  const pathname = usePathname();
  return (
    <EmptyState
      icon={AlertTriangle}
      tone="warning"
      title="页面不存在"
      description={
        <>
          没有与 <code className="font-mono text-foreground">{pathname}</code> 对应的页面，
          可能是链接写错或页面已移除。
        </>
      }
      action={<Button onClick={() => nav('/')}>回到总览</Button>}
    />
  );
}

/**
 * 按当前路径选择页面。
 *
 * `/login` 是唯一不使用 `AppLayout` 的路由：登录页自己占满整屏，也不需要侧边栏。
 * 嵌套路由（目前只有 `/tasks/:id`）用 `startsWith` 判断。
 */
function Routes() {
  const pathname = usePathname();

  if (pathname === '/login') return <LoginPage />;

  const page = ((): { title: string; subtitle?: string; node: React.ReactNode } => {
    switch (pathname) {
      case '/':
        return { title: '总览', subtitle: 'bili-routine-rs 工作台', node: <DashboardPage /> };
      case '/accounts':
        return { title: '账号管理', subtitle: '管理 · 账号', node: <AccountsPage /> };
      case '/tasks':
        return { title: '每日任务', subtitle: '管理 · 任务', node: <TasksPage /> };
      case '/schedule':
        return { title: '任务调度', subtitle: '管理 · 调度', node: <SchedulePage /> };
      case '/logs':
        return { title: '执行日志', subtitle: '运维 · 日志', node: <LogsPage /> };
      case '/settings':
        return { title: '系统设置', subtitle: '运维 · 设置', node: <SettingsPage /> };
      default:
        return {
          title: findActiveNav(pathname)?.label ?? '页面不存在',
          node: <NotFoundPage />,
        };
    }
  })();

  return (
    <AppLayout title={page.title} subtitle={page.subtitle}>
      {page.node}
    </AppLayout>
  );
}

export default function App() {
  return (
    <RouterProvider>
      <QueryClientProvider client={queryClient}>
        <ToastProvider>
          <Routes />
        </ToastProvider>
      </QueryClientProvider>
    </RouterProvider>
  );
}
