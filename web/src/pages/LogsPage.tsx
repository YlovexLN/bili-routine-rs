/** 执行日志：历史日志、SSE 实时流与运行记录。 */

import * as React from 'react';
import { useQuery } from '@tanstack/react-query';
import {
  ArrowDownToLine,
  Ban,
  CircleDot,
  Clock3,
  Copy,
  Filter,
  History,
  Pause,
  Play,
  RefreshCw,
  Search,
  ScrollText,
  Trash2,
  TriangleAlert,
  Wifi,
  WifiOff,
  X,
} from 'lucide-react';

import { errorMessage } from '@/api/client';
import { accountsApi, logsApi } from '@/api/endpoints';
import type { LogEntry, LogLevel, RunRecord } from '@/api/types';
import { PageHeader } from '@/components/PageHeader';
import { EmptyState } from '@/components/EmptyState';
import { Badge } from '@/components/ui/badge';
import { Button } from '@/components/ui/button';
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogHeader,
  DialogTitle,
} from '@/components/ui/dialog';
import { Input } from '@/components/ui/input';
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from '@/components/ui/select';
import { Tabs, TabsContent, TabsList, TabsTrigger } from '@/components/ui/tabs';
import { useSse } from '@/hooks/useSse';
import type { SseLine } from '@/hooks/useSse';
import { useToast } from '@/hooks/useToast';
import { cn } from '@/lib/utils';
import { formatClock, formatDateTime } from '@/lib/format';

const HISTORY_LIMIT = 500;
const SSE_BUFFER = 800;

// ------------------------------------------------------------------ 归一化

type Tone = LogLevel | 'event' | 'error';

interface LogRow {
  key: string;
  at: string;
  tone: Tone;
  task: string;
  status: string;
  message: string;
  accountId: number | null;
  accountName: string | null;
  durationMs: number | null;
  source: 'history' | 'live';
}

const LEVEL_META: Record<Tone, { label: string; text: string; tag: string; badge: 'success' | 'destructive' | 'secondary' | 'outline' | 'warning' }> = {
  success: { label: '执行成功', text: 'text-success', tag: 'bg-success/15 text-success', badge: 'success' },
  failed: { label: '执行失败', text: 'text-destructive', tag: 'bg-destructive/15 text-destructive', badge: 'destructive' },
  skipped: { label: '已跳过', text: 'text-subtle-foreground', tag: 'bg-muted-foreground/15 text-subtle-foreground', badge: 'secondary' },
  info: { label: '信息', text: 'text-info', tag: 'bg-info/15 text-info', badge: 'outline' },
  event: { label: '事件', text: 'text-muted-foreground', tag: 'bg-muted-foreground/15 text-muted-foreground', badge: 'outline' },
  error: { label: '错误', text: 'text-destructive', tag: 'bg-destructive/15 text-destructive', badge: 'destructive' },
};

const RUN_STATUS_META: Record<string, { label: string; variant: 'success' | 'warning' | 'destructive' | 'default' | 'secondary' }> = {
  success: { label: '全部完成', variant: 'success' },
  partial: { label: '部分完成', variant: 'warning' },
  failed: { label: '执行失败', variant: 'destructive' },
  relogin: { label: '需重新登录', variant: 'warning' },
  running: { label: '执行中', variant: 'default' },
};

const EVENT_LABEL: Record<string, string> = {
  task_log: '任务日志',
  run_started: '开始执行',
  run_finished: '执行结束',
  scheduler_changed: '调度变更',
  error: '错误',
};

function levelOf(status: string): LogLevel {
  return status === 'success' || status === 'failed' || status === 'skipped' || status === 'info'
    ? status
    : 'info';
}

function readDuration(entry: LogEntry): number | null {
  const raw = (entry as LogEntry & { duration_ms?: unknown }).duration_ms;
  return typeof raw === 'number' && Number.isFinite(raw) ? raw : null;
}

function formatDuration(ms: number | null): string {
  if (ms === null) return '—';
  if (ms < 1000) return `${Math.round(ms)} ms`;
  if (ms < 60_000) return `${(ms / 1000).toFixed(2)} s`;
  return `${Math.floor(ms / 60_000)}m ${Math.round((ms % 60_000) / 1000)}s`;
}

function fromHistory(entry: LogEntry): LogRow {
  const level = levelOf(entry.status);
  return {
    key: `log-${entry.id}`,
    at: entry.created_at,
    tone: level,
    task: entry.task_type,
    status: entry.status,
    message: entry.message,
    accountId: entry.account_id,
    accountName: entry.account_name,
    durationMs: readDuration(entry),
    source: 'history',
  };
}

function fromSse(line: SseLine): LogRow {
  const log = line.log;
  const tone: Tone = log ? levelOf(log.status) : line.kind === 'error' ? 'error' : 'event';
  return {
    key: `sse-${line.seq}`,
    at: line.receivedAt,
    tone,
    task: log?.task_type ?? (EVENT_LABEL[String(line.kind)] ?? String(line.kind)),
    status: log?.status ?? String(line.kind),
    message: log?.message ?? line.message,
    accountId: log?.account_id ?? null,
    accountName: null,
    durationMs: null,
    source: 'live',
  };
}

/** 实时事件只带 `account_id`，账号名从账号表反查后补上。 */
function withAccountName(row: LogRow, names: ReadonlyMap<number, string>): LogRow {
  if (row.accountName !== null || row.accountId === null) return row;
  const name = names.get(row.accountId);
  return name ? { ...row, accountName: name } : row;
}

// ------------------------------------------------------------------ 时间范围

type RangeKey = 'all' | '15m' | '1h' | '24h' | 'today';

const RANGE_OPTIONS: ReadonlyArray<{ value: RangeKey; label: string; ms: number | null }> = [
  { value: 'all', label: '全部', ms: null },
  { value: '15m', label: '近 15 分钟', ms: 15 * 60_000 },
  { value: '1h', label: '近 1 小时', ms: 60 * 60_000 },
  { value: '24h', label: '近 24 小时', ms: 24 * 60 * 60_000 },
  { value: 'today', label: '今天', ms: null },
];

function inRange(at: string, range: RangeKey, now: number): boolean {
  const time = new Date(at).getTime();
  if (Number.isNaN(time)) return false;
  if (range === 'all') return true;
  if (range === 'today') {
    const date = new Date(time);
    const current = new Date(now);
    return (
      date.getFullYear() === current.getFullYear() &&
      date.getMonth() === current.getMonth() &&
      date.getDate() === current.getDate()
    );
  }
  const option = RANGE_OPTIONS.find((item) => item.value === range);
  if (!option || option.ms === null) return true;
  return now - time <= option.ms;
}

// ------------------------------------------------------------------ 单行

const LogLine = React.memo(function LogLine({
  row,
  active,
  onSelect,
}: {
  row: LogRow;
  active: boolean;
  onSelect: (row: LogRow) => void;
}) {
  const meta = LEVEL_META[row.tone];
  const accountLabel =
    row.accountName ?? (row.accountId === null ? '系统' : `#${row.accountId}`);

  return (
    <button
      type="button"
      onClick={() => onSelect(row)}
      className={cn(
        'flex w-full flex-col gap-1 px-3 py-2 text-left sm:grid sm:grid-cols-[auto_auto_auto_1fr_auto] sm:items-start sm:gap-2 sm:py-1',
        'border-b border-border font-mono text-[0.75rem] leading-5 transition-colors duration-150',
        'hover:bg-secondary/60 focus-visible:bg-secondary focus-visible:outline-none',
        active && 'bg-secondary',
      )}
    >
      <div className="flex flex-wrap items-center gap-1.5 sm:contents">
      <span className="tabular-nums shrink-0 select-none text-subtle-foreground" title={formatDateTime(row.at)}>
        {formatClock(row.at)}
      </span>

      <span
        className={cn(
          'shrink-0 select-none rounded px-1.5 text-[0.65625rem] font-semibold uppercase leading-4',
          meta.tag,
        )}
      >
        {row.tone === 'success' ? 'OK' : row.tone === 'failed' || row.tone === 'error' ? 'ERR' : row.tone === 'skipped' ? 'SKIP' : row.tone === 'info' ? 'INFO' : 'EVT'}
      </span>

      <span className="max-w-[9rem] shrink-0 truncate text-subtle-foreground" title={accountLabel}>
        {accountLabel}
      </span>
      {row.durationMs !== null ? (
        <span className="tabular-nums ml-auto shrink-0 select-none text-muted-foreground sm:hidden">
          {formatDuration(row.durationMs)}
        </span>
      ) : null}
      </div>

      <span className="min-w-0 break-words">
        <span className="mr-1.5 text-subtle-foreground">[{row.task}]</span>
        <span className={cn('whitespace-pre-wrap break-words', meta.text)}>{row.message}</span>
      </span>

      <span className="tabular-nums hidden shrink-0 select-none text-muted-foreground sm:inline">
        {row.durationMs === null ? '' : formatDuration(row.durationMs)}
      </span>
    </button>
  );
});

// ------------------------------------------------------------------ 页面

export default function LogsPage() {
  const { toast } = useToast();

  const [view, setView] = React.useState<'stream' | 'runs'>('stream');
  const [search, setSearch] = React.useState('');
  const [levelFilter, setLevelFilter] = React.useState<'all' | LogLevel>('all');
  const [accountFilter, setAccountFilter] = React.useState<'all' | number>('all');
  const [taskFilter, setTaskFilter] = React.useState<'all' | string>('all');
  const [range, setRange] = React.useState<RangeKey>('all');
  const [paused, setPaused] = React.useState(false);
  const [atBottom, setAtBottom] = React.useState(true);
  const [clearedThrough, setClearedThrough] = React.useState(-1);
  const [selected, setSelected] = React.useState<LogRow | null>(null);

  const scrollRef = React.useRef<HTMLDivElement>(null);
  const programmatic = React.useRef(false);

  const historyQuery = useQuery({
    queryKey: ['logs', 'recent', HISTORY_LIMIT],
    queryFn: ({ signal }) => logsApi.recent(HISTORY_LIMIT, signal),
  });

  const runsQuery = useQuery({
    queryKey: ['logs', 'runs', 100],
    queryFn: ({ signal }) => logsApi.runs(100, signal),
    refetchInterval: view === 'runs' ? 15_000 : false,
  });

  const accountsQuery = useQuery({
    queryKey: ['accounts'],
    queryFn: ({ signal }) => accountsApi.list(signal),
    staleTime: 60_000,
  });

  const { lines, connected, error: sseError, reconnect } = useSse({ maxLines: SSE_BUFFER });

  const accountNameById = React.useMemo(() => {
    const map = new Map<number, string>();
    for (const account of accountsQuery.data ?? []) map.set(account.id, account.name);
    return map;
  }, [accountsQuery.data]);

  const history = React.useMemo(
    () => (historyQuery.data ?? []).slice().reverse().map(fromHistory),
    [historyQuery.data],
  );

  const live = React.useMemo(
    () =>
      lines
        .filter((line) => line.seq > clearedThrough)
        .map(fromSse)
        .map((row) => withAccountName(row, accountNameById)),
    [lines, clearedThrough, accountNameById],
  );

  const rows = React.useMemo(() => history.concat(live), [history, live]);

  const taskOptions = React.useMemo(() => {
    const set = new Set<string>();
    for (const row of rows) if (row.source === 'history' || row.tone !== 'event') set.add(row.task);
    return Array.from(set).sort();
  }, [rows]);

  const now = Date.now();
  const filtered = React.useMemo(() => {
    const keyword = search.trim().toLowerCase();
    return rows.filter((row) => {
      if (levelFilter !== 'all' && row.tone !== levelFilter) {
        // 「执行失败」筛选同时包含 SSE 的 error 事件，避免漏掉调度器报错
        if (!(levelFilter === 'failed' && row.tone === 'error')) return false;
      }
      if (accountFilter !== 'all' && row.accountId !== accountFilter) return false;
      if (taskFilter !== 'all' && row.task !== taskFilter) return false;
      if (!inRange(row.at, range, now)) return false;
      if (!keyword) return true;
      const accountLabel = row.accountName ?? '';
      return (
        row.message.toLowerCase().includes(keyword) ||
        row.task.toLowerCase().includes(keyword) ||
        accountLabel.toLowerCase().includes(keyword)
      );
    });
  }, [accountFilter, levelFilter, now, range, rows, search, taskFilter]);

  // 暂停时冻结当前渲染内容（新事件照常在缓冲里累积，继续后一次性显示）
  const frozen = React.useRef<LogRow[]>(filtered);
  if (!paused) frozen.current = filtered;
  const visible = paused ? frozen.current : filtered;

  const scrollToBottom = React.useCallback((smooth = false) => {
    const node = scrollRef.current;
    if (!node) return;
    programmatic.current = true;
    node.scrollTo({ top: node.scrollHeight, behavior: smooth ? 'smooth' : 'auto' });
    window.requestAnimationFrame(() => {
      programmatic.current = false;
    });
  }, []);

  const isNearBottom = React.useCallback(
    (node: HTMLDivElement) => node.scrollHeight - node.scrollTop - node.clientHeight < 32,
    [],
  );

  React.useEffect(() => {
    if (paused || !atBottom) return;
    scrollToBottom();
  }, [visible.length, paused, atBottom, scrollToBottom]);

  const handleScroll = React.useCallback(() => {
    const node = scrollRef.current;
    if (!node || programmatic.current) return;
    setAtBottom(isNearBottom(node));
  }, [isNearBottom]);

  const handleClear = React.useCallback(() => {
    const last = lines[lines.length - 1];
    setClearedThrough(last ? last.seq : -1);
    setAtBottom(true);
    toast.info('已清屏', { description: '仅清空当前视图，后端记录没有被删除' });
  }, [lines, toast]);

  const handleReload = React.useCallback(() => {
    setClearedThrough(-1);
    setAtBottom(true);
    reconnect();
    void historyQuery.refetch();
    void runsQuery.refetch();
  }, [historyQuery, reconnect, runsQuery]);

  const handleCopy = React.useCallback(async () => {
    const text = visible
      .map(
        (row) =>
          `${formatDateTime(row.at)} ${row.tone.toUpperCase()} [${row.task}] ${row.accountName ?? (row.accountId === null ? 'system' : `#${row.accountId}`)} ${row.message}`,
      )
      .join('\n');
    try {
      await navigator.clipboard.writeText(text);
      toast.success(`已复制 ${visible.length} 行日志`);
    } catch {
      toast.error('复制失败，请检查浏览器剪贴板权限');
    }
  }, [toast, visible]);

  const activeFilters =
    (search.trim() ? 1 : 0) +
    (levelFilter !== 'all' ? 1 : 0) +
    (accountFilter !== 'all' ? 1 : 0) +
    (taskFilter !== 'all' ? 1 : 0) +
    (range !== 'all' ? 1 : 0);

  const resetFilters = React.useCallback(() => {
    setSearch('');
    setLevelFilter('all');
    setAccountFilter('all');
    setTaskFilter('all');
    setRange('all');
  }, []);

  const loading = historyQuery.isPending && rows.length === 0;
  const runs: RunRecord[] = runsQuery.data ?? [];
  const filteredRuns = React.useMemo(() => {
    const keyword = search.trim().toLowerCase();
    return runs.filter((run) => {
      if (accountFilter !== 'all' && run.account_id !== accountFilter) return false;
      if (!inRange(run.started_at, range, now)) return false;
      if (!keyword) return true;
      const accountLabel =
        run.account_id === null ? '系统' : (accountNameById.get(run.account_id) ?? `#${run.account_id}`);
      return (
        run.message.toLowerCase().includes(keyword) ||
        run.status.toLowerCase().includes(keyword) ||
        accountLabel.toLowerCase().includes(keyword)
      );
    });
  }, [accountFilter, accountNameById, now, range, runs, search]);

  return (
    <div className="flex flex-col gap-4">
      <PageHeader
        title="执行日志"
        actions={
          <>
            <Badge
              variant={connected ? 'success' : 'secondary'}
              className="h-7 gap-1.5 px-2.5 font-mono text-[0.71875rem]"
            >
              {connected ? <Wifi aria-hidden className="size-3" /> : <WifiOff aria-hidden className="size-3" />}
              {connected ? '实时已连接' : '实时未连接'}
            </Badge>
            <Button variant="outline" onClick={handleReload} loading={historyQuery.isFetching || runsQuery.isFetching}>
              <RefreshCw aria-hidden />
              重新加载
            </Button>
            {view === 'stream' ? (
              <>
                <Button variant="outline" onClick={() => void handleCopy()} disabled={visible.length === 0}>
                  <Copy aria-hidden />
                  复制
                </Button>
                <Button variant="ghost" onClick={handleClear} disabled={rows.length === 0}>
                  <Trash2 aria-hidden />
                  清屏
                </Button>
              </>
            ) : null}
          </>
        }
      />

      <Tabs value={view} onValueChange={(next) => setView(next === 'runs' ? 'runs' : 'stream')}>
        <TabsList>
          <TabsTrigger value="stream">
            <ScrollText aria-hidden />
            实时日志
          </TabsTrigger>
          <TabsTrigger value="runs">
            <History aria-hidden />
            运行记录
            {runs.length > 0 ? (
              <Badge variant="secondary" className="tabular-nums ml-1">
                {runs.length}
              </Badge>
            ) : null}
          </TabsTrigger>
        </TabsList>

        <TabsContent value="stream" className="mt-4 flex flex-col gap-4">
      {/* 筛选条 */}
      <div className="flex flex-col gap-2 rounded-lg border border-border bg-card p-3">
        <div className="flex flex-wrap items-center gap-2">
          <div className="relative w-full sm:min-w-[12rem] sm:flex-1">
            <Search
              aria-hidden
              className="pointer-events-none absolute left-2.5 top-1/2 size-3.5 -translate-y-1/2 text-subtle-foreground"
            />
            <Input
              value={search}
              onChange={(event) => setSearch(event.target.value)}
              placeholder="搜索消息、任务名或账号"
              aria-label="搜索日志"
              className="h-9 pl-8"
            />
          </div>

          <div className="flex min-w-0 items-center gap-1.5 text-muted-foreground">
            <Filter aria-hidden className="size-3.5 shrink-0" />
            <Select
              value={levelFilter}
              onValueChange={(value) => setLevelFilter(value as 'all' | LogLevel)}
            >
              <SelectTrigger aria-label="按级别筛选" className="w-auto min-w-[7.5rem]">
                <SelectValue />
              </SelectTrigger>
              <SelectContent>
                <SelectItem value="all">全部级别</SelectItem>
                <SelectItem value="success">执行成功</SelectItem>
                <SelectItem value="failed">执行失败</SelectItem>
                <SelectItem value="skipped">已跳过</SelectItem>
                <SelectItem value="info">信息</SelectItem>
              </SelectContent>
            </Select>
          </div>

          <Select
            value={String(accountFilter)}
            onValueChange={(value) =>
              setAccountFilter(value === 'all' ? 'all' : Number(value))
            }
          >
            <SelectTrigger
              aria-label="按账号筛选"
              className="w-auto min-w-[7.5rem] max-w-full sm:max-w-[14rem]"
            >
              <SelectValue />
            </SelectTrigger>
            <SelectContent>
              <SelectItem value="all">全部账号</SelectItem>
              {(accountsQuery.data ?? []).map((account) => (
                <SelectItem key={account.id} value={String(account.id)}>
                  {account.name}
                </SelectItem>
              ))}
            </SelectContent>
          </Select>

          <Select value={taskFilter} onValueChange={setTaskFilter}>
            <SelectTrigger
              aria-label="按任务筛选"
              className="w-auto min-w-[7.5rem] max-w-full sm:max-w-[14rem]"
            >
              <SelectValue />
            </SelectTrigger>
            <SelectContent>
              <SelectItem value="all">全部任务</SelectItem>
              {taskOptions.map((task) => (
                <SelectItem key={task} value={task}>
                  {task}
                </SelectItem>
              ))}
            </SelectContent>
          </Select>

          <Select value={range} onValueChange={(value) => setRange(value as RangeKey)}>
            <SelectTrigger aria-label="按时间范围筛选" className="w-auto min-w-[7.5rem]">
              <SelectValue />
            </SelectTrigger>
            <SelectContent>
              {RANGE_OPTIONS.map((option) => (
                <SelectItem key={option.value} value={option.value}>
                  {option.label}
                </SelectItem>
              ))}
            </SelectContent>
          </Select>

          {activeFilters > 0 ? (
            <Button variant="ghost" size="sm" onClick={resetFilters} className="h-9">
              <X aria-hidden />
              清除筛选
              <Badge variant="outline" className="tabular-nums ml-0.5">
                {activeFilters}
              </Badge>
            </Button>
          ) : null}
        </div>

        <p className="tabular-nums text-subtle-foreground">
          共 {rows.length} 条，筛选后 {visible.length} 条
          {sseError ? <span className="ml-2 text-warning">· {sseError}</span> : null}
        </p>
      </div>

      {/* 终端 */}
      <div className="overflow-hidden rounded-lg border border-border bg-card">
        <div className="flex flex-wrap items-center gap-2 border-b border-border bg-card px-3 py-2">
          <span aria-hidden className="flex shrink-0 gap-1.5">
            <span className="size-2.5 rounded-full bg-destructive/70" />
            <span className="size-2.5 rounded-full bg-warning/70" />
            <span className="size-2.5 rounded-full bg-success/70" />
          </span>
          <span className="ml-1 inline-flex min-w-0 items-center gap-1.5 truncate font-mono text-[0.75rem] text-subtle-foreground">
            <ScrollText aria-hidden className="size-3.5 shrink-0" />
            <span className="truncate">bili-routine-rs · log</span>
          </span>
          <div className="ml-auto flex shrink-0 items-center gap-2">
            <span className="hidden font-mono text-[0.75rem] text-subtle-foreground sm:inline">
              {paused ? '已暂停' : atBottom ? '自动滚动中' : '已停止跟随'}
            </span>
            <Button
              variant="ghost"
              size="sm"
              onClick={() => setPaused((value) => !value)}
              aria-pressed={paused}
              className="h-7 gap-1 px-2 text-foreground hover:bg-secondary hover:text-foreground"
            >
              {paused ? <Play aria-hidden className="size-3" /> : <Pause aria-hidden className="size-3" />}
              {paused ? '继续' : '暂停'}
            </Button>
          </div>
        </div>

        <div className="relative">
          <div
            ref={scrollRef}
            onScroll={handleScroll}
            role="log"
            aria-live={paused ? 'off' : 'polite'}
            className="h-[calc(100vh-24rem)] min-h-[320px] overflow-y-auto overflow-x-hidden bg-card py-1 font-mono text-foreground"
          >
            {loading ? (
              <div className="flex flex-col gap-2 p-3">
                {Array.from({ length: 10 }, (_, index) => (
                  <div key={index} className="flex gap-3">
                    <span className="h-3 w-14 animate-pulse rounded bg-secondary" />
                    <span className="h-3 flex-1 animate-pulse rounded bg-secondary" />
                  </div>
                ))}
              </div>
            ) : historyQuery.error && rows.length === 0 ? (
              <div className="p-3 [&_p]:!text-muted-foreground dark:[&_p]:!text-muted-foreground">
                <EmptyState
                  tone="error"
                  icon={TriangleAlert}
                  title="历史日志加载失败"
                  description={errorMessage(historyQuery.error)}
                  action={
                    <Button size="sm" variant="outline" onClick={() => void historyQuery.refetch()}>
                      重试
                    </Button>
                  }
                />
              </div>
            ) : visible.length === 0 ? (
              <div className="p-3 [&_p]:!text-muted-foreground dark:[&_p]:!text-muted-foreground">
                <EmptyState
                  icon={ScrollText}
                  title={rows.length === 0 ? '暂无日志' : '没有符合筛选条件的日志'}
                  description={
                    rows.length === 0
                      ? '运行一次任务，这里会实时输出每一步的执行结果。'
                      : '放宽筛选条件，或清除筛选后再看。'
                  }
                  action={
                    rows.length === 0 ? undefined : (
                      <Button size="sm" variant="outline" onClick={resetFilters}>
                        清除筛选
                      </Button>
                    )
                  }
                />
              </div>
            ) : (
              visible.map((row) => (
                <LogLine
                  key={row.key}
                  row={row}
                  active={selected?.key === row.key}
                  onSelect={setSelected}
                />
              ))
            )}
          </div>

          {!atBottom ? (
            <button
              type="button"
              onClick={() => {
                setAtBottom(true);
                scrollToBottom(true);
              }}
              className={cn(
                'absolute bottom-4 left-1/2 -translate-x-1/2 rounded-full px-3 py-1.5',
                'inline-flex items-center gap-1.5 border border-border bg-secondary text-[0.75rem]',
                'text-foreground shadow-lg transition-colors duration-150 hover:bg-secondary',
              )}
            >
              <ArrowDownToLine aria-hidden className="size-3.5" />
              回到最新
            </button>
          ) : null}

          {paused ? (
            <div className="pointer-events-none absolute right-3 top-3 inline-flex items-center gap-1.5 rounded-md border border-warning/40 bg-warning/10 px-2 py-1 font-mono text-warning">
              <Ban aria-hidden className="size-3" />
              已暂停
            </div>
          ) : null}
        </div>

        <div className="flex flex-wrap items-center gap-x-3 gap-y-1 border-t border-border bg-card px-3 py-1.5 font-mono text-[0.71875rem] text-subtle-foreground">
          <span className="inline-flex items-center gap-1">
            <CircleDot aria-hidden className="size-2.5 text-success" />
            执行成功
          </span>
          <span className="inline-flex items-center gap-1">
            <CircleDot aria-hidden className="size-2.5 text-destructive" />
            执行失败
          </span>
          <span className="inline-flex items-center gap-1">
            <CircleDot aria-hidden className="size-2.5 text-subtle-foreground" />
            已跳过
          </span>
          <span className="inline-flex items-center gap-1">
            <CircleDot aria-hidden className="size-2.5 text-info" />
            信息
          </span>
          <span className="ml-auto">点击任意一行查看完整内容</span>
        </div>
      </div>
        </TabsContent>

        <TabsContent value="runs" className="mt-4 flex flex-col gap-4">
          <div className="flex flex-wrap items-center gap-2 rounded-lg border border-border bg-card p-3">
            <div className="relative w-full sm:min-w-[12rem] sm:flex-1">
              <Search
                aria-hidden
                className="pointer-events-none absolute left-2.5 top-1/2 size-3.5 -translate-y-1/2 text-subtle-foreground"
              />
              <Input
                value={search}
                onChange={(event) => setSearch(event.target.value)}
                placeholder="搜索账号或执行摘要"
                aria-label="搜索运行记录"
                className="h-9 pl-8"
              />
            </div>
            <Select
              value={String(accountFilter)}
              onValueChange={(value) =>
                setAccountFilter(value === 'all' ? 'all' : Number(value))
              }
            >
              <SelectTrigger
                aria-label="按账号筛选运行记录"
                className="w-auto min-w-[7.5rem] max-w-full sm:max-w-[14rem]"
              >
                <SelectValue />
              </SelectTrigger>
              <SelectContent>
                <SelectItem value="all">全部账号</SelectItem>
                {(accountsQuery.data ?? []).map((account) => (
                  <SelectItem key={account.id} value={String(account.id)}>
                    {account.name}
                  </SelectItem>
                ))}
              </SelectContent>
            </Select>
            <Select value={range} onValueChange={(value) => setRange(value as RangeKey)}>
              <SelectTrigger aria-label="按时间筛选运行记录" className="w-auto min-w-[7.5rem]">
                <SelectValue />
              </SelectTrigger>
              <SelectContent>
                {RANGE_OPTIONS.map((option) => (
                  <SelectItem key={option.value} value={option.value}>
                    {option.label}
                  </SelectItem>
                ))}
              </SelectContent>
            </Select>
          </div>

          <div className="overflow-hidden rounded-lg border border-border bg-card">
            {runsQuery.isPending && runs.length === 0 ? (
              <div className="flex flex-col gap-2 p-4">
                {Array.from({ length: 6 }, (_, index) => (
                  <div key={index} className="flex gap-3">
                    <span className="h-4 w-24 animate-pulse rounded bg-secondary" />
                    <span className="h-4 flex-1 animate-pulse rounded bg-secondary" />
                  </div>
                ))}
              </div>
            ) : runsQuery.error && runs.length === 0 ? (
              <div className="p-4">
                <EmptyState
                  tone="error"
                  icon={TriangleAlert}
                  title="运行记录加载失败"
                  description={errorMessage(runsQuery.error)}
                  action={
                    <Button size="sm" variant="outline" onClick={() => void runsQuery.refetch()}>
                      重试
                    </Button>
                  }
                />
              </div>
            ) : filteredRuns.length === 0 ? (
              <div className="p-4">
                <EmptyState
                  icon={History}
                  title={runs.length === 0 ? '暂无运行记录' : '没有符合条件的运行记录'}
                  description={
                    runs.length === 0
                      ? '执行一次任务后，这里会记录每次运行的触发方式、结果与耗时。'
                      : '调整筛选条件后再查看。'
                  }
                />
              </div>
            ) : (
              <div className="overflow-x-auto">
                <table className="w-full min-w-[44rem] border-collapse text-left">
                  <thead className="border-b border-border bg-secondary/50 text-[0.75rem] text-muted-foreground">
                    <tr>
                      <th className="px-4 py-2.5 font-medium">开始时间</th>
                      <th className="px-4 py-2.5 font-medium">账号</th>
                      <th className="px-4 py-2.5 font-medium">触发方式</th>
                      <th className="px-4 py-2.5 font-medium">状态</th>
                      <th className="px-4 py-2.5 font-medium">耗时</th>
                      <th className="px-4 py-2.5 font-medium">摘要</th>
                    </tr>
                  </thead>
                  <tbody className="divide-y divide-border text-[0.8125rem]">
                    {filteredRuns.map((run) => {
                      const meta = RUN_STATUS_META[run.status] ?? {
                        label: run.status,
                        variant: 'secondary' as const,
                      };
                      const accountLabel =
                        run.account_id === null
                          ? '系统'
                          : (accountNameById.get(run.account_id) ?? `#${run.account_id}`);
                      return (
                        <tr key={run.id} className="min-h-13 transition-colors hover:bg-secondary/40">
                          <td className="tabular-nums whitespace-nowrap px-4 py-3 font-mono text-[0.75rem] text-muted-foreground">
                            {formatDateTime(run.started_at)}
                          </td>
                          <td className="max-w-[10rem] truncate px-4 py-3 font-medium text-foreground" title={accountLabel}>
                            {accountLabel}
                          </td>
                          <td className="whitespace-nowrap px-4 py-3">
                            <Badge variant="outline">
                              {run.trigger === 'schedule' ? '定时触发' : '手动触发'}
                            </Badge>
                          </td>
                          <td className="whitespace-nowrap px-4 py-3">
                            <Badge variant={meta.variant}>{meta.label}</Badge>
                          </td>
                          <td className="tabular-nums whitespace-nowrap px-4 py-3 font-mono text-[0.75rem] text-foreground">
                            <span className="inline-flex items-center gap-1">
                              <Clock3 aria-hidden className="size-3 text-subtle-foreground" />
                              {run.duration_ms === null ? '运行中' : formatDuration(run.duration_ms)}
                            </span>
                          </td>
                          <td className="max-w-[24rem] truncate px-4 py-3 text-[0.75rem] text-muted-foreground" title={run.message}>
                            {run.message || '—'}
                          </td>
                        </tr>
                      );
                    })}
                  </tbody>
                </table>
              </div>
            )}
          </div>
        </TabsContent>
      </Tabs>

      {/* 单条详情 */}
      <Dialog open={selected !== null} onOpenChange={(open) => (!open ? setSelected(null) : null)}>
        <DialogContent className="max-w-2xl">
          <DialogHeader>
            <DialogTitle className="flex items-center gap-2">
              <Badge variant={selected ? LEVEL_META[selected.tone].badge : 'outline'}>
                {selected ? LEVEL_META[selected.tone].label : ''}
              </Badge>
              <span className="font-mono text-muted-foreground">{selected?.task}</span>
            </DialogTitle>
            <DialogDescription>
              {selected ? formatDateTime(selected.at) : ''}
              {selected?.accountName || selected?.accountId !== null
                ? ` · ${selected?.accountName ?? `#${selected?.accountId}`}`
                : ''}
              {selected?.durationMs !== null && selected?.durationMs !== undefined
                ? ` · 耗时 ${formatDuration(selected.durationMs)}`
                : ''}
            </DialogDescription>
          </DialogHeader>
          <pre className="tabular-nums max-h-[50vh] overflow-auto rounded-lg border border-border bg-secondary/60 p-3 font-mono text-foreground leading-relaxed whitespace-pre-wrap break-words">
            {selected?.message ?? ''}
          </pre>
          <p className="text-subtle-foreground">
            日志内容已在后端脱敏；Cookie / Token 不会出现在这里。
          </p>
        </DialogContent>
      </Dialog>
    </div>
  );
}
