import { useQuery } from '@tanstack/react-query'
import { createFileRoute, Link } from '@tanstack/react-router'
import { Boxes, ChevronRight, TriangleAlert } from 'lucide-react'
import type { ReactNode } from 'react'

import { appsQuery, budgetQuery, databasesQuery, metricsQuery, systemQuery } from '@/api/queries'
import { Page, Panel } from '@hoplet/ui/app/page'
import { EmptyState, ErrorState, Status, type Tone } from '@/components/app/state'
import { UsagePanel } from '@/components/app/usage'
import { Banner, BannerDescription, BannerTitle } from '@hoplet/ui/banner'
import { SlidingNumber } from '@hoplet/ui/sliding-number'
import { Button } from '@/components/ui/button'
import { Skeleton } from '@/components/ui/skeleton'
import { bytes, fullDate, percent, timeAgo } from '@/lib/format'
import {
  appSortRank,
  collectIncidents,
  formatAppsSummary,
  summarizeApps,
  summarizeDatabases,
} from '@/lib/monitoring'
import { usePreferences } from '@/lib/preferences'
import { APP_STATUS } from '@/lib/status'
import { cn } from '@hoplet/ui/lib/utils'

export const Route = createFileRoute('/_app/')({
  staticData: { crumb: 'Overview' },
  loader: ({ context }) => {
    void context.queryClient.prefetchQuery(systemQuery)
    void context.queryClient.prefetchQuery(appsQuery)
    void context.queryClient.prefetchQuery(databasesQuery)
    void context.queryClient.prefetchQuery(budgetQuery)
    void context.queryClient.prefetchQuery(metricsQuery({ kind: 'host' }, '1h'))
  },
  component: Overview,
})

function Overview() {
  usePreferences()
  const system = useQuery(systemQuery)
  const budget = useQuery(budgetQuery)
  const apps = useQuery(appsQuery)
  const databases = useQuery(databasesQuery)

  const primaryApps = (apps.data ?? []).filter((a) => !a.parent_app_id)
  const dbList = databases.data ?? []
  const appCounts = summarizeApps(primaryApps)
  const dbCounts = summarizeDatabases(dbList)
  const incidents = collectIncidents(primaryApps, dbList)
  const failCount = incidents.filter((i) => i.severity === 'fail').length
  const warnCount = incidents.length - failCount

  const sorted = [...primaryApps].sort(
    (a, b) => appSortRank(a) - appSortRank(b) || b.updated_at.localeCompare(a.updated_at),
  )
  const shown = sorted.slice(0, 8)
  const s = system.data
  const b = budget.data
  const budgetAlert = b && b.status !== 'ok' ? b : null

  const incidentTitle = [
    failCount > 0 ? `${failCount} failed` : null,
    warnCount > 0 ? `${warnCount} restarted` : null,
  ]
    .filter(Boolean)
    .join(' · ')

  const appsSummary = apps.data ? formatAppsSummary(appCounts) : undefined
  const dbSummaryLink =
    dbList.length > 0
      ? `${dbCounts.running}/${dbCounts.total} db${dbCounts.total === 1 ? '' : 's'}`
      : null

  return (
    <Page title="Overview">
      {s && (!s.engine || !s.proxy_ready || s.proxy_sync_ok === false) ? (
        <Banner
          role="alert"
          status={!s.engine || !s.proxy_ready ? 'error' : 'warning'}
          contrast="high"
        >
          <BannerDescription>
            {!s.engine
              ? 'Hoplet cannot reach the container engine, so nothing can be deployed. Check that Docker or Podman is running and that Hoplet may use its socket.'
              : !s.proxy_ready
                ? 'Hoplet cannot reach Caddy, so domains are not being routed. Apps keep running; start Caddy and routes restore on the next deploy.'
                : `Caddy rejected or failed the latest proxy sync: ${s.proxy_sync_error ?? 'unknown error'}`}
          </BannerDescription>
        </Banner>
      ) : null}

      {incidents.length > 0 ? (
        <Panel
          title={`Attention · ${incidentTitle}`}
          tone={failCount > 0 ? 'danger' : 'default'}
          className={failCount === 0 ? 'border border-warn/35 bg-warn/[0.04] shadow-none' : undefined}
          flush
        >
          <ul className="divide-y divide-border/70">
            {incidents.map((item) => (
              <li key={item.key} className="flex flex-wrap items-center gap-x-3 gap-y-1.5 px-4 py-2.5 text-body">
                <Status tone={item.severity} size="compact" className="shrink-0 justify-start sm:w-32">
                  {item.stateLabel}
                </Status>
                <div className="min-w-0 flex-1">
                  <div className="flex min-w-0 flex-wrap items-baseline gap-x-1.5">
                    {item.kind === 'app' ? (
                      <Link
                        to="/apps/$appId"
                        params={{ appId: item.id }}
                        className="truncate font-medium text-foreground underline-offset-4 hover:underline focus-visible:underline focus-visible:outline-none"
                      >
                        {item.name}
                      </Link>
                    ) : (
                      <Link
                        to="/databases"
                        className="truncate font-medium text-foreground underline-offset-4 hover:underline focus-visible:underline focus-visible:outline-none"
                      >
                        {item.name}
                      </Link>
                    )}
                    <span className="max-w-full truncate text-caption text-muted-foreground" title={item.projectName}>
                      {item.kind === 'app' ? 'App' : 'Database'} · {item.projectName}
                    </span>
                  </div>
                  <p className="truncate text-caption text-muted-foreground" title={item.reason}>
                    {item.reason}
                  </p>
                </div>
                <div className="flex shrink-0 items-center gap-2">
                  {item.at ? (
                    <time
                      dateTime={item.at}
                      title={fullDate(item.at)}
                      className="hidden whitespace-nowrap text-caption text-muted-foreground tabular-nums sm:inline"
                    >
                      {timeAgo(item.at)}
                    </time>
                  ) : null}
                  {item.kind === 'app' ? (
                    <Button
                      variant="outline"
                      size="sm"
                      nativeButton={false}
                      render={<Link to="/apps/$appId/logs" params={{ appId: item.id }} />}
                    >
                      Logs
                    </Button>
                  ) : (
                    <Button variant="outline" size="sm" nativeButton={false} render={<Link to="/databases" />}>
                      Databases
                    </Button>
                  )}
                </div>
              </li>
            ))}
          </ul>
        </Panel>
      ) : null}

      <Panel
        title="Apps"
        description={appsSummary}
        actions={
          <div className="flex items-center gap-2">
            {dbSummaryLink ? (
              <Link
                to="/databases"
                className="text-caption whitespace-nowrap text-muted-foreground tabular-nums underline-offset-4 hover:text-foreground hover:underline focus-visible:underline focus-visible:outline-none"
              >
                {dbSummaryLink}
              </Link>
            ) : null}
            <Button variant="outline" size="sm" nativeButton={false} render={<Link to="/projects" />}>
              All projects
            </Button>
          </div>
        }
        flush={apps.isPending || shown.length > 0}
      >
        {apps.isPending ? (
          <div className="flex flex-col gap-3 p-4">
            <Skeleton className="h-5 w-full" />
            <Skeleton className="h-5 w-4/5" />
            <Skeleton className="h-5 w-3/5" />
          </div>
        ) : apps.isError ? (
          <ErrorState error={apps.error} onRetry={() => void apps.refetch()} />
        ) : shown.length === 0 ? (
          <EmptyState
            icon={Boxes}
            title="Nothing deployed yet"
            action={
              <Button nativeButton={false} render={<Link to="/projects" />}>
                Go to projects
              </Button>
            }
          >
            Create a project and add an app from GitHub, a Git URL, or a container image.
          </EmptyState>
        ) : (
          <ul className="divide-y divide-border/80">
            {shown.map((app) => {
              const look = app.sleeping
                ? { tone: 'idle' as const, label: 'Sleeping' }
                : (APP_STATUS[app.status] ?? { tone: 'idle' as const, label: app.status })
              const restarted = app.status === 'running' && !app.sleeping && !!app.last_crash
              return (
                <li key={app.id}>
                  <Link
                    to="/apps/$appId"
                    params={{ appId: app.id }}
                    className="group grid grid-cols-[minmax(0,1fr)_auto_auto] items-center gap-x-4 px-4 py-2.5 text-body transition-colors outline-none hover:bg-hover focus-visible:bg-hover sm:grid-cols-[minmax(0,1fr)_9.5rem_7.5rem_1rem] md:grid-cols-[minmax(0,1fr)_minmax(0,14rem)_9.5rem_8.5rem_1rem]"
                  >
                    <span className="min-w-0 truncate">
                      <span className="font-medium text-foreground">{app.name}</span>
                      <span className="text-muted-foreground"> · {app.project_name}</span>
                    </span>
                    <span className="hidden truncate font-mono text-caption text-muted-foreground md:block">
                      {app.domains[0] ?? ''}
                    </span>
                    <Status
                      tone={restarted ? 'warn' : look.tone}
                      size="compact"
                      className="shrink-0 justify-start"
                    >
                      {restarted ? 'Running · restarted' : look.label}
                    </Status>
                    <time
                      dateTime={app.updated_at}
                      title={fullDate(app.updated_at)}
                      className="hidden shrink-0 text-right text-caption whitespace-nowrap text-muted-foreground tabular-nums sm:block"
                    >
                      {timeAgo(app.updated_at)}
                    </time>
                    <ChevronRight
                      className="size-4 shrink-0 text-muted-foreground/60 transition-transform group-hover:translate-x-0.5"
                      aria-hidden="true"
                    />
                  </Link>
                </li>
              )
            })}
            {sorted.length > shown.length ? (
              <li className="px-4 py-2.5 text-body text-muted-foreground">
                and {sorted.length - shown.length} more under{' '}
                <Link to="/projects" className="font-medium text-foreground underline-offset-4 hover:underline">
                  Projects
                </Link>
              </li>
            ) : null}
          </ul>
        )}
      </Panel>

      {system.isError ? (
        <Panel>
          <ErrorState error={system.error} onRetry={() => void system.refetch()} />
        </Panel>
      ) : (
        <section
          aria-label="Host capacity and status"
          className="grid overflow-hidden rounded-xl bg-card shadow-[var(--shadow-2)] sm:grid-cols-2 lg:grid-cols-4 [&>div]:border-b [&>div]:border-border/80 [&>div:last-child]:border-b-0 sm:[&>div:nth-child(odd)]:border-r sm:[&>div:nth-child(n+3)]:border-b-0 lg:[&>div]:border-b-0 lg:[&>div]:border-r lg:[&>div:last-child]:border-r-0"
        >
          <Gauge label="CPU" ready={!!s} used={s ? Math.round(s.cpu_percent) : 0} detail="all cores" />
          <Gauge
            label="Memory in use"
            ready={!!s}
            used={s ? percent(s.memory_used, s.memory_total) : 0}
            detail={s ? `${bytes(s.memory_used)} / ${bytes(s.memory_total)}` : ''}
            note={
              b && b.status !== 'ok' ? (
                <span
                  className={cn(
                    'flex items-center gap-1.5 truncate text-caption font-medium tabular-nums',
                    b.status === 'error' ? 'text-fail-text' : 'text-warn-text',
                  )}
                >
                  <TriangleAlert
                    className={cn('size-3.5 shrink-0', b.status === 'error' ? 'text-fail-text' : 'text-warn-text')}
                    aria-hidden="true"
                  />
                  <span className="truncate">
                    Allocated {bytes(b.guaranteed_high_bytes)} ({b.overcommit_ratio.toFixed(2)}x)
                  </span>
                </span>
              ) : null
            }
          />
          <Gauge
            label="Disk"
            ready={!!s}
            used={s ? percent(s.disk_used, s.disk_total) : 0}
            detail={s && s.disk_total > 0 ? `${bytes(s.disk_total - s.disk_used)} free` : 'not available'}
          />
          <div className="flex flex-col justify-center gap-2 px-4 py-3.5 text-body">
            {s ? (
              <>
                <Health tone={s.engine ? 'ok' : 'fail'} label="Engine">
                  {s.engine ? `${s.engine} ${s.engine_version ?? ''}`.trim() : 'Unreachable'}
                </Health>
                <Health
                  tone={!s.proxy_ready ? 'fail' : s.proxy_sync_ok === false ? 'warn' : 'ok'}
                  label="Proxy"
                >
                  {!s.proxy_ready
                    ? 'Caddy unreachable'
                    : s.proxy_sync_ok === false
                      ? 'Caddy sync error'
                      : 'Caddy serving'}
                </Health>
                <div className="flex items-center justify-between gap-3 pt-0.5 text-caption text-muted-foreground">
                  <span>Hoplet</span>
                  <span className="font-mono tabular-nums">v{s.version}</span>
                </div>
              </>
            ) : (
              <>
                <Skeleton className="h-4 w-40" />
                <Skeleton className="h-4 w-36" />
                <Skeleton className="h-3.5 w-24" />
              </>
            )}
          </div>
        </section>
      )}

      {budgetAlert ? (
        <Banner
          role="alert"
          status={budgetAlert.status === 'error' ? 'error' : 'warning'}
          contrast="low"
          size="compact"
        >
          <BannerTitle>
            {budgetAlert.status === 'error' ? 'Allocated limits exceed host budget' : 'High memory allocation'}
          </BannerTitle>
          <BannerDescription>
            <span className="tabular-nums">
              {budgetAlert.overcommit_ratio.toFixed(2)}x · {bytes(budgetAlert.guaranteed_high_bytes)} /{' '}
              {bytes(budgetAlert.available_bytes)}
            </span>
            {budgetAlert.errors?.[0] ?? budgetAlert.warnings?.[0] ? (
              <span className="block">{budgetAlert.errors?.[0] ?? budgetAlert.warnings?.[0]}</span>
            ) : null}
          </BannerDescription>
        </Banner>
      ) : null}

      <UsagePanel target={{ kind: 'host' }} />
    </Page>
  )
}

function Gauge({
  label,
  used,
  detail,
  ready,
  note,
}: {
  label: string
  used: number
  detail: string
  ready: boolean
  note?: ReactNode
}) {
  const tone = used >= 95 ? 'bg-fail' : used >= 85 ? 'bg-warn' : 'bg-foreground'
  return (
    <div className="flex min-w-0 flex-col gap-2 px-4 py-3.5">
      <div className="text-caption font-medium text-muted-foreground">{label}</div>
      <div className="flex min-w-0 flex-col gap-2">
        {ready ? (
          <>
            <span className="flex min-w-0 items-baseline gap-2">
              <SlidingNumber
                value={used}
                format={(n) => `${n}%`}
                className="shrink-0 text-title font-semibold tracking-tight"
              />
              <span className="min-w-0 truncate text-caption text-muted-foreground tabular-nums">{detail}</span>
            </span>
            <span
              role="meter"
              aria-label={label.endsWith('in use') ? label : `${label} in use`}
              aria-valuemin={0}
              aria-valuemax={100}
              aria-valuenow={used}
              className="h-1.5 overflow-hidden rounded-full bg-muted"
            >
              <span
                className={cn('block h-full rounded-full transition-[width] duration-500', tone)}
                style={{ width: `${used}%` }}
              />
            </span>
            {note}
          </>
        ) : (
          <>
            <Skeleton className="h-7 w-24" />
            <Skeleton className="h-1.5 w-full" />
          </>
        )}
      </div>
    </div>
  )
}

function Health({ tone, label, children }: { tone: Tone; label: string; children: ReactNode }) {
  return (
    <div className="flex items-center justify-between gap-3">
      <Status tone={tone} size="compact" className="text-muted-foreground">
        {label}
      </Status>
      <span className="min-w-0 truncate text-caption font-medium text-foreground">{children}</span>
    </div>
  )
}
