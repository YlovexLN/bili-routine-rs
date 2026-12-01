/**
 * 日期 / 时间格式化。
 *
 * 后端时间一律是 RFC3339（UTC）；这里统一按浏览器本地时区展示，
 * 并做「相对时间」的友好化（刚刚 / 3 分钟前 / 今天 09:12 …）。
 */

const MINUTE = 60_000;
const HOUR = 60 * MINUTE;
const DAY = 24 * HOUR;

function parse(input: string | null | undefined): Date | null {
  if (!input) return null;
  const date = new Date(input);
  return Number.isNaN(date.getTime()) ? null : date;
}

function pad(value: number): string {
  return String(value).padStart(2, '0');
}

/** `HH:mm:ss`，日志行用。 */
export function formatClock(input: string | null | undefined): string {
  const date = parse(input);
  if (!date) return '--:--:--';
  return `${pad(date.getHours())}:${pad(date.getMinutes())}:${pad(date.getSeconds())}`;
}

/** `YYYY-MM-DD HH:mm:ss`，需要精确时间时用。 */
export function formatDateTime(input: string | null | undefined): string {
  const date = parse(input);
  if (!date) return '—';
  return (
    `${date.getFullYear()}-${pad(date.getMonth() + 1)}-${pad(date.getDate())} ` +
    `${pad(date.getHours())}:${pad(date.getMinutes())}:${pad(date.getSeconds())}`
  );
}

/** 相对时间：刚刚 / N 分钟前 / N 小时前 / 昨天 HH:mm / MM-DD HH:mm。 */
export function formatRelative(input: string | null | undefined, now: number = Date.now()): string {
  const date = parse(input);
  if (!date) return '从未运行';

  const diff = now - date.getTime();
  if (diff < 0) return formatDateTime(input);
  if (diff < MINUTE) return '刚刚';
  if (diff < HOUR) return `${Math.floor(diff / MINUTE)} 分钟前`;
  if (diff < DAY) return `${Math.floor(diff / HOUR)} 小时前`;
  if (diff < 2 * DAY) return `昨天 ${pad(date.getHours())}:${pad(date.getMinutes())}`;
  return `${pad(date.getMonth() + 1)}-${pad(date.getDate())} ${pad(date.getHours())}:${pad(date.getMinutes())}`;
}
