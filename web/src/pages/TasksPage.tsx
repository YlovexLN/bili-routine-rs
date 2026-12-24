/** 每日任务页：开关与参数分别走 `/api/tasks/:id` 浅合并提交，互不覆盖。 */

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
  Play,
  PlayCircle,
  RefreshCw,
  Settings2,
  TriangleAlert,
  UserMinus,
} from 'lucide-react';
import type { LucideIcon } from 'lucide-react';

import { errorMessage } from '@/api/client';
import { accountsApi, tasksApi } from '@/api/endpoints';
import type {
  Account,
  LogLevel,
  LiveMedalTaskSettings,
  RunningTaskEntry,
  TaskConfigMap,
  TaskId,
  TaskLatestStatus,
  TasksStatusData,
} from '@/api/types';
import { TASK_IDS } from '@/api/types';
import { PageHeader } from '@/components/PageHeader';
import { useNavigate } from '@/components/layout/router';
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
import { parseUidList } from '@/lib/uidList';

const RECENT_LOG_LIMIT = 500;

// ------------------------------------------------------------------ 任务元数据

type FieldKind = 'bool' | 'number' | 'text';

interface FieldDef {
  key: string;
  label: string;
  hint?: string;
  kind: FieldKind;
  width: 'narrow' | 'wide';
  min?: number;
  max?: number;
  placeholder?: string;
}

interface TaskMeta {
  id: TaskId;
  name: string;
  description: string;
  detail: string;
  category: 'content' | 'live' | 'vip' | 'extra' | 'manual';
  icon: LucideIcon;
  risky: boolean;
  riskNote?: string;
  note?: string;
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
    description:
      '拉取账号已有粉丝牌，按黑白名单与等级阈值筛选后，执行点亮、自定义次数点赞（仅在开播时）及可选发弹幕（默认仅未开播时）。不送礼物、不产生消费。',
    detail:
      '在系统设置中搜索主播名并批量选择白名单/黑名单：白名单非空时只处理白名单，否则跳过黑名单。设置「跳过等级」可自动跳过 21 级等已达标的牌子。当天每个牌子的点赞/弹幕进度只记一次，未开播的点赞会在进程内自动补点，也可按额外时间点定时补跑。',
    category: 'live',
    icon: HeartHandshake,
    risky: true,
    riskNote:
      '点赞 30 次即可维持灯牌点亮（单直播间上限 1000 次，按每批最多 50 次分批上报）；发弹幕默认关闭，开启后默认只在主播未开播时发送。建议把「直播间间隔」保持在 800ms 以上；点赞接口失败会按跳过处理。',
    logTypes: ['live_medal'],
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
    detail: '没有可调参数，只有启用开关。',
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

const TASK_ORDER: readonly TaskId[] = TASK_IDS;

// ------------------------------------------------------------------ 参数字段定义

type FieldsFor<K extends TaskId> = readonly (FieldDef & {
  key: Exclude<keyof TaskConfigMap[K] & string, 'enabled'>;
})[];

function defineFields<K extends TaskId>(fields: FieldsFor<K>): readonly FieldDef[] {
  return fields;
}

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
    {
      key: 'video_bvid',
      label: '观看 / 分享用的视频 BV 号',
      hint: '只接受 BV 号，如 BV1bT421e7zF；留空则每次从全站排行榜随机挑视频（观看最多 3 个），填写则观看与分享固定使用该 BV 号',
      kind: 'text',
      width: 'wide',
      placeholder: 'BV1bT421e7zF',
    },
    {
      key: 'coin_max_count',
      label: '每日最多投币数',
      hint: '0 = 不投；B 站每日最多 5 枚（50 经验）',
      kind: 'number',
      width: 'narrow',
      min: 0,
      max: 5,
    },
  ]),
  live_medal: defineFields<'live_medal'>([
    {
      key: 'like',
      label: '给每个牌子直播间点赞',
      hint: '默认关；点赞 30 次可点亮灯牌，失败跳过',
      kind: 'bool',
      width: 'narrow',
    },
    {
      key: 'like_count',
      label: '单直播间点赞次数',
      hint: '1–1000，默认 30（分批上报，每批最多 50）',
      kind: 'number',
      width: 'narrow',
      min: 1,
      max: 1000,
    },
    {
      key: 'danmaku',
      label: '给每个牌子直播间发弹幕',
      hint: '默认关；房间来自粉丝牌',
      kind: 'bool',
      width: 'narrow',
    },
    {
      key: 'danmaku_count',
      label: '单直播间弹幕条数',
      hint: '1–10，默认 1',
      kind: 'number',
      width: 'narrow',
      min: 1,
      max: 10,
    },
    {
      key: 'danmaku_only_when_offline',
      label: '弹幕仅未开播时发送',
      hint: '默认开；开播中跳过等待补发，关闭则不做开播判断',
      kind: 'bool',
      width: 'narrow',
    },
    {
      key: 'danmaku_text',
      label: '弹幕内容',
      hint: '留空则用「签到」',
      kind: 'text',
      width: 'wide',
      placeholder: '签到',
    },
    {
      key: 'skip_level',
      label: '跳过达到等级的牌子',
      hint: '0 = 不限制；例如填 21 表示跳过 ≥21 级',
      kind: 'number',
      width: 'narrow',
      min: 0,
      max: 120,
    },
    {
      key: 'room_interval_ms',
      label: '直播间间隔',
      hint: '毫秒，建议 ≥ 800',
      kind: 'number',
      width: 'narrow',
      min: 0,
    },
    {
      key: 'retry_enabled',
      label: '未开播自动补点',
      hint: '进程内按间隔重试未完成的点赞/弹幕',
      kind: 'bool',
      width: 'narrow',
    },
    {
      key: 'retry_interval_mins',
      label: '补点间隔（分钟）',
      hint: '5–120，默认 20',
      kind: 'number',
      width: 'narrow',
      min: 5,
      max: 120,
    },
    {
      key: 'retry_until',
      label: '补点截止时间',
      hint: 'HH:MM，超过后不再自动补点',
      kind: 'text',
      width: 'narrow',
      placeholder: '23:30',
    },
    {
      key: 'extra_runs_enabled',
      label: '多时段定时补跑',
      hint: '在额外时间点只运行粉丝牌任务',
      kind: 'bool',
      width: 'narrow',
    },
    {
      key: 'extra_run_times',
      label: '额外补跑时间点',
      hint: '逗号分隔的 HH:MM，最多 12 个',
      kind: 'text',
      width: 'wide',
      placeholder: '10:00,15:00,20:00,22:00',
    },
  ]),
  vip_sign: defineFields<'vip_sign'>([]),
  vip_privilege: defineFields<'vip_privilege'>([]),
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

// ------------------------------------------------------------------ 服务端聚合 → 执行结果

interface TaskRunLatest {
  task_type: string;
  status: string;
  message: string;
  created_at: string;
  needs_relogin: boolean;
}

interface TaskRunInfo {
  latest: TaskRunLatest;
  latestFailed: { message: string; created_at: string } | null;
  successToday: number;
}

function buildRunIndex(
  tasks: Record<string, TaskLatestStatus> | undefined,
): Partial<Record<TaskId, TaskRunInfo>> {
  const index: Partial<Record<TaskId, TaskRunInfo>> = {};
  if (!tasks) return index;
  for (const id of TASK_ORDER) {
    let latest: TaskRunLatest | null = null;
    let latestFailed: TaskRunInfo['latestFailed'] = null;
    let successToday = 0;
    for (const taskType of TASK_META[id].logTypes) {
      const entry = tasks[taskType];
      if (!entry) continue;
      successToday += entry.success_today;
      if (latest === null || Date.parse(entry.created_at) > Date.parse(latest.created_at)) {
        latest = {
          task_type: taskType,
          status: entry.status,
          message: entry.message,
          created_at: entry.created_at,
          needs_relogin: entry.needs_relogin,
        };
      }
      if (
        entry.latest_failed &&
        (latestFailed === null ||
          Date.parse(entry.latest_failed.created_at) > Date.parse(latestFailed.created_at))
      ) {
        latestFailed = entry.latest_failed;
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
  const [toggling, setToggling] = useState<Partial<Record<TaskId, boolean>>>({});
  const [runningTask, setRunningTask] = useState<TaskId | null>(null);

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
    () => buildRunIndex(statusQuery.data?.tasks),
    [statusQuery.data?.tasks],
  );

  // SSE：任务日志 / 运行状态变化时，只做一次轻量刷新，不逐条写状态
  useSse({
    maxLines: 100,
    onEvent: (line) => {
      if (line.kind === 'task_log') {
        void queryClient.invalidateQueries({ queryKey: ['tasks', 'status'] });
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
  const runningTasks = scheduler?.running_tasks ?? [];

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
          liveAccounts.map((account: Account) => accountsApi.run(account.id, id)),
        );
        const accepted = handles.filter((handle) => 'accepted' in handle && handle.accepted).length;
        if (accepted > 0) {
          toast.success(
            `已开始运行「${TASK_META[id].name}」· ${accepted} 个账号`,
            { description: '只运行该任务，其它任务不会触发' },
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
        <div className="flex flex-wrap items-center gap-x-6 gap-y-2 text-[0.8125rem] text-muted-foreground">
          <span>
            已启用{' '}
            <span className="tabular-nums font-medium text-foreground">
              {configLoading && enabledCount === 0 ? '–' : enabledCount}
            </span>{' '}
            / {TASK_ORDER.length} 个任务
          </span>
          <span>
            账号{' '}
            <span className="tabular-nums font-medium text-foreground">{liveAccounts.length}</span> 个启用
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
                'inline-flex h-8 items-center gap-1.5 rounded-md border px-2.5 text-[0.78125rem] font-medium transition-colors duration-150',
                active
                  ? 'border-brand/40 bg-brand-muted text-brand'
                  : 'border-border bg-card text-muted-foreground hover:border-border-hover hover:text-foreground',
              )}
            >
              {category.label}
              <span className="tabular-nums text-[0.6875rem] opacity-70">{count}</span>
            </button>
          );
        })}
      </div>

      {failedCount > 0 ? (
        <div
          role="alert"
          className="flex flex-wrap items-center justify-between gap-3 rounded-lg border border-destructive/30 bg-destructive/5 px-4 py-3 text-[0.8125rem] text-foreground"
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
                  runningTasks={runningTasks}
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

      <p className="flex items-start gap-2 text-[0.75rem] leading-relaxed text-muted-foreground">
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

const GRID = 'flex flex-col gap-3 lg:grid lg:grid-cols-[34px_minmax(0,2.1fr)_72px_104px_minmax(0,1.15fr)_104px_128px] lg:items-center lg:gap-x-3 lg:gap-y-0';

function TaskTableHeader() {
  return (
    <div
      className={cn(
        GRID,
        'hidden items-center border-b border-border bg-secondary/60 px-4 py-2 text-[0.71875rem] font-medium text-muted-foreground lg:grid',
      )}
    >
      <span className="text-right tabular-nums">#</span>
      <span>任务</span>
      <span className="text-center">启用</span>
      <span>适用账号</span>
      <span>最近执行</span>
      <span>最近一次结果</span>
      <span className="text-right">操作</span>
    </div>
  );
}

function TaskRowSkeleton() {
  return (
    <div
      className={cn(
        GRID,
        'border-b border-border px-4 py-3 last:border-b-0',
      )}
    >
      <Skeleton className="ml-auto hidden h-4 w-3 lg:block" />
      <div className="space-y-1.5 py-1">
        <Skeleton className="h-4 w-32" />
        <Skeleton className="h-3 w-3/4" />
      </div>
      <Skeleton className="hidden h-5 w-9 rounded-full lg:mx-auto lg:block" />
      <Skeleton className="hidden h-4 w-16 lg:block" />
      <Skeleton className="hidden h-4 w-24 lg:block" />
      <Skeleton className="hidden h-5 w-16 rounded-full lg:block" />
      <Skeleton className="h-8 w-24 rounded-md lg:ml-auto" />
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
  runningTasks: readonly RunningTaskEntry[];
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
  runningTasks,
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
  const running =
    enabled &&
    runningTasks.some((entry) => entry.task === null || entry.task === meta.id);
  const accountBadge = applicable ? (
    <Badge variant="outline">仅手动</Badge>
  ) : accounts.length === 0 ? (
    <Badge variant="outline">无账号</Badge>
  ) : (
    <span
      className="text-[0.8125rem] text-foreground"
      title={accounts.map((account) => account.name).join('、')}
    >
      全部 <span className="tabular-nums text-muted-foreground">{accounts.length}</span> 个
    </span>
  );

  const statusCell = running ? (
    <Badge variant="warning">
      <span className="size-1.5 animate-pulse rounded-full bg-warning" aria-hidden />
      运行中
    </Badge>
  ) : !enabled ? (
    <span className="text-[0.78125rem] text-subtle-foreground">已停用</span>
  ) : runInfo ? (
    runInfo.latest.needs_relogin ? (
      <Badge variant="warning" title={runInfo.latest.message}>
        需要重新登录
      </Badge>
    ) : (
      <Badge
        variant={LOG_STATUS_META[asLogLevel(runInfo.latest.status)].variant}
        title={runInfo.latest.message}
      >
        {LOG_STATUS_META[asLogLevel(runInfo.latest.status)].label}
      </Badge>
    )
  ) : (
    <span className="text-[0.78125rem] text-subtle-foreground">暂无记录</span>
  );

  return (
    <div
      className={cn(
        'border-b border-border last:border-b-0 transition-colors duration-150',
        expanded && 'bg-secondary/40',
      )}
    >
      <div className={cn(GRID, 'px-4 py-3.5 lg:py-3')}>
        {/* 序号 */}
        <span className="tabular-nums hidden text-right text-[0.75rem] text-subtle-foreground lg:block">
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
                  className="inline-flex cursor-pointer items-center gap-1 rounded text-left text-[0.84375rem] font-medium text-foreground transition-colors hover:text-brand focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring focus-visible:ring-offset-2 focus-visible:ring-offset-background"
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
                <span className="text-[0.84375rem] font-medium text-foreground">{meta.name}</span>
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
            <p className="mt-0.5 line-clamp-2 text-[0.78125rem] leading-5 text-muted-foreground">
              {meta.description}
            </p>
          </div>
          <div className="ml-auto shrink-0 lg:hidden">
            {loadError ? (
              <Switch checked={false} disabled aria-label={`「${meta.name}」配置读取失败`} />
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
        </div>

        {/* 启用开关：即时生效 */}
        <div className="hidden items-center justify-center lg:flex">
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
        <div className="hidden min-w-0 lg:block">{accountBadge}</div>

        {/* 最近执行 */}
        <div className="hidden min-w-0 text-[0.78125rem] lg:block">
          {runInfo ? (
            <>
              <span
                className="block truncate text-foreground"
                title={formatDateTime(runInfo.latest.created_at)}
              >
                {formatRelative(runInfo.latest.created_at)}
              </span>
              {runInfo.successToday > 0 ? (
                <span className="text-[0.71875rem] text-muted-foreground">
                  今日成功 {runInfo.successToday} 次
                </span>
              ) : null}
            </>
          ) : (
            <span className="text-subtle-foreground">暂无记录</span>
          )}
        </div>

        {/* 执行状态 */}
        <div className="hidden min-w-0 lg:block">{statusCell}</div>

        {/* 移动端状态与元信息条 */}
        <div className="flex flex-wrap items-center gap-x-3 gap-y-1.5 border-t border-border/60 pt-2.5 text-[0.75rem] lg:hidden">
          <span className="inline-flex items-center gap-1.5">{statusCell}</span>
          <span className="text-border" aria-hidden>·</span>
          <span className="text-muted-foreground">{accountBadge}</span>
          {runInfo ? (
            <>
              <span className="text-border" aria-hidden>·</span>
              <span className="text-muted-foreground" title={formatDateTime(runInfo.latest.created_at)}>
                {formatRelative(runInfo.latest.created_at)}
              </span>
            </>
          ) : null}
        </div>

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
                  disabled={!hasLiveAccounts || runningTask !== null || !enabled || running}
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
                  : running
                    ? '该任务正在运行中'
                    : `只运行「${meta.name}」（全部启用账号）`}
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
  const navigate = useNavigate();
  const fields = TASK_FIELDS[meta.id];
  const liveMedalConfig =
    meta.id === 'live_medal' ? (config as LiveMedalTaskSettings | undefined) : undefined;
  const whitelistCount = liveMedalConfig ? parseUidList(liveMedalConfig.whitelist_uids).length : 0;
  const blacklistCount = liveMedalConfig ? parseUidList(liveMedalConfig.blacklist_uids).length : 0;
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
            <div className="mb-4 flex gap-2 rounded-md border border-warning/30 bg-warning/10 px-3 py-2 text-[0.78125rem] leading-5 text-foreground">
              <TriangleAlert className="mt-0.5 size-4 shrink-0 text-warning" aria-hidden />
              <span>{meta.riskNote}</span>
            </div>
          ) : null}

          {meta.id === 'live_medal' ? (
            <div className="mb-4 rounded-md border border-border bg-secondary/40 px-3 py-2.5">
              <div className="flex flex-wrap items-start justify-between gap-3">
                <div className="min-w-0">
                  <p className="text-[0.8125rem] font-medium text-foreground">主播范围</p>
                  <p className="mt-1 max-w-[68ch] text-[0.75rem] leading-5 text-muted-foreground">
                    在系统设置中搜索主播名并批量选择；白名单非空时只处理白名单，否则跳过黑名单。
                  </p>
                  <p className="mt-1 text-[0.71875rem] text-muted-foreground">
                    白名单 {whitelistCount} 位 · 黑名单 {blacklistCount} 位
                  </p>
                </div>
                <Button
                  variant="outline"
                  size="sm"
                  onClick={() => navigate('/settings?tab=medal-list')}
                  disabled={saving}
                >
                  <Settings2 aria-hidden />
                  选择主播名单
                </Button>
              </div>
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
            <span className="text-[0.75rem] text-muted-foreground">
              {dirty ? '有未保存的改动' : '参数与磁盘上的配置一致'}
            </span>
            {problem ? (
              <span role="alert" className="text-[0.75rem] text-destructive">
                {problem}
              </span>
            ) : null}
          </div>
        </div>

        <aside className="min-w-0 rounded-md border border-border bg-secondary/50 px-3 py-2.5">
          <p className="text-[0.75rem] font-medium text-foreground">配置说明</p>
          <p className="mt-1 text-[0.75rem] leading-5 text-muted-foreground">{meta.detail}</p>
          <dl className="mt-2.5 space-y-1.5 text-[0.71875rem]">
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
              <summary className="cursor-pointer list-none text-[0.71875rem] text-muted-foreground hover:text-foreground">
                <span className="group-open:hidden">查看执行结果</span>
                <span className="hidden group-open:inline">收起执行结果</span>
              </summary>
              <div className="mt-1.5 space-y-1.5">
                <p className="break-words text-[0.71875rem] leading-5 text-muted-foreground">
                  <span className="font-mono text-[0.6875rem] text-foreground">
                    [{runInfo.latest.task_type}]
                  </span>{' '}
                  {runInfo.latest.message}
                </p>
                {runInfo.latestFailed ? (
                  <p className="break-words text-[0.71875rem] leading-5 text-destructive">
                    <span className="font-mono text-[0.6875rem]">[失败]</span>{' '}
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
          <Label htmlFor={id} className="cursor-pointer text-[0.8125rem] font-medium text-foreground">
            {field.label}
          </Label>
          {field.hint ? (
            <p className="mt-0.5 text-[0.71875rem] leading-4 text-muted-foreground">{field.hint}</p>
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
      <Label htmlFor={id} className="text-[0.8125rem] font-medium text-foreground">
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
            field.width === 'narrow' ? 'max-w-[8.5rem]' : 'max-w-[15rem]',
          )}
        />
        {field.hint ? (
          <span className="shrink-0 text-[0.71875rem] text-muted-foreground">{field.hint}</span>
        ) : null}
      </div>
    </div>
  );
}
