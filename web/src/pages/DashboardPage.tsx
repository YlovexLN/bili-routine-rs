/**
 * 总览页。
 *
 * 数据来源（后端没有聚合接口，聚合全在前端算）：
 * * `GET /api/accounts`        —— 账号总数 / 正常账号数 / 最近执行
 * * `GET /api/tasks/status`    —— 调度器快照（下次执行、运行中账号）+ 每账号今日任务完成位
 * * `GET /api/logs/recent`     —— 最近执行记录（表格）+ 今日失败数
 *
 * 口径（见 {@link computeTodayStats} / {@link summarize}）：
 * * 今日已完成账号 = 今日至少有一条 `success` 日志的账号数
 * * 今日完成率     = 已完成的启用账号 / 已启用的账号
 * * 失败任务数     = 今日 `failed` 日志条数
 *
 * 页面**不放图表**：规格明确禁止堆砌无意义图表，这里只有指标卡 + 一张最近执行表 + 快捷操作。
 */

import * as React from 'react';
import { useQuery } from '@tanstack/react-query';
import {
  Activity,
  AlertTriangle,
  ArrowRight,
  CalendarClock,
  CheckCircle2,
  CircleDashed,
  ListChecks,
  Pause,
  Play,
  RefreshCw,
  TriangleAlert,
  Users,
  XCircle,
} from 'lucide-react';

import { errorMessage } from '@/api/client';
import { accountsApi, logsApi, settingsApi, tasksApi } from '@/api/endpoints';
import type { Account, AccountStatus, LogEntry, TasksStatusData } from '@/api/types';
import { PageHeader } from '@/components/PageHeader';
import { StatCard, StatGrid } from '@/components/StatCard';
import { EmptyState } from '@/components/EmptyState';
import { AccountAvatar } from '@/components/AccountAvatar';
import { Badge } from '@/components/ui/badge';
import { Button } from '@/components/ui/button';
import { Skeleton } from '@/components/ui/skeleton';
import {
  Tooltip,
  TooltipContent,
  TooltipTrigger,
} from '@/components/ui/tooltip';
import { useNavigate } from '@/components/layout/router';
import { useToast } from '@/hooks/useToast';
import { cn } from '@/lib/utils';
import { formatDateTime, formatRelative } from '@/lib/format';

/** 一次拉多少条日志。后端上限 500，取满以覆盖一天的量。 */
const STATS_LOG_LIMIT = 500;

// ------------------------------------------------------------------ 统计口径

interface TodayStats {
  /** 今日成功日志条数（任务维度，一条 = 一次成功动作） */
  success: number;
  /** 今日失败日志条数 */
  failed: number;
  /** 成功率 = success / (success + failed)；无数据时为 null */
  rate: number | null;
  /** 今日成功日志覆盖到的账号 id */
  doneAccountIds: Set<number>;
}

/** 日志是否属于「本机今天」（按浏览器本地时区切日）。 */
function isToday(iso: string, now: Date): boolean {
  const date = new Date(iso);
  if (Number.isNaN(date.getTime())) return false;
  return (
    date.getFullYear() === now.getFullYear() &&
    date.getMonth() === now.getMonth() &&
    date.getDate() === now.getDate()
  );
}

/**
 * 从近期日志算今日统计。
 *
 * `skipped` / `info` 不计入成功率分母：它们既不是成功也不是失败。
 * 样本上限是最近 `STATS_LOG_LIMIT` 条，日志量特别大的一天会低估。
 */
function computeTodayStats(logs: readonly LogEntry[], now: Date = new Date()): TodayStats {
  let success = 0;
  let failed = 0;
  const doneAccountIds = new Set<number>();

  for (const entry of logs) {
    if (!isToday(entry.created_at, now)) continue;
    if (entry.status === 'success') {
      success += 1;
      if (entry.account_id !== null) doneAccountIds.add(entry.account_id);
    } else if (entry.status === 'failed') {
      failed += 1;
    }
  }

  const attempts = success + failed;
  return {
    success,
    failed,
    rate: attempts === 0 ? null : Math.round((success / attempts) * 100),
    doneAccountIds,
  };
}

/** 把后端账号状态映射成统一的中文文案 + 徽标颜色。 */
const ACCOUNT_STATUS: Record<AccountStatus, { label: string; variant: 'success' | 'warning' | 'destructive' }> = {
  success: { label: '执行成功', variant: 'success' },
  partial: { label: '部分完成', variant: 'warning' },
  failed: { label: '执行失败', variant: 'destructive' },
  relogin: { label: '需要重新登录', variant: 'warning' },
};

// ------------------------------------------------------------------ 子组件

function StatSkeleton({ count = 6 }: { count?: number }) {
  return (
    <StatGrid columns={3}>
      {Array.from({ length: count }, (_, index) => (
        <div key={index} className="rounded-lg border border-border bg-card p-4">
          <Skeleton className="h-3.5 w-24" />
          <Skeleton className="mt-3 h-7 w-16" />
          <Skeleton className="mt-2.5 h-3 w-28" />
        </div>
      ))}
    </StatGrid>
  );
}

function RecentRow({ entry, accountName }: { entry: LogEntry; accountName: string | null }) {
  const level =
    entry.status === 'success'
      ? 'text-success'
      : entry.status === 'failed'
        ? 'text-destructive'
        : entry.status === 'skipped'
          ? 'text-subtle-foreground'
          : 'text-info';

  const label =
    entry.status === 'success'
      ? '执行成功'
      : entry.status === 'failed'
        ? '执行失败'
        : entry.status === 'skipped'
          ? '已跳过'
          : '信息';

  return (
    <li className="flex items-center gap-3 px-4 py-2.5 transition-colors hover:bg-secondary/60">
      <span
        aria-hidden
        className={cn(
          'size-1.5 shrink-0 rounded-full',
          entry.status === 'success'
            ? 'bg-success'
            : entry.status === 'failed'
              ? 'bg-destructive'
              : entry.status === 'skipped'
                ? 'bg-subtle-foreground'
                : 'bg-info',
        )}
      />
      <div className="min-w-0 flex-1">
        <div className="flex items-center gap-2">
          {entry.account_id !== null ? (
            <AccountAvatar name={accountName ?? `#${entry.account_id}`} seed={entry.account_id} size="xs" />
          ) : (
            <span className="grid size-6 shrink-0 place-items-center rounded-full bg-secondary text-subtle-foreground">
              <Activity aria-hidden className="size-3" />
            </span>
          )}
          <span className="truncate text-[13px] font-medium text-foreground">
            {accountName ?? (entry.account_id === null ? '系统' : `账号 #${entry.account_id}`)}
          </span>
          <Badge variant="outline" className="shrink-0 font-mono text-[10.5px] text-muted-foreground">
            {entry.task_type}
          </Badge>
          <span className={cn('shrink-0 text-[11.5px] font-medium', level)}>{label}</span>
        </div>
        <p className="mt-0.5 truncate text-[12px] text-muted-foreground" title={entry.message}>
          {entry.message || '—'}
        </p>
      </div>
      <time
        className="tabular shrink-0 text-[11.5px] text-subtle-foreground"
        dateTime={entry.created_at}
        title={formatDateTime(entry.created_at)}
      >
        {formatRelative(entry.created_at)}
      </time>
    </li>
  );
}

// ------------------------------------------------------------------ 页面

export default function DashboardPage() {
  const nav = useNavigate();
  const { toast } = useToast();
  const [runningAll, setRunningAll] = React.useState(false);
  const [togglingScheduler, setTogglingScheduler] = React.useState(false);

  const accountsQuery = useQuery({
    queryKey: ['accounts'],
    queryFn: ({ signal }) => accountsApi.list(signal),
  });

  const statusQuery = useQuery({
    queryKey: ['tasks', 'status'],
    queryFn: ({ signal }) => tasksApi.status(signal),
    // 运行中的账号会变，总览页停留时定期刷新
    refetchInterval: 15_000,
  });

  const logsQuery = useQuery({
    queryKey: ['logs', 'recent', STATS_LOG_LIMIT],
    queryFn: ({ signal }) => logsApi.recent(STATS_LOG_LIMIT, signal),
    refetchInterval: 15_000,
  });

  const accounts = accountsQuery.data ?? [];
  const status: TasksStatusData | undefined = statusQuery.data;
  const logs = logsQuery.data ?? [];

  const todayStats = React.useMemo(() => computeTodayStats(logs), [logs]);

  const overview = React.useMemo(() => {
    const enabled = accounts.filter((item) => item.enabled);
    const running = status?.scheduler.running_accounts.length ?? 0;
    const done = enabled.filter((item) => todayStats.doneAccountIds.has(item.id)).length;
    return {
      total: accounts.length,
      enabled: enabled.length,
      done,
      running,
      failed: todayStats.failed,
      successCount: todayStats.success,
      rate: enabled.length === 0 ? null : Math.round((done / enabled.length) * 100),
      problems: enabled.filter(
        (item) => item.last_status === 'failed' || item.last_status === 'relogin',
      ).length,
    };
  }, [accounts, status, todayStats]);

  const accountNameById = React.useMemo(() => {
    const map = new Map<number, string>();
    for (const account of accounts) map.set(account.id, account.name);
    return map;
  }, [accounts]);

  const recentLogs = React.useMemo(
    () => logs.slice().sort((a, b) => b.id - a.id).slice(0, 8),
    [logs],
  );
  const schedulerEnabled = status?.scheduler.enabled ?? false;

  const loading =
    (accountsQuery.isPending || statusQuery.isPending || logsQuery.isPending) &&
    accounts.length === 0;

  const firstError = accountsQuery.error ?? statusQuery.error ?? logsQuery.error;

  const refreshAll = React.useCallback(() => {
    void accountsQuery.refetch();
    void statusQuery.refetch();
    void logsQuery.refetch();
  }, [accountsQuery, statusQuery, logsQuery]);

  // ---------------------------------------------------------------- 快捷操作

  const handleRunAll = React.useCallback(async () => {
    if (overview.enabled === 0) {
      toast.info('没有启用的账号', { description: '先到账号管理里启用至少一个账号' });
      return;
    }
    setRunningAll(true);
    const id = toast.loading('正在启动全部账号…');
    try {
      const result = await accountsApi.runAll();
      const accepted = 'accepted' in result ? result.accepted : false;
      if (accepted) {
        toast.update(id, {
          variant: 'success',
          title: '已提交执行',
          description: '结果以后端返回为准，可到执行日志查看进度',
        });
        void statusQuery.refetch();
      } else {
        toast.update(id, { variant: 'info', title: '未启动', description: '后端未接受本次执行' });
      }
    } catch (error) {
      toast.dismiss(id);
      toast.error(error);
    } finally {
      setRunningAll(false);
    }
  }, [overview.enabled, statusQuery, toast]);

  const handleToggleScheduler = React.useCallback(async () => {
    setTogglingScheduler(true);
    const next = !schedulerEnabled;
    const id = toast.loading(next ? '正在启用定时调度…' : '正在暂停定时调度…');
    try {
      // 后端要求整份 Settings 覆盖写，先读再改，避免把其它字段冲成默认值
      const current = await settingsApi.get();
      const saved = await settingsApi.save({
        ...current,
        schedule: { ...current.schedule, enabled: next },
      });
      toast.update(id, {
        variant: 'success',
        title: saved.settings.schedule.enabled ? '定时调度已启用' : '定时调度已暂停',
        description: saved.settings.schedule.enabled
          ? `Cron ${saved.settings.schedule.cron}（${saved.settings.timezone}）`
          : '调度已停用，仍可手动执行',
      });
      void statusQuery.refetch();
    } catch (error) {
      toast.dismiss(id);
      toast.error(error);
    } finally {
      setTogglingScheduler(false);
    }
  }, [schedulerEnabled, statusQuery, toast]);

  // ---------------------------------------------------------------- 渲染

  if (firstError && accounts.length === 0) {
    return (
      <div className="flex flex-col gap-5">
        <PageHeader
          title="总览"
          description="所有账号今天的执行情况与最近一次运行记录"
        />
        <EmptyState
          tone="error"
          icon={TriangleAlert}
          title="数据加载失败"
          description={errorMessage(firstError)}
          action={
            <Button onClick={refreshAll} loading={accountsQuery.isFetching}>
              <RefreshCw aria-hidden />
              重试
            </Button>
          }
        />
      </div>
    );
  }

  return (
    <div className="flex flex-col gap-5">
      <PageHeader
        title="总览"
        description="所有账号今天的执行情况与最近一次运行记录"
        actions={
          <>
            <Button
              variant="outline"
              onClick={refreshAll}
              loading={accountsQuery.isFetching || statusQuery.isFetching}
            >
              <RefreshCw aria-hidden />
              刷新
            </Button>
            <Button onClick={() => void handleRunAll()} loading={runningAll}>
              <Play aria-hidden />
              立即执行
            </Button>
          </>
        }
      />

      {/* 指标卡 */}
      {loading ? (
        <StatSkeleton />
      ) : (
        <StatGrid columns={3}>
          <StatCard
            label="管理账号"
            value={overview.enabled}
            total={overview.total}
            unit="个启用"
            icon={Users}
            hint={
              overview.problems > 0 ? (
                <span className="text-warning">{overview.problems} 个账号需要处理</span>
              ) : (
                '全部账号状态正常'
              )
            }
            extra={
              overview.problems > 0 ? (
                <Badge variant="warning" className="gap-1">
                  <AlertTriangle aria-hidden className="size-3" />
                  {overview.problems}
                </Badge>
              ) : null
            }
          />

          <StatCard
            label="今日已完成账号"
            value={overview.done}
            total={overview.enabled}
            icon={CheckCircle2}
            hint={
              overview.enabled === 0
                ? '还没有启用的账号'
                : `今日共 ${overview.successCount} 条成功记录`
            }
          />

          <StatCard
            label="正在执行"
            value={overview.running}
            icon={Activity}
            tone={overview.running > 0 ? 'brand' : 'neutral'}
            hint={
              overview.running > 0 ? (
                <span className="inline-flex items-center gap-1 text-brand">
                  <span className="relative flex size-1.5">
                    <span className="absolute inline-flex size-full animate-ping rounded-full bg-brand opacity-60" />
                    <span className="relative inline-flex size-1.5 rounded-full bg-brand" />
                  </span>
                  任务执行中
                </span>
              ) : (
                '当前空闲'
              )
            }
          />

          <StatCard
            label="今日失败"
            value={overview.failed}
            icon={XCircle}
            tone={overview.failed > 0 ? 'destructive' : 'neutral'}
            hint={overview.failed > 0 ? '点击下方「查看失败」定位问题' : '今日没有失败记录'}
          />

          <StatCard
            label="今日完成率"
            value={overview.rate === null ? '—' : `${overview.rate}%`}
            icon={overview.rate === null ? CircleDashed : CheckCircle2}
            hint={
              overview.rate === null
                ? '今日还没有执行记录'
                : `${overview.done} / ${overview.enabled} 个启用账号已完成`
            }
          >
            {overview.rate === null ? null : (
              <div
                className="h-1.5 w-full overflow-hidden rounded-full bg-secondary"
                role="progressbar"
                aria-valuemin={0}
                aria-valuemax={100}
                aria-valuenow={overview.rate}
                aria-label="今日完成率"
              >
                <div
                  className="h-full rounded-full bg-brand transition-[width] duration-200"
                  style={{ width: `${overview.rate}%` }}
                />
              </div>
            )}
          </StatCard>

          <StatCard
            label="下次自动执行"
            value={
              schedulerEnabled ? (
                <span className="text-[18px] leading-7">
                  {status?.scheduler.next_run ? formatRelative(status?.scheduler.next_run) : '待计算'}
                </span>
              ) : (
                <span className="text-[18px] leading-7 text-muted-foreground">已暂停</span>
              )
            }
            icon={CalendarClock}
            tone={schedulerEnabled ? 'neutral' : 'warning'}
            hint={
              schedulerEnabled
                ? status?.scheduler.next_run
                  ? `${formatDateTime(status.scheduler.next_run)} · Cron ${status.scheduler.cron}`
                  : `Cron ${status?.scheduler.cron ?? ''} · ${status?.scheduler.timezone ?? ''}`
                : '关闭后只能用「立即执行」手动触发'
            }
          />
        </StatGrid>
      )}

      <div className="grid grid-cols-1 gap-4 xl:grid-cols-3">
        {/* 最近执行 */}
        <section
          aria-labelledby="recent-runs-heading"
          className="flex flex-col overflow-hidden rounded-lg border border-border bg-card xl:col-span-2"
        >
          <header className="flex items-center justify-between gap-3 border-b border-border px-4 py-3">
            <h2 id="recent-runs-heading" className="text-[14px] font-semibold text-foreground">
              最近执行
            </h2>
            <Button variant="ghost" size="sm" onClick={() => nav('/logs')}>
              全部日志
              <ArrowRight aria-hidden />
            </Button>
          </header>

          {logsQuery.isPending && logs.length === 0 ? (
            <div className="flex flex-col gap-2 p-4">
              {Array.from({ length: 5 }, (_, index) => (
                <div key={index} className="flex items-center gap-3">
                  <Skeleton className="size-6 rounded-full" />
                  <Skeleton className="h-3.5 w-32" />
                  <Skeleton className="h-3.5 flex-1" />
                </div>
              ))}
            </div>
          ) : logsQuery.error && logs.length === 0 ? (
            <div className="p-4">
              <EmptyState
                tone="error"
                size="compact"
                title="最近执行加载失败"
                description={errorMessage(logsQuery.error)}
                action={
                  <Button size="sm" variant="outline" onClick={() => void logsQuery.refetch()}>
                    重试
                  </Button>
                }
              />
            </div>
          ) : recentLogs.length === 0 ? (
            <div className="p-4">
              <EmptyState
                size="compact"
                title="暂无执行记录"
                description="运行一次任务后，这里会显示每个账号的执行结果。"
                action={
                  <Button size="sm" onClick={() => void handleRunAll()} loading={runningAll}>
                    <Play aria-hidden />
                    立即执行
                  </Button>
                }
              />
            </div>
          ) : (
            <ul className="divide-y divide-border">
              {recentLogs.map((entry) => (
                <RecentRow
                  key={entry.id}
                  entry={entry}
                  accountName={entry.account_id === null ? null : accountNameById.get(entry.account_id) ?? null}
                />
              ))}
            </ul>
          )}
        </section>

        {/* 快捷操作 + 待处理 */}
        <div className="flex flex-col gap-4">
          <section
            aria-labelledby="quick-actions-heading"
            className="rounded-lg border border-border bg-card p-4"
          >
            <h2 id="quick-actions-heading" className="text-[14px] font-semibold text-foreground">
              快捷操作
            </h2>
            <div className="mt-3 flex flex-col gap-2">
              <Button
                onClick={() => void handleRunAll()}
                loading={runningAll}
                disabled={overview.enabled === 0}
                className="w-full justify-start"
              >
                <Play aria-hidden />
                立即执行全部账号
              </Button>

              <Button
                variant="outline"
                onClick={() => void handleToggleScheduler()}
                loading={togglingScheduler}
                className="w-full justify-start"
              >
                {schedulerEnabled ? <Pause aria-hidden /> : <Play aria-hidden />}
                {schedulerEnabled ? '暂停定时调度' : '启用定时调度'}
              </Button>

              <Button
                variant="outline"
                onClick={() => nav('/logs')}
                className="w-full justify-start"
              >
                <TriangleAlert aria-hidden />
                查看失败任务
                {overview.failed > 0 ? (
                  <Badge variant="destructive" className="ml-auto tabular">
                    {overview.failed}
                  </Badge>
                ) : null}
              </Button>

              <Button
                variant="outline"
                onClick={() => nav('/accounts')}
                className="w-full justify-start"
              >
                <Users aria-hidden />
                管理账号
                <Badge variant="outline" className="ml-auto tabular">
                  {overview.total}
                </Badge>
              </Button>

              <Button
                variant="ghost"
                onClick={() => nav('/tasks')}
                className="w-full justify-start text-muted-foreground"
              >
                <ListChecks aria-hidden />
                配置每日任务
              </Button>
            </div>
          </section>

          {overview.problems > 0 ? (
            <section
              aria-labelledby="problems-heading"
              className="rounded-lg border border-warning/30 bg-warning/5 p-4"
            >
              <h2
                id="problems-heading"
                className="flex items-center gap-2 text-[14px] font-semibold text-foreground"
              >
                <TriangleAlert aria-hidden className="size-4 text-warning" />
                需要处理
              </h2>
              <ul className="mt-2 flex flex-col gap-2">
                {accounts
                  .filter(
                    (item) =>
                      item.enabled &&
                      (item.last_status === 'failed' || item.last_status === 'relogin'),
                  )
                  .slice(0, 4)
                  .map((account: Account) => {
                    const meta = account.last_status ? ACCOUNT_STATUS[account.last_status] : null;
                    return (
                      <li key={account.id} className="flex items-center gap-2">
                        <AccountAvatar name={account.name} seed={account.id} size="xs" />
                        <span className="min-w-0 flex-1 truncate text-[12.5px] text-foreground">
                          {account.name}
                        </span>
                        {meta ? (
                          <Badge variant={meta.variant} className="shrink-0">
                            {meta.label}
                          </Badge>
                        ) : null}
                      </li>
                    );
                  })}
              </ul>
              <Button
                variant="ghost"
                size="sm"
                className="mt-2 w-full justify-start px-0 text-muted-foreground hover:bg-transparent"
                onClick={() => nav('/accounts')}
              >
                去账号管理处理
                <ArrowRight aria-hidden />
              </Button>
            </section>
          ) : null}
        </div>
      </div>

      {/* 状态栏提示：调度状态 */}
      <Tooltip>
        <TooltipTrigger asChild>
          <p className="flex flex-wrap items-center gap-x-2 gap-y-1 text-[12px] text-subtle-foreground">
            <span
              className={cn(
                'inline-flex items-center gap-1.5',
                schedulerEnabled ? 'text-success' : 'text-warning',
              )}
            >
              <span
                aria-hidden
                className={cn(
                  'size-1.5 rounded-full',
                  schedulerEnabled ? 'bg-success' : 'bg-warning',
                )}
              />
              {schedulerEnabled ? '定时调度运行中' : '定时调度已暂停'}
            </span>
            <span aria-hidden>·</span>
            <span>数据每 15 秒自动刷新</span>
            {status ? (
              <>
                <span aria-hidden>·</span>
                <span className="font-mono">
                  {status.scheduler.cron} / {status.scheduler.timezone}
                </span>
              </>
            ) : null}
          </p>
        </TooltipTrigger>
        <TooltipContent>
          任务执行结果一律以后端返回为准，本页只做展示聚合。
        </TooltipContent>
      </Tooltip>
    </div>
  );
}
