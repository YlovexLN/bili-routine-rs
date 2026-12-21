/** 亮暗主题切换 hook（存储 key 需与 `web/index.html` 防闪烁脚本保持一致）。 */

import { useCallback, useEffect, useMemo, useRef, useState } from 'react';

export const THEME_STORAGE_KEY = 'bilitask-theme';

export type ThemeMode = 'light' | 'dark' | 'system';
export type ResolvedTheme = 'light' | 'dark';

export interface UseThemeResult {
  mode: ThemeMode;
  resolved: ResolvedTheme;
  setMode: (mode: ThemeMode) => void;
  toggle: () => void;
}

const DARK_QUERY = '(prefers-color-scheme: dark)';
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
    // ignore
  }
  for (const listener of listeners) listener();
}

export function useTheme(): UseThemeResult {
  const [mode, setModeState] = useState<ThemeMode>(getSnapshot);
  const [resolved, setResolved] = useState<ResolvedTheme>(() => resolveTheme(getSnapshot()));
  const mounted = useRef(false);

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

  useEffect(() => {
    if (mounted.current) return;
    mounted.current = true;
    const current = getSnapshot();
    setModeState(current);
    setResolved(resolveTheme(current));
    applyTheme(resolveTheme(current), false);
  }, []);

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
    publish(next, true);
    if (snapshot === next) {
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
