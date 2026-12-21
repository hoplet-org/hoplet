import { infiniteQueryOptions } from '@tanstack/react-query'
import { api, unwrap, type Schemas } from '@/api/client'
import { parseAuditPaginationHeaders } from '@/lib/audit-helpers'

export type AuditEntry = Schemas['AuditEntry']

export const AUDIT_PAGE_SIZE = 50

export const auditInfiniteQuery = (filters: { q?: string; since?: string; until?: string }) =>
  infiniteQueryOptions({
    queryKey: ['audit', 'paged', filters.q ?? '', filters.since ?? '', filters.until ?? ''] as const,
    queryFn: async ({ pageParam, signal }) => {
      const request = api.GET('/api/v1/audit', {
        params: { query: { ...filters, limit: AUDIT_PAGE_SIZE, before: pageParam ?? undefined } },
        signal,
      })
      const entries = await unwrap(request)
      const { response } = await request
      return { entries, ...parseAuditPaginationHeaders(response.headers) }
    },
    initialPageParam: null as string | null,
    getNextPageParam: (lastPage) => (lastPage.hasMore ? (lastPage.nextCursor ?? undefined) : undefined),
  })
