/**
 * 主题：亮色 / 暗色 / 跟随系统。
 *
 * 关键约束：**首屏不能闪烁**。真正的「第一时间」不在 React 里 —— 浏览器解析完
 * `<head>` 就跑 `web/index.html` 的内联脚本，在样式表加载前把 `<html class="dark">`
 * 打好。本 hook 只负责后续切换，并保持与内联脚本完全相同的判定规则：
 *
 * * 存储 key：`bilitask-theme`（与 `index.html` 一致）
 * * 非法/缺失的存储值 → `system`
 * * `system` → 跟随 `prefers-color-scheme`
 *
 * 状态放在 `localStorage` 之外还用了一个模块级快照，这样同一次渲染里多个组件
 * 各自调用 `useTheme()` 时不会出现「读完一个值、另一个组件写回旧值」的竞态。
 */

import { useCallback, useEffect, useMemo, useRef, useState } from 'react';

/** 存储 key，必须与 `web/index.html` 内联脚本一致。 */
export const THEME_STORAGE_KEY = 'bilitask-theme';

export type ThemeMode = 'light' | 'dark' | 'system';
export type ResolvedTheme = 'light' | 'dark';

export interface UseThemeResult {
  /** 用户选择的模式；`system` 表示跟随系统。 */
  mode: ThemeMode;
  /** 当前实际生效的外观。 */
  resolved: ResolvedTheme;
  setMode: (mode: ThemeMode) => void;
  /** 在当前实际外观的基础上取反，并切到显式模式（脱离 system）。 */
  toggle: () => void;
}

const DARK_QUERY = '(prefers-color-scheme: dark)';

/**
 * 主题切换时给 `<html>` 挂上颜色过渡类 180ms。
 * 常驻过渡会让所有元素都参与合成，滚动时掉帧，所以只在切换那一瞬间开。
 */
const TRANSITION_CLASS = 'theme-transition';
const TRANSITION_MS = 180;

function isThemeMode(value: unknown): value is ThemeMode {
  return value === 'light' || value === 'dark' || value === 'system';
}

function readStoredMode(): ThemeMode {
  if (typeof window === 'undefined') return 'system';
  try {
    const raw = window.localStorage.getItem(THEME_STORAGE_KEY);
    return isThemeMode(raw) ? raw : 'system';
  } catch {
    return 'system';
  }
}

function systemPrefersDark(): boolean {
  if (typeof window === 'undefined' || typeof window.matchMedia !== 'function') return false;
  return window.matchMedia(DARK_QUERY).matches;
}

export function resolveTheme(mode: ThemeMode): ResolvedTheme {
  if (mode === 'system') return systemPrefersDark() ? 'dark' : 'light';
  return mode;
}

function applyTheme(resolved: ResolvedTheme, animate: boolean): void {
  if (typeof document === 'undefined') return;
  const root = document.documentElement;
  const isDark = resolved === 'dark';
  const changed = root.classList.contains('dark') !== isDark;

  if (animate && changed) {
    root.classList.add(TRANSITION_CLASS);
    window.setTimeout(() => root.classList.remove(TRANSITION_CLASS), TRANSITION_MS);
  }

  root.classList.toggle('dark', isDark);
  root.style.colorScheme = resolved;
}

/**
 * 模块级快照：多个 `useTheme()` 实例共享同一份真值。
 * 只有点「切换」的动作才会更新它，系统偏好变化走下面的 listener。
 */
let snapshot: ThemeMode | null = null;

function getSnapshot(): ThemeMode {
  if (snapshot === null) snapshot = readStoredMode();
  return snapshot;
}

const listeners = new Set<() => void>();

function publish(mode: ThemeMode, animate: boolean): void {
  snapshot = mode;
  applyTheme(resolveTheme(mode), animate);
  try {
    window.localStorage.setItem(THEME_STORAGE_KEY, mode);
  } catch {
    // 存不进去只影响下次打开，本次仍然生效
  }
  for (const listener of listeners) listener();
}

/**
 * ```tsx
 * const { mode, resolved, setMode, toggle } = useTheme();
 * ```
 *
 * 在多个组件里各自调用是安全的：状态与 DOM 通过模块级快照 + `storage` 事件同步。
 */
export function useTheme(): UseThemeResult {
  const [mode, setModeState] = useState<ThemeMode>(getSnapshot);
  const [resolved, setResolved] = useState<ResolvedTheme>(() => resolveTheme(getSnapshot()));
  // 记录本次渲染是否首次挂载：首次挂载不播放过渡（内联脚本已经一次性定好颜色）
  const mounted = useRef(false);

  // 订阅模块级广播
  useEffect(() => {
    const listener = () => {
      const next = getSnapshot();
      setModeState(next);
      setResolved(resolveTheme(next));
    };
    listeners.add(listener);
    return () => {
      listeners.delete(listener);
    };
  }, []);

  // 页面加载后补一次：内联脚本已经设了 class，这里只同步 React 状态
  useEffect(() => {
    if (mounted.current) return;
    mounted.current = true;
    const current = getSnapshot();
    setModeState(current);
    setResolved(resolveTheme(current));
    applyTheme(resolveTheme(current), false);
  }, []);

  // 跟随系统时监听系统切换
  useEffect(() => {
    if (mode !== 'system') return;
    if (typeof window === 'undefined' || typeof window.matchMedia !== 'function') return;
    const media = window.matchMedia(DARK_QUERY);
    const onChange = (event: MediaQueryListEvent) => {
      const next: ResolvedTheme = event.matches ? 'dark' : 'light';
      setResolved(next);
      applyTheme(next, true);
    };
    media.addEventListener('change', onChange);
    return () => media.removeEventListener('change', onChange);
  }, [mode]);

  // 其他标签页改了主题时同步过来
  useEffect(() => {
    if (typeof window === 'undefined') return;
    const onStorage = (event: StorageEvent) => {
      if (event.key !== THEME_STORAGE_KEY) return;
      const next: ThemeMode = isThemeMode(event.newValue) ? event.newValue : 'system';
      snapshot = next;
      setModeState(next);
      const applied = resolveTheme(next);
      setResolved(applied);
      applyTheme(applied, true);
    };
    window.addEventListener('storage', onStorage);
    return () => window.removeEventListener('storage', onStorage);
  }, []);

  const setMode = useCallback((next: ThemeMode) => {
    // publish 会立刻改 DOM 并广播，React 状态由 listener 统一刷新
    publish(next, true);
    if (snapshot === next) {
      // 值没变时 publish 也会广播，这里不用额外处理；显式设置一次保证首帧一致
      setModeState(next);
      setResolved(resolveTheme(next));
    }
  }, []);

  const toggle = useCallback(() => {
    const current = resolveTheme(getSnapshot());
    publish(current === 'dark' ? 'light' : 'dark', true);
  }, []);

  return useMemo(() => ({ mode, resolved, setMode, toggle }), [mode, resolved, setMode, toggle]);
}
