/** 订阅 `/api/logs/stream` SSE 事件流，含指数退避重连与缓冲裁剪。 */

import { useCallback, useEffect, useRef, useState } from 'react';

import { isEventEnvelope } from '@/api/types';
import type { EventEnvelope, EventKind } from '@/api/types';

export const SSE_PATH = '/api/logs/stream';
export const DEFAULT_MAX_LINES = 500;

const RECONNECT_BASE_MS = 1_000;
const RECONNECT_MAX_MS = 30_000;

export interface SseLine extends EventEnvelope {
  seq: number;
  receivedAt: string;
}

export interface UseSseOptions {
  enabled?: boolean;
  maxLines?: number;
  url?: string;
  onEvent?: (line: SseLine) => void;
  shouldReconnect?: () => boolean;
}

export interface UseSseResult {
  lines: SseLine[];
  connected: boolean;
  error: string | null;
  reconnect: () => void;
  clear: () => void;
}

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
  }, [enabled, url]);
  useEffect(() => {
    setLines((previous) =>
      previous.length > maxLines ? previous.slice(previous.length - maxLines) : previous,
    );
  }, [maxLines]);

  return { lines, connected, error, reconnect, clear };
}
