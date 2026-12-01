/**
 * 极简 history 路由。
 *
 * 工程没有引入 react-router（`package.json` 里没有该依赖），而页面只有 5 条固定路径，
 * 所以这里用 `pushState` + `popstate` 手写一个够用的实现：
 *
 * * 服务端 `src/web/spa.rs` 对任何非 `/api`、非 `/assets` 的路径都回退 `index.html`，
 *   所以客户端路由不会 404。
 * * 提供 `usePathname` / `navigate` / `useParams` / `Link`，API 与 react-router 对齐，
 *   以后若真要换库，调用方基本不用改。
 *
 * 约定：**不要**绕过 `navigate` 直接改 `history` 或 `location`，否则不会触发重渲染。
 */

import * as React from 'react';

export interface NavigateOptions {
  /** 用 `replaceState` 而不是 `pushState`（登录跳转等不该留历史记录的场景）。 */
  replace?: boolean;
  /** 透传给 `history.state`。 */
  state?: unknown;
}

interface RouterContextValue {
  pathname: string;
  navigate: (to: string, options?: NavigateOptions) => void;
}

const RouterContext = React.createContext<RouterContextValue | null>(null);

/** 去掉查询串与 hash，并抹掉结尾的 `/`（根路径保留为 `/`）。 */
function normalize(rawPath: string): string {
  const path = rawPath.split('#')[0]?.split('?')[0] ?? '/';
  if (path.length > 1 && path.endsWith('/')) return path.replace(/\/+$/, '');
  return path === '' ? '/' : path;
}

function currentPath(): string {
  return normalize(window.location.pathname);
}

/** 是否是可交给 `pushState` 的同源站内路径。 */
function isInternal(to: string): boolean {
  return to.startsWith('/') && !to.startsWith('//');
}

/**
 * 路由上下文 Provider。`App` 在最外层包一次，其余组件用下面的 hooks。
 */
export function RouterProvider({ children }: { children: React.ReactNode }) {
  const [pathname, setPathname] = React.useState<string>(currentPath);

  React.useEffect(() => {
    const sync = () => setPathname(currentPath());
    // 浏览器前进 / 后退
    window.addEventListener('popstate', sync);
    // React 挂载时 URL 可能与首次读到的不同（例如别处已经 pushState 过）
    sync();
    return () => window.removeEventListener('popstate', sync);
  }, []);

  const navigate = React.useCallback((to: string, options: NavigateOptions = {}) => {
    // 外链直接交给浏览器；站内路径才走 history
    if (!isInternal(to)) {
      window.location.assign(to);
      return;
    }
    // 同一地址重复点击不用再推一条历史（查询串不同则仍要跳）
    if (to === window.location.pathname + window.location.search + window.location.hash) return;

    if (options.replace) {
      window.history.replaceState(options.state ?? null, '', to);
    } else {
      window.history.pushState(options?.state ?? null, '', to);
    }
    setPathname(normalize(to));
    // 新页面从顶部开始，符合「点导航 = 换页」的预期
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

/** 当前路径，已去掉结尾的 `/`：`/`、`/tasks`、`/logs`、`/settings`、`/login`… */
export function usePathname(): string {
  return useRouterContext().pathname;
}

/** 跳转。返回的函数引用稳定，可安全放进依赖数组。 */
export function navigate(to: string, options: NavigateOptions = {}): void {
  // 在组件外也能调用：直接操作 history，再派发 popstate 让订阅者刷新。
  // 组件内请优先用 `useNavigate()`，否则路径变化不会触发本组件重渲染。
  if (!isInternal(to)) {
    window.location.assign(to);
    return;
  }
  if (options.replace) {
    window.history.replaceState(options.state ?? null, '', to);
  } else {
    window.history.pushState(options.state ?? null, '', to);
  }
  // 手动派发 popstate，让 Provider 的监听器同步更新（与浏览器行为一致）
  window.dispatchEvent(new PopStateEvent('popstate', { state: options.state ?? null }));
}

/** 组件内使用的跳转函数。 */
export function useNavigate(): (to: string, options?: NavigateOptions) => void {
  return useRouterContext().navigate;
}

/**
 * 从路径里取路号参数。
 *
 * 目前只支持 `/tasks/:id` 这一种形态；其它路径返回空对象。
 * 泛型只约束返回值形状，`id` 是否真的在路径里是运行期的事，所以断言是无害的。
 */
export function useParams(): { id?: string } {
  const pathname = usePathname();
  const match = /^\/tasks\/([^/]+)$/.exec(pathname);
  if (!match || !match[1]) return {};
  const raw = match[1];
  try {
    return { id: decodeURIComponent(raw) };
  } catch {
    // 非法百分号编码（`%E4%` 之类）时原样返回，不抛异常
    return { id: raw };
  }
}

export interface LinkProps extends Omit<React.AnchorHTMLAttributes<HTMLAnchorElement>, 'href'> {
  to: string;
}

/**
 * 站内链接。
 *
 * 保留 `href`（右键新开标签 / 中键点击可用），左键普通点击时拦截并走 `navigate`。
 * `target` / 修饰键点击不拦截，交给浏览器。
 */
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
