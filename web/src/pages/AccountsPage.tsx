/** 账号管理页：账号列表、分组筛选、编辑、批量操作与导入。 */

import * as React from 'react';
import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';

import { AddAccountDialog } from '@/components/AddAccountDialog';
import { BulkImportDialog } from '@/components/BulkImportDialog';
import {
  createColumnHelper,
  createPaginatedRowModel,
  rowPaginationFeature,
  rowSelectionFeature,
  tableFeatures,
  useTable,
  type RowSelectionState,
} from '@tanstack/react-table';
import {
  Ban,
  CheckCircle2,
  ChevronLeft,
  ChevronRight,
  Ellipsis,
  FolderPlus,
  Layers,
  Pencil,
  Play,
  Plus,
  RefreshCw,
  Search,
  ShieldAlert,
  Trash2,
  TriangleAlert,
  Upload,
  UserRoundX,
} from 'lucide-react';

import { errorMessage } from '@/api/client';
import { accountsApi, tasksApi } from '@/api/endpoints';
import type { Account, AccountStatus } from '@/api/types';
import { AccountAvatar } from '@/components/AccountAvatar';
import { EmptyState } from '@/components/EmptyState';
import { PageHeader } from '@/components/PageHeader';
import { StatusPill, type StatusTone } from '@/components/StatusPill';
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
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuLabel,
  DropdownMenuSeparator,
  DropdownMenuTrigger,
} from '@/components/ui/dropdown-menu';
import { Input } from '@/components/ui/input';
import { Label } from '@/components/ui/label';
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from '@/components/ui/select';
import { Skeleton } from '@/components/ui/skeleton';
import { Switch } from '@/components/ui/switch';
import { useToast } from '@/hooks/useToast';
import { cn } from '@/lib/utils';
import { formatDateTime, formatRelative } from '@/lib/format';

type AccountRow = Account;

const GROUP_ALL = '__all__';
const GROUP_NONE = '__none__';

const UNGROUPED_LABEL = '未分组';

type AccountRunState = 'disabled' | 'running' | 'never' | AccountStatus;

const RUN_STATE_META: Record<AccountRunState, { label: string; tone: StatusTone; pulse?: boolean }> = {
  disabled: { label: '已禁用', tone: 'neutral' },
  running: { label: '执行中', tone: 'brand', pulse: true },
  never: { label: '等待中', tone: 'neutral' },
  success: { label: '执行成功', tone: 'success' },
  partial: { label: '部分完成', tone: 'warning' },
  failed: { label: '执行失败', tone: 'danger' },
  relogin: { label: '需重新登录', tone: 'warning' },
};

const RUN_STATE_TEXT: Record<StatusTone, string> = {
  success: 'text-success',
  warning: 'text-warning',
  danger: 'text-destructive',
  info: 'text-info',
  neutral: 'text-muted-foreground',
  brand: 'text-brand',
};

function runStateOf(account: AccountRow, runningIds: readonly number[]): AccountRunState {
  if (runningIds.includes(account.id)) return 'running';
  if (!account.enabled) return 'disabled';
  if (!account.last_status) return 'never';
  return account.last_status;
}

function RunStateBadge({ state }: { state: AccountRunState }) {
  const meta = RUN_STATE_META[state];
  return (
    <StatusPill tone={meta.tone} pulse={meta.pulse}>
      {meta.label}
    </StatusPill>
  );
}

function groupOf(account: AccountRow): string {
  const raw = account.group;
  return raw && raw.trim() ? raw.trim() : UNGROUPED_LABEL;
}

// ------------------------------------------------------------------ 表格定义
//
// TanStack Table **v9**：feature 与 row model 在模块级注册，用 `useTable` 驱动。
// 列数组必须过 `helper.columns([...])`：直接写数组会因为 ColumnDefTemplate 逆变报 TS2322。

const features = tableFeatures({
  rowPaginationFeature,
  rowSelectionFeature,
  paginatedRowModel: createPaginatedRowModel(),
});

const helper = createColumnHelper<typeof features, AccountRow>();

const PAGE_SIZE_OPTIONS = [10, 20, 50] as const;

// ------------------------------------------------------------------ 编辑对话框

interface EditDialogProps {
  account: AccountRow | null;
  existingGroups: readonly string[];
  saving: boolean;
  onClose: () => void;
  onSubmit: (patch: { name: string; note: string; group: string }) => void;
}

function EditDialog({ account, existingGroups, saving, onClose, onSubmit }: EditDialogProps) {
  const [name, setName] = React.useState('');
  const [group, setGroup] = React.useState('');
  const [note, setNote] = React.useState('');
  const [touched, setTouched] = React.useState(false);

  // 打开时用当前值初始化（account 变空时不清，避免关闭动画期间内容闪没）
  React.useEffect(() => {
    if (!account) return;
    setName(account.name);
    setGroup(account.group ?? '');
    setNote(account.note);
    setTouched(false);
  }, [account]);

  const trimmedName = name.trim();
  const trimmedGroup = group.trim();
  const nameError =
    touched && trimmedName.length === 0
      ? '昵称不能为空'
      : trimmedName.length > 64
        ? '昵称最多 64 个字符'
        : null;
  const groupError = trimmedGroup.length > 32 ? '分组名最多 32 个字符' : null;
  const noteError = note.length > 200 ? '备注最多 200 个字符' : null;
  const invalid = Boolean(nameError || groupError || noteError);

  return (
    <Dialog open={account !== null} onOpenChange={(open) => (!open && !saving ? onClose() : null)}>
      <DialogContent className="max-w-md">
        <DialogHeader>
          <DialogTitle>编辑账号</DialogTitle>
          <DialogDescription>
            修改昵称、分组与备注。Cookie 无法在此查看或修改；登录失效请重新扫码登录。
          </DialogDescription>
        </DialogHeader>

        <div className="flex flex-col gap-4">
          <div className="flex flex-col gap-1.5">
            <Label htmlFor="edit-name">昵称</Label>
            <Input
              id="edit-name"
              value={name}
              maxLength={64}
              onChange={(event) => {
                setName(event.target.value);
                setTouched(true);
              }}
              aria-invalid={Boolean(nameError)}
              aria-describedby={nameError ? 'edit-name-error' : undefined}
            />
            {nameError ? (
              <p id="edit-name-error" className="text-[0.75rem] text-destructive">
                {nameError}
              </p>
            ) : (
              <p className="text-[0.75rem] text-muted-foreground">最多 64 个字符</p>
            )}
          </div>

          <div className="flex flex-col gap-1.5">
            <Label htmlFor="edit-group">分组</Label>
            <Input
              id="edit-group"
              value={group}
              maxLength={32}
              list="account-group-suggestions"
              placeholder="留空表示未分组，例如「主号」「小号」"
              onChange={(event) => setGroup(event.target.value)}
              aria-invalid={Boolean(groupError)}
            />
            {existingGroups.length > 0 ? (
              <datalist id="account-group-suggestions">
                {existingGroups.map((item) => (
                  <option key={item} value={item} />
                ))}
              </datalist>
            ) : null}
            {groupError ? (
              <p className="text-[0.75rem] text-destructive">{groupError}</p>
            ) : (
              <p className="tabular-nums text-[0.75rem] text-muted-foreground">
                {trimmedGroup.length} / 32（清空即移出分组）
              </p>
            )}
          </div>

          <div className="flex flex-col gap-1.5">
            <Label htmlFor="edit-note">备注</Label>
            <Input
              id="edit-note"
              value={note}
              maxLength={200}
              placeholder="可选，例如「小号 · 只看番」"
              onChange={(event) => setNote(event.target.value)}
              aria-invalid={Boolean(noteError)}
            />
            {noteError ? (
              <p className="text-[0.75rem] text-destructive">{noteError}</p>
            ) : (
              <p className="tabular-nums text-[0.75rem] text-muted-foreground">{note.length} / 200</p>
            )}
          </div>

          <div className="flex items-center gap-2 rounded-md border border-border bg-secondary/60 px-3 py-2">
            <ShieldAlert aria-hidden className="size-4 shrink-0 text-subtle-foreground" />
            <p className="text-[0.75rem] text-muted-foreground">
              凭据加密存储，任何页面与日志都不会显示 Cookie / Token 明文。
            </p>
          </div>
        </div>

        <DialogFooter>
          <Button variant="outline" onClick={onClose} disabled={saving}>
            取消
          </Button>
          <Button
            onClick={() => {
              if (saving) return;
              setTouched(true);
              if (invalid) return;
              onSubmit({ name: trimmedName, group: trimmedGroup, note: note.trim() });
            }}
            loading={saving}
            disabled={invalid}
          >
            保存
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}

// ------------------------------------------------------------------ 页面

export default function AccountsPage() {
  const { toast } = useToast();
  const queryClient = useQueryClient();

  const [search, setSearch] = React.useState('');
  const [groupFilter, setGroupFilter] = React.useState<string>(GROUP_ALL);
  const [stateFilter, setStateFilter] = React.useState<'all' | 'enabled' | 'disabled'>('all');
  const [busyId, setBusyId] = React.useState<number | null>(null);
  const [editing, setEditing] = React.useState<AccountRow | null>(null);
  const [deleting, setDeleting] = React.useState<AccountRow | null>(null);
  const [deleteConfirmText, setDeleteConfirmText] = React.useState('');
  const [pagination, setPagination] = React.useState({ pageIndex: 0, pageSize: 20 });
  const [rowSelection, setRowSelection] = React.useState<RowSelectionState>({});
  const [addOpen, setAddOpen] = React.useState(false);
  const [importOpen, setImportOpen] = React.useState(false);

  const accountsQuery = useQuery({
    queryKey: ['accounts'],
    queryFn: ({ signal }) => accountsApi.list(signal),
    refetchInterval: 20_000,
  });

  const statusQuery = useQuery({
    queryKey: ['tasks', 'status'],
    queryFn: ({ signal }) => tasksApi.status(signal),
    refetchInterval: 10_000,
  });

  const accounts: AccountRow[] = accountsQuery.data ?? [];
  const runningIds = React.useMemo(
    () => statusQuery.data?.scheduler.running_accounts ?? [],
    [statusQuery.data],
  );

  const invalidate = React.useCallback(() => {
    void queryClient.invalidateQueries({ queryKey: ['accounts'] });
    void queryClient.invalidateQueries({ queryKey: ['tasks', 'status'] });
    void queryClient.invalidateQueries({ queryKey: ['scheduler', 'running'] });
  }, [queryClient]);

  // ---------------------------------------------------------------- 变更

  const patchMutation = useMutation({
    mutationFn: ({
      id,
      patch,
    }: {
      id: number;
      patch: { name?: string; note?: string; group?: string; enabled?: boolean };
    }) =>
      accountsApi.update(id, patch),
    onSuccess: () => invalidate(),
  });

  const deleteMutation = useMutation({
    mutationFn: (id: number) => accountsApi.remove(id),
    onSuccess: () => invalidate(),
  });

  const runMutation = useMutation({
    mutationFn: (id: number) => accountsApi.run(id),
  });

  const handleToggleEnabled = React.useCallback(
    async (account: AccountRow, enabled: boolean) => {
      setBusyId(account.id);
      try {
        const result = await patchMutation.mutateAsync({ id: account.id, patch: { enabled } });
        const actual = result.account.enabled;
        toast.success(actual ? `已启用「${account.name}」` : `已禁用「${account.name}」`);
      } catch (error) {
        toast.error(error);
      } finally {
        setBusyId(null);
      }
    },
    [patchMutation, toast],
  );

  const handleRun = React.useCallback(
    async (account: AccountRow) => {
      setBusyId(account.id);
      const id = toast.loading(`正在启动「${account.name}」…`);
      try {
        const result = await runMutation.mutateAsync(account.id);
        // 后端「已在运行」「账号已禁用」也回 200，必须看 accepted
        const accepted = 'accepted' in result ? result.accepted : false;
        const message = 'message' in result ? result.message : '';
        if (accepted) {
          toast.update(id, {
            variant: 'success',
            title: `已开始执行「${account.name}」`,
            description: '结果以后端返回为准，可在执行日志查看',
          });
          void statusQuery.refetch();
        } else {
          toast.update(id, {
            variant: 'info',
            title: '未启动',
            description: message || '该账号可能已在运行或已被禁用',
          });
        }
      } catch (error) {
        toast.dismiss(id);
        toast.error(error);
      } finally {
        setBusyId(null);
      }
    },
    [runMutation, statusQuery, toast],
  );

  const handleEditSubmit = React.useCallback(
    async (patch: { name: string; group: string; note: string }) => {
      if (!editing) return;
      try {
        await patchMutation.mutateAsync({ id: editing.id, patch });
        toast.success('账号信息已保存');
        setEditing(null);
      } catch (error) {
        toast.error(error);
      }
    },
    [editing, patchMutation, toast],
  );

  const handleDelete = React.useCallback(async () => {
    if (!deleting) return;
    try {
      await deleteMutation.mutateAsync(deleting.id);
      toast.success(`已删除「${deleting.name}」`);
      setDeleting(null);
      setDeleteConfirmText('');
    } catch (error) {
      toast.error(error);
    }
  }, [deleteMutation, deleting, toast]);

  // 批量操作：逐条 PATCH，统计成功/失败
  const handleBulkEnabled = React.useCallback(
    async (enabled: boolean) => {
      const targets = accounts.filter((item) => rowSelection[String(item.id)] === true);
      if (targets.length === 0) return;
      const id = toast.loading(
        enabled ? `正在启用 ${targets.length} 个账号…` : `正在禁用 ${targets.length} 个账号…`,
      );
      let ok = 0;
      let failed = 0;
      for (const account of targets) {
        try {
          await accountsApi.update(account.id, { enabled });
          ok += 1;
        } catch {
          failed += 1;
        }
      }
      invalidate();
      if (failed === 0) {
        toast.update(id, {
          variant: 'success',
          title: `已${enabled ? '启用' : '禁用'} ${ok} 个账号`,
        });
      } else {
        toast.update(id, {
          variant: 'error',
          title: `${ok} 个成功，${failed} 个失败`,
          description: '失败的账号请重试，或查看执行日志',
        });
      }
      setRowSelection({});
    },
    [accounts, invalidate, rowSelection, toast],
  );

  const handleBulkRun = React.useCallback(async () => {
    const targets = accounts.filter(
      (item) => rowSelection[String(item.id)] === true && item.enabled,
    );
    if (targets.length === 0) {
      toast.info('选中的账号都未启用', { description: '请先启用，再执行' });
      return;
    }
    const id = toast.loading(`正在提交 ${targets.length} 个账号…`);
    let ok = 0;
    let rejected = 0;
    for (const account of targets) {
      try {
        const result = await accountsApi.run(account.id);
        if ('accepted' in result && result.accepted) ok += 1;
        else rejected += 1;
      } catch {
        rejected += 1;
      }
    }
    void statusQuery.refetch();
    toast.update(id, {
      variant: rejected === 0 ? 'success' : 'info',
      title: `已提交 ${ok} 个账号`,
      description: rejected > 0 ? `${rejected} 个未启动（已在运行或已禁用）` : undefined,
    });
    setRowSelection({});
  }, [accounts, rowSelection, statusQuery, toast]);

  // ---------------------------------------------------------------- 筛选 + 表格

  const groupOptions = React.useMemo(() => {
    const set = new Set<string>();
    let hasUngrouped = false;
    for (const account of accounts) {
      const group = groupOf(account);
      if (group === UNGROUPED_LABEL) hasUngrouped = true;
      else set.add(group);
    }
    return { names: Array.from(set).sort(), hasUngrouped };
  }, [accounts]);

  const filteredAccounts = React.useMemo(() => {
    const keyword = search.trim().toLowerCase();
    return accounts.filter((account) => {
      if (stateFilter === 'enabled' && !account.enabled) return false;
      if (stateFilter === 'disabled' && account.enabled) return false;
      if (groupFilter === GROUP_NONE && groupOf(account) !== UNGROUPED_LABEL) return false;
      if (
        groupFilter !== GROUP_ALL &&
        groupFilter !== GROUP_NONE &&
        groupOf(account) !== groupFilter
      ) {
        return false;
      }
      if (!keyword) return true;
      return (
        account.name.toLowerCase().includes(keyword) ||
        account.uid.toLowerCase().includes(keyword) ||
        account.note.toLowerCase().includes(keyword) ||
        groupOf(account).toLowerCase().includes(keyword)
      );
    });
  }, [accounts, groupFilter, search, stateFilter]);

  const columns = React.useMemo(
    () =>
      helper.columns([
        helper.display({
          id: 'select',
          header: () => null,
          cell: () => null,
        }),
      ]),
    [],
  );

  React.useEffect(() => {
    setPagination((previous) => ({ ...previous, pageIndex: 0 }));
  }, [search, groupFilter, stateFilter]);
  const maxPageIndex = Math.max(
    0,
    Math.ceil(filteredAccounts.length / pagination.pageSize) - 1,
  );
  const pageIndex = Math.min(pagination.pageIndex, maxPageIndex);

  const table = useTable({
    features,
    columns,
    data: filteredAccounts,
    getRowId: (row) => String(row.id),
    state: { pagination: { ...pagination, pageIndex }, rowSelection },
    onPaginationChange: setPagination,
    onRowSelectionChange: setRowSelection,
    enableRowSelection: true,
  });

  const pageRows = table.getRowModel().rows;
  const selectedIds = table.getSelectedRowIds();
  const selectedCount = selectedIds.length;
  const total = filteredAccounts.length;
  const pageCount = Math.max(1, table.getPageCount());
  const rangeStart = total === 0 ? 0 : pageIndex * pagination.pageSize + 1;
  const rangeEnd = Math.min(total, (pageIndex + 1) * pagination.pageSize);

  const stats = React.useMemo(() => {
    const enabled = accounts.filter((item) => item.enabled);
    return {
      total: accounts.length,
      enabled: enabled.length,
      disabled: accounts.length - enabled.length,
      problems: enabled.filter(
        (item) => item.last_status === 'failed' || item.last_status === 'relogin',
      ).length,
    };
  }, [accounts]);

  const renderStateFilterTabs = (compact = false) => (
    <div
      className={cn(
        'flex items-center gap-1 rounded-lg border border-border p-0.5',
        compact && 'flex-1',
      )}
    >
      {(
        [
          { value: 'all', label: '全部' },
          { value: 'enabled', label: '已启用' },
          { value: 'disabled', label: '已禁用' },
        ] as const
      ).map((option) => (
        <button
          key={option.value}
          type="button"
          onClick={() => setStateFilter(option.value)}
          aria-pressed={stateFilter === option.value}
          className={cn(
            'rounded-md px-2.5 py-1 text-[0.78125rem] font-medium transition-colors duration-150',
            compact && 'flex-1 text-center',
            stateFilter === option.value
              ? 'bg-brand-muted text-brand'
              : 'text-muted-foreground hover:bg-secondary hover:text-foreground',
          )}
        >
          {option.label}
        </button>
      ))}
    </div>
  );

  const renderGroupFilterMenu = (compact = false) => (
    <DropdownMenu>
      <DropdownMenuTrigger asChild>
        <Button
          variant="outline"
          size="sm"
          className={cn('h-9', compact && 'max-w-[9.5rem] shrink-0')}
        >
          <Layers aria-hidden />
          <span className="min-w-0 truncate">
            {groupFilter === GROUP_ALL
              ? '全部分组'
              : groupFilter === GROUP_NONE
                ? UNGROUPED_LABEL
                : groupFilter}
          </span>
        </Button>
      </DropdownMenuTrigger>
      <DropdownMenuContent align="end" className="min-w-[10rem]">
        <DropdownMenuLabel>按分组筛选</DropdownMenuLabel>
        <DropdownMenuItem
          onSelect={() => setGroupFilter(GROUP_ALL)}
          className={cn(
            groupFilter === GROUP_ALL &&
              'bg-brand-muted text-brand focus:bg-brand-muted focus:text-brand',
          )}
        >
          <span className="flex-1">全部分组</span>
          {groupFilter === GROUP_ALL ? (
            <span className="size-1.5 shrink-0 rounded-full bg-brand" aria-hidden />
          ) : null}
        </DropdownMenuItem>
        {groupOptions.names.map((name) => (
          <DropdownMenuItem
            key={name}
            onSelect={() => setGroupFilter(name)}
            className={cn(
              groupFilter === name &&
                'bg-brand-muted text-brand focus:bg-brand-muted focus:text-brand',
            )}
          >
            <Layers aria-hidden />
            <span className="min-w-0 flex-1 truncate">{name}</span>
            {groupFilter === name ? (
              <span className="size-1.5 shrink-0 rounded-full bg-brand" aria-hidden />
            ) : null}
          </DropdownMenuItem>
        ))}
        {groupOptions.hasUngrouped ? (
          <>
            <DropdownMenuSeparator />
            <DropdownMenuItem
              onSelect={() => setGroupFilter(GROUP_NONE)}
              className={cn(
                groupFilter === GROUP_NONE &&
                  'bg-brand-muted text-brand focus:bg-brand-muted focus:text-brand',
              )}
            >
              <FolderPlus aria-hidden />
              <span className="min-w-0 flex-1 truncate">{UNGROUPED_LABEL}</span>
              {groupFilter === GROUP_NONE ? (
                <span className="size-1.5 shrink-0 rounded-full bg-brand" aria-hidden />
              ) : null}
            </DropdownMenuItem>
          </>
        ) : null}
      </DropdownMenuContent>
    </DropdownMenu>
  );

  const renderPagination = (compact = false) => (
    <div
      className={cn(
        'flex items-center justify-between gap-2',
        compact ? 'px-3 py-2' : 'flex-wrap gap-3 px-4 py-2.5',
      )}
    >
      <p
        className={cn(
          'tabular-nums text-[0.75rem] text-muted-foreground',
          compact && 'min-w-0 truncate',
        )}
      >
        {total === 0
          ? '无结果'
          : compact
            ? `${rangeStart}–${rangeEnd} / 共 ${total}`
            : `显示 ${rangeStart}–${rangeEnd}，共 ${total} 个账号`}
        {selectedCount > 0 ? ` · 已选 ${selectedCount}` : ''}
      </p>
      <div className="flex shrink-0 items-center gap-1.5">
        {compact ? null : (
          <div className="flex items-center gap-1.5 text-[0.75rem] text-muted-foreground">
            <span>每页</span>
            <Select
              value={String(pagination.pageSize)}
              onValueChange={(value) =>
                setPagination({ pageIndex: 0, pageSize: Number(value) })
              }
            >
              <SelectTrigger
                aria-label="每页条数"
                className="h-7 w-auto min-w-[4rem] rounded-md px-1.5 text-[0.75rem]"
              >
                <SelectValue />
              </SelectTrigger>
              <SelectContent>
                {PAGE_SIZE_OPTIONS.map((size) => (
                  <SelectItem key={size} value={String(size)}>
                    {size}
                  </SelectItem>
                ))}
              </SelectContent>
            </Select>
          </div>
        )}
        <div className="flex items-center gap-1">
          <Button
            size={compact ? 'icon' : 'icon-sm'}
            variant="outline"
            aria-label="上一页"
            disabled={pageIndex <= 0}
            onClick={() => table.setPageIndex(pageIndex - 1)}
          >
            <ChevronLeft aria-hidden />
          </Button>
          <span className="tabular-nums min-w-14 text-center text-[0.75rem] text-muted-foreground">
            {pageIndex + 1} / {pageCount}
          </span>
          <Button
            size={compact ? 'icon' : 'icon-sm'}
            variant="outline"
            aria-label="下一页"
            disabled={pageIndex >= pageCount - 1}
            onClick={() => table.setPageIndex(pageIndex + 1)}
          >
            <ChevronRight aria-hidden />
          </Button>
        </div>
      </div>
    </div>
  );

  const renderBulkBar = (compact = false) => {
    if (selectedCount === 0) return null;
    return (
      <div
        className={cn(
          'flex flex-wrap items-center gap-2 rounded-md border border-brand/30 bg-brand-muted',
          compact ? 'rounded-lg px-2.5 py-2' : 'px-3 py-2',
        )}
      >
        <span className="text-[0.75rem] font-medium text-foreground">
          已选 <span className="tabular-nums text-brand">{selectedCount}</span>
          {compact ? '' : ' 个账号'}
        </span>
        <div className={cn('ml-auto flex flex-wrap items-center', compact ? 'gap-1' : 'gap-1.5')}>
          <Button
            size="sm"
            variant="outline"
            className={compact ? 'h-8 px-2' : undefined}
            onClick={() => void handleBulkRun()}
          >
            <Play aria-hidden />
            {compact ? '执行' : '批量执行'}
          </Button>
          <Button
            size="sm"
            variant="outline"
            className={compact ? 'h-8 px-2' : undefined}
            onClick={() => void handleBulkEnabled(true)}
          >
            <CheckCircle2 aria-hidden />
            启用
          </Button>
          <Button
            size="sm"
            variant="outline"
            className={compact ? 'h-8 px-2' : undefined}
            onClick={() => void handleBulkEnabled(false)}
          >
            <Ban aria-hidden />
            禁用
          </Button>
          <Button
            size="sm"
            variant="ghost"
            className={compact ? 'h-8 px-2' : undefined}
            onClick={() => setRowSelection({})}
          >
            {compact ? '取消' : '取消选择'}
          </Button>
        </div>
      </div>
    );
  };

  // ---------------------------------------------------------------- 渲染

  const loading = accountsQuery.isPending && accounts.length === 0;

  return (
    <div className="flex flex-col gap-3 md:gap-5">
      {/* 移动端：单行标题与主操作 */}
      <div className="flex items-center justify-between gap-3 md:hidden">
        <h1 className="text-pretty truncate text-[1.125rem] font-semibold tracking-tight text-foreground">
          账号管理
        </h1>
        <div className="flex items-center gap-1.5">
          <Button
            variant="outline"
            size="icon"
            aria-label="刷新账号"
            loading={accountsQuery.isFetching}
            onClick={() => void accountsQuery.refetch()}
          >
            <RefreshCw aria-hidden />
          </Button>
          <Button
            variant="outline"
            size="icon"
            aria-label="批量导入账号"
            onClick={() => setImportOpen(true)}
          >
            <Upload aria-hidden />
          </Button>
          <Button size="sm" className="h-9" onClick={() => setAddOpen(true)}>
            <Plus aria-hidden />
            添加
          </Button>
        </div>
      </div>

      <div className="hidden md:block">
        <PageHeader
          title="账号管理"
          description="管理已登录账号、分组与每日任务执行状态"
          actions={
            <>
              <Button
                variant="outline"
                onClick={() => void accountsQuery.refetch()}
                loading={accountsQuery.isFetching}
              >
                <RefreshCw aria-hidden />
                刷新
              </Button>
              <Button variant="outline" onClick={() => setImportOpen(true)}>
                <Upload aria-hidden />
                批量导入
              </Button>
              <Button onClick={() => setAddOpen(true)}>
                <Plus aria-hidden />
                添加账号
              </Button>
            </>
          }
        />
      </div>

      {loading ? (
        <div className="grid grid-cols-4 divide-x divide-border rounded-md border border-border bg-card py-[9px] md:hidden">
          {Array.from({ length: 4 }, (_, index) => (
            <div key={index} className="flex flex-col items-center gap-1 px-1">
              <Skeleton className="h-3 w-8" />
              <Skeleton className="h-5 w-6" />
            </div>
          ))}
        </div>
      ) : (
        <div className="grid grid-cols-4 divide-x divide-border rounded-md border border-border bg-card py-[9px] md:hidden">
          {[
            { label: '总数', value: stats.total, tone: 'text-foreground' },
            {
              label: '正常',
              value: stats.enabled,
              tone: stats.enabled > 0 ? 'text-success' : 'text-foreground',
            },
            {
              label: '异常',
              value: stats.problems,
              tone: stats.problems > 0 ? 'text-warning' : 'text-foreground',
            },
            {
              label: '运行中',
              value: runningIds.length,
              tone: runningIds.length > 0 ? 'text-brand' : 'text-foreground',
            },
          ].map((item) => (
            <div key={item.label} className="flex min-w-0 flex-col items-center gap-0.5 px-1">
              <span className="text-[0.6875rem] text-muted-foreground">{item.label}</span>
              <span className={cn('tabular-nums text-[1.125rem] font-semibold leading-tight', item.tone)}>
                {item.value}
              </span>
            </div>
          ))}
        </div>
      )}

      {/* 移动端：搜索、状态、分组与批量操作 */}
      <div className="flex flex-col gap-2.5 md:hidden">
        <div className="relative">
          <Search
            aria-hidden
            className="pointer-events-none absolute left-2.5 top-1/2 size-3.5 -translate-y-1/2 text-subtle-foreground"
          />
          <Input
            value={search}
            onChange={(event) => setSearch(event.target.value)}
            placeholder="搜索昵称、UID、备注或分组"
            aria-label="搜索账号"
            className="h-9 pl-8"
          />
        </div>
        <div className="flex items-center gap-2">
          {renderStateFilterTabs(true)}
          {renderGroupFilterMenu(true)}
        </div>
        {renderBulkBar(true)}
      </div>

      {/* 桌面端工具条 */}
      <div className="hidden flex-col gap-3 rounded-lg border border-border bg-card px-4 py-3 md:flex">
        <div className="flex flex-wrap items-center gap-2">
          <div className="relative w-full sm:min-w-[12rem] sm:flex-1 sm:max-w-[21.25rem]">
            <Search
              aria-hidden
              className="pointer-events-none absolute left-2.5 top-1/2 size-3.5 -translate-y-1/2 text-subtle-foreground"
            />
            <Input
              value={search}
              onChange={(event) => setSearch(event.target.value)}
              placeholder="搜索昵称、UID、备注或分组"
              aria-label="搜索账号"
              className="h-9 pl-8"
            />
          </div>
          {renderStateFilterTabs()}
          {renderGroupFilterMenu()}
        </div>
        {renderBulkBar()}
      </div>

      {/* 表格 / 状态 */}
      {accountsQuery.error && accounts.length === 0 ? (
        <EmptyState
          tone="error"
          icon={TriangleAlert}
          title="账号列表加载失败"
          description={errorMessage(accountsQuery.error)}
          action={
            <Button onClick={() => void accountsQuery.refetch()} loading={accountsQuery.isFetching}>
              <RefreshCw aria-hidden />
              重试
            </Button>
          }
        />
      ) : loading ? (
        <div className="overflow-hidden rounded-lg border border-border bg-card">
          <div className="border-b border-border px-4 py-3">
            <Skeleton className="h-3.5 w-40" />
          </div>
          {Array.from({ length: 6 }, (_, index) => (
            <div key={index} className="flex items-center gap-3 border-b border-border px-4 py-3.5">
              <Skeleton className="size-8 rounded-full" />
              <Skeleton className="h-3.5 w-28" />
              <Skeleton className="ml-auto h-3.5 w-20" />
            </div>
          ))}
        </div>
      ) : accounts.length === 0 ? (
        <EmptyState
          icon={UserRoundX}
          tone="brand"
          title="还没有账号"
          description="扫码登录或粘贴 Cookie 添加第一个账号，之后就能在这里批量管理与执行。"
          action={
            <Button onClick={() => setAddOpen(true)}>
              <Plus aria-hidden />
              添加账号
            </Button>
          }
        />
      ) : filteredAccounts.length === 0 ? (
        <EmptyState
          icon={Search}
          title="没有匹配的账号"
          description="换个关键词，或清空筛选条件后再试。"
          action={
            <Button
              variant="outline"
              onClick={() => {
                setSearch('');
                setGroupFilter(GROUP_ALL);
                setStateFilter('all');
              }}
            >
              清空筛选
            </Button>
          }
        />
      ) : (
        <>
        <div className="flex flex-col gap-2.5 md:hidden">
          {pageRows.map((row) => {
            const account = row.original;
            const state = runStateOf(account, runningIds);
            const group = groupOf(account);
            const isBusy = busyId === account.id;
            const isRunning = runningIds.includes(account.id);
            const selected = row.getIsSelected();
            return (
              <div
                key={row.id}
                className={cn(
                  'rounded-md border border-border bg-card p-3 transition-colors',
                  selected && 'border-brand/40 bg-brand-muted',
                  !account.enabled && !selected && 'opacity-75',
                )}
              >
                <div className="flex items-center gap-2.5">
                  <input
                    type="checkbox"
                    checked={selected}
                    onChange={row.getToggleSelectedHandler()}
                    aria-label={`选择 ${account.name}`}
                    className="size-3.5 shrink-0 cursor-pointer rounded border-border accent-brand"
                  />
                  <AccountAvatar
                    name={account.name}
                    face={account.face}
                    seed={account.id}
                    size="sm"
                  />
                  <div className="min-w-0 flex-1">
                    <div className="flex min-w-0 items-center gap-1.5">
                      <span className="truncate text-[0.84375rem] font-semibold text-foreground">
                        {account.name}
                      </span>
                      <Badge
                        variant="secondary"
                        className="max-w-[92px] shrink-0 truncate text-[0.65625rem]"
                      >
                        {group}
                      </Badge>
                    </div>
                    <p
                      className="mt-0.5 truncate text-[0.6875rem] text-muted-foreground"
                      title={account.last_run_at ? formatDateTime(account.last_run_at) : undefined}
                    >
                      UID {account.uid || '—'}
                      {account.last_run_at ? ` · ${formatRelative(account.last_run_at)}` : ''}
                    </p>
                    {account.note ? (
                      <p className="mt-0.5 truncate text-[0.6875rem] text-muted-foreground">
                        {account.note}
                      </p>
                    ) : null}
                  </div>
                  <Switch
                    className="shrink-0"
                    checked={account.enabled}
                    disabled={isBusy}
                    onCheckedChange={(value) => void handleToggleEnabled(account, value)}
                    aria-label={account.enabled ? `禁用 ${account.name}` : `启用 ${account.name}`}
                  />
                </div>

                <div className="mt-2 flex items-center justify-between gap-2">
                  <span
                    className={cn(
                      'inline-flex items-center gap-1.5 text-[0.71875rem] font-medium',
                      RUN_STATE_TEXT[RUN_STATE_META[state].tone],
                    )}
                  >
                    <span aria-hidden className="size-1.5 rounded-full bg-current" />
                    {RUN_STATE_META[state].label}
                  </span>
                  <div className="flex items-center gap-0.5">
                    <Button
                      size="sm"
                      variant="outline"
                      className="h-8"
                      disabled={!account.enabled || isRunning || isBusy}
                      loading={isBusy}
                      onClick={() => void handleRun(account)}
                    >
                      <Play className="size-3.5" aria-hidden />
                      执行
                    </Button>
                    <Button
                      size="icon"
                      variant="ghost"
                      className="size-8"
                      onClick={() => setEditing(account)}
                      aria-label={`编辑 ${account.name}`}
                    >
                      <Pencil className="size-4" aria-hidden />
                    </Button>
                    <Button
                      size="icon"
                      variant="ghost"
                      className="size-8 text-destructive hover:text-destructive"
                      onClick={() => {
                        setDeleteConfirmText('');
                        setDeleting(account);
                      }}
                      aria-label={`删除 ${account.name}`}
                    >
                      <Trash2 className="size-4" aria-hidden />
                    </Button>
                  </div>
                </div>
              </div>
            );
          })}
          <div className="rounded-md border border-border bg-card">
            {renderPagination(true)}
          </div>
        </div>

        <div className="hidden flex-col gap-3 md:flex">
          <div className="flex flex-col gap-3">
            {pageRows.map((row) => {
              const account = row.original;
              const state = runStateOf(account, runningIds);
              const group = groupOf(account);
              const isBusy = busyId === account.id;
              const isRunning = runningIds.includes(account.id);
              const selected = row.getIsSelected();
              return (
                <article
                  key={row.id}
                  className={cn(
                    'flex items-center gap-3.5 rounded-lg border border-border bg-card px-[18px] py-3 transition-colors',
                    selected && 'border-brand/40 bg-brand-muted',
                    !account.enabled && !selected && 'opacity-75',
                  )}
                >
                  <input
                    type="checkbox"
                    checked={selected}
                    onChange={row.getToggleSelectedHandler()}
                    aria-label={`选择 ${account.name}`}
                    className="size-[15px] shrink-0 cursor-pointer rounded border-border accent-brand"
                  />
                  <AccountAvatar
                    name={account.name}
                    face={account.face}
                    seed={account.id}
                    size="md"
                  />
                  <div className="min-w-0 flex-1">
                    <div className="flex min-w-0 items-center gap-2">
                      <span className="truncate text-[0.84375rem] font-semibold text-foreground">
                        {account.name}
                      </span>
                      <Badge
                        variant="secondary"
                        className="max-w-[7rem] shrink-0 truncate text-[0.6875rem]"
                      >
                        {group}
                      </Badge>
                    </div>
                    <div className="mt-1 flex flex-wrap items-center gap-2.5">
                      <span className="tabular-nums text-[0.71875rem] text-muted-foreground">
                        UID {account.uid || '—'}
                      </span>
                      <RunStateBadge state={state} />
                    </div>
                    <div className="mt-1 flex flex-wrap items-center gap-x-2.5 gap-y-1">
                      <span className="text-[0.75rem] text-foreground">
                        {account.last_run_at ? formatRelative(account.last_run_at) : '尚未执行'}
                      </span>
                      {account.last_run_at ? (
                        <span
                          className="tabular-nums font-mono text-[0.6875rem] text-muted-foreground"
                          title={formatDateTime(account.last_run_at)}
                        >
                          {formatDateTime(account.last_run_at)}
                        </span>
                      ) : null}
                      {account.last_message || account.note ? (
                        <span className="min-w-0 truncate text-[0.71875rem] text-muted-foreground">
                          {account.last_message || account.note}
                        </span>
                      ) : null}
                    </div>
                  </div>
                  <div className="ml-auto flex shrink-0 items-center gap-3">
                    <Switch
                      className="shrink-0"
                      checked={account.enabled}
                      disabled={isBusy}
                      onCheckedChange={(value) => void handleToggleEnabled(account, value)}
                      aria-label={account.enabled ? `禁用 ${account.name}` : `启用 ${account.name}`}
                    />
                    <DropdownMenu>
                    <DropdownMenuTrigger asChild>
                      <Button
                        variant="ghost"
                        size="icon-sm"
                        aria-label={`${account.name} 的操作菜单`}
                      >
                        <Ellipsis aria-hidden />
                      </Button>
                    </DropdownMenuTrigger>
                    <DropdownMenuContent align="end" className="min-w-[11rem]">
                      <DropdownMenuLabel>{account.name}</DropdownMenuLabel>
                      <DropdownMenuItem
                        disabled={!account.enabled || isRunning}
                        onSelect={() => void handleRun(account)}
                      >
                        <Play aria-hidden />
                        {isRunning ? '正在执行' : '立即执行'}
                      </DropdownMenuItem>
                      <DropdownMenuItem onSelect={() => setEditing(account)}>
                        <Pencil aria-hidden />
                        编辑备注
                      </DropdownMenuItem>
                      <DropdownMenuSeparator />
                      <DropdownMenuItem
                        className="text-destructive focus:text-destructive"
                        onSelect={() => {
                          setDeleteConfirmText('');
                          setDeleting(account);
                        }}
                      >
                        <Trash2 aria-hidden />
                        删除账号
                      </DropdownMenuItem>
                    </DropdownMenuContent>
                  </DropdownMenu>
                  </div>
                </article>
              );
            })}
          </div>
          <div className="rounded-lg border border-border bg-card">{renderPagination()}</div>
        </div>
        </>
      )}

      <p className="flex items-center gap-1.5 text-[0.75rem] text-subtle-foreground">
        <ShieldAlert aria-hidden className="size-3.5" />
        凭据以 AEAD 加密存储，页面与日志不会显示 Cookie / Token 明文；执行结果一律以后端返回为准。
      </p>

      <EditDialog
        account={editing}
        existingGroups={groupOptions.names}
        saving={patchMutation.isPending}
        onClose={() => setEditing(null)}
        onSubmit={(patch) => void handleEditSubmit(patch)}
      />

      {/* 删除确认：要求手输昵称，避免误删 */}
      <Dialog
        open={deleting !== null}
        onOpenChange={(open) => {
          if (!open && !deleteMutation.isPending) {
            setDeleting(null);
            setDeleteConfirmText('');
          }
        }}
      >
        <DialogContent className="max-w-md">
          <DialogHeader>
            <DialogTitle className="flex items-center gap-2 text-destructive">
              <TriangleAlert aria-hidden className="size-4" />
              删除账号
            </DialogTitle>
            <DialogDescription>
              该账号的加密凭据与执行记录会一并清除，**操作不可撤销**。
              如需保留，请改为「禁用」。
            </DialogDescription>
          </DialogHeader>

          <div className="flex flex-col gap-1.5">
            <Label htmlFor="delete-confirm">
              输入昵称 <span className="font-mono text-foreground">{deleting?.name}</span> 以确认
            </Label>
            <Input
              id="delete-confirm"
              value={deleteConfirmText}
              onChange={(event) => setDeleteConfirmText(event.target.value)}
              placeholder={deleting?.name ?? ''}
              autoComplete="off"
              spellCheck={false}
            />
          </div>

          <DialogFooter>
            <Button
              variant="outline"
              onClick={() => {
                setDeleting(null);
                setDeleteConfirmText('');
              }}
              disabled={deleteMutation.isPending}
            >
              取消
            </Button>
            <Button
              variant="destructive"
              onClick={() => void handleDelete()}
              loading={deleteMutation.isPending}
              disabled={deleteConfirmText.trim() !== (deleting?.name ?? '')}
            >
              <Trash2 aria-hidden />
              确认删除
            </Button>
          </DialogFooter>
        </DialogContent>
      </Dialog>

      {/* 已有数据但刷新失败：保留旧数据，顶部轻提示而不是整页报错 */}
      {accountsQuery.error && accounts.length > 0 ? (
        <div className="flex flex-wrap items-center gap-2 rounded-md border border-warning/30 bg-warning/5 px-3 py-2">
          <TriangleAlert aria-hidden className="size-3.5 shrink-0 text-warning" />
          <p className="text-[0.75rem] text-muted-foreground">
            刷新失败，当前显示的是上一次的数据：{errorMessage(accountsQuery.error)}
          </p>
          <Button
            size="sm"
            variant="ghost"
            className="ml-auto"
            onClick={() => void accountsQuery.refetch()}
          >
            重试
          </Button>
        </div>
      ) : null}

      <AddAccountDialog
        open={addOpen}
        onOpenChange={setAddOpen}
        onAdded={invalidate}
      />

      <BulkImportDialog
        open={importOpen}
        onOpenChange={setImportOpen}
        onImported={invalidate}
      />
    </div>
  );
}
