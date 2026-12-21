import { useQuery } from '@tanstack/react-query'
import { createFileRoute, Link } from '@tanstack/react-router'
import { Boxes, ChevronRight, TriangleAlert } from 'lucide-react'
import type { ReactNode } from 'react'

import { appsQuery, budgetQuery, databasesQuery, metricsQuery, systemQuery } from '@/api/queries'
import { Page, Panel } from '@rig/ui/app/page'
import { EmptyState, ErrorState, Status, type Tone } from '@/components/app/state'
import { UsagePanel } from '@/components/app/usage'
import { Banner, BannerDescription } from '@rig/ui/banner'
import { Button } from '@/components/ui/button'
import { Skeleton } from '@/components/ui/skeleton'
import { bytes, fullDate, percent, timeAgo } from '@/lib/format'
import {
  collectIncidents,
  formatAppsSummary,
  formatDatabasesSummary,
  summarizeApps,
  summarizeDatabases,
} from '@/lib/monitoring'
import { usePreferences } from '@/lib/preferences'
import { APP_STATUS } from '@/lib/status'
import { cn } from '@rig/ui/lib/utils'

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

/** Attention first: failed and deploying apps above the quietly running ones. */
const ORDER: Record<string, number> = { failed: 0, deploying: 1, running: 2, stopped: 3, idle: 4 }

function appSortRank(app: { status: string; sleeping?: boolean; last_crash?: unknown }): number {
  if (app.status === 'running' && !app.sleeping && app.last_crash) return 1.5
  return ORDER[app.status] ?? 5
}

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

  const appsSummary = apps.data
    ? [formatAppsSummary(appCounts), dbList.length > 0 ? formatDatabasesSummary(dbCounts) : null]
        .filter(Boolean)
        .join(' · ')
    : undefined

  const memoryNotice = budgetAlert ? (
    <div
      role="alert"
      className={cn(
        'flex items-start gap-2 rounded-lg border px-2.5 py-2 text-[12px] leading-snug',
        budgetAlert.status === 'error'
          ? 'border-fail/30 bg-fail/[0.06] text-foreground'
          : 'border-warn/35 bg-warn/[0.07] text-foreground',
      )}
    >
      <TriangleAlert
        className={cn('mt-0.5 size-3.5 shrink-0', budgetAlert.status === 'error' ? 'text-fail' : 'text-warn')}
        aria-hidden="true"
      />
      <div className="min-w-0">
        <span className="font-medium">
          {budgetAlert.status === 'error' ? 'Allocated limits exceed host budget' : 'High memory allocation'}
        </span>{' '}
        <span className="font-mono text-[11.5px] text-muted-foreground tabular-nums">
          ({budgetAlert.overcommit_ratio.toFixed(2)}x · {bytes(budgetAlert.guaranteed_high_bytes)} /{' '}
          {bytes(budgetAlert.available_bytes)})
        </span>
        {budgetAlert.errors?.[0] ?? budgetAlert.warnings?.[0] ? (
          <p className="mt-0.5 text-[11.5px] text-muted-foreground">
            {budgetAlert.errors?.[0] ?? budgetAlert.warnings?.[0]}
          </p>
        ) : null}
      </div>
    </div>
  ) : null

  return (
    <Page
      title="Overview"
      actions={
        s ? (
          <span className="font-mono text-[12px] text-muted-foreground tabular-nums">
            Rig v{s.version}
          </span>
        ) : null
      }
    >
      {s && (!s.engine || !s.proxy_ready || s.proxy_sync_ok === false) ? (
        <Banner
          role="alert"
          status={!s.engine || !s.proxy_ready ? 'error' : 'warning'}
          contrast="high"
        >
          <BannerDescription>
            {!s.engine
              ? 'Rig cannot reach the container engine, so nothing can be deployed. Check that Docker or Podman is running and that Rig may use its socket.'
              : !s.proxy_ready
                ? 'Rig cannot reach Caddy, so domains are not being routed. Apps keep running; start Caddy and routes restore on the next deploy.'
                : `Caddy rejected or failed the latest proxy sync: ${s.proxy_sync_error ?? 'unknown error'}`}
          </BannerDescription>
        </Banner>
      ) : null}

      {incidents.length > 0 ? (
        <Panel
          title={`Attention · ${incidentTitle}`}
          tone={failCount > 0 ? 'danger' : 'default'}
          className={failCount === 0 ? 'border border-warn/35 bg-warn/[0.03]' : undefined}
          flush
        >
          <ul className="divide-y divide-border/70">
            {incidents.map((item) => (
              <li key={item.key} className="flex flex-wrap items-center gap-x-3 gap-y-1.5 px-4 py-2.5 text-[13px]">
                <Status tone={item.severity} className="shrink-0 sm:w-28">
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
                    <span className="max-w-full truncate text-[12px] text-muted-foreground" title={item.projectName}>
                      {item.kind === 'app' ? 'App' : 'Database'} · {item.projectName}
                    </span>
                  </div>
                  <p className="truncate text-[12px] text-muted-foreground" title={item.reason}>
                    {item.reason}
                  </p>
                </div>
                <div className="flex shrink-0 items-center gap-2">
                  {item.at ? (
                    <time
                      dateTime={item.at}
                      title={fullDate(item.at)}
                      className="hidden text-[12px] text-muted-foreground tabular-nums sm:inline"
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

      {system.isError ? (
        <Panel>
          <ErrorState error={system.error} onRetry={() => void system.refetch()} />
        </Panel>
      ) : (
        <dl className="grid overflow-hidden rounded-xl bg-card shadow-[var(--shadow-2)] sm:grid-cols-2 lg:grid-cols-4 [&>div]:border-b [&>div]:border-border/80 [&>div:last-child]:border-b-0 sm:[&>div:nth-child(odd)]:border-r sm:[&>div:nth-child(n+3)]:border-b-0 lg:[&>div]:border-b-0 lg:[&>div]:border-r lg:[&>div:last-child]:border-r-0">
          <Gauge label="CPU" ready={!!s} used={s ? Math.round(s.cpu_percent) : 0} detail="all cores" />
          <Gauge
            label="Memory in use"
            ready={!!s}
            used={s ? percent(s.memory_used, s.memory_total) : 0}
            detail={s ? `${bytes(s.memory_used)} / ${bytes(s.memory_total)}` : ''}
            note={
              b ? (
                <span
                  className={cn(
                    'flex items-center gap-1.5 truncate text-[11.5px] tabular-nums',
                    b.status === 'error'
                      ? 'font-medium text-fail'
                      : b.status === 'warning'
                        ? 'font-medium text-warn'
                        : 'text-muted-foreground',
                  )}
                >
                  {b.status !== 'ok' ? <TriangleAlert className="size-3 shrink-0" aria-hidden="true" /> : null}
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
          <div className="flex flex-col justify-center gap-2 px-4 py-3.5 text-[13px]">
            {s ? (
              <>
                <Health tone={s.engine ? 'ok' : 'fail'} label="Engine">
                  {s.engine ? `${s.engine} ${s.engine_version ?? ''}` : 'Unreachable'}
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
              </>
            ) : (
              <>
                <Skeleton className="h-4 w-40" />
                <Skeleton className="h-4 w-36" />
              </>
            )}
          </div>
        </dl>
      )}

      <UsagePanel target={{ kind: 'host' }} memoryNotice={memoryNotice} />

      <Panel
        title="Apps"
        description={appsSummary}
        actions={
          <Button variant="outline" size="sm" nativeButton={false} render={<Link to="/projects" />}>
            All projects
          </Button>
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
                    className="group flex items-center gap-4 px-4 py-2.5 text-[13px] transition-colors outline-none hover:bg-hover focus-visible:bg-hover"
                  >
                    <span className="min-w-0 flex-1 truncate">
                      <span className="font-medium text-foreground">{app.name}</span>
                      <span className="text-muted-foreground"> · {app.project_name}</span>
                    </span>
                    <span className="hidden max-w-60 truncate font-mono text-xs text-muted-foreground md:block">
                      {app.domains[0] ?? ''}
                    </span>
                    <Status
                      tone={restarted ? 'warn' : look.tone}
                      className="shrink-0 justify-end md:w-36"
                    >
                      {restarted ? 'Running · restarted' : look.label}
                    </Status>
                    <time
                      dateTime={app.updated_at}
                      title={fullDate(app.updated_at)}
                      className="hidden w-24 shrink-0 text-right text-[12.5px] text-muted-foreground tabular-nums sm:block"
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
              <li className="px-4 py-2.5 text-[13px] text-muted-foreground">
                and {sorted.length - shown.length} more under{' '}
                <Link to="/projects" className="font-medium text-foreground underline-offset-4 hover:underline">
                  Projects
                </Link>
              </li>
            ) : null}
          </ul>
        )}
      </Panel>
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
  const tone = used >= 90 ? 'bg-fail' : used >= 75 ? 'bg-warn' : 'bg-primary'
  return (
    <div className="flex min-w-0 flex-col gap-2 px-4 py-3.5">
      <dt className="text-[12.5px] font-medium text-muted-foreground">{label}</dt>
      <dd className="flex min-w-0 flex-col gap-2">
        {ready ? (
          <>
            <span className="flex min-w-0 items-baseline gap-2">
              <span className="shrink-0 text-2xl font-semibold tracking-tight tabular-nums">{used}%</span>
              <span className="min-w-0 truncate text-[12px] text-muted-foreground tabular-nums">{detail}</span>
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
            <Skeleton className="h-8 w-24" />
            <Skeleton className="h-1.5 w-full" />
          </>
        )}
      </dd>
    </div>
  )
}

function Health({ tone, label, children }: { tone: Tone; label: string; children: ReactNode }) {
  return (
    <div className="flex items-center justify-between gap-3">
      <Status tone={tone} className="text-muted-foreground">
        {label}
      </Status>
      <span className="min-w-0 truncate text-[12.5px] font-medium text-foreground">{children}</span>
    </div>
  )
}
