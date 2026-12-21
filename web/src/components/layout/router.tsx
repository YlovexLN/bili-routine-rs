/** 极简 History API 路由。 */

import * as React from 'react';

export interface NavigateOptions {
  replace?: boolean;
  state?: unknown;
}

interface RouterContextValue {
  pathname: string;
  navigate: (to: string, options?: NavigateOptions) => void;
}

const RouterContext = React.createContext<RouterContextValue | null>(null);

function normalize(rawPath: string): string {
  const path = rawPath.split('#')[0]?.split('?')[0] ?? '/';
  if (path.length > 1 && path.endsWith('/')) return path.replace(/\/+$/, '');
  return path === '' ? '/' : path;
}

function currentPath(): string {
  return normalize(window.location.pathname);
}

function isInternal(to: string): boolean {
  return to.startsWith('/') && !to.startsWith('//');
}

export function RouterProvider({ children }: { children: React.ReactNode }) {
  const [pathname, setPathname] = React.useState<string>(currentPath);

  React.useEffect(() => {
    const sync = () => setPathname(currentPath());
    window.addEventListener('popstate', sync);
    sync();
    return () => window.removeEventListener('popstate', sync);
  }, []);

  const navigate = React.useCallback((to: string, options: NavigateOptions = {}) => {
    if (!isInternal(to)) {
      window.location.assign(to);
      return;
    }
    if (to === window.location.pathname + window.location.search + window.location.hash) return;

    if (options.replace) {
      window.history.replaceState(options.state ?? null, '', to);
    } else {
      window.history.pushState(options?.state ?? null, '', to);
    }
    setPathname(normalize(to));
    window.scrollTo({ top: 0 });
  }, []);

  const value = React.useMemo(() => ({ pathname, navigate }), [pathname, navigate]);

  return <RouterContext.Provider value={value}>{children}</RouterContext.Provider>;
}

function useRouterContext(): RouterContextValue {
  const ctx = React.useContext(RouterContext);
  if (!ctx) {
    throw new Error('路由 hook 必须在 <RouterProvider> 内部使用（见 main.tsx / App.tsx）');
  }
  return ctx;
}

export function usePathname(): string {
  return useRouterContext().pathname;
}

/** 组件外跳转：写入 history 并派发 popstate 通知 Provider。 */
export function navigate(to: string, options: NavigateOptions = {}): void {
  if (!isInternal(to)) {
    window.location.assign(to);
    return;
  }
  if (options.replace) {
    window.history.replaceState(options.state ?? null, '', to);
  } else {
    window.history.pushState(options.state ?? null, '', to);
  }
  window.dispatchEvent(new PopStateEvent('popstate', { state: options.state ?? null }));
}

export function useNavigate(): (to: string, options?: NavigateOptions) => void {
  return useRouterContext().navigate;
}

export function useParams(): { id?: string } {
  const pathname = usePathname();
  const match = /^\/tasks\/([^/]+)$/.exec(pathname);
  if (!match || !match[1]) return {};
  const raw = match[1];
  try {
    return { id: decodeURIComponent(raw) };
  } catch {
    return { id: raw };
  }
}

export interface LinkProps extends Omit<React.AnchorHTMLAttributes<HTMLAnchorElement>, 'href'> {
  to: string;
}

export function Link({ to, onClick, ...props }: LinkProps) {
  const nav = useNavigate();
  return (
    <a
      {...props}
      href={to}
      onClick={(event) => {
        onClick?.(event);
        if (event.defaultPrevented) return;
        if (event.button !== 0) return;
        if (event.metaKey || event.ctrlKey || event.shiftKey || event.altKey) return;
        if (props.target && props.target !== '_self') return;
        event.preventDefault();
        nav(to);
      }}
    />
  );
}
