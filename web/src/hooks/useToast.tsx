/**
 * 极简 Toast：Context + `useToast()` + `<Toaster />`。
 *
 * * `<ToastProvider>` 包住应用树，内部自动渲染 `<Toaster />`，页面不用再挂一次。
 * * 不依赖任何 UI 组件库，样式用 Tailwind 类名。
 *
 * ```tsx
 * const { toast } = useToast();
 * toast.success('已保存');
 * toast.error(err);                       // err 为 unknown 也行，内部取后端中文文案
 * const id = toast.loading('运行中…');
 * toast.update(id, { variant: 'success', title: '完成' });
 * ```
 */

import {
  createContext,
  useCallback,
  useContext,
  useEffect,
  useMemo,
  useRef,
  useState,
} from 'react';
import type { ReactNode } from 'react';

import { errorMessage } from '@/api/client';

export type ToastVariant = 'success' | 'error' | 'loading' | 'info';

export interface ToastItem {
  id: string;
  variant: ToastVariant;
  /** 标题；`toast.error(unknown)` 时自动从异常里取出 */
  title: string;
  /** 次要说明 */
  description?: string;
  /** 自动消失毫秒数；`null` 表示不自动消失（loading 默认如此） */
  duration: number | null;
}

export interface ToastOptions {
  description?: string;
  duration?: number | null;
}

export interface ToastApi {
  show: (variant: ToastVariant, title: string, options?: ToastOptions) => string;
  success: (title: string, options?: ToastOptions) => string;
  /** 接受 `unknown`：内部走 `errorMessage()` 取后端中文文案。 */
  error: (error: unknown, options?: ToastOptions) => string;
  /** 默认不自动消失，返回 id 供 `update` / `dismiss` 使用。 */
  loading: (title: string, options?: ToastOptions) => string;
  info: (title: string, options?: ToastOptions) => string;
  /** 更新已有 toast（常用于 loading → success/error）。 */
  update: (id: string, patch: Partial<Omit<ToastItem, 'id'>>) => void;
  dismiss: (id: string) => void;
  dismissAll: () => void;
}

const DEFAULT_DURATION = 4_000;
const MAX_TOASTS = 5;

const ToastContext = createContext<ToastApi | null>(null);

let counter = 0;
function nextId(): string {
  counter += 1;
  return `toast-${Date.now().toString(36)}-${counter}`;
}

const VARIANT_STYLES: Record<ToastVariant, string> = {
  success:
    'border-emerald-500/40 bg-emerald-50 text-emerald-900 dark:bg-emerald-950 dark:text-emerald-100',
  error: 'border-red-500/40 bg-red-50 text-red-900 dark:bg-red-950 dark:text-red-100',
  loading: 'border-slate-400/40 bg-white text-slate-900 dark:bg-slate-900 dark:text-slate-100',
  info: 'border-sky-500/40 bg-sky-50 text-sky-900 dark:bg-sky-950 dark:text-sky-100',
};

const VARIANT_ICON: Record<ToastVariant, string> = {
  success: '✓',
  error: '!',
  loading: '◌',
  info: 'i',
};

/** 渲染 toast 列表。`<ToastProvider>` 内部已自动挂载，一般不需要直接用。 */
export function Toaster({
  items,
  onDismiss,
}: {
  items: ToastItem[];
  onDismiss: (id: string) => void;
}) {
  if (items.length === 0) return null;
  return (
    <div
      className="pointer-events-none fixed bottom-4 right-4 z-50 flex w-full max-w-sm flex-col gap-2"
      role="region"
      aria-label="通知"
    >
      {items.map((item) => (
        <div
          key={item.id}
          role={item.variant === 'error' ? 'alert' : 'status'}
          className={`pointer-events-auto flex items-start gap-3 rounded-lg border px-3 py-2 text-sm shadow-lg ${VARIANT_STYLES[item.variant]}`}
        >
          <span aria-hidden className="mt-0.5 font-mono text-xs opacity-70">
            {VARIANT_ICON[item.variant]}
          </span>
          <div className="min-w-0 flex-1">
            <p className="break-words font-medium">{item.title}</p>
            {item.description ? (
              <p className="mt-0.5 break-words text-xs opacity-80">{item.description}</p>
            ) : null}
          </div>
          <button
            type="button"
            onClick={() => onDismiss(item.id)}
            className="shrink-0 rounded px-1 text-xs opacity-60 hover:opacity-100"
            aria-label="关闭通知"
          >
            ✕
          </button>
        </div>
      ))}
    </div>
  );
}

/** Toast 提供者。`children` 之外不需要传任何东西。 */
export function ToastProvider({ children }: { children: ReactNode }) {
  const [items, setItems] = useState<ToastItem[]>([]);
  const timers = useRef<Map<string, number>>(new Map());

  const clearTimer = useCallback((id: string) => {
    const timer = timers.current.get(id);
    if (timer !== undefined) {
      window.clearTimeout(timer);
      timers.current.delete(id);
    }
  }, []);

  const dismiss = useCallback(
    (id: string) => {
      clearTimer(id);
      setItems((previous) => previous.filter((item) => item.id !== id));
    },
    [clearTimer],
  );

  const dismissAll = useCallback(() => {
    for (const timer of timers.current.values()) window.clearTimeout(timer);
    timers.current.clear();
    setItems([]);
  }, []);

  const armTimer = useCallback(
    (item: ToastItem) => {
      clearTimer(item.id);
      if (item.duration === null) return;
      const timer = window.setTimeout(() => dismiss(item.id), item.duration);
      timers.current.set(item.id, timer);
    },
    [clearTimer, dismiss],
  );

  const show = useCallback(
    (variant: ToastVariant, title: string, options: ToastOptions = {}): string => {
      const id = nextId();
      const defaultDuration = variant === 'loading' ? null : DEFAULT_DURATION;
      const item: ToastItem = {
        id,
        variant,
        title,
        description: options.description,
        duration: options.duration === undefined ? defaultDuration : options.duration,
      };
      setItems((previous) => {
        const next = previous.concat(item);
        const dropped = next.slice(0, Math.max(0, next.length - MAX_TOASTS));
        for (const old of dropped) clearTimer(old.id);
        return next.slice(-MAX_TOASTS);
      });
      armTimer(item);
      return id;
    },
    [armTimer, clearTimer],
  );

  const update = useCallback(
    (id: string, patch: Partial<Omit<ToastItem, 'id'>>) => {
      setItems((previous) => {
        const index = previous.findIndex((item) => item.id === id);
        if (index < 0) return previous;
        const current = previous[index];
        if (!current) return previous;
        const merged: ToastItem = { ...current, ...patch };
        // loading → success/error 时若调用方没给 duration，补上默认自动消失
        if (
          patch.duration === undefined &&
          patch.variant !== undefined &&
          patch.variant !== 'loading' &&
          merged.duration === null
        ) {
          merged.duration = DEFAULT_DURATION;
        }
        armTimer(merged);
        const next = previous.slice();
        next[index] = merged;
        return next;
      });
    },
    [armTimer],
  );

  useEffect(() => {
    const map = timers.current;
    return () => {
      for (const timer of map.values()) window.clearTimeout(timer);
      map.clear();
    };
  }, []);

  const api = useMemo<ToastApi>(
    () => ({
      show,
      success: (title, options) => show('success', title, options),
      error: (error, options) => show('error', errorMessage(error), options),
      loading: (title, options) => show('loading', title, { duration: null, ...options }),
      info: (title, options) => show('info', title, options),
      update,
      dismiss,
      dismissAll,
    }),
    [show, update, dismiss, dismissAll],
  );

  return (
    <ToastContext.Provider value={api}>
      {children}
      <Toaster items={items} onDismiss={dismiss} />
    </ToastContext.Provider>
  );
}

/** 取 toast API。必须在 `<ToastProvider>` 内使用。 */
export function useToast(): { toast: ToastApi } {
  const context = useContext(ToastContext);
  if (!context) {
    throw new Error('useToast 必须在 <ToastProvider> 内使用');
  }
  return { toast: context };
}
