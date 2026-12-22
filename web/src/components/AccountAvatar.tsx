/** 账号头像：有 B 站头像地址时显示图片，无图或加载失败回退首字母。 */

import * as React from 'react';

import { cn } from '@/lib/utils';

export type AvatarSize = 'xs' | 'sm' | 'md' | 'lg';

export interface AccountAvatarProps {
  name: string;
  /** B 站头像地址；空串 / 缺失时显示首字母。 */
  face?: string | null;
  seed?: number | string;
  size?: AvatarSize;
  status?: 'success' | 'warning' | 'destructive' | 'info' | 'muted';
  className?: string;
}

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
  xs: { box: 'size-6 text-[0.625rem]', text: 'text-[0.625rem]', dot: 'size-1.5' },
  sm: { box: 'size-8 text-[0.75rem]', text: 'text-[0.75rem]', dot: 'size-2' },
  md: { box: 'size-10 text-[0.875rem]', text: 'text-[0.875rem]', dot: 'size-2.5' },
  lg: { box: 'size-12 text-[1.0625rem]', text: 'text-[1.0625rem]', dot: 'size-3' },
};

const STATUS_DOT: Record<NonNullable<AccountAvatarProps['status']>, string> = {
  success: 'bg-success',
  warning: 'bg-warning',
  destructive: 'bg-destructive',
  info: 'bg-info',
  muted: 'bg-subtle-foreground',
};

function hashString(value: string): number {
  let hash = 2166136261;
  for (let i = 0; i < value.length; i += 1) {
    hash ^= value.charCodeAt(i);
    hash = Math.imul(hash, 16777619);
  }
  return hash >>> 0;
}

/** 用 Array.from 取首字符，避免把 emoji 或组合字符切半。 */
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
  face,
  seed,
  size = 'md',
  status,
  className,
}: AccountAvatarProps) {
  const metrics = SIZE[size];
  const toneClass = avatarToneClass(seed ?? name);
  const initial = avatarInitial(name);
  // 记录加载失败的地址：face 变化后自动重试，不用额外 effect
  const [failedFace, setFailedFace] = React.useState<string | null>(null);
  const src = face?.trim() ? face.trim() : null;
  const showImage = src !== null && failedFace !== src;

  return (
    <span
      className={cn('relative inline-flex shrink-0', className)}
      title={name || undefined}
    >
      {showImage ? (
        <img
          src={src}
          alt=""
          loading="lazy"
          decoding="async"
          referrerPolicy="no-referrer"
          aria-hidden
          className={cn(
            'rounded-full object-cover ring-1 ring-border',
            metrics.box,
          )}
          onError={() => setFailedFace(src)}
        />
      ) : (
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
      )}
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
