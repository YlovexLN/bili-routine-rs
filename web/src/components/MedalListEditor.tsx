/** 粉丝牌名单编辑器：从账号已有粉丝牌中搜索、批量勾选主播并写入白/黑名单。 */

import * as React from 'react';
import { useQuery } from '@tanstack/react-query';
import { RotateCcw, Search, X } from 'lucide-react';

import { errorMessage } from '@/api/client';
import { accountsApi } from '@/api/endpoints';
import { EmptyState } from '@/components/EmptyState';
import { useNavigate } from '@/components/layout/router';
import { Badge } from '@/components/ui/badge';
import { Button } from '@/components/ui/button';
import { Input } from '@/components/ui/input';
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from '@/components/ui/select';
import { Skeleton } from '@/components/ui/skeleton';
import { useToast } from '@/hooks/useToast';
import { joinUidList, parseUidList } from '@/lib/uidList';

export interface MedalListValues {
  whitelist: string;
  blacklist: string;
}

interface MedalListEditorProps extends MedalListValues {
  onChange: (next: MedalListValues) => void;
}

export function MedalListEditor({ whitelist, blacklist, onChange }: MedalListEditorProps) {
  const navigate = useNavigate();
  const { toast } = useToast();

  const accountsQuery = useQuery({
    queryKey: ['accounts'] as const,
    queryFn: ({ signal }) => accountsApi.list(signal),
  });
  const accounts = accountsQuery.data ?? [];

  const [selectedAccountId, setSelectedAccountId] = React.useState<number | null>(null);
  const activeAccountId = accounts.some((account) => account.id === selectedAccountId)
    ? selectedAccountId
    : (accounts[0]?.id ?? null);
  const activeAccount = accounts.find((account) => account.id === activeAccountId) ?? null;

  const medalsQuery = useQuery({
    queryKey: ['accounts', activeAccountId, 'medals'] as const,
    queryFn: ({ signal }) => accountsApi.medals(activeAccountId ?? 0, signal),
    enabled: activeAccountId !== null,
  });
  const medals = medalsQuery.data ?? [];

  const [search, setSearch] = React.useState('');
  const [checked, setChecked] = React.useState<ReadonlySet<string>>(() => new Set());

  const whitelistUids = React.useMemo(() => parseUidList(whitelist), [whitelist]);
  const blacklistUids = React.useMemo(() => parseUidList(blacklist), [blacklist]);
  const whitelistSet = React.useMemo(() => new Set(whitelistUids), [whitelistUids]);
  const blacklistSet = React.useMemo(() => new Set(blacklistUids), [blacklistUids]);
  const nameByUid = React.useMemo(
    () => new Map(medals.map((item) => [item.uid, item.name] as const)),
    [medals],
  );

  const keyword = search.trim().toLowerCase();
  const visible = React.useMemo(() => {
    const sorted = [...medals].sort(
      (a, b) => a.name.localeCompare(b.name, 'zh-CN') || a.uid.localeCompare(b.uid),
    );
    if (!keyword) return sorted;
    return sorted.filter(
      (item) => item.name.toLowerCase().includes(keyword) || item.uid.includes(keyword),
    );
  }, [keyword, medals]);

  const allVisibleChecked = visible.length > 0 && visible.every((item) => checked.has(item.uid));

  const toggleChecked = (uid: string) => {
    setChecked((previous) => {
      const next = new Set(previous);
      if (next.has(uid)) next.delete(uid);
      else next.add(uid);
      return next;
    });
  };

  const toggleAllVisible = () => {
    setChecked((previous) => {
      const next = new Set(previous);
      if (allVisibleChecked) visible.forEach((item) => next.delete(item.uid));
      else visible.forEach((item) => next.add(item.uid));
      return next;
    });
  };

  const applySelected = (target: 'whitelist' | 'blacklist') => {
    const picked = Array.from(checked);
    if (picked.length === 0) return;
    if (target === 'whitelist') {
      const next = [...whitelistUids, ...picked.filter((uid) => !whitelistSet.has(uid))];
      onChange({ whitelist: joinUidList(next), blacklist });
    } else {
      const next = [...blacklistUids, ...picked.filter((uid) => !blacklistSet.has(uid))];
      onChange({ whitelist, blacklist: joinUidList(next) });
    }
    setChecked(new Set());
    toast.info(`已加入${target === 'whitelist' ? '白名单' : '黑名单'} ${picked.length} 位主播`, {
      description: '点击页面底部「保存设置」后生效',
    });
  };

  const removeUid = (target: 'whitelist' | 'blacklist', uid: string) => {
    if (target === 'whitelist') {
      onChange({
        whitelist: joinUidList(whitelistUids.filter((item) => item !== uid)),
        blacklist,
      });
    } else {
      onChange({
        whitelist,
        blacklist: joinUidList(blacklistUids.filter((item) => item !== uid)),
      });
    }
  };

  const handleAccountChange = (nextId: number) => {
    setSelectedAccountId(nextId);
    setChecked(new Set());
    setSearch('');
  };

  if (accountsQuery.isPending) {
    return (
      <div className="flex flex-col gap-3">
        <Skeleton className="h-9 w-48" />
        <Skeleton className="h-40 w-full" />
      </div>
    );
  }

  if (accountsQuery.isError) {
    return (
      <EmptyState
        tone="error"
        size="compact"
        title="账号列表加载失败"
        description={errorMessage(accountsQuery.error)}
        action={
          <Button size="sm" variant="outline" onClick={() => void accountsQuery.refetch()}>
            <RotateCcw aria-hidden />
            重试
          </Button>
        }
      />
    );
  }

  if (accounts.length === 0) {
    return (
      <EmptyState
        size="compact"
        title="还没有账号"
        description="请先到「账号管理」添加并登录账号，再回来选择主播名单。"
        action={
          <Button size="sm" onClick={() => navigate('/accounts')}>
            去账号管理
          </Button>
        }
      />
    );
  }

  return (
    <div className="flex flex-col gap-4">
      <div className="flex flex-wrap items-end gap-3">
        {accounts.length > 1 ? (
          <div className="flex flex-col gap-1.5 text-[0.75rem] text-muted-foreground">
            <span>从哪个账号读取粉丝牌</span>
            <Select
              value={activeAccountId === null ? undefined : String(activeAccountId)}
              onValueChange={(value) => handleAccountChange(Number(value))}
            >
              <SelectTrigger aria-label="选择账号" className="w-full sm:w-56">
                <SelectValue placeholder="请选择账号" />
              </SelectTrigger>
              <SelectContent>
                {accounts.map((account) => (
                  <SelectItem key={account.id} value={String(account.id)}>
                    {account.name}
                    {account.enabled ? '' : '（已停用）'}
                  </SelectItem>
                ))}
              </SelectContent>
            </Select>
          </div>
        ) : (
          <p className="text-[0.75rem] text-muted-foreground">
            当前账号：<span className="text-foreground">{activeAccount?.name ?? '—'}</span>
          </p>
        )}
        <Button
          size="sm"
          variant="outline"
          onClick={() => void medalsQuery.refetch()}
          loading={medalsQuery.isFetching}
          disabled={activeAccountId === null}
        >
          <RotateCcw aria-hidden />
          刷新列表
        </Button>
      </div>

      <div className="relative">
        <Search
          aria-hidden
          className="pointer-events-none absolute left-3 top-1/2 size-4 -translate-y-1/2 text-muted-foreground"
        />
        <Input
          value={search}
          onChange={(event) => setSearch(event.target.value)}
          placeholder="搜索主播名或 UID"
          aria-label="搜索主播名或 UID"
          className="pl-9"
        />
      </div>

      <div className="flex flex-wrap items-center gap-2">
        <Button
          size="sm"
          variant="outline"
          onClick={toggleAllVisible}
          disabled={visible.length === 0}
        >
          {allVisibleChecked ? '取消全选' : '全选当前结果'}
        </Button>
        <Button
          size="sm"
          variant="ghost"
          onClick={() => setChecked(new Set())}
          disabled={checked.size === 0}
        >
          清空勾选
        </Button>
        <span className="text-[0.75rem] text-muted-foreground">
          已勾选 {checked.size} 位
          {keyword ? ` · 匹配 ${visible.length} 位` : ` · 共 ${medals.length} 位`}
        </span>
        <div className="ml-auto flex flex-wrap gap-2">
          <Button
            size="sm"
            variant="outline"
            onClick={() => applySelected('whitelist')}
            disabled={checked.size === 0}
          >
            加入白名单
          </Button>
          <Button
            size="sm"
            variant="outline"
            onClick={() => applySelected('blacklist')}
            disabled={checked.size === 0}
          >
            加入黑名单
          </Button>
        </div>
      </div>

      {medalsQuery.isPending ? (
        <Skeleton className="h-48 w-full" />
      ) : medalsQuery.isError ? (
        <EmptyState
          tone="error"
          size="compact"
          title="读取粉丝牌失败"
          description={errorMessage(medalsQuery.error)}
          action={
            <Button size="sm" variant="outline" onClick={() => void medalsQuery.refetch()}>
              <RotateCcw aria-hidden />
              重试
            </Button>
          }
        />
      ) : medals.length === 0 ? (
        <EmptyState
          size="compact"
          title="当前账号没有粉丝牌"
          description="先关注主播并佩戴粉丝牌，再回来选择。"
        />
      ) : visible.length === 0 ? (
        <EmptyState
          size="compact"
          title="没有匹配的主播"
          description="换个主播名或 UID 试试。"
        />
      ) : (
        <>
        <p className="text-[0.71875rem] leading-relaxed text-muted-foreground">
          「已点亮 / 未点亮」是 B 站的粉丝牌状态，与主播是否开播无关；未点亮通常要等开播后点赞维持。
        </p>
        <div className="max-h-80 overflow-y-auto rounded-md border border-border">
          <ul className="divide-y divide-border">
            {visible.map((item) => (
              <li key={item.uid} className="flex items-center gap-3 px-3 py-2">
                <input
                  type="checkbox"
                  checked={checked.has(item.uid)}
                  onChange={() => toggleChecked(item.uid)}
                  aria-label={`选择 ${item.name}`}
                  className="size-4 shrink-0"
                />
                <div className="min-w-0 flex-1">
                  <div className="flex flex-wrap items-center gap-2">
                    <span className="truncate text-[0.8125rem] font-medium text-foreground">
                      {item.name}
                    </span>
                    {whitelistSet.has(item.uid) ? <Badge variant="secondary">白名单</Badge> : null}
                    {blacklistSet.has(item.uid) ? <Badge variant="secondary">黑名单</Badge> : null}
                  </div>
                  <p
                    className="mt-0.5 text-[0.71875rem] text-muted-foreground"
                    title="B 站粉丝牌状态，与主播是否开播无关"
                  >
                    UID {item.uid} · 粉丝牌 Lv.{item.level} · {item.is_lighted ? '已点亮' : '未点亮'}
                  </p>
                </div>
              </li>
            ))}
          </ul>
        </div>
        </>
      )}

      <div className="grid gap-3 sm:grid-cols-2">
        <UidListCard
          title="白名单"
          description="非空时只处理名单内主播；黑名单暂不生效。"
          uids={whitelistUids}
          nameByUid={nameByUid}
          onRemove={(uid) => removeUid('whitelist', uid)}
        />
        <UidListCard
          title="黑名单"
          description="白名单为空时跳过名单内主播。"
          uids={blacklistUids}
          nameByUid={nameByUid}
          onRemove={(uid) => removeUid('blacklist', uid)}
        />
      </div>

      {whitelistUids.length > 0 && blacklistUids.length > 0 ? (
        <p className="rounded-md border border-warning/30 bg-warning/10 px-3 py-2 text-[0.75rem] leading-relaxed text-foreground">
          白名单非空，当前只按白名单筛选；黑名单已保存但暂不生效。
        </p>
      ) : null}

      <p className="text-[0.71875rem] text-muted-foreground">
        修改后点击页面底部「保存设置」生效；上方列出的主播来自所选账号已有的粉丝牌。
      </p>
    </div>
  );
}

interface UidListCardProps {
  title: string;
  description: string;
  uids: readonly string[];
  nameByUid: ReadonlyMap<string, string>;
  onRemove: (uid: string) => void;
}

function UidListCard({ title, description, uids, nameByUid, onRemove }: UidListCardProps) {
  return (
    <section className="rounded-md border border-border bg-secondary/30">
      <header className="border-b border-border px-3 py-2">
        <h3 className="text-pretty text-[0.8125rem] font-medium text-foreground">
          {title} <span className="text-muted-foreground">({uids.length})</span>
        </h3>
        <p className="mt-0.5 text-[0.71875rem] leading-relaxed text-muted-foreground">
          {description}
        </p>
      </header>
      <div className="flex flex-wrap gap-1.5 px-3 py-2">
        {uids.length === 0 ? (
          <span className="text-[0.75rem] text-muted-foreground">未选择主播</span>
        ) : (
          uids.map((uid) => {
            const name = nameByUid.get(uid);
            const label = name ?? `UID ${uid}`;
            return (
              <span
                key={uid}
                className="inline-flex max-w-full items-center gap-1 rounded-full border border-border bg-card px-2 py-0.5 text-[0.71875rem] text-foreground"
              >
                <span
                  className="max-w-[12rem] truncate"
                  title={name ? `${name}（UID ${uid}）` : label}
                >
                  {label}
                </span>
                <button
                  type="button"
                  onClick={() => onRemove(uid)}
                  className="rounded-full p-0.5 text-muted-foreground transition-colors hover:bg-secondary hover:text-foreground"
                  aria-label={`移除 ${label}`}
                >
                  <X aria-hidden className="size-3" />
                </button>
              </span>
            );
          })
        )}
      </div>
    </section>
  );
}
