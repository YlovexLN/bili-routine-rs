/**
 * 基础业务组件的统一出口。
 *
 * 页面里优先从 `@/components` 引入：
 * ```tsx
 * import { PageHeader, StatCard, EmptyState, AccountAvatar, ThemeToggle } from '@/components';
 * ```
 */

export { AccountAvatar, avatarInitial, avatarToneClass } from '@/components/AccountAvatar';
export type { AccountAvatarProps, AvatarSize } from '@/components/AccountAvatar';
export { EmptyState } from '@/components/EmptyState';
export type { EmptyStateProps, EmptyTone } from '@/components/EmptyState';
export { PageHeader } from '@/components/PageHeader';
export type { PageHeaderProps } from '@/components/PageHeader';
export { StatCard, StatGrid } from '@/components/StatCard';
export type { StatCardProps, StatTone } from '@/components/StatCard';
export { ThemeToggle } from '@/components/ThemeToggle';
export type { ThemeToggleProps } from '@/components/ThemeToggle';
