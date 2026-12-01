/**
 * SSE 订阅：`GET /api/logs/stream`。
 *
 * 后端实现见 `src/web/sse.rs`：
 * * `event:` 是事件类别（`task_log` / `run_started` / `run_finished` / `scheduler_changed` / `error`）
 * * `data:` 是 `EventEnvelope` 的 JSON
 * * 每 15 秒发一行注释式心跳 `: ping`
 *
 * `EventSource` 收不到自定义响应头，所以认证只能靠会话 Cookie（`withCredentials` 同源自动带上）。
 * 断线由浏览器自己重连（`Last-Event-ID` 后端没实现，重连会丢这期间的事件），
 * 这里再叠一层带退避的手动重连，用于兜住「浏览器直接判定为关闭」的情况。
 */

import { useCallback, useEffect, useRef, useState } from 'react';

import { isEventEnvelope } from '@/api/types';
import type { EventEnvelope, EventKind } from '@/api/types';

/** SSE 端点。 */
export const SSE_PATH = '/api/logs/stream';

/** 事件缓冲区上限，超出丢弃最旧的（日志页只需要看最近若干条）。 */
export const DEFAULT_MAX_LINES = 500;

const RECONNECT_BASE_MS = 1_000;
const RECONNECT_MAX_MS = 30_000;

export interface SseLine extends EventEnvelope {
  /** 前端本地序号，用于 React key（后端事件没有 id）。 */
  seq: number;
  /** 本地收到时间（ISO 字符串）；后端事件不含时间戳。 */
  receivedAt: string;
}

export interface UseSseOptions {
  /** 是否连接，默认 `true`。 */
  enabled?: boolean;
  /** 缓冲区上限，默认 {@link DEFAULT_MAX_LINES}。 */
  maxLines?: number;
  /** 自定义端点，默认 {@link SSE_PATH}。 */
  url?: string;
  /** 收到事件时的回调（每收到一条都会调用）。 */
  onEvent?: (line: SseLine) => void;
  /**
   * 重连前是否会话失效的判断。返回 `true` 时不再重连（例如已 401）。
   * 不传则一直重试。
   */
  shouldReconnect?: () => boolean;
}

export interface UseSseResult {
  /** 按到达顺序排列的事件，最多 `maxLines` 条。 */
  lines: SseLine[];
  /** `EventSource` 当前是否处于 open 状态。 */
  connected: boolean;
  /** 连不上或刚断线的提示（可展示）。 */
  error: string | null;
  /** 主动断开并重连（例如切换账号后清空当前缓冲）。 */
  reconnect: () => void;
  /** 清空 `lines`。 */
  clear: () => void;
}

/** 解析 `data:`。后端可能发心跳或非 JSON，解析失败返回 `null`。 */
function parseEnvelope(raw: string): EventEnvelope | null {
  const text = raw.trim();
  if (!text) return null;
  try {
    const value: unknown = JSON.parse(text);
    return isEventEnvelope(value) ? value : null;
  } catch {
    return null;
  }
}

/**
 * 订阅任务日志流。
 *
 * ```tsx
 * const { lines, connected } = useSse({ maxLines: 200 });
 * ```
 */
export function useSse(options: UseSseOptions = {}): UseSseResult {
  const {
    enabled = true,
    maxLines = DEFAULT_MAX_LINES,
    url = SSE_PATH,
    onEvent,
    shouldReconnect,
  } = options;

  const [lines, setLines] = useState<SseLine[]>([]);
  const [connected, setConnected] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [, setGeneration] = useState(0);

  const sourceRef = useRef<EventSource | null>(null);
  const timerRef = useRef<number | null>(null);
  const attemptRef = useRef(0);
  const seqRef = useRef(0);
  // 用 ref 存回调，避免回调变化触发重连
  const onEventRef = useRef(onEvent);
  const shouldReconnectRef = useRef(shouldReconnect);
  onEventRef.current = onEvent;
  shouldReconnectRef.current = shouldReconnect;

  const clear = useCallback(() => setLines([]), []);

  const reconnect = useCallback(() => {
    setGeneration((n) => n + 1);
  }, []);

  useEffect(() => {
    if (!enabled) {
      setConnected(false);
      return;
    }

    let disposed = false;

    const cleanupSource = () => {
      if (sourceRef.current) {
        sourceRef.current.close();
        sourceRef.current = null;
      }
    };

    const scheduleReconnect = () => {
      if (disposed) return;
      if (shouldReconnectRef.current && !shouldReconnectRef.current()) return;
      const attempt = attemptRef.current;
      attemptRef.current = attempt + 1;
      const delay = Math.min(
        RECONNECT_MAX_MS,
        RECONNECT_BASE_MS * 2 ** Math.min(attempt, 5),
      );
      timerRef.current = window.setTimeout(() => {
        timerRef.current = null;
        connect();
      }, delay);
    };

    const handle = (raw: string, eventKind: string | undefined) => {
      const envelope = parseEnvelope(raw);
      if (!envelope) return;
      // `event:` 字段更可靠地标明类别，缺失时用 payload 里的 kind
      const kind: EventKind | (string & {}) =
        eventKind && eventKind !== 'message' ? eventKind : envelope.kind;
      const line: SseLine = {
        ...envelope,
        kind,
        seq: seqRef.current++,
        receivedAt: new Date().toISOString(),
      };
      setLines((previous) => {
        const next = previous.concat(line);
        return next.length > maxLines ? next.slice(next.length - maxLines) : next;
      });
      onEventRef.current?.(line);
    };

    const connect = () => {
      if (disposed) return;
      cleanupSource();
      const source = new EventSource(url, { withCredentials: true });
      sourceRef.current = source;

      source.onopen = () => {
        if (disposed) return;
        attemptRef.current = 0;
        setConnected(true);
        setError(null);
      };

      // 后端按 EventKind 命名事件，逐个监听；`onmessage` 只兜没有 event 字段的消息
      const kinds: EventKind[] = [
        'task_log',
        'run_started',
        'run_finished',
        'scheduler_changed',
        'error',
      ];
      for (const kind of kinds) {
        source.addEventListener(kind, (event) => {
          if (event instanceof MessageEvent) handle(String(event.data), kind);
        });
      }
      source.onmessage = (event: MessageEvent) => {
        handle(String(event.data), undefined);
      };

      source.onerror = () => {
        if (disposed) return;
        setConnected(false);
        // `EventSource` 自己会重连；CONNECTING 说明还在尝试，交给浏览器
        if (source.readyState !== EventSource.CLOSED) {
          setError('日志流连接中断，正在重连');
          return;
        }
        setError('日志流已断开，正在重试');
        cleanupSource();
        scheduleReconnect();
      };
    };

    connect();

    return () => {
      disposed = true;
      if (timerRef.current !== null) {
        window.clearTimeout(timerRef.current);
        timerRef.current = null;
      }
      cleanupSource();
      setConnected(false);
    };
    // maxLines 变化不重连，只在 setLines 里按新上限裁剪
  }, [enabled, url]);

  // maxLines 调小时立即裁剪
  useEffect(() => {
    setLines((previous) =>
      previous.length > maxLines ? previous.slice(previous.length - maxLines) : previous,
    );
  }, [maxLines]);

  return { lines, connected, error, reconnect, clear };
}
