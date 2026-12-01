/**
 * 导航定义 + 极简 history 路由的桥接。
 *
 * 路由本身在 `@/components/layout/router`（不引 react-router）；这里只放
 * 「有哪些页面」以及「当前在哪个页面」的判断，侧边栏与页头都从这里取。
 */

import {
  LayoutDashboard,
  ListChecks,
  ScrollText,
  Settings2,
  Users,
  Waypoints,
} from 'lucide-react';
import type { LucideIcon } from 'lucide-react';

export interface NavItem {
  to: string;
  label: string;
  icon: LucideIcon;
  /** 该路由下的子路径也算「当前」（如 `/tasks/daily` 命中 `/tasks`）。 */
  matchPrefix?: boolean;
}

export interface NavSection {
  title?: string;
  items: readonly NavItem[];
}

/** 侧边栏导航。顺序即产品主流程：概况 → 账号 → 任务 → 调度 → 日志 → 设置。 */
export const NAV_SECTIONS: readonly NavSection[] = [
  {
    items: [{ to: '/', label: '总览', icon: LayoutDashboard }],
  },
  {
    title: '管理',
    items: [
      { to: '/accounts', label: '账号管理', icon: Users },
      { to: '/tasks', label: '每日任务', icon: ListChecks, matchPrefix: true },
      { to: '/schedule', label: '任务调度', icon: Waypoints },
    ],
  },
  {
    title: '运维',
    items: [
      { to: '/logs', label: '执行日志', icon: ScrollText },
      { to: '/settings', label: '系统设置', icon: Settings2 },
    ],
  },
];

/** 扁平化的导航项，供 `findActiveNav` 与页头标题使用。 */
export const NAV_ITEMS: readonly NavItem[] = NAV_SECTIONS.flatMap((section) => section.items);

function matches(item: NavItem, pathname: string): boolean {
  if (item.to === '/') return pathname === '/';
  if (pathname === item.to) return true;
  return Boolean(item.matchPrefix && pathname.startsWith(`${item.to}/`));
}

/** 当前路径命中的导航项。 */
export function findActiveNav(pathname: string): NavItem | undefined {
  return NAV_ITEMS.find((item) => matches(item, pathname));
}

/** 侧边栏折叠状态的存储 key。 */
export const SIDEBAR_COLLAPSED_KEY = 'bilitask-sidebar-collapsed';
