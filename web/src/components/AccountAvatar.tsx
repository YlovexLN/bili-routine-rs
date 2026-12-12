/**
 * 账号首字母头像。
 *
 * 昵称首字母放在圆形色块里。色块用**固定调色板**按账号 id 取模，保证同一个账号
 * 每次渲染颜色一致；调色板刻意避开品牌粉 —— 粉只留给主操作与选中态，
 * 否则一排彩色头像会把品牌色稀释掉。
 *
 * ```tsx
 * <AccountAvatar name="老番茄" seed={42} />
 * ```
 */

import { cn } from '@/lib/utils';

export type AvatarSize = 'xs' | 'sm' | 'md' | 'lg';

export interface AccountAvatarProps {
  /** 昵称；空字符串会退化成占位符。 */
  name: string;
  /** 颜色种子，一般传账号 id（同一个账号颜色稳定）。不传则用昵称哈希。 */
  seed?: number | string;
  size?: AvatarSize;
  /** 右下角状态点。 */
  status?: 'success' | 'warning' | 'destructive' | 'info' | 'muted';
  className?: string;
}

/**
 * 10 组低饱和色块（暗色下同样够对比度）。
 * 每组是「浅色底 + 深色字」，亮暗主题共用一套，靠透明度自适应。
 */
const PALETTE: readonly string[] = [
  'bg-slate-500/15 text-slate-600 dark:bg-slate-400/20 dark:text-slate-300',
  'bg-blue-500/15 text-blue-600 dark:bg-blue-400/20 dark:text-blue-300',
  'bg-violet-500/15 text-violet-600 dark:bg-violet-400/20 dark:text-violet-300',
  'bg-emerald-500/15 text-emerald-600 dark:bg-emerald-400/20 dark:text-emerald-300',
  'bg-amber-500/15 text-amber-600 dark:bg-amber-400/20 dark:text-amber-300',
  'bg-cyan-500/15 text-cyan-600 dark:bg-cyan-400/20 dark:text-cyan-300',
  'bg-indigo-500/15 text-indigo-600 dark:bg-indigo-400/20 dark:text-indigo-300',
  'bg-rose-500/15 text-rose-600 dark:bg-rose-400/20 dark:text-rose-300',
  'bg-teal-500/15 text-teal-600 dark:bg-teal-400/20 dark:text-teal-300',
  'bg-orange-500/15 text-orange-600 dark:bg-orange-400/20 dark:text-orange-300',
];

const SIZE: Record<AvatarSize, { box: string; text: string; dot: string }> = {
  xs: { box: 'size-6 text-[10px]', text: 'text-[10px]', dot: 'size-1.5' },
  sm: { box: 'size-8 text-[0.75rem]', text: 'text-[0.75rem]', dot: 'size-2' },
  md: { box: 'size-10 text-[0.875rem]', text: 'text-[0.875rem]', dot: 'size-2.5' },
  lg: { box: 'size-12 text-[17px]', text: 'text-[17px]', dot: 'size-3' },
};

const STATUS_DOT: Record<NonNullable<AccountAvatarProps['status']>, string> = {
  success: 'bg-success',
  warning: 'bg-warning',
  destructive: 'bg-destructive',
  info: 'bg-info',
  muted: 'bg-subtle-foreground',
};

/** 字符串 → 稳定的非负整数（FNV-1a 变体）。 */
function hashString(value: string): number {
  let hash = 2166136261;
  for (let i = 0; i < value.length; i += 1) {
    hash ^= value.charCodeAt(i);
    hash = Math.imul(hash, 16777619);
  }
  return hash >>> 0;
}

/**
 * 取首字符：优先中文/其他文字的**第一个字**，拉丁字母取首个大写字母。
 * 用 `Array.from` 而不是 `[0]`，避免把 emoji、组合字符切成半个。
 */
export function avatarInitial(name: string): string {
  const trimmed = name.trim();
  if (!trimmed) return '?';
  const chars = Array.from(trimmed);
  const first = chars[0];
  if (!first) return '?';
  return first.toUpperCase();
}

export function avatarToneClass(seed: number | string): string {
  const index = typeof seed === 'number' ? Math.abs(Math.trunc(seed)) : hashString(seed);
  const tone = PALETTE[index % PALETTE.length];
  return tone ?? PALETTE[0] ?? '';
}

export function AccountAvatar({
  name,
  seed,
  size = 'md',
  status,
  className,
}: AccountAvatarProps) {
  const metrics = SIZE[size];
  const toneClass = avatarToneClass(seed ?? name);
  const initial = avatarInitial(name);

  return (
    <span
      className={cn('relative inline-flex shrink-0', className)}
      title={name || undefined}
    >
      <span
        aria-hidden
        className={cn(
          'grid place-items-center rounded-full font-semibold uppercase leading-none select-none',
          metrics.box,
          toneClass,
        )}
      >
        {initial}
      </span>
      {status ? (
        <span
          aria-hidden
          className={cn(
            'absolute -bottom-0.5 -right-0.5 rounded-full ring-2 ring-card',
            metrics.dot,
            STATUS_DOT[status],
          )}
        />
      ) : null}
    </span>
  );
}
