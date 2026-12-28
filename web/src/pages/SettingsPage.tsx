/** 系统设置页：读写 `config.toml`（脱敏凭据以 `__KEEP__` 占位，不回填明文）。 */

import * as React from 'react';
import { useQuery, useQueryClient } from '@tanstack/react-query';
import {
  BellRing,
  Check,
  Cpu,
  Database,
  Download,
  Eye,
  EyeOff,
  Globe2,
  HeartHandshake,
  Info,
  Languages,
  Loader2,
  Monitor,
  Moon,
  Palette,
  RotateCcw,
  Server,
  Settings2,
  ShieldCheck,
  Sliders,
  Sun,
  TriangleAlert,
  Upload,
} from 'lucide-react';
import type { LucideIcon } from 'lucide-react';

import { errorMessage } from '@/api/client';
import { MASK_KEEP, settingsApi, systemApi } from '@/api/endpoints';
import type { NotifyConfig, Settings } from '@/api/types';
import { EmptyState } from '@/components/EmptyState';
import { MedalListEditor } from '@/components/MedalListEditor';
import { PageHeader } from '@/components/PageHeader';
import { Badge } from '@/components/ui/badge';
import { Button } from '@/components/ui/button';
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
import { Tabs, TabsContent, TabsList, TabsTrigger } from '@/components/ui/tabs';
import { useTheme } from '@/hooks/useTheme';
import type { ThemeMode } from '@/hooks/useTheme';
import { useToast } from '@/hooks/useToast';
import { cn } from '@/lib/utils';

// 与后端 mask_notify() 凭据字段一一对应

type NotifyCredentialKey =
  | 'telegram_bot_token'
  | 'wecom_webhook'
  | 'dingtalk_webhook'
  | 'bark_url'
  | 'pushplus_token'
  | 'serverchan_sendkey'
  | 'webhook_url'
  | 'webhook_token'
  | 'milky_token';

interface CredentialField {
  key: NotifyCredentialKey;
  label: string;
  hint: string;
  placeholder: string;
  /** 该渠道名；用来自动勾选/取消 channels */
  channel: string;
}

const CHANNEL_LABELS: Record<string, string> = {
  telegram: 'Telegram',
  wecom: '企业微信',
  dingtalk: '钉钉',
  bark: 'Bark',
  pushplus: 'PushPlus',
  serverchan: 'Server 酱',
  webhook: '通用 Webhook',
  milky: 'Milky',
};

const ALL_CHANNELS = Object.keys(CHANNEL_LABELS);

const CREDENTIAL_FIELDS: readonly CredentialField[] = [
  {
    key: 'telegram_bot_token',
    label: 'Telegram Bot Token',
    hint: '从 @BotFather 获取',
    placeholder: '123456:ABC-DEF…',
    channel: 'telegram',
  },
  {
    key: 'wecom_webhook',
    label: '企业微信 Webhook',
    hint: '群机器人地址',
    placeholder: 'https://qyapi.weixin.qq.com/cgi-bin/webhook/send?key=…',
    channel: 'wecom',
  },
  {
    key: 'dingtalk_webhook',
    label: '钉钉 Webhook',
    hint: '群机器人地址',
    placeholder: 'https://oapi.dingtalk.com/robot/send?access_token=…',
    channel: 'dingtalk',
  },
  {
    key: 'bark_url',
    label: 'Bark 推送地址',
    hint: 'iOS 推送，填完整 device key 地址',
    placeholder: 'https://api.day.app/…',
    channel: 'bark',
  },
  {
    key: 'pushplus_token',
    label: 'PushPlus Token',
    hint: '微信推送',
    placeholder: '32 位 token',
    channel: 'pushplus',
  },
  {
    key: 'serverchan_sendkey',
    label: 'Server 酱 SendKey',
    hint: '微信推送',
    placeholder: 'SCT…',
    channel: 'serverchan',
  },
  {
    key: 'webhook_url',
    label: '通用 Webhook URL',
    hint: '任意 HTTP 端点，POST JSON',
    placeholder: 'https://example.com/hook',
    channel: 'webhook',
  },
  {
    key: 'webhook_token',
    label: 'Webhook Token',
    hint: '可选；填写后请求头带 Authorization: Bearer，供接收端校验',
    placeholder: '留空则不携带认证头',
    channel: 'webhook',
  },
  {
    key: 'milky_token',
    label: 'Milky access_token',
    hint: '可选；需与 Milky 协议端配置的 access_token 一致',
    placeholder: '留空则不携带认证头',
    channel: 'milky',
  },
];

type NotifyPlainKey = 'telegram_chat_id' | 'milky_url' | 'milky_group_id' | 'milky_user_id';

type NotifyFieldRef =
  | { kind: 'credential'; key: NotifyCredentialKey }
  | { kind: 'plain'; key: NotifyPlainKey };

const NOTIFY_PLAIN_FIELDS: Record<
  NotifyPlainKey,
  { label: string; hint: string; placeholder?: string; errorKey?: string }
> = {
  telegram_chat_id: {
    label: 'Chat ID',
    hint: '接收消息的会话 ID，不是秘密',
    placeholder: '如 123456789',
  },
  milky_url: {
    label: '协议端地址',
    hint: '协议端 HTTP 服务地址，例如 http://127.0.0.1:3000',
    placeholder: 'http://127.0.0.1:3000',
    errorKey: 'notify.milky_url',
  },
  milky_group_id: {
    label: '群号',
    hint: '推送到 QQ 群；与好友 QQ 号二选一',
    placeholder: '群号，例如 123456789',
    errorKey: 'notify.milky_target',
  },
  milky_user_id: {
    label: '好友 QQ 号',
    hint: '推送到私聊；与群号二选一',
    placeholder: '好友 QQ 号',
    errorKey: 'notify.milky_target',
  },
};

/** 每个渠道一张卡；字段顺序即展示顺序，Milky 的四项必须连续。 */
const NOTIFY_CHANNEL_GROUPS: readonly {
  channel: string;
  fields: readonly NotifyFieldRef[];
}[] = [
  {
    channel: 'telegram',
    fields: [
      { kind: 'credential', key: 'telegram_bot_token' },
      { kind: 'plain', key: 'telegram_chat_id' },
    ],
  },
  { channel: 'wecom', fields: [{ kind: 'credential', key: 'wecom_webhook' }] },
  { channel: 'dingtalk', fields: [{ kind: 'credential', key: 'dingtalk_webhook' }] },
  { channel: 'bark', fields: [{ kind: 'credential', key: 'bark_url' }] },
  { channel: 'pushplus', fields: [{ kind: 'credential', key: 'pushplus_token' }] },
  { channel: 'serverchan', fields: [{ kind: 'credential', key: 'serverchan_sendkey' }] },
  {
    channel: 'webhook',
    fields: [
      { kind: 'credential', key: 'webhook_url' },
      { kind: 'credential', key: 'webhook_token' },
    ],
  },
  {
    channel: 'milky',
    fields: [
      { kind: 'plain', key: 'milky_url' },
      { kind: 'credential', key: 'milky_token' },
      { kind: 'plain', key: 'milky_group_id' },
      { kind: 'plain', key: 'milky_user_id' },
    ],
  },
];

const CREDENTIAL_FIELD_BY_KEY = new Map(CREDENTIAL_FIELDS.map((field) => [field.key, field]));

// ------------------------------------------------------------------ 工具

function parseChannels(raw: string): string[] {
  return raw
    .split(',')
    .map((item) => item.trim().toLowerCase())
    .filter((item) => item.length > 0);
}

function joinChannels(list: string[]): string {
  return Array.from(new Set(list)).join(',');
}

function isConfigured(value: string): boolean {
  return value === MASK_KEEP;
}

/**
 * 深拷贝 Settings。`structuredClone` 是 Chrome 98+ 才有的 API，
 * 编译目标是 ES2020，这里逐层展开更稳。
 */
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
    mcp: { ...source.mcp },
    tasks: tasks as unknown as Settings['tasks'],
  };
}

function formatUptime(seconds: number): string {
  if (!Number.isFinite(seconds) || seconds < 0) return '—';
  const days = Math.floor(seconds / 86_400);
  const hours = Math.floor((seconds % 86_400) / 3600);
  const minutes = Math.floor((seconds % 3600) / 60);
  if (days > 0) return `${days} 天 ${hours} 小时`;
  if (hours > 0) return `${hours} 小时 ${minutes} 分`;
  return `${minutes} 分 ${seconds % 60} 秒`;
}

type FieldErrors = Record<string, string>;

// ------------------------------------------------------------------ 表单零件

function SectionCard({
  title,
  icon: Icon,
  children,
  footer,
}: {
  title: string;
  icon?: LucideIcon;
  children: React.ReactNode;
  footer?: React.ReactNode;
}) {
  return (
    <section className="overflow-hidden rounded-lg border border-border bg-card">
      <header className="flex items-start gap-2.5 border-b border-border px-4 py-3">
        {Icon ? <Icon aria-hidden className="mt-0.5 size-4 shrink-0 text-muted-foreground" /> : null}
        <div className="min-w-0">
          <h2 className="text-pretty text-[0.875rem] font-semibold text-foreground">{title}</h2>
        </div>
      </header>
      <div className="px-4 py-3">{children}</div>
      {footer ? <div className="border-t border-border px-4 py-2.5">{footer}</div> : null}
    </section>
  );
}

function FormRow({
  label,
  hint,
  htmlFor,
  error,
  children,
}: {
  label: string;
  hint?: React.ReactNode;
  htmlFor: string;
  error?: string;
  children: React.ReactNode;
}) {
  return (
    <div className="flex flex-col gap-1.5 py-2.5 sm:flex-row sm:items-start sm:gap-6">
      <div className="shrink-0 sm:w-44">
        <Label htmlFor={htmlFor} className="text-[0.8125rem] font-medium">
          {label}
        </Label>
        {hint ? <p className="mt-0.5 text-[0.71875rem] leading-relaxed text-muted-foreground">{hint}</p> : null}
      </div>
      <div className="min-w-0 flex-1">
        {children}
        {error ? (
          <p className="mt-1 flex items-center gap-1 text-[0.71875rem] text-destructive">
            <TriangleAlert aria-hidden className="size-3" />
            {error}
          </p>
        ) : null}
      </div>
    </div>
  );
}

function NotifyChannelCard({
  title,
  children,
}: {
  title: string;
  children: React.ReactNode;
}) {
  return (
    <section className="flex flex-col overflow-hidden rounded-lg border border-border bg-card">
      <header className="border-b border-border px-4 py-2.5">
        <h3 className="text-[0.8125rem] font-semibold text-foreground">{title}</h3>
      </header>
      <div className="flex flex-col gap-3.5 px-4 py-3.5">{children}</div>
    </section>
  );
}

function CredentialFieldInput({
  field,
  stored,
  draftValue,
  onChange,
}: {
  field: CredentialField;
  stored: string;
  draftValue: string | undefined;
  onChange: (value: string) => void;
}) {
  const configured = isConfigured(stored);
  const cleared = draftValue === '';
  const inputValue = draftValue ?? '';

  return (
    <div className="flex flex-col gap-1.5">
      <div className="flex flex-wrap items-center gap-2">
        <Label htmlFor={`notify-${field.key}`} className="text-[0.78125rem] font-medium">
          {field.label}
        </Label>
        {cleared ? (
          <Badge variant="warning">将清空</Badge>
        ) : configured ? (
          <Badge variant="success">已配置</Badge>
        ) : (
          <Badge variant="secondary">未配置</Badge>
        )}
        {configured && !cleared ? (
          <Button
            variant="ghost"
            size="sm"
            className="ml-auto h-7 px-2"
            onClick={() => onChange('')}
          >
            清空
          </Button>
        ) : null}
      </div>
      <Input
        id={`notify-${field.key}`}
        type="password"
        autoComplete="off"
        spellCheck={false}
        value={inputValue}
        onChange={(event) => onChange(event.target.value)}
        placeholder={
          cleared
            ? '保存后将清空'
            : configured
              ? '已配置，留空表示不修改'
              : field.placeholder
        }
        className="w-full font-mono text-[0.75rem]"
      />
      <p className="text-[0.6875rem] leading-relaxed text-muted-foreground">{field.hint}</p>
    </div>
  );
}

function PlainNotifyInput({
  id,
  label,
  hint,
  placeholder,
  value,
  error,
  onChange,
}: {
  id: string;
  label: string;
  hint: string;
  placeholder?: string;
  value: string;
  error?: string;
  onChange: (value: string) => void;
}) {
  return (
    <div className="flex flex-col gap-1.5">
      <Label htmlFor={id} className="text-[0.78125rem] font-medium">
        {label}
      </Label>
      <Input
        id={id}
        value={value}
        onChange={(event) => onChange(event.target.value)}
        placeholder={placeholder}
        className="w-full font-mono text-[0.75rem]"
        spellCheck={false}
        aria-invalid={Boolean(error)}
      />
      <p className="text-[0.6875rem] leading-relaxed text-muted-foreground">{hint}</p>
      {error ? (
        <p className="flex items-center gap-1 text-[0.6875rem] text-destructive">
          <TriangleAlert aria-hidden className="size-3" />
          {error}
        </p>
      ) : null}
    </div>
  );
}

function SwitchRow({
  id,
  label,
  hint,
  checked,
  onCheckedChange,
  disabled,
}: {
  id: string;
  label: string;
  hint?: React.ReactNode;
  checked: boolean;
  onCheckedChange: (value: boolean) => void;
  disabled?: boolean;
}) {
  return (
    <div className="flex items-start justify-between gap-4 py-2.5">
      <div className="min-w-0">
        <Label htmlFor={id} className="cursor-pointer text-[0.8125rem] font-medium">
          {label}
        </Label>
        {hint ? <p className="mt-0.5 text-[0.71875rem] leading-relaxed text-muted-foreground">{hint}</p> : null}
      </div>
      <Switch id={id} checked={checked} onCheckedChange={onCheckedChange} disabled={disabled} />
    </div>
  );
}

// ------------------------------------------------------------------ 主题 Tab

const THEME_OPTIONS: ReadonlyArray<{
  value: ThemeMode;
  label: string;
  hint: string;
  icon: LucideIcon;
}> = [
  { value: 'light', label: '亮色', hint: '始终使用浅色界面', icon: Sun },
  { value: 'dark', label: '暗色', hint: '始终使用深色界面', icon: Moon },
  { value: 'system', label: '跟随系统', hint: '随操作系统外观自动切换', icon: Monitor },
];

function ThemeTab() {
  const { mode, resolved, setMode } = useTheme();

  return (
    <div className="flex flex-col gap-4">
      <SectionCard
        title="外观主题"
        icon={Palette}
        footer={
          <p className="text-[0.71875rem] text-muted-foreground">
            当前实际生效：
            <span className="ml-1 font-medium text-foreground">
              {resolved === 'dark' ? '暗色' : '亮色'}
            </span>
            {mode === 'system' ? '（由系统设置决定）' : ''}
          </p>
        }
      >
        <div className="grid grid-cols-1 gap-2 sm:grid-cols-3">
          {THEME_OPTIONS.map((option) => {
            const Icon = option.icon;
            const active = mode === option.value;
            return (
              <button
                key={option.value}
                type="button"
                onClick={() => setMode(option.value)}
                aria-pressed={active}
                className={cn(
                  'flex flex-col items-start gap-1 rounded-lg border p-3 text-left',
                  'transition-colors duration-150 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring',
                  active
                    ? 'border-brand bg-brand-muted'
                    : 'border-border hover:border-border-hover hover:bg-secondary/60',
                )}
              >
                <span className="flex w-full items-center gap-2">
                  <Icon aria-hidden className={cn('size-4', active ? 'text-brand' : 'text-muted-foreground')} />
                  <span className="text-[0.8125rem] font-medium text-foreground">{option.label}</span>
                  {active ? <Check aria-hidden className="ml-auto size-3.5 text-brand" /> : null}
                </span>
                <span className="text-[0.71875rem] leading-relaxed text-muted-foreground">
                  {option.hint}
                </span>
              </button>
            );
          })}
        </div>
      </SectionCard>
    </div>
  );
}

// ------------------------------------------------------------------ 页面

const SETTINGS_TABS = [
  'theme',
  'language',
  'defaults',
  'medal-list',
  'notify',
  'data',
  'mcp',
  'system',
] as const;

type SettingsTab = (typeof SETTINGS_TABS)[number];

function initialSettingsTab(): SettingsTab {
  if (typeof window === 'undefined') return 'theme';
  const tab = new URLSearchParams(window.location.search).get('tab');
  return SETTINGS_TABS.includes(tab as SettingsTab) ? (tab as SettingsTab) : 'theme';
}

export default function SettingsPage() {
  const { toast } = useToast();
  const queryClient = useQueryClient();

  const [tab, setTab] = React.useState<SettingsTab>(initialSettingsTab);
  const handleTabChange = React.useCallback((next: string) => {
    if (!SETTINGS_TABS.includes(next as SettingsTab)) return;
    const value = next as SettingsTab;
    setTab(value);
    const url = new URL(window.location.href);
    if (value === 'theme') url.searchParams.delete('tab');
    else url.searchParams.set('tab', value);
    window.history.replaceState(window.history.state, '', url);
  }, []);

  const [draft, setDraft] = React.useState<Settings | null>(null);
  const [dirty, setDirty] = React.useState(false);
  const [saving, setSaving] = React.useState(false);
  const [errors, setErrors] = React.useState<FieldErrors>({});
  const [credentialDrafts, setCredentialDrafts] = React.useState<
    Partial<Record<NotifyCredentialKey, string>>
  >({});
  const [tokenDraft, setTokenDraft] = React.useState<string | undefined>(undefined);
  const [tokenEditing, setTokenEditing] = React.useState(false);
  const [tokenVisible, setTokenVisible] = React.useState(false);
  const [confirmClearToken, setConfirmClearToken] = React.useState(false);

  const settingsQuery = useQuery({
    queryKey: ['settings'],
    queryFn: ({ signal }) => settingsApi.get(signal),
  });

  const versionQuery = useQuery({
    queryKey: ['version'],
    queryFn: ({ signal }) => systemApi.version(signal),
    staleTime: 5 * 60_000,
  });

  const healthQuery = useQuery({
    queryKey: ['health'],
    queryFn: ({ signal }) => systemApi.health(signal),
    refetchInterval: 30_000,
  });

  // 首次加载 / 放弃改动时把服务端值灌进草稿
  const baseline = settingsQuery.data;
  React.useEffect(() => {
    if (!baseline) return;
    setDraft(cloneSettings(baseline));
    setCredentialDrafts({});
    setTokenDraft(undefined);
    setTokenEditing(false);
    setDirty(false);
    setErrors({});
  }, [baseline]);

  const draftRef = React.useRef<Settings | null>(null);
  draftRef.current = draft;

  const patch = React.useCallback((mutate: (next: Settings) => void) => {
    setDraft((previous) => {
      if (!previous) return previous;
      const next = cloneSettings(previous);
      mutate(next);
      return next;
    });
    setDirty(true);
  }, []);

  const setCredentialDraft = React.useCallback((key: NotifyCredentialKey, value: string) => {
    setCredentialDrafts((previous) => ({ ...previous, [key]: value }));
    setDirty(true);
  }, []);

  const toggleChannel = React.useCallback(
    (channel: string) => {
      const current = draftRef.current;
      if (!current) return;
      const list = parseChannels(current.notify.channels);
      const next = list.includes(channel)
        ? list.filter((item) => item !== channel)
        : list.concat(channel);
      patch((target) => {
        target.notify.channels = joinChannels(next);
      });
    },
    [patch],
  );

  // ---------------------------------------------------------------- 校验

  const validate = React.useCallback((payload: Settings): FieldErrors => {
    const next: FieldErrors = {};

    if (payload.schedule.cron.trim().split(/\s+/).filter(Boolean).length !== 5) {
      next['schedule.cron'] = 'Cron 必须是 5 段：分 时 日 月 星期';
    }
    if (
      !Number.isInteger(payload.schedule.max_concurrency) ||
      payload.schedule.max_concurrency < 1 ||
      payload.schedule.max_concurrency > 8
    ) {
      next['schedule.max_concurrency'] = '并发数必须是 1 到 8 之间的整数';
    }
    if (!payload.network.delay_min_secs || payload.network.delay_min_secs < 0) {
      next['network.delay_min_secs'] = '最小延迟不能为负';
    }
    if (payload.network.delay_min_secs > payload.network.delay_max_secs) {
      next['network.delay_max_secs'] = '最大延迟不能小于最小延迟';
    }
    for (const [key, value] of [
      ['network.base_url', payload.network.base_url],
      ['network.live_base_url', payload.network.live_base_url],
      ['network.manga_base_url', payload.network.manga_base_url],
      ['network.passport_base_url', payload.network.passport_base_url],
    ] as const) {
      if (!/^https?:\/\//.test(value.trim())) {
        next[key] = '必须是 http(s) 地址';
      }
    }
    if (!payload.timezone.trim()) {
      next['timezone'] = '时区不能为空';
    }
    if (!payload.web.bind.includes(':')) {
      next['web.bind'] = '必须是 host:port 形式，例如 0.0.0.0:23386';
    }

    const replacingToken =
      tokenDraft !== undefined && tokenDraft !== '' && tokenDraft !== MASK_KEEP;
    if (replacingToken && tokenDraft.trim().length < 8) {
      next['web.token'] = '令牌至少 8 个字符；留空表示关闭校验';
    }
    const effectiveTokenConfigured =
      payload.web.token === MASK_KEEP ? true : payload.web.token.trim() !== '';
    if (payload.web.api_enabled && !effectiveTokenConfigured) {
      next['web.api_enabled'] = '开启前必须设置 WebUI 令牌（至少 8 个字符）';
    }
    if (payload.mcp.enabled && !effectiveTokenConfigured) {
      next['mcp.enabled'] = '开启前必须设置 WebUI 令牌（至少 8 个字符）';
    }

    const milkyUrl = payload.notify.milky_url.trim();
    const milkyGroup = payload.notify.milky_group_id.trim();
    const milkyUser = payload.notify.milky_user_id.trim();
    if (milkyUrl !== '' && !/^https?:\/\//.test(milkyUrl)) {
      next['notify.milky_url'] = '必须是 http(s) 地址';
    }
    if (milkyGroup !== '' && milkyUser !== '') {
      next['notify.milky_target'] = '群号与好友 QQ 号只能填一个';
    } else if ((milkyGroup !== '' || milkyUser !== '') && milkyUrl === '') {
      next['notify.milky_url'] = '填写群号 / QQ 号时必须同时填写协议端地址';
    }

    return next;
  }, [tokenDraft]);

  const errorCount = Object.keys(errors).length;

  // ---------------------------------------------------------------- 保存

  const buildPayload = React.useCallback((): Settings | null => {
    const current = draftRef.current;
    if (!current) return null;
    const payload = cloneSettings(current);

    // 凭据取值：输入了新值 → 用新值；点了清空 → 空串；没动 → 原样回传（可能是 __KEEP__）
    for (const field of CREDENTIAL_FIELDS) {
      const draftValue = credentialDrafts[field.key];
      if (draftValue === undefined) continue;
      payload.notify[field.key] = draftValue;
    }
    if (tokenDraft !== undefined) payload.web.token = tokenDraft;

    return payload;
  }, [credentialDrafts, tokenDraft]);

  const handleSave = React.useCallback(async () => {
    if (saving) return;
    const payload = buildPayload();
    if (!payload) return;

    const found = validate(payload);
    setErrors(found);
    if (Object.keys(found).length > 0) {
      toast.error('还有字段填写不正确', {
        description: `请修正 ${Object.keys(found).length} 处后再保存`,
      });
      return;
    }

    setSaving(true);
    const id = toast.loading('正在保存配置…');
    try {
      const saved = await settingsApi.save(payload);
      setDraft(cloneSettings(saved.settings));
      setCredentialDrafts({});
      setTokenDraft(undefined);
      setTokenEditing(false);
      setDirty(false);
      setErrors({});
      queryClient.setQueryData(['settings'], saved.settings);
      toast.update(id, {
        variant: 'success',
        title: '设置已保存并热生效',
        description: `Cron ${saved.settings.schedule.cron}（${saved.settings.timezone}）· 无需重启进程`,
      });
      void queryClient.invalidateQueries({ queryKey: ['tasks', 'status'] });
      void queryClient.invalidateQueries({ queryKey: ['tasks', 'config'] });
      void queryClient.invalidateQueries({ queryKey: ['health'] });
    } catch (error) {
      toast.update(id, { variant: 'error', title: '保存失败', description: errorMessage(error) });
    } finally {
      setSaving(false);
    }
  }, [buildPayload, queryClient, saving, toast, validate]);

  const handleDiscard = React.useCallback(() => {
    if (!baseline) return;
    setDraft(cloneSettings(baseline));
    setCredentialDrafts({});
    setTokenDraft(undefined);
    setTokenEditing(false);
    setDirty(false);
    setErrors({});
    toast.info('已放弃未保存的改动');
  }, [baseline, toast]);

  // ---------------------------------------------------------------- 加载 / 失败

  if (settingsQuery.isPending) {
    return (
      <div className="flex flex-col gap-5">
        <PageHeader title="系统设置" />
        <Skeleton className="h-9 w-full max-w-2xl" />
        <div className="grid grid-cols-1 gap-4 lg:grid-cols-2">
          {Array.from({ length: 2 }, (_, index) => (
            <div key={index} className="rounded-lg border border-border bg-card p-4">
              <Skeleton className="h-3.5 w-28" />
              <Skeleton className="mt-4 h-8 w-full" />
              <Skeleton className="mt-2 h-8 w-full" />
            </div>
          ))}
        </div>
      </div>
    );
  }

  if (settingsQuery.error || !draft) {
    return (
      <div className="flex flex-col gap-5">
        <PageHeader title="系统设置" />
        <EmptyState
          tone="error"
          icon={TriangleAlert}
          title="读取配置失败"
          description={
            settingsQuery.error
              ? errorMessage(settingsQuery.error)
              : '后端返回了空配置，可能是 config.toml 无法读取。'
          }
          action={
            <Button onClick={() => void settingsQuery.refetch()} loading={settingsQuery.isFetching}>
              <RotateCcw aria-hidden />
              重试
            </Button>
          }
        />
      </div>
    );
  }

  const settings = draft;
  const notify: NotifyConfig = settings.notify;
  const activeChannels = parseChannels(notify.channels);

  // WebUI 令牌展示态：已配置时后端只给 __KEEP__，不能回填成密码框
  const storedToken = settings.web.token;
  const tokenConfigured = isConfigured(storedToken);
  const tokenCleared = tokenDraft === '';
  const tokenValue = tokenDraft !== undefined ? tokenDraft : '';
  const tokenWillBeConfigured =
    tokenDraft === undefined
      ? tokenConfigured
      : tokenDraft === MASK_KEEP
        ? tokenConfigured
        : tokenDraft.trim() !== '';

  const saveBar = (
    <div className="sticky bottom-0 z-10 flex flex-wrap items-center gap-3 rounded-lg border border-border bg-card px-4 py-2.5">
      <span
        className={cn(
          'flex items-center gap-1.5 text-[0.78125rem]',
          dirty ? 'text-warning' : 'text-muted-foreground',
        )}
      >
        <span
          aria-hidden
          className={cn('size-1.5 rounded-full', dirty ? 'bg-warning' : 'bg-success')}
        />
        {dirty ? '有未保存的改动' : '配置已同步'}
      </span>
      {errorCount > 0 ? (
        <span className="flex items-center gap-1 text-[0.75rem] text-destructive">
          <TriangleAlert aria-hidden className="size-3.5" />
          {errorCount} 处待修正
        </span>
      ) : null}
      <div className="ml-auto flex items-center gap-2">
        <Button variant="ghost" size="sm" onClick={handleDiscard} disabled={saving || !dirty}>
          <RotateCcw aria-hidden />
          放弃改动
        </Button>
        <Button size="sm" onClick={() => void handleSave()} loading={saving} disabled={!dirty}>
          <Check aria-hidden />
          保存设置
        </Button>
      </div>
    </div>
  );

  return (
    <div className="flex flex-col gap-4">
      <PageHeader
        title="系统设置"
        badge={
          dirty ? (
            <Badge variant="warning" className="gap-1">
              <TriangleAlert aria-hidden className="size-3" />
              未保存
            </Badge>
          ) : null
        }
        actions={
          <Button variant="outline" onClick={() => void settingsQuery.refetch()} disabled={saving}>
            <RotateCcw aria-hidden />
            重新读取
          </Button>
        }
      />

      <Tabs value={tab} onValueChange={handleTabChange}>
        <TabsList className="h-auto w-full flex-wrap justify-start sm:w-auto">
          <TabsTrigger value="theme">
            <Palette aria-hidden />
            主题
          </TabsTrigger>
          <TabsTrigger value="language">
            <Languages aria-hidden />
            语言
          </TabsTrigger>
          <TabsTrigger value="defaults">
            <Sliders aria-hidden />
            默认参数
          </TabsTrigger>
          <TabsTrigger value="medal-list">
            <HeartHandshake aria-hidden />
            粉丝牌名单
          </TabsTrigger>
          <TabsTrigger value="notify">
            <BellRing aria-hidden />
            通知
          </TabsTrigger>
          <TabsTrigger value="data">
            <Database aria-hidden />
            数据管理
          </TabsTrigger>
          <TabsTrigger value="mcp">
            <Server aria-hidden />
            MCP
          </TabsTrigger>
          <TabsTrigger value="system">
            <Cpu aria-hidden />
            系统信息
          </TabsTrigger>
        </TabsList>

        {/* -------------------------------------------------- 主题 */}
        <TabsContent value="theme" className="flex flex-col gap-4">
          <ThemeTab />
        </TabsContent>

        {/* -------------------------------------------------- 语言 */}
        <TabsContent value="language">
          <SectionCard
            title="界面语言"
            icon={Globe2}
          >
            <EmptyState
              size="compact"
              icon={Languages}
              title="语言切换后端暂未支持"
              description="后端没有多语言资源，config.toml 里也没有 language 配置项。现在使用简体中文（zh-CN）。"
            />
          </SectionCard>
        </TabsContent>

        {/* -------------------------------------------------- 默认参数 */}
        <TabsContent value="defaults" className="flex flex-col gap-4">
          <SectionCard
            title="调度"
            icon={Settings2}
          >
            <SwitchRow
              id="schedule-enabled"
              label="启用定时调度"
              hint="关闭后只能用总览页的「立即执行」手动触发"
              checked={settings.schedule.enabled}
              onCheckedChange={(value) =>
                patch((next) => {
                  next.schedule.enabled = value;
                })
              }
            />
            <Separator />
            <FormRow
              label="Cron 表达式"
              htmlFor="schedule-cron"
              hint="5 段：分 时 日 月 星期"
              error={errors['schedule.cron']}
            >
              <Input
                id="schedule-cron"
                value={settings.schedule.cron}
                onChange={(event) =>
                  patch((next) => {
                    next.schedule.cron = event.target.value;
                  })
                }
                placeholder="0 9 * * *"
                spellCheck={false}
                aria-invalid={Boolean(errors['schedule.cron'])}
                className="max-w-[14rem] font-mono"
              />
              <p className="mt-1.5 text-[0.71875rem] text-muted-foreground">
                例：<code className="tabular-nums text-foreground">0 9 * * *</code> 每天 9:00；
                <code className="tabular-nums ml-1 text-foreground">30 7 * * 1-5</code> 工作日 7:30。
              </p>
            </FormRow>
            <Separator />
            <FormRow
              label="时区"
              htmlFor="timezone"
              hint="IANA 名称，决定 Cron 按哪个时区触发"
              error={errors['timezone']}
            >
              <Input
                id="timezone"
                value={settings.timezone}
                onChange={(event) =>
                  patch((next) => {
                    next.timezone = event.target.value;
                  })
                }
                placeholder="Asia/Shanghai"
                spellCheck={false}
                aria-invalid={Boolean(errors['timezone'])}
                className="max-w-[14rem] font-mono"
              />
            </FormRow>
            <Separator />
            <FormRow
              label="并发账号数"
              htmlFor="schedule-concurrency"
              hint="1–8；单账号内部的任务始终串行"
              error={errors['schedule.max_concurrency']}
            >
              <Input
                id="schedule-concurrency"
                type="number"
                min={1}
                max={8}
                value={String(settings.schedule.max_concurrency)}
                onChange={(event) => {
                  const value = Number(event.target.value);
                  if (!Number.isFinite(value)) return;
                  patch((next) => {
                    next.schedule.max_concurrency = Math.trunc(value);
                  });
                }}
                aria-invalid={Boolean(errors['schedule.max_concurrency'])}
                className="max-w-[8rem] font-mono"
              />
            </FormRow>
          </SectionCard>

          <SectionCard
            title="网络节奏"
            icon={Server}
          >
            <div className="grid grid-cols-1 gap-4 sm:grid-cols-2">
              <FormRow
                label="最小延迟（秒）"
                htmlFor="delay-min"
                error={errors['network.delay_min_secs']}
              >
                <Input
                  id="delay-min"
                  type="number"
                  min={0}
                  value={String(settings.network.delay_min_secs)}
                  onChange={(event) => {
                    const value = Number(event.target.value);
                    if (!Number.isFinite(value)) return;
                    patch((next) => {
                      next.network.delay_min_secs = Math.max(0, Math.trunc(value));
                    });
                  }}
                  aria-invalid={Boolean(errors['network.delay_min_secs'])}
                  className="max-w-[8rem] font-mono"
                />
              </FormRow>
              <FormRow
                label="最大延迟（秒）"
                htmlFor="delay-max"
                error={errors['network.delay_max_secs']}
              >
                <Input
                  id="delay-max"
                  type="number"
                  min={0}
                  value={String(settings.network.delay_max_secs)}
                  onChange={(event) => {
                    const value = Number(event.target.value);
                    if (!Number.isFinite(value)) return;
                    patch((next) => {
                      next.network.delay_max_secs = Math.max(0, Math.trunc(value));
                    });
                  }}
                  aria-invalid={Boolean(errors['network.delay_max_secs'])}
                  className="max-w-[8rem] font-mono"
                />
              </FormRow>
            </div>
            <Separator />
            <FormRow
              label="主站 API"
              htmlFor="base-url"
              hint="一般不需要改"
              error={errors['network.base_url']}
            >
              <Input
                id="base-url"
                value={settings.network.base_url}
                onChange={(event) =>
                  patch((next) => {
                    next.network.base_url = event.target.value;
                  })
                }
                spellCheck={false}
                aria-invalid={Boolean(errors['network.base_url'])}
                className="font-mono text-[0.75rem]"
              />
            </FormRow>
            <Separator />
            <FormRow
              label="直播 API"
              htmlFor="live-base-url"
              hint="一般不需要改"
              error={errors['network.live_base_url']}
            >
              <Input
                id="live-base-url"
                value={settings.network.live_base_url}
                onChange={(event) =>
                  patch((next) => {
                    next.network.live_base_url = event.target.value;
                  })
                }
                spellCheck={false}
                aria-invalid={Boolean(errors['network.live_base_url'])}
                className="font-mono text-[0.75rem]"
              />
            </FormRow>
            <Separator />
            <FormRow
              label="漫画 API"
              htmlFor="manga-base-url"
              hint="一般不需要改"
              error={errors['network.manga_base_url']}
            >
              <Input
                id="manga-base-url"
                value={settings.network.manga_base_url}
                onChange={(event) =>
                  patch((next) => {
                    next.network.manga_base_url = event.target.value;
                  })
                }
                spellCheck={false}
                aria-invalid={Boolean(errors['network.manga_base_url'])}
                className="font-mono text-[0.75rem]"
              />
            </FormRow>
            <Separator />
            <FormRow
              label="通行证 API"
              htmlFor="passport-base-url"
              hint="扫码登录接口域名，一般不需要改"
              error={errors['network.passport_base_url']}
            >
              <Input
                id="passport-base-url"
                value={settings.network.passport_base_url}
                onChange={(event) =>
                  patch((next) => {
                    next.network.passport_base_url = event.target.value;
                  })
                }
                spellCheck={false}
                aria-invalid={Boolean(errors['network.passport_base_url'])}
                className="font-mono text-[0.75rem]"
              />
            </FormRow>
          </SectionCard>

          <SectionCard
            title="WebUI 访问"
            icon={ShieldCheck}
          >
            <FormRow
              label="监听地址"
              htmlFor="web-bind"
              hint="host:port"
              error={errors['web.bind']}
            >
              <Input
                id="web-bind"
                value={settings.web.bind}
                onChange={(event) =>
                  patch((next) => {
                    next.web.bind = event.target.value;
                  })
                }
                placeholder="0.0.0.0:23386"
                spellCheck={false}
                aria-invalid={Boolean(errors['web.bind'])}
                className="max-w-[14rem] font-mono text-[0.75rem]"
              />
            </FormRow>
            <Separator />
            <FormRow
              label="访问令牌"
              htmlFor="web-token"
              hint="留空 = 免登录；填写后至少 8 个字符"
              error={errors['web.token']}
            >
              {tokenConfigured && !tokenEditing ? (
                <div className="flex flex-wrap items-center gap-2">
                  <Badge variant="success" className="gap-1">
                    <ShieldCheck aria-hidden className="size-3" />
                    已设置
                  </Badge>
                  <Button
                    variant="outline"
                    size="sm"
                    onClick={() => {
                      setTokenEditing(true);
                      setTokenDraft(undefined);
                    }}
                  >
                    修改令牌
                  </Button>
                  <Button
                    variant="ghost"
                    size="sm"
                    className="text-destructive hover:text-destructive"
                    onClick={() => setConfirmClearToken(true)}
                  >
                    清空
                  </Button>
                </div>
              ) : (
                <div className="flex flex-wrap items-center gap-2">
                  <div className="relative w-full sm:min-w-[14rem] sm:flex-1 sm:max-w-[20rem]">
                    <Input
                      id="web-token"
                      type={tokenVisible ? 'text' : 'password'}
                      autoComplete="new-password"
                      spellCheck={false}
                      value={tokenValue}
                      onChange={(event) => {
                        setTokenDraft(event.target.value);
                        setDirty(true);
                      }}
                      placeholder={
                        tokenCleared
                          ? '保存后将清空（改为免登录）'
                          : tokenConfigured
                            ? '输入新令牌；留空表示不修改'
                            : '留空表示不校验'
                      }
                      className="pr-9 font-mono text-[0.75rem]"
                    />
                    <button
                      type="button"
                      onClick={() => setTokenVisible((value) => !value)}
                      aria-label={tokenVisible ? '隐藏令牌' : '显示令牌'}
                      className="absolute right-2 top-1/2 -translate-y-1/2 rounded p-1 text-muted-foreground hover:text-foreground"
                    >
                      {tokenVisible ? (
                        <EyeOff aria-hidden className="size-3.5" />
                      ) : (
                        <Eye aria-hidden className="size-3.5" />
                      )}
                    </button>
                  </div>
                  {tokenConfigured ? (
                    <Button
                      variant="ghost"
                      size="sm"
                      onClick={() => {
                        setTokenEditing(false);
                        setTokenDraft(undefined);
                      }}
                    >
                      取消
                    </Button>
                  ) : null}
                </div>
              )}
              <p className="mt-1.5 text-[0.71875rem] text-muted-foreground">
                已配置的令牌不会回传明文，页面只显示「已设置」。清空并保存会取消校验，WebUI 变为免登录。
              </p>
              {tokenCleared ? (
                <div className="mt-2 flex items-start gap-2 rounded-md border border-warning/40 bg-warning/10 px-3 py-2">
                  <TriangleAlert aria-hidden className="mt-0.5 size-3.5 shrink-0 text-warning" />
                  <p className="text-[0.71875rem] leading-relaxed text-foreground">
                    保存后将关闭令牌校验：任何能访问该端口的人都能操作本实例。
                    请只在本机或可信内网使用，不要把免登录实例暴露到公网。
                    {settings.web.api_enabled
                      ? ' 当前已开启 HTTP API，清空令牌前请先关闭「HTTP API」开关。'
                      : ''}
                    {settings.mcp.enabled
                      ? ' 当前已开启 MCP 服务，清空令牌前请先关闭「MCP 服务」开关。'
                      : ''}
                  </p>
                </div>
              ) : null}
            </FormRow>
            <Separator />
            <FormRow label="数据库路径" htmlFor="db-path" hint="只读，如需修改请编辑 config.toml 或设置 DB_PATH 后重启">
              <Input
                id="db-path"
                value={settings.db_path}
                readOnly
                disabled
                className="max-w-[20rem] font-mono text-[0.75rem]"
              />
            </FormRow>
          </SectionCard>

          <SectionCard
            title="HTTP API"
            icon={Server}
          >
            <SwitchRow
              id="web-api-enabled"
              label="允许外部 API 调用"
              hint="开启前必须已设置 WebUI 访问令牌；开启后 /api 需要令牌或登录会话验证。"
              checked={settings.web.api_enabled}
              onCheckedChange={(value) => {
                patch((next) => {
                  next.web.api_enabled = value;
                });
              }}
              disabled={!tokenWillBeConfigured && !settings.web.api_enabled}
            />
            {!tokenWillBeConfigured && !settings.web.api_enabled ? (
              <p className="text-[0.71875rem] leading-relaxed text-muted-foreground">
                当前未设置 WebUI 访问令牌，无法开启外部 API；请先在上方设置令牌。
              </p>
            ) : null}
            {errors['web.api_enabled'] ? (
              <p
                role="alert"
                className="mt-1 flex items-center gap-1 text-[0.71875rem] text-destructive"
              >
                <TriangleAlert aria-hidden className="size-3" />
                {errors['web.api_enabled']}
              </p>
            ) : null}
          </SectionCard>
        </TabsContent>

        {/* -------------------------------------------------- 粉丝牌名单 */}
        <TabsContent value="medal-list" className="flex flex-col gap-4">
          <SectionCard
            title="粉丝牌名单"
            icon={HeartHandshake}
          >
            <MedalListEditor
              whitelist={settings.tasks.live_medal.whitelist_uids}
              blacklist={settings.tasks.live_medal.blacklist_uids}
              onChange={({ whitelist, blacklist }) =>
                patch((next) => {
                  next.tasks.live_medal.whitelist_uids = whitelist;
                  next.tasks.live_medal.blacklist_uids = blacklist;
                })
              }
            />
          </SectionCard>
        </TabsContent>

        {/* -------------------------------------------------- 通知 */}
        <TabsContent value="notify" className="flex flex-col gap-4">
          <SectionCard
            title="推送渠道"
            icon={BellRing}
            footer={
              <p className="text-[0.71875rem] text-muted-foreground">
                当前已选：
                <span className="ml-1 font-medium text-foreground">
                  {activeChannels.length === 0
                    ? '无（不推送）'
                    : activeChannels.map((item) => CHANNEL_LABELS[item] ?? item).join('、')}
                </span>
              </p>
            }
          >
            <div className="flex flex-wrap gap-2">
              {ALL_CHANNELS.map((channel) => {
                const active = activeChannels.includes(channel);
                return (
                  <button
                    key={channel}
                    type="button"
                    onClick={() => toggleChannel(channel)}
                    aria-pressed={active}
                    className={cn(
                      'inline-flex items-center gap-1.5 rounded-full border px-3 py-1 text-[0.78125rem] font-medium',
                      'transition-colors duration-150 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring',
                      active
                        ? 'border-brand bg-brand-muted text-brand'
                        : 'border-border text-muted-foreground hover:border-border-hover hover:bg-secondary',
                    )}
                  >
                    {active ? <Check aria-hidden className="size-3" /> : null}
                    {CHANNEL_LABELS[channel] ?? channel}
                  </button>
                );
              })}
            </div>
          </SectionCard>

          <section aria-labelledby="notify-credentials-heading" className="flex flex-col gap-3">
            <div className="flex items-start gap-2.5">
              <ShieldCheck aria-hidden className="mt-0.5 size-4 shrink-0 text-muted-foreground" />
              <div className="min-w-0">
                <h2
                  id="notify-credentials-heading"
                  className="text-pretty text-[0.875rem] font-semibold text-foreground"
                >
                  推送凭据
                </h2>
                <p className="mt-0.5 text-[0.75rem] leading-relaxed text-muted-foreground">
                  已配置的凭据后端不回传明文，只显示「已配置」。留空表示不修改，点「清空」才会删除。
                </p>
              </div>
            </div>
            <div className="grid grid-cols-1 items-start gap-3 lg:grid-cols-2">
              {NOTIFY_CHANNEL_GROUPS.map((group) => (
                <NotifyChannelCard
                  key={group.channel}
                  title={CHANNEL_LABELS[group.channel] ?? group.channel}
                >
                  {group.fields.map((ref) => {
                    if (ref.kind === 'credential') {
                      const field = CREDENTIAL_FIELD_BY_KEY.get(ref.key);
                      if (!field) return null;
                      return (
                        <CredentialFieldInput
                          key={ref.key}
                          field={field}
                          stored={notify[ref.key]}
                          draftValue={credentialDrafts[ref.key]}
                          onChange={(value) => setCredentialDraft(ref.key, value)}
                        />
                      );
                    }
                    const meta = NOTIFY_PLAIN_FIELDS[ref.key];
                    return (
                      <PlainNotifyInput
                        key={ref.key}
                        id={`notify-${ref.key}`}
                        label={meta.label}
                        hint={meta.hint}
                        placeholder={meta.placeholder}
                        value={notify[ref.key]}
                        error={meta.errorKey ? errors[meta.errorKey] : undefined}
                        onChange={(value) => {
                          patch((next) => {
                            next.notify[ref.key] = value;
                          });
                        }}
                      />
                    );
                  })}
                </NotifyChannelCard>
              ))}
            </div>
          </section>
        </TabsContent>

        {/* -------------------------------------------------- 数据管理 */}
        <TabsContent value="data" className="flex flex-col gap-4">
          <SectionCard
            title="数据导出"
            icon={Download}
          >
            <EmptyState
              size="compact"
              icon={Download}
              title="数据导出后端暂未支持"
              description="后端没有导出接口。需要备份时可以直接复制 data/ 目录（含 bili.db）与 config.toml，凭据在数据库中是加密存储的。"
            />
          </SectionCard>

          <SectionCard
            title="数据导入"
            icon={Upload}
          >
            <EmptyState
              size="compact"
              icon={Upload}
              title="数据导入后端暂未支持"
              description="后端没有导入接口。恢复备份请停止服务后替换 data/bili.db 与 config.toml，再重新启动。"
            />
          </SectionCard>

          <SectionCard
            title="日志与账号清理"
            icon={Database}
          >
            <EmptyState
              size="compact"
              icon={Database}
              title="批量清理后端暂未支持"
              description="后端没有清理接口。单个账号可以在「账号管理」里删除；执行日志会随数据库保留，暂不提供批量清除。"
            />
          </SectionCard>
        </TabsContent>

        {/* -------------------------------------------------- MCP */}
        <TabsContent value="mcp" className="flex flex-col gap-4">
          <SectionCard
            title="MCP 服务"
            icon={Server}
          >
            <SwitchRow
              id="mcp-enabled"
              label="启用 MCP 服务"
              hint="关闭后 /mcp 端点返回 403；开启前必须已设置 WebUI 访问令牌。"
              checked={settings.mcp.enabled}
              disabled={!tokenWillBeConfigured && !settings.mcp.enabled}
              onCheckedChange={(value) =>
                patch((next) => {
                  next.mcp.enabled = value;
                })
              }
            />
            {!tokenWillBeConfigured && !settings.mcp.enabled ? (
              <p className="text-[0.71875rem] leading-relaxed text-muted-foreground">
                当前未设置 WebUI 访问令牌，无法启用 MCP；请先在「默认参数 → WebUI 访问」中设置令牌。
              </p>
            ) : null}
            {errors['mcp.enabled'] ? (
              <p
                role="alert"
                className="mt-1 flex items-center gap-1 text-[0.71875rem] text-destructive"
              >
                <TriangleAlert aria-hidden className="size-3" />
                {errors['mcp.enabled']}
              </p>
            ) : null}
            <Separator />
            <div className="flex flex-col gap-1 py-2">
              <span className="text-[0.8125rem] font-medium">写操作权限</span>
              <p className="text-[0.71875rem] leading-relaxed text-muted-foreground">
                默认全部关闭，仅提供只读工具；每项权限单独控制对应工具，开启后立即生效。
              </p>
            </div>
            <SwitchRow
              id="mcp-allow-run-tasks"
              label="运行任务"
              hint="允许 MCP 客户端手动运行单个或全部账号的任务（run_account、run_all）。"
              checked={settings.mcp.allow_run_tasks}
              disabled={!settings.mcp.enabled}
              onCheckedChange={(value) =>
                patch((next) => {
                  next.mcp.allow_run_tasks = value;
                })
              }
            />
            <SwitchRow
              id="mcp-allow-task-config"
              label="修改任务配置"
              hint="允许修改任务开关与参数（update_task_config）。"
              checked={settings.mcp.allow_task_config}
              disabled={!settings.mcp.enabled}
              onCheckedChange={(value) =>
                patch((next) => {
                  next.mcp.allow_task_config = value;
                })
              }
            />
            <SwitchRow
              id="mcp-allow-account-toggle"
              label="启用 / 禁用账号"
              hint="允许切换账号是否参与任务（set_account_enabled）。"
              checked={settings.mcp.allow_account_toggle}
              disabled={!settings.mcp.enabled}
              onCheckedChange={(value) =>
                patch((next) => {
                  next.mcp.allow_account_toggle = value;
                })
              }
            />
            <SwitchRow
              id="mcp-allow-delete-account"
              label="删除账号"
              hint="允许删除账号及其凭据与执行记录，不可撤销（delete_account）。"
              checked={settings.mcp.allow_delete_account}
              disabled={!settings.mcp.enabled}
              onCheckedChange={(value) =>
                patch((next) => {
                  next.mcp.allow_delete_account = value;
                })
              }
            />
            <Separator />
            <div className="flex flex-col gap-1.5 py-2.5">
              <span className="text-[0.8125rem] font-medium">端点</span>
              <code className="rounded-md border border-border bg-secondary/60 px-2.5 py-1.5 font-mono text-[0.75rem] text-foreground">
                {typeof window === 'undefined' ? '/mcp' : `${window.location.origin}/mcp`}
              </code>
              <p className="text-[0.71875rem] leading-relaxed text-muted-foreground">
                认证使用 <code className="font-mono">Authorization: Bearer &lt;WEBUI_TOKEN&gt;</code>。
                MCP 客户端没有修改此页配置的工具，权限只能在这里或 config.toml 里修改。
              </p>
            </div>
          </SectionCard>
        </TabsContent>

        {/* -------------------------------------------------- 系统信息 */}
        <TabsContent value="system" className="flex flex-col gap-4">
          <SectionCard title="运行状态" icon={Info}>
            {healthQuery.isPending && versionQuery.isPending ? (
              <div className="grid grid-cols-1 gap-3 sm:grid-cols-2">
                {Array.from({ length: 6 }, (_, index) => (
                  <Skeleton key={index} className="h-10 w-full" />
                ))}
              </div>
            ) : healthQuery.error && versionQuery.error ? (
              <EmptyState
                tone="error"
                size="compact"
                title="系统信息读取失败"
                description={errorMessage(healthQuery.error ?? versionQuery.error)}
                action={
                  <Button
                    size="sm"
                    variant="outline"
                    onClick={() => {
                      void healthQuery.refetch();
                      void versionQuery.refetch();
                    }}
                  >
                    重试
                  </Button>
                }
              />
            ) : (
              <dl className="grid grid-cols-1 gap-x-6 gap-y-3 sm:grid-cols-2">
                {[
                  {
                    label: '版本',
                    value: healthQuery.data?.version ?? versionQuery.data?.version ?? '—',
                    mono: true,
                  },
                  {
                    label: '许可证',
                    value: versionQuery.data?.license ?? '—',
                    mono: true,
                  },
                  {
                    label: '运行时长',
                    value: healthQuery.data ? formatUptime(healthQuery.data.uptime_secs) : '—',
                  },
                  {
                    label: '数据库',
                    value: healthQuery.data
                      ? healthQuery.data.db.ok
                        ? `正常（schema v${healthQuery.data.db.schema_version}）`
                        : `异常：${healthQuery.data.db.error ?? '未知错误'}`
                      : '—',
                    tone:
                      healthQuery.data && !healthQuery.data.db.ok
                        ? ('destructive' as const)
                        : ('success' as const),
                  },
                  {
                    label: '调度器',
                    value: healthQuery.data
                      ? healthQuery.data.scheduler.enabled
                        ? '运行中'
                        : '已停用'
                      : '—',
                    tone:
                      healthQuery.data && !healthQuery.data.scheduler.enabled
                        ? ('warning' as const)
                        : ('success' as const),
                  },
                  {
                    label: '正在执行',
                    value: healthQuery.data
                      ? `${healthQuery.data.scheduler.running_accounts} 个账号`
                      : '—',
                  },
                ].map((item) => (
                  <div key={item.label} className="flex items-baseline justify-between gap-3">
                    <dt className="text-[0.78125rem] text-muted-foreground">{item.label}</dt>
                    <dd
                      className={cn(
                        'min-w-0 truncate text-right text-[0.78125rem]',
                        item.mono && 'font-mono',
                        item.tone === 'destructive'
                          ? 'text-destructive'
                          : item.tone === 'warning'
                            ? 'text-warning'
                            : item.tone === 'success'
                              ? 'text-success'
                              : 'text-foreground',
                      )}
                      title={item.value}
                    >
                      {item.value}
                    </dd>
                  </div>
                ))}
              </dl>
            )}
          </SectionCard>

          <SectionCard
            title="关于"
            icon={Info}
          >
            <div className="flex flex-col gap-2 text-[0.78125rem] leading-relaxed text-muted-foreground">
              <p>
                本工具只调用 B 站官方 Web API，不绕过验证码、不提供「保证不被风控」的承诺；
                任务之间保留随机延迟，用于降低请求规律性。
              </p>
              <p>
                凭据以 AEAD 加密存储在本地 SQLite 中，页面与日志都不会显示 Cookie / Token 明文。
              </p>
              <p className="flex flex-wrap items-center gap-2">
                <span>开源协议：</span>
                <Badge variant="outline" className="font-mono">
                  {versionQuery.data?.license ?? 'AGPL-3.0'}
                </Badge>
                <span>通过网络提供服务时，需按 AGPL 第 13 条提供完整对应源码。</span>
              </p>
              {versionQuery.data?.source ? (
                <p className="flex flex-wrap items-center gap-1.5">
                  <span>源码：</span>
                  <code className="tabular-nums break-all font-mono text-[0.71875rem] text-foreground">
                    {versionQuery.data.source}
                  </code>
                </p>
              ) : null}
            </div>
          </SectionCard>
        </TabsContent>
      </Tabs>

      {saveBar}

      {/* 清空令牌二次确认 */}
      <Dialog open={confirmClearToken} onOpenChange={setConfirmClearToken}>
        <DialogContent className="max-w-md">
          <DialogHeader>
            <DialogTitle className="flex items-center gap-2 text-warning">
              <TriangleAlert aria-hidden className="size-4" />
              清空访问令牌
            </DialogTitle>
            <DialogDescription>
              保存后 WebUI 将不再校验访问令牌，任何能访问该端口的人都可以查看账号、修改配置并执行任务。
              这个操作不会立刻生效——需要先点「保存设置」。
            </DialogDescription>
          </DialogHeader>
          <DialogFooter>
            <Button variant="outline" onClick={() => setConfirmClearToken(false)}>
              取消
            </Button>
            <Button
              variant="destructive"
              onClick={() => {
                setTokenDraft('');
                setTokenEditing(true);
                setConfirmClearToken(false);
                toast.info('令牌已标记为清空，点「保存设置」后生效');
              }}
            >
              确认清空
            </Button>
          </DialogFooter>
        </DialogContent>
      </Dialog>

      {/* 保存中的遮罩提示（长配置写盘 + 调度重载需要一点时间） */}
      {saving ? (
        <div
          className="pointer-events-none fixed inset-x-0 bottom-16 z-20 flex justify-center"
          role="status"
          aria-live="polite"
        >
          <span className="inline-flex items-center gap-2 rounded-full border border-border bg-card px-3 py-1.5 text-[0.75rem] text-muted-foreground shadow-lg">
            <Loader2 aria-hidden className="size-3.5 animate-spin" />
            正在写入 config.toml 并重载调度器…
          </span>
        </div>
      ) : null}
    </div>
  );
}
