/** 应用根组件：路由表与全局 Provider。 */

import { QueryClient, QueryClientProvider } from '@tanstack/react-query';
import { AlertTriangle } from 'lucide-react';

import { EmptyState } from '@/components/EmptyState';
import { AppLayout } from '@/components/layout/AppLayout';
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
      staleTime: 10_000,
      refetchOnWindowFocus: false,
      retry: (failureCount, error) => {
        if (error instanceof ApiError && error.status >= 400 && error.status < 500) return false;
        return failureCount < 2;
      },
    },
    mutations: { retry: false },
  },
});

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
          没有与 <code className="tabular-nums font-mono text-foreground">{pathname}</code> 对应的页面，
          可能是链接写错或页面已移除。
        </>
      }
      action={<Button onClick={() => nav('/')}>回到总览</Button>}
    />
  );
}

function Routes() {
  const pathname = usePathname();

  if (pathname === '/login') return <LoginPage />;

  const node = ((): React.ReactNode => {
    switch (pathname) {
      case '/':
        return <DashboardPage />;
      case '/accounts':
        return <AccountsPage />;
      case '/tasks':
        return <TasksPage />;
      case '/schedule':
        return <SchedulePage />;
      case '/logs':
        return <LogsPage />;
      case '/settings':
        return <SettingsPage />;
      default:
        return <NotFoundPage />;
    }
  })();

  return <AppLayout>{node}</AppLayout>;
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
