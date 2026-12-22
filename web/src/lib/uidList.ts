/** 黑白名单 UID 字符串与数组互转：只保留正整数 UID，保持顺序并去重。 */

function normalizeUid(raw: string): string | null {
  const token = raw.trim();
  if (!/^\d+$/.test(token)) return null;
  const uid = token.replace(/^0+/, '');
  return uid === '' ? null : uid;
}

export function parseUidList(raw: string): string[] {
  const seen = new Set<string>();
  const result: string[] = [];
  for (const part of raw.split(/[,，;；\s]+/)) {
    const uid = normalizeUid(part);
    if (uid === null || seen.has(uid)) continue;
    seen.add(uid);
    result.push(uid);
  }
  return result;
}

export function joinUidList(uids: readonly string[]): string {
  const seen = new Set<string>();
  const result: string[] = [];
  for (const raw of uids) {
    const uid = normalizeUid(raw);
    if (uid === null || seen.has(uid)) continue;
    seen.add(uid);
    result.push(uid);
  }
  return result.join(',');
}
