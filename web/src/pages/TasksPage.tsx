/**
 * 每日任务页（路由 `/tasks`）：一行一个任务，开关即时生效，展开行才出现参数表单。
 *
 * 调度配置不在这里，见 `pages/SchedulePage.tsx`（路由 `/schedule`）——
 * 规格第 6.4 条要求两者分开，两条路由各挂一个页面。
 *
 * 后端契约（`src/web/api/settings.rs`）：
 * * `GET  /api/tasks/:id` → `{task, config}`，`config` 是该任务结构体的 JSON
 * * `POST /api/tasks/:id` → **浅合并**，只覆盖提交的键，未提交的保持原值
 *
 * 所以这里有两条互不覆盖的提交流：
 * 1. 行右开关 → 只提交 `{enabled}`，即时落盘并热重载
 * 2. 展开行里的「保存参数」→ 只提交参数键，绝不带 `enabled`
 *
 * 任务清单与字段全部来自 `src/config.rs` 的 `TasksConfig`（10 个任务、字段名与
 * `settings.rs` 的 `task_value` / `apply_task_patch` 一致），这里只补中文名与说明。
 * 「适用账号」「最近执行时间」「执行结果」用现有接口拼出来，不虚构后端没有的能力：
 * * 执行状态 / 运行中：`GET /api/tasks/status` 的 `scheduler` + `accounts[].running`
 * * 最近执行结果：`GET /api/logs/recent`（日志的 `task_type` 见 `src/tasks/mod.rs` 的
 *   `TaskKind::as_str`，与本页的 `logTypes` 一一对应）
 */

import { useCallback, useMemo, useState } from 'react';
import { useQueries, useQuery, useQueryClient } from '@tanstack/react-query';
import {
  BatteryCharging,
  BookOpen,
  ChevronDown,
  CircleHelp,
  Coins,
  Crown,
  Gift,
  HeartHandshake,
  Info,
  MessageSquare,
  Play,
  PlayCircle,
  Radio,
  RefreshCw,
  TriangleAlert,
  UserMinus,
} from 'lucide-react';
import type { LucideIcon } from 'lucide-react';

import { errorMessage } from '@/api/client';
import { accountsApi, logsApi, tasksApi } from '@/api/endpoints';
import type {
  Account,
  LogEntry,
  LogLevel,
  TaskConfigMap,
  TaskId,
  TasksStatusData,
} from '@/api/types';
import { TASK_IDS } from '@/api/types';
import { PageHeader } from '@/components/PageHeader';
import { Badge } from '@/components/ui/badge';
import type { BadgeProps } from '@/components/ui/badge';
import { Button } from '@/components/ui/button';
import { Card } from '@/components/ui/card';
import { Input } from '@/components/ui/input';
import { Label } from '@/components/ui/label';
import { Skeleton } from '@/components/ui/skeleton';
import { Switch } from '@/components/ui/switch';
import {
  Tooltip,
  TooltipContent,
  TooltipTrigger,
} from '@/components/ui/tooltip';
import { useToast } from '@/hooks/useToast';
import { useSse } from '@/hooks/useSse';
import { cn } from '@/lib/utils';
import { formatDateTime, formatRelative } from '@/lib/format';

/** 与报表相关的日志拉取条数（后端上限 500）。 */
const RECENT_LOG_LIMIT = 500;

// ------------------------------------------------------------------ 任务元数据

type FieldKind = 'bool' | 'number' | 'text';

/** 参数区的一个字段。`key` 在运行时是该任务配置结构体的键名。 */
interface FieldDef {
  key: string;
  label: string;
  hint?: string;
  kind: FieldKind;
  /** 输入框宽度档位，避免输入框拉满整行 */
  width: 'narrow' | 'wide';
  /** 校验范围（后端字段全是无符号整数） */
  min?: number;
  max?: number;
  placeholder?: string;
}

interface TaskMeta {
  id: TaskId;
  name: string;
  /** 一行说明，始终显示在任务名下面 */
  description: string;
  /** 配置入口在哪、参数影响什么 */
  detail: string;
  /** 类别筛选用 */
  category: 'content' | 'live' | 'vip' | 'extra' | 'manual';
  icon: LucideIcon;
  /** 默认关闭或有副作用 */
  risky: boolean;
  /** 危险任务的额外提醒，展开后显示在参数区顶部 */
  riskNote?: string;
  /** 额外限制：值是 0 时不执行、或只在手动运行时执行 */
  note?: string;
  /**
   * 该任务在执行器里写的日志 `task_type`
   * （`src/tasks/mod.rs` 的 `TaskKind::as_str`）。
   * `daily` 一条配置覆盖 4 个子任务，所以有多个。
   */
  logTypes: readonly string[];
}

const TASK_META: Record<TaskId, TaskMeta> = {
  daily: {
    id: 'daily',
    name: '每日任务',
    description: '登录检查、模拟观看、分享视频、投币。全部遵循先查后做，不会重复投币。',
    detail: '四个子任务各有独立开关；观看时长与投币保护也在这里配置。',
    category: 'content',
    icon: Play,
    risky: false,
    logTypes: ['login_check', 'watch', 'share', 'coin'],
  },
  live_medal: {
    id: 'live_medal',
    name: '直播粉丝牌',
    description: '拉取全部粉丝勋章，只点亮未点亮的那些。不送礼物、不产生任何消费。',
    detail: '可限制单次点亮数量，0 表示全部点亮。',
    category: 'live',
    icon: HeartHandshake,
    risky: false,
    logTypes: ['live_medal'],
  },
  live_sign: {
    id: 'live_sign',
    name: '直播签到',
    description: '每日直播签到。活动已下线或今日已签到都会记为跳过。',
    detail: '没有可调参数，只有启用开关。',
    category: 'live',
    icon: Radio,
    risky: false,
    logTypes: ['live_sign'],
  },
  live_danmaku: {
    id: 'live_danmaku',
    name: '直播间弹幕',
    description: '在指定直播间发送一条弹幕。默认关闭，需要显式填写直播间号。',
    detail: '直播间号留 0 则不执行；弹幕内容会被公开所有人可见。',
    category: 'live',
    icon: MessageSquare,
    risky: true,
    riskNote: '会在公开直播间发出可见弹幕。请确认直播间号与内容，避免被判定为刷屏。',
    note: '直播间号为 0 时不执行',
    logTypes: ['live_danmaku'],
  },
  vip_sign: {
    id: 'vip_sign',
    name: '大会员大积分签到',
    description: '大会员每日大积分签到。非大会员自动跳过。',
    detail: '没有可调参数，只有启用开关。',
    category: 'vip',
    icon: Crown,
    risky: false,
    logTypes: ['vip_sign'],
  },
  vip_privilege: {
    id: 'vip_privilege',
    name: '大会员权益领取',
    description: '领取本月 B 币券、漫读券等权益。只领「未兑换」的，不会重复领取。',
    detail: '可限制单次领取项数，0 表示全部领取。',
    category: 'vip',
    icon: Gift,
    risky: false,
    logTypes: ['vip_privilege'],
  },
  manga: {
    id: 'manga',
    name: '漫画签到',
    description: '哔哩哔哩漫画每日签到。先查状态，已签到自动跳过。',
    detail: '没有可调参数，只有启用开关。',
    category: 'extra',
    icon: BookOpen,
    risky: false,
    logTypes: ['manga_sign'],
  },
  silver2coin: {
    id: 'silver2coin',
    name: '银瓜子换硬币',
    description: '每天一次。先查直播钱包余额，不足 700 银瓜子直接跳过。',
    detail: '没有可调参数，只有启用开关。',
    category: 'extra',
    icon: Coins,
    risky: false,
    logTypes: ['silver2coin'],
  },
  unfollow: {
    id: 'unfollow',
    name: '批量取关',
    description: '只在手动点「运行」时执行，且只处理配置里列出的 mid，留空则永不执行。',
    detail: '定时调度会跳过本任务；取关不可撤销，无法批量恢复。',
    category: 'manual',
    icon: UserMinus,
    risky: true,
    riskNote: '取关不可撤销，且无法批量恢复。只处理下面列出的 mid，留空则永不执行。',
    note: '仅手动运行时执行',
    logTypes: ['unfollow'],
  },
  charge: {
    id: 'charge',
    name: 'B 币券充电',
    description:
      '向指定 UP 主充电。会先查本月 B 币券，没有可用券就跳过整个任务，不会动用真实余额。',
    detail: 'UP 主 mid 留 0 则不执行；贝壳数限制在 2–9999。',
    category: 'manual',
    icon: BatteryCharging,
    risky: true,
    riskNote: '涉及真实资产：仅在有可用 B 币券时执行，券不足会跳过整个任务，不动用真实余额。',
    note: 'up_mid 为 0 时不执行',
    logTypes: ['charge'],
  },
};

/** 展示顺序 = `src/config.rs` 的 `TasksConfig` 字段顺序，也就是任务执行顺序。 */
const TASK_ORDER: readonly TaskId[] = TASK_IDS;

// ------------------------------------------------------------------ 参数字段定义

type FieldsFor<K extends TaskId> = readonly (FieldDef & {
  key: Exclude<keyof TaskConfigMap[K] & string, 'enabled'>;
})[];

function defineFields<K extends TaskId>(fields: FieldsFor<K>): readonly FieldDef[] {
  return fields;
}

/**
 * 每个任务的参数字段（不含 `enabled`，它由行右的开关单独负责）。
 * 键名逐个对齐 `src/config.rs` 的结构体字段，`defineFields` 在编译期做校验。
 */
const TASK_FIELDS: Record<TaskId, readonly FieldDef[]> = {
  daily: defineFields<'daily'>([
    { key: 'login_check', label: '登录状态检查', kind: 'bool', width: 'narrow' },
    { key: 'watch', label: '模拟观看', kind: 'bool', width: 'narrow' },
    { key: 'share', label: '分享视频', kind: 'bool', width: 'narrow' },
    {
      key: 'coin',
      label: '投币',
      hint: '先查今日投币经验，再算最少需要投几枚',
      kind: 'bool',
      width: 'narrow',
    },
    { key: 'watch_duration_secs', label: '观看总时长', hint: '秒', kind: 'number', width: 'narrow', min: 1 },
    { key: 'watch_step_secs', label: '单次上报', hint: '秒', kind: 'number', width: 'narrow', min: 1 },
    { key: 'watch_max_steps', label: '最多上报次数', hint: '次', kind: 'number', width: 'narrow', min: 1 },
    { key: 'share_aid', label: '分享 / 观看用的 av 号', kind: 'number', width: 'wide', min: 0 },
    {
      key: 'coin_keep_count',
      label: '投币后保留硬币',
      hint: '防止把硬币花光',
      kind: 'number',
      width: 'narrow',
      min: 0,
    },
  ]),
  live_medal: defineFields<'live_medal'>([
    {
      key: 'max_light',
      label: '单次最多点亮',
      hint: '0 = 全部',
      kind: 'number',
      width: 'narrow',
      min: 0,
    },
  ]),
  live_sign: defineFields<'live_sign'>([]),
  live_danmaku: defineFields<'live_danmaku'>([
    {
      key: 'room_id',
      label: '直播间号',
      hint: '0 = 不执行',
      kind: 'number',
      width: 'wide',
      min: 0,
    },
    {
      key: 'text',
      label: '弹幕内容',
      hint: '留空则用默认内容',
      kind: 'text',
      width: 'wide',
      placeholder: '签到',
    },
  ]),
  vip_sign: defineFields<'vip_sign'>([]),
  vip_privilege: defineFields<'vip_privilege'>([
    {
      key: 'max_claim',
      label: '单次最多领取',
      hint: '0 = 全部',
      kind: 'number',
      width: 'narrow',
      min: 0,
    },
  ]),
  manga: defineFields<'manga'>([]),
  silver2coin: defineFields<'silver2coin'>([]),
  unfollow: defineFields<'unfollow'>([
    {
      key: 'uids',
      label: '取关目标 mid',
      hint: '逗号分隔，留空则永不执行',
      kind: 'text',
      width: 'wide',
      placeholder: '12345,67890',
    },
  ]),
  charge: defineFields<'charge'>([
    { key: 'up_mid', label: '充电对象 UP 主 mid', hint: '0 = 不执行', kind: 'number', width: 'wide', min: 0 },
    {
      key: 'bp_num',
      label: '每次充电贝壳数',
      hint: '2–9999',
      kind: 'number',
      width: 'narrow',
      min: 2,
      max: 9999,
    },
  ]),
};

// ------------------------------------------------------------------ 类别筛选

type CategoryKey = 'all' | TaskMeta['category'];

const CATEGORIES: readonly { key: CategoryKey; label: string }[] = [
  { key: 'all', label: '全部' },
  { key: 'content', label: '日常互动' },
  { key: 'live', label: '直播' },
  { key: 'vip', label: '大会员' },
  { key: 'extra', label: '漫画 / 硬币' },
  { key: 'manual', label: '仅手动' },
];

// ------------------------------------------------------------------ 日志 → 执行结果

interface TaskRunInfo {
  /** 最近一条日志 */
  latest: LogEntry;
  /** 最近一次失败的日志（若有） */
  latestFailed: LogEntry | null;
  /** 当日成功次数 */
  successToday: number;
}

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
 * 按任务的 `logTypes` 把日志归并成「最近执行结果」。
 *
 * 日志按 `created_at` 倒序传入（后端 `logs::recent` 是 `ORDER BY id DESC`），
 * 所以第一个命中的就是最近一条。
 */
function buildRunIndex(
  logs: readonly LogEntry[],
  now: Date,
): Partial<Record<TaskId, TaskRunInfo>> {
  const index: Partial<Record<TaskId, TaskRunInfo>> = {};
  for (const id of TASK_ORDER) {
    const types = TASK_META[id].logTypes;
    let latest: LogEntry | null = null;
    let latestFailed: LogEntry | null = null;
    let successToday = 0;
    for (const entry of logs) {
      if (!types.includes(entry.task_type)) continue;
      if (latest === null) latest = entry;
      if (entry.status === 'failed') {
        latestFailed ??= entry;
      } else if (entry.status === 'success' && isToday(entry.created_at, now)) {
        successToday += 1;
      }
    }
    if (latest) index[id] = { latest, latestFailed, successToday };
  }
  return index;
}

const LOG_STATUS_META: Record<LogLevel, { label: string; variant: BadgeProps['variant'] }> = {
  success: { label: '成功', variant: 'success' },
  failed: { label: '失败', variant: 'destructive' },
  skipped: { label: '跳过', variant: 'secondary' },
  info: { label: '信息', variant: 'outline' },
};

function asLogLevel(status: string): LogLevel {
  return status === 'success' || status === 'failed' || status === 'skipped' ? status : 'info';
}

// ------------------------------------------------------------------ 表单 helpers

type DraftValues = Record<string, string>;

function pickParams(id: TaskId, config: TaskConfigMap[TaskId]): DraftValues {
  const record = config as unknown as Record<string, unknown>;
  const draft: DraftValues = {};
  for (const field of TASK_FIELDS[id]) {
    const value = record[field.key];
    draft[field.key] =
      field.kind === 'bool'
        ? value === true
          ? 'true'
          : 'false'
        : value === undefined || value === null
          ? ''
          : String(value);
  }
  return draft;
}

function sameValues(a: DraftValues, b: DraftValues): boolean {
  const keys = new Set([...Object.keys(a), ...Object.keys(b)]);
  for (const key of keys) {
    if ((a[key] ?? '') !== (b[key] ?? '')) return false;
  }
  return true;
}

type Patch = Record<string, string | number | boolean>;

/** 把草稿还原成后端要的 JSON 片段；校验不过时返回第一条问题。 */
function toPatch(
  id: TaskId,
  draft: DraftValues,
): { patch: Patch; problem: string | null } {
  const patch: Patch = {};
  for (const field of TASK_FIELDS[id]) {
    const raw = draft[field.key] ?? '';
    if (field.kind === 'bool') {
      patch[field.key] = raw === 'true';
      continue;
    }
    if (field.kind === 'number') {
      const trimmed = raw.trim();
      if (!trimmed) return { patch, problem: `「${field.label}」不能为空` };
      // 后端字段全是 u32 / u64，只认非负十进制整数
      if (!/^\d+$/.test(trimmed)) {
        return { patch, problem: `「${field.label}」必须是非负整数` };
      }
      const value = Number(trimmed);
      if (!Number.isSafeInteger(value)) return { patch, problem: `「${field.label}」数值过大` };
      if (field.min !== undefined && value < field.min) {
        return { patch, problem: `「${field.label}」不能小于 ${field.min}` };
      }
      if (field.max !== undefined && value > field.max) {
        return { patch, problem: `「${field.label}」不能大于 ${field.max}` };
      }
      patch[field.key] = value;
      continue;
    }
    patch[field.key] = raw;
  }
  return { patch, problem: null };
}

// ------------------------------------------------------------------ 页面

export default function DailyTasksPage() {
  const queryClient = useQueryClient();
  const { toast } = useToast();
  const [expanded, setExpanded] = useState<Partial<Record<TaskId, boolean>>>({});
  const [filter, setFilter] = useState<CategoryKey>('all');
  /** 正在切开关的任务（逐个，互不阻塞） */
  const [toggling, setToggling] = useState<Partial<Record<TaskId, boolean>>>({});
  /** 正在手动运行的任务 id */
  const [runningTask, setRunningTask] = useState<TaskId | null>(null);

  // 10 个任务的配置并发拉；单个失败只影响它自己那一行
  const configQueries = useQueries({
    queries: TASK_ORDER.map((id) => ({
      queryKey: ['tasks', 'config', id] as const,
      queryFn: () => tasksApi.config(id),
    })),
  });

  const statusQuery = useQuery({
    queryKey: ['tasks', 'status'] as const,
    queryFn: () => tasksApi.status(),
  });

  const accountsQuery = useQuery({
    queryKey: ['accounts'] as const,
    queryFn: () => accountsApi.list(),
  });

  const logsQuery = useQuery({
    queryKey: ['logs', 'recent', RECENT_LOG_LIMIT] as const,
    queryFn: () => logsApi.recent(RECENT_LOG_LIMIT),
  });

  const configById = useMemo(() => {
    const map: Partial<Record<TaskId, TaskConfigMap[TaskId]>> = {};
    configQueries.forEach((query, index) => {
      const id = TASK_ORDER[index];
      if (!id) return;
      if (query.data) map[id] = query.data;
    });
    return map;
  }, [configQueries]);

  const runIndex = useMemo(
    () => buildRunIndex(logsQuery.data ?? [], new Date()),
    [logsQuery.data],
  );

  // SSE：任务日志 / 运行状态变化时，只做一次轻量刷新，不逐条写状态
  useSse({
    maxLines: 100,
    onEvent: (line) => {
      if (line.kind === 'task_log') {
        void queryClient.invalidateQueries({ queryKey: ['logs', 'recent', RECENT_LOG_LIMIT] });
      }
      if (line.kind === 'run_started' || line.kind === 'run_finished') {
        void queryClient.invalidateQueries({ queryKey: ['tasks', 'status'] });
        void queryClient.invalidateQueries({ queryKey: ['accounts'] });
      }
    },
  });

  const accounts = accountsQuery.data ?? [];
  const liveAccounts = accounts.filter((account) => account.enabled);
  const totalAccounts = accounts.length;
  const enabledCount = TASK_ORDER.filter((id) => configById[id]?.enabled === true).length;
  const scheduler = statusQuery.data?.scheduler;
  const runningAccountIds = scheduler?.running_accounts ?? [];

  const handleEnabledChange = useCallback(
    async (id: TaskId, next: boolean, previous: boolean) => {
      setToggling((state) => ({ ...state, [id]: true }));
      try {
        const saved = await tasksApi.setEnabled(id, next);
        // 只回写开关：参数区用过浅合并，这里也只用浅合并的结果覆盖对应的键
        queryClient.setQueryData<TaskConfigMap[TaskId]>(
          ['tasks', 'config', id],
          (current) => (current ? { ...current, enabled: saved.enabled } : saved),
        );
        toast.success(next ? `已启用「${TASK_META[id].name}」` : `已停用「${TASK_META[id].name}」`);
      } catch (error) {
        // 失败时明确回到服务端仍持有的旧值，保证 UI 与磁盘一致
        queryClient.setQueryData<TaskConfigMap[TaskId]>(
          ['tasks', 'config', id],
          (current) => (current ? { ...current, enabled: previous } : current),
        );
        toast.error(error);
      } finally {
        setToggling((state) => ({ ...state, [id]: false }));
      }
    },
    [queryClient, toast],
  );

  const handleParamsSaved = useCallback(
    (id: TaskId, saved: TaskConfigMap[TaskId]) => {
      queryClient.setQueryData(['tasks', 'config', id], saved);
    },
    [queryClient],
  );

  const handleRunAccounts = useCallback(async () => {
    if (liveAccounts.length === 0) {
      toast.error('没有启用中的账号，请先到「账号管理」启用账号');
      return;
    }
    setRunningTask(null);
    try {
      const result = await accountsApi.runAll();
      if (result.accepted) {
        toast.success(`已开始运行 ${liveAccounts.length} 个账号`);
        void queryClient.invalidateQueries({ queryKey: ['tasks', 'status'] });
      } else {
        toast.info('运行请求未被接受，可能有账号正在运行');
      }
    } catch (error) {
      toast.error(error);
    }
  }, [liveAccounts.length, queryClient, toast]);

  /**
   * 「运行」按钮。后端只支持按账号运行（`POST /api/accounts/:id/run`），
   * 没有按任务单独触发的接口，所以这里的按钮真实含义是「立即运行全部启用账号」，
   * 文案与 toast 都照实说明，不做假的单任务执行。
   */
  const handleRun = useCallback(
    async (id: TaskId) => {
      if (runningTask) return;
      if (liveAccounts.length === 0) {
        toast.error('没有启用中的账号，请先到「账号管理」启用账号');
        return;
      }
      setRunningTask(id);
      try {
        const handles = await Promise.all(
          liveAccounts.map((account: Account) => accountsApi.run(account.id)),
        );
        const accepted = handles.filter((handle) => 'accepted' in handle && handle.accepted).length;
        if (accepted > 0) {
          toast.success(
            `已开始运行 ${accepted} 个账号`,
            { description: `「${TASK_META[id].name}」只是其中一个环节，整轮任务按执行顺序跑完` },
          );
        } else {
          toast.info('这些账号正在运行中，本次请求已忽略');
        }
        void queryClient.invalidateQueries({ queryKey: ['tasks', 'status'] });
      } catch (error) {
        toast.error(error);
      } finally {
        setRunningTask(null);
      }
    },
    [liveAccounts, queryClient, runningTask, toast],
  );

  const handleRefreshAll = useCallback(() => {
    void queryClient.invalidateQueries({ queryKey: ['tasks'] });
    void queryClient.invalidateQueries({ queryKey: ['accounts'] });
    void queryClient.invalidateQueries({ queryKey: ['logs', 'recent', RECENT_LOG_LIMIT] });
  }, [queryClient]);

  const reloadConfigs = useCallback(() => {
    for (const id of TASK_ORDER) {
      void queryClient.invalidateQueries({ queryKey: ['tasks', 'config', id] });
    }
  }, [queryClient]);

  const toggleExpanded = useCallback((id: TaskId) => {
    setExpanded((state) => ({ ...state, [id]: !state[id] }));
  }, []);

  const visibleIds = useMemo(
    () =>
      filter === 'all'
        ? TASK_ORDER
        : TASK_ORDER.filter((id) => TASK_META[id].category === filter),
    [filter],
  );

  const configLoading = configQueries.some((query) => query.isPending);
  const failedCount = configQueries.filter((query) => query.isError).length;

  return (
    <div className="flex flex-col gap-5">
      <PageHeader
        title="每日任务"
        icon={PlayCircle}
        description="开关即时生效；参数改动需要点「保存」才落盘 —— 两条提交互不覆盖。"
        actions={
          <>
            <Button
              variant="outline"
              onClick={handleRefreshAll}
              disabled={configLoading && !statusQuery.data}
            >
              <RefreshCw className="size-4" aria-hidden />
              刷新
            </Button>
            <Button
              onClick={() => void handleRunAccounts()}
              disabled={liveAccounts.length === 0}
              title={
                liveAccounts.length === 0
                  ? '没有启用中的账号'
                  : `立即运行全部 ${liveAccounts.length} 个启用账号`
              }
            >
              <Play className="size-4" aria-hidden />
              全部运行
            </Button>
          </>
        }
      >
        <div className="flex flex-wrap items-center gap-x-6 gap-y-2 text-[13px] text-muted-foreground">
          <span>
            已启用{' '}
            <span className="tabular font-medium text-foreground">
              {configLoading && enabledCount === 0 ? '–' : enabledCount}
            </span>{' '}
            / {TASK_ORDER.length} 个任务
          </span>
          <span>
            账号{' '}
            <span className="tabular font-medium text-foreground">{liveAccounts.length}</span> 个启用
            {totalAccounts > liveAccounts.length ? (
              <span>（共 {totalAccounts} 个）</span>
            ) : null}
          </span>
          <SchedulerHint scheduler={scheduler} loading={statusQuery.isPending} />
        </div>
      </PageHeader>

      <div className="flex flex-wrap items-center gap-1.5" role="group" aria-label="按类别筛选">
        {CATEGORIES.map((category) => {
          const active = filter === category.key;
          const count =
            category.key === 'all'
              ? TASK_ORDER.length
              : TASK_ORDER.filter((id) => TASK_META[id].category === category.key).length;
          return (
            <button
              key={category.key}
              type="button"
              aria-pressed={active}
              onClick={() => setFilter(category.key)}
              className={cn(
                'inline-flex h-8 items-center gap-1.5 rounded-md border px-2.5 text-[12.5px] font-medium transition-colors duration-150',
                active
                  ? 'border-brand/40 bg-brand-muted text-brand'
                  : 'border-border bg-card text-muted-foreground hover:border-border-hover hover:text-foreground',
              )}
            >
              {category.label}
              <span className="tabular text-[11px] opacity-70">{count}</span>
            </button>
          );
        })}
      </div>

      {failedCount > 0 ? (
        <div
          role="alert"
          className="flex flex-wrap items-center justify-between gap-3 rounded-lg border border-destructive/30 bg-destructive/5 px-4 py-3 text-[13px] text-foreground"
        >
          <span className="inline-flex items-center gap-2">
            <TriangleAlert className="size-4 shrink-0 text-destructive" aria-hidden />
            有 {failedCount} 个任务的配置读取失败，对应行的开关已禁用，避免误写。
          </span>
          <Button size="sm" variant="outline" onClick={reloadConfigs}>
            重试
          </Button>
        </div>
      ) : null}

      <Card className="overflow-hidden p-0" aria-busy={configLoading}>
        <TaskTableHeader />
        {configLoading
          ? visibleIds.map((id) => <TaskRowSkeleton key={id} />)
          : visibleIds.map((id, index) => {
              const query = configQueries[TASK_ORDER.indexOf(id)];
              return (
                <TaskRow
                  key={id}
                  meta={TASK_META[id]}
                  order={index + 1}
                  config={configById[id]}
                  loadError={
                    query?.isError ? errorMessage(query.error) : null
                  }
                  runInfo={runIndex[id] ?? null}
                  accounts={accounts}
                  runningAccountIds={runningAccountIds}
                  expanded={expanded[id] === true}
                  onToggleExpanded={() => toggleExpanded(id)}
                  toggling={toggling[id] === true}
                  onEnabledChange={(next, previous) =>
                    void handleEnabledChange(id, next, previous)
                  }
                  onParamsSaved={(saved) => handleParamsSaved(id, saved)}
                  onRun={() => void handleRun(id)}
                  runningTask={runningTask}
                  hasLiveAccounts={liveAccounts.length > 0}
                />
              );
            })}
      </Card>

      <p className="flex items-start gap-2 text-[12px] leading-relaxed text-muted-foreground">
        <Info className="mt-0.5 size-3.5 shrink-0" aria-hidden />
        所有任务都遵循「先查后做」，已完成的部分会自动跳过；随机延迟与并发数在「任务调度」页集中配置。
      </p>
    </div>
  );
}

// ------------------------------------------------------------------ 调度提示

function SchedulerHint({
  scheduler,
  loading,
}: {
  scheduler: TasksStatusData['scheduler'] | undefined;
  loading: boolean;
}) {
  if (loading) return <Skeleton className="h-4 w-40" />;
  if (!scheduler) return <span>调度状态未知</span>;
  if (!scheduler.enabled) {
    return (
      <span className="inline-flex items-center gap-1.5">
        <Badge variant="secondary">调度已暂停</Badge>
        只能手动运行
      </span>
    );
  }
  return (
    <span>
      下次运行{' '}
      <span className="font-medium text-foreground" title={formatDateTime(scheduler.next_run)}>
        {scheduler.next_run ? formatRelative(scheduler.next_run) : '待调度器计算'}
      </span>
      {scheduler.timezone ? <span className="ml-1 opacity-80">· {scheduler.timezone}</span> : null}
    </span>
  );
}

// ------------------------------------------------------------------ 表头

const GRID = 'grid grid-cols-[34px_minmax(0,2.1fr)_72px_104px_minmax(0,1.15fr)_104px_128px] gap-x-3';

function TaskTableHeader() {
  return (
    <div
      className={cn(
        GRID,
        'hidden items-center border-b border-border bg-secondary/60 px-4 py-2 text-[11.5px] font-medium text-muted-foreground lg:grid',
      )}
    >
      <span className="text-right tabular">#</span>
      <span>任务</span>
      <span className="text-center">启用</span>
      <span>适用账号</span>
      <span>最近执行</span>
      <span>执行状态</span>
      <span className="text-right">操作</span>
    </div>
  );
}

function TaskRowSkeleton() {
  return (
    <div
      className={cn(
        GRID,
        'items-center border-b border-border px-4 py-3 last:border-b-0',
      )}
    >
      <Skeleton className="ml-auto h-4 w-3" />
      <div className="space-y-1.5 py-1">
        <Skeleton className="h-4 w-32" />
        <Skeleton className="h-3 w-3/4" />
      </div>
      <Skeleton className="mx-auto h-5 w-9 rounded-full" />
      <Skeleton className="h-4 w-16" />
      <Skeleton className="h-4 w-24" />
      <Skeleton className="h-5 w-16 rounded-full" />
      <Skeleton className="ml-auto h-8 w-24 rounded-md" />
    </div>
  );
}

// ------------------------------------------------------------------ 单行

interface TaskRowProps {
  meta: TaskMeta;
  order: number;
  config: TaskConfigMap[TaskId] | undefined;
  loadError: string | null;
  runInfo: TaskRunInfo | null;
  accounts: readonly Account[];
  runningAccountIds: readonly number[];
  expanded: boolean;
  onToggleExpanded: () => void;
  toggling: boolean;
  onEnabledChange: (next: boolean, previous: boolean) => void;
  onParamsSaved: (config: TaskConfigMap[TaskId]) => void;
  onRun: () => void;
  runningTask: TaskId | null;
  hasLiveAccounts: boolean;
}

function TaskRow({
  meta,
  order,
  config,
  loadError,
  runInfo,
  accounts,
  runningAccountIds,
  expanded,
  onToggleExpanded,
  toggling,
  onEnabledChange,
  onParamsSaved,
  onRun,
  runningTask,
  hasLiveAccounts,
}: TaskRowProps) {
  const fields = TASK_FIELDS[meta.id];
  const canExpand = fields.length > 0;
  const enabled = config?.enabled === true;
  const Icon = meta.icon;
  const panelId = `task-panel-${meta.id}`;

  const applicable = meta.id === 'unfollow';
  const running = runningAccountIds.length > 0 && enabled;
  const accountBadge = applicable ? (
    <Badge variant="outline">仅手动</Badge>
  ) : accounts.length === 0 ? (
    <Badge variant="outline">无账号</Badge>
  ) : (
    <span
      className="text-[13px] text-foreground"
      title={accounts.map((account) => account.name).join('、')}
    >
      全部 <span className="tabular text-muted-foreground">{accounts.length}</span> 个
    </span>
  );

  const statusCell = running ? (
    <Badge variant="warning">
      <span className="size-1.5 animate-pulse rounded-full bg-warning" aria-hidden />
      运行中
    </Badge>
  ) : !enabled ? (
    <span className="text-[12.5px] text-subtle-foreground">已停用</span>
  ) : runInfo ? (
    <Badge variant={LOG_STATUS_META[asLogLevel(runInfo.latest.status)].variant}>
      {LOG_STATUS_META[asLogLevel(runInfo.latest.status)].label}
    </Badge>
  ) : (
    <span className="text-[12.5px] text-subtle-foreground">暂无记录</span>
  );

  return (
    <div
      className={cn(
        'border-b border-border last:border-b-0 transition-colors duration-150',
        expanded && 'bg-secondary/40',
      )}
    >
      <div className={cn(GRID, 'items-center px-4 py-3')}>
        {/* 序号 */}
        <span className="tabular hidden text-right text-[12px] text-subtle-foreground lg:block">
          {order}
        </span>

        {/* 任务：图标 + 名称 + 说明（名称按钮负责展开参数区） */}
        <div className="flex min-w-0 items-center gap-3">
          <span
            aria-hidden
            className={cn(
              'grid size-8 shrink-0 place-items-center rounded-md border transition-colors duration-150',
              enabled
                ? 'border-brand/30 bg-brand-muted text-brand'
                : 'border-border bg-secondary text-subtle-foreground',
            )}
          >
            <Icon className="size-4" />
          </span>
          <div className="min-w-0">
            <div className="flex flex-wrap items-center gap-x-2 gap-y-1">
              {canExpand ? (
                <button
                  type="button"
                  onClick={onToggleExpanded}
                  aria-expanded={expanded}
                  aria-controls={panelId}
                  className="inline-flex cursor-pointer items-center gap-1 rounded text-left text-[13.5px] font-medium text-foreground transition-colors hover:text-brand focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring focus-visible:ring-offset-2 focus-visible:ring-offset-background"
                >
                  {meta.name}
                  <ChevronDown
                    aria-hidden
                    className={cn(
                      'size-3.5 text-muted-foreground transition-transform duration-150',
                      expanded && 'rotate-180',
                    )}
                  />
                </button>
              ) : (
                <span className="text-[13.5px] font-medium text-foreground">{meta.name}</span>
              )}
              {meta.risky ? (
                <Badge variant="warning">
                  <TriangleAlert aria-hidden className="size-3" />
                  需谨慎
                </Badge>
              ) : null}
              {meta.note ? (
                <Badge variant="outline" className="font-normal text-muted-foreground">
                  {meta.note}
                </Badge>
              ) : null}
            </div>
            <p className="mt-0.5 line-clamp-2 text-[12.5px] leading-5 text-muted-foreground">
              {meta.description}
            </p>
          </div>
        </div>

        {/* 启用开关：即时生效 */}
        <div className="flex items-center justify-center">
          {loadError ? (
            <Tooltip>
              <TooltipTrigger asChild>
                <span className="inline-flex">
                  <Switch checked={false} disabled aria-label={`「${meta.name}」配置读取失败`} />
                </span>
              </TooltipTrigger>
              <TooltipContent>{loadError}</TooltipContent>
            </Tooltip>
          ) : config ? (
            <Switch
              checked={enabled}
              disabled={toggling}
              aria-label={`${enabled ? '停用' : '启用'}「${meta.name}」`}
              onCheckedChange={(next) => onEnabledChange(next, enabled)}
            />
          ) : (
            <Skeleton className="h-5 w-9 rounded-full" />
          )}
        </div>

        {/* 适用账号 */}
        <div className="min-w-0">{accountBadge}</div>

        {/* 最近执行 */}
        <div className="min-w-0 text-[12.5px]">
          {runInfo ? (
            <>
              <span
                className="block truncate text-foreground"
                title={formatDateTime(runInfo.latest.created_at)}
              >
                {formatRelative(runInfo.latest.created_at)}
              </span>
              {runInfo.successToday > 0 ? (
                <span className="text-[11.5px] text-muted-foreground">
                  今日成功 {runInfo.successToday} 次
                </span>
              ) : null}
            </>
          ) : (
            <span className="text-subtle-foreground">暂无记录</span>
          )}
        </div>

        {/* 执行状态 */}
        <div className="min-w-0">{statusCell}</div>

        {/* 操作 */}
        <div className="flex items-center justify-end gap-1.5">
          {canExpand ? (
            <Button
              size="sm"
              variant="ghost"
              onClick={onToggleExpanded}
              aria-expanded={expanded}
              aria-controls={panelId}
            >
              {expanded ? '收起' : '配置'}
            </Button>
          ) : (
            <Button size="sm" variant="ghost" disabled title="该任务没有可调参数">
              <CircleHelp className="size-4" aria-hidden />
              无参数
            </Button>
          )}
          <Tooltip>
            <TooltipTrigger asChild>
              <span className="inline-flex">
                <Button
                  size="sm"
                  variant="outline"
                  onClick={onRun}
                  disabled={!hasLiveAccounts || runningTask !== null || !enabled}
                  loading={runningTask === meta.id}
                >
                  {runningTask === meta.id ? null : <Play className="size-3.5" aria-hidden />}
                  运行
                </Button>
              </span>
            </TooltipTrigger>
            <TooltipContent>
              {!hasLiveAccounts
                ? '没有启用中的账号'
                : !enabled
                  ? '任务已停用，先启用再运行'
                  : '立即运行全部启用账号（后端按账号触发，不按单个任务）'}
            </TooltipContent>
          </Tooltip>
        </div>
      </div>

      {expanded && canExpand ? (
        <TaskPanel
          meta={meta}
          panelId={panelId}
          config={config}
          runInfo={runInfo}
          onSaved={onParamsSaved}
        />
      ) : null}
    </div>
  );
}

// ------------------------------------------------------------------ 参数区

interface TaskPanelProps {
  meta: TaskMeta;
  panelId: string;
  config: TaskConfigMap[TaskId] | undefined;
  runInfo: TaskRunInfo | null;
  onSaved: (config: TaskConfigMap[TaskId]) => void;
}

function TaskPanel({ meta, panelId, config, runInfo, onSaved }: TaskPanelProps) {
  const { toast } = useToast();
  const fields = TASK_FIELDS[meta.id];
  const [draft, setDraft] = useState<DraftValues>(() =>
    config ? pickParams(meta.id, config) : {},
  );
  const [saving, setSaving] = useState(false);
  const [problem, setProblem] = useState<string | null>(null);

  // 配置可能在展开期间被别处刷新：只有没改动时才跟随服务端的值
  const baseline = config ? pickParams(meta.id, config) : {};
  const dirty = !sameValues(draft, baseline);

  const setField = useCallback((key: string, value: string) => {
    setProblem(null);
    setDraft((previous) => ({ ...previous, [key]: value }));
  }, []);

  const handleSave = useCallback(async () => {
    if (saving || !config) return;
    const { patch, problem: found } = toPatch(meta.id, draft);
    if (found) {
      setProblem(found);
      return;
    }
    setSaving(true);
    setProblem(null);
    try {
      // 浅合并：这里只带参数键，绝不带 enabled，所以不会覆盖行右开关的状态
      const saved = await tasksApi.save(meta.id, patch as Partial<TaskConfigMap[TaskId]>);
      onSaved(saved);
      setDraft(pickParams(meta.id, saved));
      toast.success(`「${meta.name}」参数已保存`);
    } catch (error) {
      setProblem(errorMessage(error));
      toast.error(error);
    } finally {
      setSaving(false);
    }
  }, [config, draft, meta.id, meta.name, onSaved, saving, toast]);

  const handleReset = useCallback(() => {
    setDraft(baseline);
    setProblem(null);
  }, [baseline]);

  return (
    <div
      id={panelId}
      className="border-t border-border bg-card px-4 py-4 lg:pl-[62px]"
    >
      <div className="grid gap-5 xl:grid-cols-[minmax(0,1fr)_260px]">
        <div className="min-w-0">
          {meta.riskNote ? (
            <div className="mb-4 flex gap-2 rounded-md border border-warning/30 bg-warning/10 px-3 py-2 text-[12.5px] leading-5 text-foreground">
              <TriangleAlert className="mt-0.5 size-4 shrink-0 text-warning" aria-hidden />
              <span>{meta.riskNote}</span>
            </div>
          ) : null}

          <div className="grid grid-cols-1 gap-x-6 gap-y-4 sm:grid-cols-2">
            {fields.map((field) => (
              <ParamField
                key={field.key}
                idPrefix={meta.id}
                field={field}
                value={draft[field.key] ?? ''}
                disabled={saving}
                onChange={(value) => setField(field.key, value)}
              />
            ))}
          </div>

          <div className="mt-5 flex flex-wrap items-center gap-3">
            <Button onClick={() => void handleSave()} disabled={saving || !dirty} loading={saving}>
              保存参数
            </Button>
            <Button variant="ghost" onClick={handleReset} disabled={saving || !dirty}>
              撤销改动
            </Button>
            <span className="text-[12px] text-muted-foreground">
              {dirty ? '有未保存的改动' : '参数与磁盘上的配置一致'}
            </span>
            {problem ? (
              <span role="alert" className="text-[12px] text-destructive">
                {problem}
              </span>
            ) : null}
          </div>
        </div>

        <aside className="min-w-0 rounded-md border border-border bg-secondary/50 px-3 py-2.5">
          <p className="text-[12px] font-medium text-foreground">配置说明</p>
          <p className="mt-1 text-[12px] leading-5 text-muted-foreground">{meta.detail}</p>
          <dl className="mt-2.5 space-y-1.5 text-[11.5px]">
            <div className="flex items-baseline justify-between gap-2">
              <dt className="text-muted-foreground">配置键</dt>
              <dd className="font-mono text-foreground">tasks.{meta.id}</dd>
            </div>
            <div className="flex items-baseline justify-between gap-2">
              <dt className="text-muted-foreground">最近执行</dt>
              <dd className="text-foreground">
                {runInfo ? formatRelative(runInfo.latest.created_at) : '暂无记录'}
              </dd>
            </div>
            {runInfo?.latestFailed ? (
              <div className="flex items-baseline justify-between gap-2">
                <dt className="text-muted-foreground">最近失败</dt>
                <dd className="text-destructive">
                  {formatRelative(runInfo.latestFailed.created_at)}
                </dd>
              </div>
            ) : null}
          </dl>
          {runInfo ? (
            <details className="mt-2 group">
              <summary className="cursor-pointer list-none text-[11.5px] text-muted-foreground hover:text-foreground">
                <span className="group-open:hidden">查看执行结果</span>
                <span className="hidden group-open:inline">收起执行结果</span>
              </summary>
              <div className="mt-1.5 space-y-1.5">
                <p className="break-words text-[11.5px] leading-5 text-muted-foreground">
                  <span className="font-mono text-[11px] text-foreground">
                    [{runInfo.latest.task_type}]
                  </span>{' '}
                  {runInfo.latest.message}
                </p>
                {runInfo.latestFailed ? (
                  <p className="break-words text-[11.5px] leading-5 text-destructive">
                    <span className="font-mono text-[11px]">[失败]</span>{' '}
                    {runInfo.latestFailed.message}
                  </p>
                ) : null}
              </div>
            </details>
          ) : null}
        </aside>
      </div>
    </div>
  );
}

function ParamField({
  field,
  value,
  idPrefix,
  disabled,
  onChange,
}: {
  field: FieldDef;
  value: string;
  idPrefix: TaskId;
  disabled: boolean;
  onChange: (value: string) => void;
}) {
  const id = `task-${idPrefix}-${field.key}`;

  if (field.kind === 'bool') {
    return (
      <div className="flex min-h-9 items-center justify-between gap-3 border-b border-border pb-2">
        <div className="min-w-0">
          <Label htmlFor={id} className="cursor-pointer text-[13px] font-medium text-foreground">
            {field.label}
          </Label>
          {field.hint ? (
            <p className="mt-0.5 text-[11.5px] leading-4 text-muted-foreground">{field.hint}</p>
          ) : null}
        </div>
        <Switch
          id={id}
          checked={value === 'true'}
          disabled={disabled}
          onCheckedChange={(next) => onChange(next ? 'true' : 'false')}
        />
      </div>
    );
  }

  return (
    <div className="min-w-0">
      <Label htmlFor={id} className="text-[13px] font-medium text-foreground">
        {field.label}
      </Label>
      <div className="mt-1.5 flex items-center gap-2">
        <Input
          id={id}
          type={field.kind === 'number' ? 'number' : 'text'}
          inputMode={field.kind === 'number' ? 'numeric' : undefined}
          min={field.min}
          max={field.max}
          step={field.kind === 'number' ? 1 : undefined}
          value={value}
          disabled={disabled}
          placeholder={field.placeholder}
          onChange={(event) => onChange(event.target.value)}
          className={cn(
            field.kind === 'number' && 'font-mono',
            // 输入框限宽，不拉满整行
            field.width === 'narrow' ? 'max-w-[8.5rem]' : 'max-w-[15rem]',
          )}
        />
        {field.hint ? (
          <span className="shrink-0 text-[11.5px] text-muted-foreground">{field.hint}</span>
        ) : null}
      </div>
    </div>
  );
}
