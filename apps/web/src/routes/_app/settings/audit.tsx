import { useInfiniteQuery, useQuery } from '@tanstack/react-query'
import { Link, createFileRoute, useNavigate } from '@tanstack/react-router'
import { ChevronRight, ScrollText, Search, ShieldAlert, X } from 'lucide-react'
import { useEffect, useMemo, useRef, useState } from 'react'
import { auditInfiniteQuery, type AuditEntry } from '@/api/audit'
import { meQuery } from '@/api/queries'
import { Page, Panel } from '@hoplet/ui/app/page'
import { CopyButton } from '@/components/app/copy-button'
import { EmptyState, ErrorState } from '@/components/app/state'
import { Banner, BannerDescription, BannerTitle } from '@hoplet/ui/banner'
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from '@hoplet/ui/dialog'
import { Input } from '@hoplet/ui/input'
import { Table, TableBody, TableCell, TableHead, TableHeader, TableRow } from '@hoplet/ui/table'
import { Tooltip } from '@hoplet/ui/tooltip'
import { Button, buttonVariants } from '@/components/ui/button'
import { Skeleton } from '@/components/ui/skeleton'
import { Spinner } from '@/components/ui/spinner'
import { formatAuditDateSpan, isAuditDateRangeInvalid } from '@/lib/audit-helpers'
import { fullDate, fullDateWithSeconds, timeAgo } from '@/lib/format'
import { hasRole } from '@/lib/nav'

function strParam(value: unknown): string {
  return typeof value === 'string' && value.length <= 200 ? value : ''
}

export const Route = createFileRoute('/_app/settings/audit')({
  staticData: { crumb: 'Audit log' },
  validateSearch: (search: Record<string, unknown>): { q?: string; since?: string; until?: string } => {
    const q = strParam(search.q)
    const since = strParam(search.since)
    const until = strParam(search.until)
    return {
      ...(q ? { q } : {}),
      ...(since ? { since } : {}),
      ...(until ? { until } : {}),
    }
  },
  loaderDeps: ({ search }) => search,
  loader: ({ context, deps }) => {
    const me = context.queryClient.getQueryData(meQuery.queryKey)
    if (!me || !hasRole(me.role, 'admin')) return
    if (isAuditDateRangeInvalid(deps.since ?? '', deps.until ?? '')) return
    void context.queryClient.prefetchInfiniteQuery(
      auditInfiniteQuery({
        q: deps.q || undefined,
        since: deps.since || undefined,
        until: deps.until || undefined,
      }),
    )
  },
  component: AuditPage,
})

const UUID_RE = /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/i

function actionDotClass(action: string): string {
  if (action.includes('delete') || action.includes('revoke') || action.includes('disable') || action.includes('remove') || action.includes('reject')) {
    return 'bg-fail'
  }
  if (action.includes('deploy') || action.includes('create') || action.includes('enable') || action.includes('add') || action.includes('approve')) {
    return 'bg-ok'
  }
  if (action.includes('reveal') || action.includes('rotate') || action.includes('reset')) return 'bg-warn'
  if (action.startsWith('auth.')) return 'bg-busy'
  return 'bg-idle'
}

function summarizeTarget(entry: AuditEntry): { display: string; full: string } {
  const full = [entry.detail, entry.target].filter(Boolean).join(' · ')
  const shortTarget = entry.target
    ? UUID_RE.test(entry.target)
      ? `${entry.target.slice(0, 8)}…`
      : entry.target
    : null
  const display = entry.detail
    ? shortTarget
      ? `${entry.detail} · ${shortTarget}`
      : entry.detail
    : shortTarget ?? ''
  return { display, full }
}

function AuditPage() {
  const me = useQuery(meQuery).data
  const isAdmin = me ? hasRole(me.role, 'admin') : false
  const search = Route.useSearch()
  const navigate = useNavigate({ from: Route.fullPath })

  const [query, setQuery] = useState(search.q ?? '')
  const [debouncedQuery, setDebouncedQuery] = useState(search.q ?? '')
  const lastSyncedQuery = useRef(search.q ?? '')
  const since = search.since ?? ''
  const until = search.until ?? ''
  const [selected, setSelected] = useState<AuditEntry | null>(null)

  useEffect(() => {
    const incoming = search.q ?? ''
    if (incoming === lastSyncedQuery.current) return
    lastSyncedQuery.current = incoming
    setQuery(incoming)
    setDebouncedQuery(incoming)
  }, [search.q])

  useEffect(() => {
    const timer = setTimeout(() => {
      const next = query.trim()
      setDebouncedQuery(next)
      if ((search.q ?? '') !== next) {
        lastSyncedQuery.current = next
        void navigate({
          search: (prev) => ({
            ...prev,
            q: next || undefined,
          }),
          replace: true,
        })
      }
    }, 250)
    return () => clearTimeout(timer)
  }, [query, navigate, search.q])

  const rangeInvalid = isAuditDateRangeInvalid(since, until)
  const hasFilters = Boolean(query.trim() || since || until)

  const audit = useInfiniteQuery({
    ...auditInfiniteQuery({
      q: debouncedQuery || undefined,
      since: since || undefined,
      until: until || undefined,
    }),
    enabled: isAdmin && !rangeInvalid,
  })

  const entries = useMemo(() => audit.data?.pages.flatMap((page) => page.entries) ?? [], [audit.data])
  const visibleSpan = useMemo(() => formatAuditDateSpan(entries, fullDate), [entries])

  function setDateParam(key: 'since' | 'until', value: string) {
    void navigate({
      search: (prev) => ({
        ...prev,
        [key]: value || undefined,
      }),
      replace: true,
    })
  }

  function clearFilters() {
    setQuery('')
    setDebouncedQuery('')
    void navigate({ search: {}, replace: true })
  }

  if (!isAdmin) {
    return (
      <Page title="Audit log">
        <EmptyState
          icon={ShieldAlert}
          title="Admin access required"
          action={
            <Link to="/" className={buttonVariants({ variant: 'outline', size: 'sm' })}>
              Go to overview
            </Link>
          }
        >
          Ask an admin or owner to view organization audit history.
        </EmptyState>
      </Page>
    )
  }

  return (
    <Page title="Audit log">
      <div className="space-y-3">
        <div className="flex flex-wrap items-center gap-2">
          <div className="relative min-w-[200px] flex-1 sm:max-w-sm">
            <Search className="pointer-events-none absolute top-1/2 left-2.5 z-10 size-3.5 -translate-y-1/2 text-muted-foreground" />
            <Input
              size="compact"
              value={query}
              onChange={(e) => setQuery(e.target.value)}
              placeholder="Search action, actor, token, target, detail, or IP…"
              aria-label="Filter audit events"
              className="pl-8 pr-7"
            />
            {query ? (
              <button
                type="button"
                onClick={() => {
                  setQuery('')
                  setDebouncedQuery('')
                  void navigate({ search: (prev) => ({ ...prev, q: undefined }), replace: true })
                }}
                aria-label="Clear search"
                className="absolute top-1/2 right-2 -translate-y-1/2 rounded-sm text-muted-foreground hover:text-foreground focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring"
              >
                <X className="size-3.5" />
              </button>
            ) : null}
          </div>
          <div className="flex flex-wrap items-center gap-2 max-sm:w-full">
            <label className="flex items-center gap-1.5 text-caption text-muted-foreground max-sm:min-w-0 max-sm:flex-1">
              <span>From</span>
              <Input
                type="date"
                size="compact"
                aria-label="From date"
                value={since}
                onChange={(e) => setDateParam('since', e.target.value)}
                className="w-36 font-mono text-caption tabular-nums max-sm:min-w-0 max-sm:w-full"
              />
            </label>
            <label className="flex items-center gap-1.5 text-caption text-muted-foreground max-sm:min-w-0 max-sm:flex-1">
              <span>To</span>
              <Input
                type="date"
                size="compact"
                aria-label="To date"
                value={until}
                onChange={(e) => setDateParam('until', e.target.value)}
                className="w-36 font-mono text-caption tabular-nums max-sm:min-w-0 max-sm:w-full"
              />
            </label>
            {hasFilters ? (
              <Button type="button" variant="ghost" size="sm" onClick={clearFilters}>
                Clear
              </Button>
            ) : null}
          </div>
        </div>

        {rangeInvalid ? (
          <Banner role="alert" status="warning" contrast="high" size="compact">
            <BannerTitle>Invalid date range</BannerTitle>
            <BannerDescription>The start date must be earlier than or equal to the end date.</BannerDescription>
          </Banner>
        ) : audit.isSuccess ? (
          <div className="flex flex-wrap items-center justify-between gap-2 text-caption text-muted-foreground">
            <span className="tabular-nums">
              {entries.length} {entries.length === 1 ? 'event' : 'events'} loaded
              {audit.hasNextPage ? ' · more available' : ''}
            </span>
            {visibleSpan ? <span className="tabular-nums">Range: {visibleSpan}</span> : null}
          </div>
        ) : null}
      </div>

      {rangeInvalid ? null : audit.isPending ? (
        <Panel flush>
          <div className="space-y-2 p-4">
            {Array.from({ length: 6 }, (_, i) => (
              <Skeleton key={i} className="h-8" />
            ))}
          </div>
        </Panel>
      ) : audit.isError && entries.length === 0 ? (
        <ErrorState error={audit.error} onRetry={() => void audit.refetch()} />
      ) : entries.length === 0 ? (
        hasFilters ? (
          <EmptyState
            icon={Search}
            title="No events match"
            action={
              <Button type="button" variant="outline" size="sm" onClick={clearFilters}>
                Clear filters
              </Button>
            }
          >
            Try a different action name, actor, detail keyword, or date range.
          </EmptyState>
        ) : (
          <EmptyState icon={ScrollText} title="Nothing recorded yet">
            Organization actions will appear here.
          </EmptyState>
        )
      ) : (
        <Panel flush>
          <Table>
            <TableHeader>
              <TableRow>
                <TableHead className="pl-4">Action</TableHead>
                <TableHead className="hidden sm:table-cell">Target & detail</TableHead>
                <TableHead className="hidden sm:table-cell">By</TableHead>
                <TableHead className="hidden md:table-cell">From</TableHead>
                <TableHead className="text-right">When</TableHead>
                <TableHead className="w-10 pr-4">
                  <span className="sr-only">Details</span>
                </TableHead>
              </TableRow>
            </TableHeader>
            <TableBody>
              {entries.map((e, index) => {
                const { display: targetDisplay, full: fullTarget } = summarizeTarget(e)
                return (
                  <TableRow
                    key={e.id}
                    index={index}
                    className="cursor-pointer"
                    onClick={() => setSelected(e)}
                  >
                    <TableCell className="pl-4 max-sm:max-w-[43vw]">
                      <span className="inline-flex max-w-full items-center gap-2 font-mono text-caption text-foreground">
                        <span
                          className={`size-1.5 shrink-0 rounded-full ${actionDotClass(e.action)}`}
                          aria-hidden="true"
                        />
                        <span className="truncate">{e.action}</span>
                      </span>
                      {targetDisplay && (
                        <span className="mt-1 block truncate text-caption text-muted-foreground sm:hidden">
                          {targetDisplay}
                        </span>
                      )}
                    </TableCell>
                    <TableCell className="hidden max-w-64 text-muted-foreground sm:table-cell">
                      {targetDisplay ? (
                        <Tooltip content={fullTarget}>
                          <span className="block truncate text-caption text-muted-foreground">
                            {targetDisplay}
                          </span>
                        </Tooltip>
                      ) : (
                        '–'
                      )}
                    </TableCell>
                    <TableCell className="hidden max-w-48 text-foreground sm:table-cell">
                      <Tooltip content={e.token_name ? `${e.actor} via ${e.token_name}` : e.actor}>
                        <span className="block truncate">{e.actor}</span>
                      </Tooltip>
                      {e.token_name ? (
                        <span className="block truncate text-caption text-muted-foreground">
                          via {e.token_name}
                        </span>
                      ) : null}
                    </TableCell>
                    <TableCell className="hidden font-mono text-caption text-muted-foreground tabular-nums md:table-cell">
                      {e.ip ?? '–'}
                    </TableCell>
                    <TableCell className="text-right whitespace-nowrap text-muted-foreground tabular-nums">
                      <Tooltip content={fullDateWithSeconds(e.created_at)}>
                        <time dateTime={e.created_at}>{timeAgo(e.created_at)}</time>
                      </Tooltip>
                    </TableCell>
                    <TableCell className="pr-4 text-right">
                      <Button
                        type="button"
                        variant="ghost"
                        size="icon-sm"
                        aria-label={`Inspect ${e.action} by ${e.actor}`}
                        onClick={(ev) => {
                          ev.stopPropagation()
                          setSelected(e)
                        }}
                      >
                        <ChevronRight className="size-4" />
                      </Button>
                    </TableCell>
                  </TableRow>
                )
              })}
            </TableBody>
          </Table>

          {audit.hasNextPage ? (
            <div className="flex flex-wrap items-center justify-between gap-2 border-t border-border/80 px-4 py-2.5">
              {audit.isFetchNextPageError ? (
                <span className="text-caption text-fail">{audit.error.message}</span>
              ) : (
                <span className="text-caption text-muted-foreground">
                  Older matching events exist in history.
                </span>
              )}
              <Button
                type="button"
                variant="outline"
                size="sm"
                disabled={audit.isFetchingNextPage}
                onClick={() => void audit.fetchNextPage()}
              >
                {audit.isFetchingNextPage ? <Spinner data-icon="inline-start" /> : null}
                {audit.isFetchNextPageError ? 'Retry older events' : 'Load older events'}
              </Button>
            </div>
          ) : null}
        </Panel>
      )}

      <AuditDetailDialog entry={selected} onClose={() => setSelected(null)} />
    </Page>
  )
}

function AuditDetailDialog({ entry, onClose }: { entry: AuditEntry | null; onClose: () => void }) {
  return (
    <Dialog open={entry !== null} onOpenChange={(open) => (open ? undefined : onClose())}>
      <DialogContent>
        <DialogHeader>
          <DialogTitle className="flex flex-wrap items-center gap-2">
            {entry ? (
              <span className="inline-flex items-center gap-2 font-mono text-body font-medium text-foreground">
                <span
                  className={`size-2 shrink-0 rounded-full ${actionDotClass(entry.action)}`}
                  aria-hidden="true"
                />
                {entry.action}
              </span>
            ) : null}
            <span>Event details</span>
          </DialogTitle>
          <DialogDescription>
            {entry ? fullDateWithSeconds(entry.created_at) : ''}
          </DialogDescription>
        </DialogHeader>
        {entry ? (
          <dl className="space-y-3 text-body">
            <div className="space-y-1">
              <dt className="text-caption font-medium text-muted-foreground">Exact timestamp</dt>
              <dd className="flex flex-wrap items-center justify-between gap-2 rounded-md border border-border/80 bg-surface/60 px-2.5 py-1.5">
                <div className="min-w-0 flex-1 space-y-0.5">
                  <div className="text-body text-foreground tabular-nums">
                    {fullDateWithSeconds(entry.created_at)}
                  </div>
                  <time
                    dateTime={entry.created_at}
                    className="block break-all font-mono text-caption text-muted-foreground tabular-nums"
                  >
                    {entry.created_at}
                  </time>
                </div>
                <CopyButton value={entry.created_at} label="Copy exact timestamp" />
              </dd>
            </div>

            <div className="space-y-1">
              <dt className="text-caption font-medium text-muted-foreground">Actor</dt>
              <dd className="flex items-center justify-between gap-2 rounded-md border border-border/80 bg-surface/60 px-2.5 py-1.5">
                <span className="min-w-0 flex-1 break-all text-foreground">{entry.actor}</span>
                <CopyButton value={entry.actor} label="Copy actor" />
              </dd>
            </div>

            {entry.token_name ? (
              <div className="space-y-1">
                <dt className="text-caption font-medium text-muted-foreground">
                  {entry.token_kind === 'device'
                    ? 'Paired device'
                    : entry.token_kind === 'oauth'
                      ? 'Connected app'
                      : 'API token'}
                </dt>
                <dd className="flex items-center justify-between gap-2 rounded-md border border-border/80 bg-surface/60 px-2.5 py-1.5">
                  <span className="min-w-0 flex-1 break-all text-foreground">{entry.token_name}</span>
                  <CopyButton value={entry.token_name} label="Copy token name" />
                </dd>
              </div>
            ) : null}

            <div className="space-y-1">
              <dt className="text-caption font-medium text-muted-foreground">Target</dt>
              <dd>
                {entry.target ? (
                  <div className="flex items-start justify-between gap-2 rounded-md border border-border/80 bg-surface/60 px-2.5 py-1.5">
                    <span className="min-w-0 flex-1 break-all font-mono text-caption text-foreground">
                      {entry.target}
                    </span>
                    <CopyButton value={entry.target} label="Copy target" />
                  </div>
                ) : (
                  <span className="text-muted-foreground">–</span>
                )}
              </dd>
            </div>

            <div className="space-y-1">
              <dt className="text-caption font-medium text-muted-foreground">Detail</dt>
              <dd>
                {entry.detail ? (
                  <div className="flex items-start justify-between gap-2 rounded-md border border-border/80 bg-surface/60 px-2.5 py-1.5">
                    <span className="min-w-0 flex-1 whitespace-pre-wrap [overflow-wrap:anywhere] text-foreground">
                      {entry.detail}
                    </span>
                    <CopyButton value={entry.detail} label="Copy detail" />
                  </div>
                ) : (
                  <span className="text-muted-foreground">–</span>
                )}
              </dd>
            </div>

            <div className="grid grid-cols-1 gap-3 sm:grid-cols-2">
              <div className="space-y-1">
                <dt className="text-caption font-medium text-muted-foreground">Source IP</dt>
                <dd className="font-mono text-caption text-foreground tabular-nums">
                  {entry.ip ?? '–'}
                </dd>
              </div>
              <div className="space-y-1">
                <dt className="text-caption font-medium text-muted-foreground">Event ID</dt>
                <dd className="flex items-center justify-between gap-1">
                  <span className="min-w-0 flex-1 break-all font-mono text-caption text-muted-foreground">
                    {entry.id}
                  </span>
                  <CopyButton value={entry.id} label="Copy event ID" />
                </dd>
              </div>
            </div>
          </dl>
        ) : null}
        <DialogFooter>
          <Button type="button" variant="outline" onClick={onClose}>
            Close
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  )
}
