export function parseAuditPaginationHeaders(headers: Pick<Headers, 'get'>): {
  nextCursor: string | null
  hasMore: boolean
} {
  const rawCursor = headers.get('x-hoplet-next-cursor')?.trim() || null
  const rawHasMore = headers.get('x-hoplet-has-more')?.trim().toLowerCase()
  const hasMore = rawHasMore === 'true' || rawCursor !== null
  return { nextCursor: rawCursor, hasMore }
}

export function isAuditDateRangeInvalid(since: string, until: string): boolean {
  const s = since.trim()
  const u = until.trim()
  return Boolean(s && u && s > u)
}

export function formatAuditDateSpan(
  entries: readonly { created_at: string }[],
  formatDate: (iso: string) => string,
): string | null {
  if (entries.length === 0) return null
  const newest = entries[0]?.created_at
  const oldest = entries[entries.length - 1]?.created_at
  if (!newest || !oldest) return null
  const oldestText = formatDate(oldest)
  const newestText = formatDate(newest)
  return oldestText === newestText ? newestText : `${oldestText} – ${newestText}`
}
