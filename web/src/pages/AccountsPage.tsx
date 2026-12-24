/** 账号管理页：账号列表、分组筛选、编辑、批量操作与导入。 */

import * as React from 'react';
import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';

import { AddAccountDialog } from '@/components/AddAccountDialog';
import { BulkImportDialog } from '@/components/BulkImportDialog';
import {
  columnFilteringFeature,
  createColumnHelper,
  createFilteredRowModel,
  createPaginatedRowModel,
  createSortedRowModel,
  filterFn_includesString,
  rowPaginationFeature,
  rowSelectionFeature,
  rowSortingFeature,
  sortFn_alphanumeric,
  sortFn_basic,
  tableFeatures,
  useTable,
  type RowSelectionState,
  type SortingState,
} from '@tanstack/react-table';
import {
  ArrowDown,
  ArrowUp,
  ArrowUpDown,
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
  Users,
} from 'lucide-react';

import { errorMessage } from '@/api/client';
import { accountsApi, tasksApi } from '@/api/endpoints';
import type { Account, AccountStatus } from '@/api/types';
import { AccountAvatar } from '@/components/AccountAvatar';
import { EmptyState } from '@/components/EmptyState';
import { PageHeader } from '@/components/PageHeader';
import { StatCard, StatGrid } from '@/components/StatCard';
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

const RUN_STATE_META: Record<
  AccountRunState,
  { label: string; variant: 'secondary' | 'outline' | 'success' | 'warning' | 'destructive' | 'default'; dot: string }
> = {
  disabled: { label: '已禁用', variant: 'secondary', dot: 'bg-subtle-foreground' },
  running: { label: '执行中', variant: 'default', dot: 'bg-brand' },
  never: { label: '等待中', variant: 'outline', dot: 'bg-subtle-foreground' },
  success: { label: '执行成功', variant: 'success', dot: 'bg-success' },
  partial: { label: '部分完成', variant: 'warning', dot: 'bg-warning' },
  failed: { label: '执行失败', variant: 'destructive', dot: 'bg-destructive' },
  relogin: { label: '需重新登录', variant: 'warning', dot: 'bg-warning' },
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
    <Badge variant={meta.variant} className="gap-1.5">
      <span aria-hidden className={cn('size-1.5 rounded-full', meta.dot)} />
      {meta.label}
    </Badge>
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
  rowSortingFeature,
  columnFilteringFeature,
  rowPaginationFeature,
  rowSelectionFeature,
  sortedRowModel: createSortedRowModel(),
  filteredRowModel: createFilteredRowModel(),
  paginatedRowModel: createPaginatedRowModel(),
  sortFns: { alphanumeric: sortFn_alphanumeric, basic: sortFn_basic },
  filterFns: { includesString: filterFn_includesString },
});

const helper = createColumnHelper<typeof features, AccountRow>();

const PAGE_SIZE_OPTIONS = [10, 20, 50] as const;

function SortHeader({
  label,
  column,
  className,
}: {
  label: string;
  column: {
    getIsSorted: () => false | 'asc' | 'desc';
    getToggleSortingHandler: () => undefined | ((event: unknown) => void);
  };
  className?: string;
}) {
  const sorted = column.getIsSorted();
  const Icon = sorted === 'asc' ? ArrowUp : sorted === 'desc' ? ArrowDown : ArrowUpDown;
  return (
    <button
      type="button"
      onClick={column.getToggleSortingHandler()}
      className={cn(
        'inline-flex items-center gap-1 rounded-sm text-[0.75rem] font-medium',
        'transition-colors hover:text-foreground focus-visible:outline-none',
        sorted ? 'text-foreground' : 'text-muted-foreground',
        className,
      )}
      aria-label={`按${label}排序`}
    >
      {label}
      <Icon aria-hidden className={cn('size-3', sorted ? 'opacity-100' : 'opacity-40')} />
    </button>
  );
}

interface ColumnCallbacks {
  runningIds: readonly number[];
  onToggleEnabled: (account: AccountRow, enabled: boolean) => void;
  onRun: (account: AccountRow) => void;
  onEdit: (account: AccountRow) => void;
  onDelete: (account: AccountRow) => void;
  busyId: number | null;
}

function buildColumns(callbacks: ColumnCallbacks) {
  const { runningIds, onToggleEnabled, onRun, onEdit, onDelete, busyId } = callbacks;

  return helper.columns([
    helper.display({
      id: 'select',
      header: ({ table }) => (
        <input
          type="checkbox"
          aria-label="全选当前页"
          className="size-3.5 cursor-pointer accent-brand"
          checked={table.getIsAllPageRowsSelected()}
          ref={(node) => {
            if (node) node.indeterminate = table.getIsSomePageRowsSelected();
          }}
          onChange={table.getToggleAllPageRowsSelectedHandler()}
        />
      ),
      cell: ({ row }) => (
        <input
          type="checkbox"
          aria-label={`选择 ${row.original.name}`}
          className="size-3.5 cursor-pointer accent-brand"
          checked={row.getIsSelected()}
          onChange={row.getToggleSelectedHandler()}
        />
      ),
    }),

    helper.accessor((row) => row.name, {
      id: 'name',
      header: () => <span className="text-[0.75rem] font-medium text-muted-foreground">账号</span>,
      filterFn: 'includesString',
      sortFn: 'alphanumeric',
      cell: ({ row }) => {
        const account = row.original;
        const group = groupOf(account);
        return (
          <div className="flex min-w-0 items-center gap-2.5">
            <AccountAvatar
              name={account.name}
              face={account.face}
              seed={account.id}
              size="sm"
              status={account.enabled ? 'success' : 'muted'}
            />
            <div className="min-w-0">
              <p className="truncate text-[0.8125rem] font-medium text-foreground" title={account.name}>
                {account.name}
              </p>
              <p className="mt-0.5 flex items-center gap-1.5 truncate text-[0.71875rem] text-subtle-foreground">
                <span className="font-mono">UID {account.uid || '—'}</span>
                {group !== UNGROUPED_LABEL ? (
                  <span className="inline-flex items-center gap-0.5">
                    <span aria-hidden>·</span>
                    <Layers aria-hidden className="size-2.5" />
                    {group}
                  </span>
                ) : null}
              </p>
            </div>
          </div>
        );
      },
    }),

    helper.accessor((row) => groupOf(row), {
      id: 'group',
      header: () => <span className="text-[0.75rem] font-medium text-muted-foreground">分组</span>,
      filterFn: 'includesString',
      cell: ({ getValue }) => {
        const group = getValue();
        return group === UNGROUPED_LABEL ? (
          <span className="text-[0.78125rem] text-subtle-foreground">{UNGROUPED_LABEL}</span>
        ) : (
          <Badge variant="outline" className="gap-1 text-muted-foreground">
            <Layers aria-hidden className="size-3" />
            {group}
          </Badge>
        );
      },
    }),

    helper.accessor((row) => runStateOf(row, runningIds), {
      id: 'state',
      header: () => <span className="text-[0.75rem] font-medium text-muted-foreground">状态</span>,
      enableColumnFilter: false,
      cell: ({ getValue }) => <RunStateBadge state={getValue()} />,
    }),

    helper.accessor((row) => (row.last_run_at ? Date.parse(row.last_run_at) : 0), {
      id: 'lastRun',
      header: () => <span className="text-[0.75rem] font-medium text-muted-foreground">最后执行</span>,
      enableColumnFilter: false,
      sortFn: 'basic',
      cell: ({ row }) => {
        const account = row.original;
        if (!account.last_run_at) {
          return <span className="text-[0.78125rem] text-subtle-foreground">从未执行</span>;
        }
        return (
          <div className="min-w-0">
            <p className="text-[0.78125rem] text-foreground">{formatRelative(account.last_run_at)}</p>
            <p
              className="tabular-nums mt-0.5 truncate text-[0.6875rem] text-subtle-foreground"
              title={formatDateTime(account.last_run_at)}
            >
              {formatDateTime(account.last_run_at)}
            </p>
          </div>
        );
      },
    }),

    helper.accessor((row) => row.note, {
      id: 'note',
      header: () => <span className="text-[0.75rem] font-medium text-muted-foreground">备注 / 最近结果</span>,
      enableColumnFilter: false,
      enableSorting: false,
      cell: ({ row }) => {
        const account = row.original;
        const text = account.last_message || account.note;
        if (!text) return <span className="text-[0.78125rem] text-subtle-foreground">—</span>;
        return (
          <p
            className={cn(
              'line-clamp-2 max-w-[18rem] text-[0.75rem] leading-relaxed',
              account.last_status === 'failed' || account.last_status === 'relogin'
                ? 'text-warning'
                : 'text-muted-foreground',
            )}
            title={text}
          >
            {text}
          </p>
        );
      },
    }),

    helper.display({
      id: 'enabled',
      header: () => <span className="text-[0.75rem] font-medium text-muted-foreground">启用</span>,
      cell: ({ row }) => {
        const account = row.original;
        return (
          <Switch
            checked={account.enabled}
            disabled={busyId === account.id}
            onCheckedChange={(value) => onToggleEnabled(account, value)}
            aria-label={account.enabled ? `禁用 ${account.name}` : `启用 ${account.name}`}
          />
        );
      },
    }),

    helper.display({
      id: 'actions',
      header: () => <span className="sr-only">操作</span>,
      cell: ({ row }) => {
        const account = row.original;
        const running = runningIds.includes(account.id);
        return (
          <DropdownMenu>
            <DropdownMenuTrigger asChild>
              <Button variant="ghost" size="icon-sm" aria-label={`${account.name} 的操作菜单`}>
                <Ellipsis aria-hidden />
              </Button>
            </DropdownMenuTrigger>
            <DropdownMenuContent align="end" className="min-w-[11rem]">
              <DropdownMenuLabel>{account.name}</DropdownMenuLabel>
              <DropdownMenuItem
                disabled={!account.enabled || running}
                onSelect={() => onRun(account)}
              >
                <Play aria-hidden />
                {running ? '正在执行' : '立即执行'}
              </DropdownMenuItem>
              <DropdownMenuItem onSelect={() => onEdit(account)}>
                <Pencil aria-hidden />
                编辑备注
              </DropdownMenuItem>
              <DropdownMenuSeparator />
              <DropdownMenuItem
                className="text-destructive focus:text-destructive"
                onSelect={() => onDelete(account)}
              >
                <Trash2 aria-hidden />
                删除账号
              </DropdownMenuItem>
            </DropdownMenuContent>
          </DropdownMenu>
        );
      },
    }),
  ]);
}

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
  const [sorting, setSorting] = React.useState<SortingState>([]);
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
      buildColumns({
        runningIds,
        busyId,
        onToggleEnabled: (account, enabled) => void handleToggleEnabled(account, enabled),
        onRun: (account) => void handleRun(account),
        onEdit: setEditing,
        onDelete: (account) => {
          setDeleteConfirmText('');
          setDeleting(account);
        },
      }),
    [busyId, handleRun, handleToggleEnabled, runningIds],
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
    state: { pagination: { ...pagination, pageIndex }, sorting, rowSelection },
    onPaginationChange: setPagination,
    onSortingChange: setSorting,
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

  // ---------------------------------------------------------------- 渲染

  const loading = accountsQuery.isPending && accounts.length === 0;

  return (
    <div className="flex flex-col gap-5">
      <PageHeader
        title="账号管理"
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

      {loading ? (
        <StatGrid columns={4}>
          {Array.from({ length: 4 }, (_, index) => (
            <div key={index} className="rounded-lg border border-border bg-card p-4">
              <Skeleton className="h-3.5 w-20" />
              <Skeleton className="mt-3 h-7 w-14" />
            </div>
          ))}
        </StatGrid>
      ) : (
        <StatGrid columns={4}>
          <StatCard label="账号总数" value={stats.total} icon={Users} hint="已保存的全部账号" />
          <StatCard
            label="正常账号"
            value={stats.enabled}
            icon={CheckCircle2}
            tone={stats.enabled > 0 ? 'success' : 'neutral'}
            hint={`${stats.disabled} 个已禁用，不参与定时任务`}
          />
          <StatCard
            label="需要处理"
            value={stats.problems}
            icon={TriangleAlert}
            tone={stats.problems > 0 ? 'warning' : 'neutral'}
            hint={stats.problems > 0 ? '登录失效或上次执行失败' : '全部账号状态正常'}
          />
          <StatCard
            label="正在执行"
            value={runningIds.length}
            icon={Play}
            tone={runningIds.length > 0 ? 'brand' : 'neutral'}
            hint={runningIds.length > 0 ? '任务运行中，结果以后端返回为准' : '当前空闲'}
          />
        </StatGrid>
      )}

      {/* 工具条 */}
      <div className="flex flex-col gap-3 rounded-lg border border-border bg-card p-3">
        <div className="flex flex-wrap items-center gap-2">
          <div className="relative w-full sm:min-w-[12rem] sm:flex-1">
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

          <div className="flex items-center gap-1 rounded-lg border border-border p-0.5">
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
                  stateFilter === option.value
                    ? 'bg-brand-muted text-brand'
                    : 'text-muted-foreground hover:bg-secondary hover:text-foreground',
                )}
              >
                {option.label}
              </button>
            ))}
          </div>

          <DropdownMenu>
            <DropdownMenuTrigger asChild>
              <Button variant="outline" size="sm" className="h-9">
                <Layers aria-hidden />
                {groupFilter === GROUP_ALL
                  ? '全部分组'
                  : groupFilter === GROUP_NONE
                    ? UNGROUPED_LABEL
                    : groupFilter}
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
        </div>

        {/* 批量操作条：有选中才出现 */}
        {selectedCount > 0 ? (
          <div className="flex flex-wrap items-center gap-2 rounded-md border border-brand/30 bg-brand-muted px-3 py-2">
            <span className="text-[0.78125rem] font-medium text-foreground">
              已选 <span className="tabular-nums text-brand">{selectedCount}</span> 个账号
            </span>
            <div className="ml-auto flex flex-wrap items-center gap-1.5">
              <Button size="sm" variant="outline" onClick={() => void handleBulkRun()}>
                <Play aria-hidden />
                批量执行
              </Button>
              <Button size="sm" variant="outline" onClick={() => void handleBulkEnabled(true)}>
                <CheckCircle2 aria-hidden />
                启用
              </Button>
              <Button size="sm" variant="outline" onClick={() => void handleBulkEnabled(false)}>
                <Ban aria-hidden />
                禁用
              </Button>
              <Button size="sm" variant="ghost" onClick={() => setRowSelection({})}>
                取消选择
              </Button>
            </div>
          </div>
        ) : null}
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
        <div className="overflow-hidden rounded-lg border border-border bg-card">
          {/* 移动端卡片列表 */}
          <div className="divide-y divide-border md:hidden">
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
                    'flex flex-col gap-3 p-4 transition-colors',
                    selected && 'bg-brand-muted',
                    !account.enabled && !selected && 'opacity-75',
                  )}
                >
                  <div className="flex items-start gap-3">
                    <input
                      type="checkbox"
                      checked={selected}
                      onChange={row.getToggleSelectedHandler()}
                      aria-label={`选择 ${account.name}`}
                      className="mt-1 size-4 shrink-0 cursor-pointer rounded border-border accent-brand"
                    />
                    <AccountAvatar name={account.name} face={account.face} seed={account.id} size="sm" />
                    <div className="min-w-0 flex-1">
                      <div className="flex flex-wrap items-center gap-1.5">
                        <span className="truncate text-[0.875rem] font-medium text-foreground">
                          {account.name}
                        </span>
                        {group !== UNGROUPED_LABEL ? (
                          <Badge variant="secondary" className="text-[0.6875rem]">
                            {group}
                          </Badge>
                        ) : null}
                      </div>
                      <p className="mt-0.5 font-mono text-[0.71875rem] text-muted-foreground">
                        UID {account.uid || '—'}
                      </p>
                      {account.note ? (
                        <p className="mt-1 line-clamp-2 text-[0.75rem] text-muted-foreground">
                          {account.note}
                        </p>
                      ) : null}
                    </div>
                    <Switch
                      checked={account.enabled}
                      disabled={isBusy}
                      onCheckedChange={(value) => void handleToggleEnabled(account, value)}
                      aria-label={account.enabled ? `禁用 ${account.name}` : `启用 ${account.name}`}
                    />
                  </div>

                  <div className="flex flex-wrap items-center justify-between gap-2 border-t border-border/60 pt-2.5">
                    <div className="flex flex-wrap items-center gap-2 text-[0.75rem]">
                      <RunStateBadge state={state} />
                      {account.last_run_at ? (
                        <span className="text-muted-foreground" title={formatDateTime(account.last_run_at)}>
                          {formatRelative(account.last_run_at)}
                        </span>
                      ) : null}
                    </div>
                    <div className="flex items-center gap-1.5">
                      <Button
                        size="sm"
                        variant="outline"
                        disabled={!account.enabled || isRunning || isBusy}
                        loading={isBusy}
                        onClick={() => void handleRun(account)}
                      >
                        <Play className="size-3.5" aria-hidden />
                        执行
                      </Button>
                      <Button
                        size="sm"
                        variant="ghost"
                        onClick={() => setEditing(account)}
                        aria-label={`编辑 ${account.name}`}
                      >
                        <Pencil className="size-3.5" aria-hidden />
                      </Button>
                      <Button
                        size="sm"
                        variant="ghost"
                        className="text-destructive hover:text-destructive"
                        onClick={() => {
                          setDeleteConfirmText('');
                          setDeleting(account);
                        }}
                        aria-label={`删除 ${account.name}`}
                      >
                        <Trash2 className="size-3.5" aria-hidden />
                      </Button>
                    </div>
                  </div>
                </div>
              );
            })}
          </div>

          {/* 桌面端表格 */}
          <div className="hidden overflow-x-auto md:block">
            <table className="w-full min-w-[68rem] border-collapse text-left">
              <thead className="border-b border-border bg-secondary/50">
                {table.getHeaderGroups().map((group) => (
                  <tr key={group.id}>
                    {group.headers.map((header) => (
                      <th
                        key={header.id}
                        scope="col"
                        className={cn(
                          'h-10 whitespace-nowrap px-3 text-[0.75rem] font-medium text-muted-foreground',
                          header.column.id === 'select' && 'w-10 pl-4',
                          header.column.id === 'enabled' && 'w-16 text-center',
                          header.column.id === 'actions' && 'w-12 text-right',
                        )}
                      >
                        {header.isPlaceholder ? null : header.column.id === 'name' ||
                          header.column.id === 'group' ||
                          header.column.id === 'lastRun' ? (
                          <SortHeader
                            label={
                              header.column.id === 'name'
                                ? '账号'
                                : header.column.id === 'group'
                                  ? '分组'
                                  : '最后执行'
                            }
                            column={header.column}
                          />
                        ) : (
                          <table.FlexRender header={header} />
                        )}
                      </th>
                    ))}
                  </tr>
                ))}
              </thead>
              <tbody className="divide-y divide-border">
                {pageRows.map((row) => {
                  const account = row.original;
                  const selected = row.getIsSelected();
                  return (
                    <tr
                      key={row.id}
                      data-state={selected ? 'selected' : undefined}
                      className={cn(
                        'h-[4.5rem] transition-colors duration-150',
                        selected ? 'bg-brand-muted' : 'hover:bg-secondary/40',
                        !account.enabled && selected === false && 'opacity-75',
                      )}
                    >
                      {row.getAllCells().map((cell) => (
                        <td
                          key={cell.id}
                          className={cn(
                            'px-3 py-3 align-middle',
                            cell.column.id === 'select' && 'pl-4',
                            cell.column.id === 'enabled' && 'text-center',
                            cell.column.id === 'actions' && 'pr-4 text-right',
                          )}
                        >
                          <table.FlexRender cell={cell} />
                        </td>
                      ))}
                    </tr>
                  );
                })}
              </tbody>
            </table>
          </div>

          {/* 分页 */}
          <div className="flex flex-wrap items-center justify-between gap-3 border-t border-border px-4 py-2.5">
            <p className="tabular-nums text-[0.75rem] text-muted-foreground">
              {total === 0 ? '无结果' : `显示 ${rangeStart}–${rangeEnd}，共 ${total} 个账号`}
              {selectedCount > 0 ? ` · 已选 ${selectedCount}` : ''}
            </p>
            <div className="flex items-center gap-2">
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
              <div className="flex items-center gap-1">
                <Button
                  size="icon-sm"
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
                  size="icon-sm"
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
        </div>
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
