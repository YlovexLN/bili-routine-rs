/**
 * 任务调度：只管「什么时候跑、跑多快、哪个时区」。
 *
 * 单独成页是为了把调度配置和任务参数分开（任务本身的开关与参数在「每日任务」页）。
 *
 * 后端字段（`src/config.rs`）：
 * * `schedule.enabled` / `schedule.cron` / `schedule.max_concurrency`
 * * `network.delay_min_secs` / `network.delay_max_secs`
 * * `settings.timezone`
 * * `schedule.max_retries` —— 后端已支持（`u32`，0 = 不重试，上限 3）
 *
 * 保存走 `POST /api/settings`（整份覆盖 `config.toml` 并热重载调度器），
 * 所以这里先 `GET /api/settings` 拿到整份配置，只改调度相关字段再整份提交。
 * 推送凭据在 GET 时已被替换成 `__KEEP__` 占位符，原样传回即表示「不修改」。
 *
 * 「下一次执行时间预览」有两条来源：
 * 1. 后端已注册的定时任务：`GET /api/tasks/status` 的 `scheduler.next_run`（权威值）
 * 2. 表单里改了但还没保存的 Cron：前端按 `schedule.cron` + 时区推算（标注「预览」）
 */

import { useCallback, useMemo, useState } from 'react';
import { useQuery, useQueryClient } from '@tanstack/react-query';
import {
  AlarmClock,
  CalendarClock,
  Clock3,
  Globe,
  Info,
  PauseCircle,
  PlayCircle,
  RefreshCw,
  RotateCcw,
  Save,
  Timer,
  Waypoints,
} from 'lucide-react';

import { errorMessage } from '@/api/client';
import { logsApi, settingsApi, tasksApi } from '@/api/endpoints';
import type { ScheduleConfig, Settings } from '@/api/types';
import { PageHeader } from '@/components/PageHeader';
import { StatCard, StatGrid } from '@/components/StatCard';
import { Badge } from '@/components/ui/badge';
import type { BadgeProps } from '@/components/ui/badge';
import { Button } from '@/components/ui/button';
import { Card, CardContent, CardHeader, CardTitle } from '@/components/ui/card';
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from '@/components/ui/dialog';
import { Input } from '@/components/ui/input';
import { Label } from '@/components/ui/label';
import { Separator } from '@/components/ui/separator';
import { Skeleton } from '@/components/ui/skeleton';
import { Switch } from '@/components/ui/switch';
import { useToast } from '@/hooks/useToast';
import { cn } from '@/lib/utils';
import { formatDateTime, formatRelative } from '@/lib/format';

/**
 * 后端还在给 `schedule` 加字段；读不到 `max_retries` 时按 0 显示。
 *
 * `api/types.ts` 的 `ScheduleConfig` 尚未补上该字段，所以这里在类型上放宽一位；
 * 等类型同步后可以直接改用 `ScheduleConfig['max_retries']`。
 */
type ScheduleConfigWithRetries = ScheduleConfig & { max_retries?: number };

/** 与 `src/config.rs` 的 `validate()` 保持一致。 */
const MIN_CONCURRENCY = 1;
const MAX_CONCURRENCY = 8;
/** `src/config.rs` 的 `MAX_RETRIES_LIMIT`：超过后端会直接拒绝保存。 */
const MAX_RETRIES = 3;
const MAX_DELAY_SECS = 600;

/** 常用时区（后端用 IANA 名称，`chrono_tz` 解析）。 */
const TIMEZONES: readonly string[] = [
  'Asia/Shanghai',
  'Asia/Hong_Kong',
  'Asia/Taipei',
  'Asia/Tokyo',
  'Asia/Singapore',
  'Europe/London',
  'Europe/Berlin',
  'America/New_York',
  'America/Los_Angeles',
  'UTC',
];

// ------------------------------------------------------------------ Cron

/** 星期字段的取值：0 和 7 都表示周日。 */
const CRON_WEEKDAYS = ['周日', '周一', '周二', '周三', '周四', '周五', '周六'] as const;

const CRON_PRESETS: readonly { label: string; cron: string; hint: string }[] = [
  { label: '每天 09:00', cron: '0 9 * * *', hint: '默认' },
  { label: '每天 08:30', cron: '30 8 * * *', hint: '' },
  { label: '每天 12:00', cron: '0 12 * * *', hint: '' },
  { label: '工作日 09:00', cron: '0 9 * * 1-5', hint: '周一至周五' },
  { label: '每 6 小时', cron: '0 */6 * * *', hint: '' },
];

interface CronParseResult {
  ok: boolean;
  /** 出错时给用户看的原因 */
  problem?: string;
  /** 「分 时」的直读结果，给常见形态做自然语言描述 */
  minutes?: string;
  hours?: string;
  /** 能识别成「每天 / 工作日 / 每周某天」时的描述 */
  pattern?: 'daily' | 'weekdays' | 'weekly' | 'interval' | 'unknown';
  /** pattern 命中时，每天要跑的分钟数（本地该时区的 0..1439） */
  minuteOffsets?: number[];
  /** pattern 命中且是每周时，命中的星期（0=周日） */
  days?: number[];
}

function parseField(raw: string, min: number, max: number, normalize?: (v: number) => number) {
  const values = new Set<number>();
  for (const part of raw.split(',')) {
    const chunk = part.trim();
    if (!chunk) return null;
    const [rangePart, stepPart] = chunk.split('/');
    if (rangePart === undefined) return null;
    let step = 1;
    if (stepPart !== undefined) {
      if (!/^\d+$/.test(stepPart)) return null;
      step = Number(stepPart);
      if (step < 1) return null;
    }
    const expand = (token: string): number[] | null => {
      if (token === '*') return range(min, max);
      const dash = token.split('-');
      if (dash.length === 2) {
        const [a, b] = dash;
        if (!a || !b || !/^\d+$/.test(a) || !/^\d+$/.test(b)) return null;
        const lo = Number(a);
        const hi = Number(b);
        if (lo > hi) return null;
        return range(lo, hi);
      }
      if (!/^\d+$/.test(token)) return null;
      // `5/10` 在 Cron 里等价于 `5-max/10`
      if (stepPart !== undefined) return range(Number(token), max);
      return [Number(token)];
    };
    const expanded = expand(rangePart);
    if (!expanded) return null;
    for (const [index, value] of expanded.entries()) {
      const normalized = normalize ? normalize(value) : value;
      if (normalized < min || normalized > max) return null;
      if (index % step !== 0) continue;
      values.add(normalized);
    }
  }
  return values;
}

function range(lo: number, hi: number): number[] {
  const out: number[] = [];
  for (let value = lo; value <= hi; value += 1) out.push(value);
  return out;
}

/**
 * 轻量解析 5 段 Cron，只为「预览下一次执行时间」。
 *
 * 只覆盖标准写法（`*`、`a`、`a-b`、`a,b`、`* / n`、`a-b/n`）。
 * 后端的 `tokio-cron-scheduler` 才是一次真正的校验 —— 这里解析不出来时
 * 提示「请以保存后的结果为最终依据」，不回显错误结论。
 */
function parseCron(expression: string): CronParseResult {
  const parts = expression.trim().split(/\s+/);
  if (parts.length !== 5) {
    return { ok: false, problem: 'Cron 必须是 5 段：分 时 日 月 星期' };
  }
  const [minutePart, hourPart, dayPart, monthPart, weekdayPart] = parts as [
    string,
    string,
    string,
    string,
    string,
  ];

  const minutes = parseField(minutePart, 0, 59);
  const hours = parseField(hourPart, 0, 23);
  const daysOfMonth = parseField(dayPart, 1, 31);
  const months = parseField(monthPart, 1, 12);
  const weekdays = parseField(weekdayPart, 0, 6, (value) => (value === 7 ? 0 : value));

  if (!minutes) return { ok: false, problem: '「分」字段写法不受支持或超出 0-59' };
  if (!hours) return { ok: false, problem: '「时」字段写法不受支持或超出 0-23' };
  if (!daysOfMonth) return { ok: false, problem: '「日」字段写法不受支持或超出 1-31' };
  if (!months) return { ok: false, problem: '「月」字段写法不受支持或超出 1-12' };
  if (!weekdays) return { ok: false, problem: '「星期」字段写法不受支持或超出 0-7' };

  const everyDay = daysOfMonth.size === 31;
  const everyMonth = months.size === 12;
  const everyWeekday = weekdays.size === 7;

  const minuteOffsets: number[] = [];
  if (everyDay && everyMonth) {
    for (const hour of [...hours].sort((a, b) => a - b)) {
      for (const minute of [...minutes].sort((a, b) => a - b)) {
        minuteOffsets.push(hour * 60 + minute);
      }
    }
  }

  let pattern: CronParseResult['pattern'] = 'unknown';
  if (everyDay && everyMonth && everyWeekday) {
    const spanHours = Math.max(...hours) - Math.min(...hours) + 1;
    pattern = hours.size > 1 && spanHours <= 6 ? 'interval' : 'daily';
  } else if (everyDay && everyMonth && isWeekdays(weekdays)) {
    pattern = 'weekdays';
  } else if (everyDay && everyMonth) {
    pattern = 'weekly';
  }

  return {
    ok: true,
    minutes: minutePart,
    hours: hourPart,
    pattern,
    minuteOffsets,
    days: [...weekdays].sort((a, b) => a - b),
  };
}

function isWeekdays(values: Set<number>): boolean {
  return (
    values.size === 5 &&
    [1, 2, 3, 4, 5].every((day) => values.has(day)) &&
    !values.has(0) &&
    !values.has(6)
  );
}

// ------------------------------------------------------------------ 时区

/**
 * 某一时刻在指定 IANA 时区的 UTC 偏移（毫秒）；时区名非法时返回 `null`。
 *
 * 偏移必须是**整分钟**。`Intl` 在 `hour: 2-digit` 下可能给出 `24`（表示当天 24 点），
 * 直接塞进 `Date.UTC` 会整体多出一天，所以这里显式归一化并把非整分钟视为解析失败。
 */
function zoneOffsetMs(instant: number, timeZone: string): number | null {
  try {
    const formatter = new Intl.DateTimeFormat('en-US', {
      timeZone,
      hourCycle: 'h23',
      year: 'numeric',
      month: '2-digit',
      day: '2-digit',
      hour: '2-digit',
      minute: '2-digit',
      second: '2-digit',
    });
    const fields: Record<string, number> = {};
    for (const part of formatter.formatToParts(new Date(instant))) {
      if (part.type === 'literal') continue;
      fields[part.type] = Number(part.value);
    }
    const { year, month, day, hour, minute, second } = fields;
    if (
      year === undefined ||
      month === undefined ||
      day === undefined ||
      hour === undefined ||
      minute === undefined ||
      second === undefined
    ) {
      return null;
    }
    // 24:00 归一成次日 00:00，语义完全等价
    const asUtc = Date.UTC(year, month - 1, day, hour === 24 ? 0 : hour, minute, second);
    const offset = asUtc - Math.floor(instant / 1000) * 1000;
    if (offset % 60_000 !== 0) return null;
    if (Math.abs(offset) > 14 * 60 * 60_000) return null;
    return offset;
  } catch {
    return null;
  }
}

function isValidTimeZone(timeZone: string): boolean {
  return zoneOffsetMs(Date.now(), timeZone) !== null;
}

/**
 * 把「该时区当地 00:00 起的第 N 分钟」换算成真实时刻。
 *
 * `dayStart` 是 `zonedDayStart` 的结果（已经是 UTC 真实时刻），所以直接加偏移即可，
 * 不能再套一次时区偏移 —— 那会整体多减一次 offset。
 * 唯一需要修正的是夏令时跳变落在当天的情况：若算出的时刻墙上时间不等于目标分钟数，
 * 就用「目标墙钟 − 实际偏移」重新落一次。
 */
function localMinuteToInstant(
  dayStart: number,
  offsetMinutes: number,
  timeZone: string,
): Date | null {
  const naive = dayStart + offsetMinutes * 60_000;
  const wall = zonedWallClock(naive, timeZone);
  if (!wall) return null;
  const actualMinutes = wall.getUTCHours() * 60 + wall.getUTCMinutes();
  if (actualMinutes === offsetMinutes) return new Date(naive);
  const offset = zoneOffsetMs(naive, timeZone);
  if (offset === null) return null;
  const corrected = naive - offset;
  const correctedWall = zonedWallClock(corrected, timeZone);
  if (!correctedWall) return null;
  if (correctedWall.getUTCHours() * 60 + correctedWall.getUTCMinutes() !== offsetMinutes) {
    // 落在夏令时跳变的不存在时间段里
    return null;
  }
  return new Date(corrected);
}

/**
 * 某个真实时刻在指定时区的「墙上时间」，用 `Date.UTC` 编码以便直接读 `getUTC*`。
 * 时区名非法时返回 `null`。
 */
function zonedWallClock(instant: number, timeZone: string): Date | null {
  const offset = zoneOffsetMs(instant, timeZone);
  if (offset === null) return null;
  return new Date(instant + offset);
}

/** 该时区的星期几（0=周日）。按当地墙上时间取，不能用 UTC 的 `getUTCDay`。 */
function zonedWeekday(instant: number, timeZone: string): number | null {
  const wall = zonedWallClock(instant, timeZone);
  return wall ? wall.getUTCDay() : null;
}

/**
 * 该时区「包含 `now` 的那一天 00:00」对应的 UTC 毫秒时间戳。
 *
 * `now + offset` 得到的是**墙上时间**，它的年月日就是当地的年月日；
 * 把这一天的年月日再按 UTC 编码，减去偏移，就回到真实时刻。
 */
function zonedDayStart(now: number, timeZone: string): number | null {
  const wall = zonedWallClock(now, timeZone);
  if (!wall) return null;
  const midnightAsUtc = Date.UTC(
    wall.getUTCFullYear(),
    wall.getUTCMonth(),
    wall.getUTCDate(),
  );
  // 用「当地 00:00 附近」的偏移来换算，跨夏令时那天才不会偏一小时
  const offset = zoneOffsetMs(midnightAsUtc, timeZone);
  if (offset === null) return null;
  return midnightAsUtc - offset;
}

interface NextRunPreview {
  /** 预览到的时刻；表达式无法推算时为 null */
  instant: Date | null;
  /** 预览不到时的原因 */
  reason: string | null;
}

/** 按解析结果推算下一次执行时间（最多向后看 14 天）。 */
function previewNextRun(
  parsed: CronParseResult,
  timeZone: string,
  from: number = Date.now(),
): NextRunPreview {
  if (!parsed.ok) return { instant: null, reason: parsed.problem ?? 'Cron 表达式无效' };
  if (parsed.pattern === 'unknown' || !parsed.minuteOffsets) {
    return {
      instant: null,
      reason: '这个组合（含「日 / 月」限制）前端不做推算，保存后以上方「调度器」显示的时间为准',
    };
  }
  const base = zonedDayStart(from, timeZone);
  if (base === null) return { instant: null, reason: '时区无法识别，请使用 IANA 名称' };

  // 「每周某几天」与「工作日」都要按星期过滤；每天 / 固定间隔不需要。
  const weekdays =
    parsed.pattern === 'weekly' || parsed.pattern === 'weekdays'
      ? (parsed.days ?? [])
      : null;
  const offsets = [...parsed.minuteOffsets].sort((a, b) => a - b);

  for (let dayIndex = 0; dayIndex < 14; dayIndex += 1) {
    // 按「自然日」推进：每一天都重新求当地 00:00，夏令时切换日也不会累积误差。
    const probe = zonedWallClock(base, timeZone);
    if (!probe) break;
    const dayAnchor = Date.UTC(
      probe.getUTCFullYear(),
      probe.getUTCMonth(),
      probe.getUTCDate() + dayIndex,
    );
    const dayStartRaw = zonedDayStart(dayAnchor, timeZone);
    if (dayStartRaw === null) continue;
    if (weekdays) {
      // 用当地「中午」判断星期，避开 00:00 附近的边界误差
      const midday = zonedWeekday(dayStartRaw + 12 * 60 * 60_000, timeZone);
      if (midday === null || !weekdays.includes(midday)) continue;
    }
    for (const offsetMinutes of offsets) {
      const instant = localMinuteToInstant(dayStartRaw, offsetMinutes, timeZone);
      if (!instant) continue;
      if (instant.getTime() > from) return { instant, reason: null };
    }
  }
  return { instant: null, reason: '未来 14 天内没有匹配的时间' };
}

// ------------------------------------------------------------------ 表单

interface ScheduleDraft {
  enabled: boolean;
  cron: string;
  maxConcurrency: string;
  delayMin: string;
  delayMax: string;
  timezone: string;
  /** 后端还没有这个字段时保持 `null`，界面上说明「后端未提供」 */
  maxRetries: string | null;
}

function toDraft(settings: Settings): ScheduleDraft {
  const schedule = settings.schedule as ScheduleConfigWithRetries;
  return {
    enabled: schedule.enabled,
    cron: schedule.cron,
    maxConcurrency: String(schedule.max_concurrency),
    delayMin: String(settings.network.delay_min_secs),
    delayMax: String(settings.network.delay_max_secs),
    timezone: settings.timezone,
    maxRetries: typeof schedule.max_retries === 'number' ? String(schedule.max_retries) : null,
  };
}

/** 深拷贝一份 Settings（后端整份覆盖，改之前必须复制）。 */
function cloneSettings(source: Settings): Settings {
  const tasks: Record<string, Record<string, unknown>> = {};
  for (const [id, value] of Object.entries(source.tasks)) {
    tasks[id] = { ...(value as unknown as Record<string, unknown>) };
  }
  return {
    ...source,
    web: { ...source.web },
    schedule: { ...source.schedule },
    network: { ...source.network },
    notify: { ...source.notify },
    tasks: tasks as unknown as Settings['tasks'],
  };
}

interface ValidationIssue {
  field: keyof ScheduleDraft;
  message: string;
}

function toInteger(raw: string): number | null {
  const trimmed = raw.trim();
  if (!/^\d+$/.test(trimmed)) return null;
  return Number(trimmed);
}

function validateDraft(draft: ScheduleDraft): ValidationIssue[] {
  const issues: ValidationIssue[] = [];
  const cron = parseCron(draft.cron);
  if (!cron.ok) {
    issues.push({ field: 'cron', message: cron.problem ?? 'Cron 表达式无效' });
  }
  const concurrency = toInteger(draft.maxConcurrency);
  if (concurrency === null || concurrency < MIN_CONCURRENCY || concurrency > MAX_CONCURRENCY) {
    issues.push({
      field: 'maxConcurrency',
      message: `并发账号数必须在 ${MIN_CONCURRENCY}–${MAX_CONCURRENCY} 之间`,
    });
  }
  const delayMin = toInteger(draft.delayMin);
  if (delayMin === null || delayMin > MAX_DELAY_SECS) {
    issues.push({ field: 'delayMin', message: `最小间隔必须是 0–${MAX_DELAY_SECS} 的整数` });
  }
  const delayMax = toInteger(draft.delayMax);
  if (delayMax === null || delayMax > MAX_DELAY_SECS) {
    issues.push({ field: 'delayMax', message: `最大间隔必须是 0–${MAX_DELAY_SECS} 的整数` });
  }
  if (delayMin !== null && delayMax !== null && delayMin > delayMax) {
    issues.push({ field: 'delayMax', message: '最大间隔不能小于最小间隔' });
  }
  if (!isValidTimeZone(draft.timezone.trim())) {
    issues.push({ field: 'timezone', message: '无法识别该时区，请用 IANA 名称，如 Asia/Shanghai' });
  }
  if (draft.maxRetries !== null) {
    const retries = toInteger(draft.maxRetries);
    if (retries === null || retries > MAX_RETRIES) {
      issues.push({ field: 'maxRetries', message: `重试次数必须是 0–${MAX_RETRIES} 的整数` });
    }
  }
  return issues;
}

function applyDraft(base: Settings, draft: ScheduleDraft): Settings {
  const next = cloneSettings(base);
  const schedule = next.schedule as ScheduleConfigWithRetries;
  schedule.enabled = draft.enabled;
  schedule.cron = draft.cron.trim();
  schedule.max_concurrency = toInteger(draft.maxConcurrency) ?? schedule.max_concurrency;
  if (draft.maxRetries !== null) {
    schedule.max_retries = toInteger(draft.maxRetries) ?? 0;
  }
  next.network.delay_min_secs = toInteger(draft.delayMin) ?? next.network.delay_min_secs;
  next.network.delay_max_secs = toInteger(draft.delayMax) ?? next.network.delay_max_secs;
  next.timezone = draft.timezone.trim();
  return next;
}

const STATUS_META: Record<'running' | 'paused' | 'unknown', {
  label: string;
  variant: BadgeProps['variant'];
}> = {
  running: { label: '调度运行中', variant: 'success' },
  paused: { label: '调度已暂停', variant: 'secondary' },
  unknown: { label: '状态未知', variant: 'outline' },
};

// ------------------------------------------------------------------ 页面

export default function SchedulePage() {
  const queryClient = useQueryClient();
  const { toast } = useToast();
  const [draftOverride, setDraftOverride] = useState<ScheduleDraft | null>(null);
  const [saving, setSaving] = useState(false);
  const [confirmPause, setConfirmPause] = useState(false);
  const [touched, setTouched] = useState<Partial<Record<keyof ScheduleDraft, boolean>>>({});

  const settingsQuery = useQuery({
    queryKey: ['settings'] as const,
    queryFn: () => settingsApi.get(),
  });

  const statusQuery = useQuery({
    queryKey: ['tasks', 'status'] as const,
    queryFn: () => tasksApi.status(),
  });

  const logsQuery = useQuery({
    queryKey: ['logs', 'recent', 200] as const,
    queryFn: () => logsApi.recent(200),
  });

  const settings = settingsQuery.data;
  const draft = draftOverride ?? (settings ? toDraft(settings) : null);
  const savedDraft = useMemo(() => (settings ? toDraft(settings) : null), [settings]);

  const issues = useMemo(() => (draft ? validateDraft(draft) : []), [draft]);
  const issueOf = useCallback(
    (field: keyof ScheduleDraft) => issues.find((issue) => issue.field === field)?.message ?? null,
    [issues],
  );

  const dirty = useMemo(() => {
    if (!draft || !savedDraft) return false;
    return (
      draft.enabled !== savedDraft.enabled ||
      draft.cron.trim() !== savedDraft.cron.trim() ||
      draft.maxConcurrency !== savedDraft.maxConcurrency ||
      draft.delayMin !== savedDraft.delayMin ||
      draft.delayMax !== savedDraft.delayMax ||
      draft.timezone.trim() !== savedDraft.timezone.trim() ||
      draft.maxRetries !== savedDraft.maxRetries
    );
  }, [draft, savedDraft]);

  const update = useCallback(<K extends keyof ScheduleDraft>(key: K, value: ScheduleDraft[K]) => {
    setDraftOverride((previous) => {
      const base = previous ?? savedDraft;
      if (!base) return previous;
      return { ...base, [key]: value };
    });
    setTouched((previous) => ({ ...previous, [key]: true }));
  }, [savedDraft]);

  const cron = useMemo(() => (draft ? parseCron(draft.cron) : null), [draft]);
  const timezone = draft?.timezone.trim() ?? '';
  const timezoneValid = timezone !== '' && isValidTimeZone(timezone);

  const nextRun = useMemo(() => {
    if (!cron || !dirty || !timezoneValid) return null;
    if (!draft?.enabled) return null;
    return previewNextRun(cron, timezone);
  }, [cron, dirty, draft?.enabled, timezoneValid, timezone]);

  const persist = useCallback(
    async (next: Settings, message: string) => {
      setSaving(true);
      try {
        const saved = await settingsApi.save(next);
        queryClient.setQueryData(['settings'], saved.settings);
        setDraftOverride(null);
        setTouched({});
        void queryClient.invalidateQueries({ queryKey: ['tasks', 'status'] });
        toast.success(message);
      } catch (error) {
        toast.error(error);
      } finally {
        setSaving(false);
      }
    },
    [queryClient, toast],
  );

  const handleSave = useCallback(async () => {
    if (!settings || !draft || saving) return;
    const found = validateDraft(draft);
    if (found.length > 0) {
      setTouched((previous) => {
        const next = { ...previous };
        for (const issue of found) next[issue.field] = true;
        return next;
      });
      toast.error(found[0]?.message ?? '请先修正表单里的问题');
      return;
    }
    await persist(applyDraft(settings, draft), '调度配置已保存并热生效');
  }, [draft, persist, saving, settings, toast]);

  /** 暂停 / 恢复：即时生效，只切 `schedule.enabled`。 */
  const toggleScheduler = useCallback(
    async (enabled: boolean) => {
      if (!settings || saving) return;
      // 先把还没保存的草稿一并落盘，避免切开关时把用户的改动冲掉
      const base = draftOverride ?? toDraft(settings);
      if (validateDraft(base).length > 0) {
        toast.error('表单里还有未修正的问题，请先改好再切换调度');
        return;
      }
      const next = applyDraft(settings, { ...base, enabled });
      setConfirmPause(false);
      await persist(next, enabled ? '调度已恢复' : '调度已暂停');
    },
    [draftOverride, persist, saving, settings, toast],
  );

  const resetDraft = useCallback(() => {
    setDraftOverride(null);
    setTouched({});
  }, []);

  const applyPreset = useCallback(
    (preset: { cron: string }) => {
      update('cron', preset.cron);
    },
    [update],
  );

  const scheduler = statusQuery.data?.scheduler;
  const runningAccounts = scheduler?.running_accounts.length ?? 0;
  const schedulerState: 'running' | 'paused' | 'unknown' = statusQuery.isPending
    ? 'unknown'
    : scheduler?.enabled
      ? 'running'
      : 'paused';

  const lastRun = useMemo(() => {
    const runs = (logsQuery.data ?? []).filter((entry) => entry.task_type === 'run');
    return runs[0] ?? null;
  }, [logsQuery.data]);

  const loading = settingsQuery.isPending && !settings;
  const loadError = settingsQuery.isError ? errorMessage(settingsQuery.error) : null;

  if (loadError) {
    return (
      <div className="flex flex-col gap-5">
        <PageHeader title="任务调度" icon={Waypoints} />
        <div
          role="alert"
          className="flex flex-wrap items-center justify-between gap-3 rounded-lg border border-destructive/30 bg-destructive/5 px-4 py-3 text-[0.8125rem]"
        >
          <span className="inline-flex items-center gap-2">
            <Info className="size-4 shrink-0 text-destructive" aria-hidden />
            读取配置失败：{loadError}
          </span>
          <Button size="sm" variant="outline" onClick={() => void settingsQuery.refetch()}>
            <RefreshCw className="size-4" aria-hidden />
            重试
          </Button>
        </div>
      </div>
    );
  }

  return (
    <div className="flex flex-col gap-5">
      <PageHeader
        title="任务调度"
        icon={Waypoints}
        badge={
          <Badge variant={STATUS_META[schedulerState].variant}>
            {STATUS_META[schedulerState].label}
          </Badge>
        }
        actions={
          <>
            <Button variant="outline" onClick={resetDraft} disabled={!dirty || saving}>
              撤销改动
            </Button>
            {draft?.enabled ? (
              <Button
                variant="outline"
                onClick={() => setConfirmPause(true)}
                disabled={saving || loading || schedulerState !== 'running'}
                title={schedulerState !== 'running' ? '调度当前未运行' : '暂停后不再自动执行'}
              >
                <PauseCircle className="size-4" aria-hidden />
                暂停调度
              </Button>
            ) : (
              <Button
                onClick={() => void toggleScheduler(true)}
                disabled={saving || loading}
                loading={saving}
              >
                <PlayCircle className="size-4" aria-hidden />
                恢复调度
              </Button>
            )}
            <Button onClick={() => void handleSave()} disabled={!dirty || saving} loading={saving}>
              {saving ? null : <Save className="size-4" aria-hidden />}
              保存
            </Button>
          </>
        }
      />

      {loading || !draft ? (
        <LoadingSkeleton />
      ) : (
        <>
          <StatGrid columns={4}>
            <StatCard
              label="调度状态"
              value={draft.enabled ? '运行中' : '已暂停'}
              icon={Waypoints}
              tone={draft.enabled ? 'success' : 'neutral'}
              hint={
                dirty
                  ? '有未保存的改动'
                  : schedulerState === 'unknown'
                    ? '正在读取调度器状态'
                    : '设置保存后立即热生效'
              }
            />
            <StatCard
              label="下一次执行"
              value={
                schedulerState !== 'running'
                  ? '—'
                  : scheduler?.next_run
                    ? formatRelative(scheduler.next_run)
                    : '待计算'
              }
              icon={CalendarClock}
              tone={schedulerState === 'running' ? 'brand' : 'neutral'}
              hint={
                scheduler?.next_run
                  ? formatDateTime(scheduler.next_run)
                  : schedulerState === 'running'
                    ? '调度器尚未给出时间'
                    : '调度暂停时不执行'
              }
            />
            <StatCard
              label="正在运行账号"
              value={runningAccounts}
              unit="个"
              icon={PlayCircle}
              tone={runningAccounts > 0 ? 'info' : 'neutral'}
              hint={runningAccounts > 0 ? '任务执行中' : '当前空闲'}
            />
            <StatCard
              label="最近一次运行"
              value={lastRun ? formatRelative(lastRun.created_at) : '暂无记录'}
              icon={Clock3}
              hint={lastRun ? formatDateTime(lastRun.created_at) : '还没有运行过'}
            />
          </StatGrid>

          <div className="grid gap-5 xl:grid-cols-[minmax(0,1.5fr)_minmax(0,1fr)]">
            <Card>
              <CardHeader className="pb-3">
                <CardTitle className="text-[0.9375rem]">执行计划</CardTitle>
                <p className="text-[0.78125rem] text-muted-foreground">
                  Cron 用 5 段写法：<code className="font-mono">分 时 日 月 星期</code>，按下面的时区解释。
                </p>
              </CardHeader>
              <CardContent className="space-y-4">
                {/* 自定义时间 */}
                <FieldRow
                  label="Cron 表达式"
                  htmlFor="schedule-cron"
                  hint="保存时由后端再次校验"
                  error={touched.cron ? issueOf('cron') : null}
                >
                  <div className="flex flex-wrap items-center gap-2">
                    <Input
                      id="schedule-cron"
                      value={draft.cron}
                      onChange={(event) => update('cron', event.target.value)}
                      onBlur={() => setTouched((previous) => ({ ...previous, cron: true }))}
                      spellCheck={false}
                      aria-invalid={Boolean(touched.cron && issueOf('cron'))}
                      className={cn(
                        'h-9 max-w-[16rem] font-mono text-[0.8125rem]',
                        touched.cron && issueOf('cron') && 'border-destructive',
                      )}
                    />
                    <CronSummary parsed={cron} />
                  </div>
                  <div className="mt-2 flex flex-wrap items-center gap-1.5">
                    {CRON_PRESETS.map((preset) => (
                      <button
                        key={preset.cron}
                        type="button"
                        onClick={() => applyPreset(preset)}
                        className={cn(
                          'inline-flex h-7 items-center rounded-md border px-2 text-[0.71875rem] transition-colors duration-150',
                          draft.cron.trim() === preset.cron
                            ? 'border-brand/40 bg-brand-muted text-brand'
                            : 'border-border bg-card text-muted-foreground hover:border-border-hover hover:text-foreground',
                        )}
                        title={`${preset.cron}${preset.hint ? ` · ${preset.hint}` : ''}`}
                      >
                        {preset.label}
                      </button>
                    ))}
                  </div>
                </FieldRow>

                <Separator />

                {/* 时区 */}
                <FieldRow
                  label="时区"
                  htmlFor="schedule-timezone"
                  hint="IANA 名称，Cron 按此时区解释"
                  error={touched.timezone ? issueOf('timezone') : null}
                >
                  <div className="flex flex-wrap items-center gap-2">
                    <Input
                      id="schedule-timezone"
                      value={draft.timezone}
                      list="schedule-timezone-options"
                      onChange={(event) => update('timezone', event.target.value)}
                      onBlur={() => setTouched((previous) => ({ ...previous, timezone: true }))}
                      spellCheck={false}
                      aria-invalid={Boolean(touched.timezone && issueOf('timezone'))}
                      className={cn(
                        'h-9 max-w-[16rem]',
                        touched.timezone && issueOf('timezone') && 'border-destructive',
                      )}
                    />
                    <datalist id="schedule-timezone-options">
                      {TIMEZONES.map((zone) => (
                        <option key={zone} value={zone} />
                      ))}
                    </datalist>
                    <span className="inline-flex items-center gap-1 text-[0.71875rem] text-muted-foreground">
                      <Globe className="size-3.5" aria-hidden />
                      {timezoneValid ? describeZoneOffset(timezone) : '无法识别'}
                    </span>
                  </div>
                </FieldRow>

                <Separator />

                {/* 并发与间隔 */}
                <div className="grid grid-cols-1 gap-4 sm:grid-cols-2">
                  <FieldRow
                    label="并发账号数"
                    htmlFor="schedule-concurrency"
                    hint={`${MIN_CONCURRENCY}–${MAX_CONCURRENCY}，同一时刻最多跑几个账号`}
                    error={touched.maxConcurrency ? issueOf('maxConcurrency') : null}
                  >
                    <Input
                      id="schedule-concurrency"
                      type="number"
                      inputMode="numeric"
                      min={MIN_CONCURRENCY}
                      max={MAX_CONCURRENCY}
                      step={1}
                      value={draft.maxConcurrency}
                      onChange={(event) => update('maxConcurrency', event.target.value)}
                      onBlur={() =>
                        setTouched((previous) => ({ ...previous, maxConcurrency: true }))
                      }
                      className={cn(
                        'h-9 w-24 font-mono',
                        touched.maxConcurrency && issueOf('maxConcurrency') && 'border-destructive',
                      )}
                    />
                  </FieldRow>

                  <FieldRow
                    label="失败重试次数"
                    htmlFor="schedule-retries"
                    hint={
                      draft.maxRetries === null
                        ? '后端版本尚未提供该字段，当前按 0（不重试）处理'
                        : `0–${MAX_RETRIES}，0 表示不重试；只对偶发失败生效`
                    }
                    error={touched.maxRetries ? issueOf('maxRetries') : null}
                  >
                    <Input
                      id="schedule-retries"
                      type="number"
                      inputMode="numeric"
                      min={0}
                      max={MAX_RETRIES}
                      step={1}
                      value={draft.maxRetries ?? '0'}
                      disabled={draft.maxRetries === null}
                      onChange={(event) => update('maxRetries', event.target.value)}
                      onBlur={() => setTouched((previous) => ({ ...previous, maxRetries: true }))}
                      aria-invalid={Boolean(touched.maxRetries && issueOf('maxRetries'))}
                      className={cn(
                        'h-9 w-24 font-mono',
                        touched.maxRetries && issueOf('maxRetries') && 'border-destructive',
                      )}
                    />
                  </FieldRow>

                  <FieldRow
                    label="最小间隔"
                    htmlFor="schedule-delay-min"
                    hint="秒，任务之间的随机延迟下限"
                    error={touched.delayMin ? issueOf('delayMin') : null}
                  >
                    <Input
                      id="schedule-delay-min"
                      type="number"
                      inputMode="numeric"
                      min={0}
                      max={MAX_DELAY_SECS}
                      step={1}
                      value={draft.delayMin}
                      onChange={(event) => update('delayMin', event.target.value)}
                      onBlur={() => setTouched((previous) => ({ ...previous, delayMin: true }))}
                      className={cn(
                        'h-9 w-24 font-mono',
                        touched.delayMin && issueOf('delayMin') && 'border-destructive',
                      )}
                    />
                  </FieldRow>

                  <FieldRow
                    label="最大间隔"
                    htmlFor="schedule-delay-max"
                    hint="秒，必须不小于最小间隔"
                    error={touched.delayMax ? issueOf('delayMax') : null}
                  >
                    <Input
                      id="schedule-delay-max"
                      type="number"
                      inputMode="numeric"
                      min={0}
                      max={MAX_DELAY_SECS}
                      step={1}
                      value={draft.delayMax}
                      onChange={(event) => update('delayMax', event.target.value)}
                      onBlur={() => setTouched((previous) => ({ ...previous, delayMax: true }))}
                      className={cn(
                        'h-9 w-24 font-mono',
                        touched.delayMax && issueOf('delayMax') && 'border-destructive',
                      )}
                    />
                  </FieldRow>
                </div>

                <Separator />

                <div className="flex items-center justify-between gap-3">
                  <div className="min-w-0">
                    <Label htmlFor="schedule-enabled" className="text-[0.8125rem] text-foreground">
                      启用定时调度
                    </Label>
                    <p className="mt-0.5 text-[0.71875rem] text-muted-foreground">
                      关闭后只能在「每日任务」页手动运行；保存后立即生效。
                    </p>
                  </div>
                  <Switch
                    id="schedule-enabled"
                    checked={draft.enabled}
                    disabled={saving}
                    onCheckedChange={(next) => update('enabled', next)}
                  />
                </div>

                <div className="flex flex-wrap items-center gap-3 border-t border-border pt-3">
                  <Button onClick={() => void handleSave()} disabled={!dirty || saving} loading={saving}>
                    保存调度配置
                  </Button>
                  <Button variant="ghost" onClick={resetDraft} disabled={!dirty || saving}>
                    <RotateCcw className="size-4" aria-hidden />
                    撤销
                  </Button>
                  <span className="text-[0.75rem] text-muted-foreground">
                    {dirty ? '有未保存的改动' : '与 config.toml 一致'}
                  </span>
                </div>
              </CardContent>
            </Card>

            <div className="flex flex-col gap-5">
              <Card>
                <CardHeader className="pb-3">
                  <CardTitle className="text-[0.9375rem]">下一次执行预览</CardTitle>
                  <p className="text-[0.78125rem] text-muted-foreground">
                    保存前按表单里的 Cron 与时区推算；保存后以调度器回报的时间为准。
                  </p>
                </CardHeader>
                <CardContent className="space-y-3 text-[0.8125rem]">
                  <PreviewLine
                    label="调度器已注册"
                    value={
                      schedulerState !== 'running'
                        ? '调度未运行'
                        : scheduler?.next_run
                          ? formatDateTime(scheduler.next_run)
                          : '尚未给出'
                    }
                    extra={
                      schedulerState === 'running' && scheduler?.next_run
                        ? formatRelative(scheduler.next_run)
                        : null
                    }
                    muted={!scheduler?.next_run}
                  />
                  {dirty ? (
                    <PreviewLine
                      label="改动后（预览）"
                      value={
                        !draft.enabled
                          ? '调度已关闭，不会自动执行'
                          : nextRun?.instant
                            ? formatDateTime(nextRun.instant.toISOString())
                            : '无法推算'
                      }
                      extra={
                        nextRun?.instant ? formatRelative(nextRun.instant.toISOString()) : null
                      }
                      muted={!nextRun?.instant}
                    />
                  ) : null}
                  {dirty && draft.enabled && nextRun?.reason ? (
                    <p className="flex gap-2 rounded-md border border-border bg-secondary/60 px-2.5 py-2 text-[0.71875rem] leading-5 text-muted-foreground">
                      <Info className="mt-0.5 size-3.5 shrink-0" aria-hidden />
                      {nextRun.reason}
                    </p>
                  ) : null}
                  <div className="grid grid-cols-2 gap-2 border-t border-border pt-3 text-[0.75rem]">
                    <Cell label="并发账号数" value={`${draft.maxConcurrency} 个`} />
                    <Cell
                      label="任务间隔"
                      value={`${draft.delayMin}–${draft.delayMax} 秒`}
                    />
                    <Cell
                      label="失败重试"
                      value={draft.maxRetries === null ? '0 次（后端未提供）' : `${draft.maxRetries} 次`}
                    />
                    <Cell label="时区" value={timezone || '—'} />
                  </div>
                </CardContent>
              </Card>

              <Card>
                <CardHeader className="pb-3">
                  <CardTitle className="text-[0.9375rem]">说明</CardTitle>
                </CardHeader>
                <CardContent className="space-y-2.5 text-[0.78125rem] leading-relaxed text-muted-foreground">
                  <p className="flex gap-2">
                    <AlarmClock className="mt-0.5 size-3.5 shrink-0" aria-hidden />
                    Cron 5 段依次是<code className="font-mono">分 时 日 月 星期</code>，
                    星期 0 与 7 都表示周日。
                  </p>
                  <p className="flex gap-2">
                    <Timer className="mt-0.5 size-3.5 shrink-0" aria-hidden />
                    任务之间的随机延迟用于避免固定的请求节奏，取值落在最小 / 最大间隔之间。
                  </p>
                  <p className="flex gap-2">
                    <Waypoints className="mt-0.5 size-3.5 shrink-0" aria-hidden />
                    保存会整份写入 <code className="font-mono">config.toml</code> 并热重载调度器，
                    不需要重启进程；推送凭据以占位符原样保留，不会被改动。
                  </p>
                </CardContent>
              </Card>
            </div>
          </div>
        </>
      )}

      <Dialog open={confirmPause} onOpenChange={setConfirmPause}>
        <DialogContent className="max-w-md">
          <DialogHeader>
            <DialogTitle>暂停定时调度？</DialogTitle>
            <DialogDescription>
              暂停后不会再按 Cron 自动执行，正在运行的任务不受影响。
              之后仍可在「每日任务」页手动运行，或随时在这里恢复。
            </DialogDescription>
          </DialogHeader>
          <DialogFooter>
            <Button variant="outline" onClick={() => setConfirmPause(false)}>
              取消
            </Button>
            <Button variant="destructive" onClick={() => void toggleScheduler(false)} loading={saving}>
              暂停调度
            </Button>
          </DialogFooter>
        </DialogContent>
      </Dialog>
    </div>
  );
}

// ------------------------------------------------------------------ 小组件

function FieldRow({
  label,
  htmlFor,
  hint,
  error,
  children,
}: {
  label: string;
  htmlFor: string;
  hint?: string;
  error?: string | null;
  children: React.ReactNode;
}) {
  return (
    <div className="min-w-0">
      <Label htmlFor={htmlFor} className="text-[0.8125rem] font-medium text-foreground">
        {label}
      </Label>
      <div className="mt-1.5">{children}</div>
      {error ? (
        <p role="alert" className="mt-1 text-[0.71875rem] text-destructive">
          {error}
        </p>
      ) : hint ? (
        <p className="mt-1 text-[0.71875rem] text-muted-foreground">{hint}</p>
      ) : null}
    </div>
  );
}

/** Cron 的自然语言摘要；解析不了就只提示「以保存后为准」。 */
function CronSummary({ parsed }: { parsed: CronParseResult | null }) {
  if (!parsed) return null;
  if (!parsed.ok) {
    return (
      <span className="inline-flex items-center gap-1 text-[0.71875rem] text-destructive">
        <Info className="size-3.5" aria-hidden />
        {parsed.problem}
      </span>
    );
  }
  const text = describeCron(parsed);
  return (
    <span className="inline-flex items-center gap-1 text-[0.71875rem] text-muted-foreground">
      <Clock3 className="size-3.5" aria-hidden />
      {text}
    </span>
  );
}

/** 把「分 时」直读成 `09:00`；多值或步进时给一个范围描述。 */
function describeCron(parsed: CronParseResult): string {
  const minute = parsed.minutes ?? '*';
  const hour = parsed.hours ?? '*';
  const time =
    /^\d+$/.test(hour) && /^\d+$/.test(minute)
      ? `${hour.padStart(2, '0')}:${minute.padStart(2, '0')}`
      : `${hour} 时 ${minute} 分`;
  switch (parsed.pattern) {
    case 'daily':
      return `每天 ${time}`;
    case 'weekdays':
      return `每周一至周五 ${time}`;
    case 'weekly': {
      const days = (parsed.days ?? []).map((day) => CRON_WEEKDAYS[day] ?? `星期${day}`);
      return `${days.join('、')} ${time}`;
    }
    case 'interval':
      return `每天 ${time} 各执行一次`;
    default:
      return '按表达式执行';
  }
}

function describeZoneOffset(timeZone: string): string {
  const offset = zoneOffsetMs(Date.now(), timeZone);
  if (offset === null) return '无法识别';
  const totalMinutes = Math.round(offset / 60_000);
  const sign = totalMinutes >= 0 ? '+' : '-';
  const abs = Math.abs(totalMinutes);
  const hours = Math.floor(abs / 60);
  const minutes = abs % 60;
  return `UTC${sign}${String(hours).padStart(2, '0')}:${String(minutes).padStart(2, '0')}`;
}

function PreviewLine({
  label,
  value,
  extra,
  muted,
}: {
  label: string;
  value: string;
  extra?: string | null;
  muted?: boolean;
}) {
  return (
    <div className="flex items-baseline justify-between gap-3">
      <span className="shrink-0 text-[0.78125rem] text-muted-foreground">{label}</span>
      <span className="min-w-0 text-right">
        <span
          className={cn(
            'block font-mono text-[0.78125rem] tabular',
            muted ? 'text-subtle-foreground' : 'text-foreground',
          )}
        >
          {value}
        </span>
        {extra ? (
          <span className="block text-[0.6875rem] text-muted-foreground">{extra}</span>
        ) : null}
      </span>
    </div>
  );
}

function Cell({ label, value }: { label: string; value: string }) {
  return (
    <div className="min-w-0">
      <p className="text-[0.6875rem] text-muted-foreground">{label}</p>
      <p className="truncate text-[0.78125rem] text-foreground" title={value}>
        {value}
      </p>
    </div>
  );
}

function LoadingSkeleton() {
  return (
    <div className="flex flex-col gap-5">
      <div className="grid grid-cols-1 gap-4 sm:grid-cols-2 lg:grid-cols-4">
        {[0, 1, 2, 3].map((key) => (
          <div key={key} className="rounded-lg border border-border bg-card p-4">
            <Skeleton className="h-3.5 w-20" />
            <Skeleton className="mt-3 h-7 w-24" />
            <Skeleton className="mt-3 h-3 w-28" />
          </div>
        ))}
      </div>
      <div className="grid gap-5 xl:grid-cols-[minmax(0,1.5fr)_minmax(0,1fr)]">
        <Card>
          <CardContent className="space-y-6 p-6">
            {[0, 1, 2, 3].map((key) => (
              <div key={key} className="space-y-2">
                <Skeleton className="h-3.5 w-24" />
                <Skeleton className="h-9 w-56 rounded-lg" />
              </div>
            ))}
          </CardContent>
        </Card>
        <Card>
          <CardContent className="space-y-4 p-6">
            <Skeleton className="h-4 w-32" />
            <Skeleton className="h-9 w-full" />
            <Skeleton className="h-9 w-full" />
            <Skeleton className="h-9 w-full" />
          </CardContent>
        </Card>
      </div>
    </div>
  );
}
