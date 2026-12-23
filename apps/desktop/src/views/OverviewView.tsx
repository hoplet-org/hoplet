import { isCatalogStack } from '@hoplet/ui/lib/catalog'
import { useQuery } from '@tanstack/react-query'
import {
  Activity,
  AlertTriangle,
  BellRing,
  Box,
  ChevronRight,
  Database,
  ExternalLink,
  FolderGit2,
  HardDriveDownload,
  Radio,
  RefreshCw,
  Rocket,
} from 'lucide-react'
import { useState, type ReactNode } from 'react'
import { Page, Panel } from '@hoplet/ui/app/page'
import { EmptyState, Status, statusTone, type Tone } from '@hoplet/ui/app/state'
import { Badge } from '@hoplet/ui/badge'
import { Banner, BannerAction, BannerActions, BannerDescription, BannerTitle } from '@hoplet/ui/banner'
import { Button } from '@hoplet/ui/button'
import { EngineMark } from '@hoplet/ui/marks'
import { SlidingNumber } from '@hoplet/ui/sliding-number'
import { toast } from '@hoplet/ui/toast'
import { isBackupReminderDue } from '../panels/ServerSnapshotPanel'
import { UsagePanel } from '../panels/UsagePanel'
import {
  domainToUrl,
  formatBytes,
  formatPercent,
  relativeTime,
  WORKLOAD_STATUS_ORDER,
} from '@/lib/format'
import { summarizeIncidents } from '@/lib/ux'
import { desktopApi } from '@/lib/ipc'
import type { Role, ServerSnapshot, ServerView } from '@/lib/types'
import { cn } from '@hoplet/ui/lib/utils'

interface OverviewViewProps {
  server: ServerView
  snapshot: ServerSnapshot | undefined
  role?: Role
  loading: boolean
  onRefresh: () => void
  onOpenApps: () => void
  onOpenApp: (appId: string, tab?: 'deployments' | 'logs') => void
  onDeployApp: () => void
  onOpenBackup: () => void
  onServersChanged: () => void
  onOpenLocalRepos: () => void
  onOpenDatabases: (dbId?: string) => void
  onCreateDatabase: () => void
}

export function OverviewView({
  server,
  snapshot,
  role,
  loading,
  onRefresh,
  onOpenApps,
  onOpenApp,
  onDeployApp,
  onOpenBackup,
  onServersChanged,
  onOpenLocalRepos,
  onOpenDatabases,
  onCreateDatabase,
}: OverviewViewProps) {
  const canDeploy = role === 'developer' || role === 'admin' || role === 'owner'
  const [snoozing, setSnoozing] = useState(false)
  const budgetQuery = useQuery({
    queryKey: ['desktop', server.id, 'system-budget'],
    queryFn: () => desktopApi.getSystemBudget(server.id),
    staleTime: 30_000,
  })
  const budget = budgetQuery.data
  const backupDue = isBackupReminderDue(server.backup_reminder)
  const sys = snapshot?.system
  const memPct = sys ? formatPercent(sys.memory_used, sys.memory_total) : 0
  const diskPct = sys ? formatPercent(sys.disk_used, sys.disk_total) : 0
  const cpuPct = sys ? Math.round(sys.cpu_percent) : 0

  const apps = (snapshot?.apps ?? []).filter((a) => !a.parent_app_id)
  const appSortRank = (a: (typeof apps)[number]) => {
    const base = WORKLOAD_STATUS_ORDER[a.status] ?? 5
    // Promote running apps that have recorded a recent crash right after failed/degraded.
    if (a.status === 'running' && a.last_crash?.reason) return 1.5
    return base
  }
  const sortedApps = [...apps].sort(
    (a, b) => appSortRank(a) - appSortRank(b) || a.name.localeCompare(b.name),
  )
  const appsRunning = apps.filter((a) => a.status === 'running').length
  const dbs = snapshot?.databases ?? []
  const sortedDbs = [...dbs].sort(
    (a, b) =>
      (WORKLOAD_STATUS_ORDER[a.status] ?? 5) - (WORKLOAD_STATUS_ORDER[b.status] ?? 5) ||
      a.name.localeCompare(b.name),
  )
  const dbsRunning = dbs.filter((d) => d.status === 'running').length
  const incidents = summarizeIncidents(apps, dbs)
  const incidentAppIds = new Set([
    ...incidents.failedApps.map((a) => a.id),
    ...incidents.deployingApps.map((a) => a.id),
  ])
  const previewApps = (
    incidents.hasIncidents ? sortedApps.filter((a) => !incidentAppIds.has(a.id)) : sortedApps
  ).slice(0, 6)
  const accessLabel = (access: string) => {
    switch (access.toLowerCase()) {
      case 'lan':
        return 'LAN'
      case 'tailscale':
        return 'Tailscale'
      case 'local':
        return 'Local'
      case 'public':
        return 'Public'
      default:
        return access.charAt(0).toUpperCase() + access.slice(1)
    }
  }
  const recentEvents = snapshot?.recent_events ?? []

  return (
    <Page
      title={server.name}
      description={
        <span className="inline-flex flex-wrap items-center gap-2">
          <span className="font-mono text-body">{server.url}</span>
          {snapshot?.meta?.access && (
            <Badge variant="dot" color="gray" size="compact">
              {accessLabel(snapshot.meta.access)}
            </Badge>
          )}
          {snapshot?.meta?.server_version && (
            <span className="text-caption text-muted-foreground tabular-nums">
              v{snapshot.meta.server_version}
            </span>
          )}
        </span>
      }
      actions={
        <>
          {canDeploy && apps.length > 0 && (
            <Button type="button" variant="primary" leadingIcon={Rocket} onClick={onDeployApp}>
              Deploy App
            </Button>
          )}
          {canDeploy && (
            <Button type="button" variant="tertiary" leadingIcon={Database} onClick={onCreateDatabase}>
              New Database
            </Button>
          )}
          <Button
            type="button"
            variant="tertiary"
            size="icon"
            loading={loading}
            onClick={onRefresh}
            aria-label="Refresh server snapshot"
            title="Refresh snapshot"
          >
            <RefreshCw className="size-4" />
          </Button>
        </>
      }
    >
      {backupDue && (
        <Banner status="warning" contrast="high">
          <BannerTitle className="flex items-center gap-2">
            <BellRing className="size-4" />
            Snapshot backup due for {server.name}
          </BannerTitle>
          <BannerDescription>
            {server.backup_reminder.last_snapshot_at
              ? `Last downloaded ${relativeTime(server.backup_reminder.last_snapshot_at)} (every ${server.backup_reminder.interval_days}d).`
              : `No snapshot downloaded yet (every ${server.backup_reminder.interval_days}d).`}
          </BannerDescription>
          <BannerActions>
            <BannerAction onClick={onOpenBackup}>
              <HardDriveDownload className="mr-1.5 inline size-3.5" />
              Back up now
            </BannerAction>
            <BannerAction
              disabled={snoozing}
              onClick={async () => {
                setSnoozing(true)
                try {
                  await desktopApi.snoozeBackupReminder(server.id, 24)
                  toast.success('Snoozed backup reminder for 24 hours')
                  onServersChanged()
                } catch (e) {
                  toast.error(String(e))
                } finally {
                  setSnoozing(false)
                }
              }}
            >
              Snooze 24h
            </BannerAction>
          </BannerActions>
        </Banner>
      )}
      {!loading && snapshot?.from_cache && server.health !== 'offline' && (
        <Banner status="warning" contrast="high">
          <BannerDescription>
            Showing cached read-only snapshot — {server.name} could not be reached.
          </BannerDescription>
        </Banner>
      )}

      {sys && (!sys.engine || !sys.proxy_ready || sys.proxy_sync_ok === false) && (
        <Banner
          role="alert"
          status={!sys.engine || !sys.proxy_ready ? 'error' : 'warning'}
          contrast="high"
        >
          <BannerDescription>
            {!sys.engine
              ? 'Container engine unreachable. Check that Docker or Podman is running on this host.'
              : !sys.proxy_ready
                ? 'Caddy proxy unreachable — domains are not routing until Caddy recovers.'
                : `Caddy failed to apply the latest proxy config: ${sys.proxy_sync_error ?? 'unknown error'}`}
          </BannerDescription>
        </Banner>
      )}

      {incidents.hasIncidents && (
        <Panel
          title={
            <>
              <AlertTriangle
                className={cn(
                  'size-4',
                  incidents.counts.failed > 0 ? 'text-fail' : 'text-busy',
                )}
              />
              {incidents.counts.failed > 0 ? 'Needs Attention' : 'Active Rollouts'}
            </>
          }
          description={
            <span className="inline-flex flex-wrap items-center gap-x-2.5 gap-y-1 text-caption tabular-nums">
              {incidents.counts.failed > 0 && (
                <span className="font-medium text-fail">{incidents.counts.failed} failed</span>
              )}
              {incidents.counts.deploying > 0 && (
                <span className="font-medium text-busy">
                  {incidents.counts.deploying} deploying
                </span>
              )}
              {incidents.counts.stopped > 0 && (
                <span className="text-muted-foreground">{incidents.counts.stopped} stopped</span>
              )}
              {incidents.counts.sleeping > 0 && (
                <span className="text-muted-foreground">
                  {incidents.counts.sleeping} sleeping
                </span>
              )}
            </span>
          }
          flush
        >
          <ul className="divide-y divide-border/80 text-body">
            {incidents.failedApps.map((app) => (
              <li key={`inc-app-${app.id}`}>
                <button
                  type="button"
                  onClick={() => onOpenApp(app.id, 'logs')}
                  className="flex w-full items-center justify-between gap-3 px-5 py-2.5 text-left transition-colors hover:bg-hover focus-visible:bg-hover focus-visible:outline-none"
                >
                  <div className="min-w-0 flex-1">
                    <div className="flex flex-wrap items-center gap-2">
                      <span className="truncate font-medium text-foreground">{app.name}</span>
                      <span className="shrink-0 text-caption text-muted-foreground">
                        · {app.project_name}
                      </span>
                      <Status tone="fail" size="compact">
                        {app.status}
                      </Status>
                    </div>
                    {app.last_crash?.reason && (
                      <div className="mt-0.5 truncate font-mono text-micro text-fail">
                        {app.last_crash.reason}
                      </div>
                    )}
                  </div>
                  <span className="inline-flex shrink-0 items-center gap-1 text-caption font-medium text-primary">
                    Inspect logs
                    <ChevronRight className="size-3.5" aria-hidden="true" />
                  </span>
                </button>
              </li>
            ))}
            {incidents.failedDatabases.map((db) => (
              <li key={`inc-db-${db.id}`}>
                <button
                  type="button"
                  onClick={() => onOpenDatabases(db.id)}
                  className="flex w-full items-center justify-between gap-3 px-5 py-2.5 text-left transition-colors hover:bg-hover focus-visible:bg-hover focus-visible:outline-none"
                >
                  <div className="min-w-0 flex-1">
                    <div className="flex flex-wrap items-center gap-2">
                      <span className="truncate font-medium text-foreground">{db.name}</span>
                      <span className="shrink-0 text-caption text-muted-foreground">
                        · {db.project_name}
                      </span>
                      <Status tone="fail" size="compact">
                        {db.status}
                      </Status>
                    </div>
                    {db.error && (
                      <div className="mt-0.5 truncate font-mono text-micro text-fail">
                        {db.error}
                      </div>
                    )}
                  </div>
                  <span className="inline-flex shrink-0 items-center gap-1 text-caption font-medium text-primary">
                    Inspect database
                    <ChevronRight className="size-3.5" aria-hidden="true" />
                  </span>
                </button>
              </li>
            ))}
            {incidents.deployingApps.map((app) => (
              <li key={`dep-app-${app.id}`}>
                <button
                  type="button"
                  onClick={() => onOpenApp(app.id, 'deployments')}
                  className="flex w-full items-center justify-between gap-3 px-5 py-2.5 text-left transition-colors hover:bg-hover focus-visible:bg-hover focus-visible:outline-none"
                >
                  <div className="flex min-w-0 flex-1 flex-wrap items-center gap-2">
                    <span className="truncate font-medium text-foreground">{app.name}</span>
                    <span className="shrink-0 text-caption text-muted-foreground">
                      · {app.project_name}
                    </span>
                    <Status tone="busy" size="compact">
                      {app.status}
                    </Status>
                  </div>
                  <span className="inline-flex shrink-0 items-center gap-1 text-caption font-medium text-primary">
                    View deploy
                    <ChevronRight className="size-3.5" aria-hidden="true" />
                  </span>
                </button>
              </li>
            ))}
          </ul>
        </Panel>
      )}

      {/* Unified Host Telemetry Strip */}
      <dl className="grid overflow-hidden rounded-xl bg-card shadow-[var(--shadow-2)] sm:grid-cols-2 lg:grid-cols-4 [&>div]:border-b [&>div]:border-border/80 [&>div]:sm:border-r lg:[&>div]:border-b-0 lg:[&>div:last-child]:border-r-0">
        <Gauge
          label="CPU"
          ready={Boolean(sys)}
          used={cpuPct}
          detail="all cores"
        />
        <Gauge
          label="Memory"
          ready={Boolean(sys)}
          used={memPct}
          detail={sys ? `${formatBytes(sys.memory_used)} / ${formatBytes(sys.memory_total)}` : ''}
        />
        <Gauge
          label="Disk"
          ready={Boolean(sys)}
          used={diskPct}
          detail={
            sys && sys.disk_total > 0
              ? `${formatBytes(sys.disk_total - sys.disk_used)} free`
              : 'unavailable'
          }
        />
        <div className="flex flex-col justify-center gap-2.5 px-5 py-4 text-body">
          <Health tone={sys?.engine ? 'ok' : 'fail'} label="Engine">
            {sys?.engine ? `${sys.engine} ${sys.engine_version ?? ''}`.trim() : 'Unreachable'}
          </Health>
          <Health
            tone={!sys?.proxy_ready ? 'fail' : sys?.proxy_sync_ok === false ? 'warn' : 'ok'}
            label="Proxy"
          >
            {!sys?.proxy_ready
              ? 'Offline'
              : sys?.proxy_sync_ok === false
                ? 'Sync error'
                : 'Caddy serving'}
          </Health>
          <Health tone={appsRunning > 0 ? 'ok' : 'idle'} label="Workloads">
            <span className="tabular-nums">
              {sys ? `${sys.apps_running}/${sys.apps_total} apps · ${dbs.length} DBs` : '—'}
            </span>
          </Health>
        </div>
      </dl>

      {budget && budget.status !== 'ok' && (
        <Banner
          role="alert"
          status={budget.status === 'error' ? 'error' : 'warning'}
          contrast="high"
        >
          <BannerTitle>
            {budget.status === 'error' ? 'Memory allocation exceeded' : 'High memory allocation'}{' '}
            <span className="text-caption font-normal tabular-nums">
              ({(budget.overcommit_ratio ?? 0).toFixed(2)}x · {formatBytes(budget.guaranteed_high_bytes ?? 0)} /{' '}
              {formatBytes(budget.available_bytes ?? 0)})
            </span>
          </BannerTitle>
          <BannerDescription>
            {budget.errors?.[0] ??
              budget.warnings?.[0] ??
              'Configured container memory limits exceed available host RAM.'}
          </BannerDescription>
        </Banner>
      )}

      {/* Historical Host Metrics (1h / 6h / 24h) — directly beneath telemetry strip */}
      <UsagePanel serverId={server.id} target={{ kind: 'host' }} title="Host Usage" />

      {/* Apps — full-width scannable list (excludes active incident items already surfaced above) */}
      <Panel
        title={
          <>
            <Activity className="size-4 text-primary" />
            Apps
          </>
        }
        description={
          <span className="tabular-nums">
            {appsRunning}/{apps.length} running · {snapshot?.projects.length ?? 0}{' '}
            {(snapshot?.projects.length ?? 0) === 1 ? 'project' : 'projects'}
          </span>
        }
        actions={
          apps.length > 0 ? (
            <Button
              type="button"
              variant="ghost"
              size="compact"
              trailingIcon={ChevronRight}
              onClick={onOpenApps}
            >
              View all
            </Button>
          ) : undefined
        }
        flush={previewApps.length > 0}
      >
        {sortedApps.length === 0 ? (
          <EmptyState
            icon={Box}
            title="No apps deployed"
            action={
              canDeploy ? (
                <>
                  <Button type="button" variant="primary" leadingIcon={Rocket} onClick={onDeployApp}>
                    Deploy App
                  </Button>
                  <Button
                    type="button"
                    variant="tertiary"
                    leadingIcon={FolderGit2}
                    onClick={onOpenLocalRepos}
                  >
                    Local Repos
                  </Button>
                </>
              ) : undefined
            }
          >
            {canDeploy
              ? 'Deploy a local folder, GitHub repository, or container image.'
              : 'Ask a developer or admin to deploy an application.'}
          </EmptyState>
        ) : previewApps.length === 0 ? (
          <div className="px-5 py-4 text-body text-muted-foreground">
            All apps are listed above under {incidents.counts.failed > 0 ? 'Needs Attention' : 'Active Rollouts'}.
          </div>
        ) : (
          <ul className="divide-y divide-border/80">
            {previewApps.map((app) => {
              const primaryDomain = app.domains[0]
              const isSpa = app.build_type === 'spa' || app.service_kind === 'static'
              return (
                <li key={app.id} className="group flex items-center gap-2 pr-3 transition-colors duration-80 hover:bg-hover">
                  <button
                    type="button"
                    onClick={() => onOpenApp(app.id)}
                    className="flex min-w-0 flex-1 items-center gap-4 py-3 pl-5 pr-2 text-left text-body outline-none focus-visible:bg-hover"
                  >
                    <div className="min-w-0 flex-1">
                      <div className="flex items-center gap-2 truncate">
                        <span className="truncate font-medium text-foreground">{app.name}</span>
                        <span className="shrink-0 text-caption text-muted-foreground">
                          · {app.project_name}
                        </span>
                        {app.last_crash?.reason && (
                          <AlertTriangle
                            className="size-3.5 shrink-0 text-fail"
                            aria-label={app.last_crash.reason}
                          />
                        )}
                      </div>
                      <div className="mt-0.5 truncate font-mono text-caption text-muted-foreground tabular-nums">
                        {isCatalogStack(app) ? 'Catalog' : app.source_kind === 'local' ? 'local (hoplet up)' : app.source_kind}
                        {!isSpa ? ` · :${app.port}` : ' · static'}
                        {app.git_branch ? ` · ${app.git_branch}` : ''}
                        {primaryDomain ? ` · ${primaryDomain}` : ''}
                      </div>
                    </div>
                    <Status tone={statusTone(app.sleeping ? 'stopped' : app.status)} size="compact" className="shrink-0">
                      {app.sleeping ? 'sleeping' : app.status}
                    </Status>
                  </button>
                  {primaryDomain && (() => {
                    const openUrl = app.primary_url ?? domainToUrl(primaryDomain)
                    return (
                      <Button
                        type="button"
                        variant="ghost"
                        size="icon-compact"
                        aria-label={`Open ${primaryDomain}`}
                        title={`Open ${openUrl}`}
                        onClick={() => void desktopApi.openExternalUrl(openUrl)}
                        className="shrink-0 text-muted-foreground hover:text-primary"
                      >
                        <ExternalLink />
                      </Button>
                    )
                  })()}
                  <span
                    aria-hidden="true"
                    className="pointer-events-none shrink-0 p-1 text-muted-foreground/60 transition-transform duration-100 group-hover:translate-x-0.5 group-hover:text-foreground"
                  >
                    <ChevronRight className="size-4" />
                  </span>
                </li>
              )
            })}
          </ul>
        )}
      </Panel>

      {/* Databases quick summary — uniform flush list (zero nested cards or orphan grid cells) */}
      {sortedDbs.length > 0 && (
        <Panel
          title={
            <>
              <Database className="size-4 text-muted-foreground" />
              Databases
            </>
          }
          description={
            <span className="tabular-nums">
              {dbsRunning}/{sortedDbs.length} running
            </span>
          }
          actions={
            <Button
              type="button"
              variant="ghost"
              size="compact"
              trailingIcon={ChevronRight}
              onClick={() => onOpenDatabases()}
            >
              Manage
            </Button>
          }
          flush
        >
          <ul className="divide-y divide-border/80">
            {sortedDbs.map((db) => (
              <li key={db.id}>
                <button
                  type="button"
                  onClick={() => onOpenDatabases(db.id)}
                  className="group flex w-full items-center justify-between gap-4 px-5 py-3 text-left transition-colors duration-80 hover:bg-hover focus-visible:bg-hover focus-visible:outline-none"
                >
                  <div className="flex min-w-0 flex-1 items-center gap-3">
                    <EngineMark engine={db.engine} className="size-4 shrink-0 text-muted-foreground" />
                    <div className="min-w-0 flex-1">
                      <div className="flex items-center gap-2 truncate">
                        <span className="truncate text-body font-medium text-foreground">
                          {db.name}
                        </span>
                        <span className="shrink-0 text-caption text-muted-foreground">
                          · {db.project_name}
                        </span>
                      </div>
                      <div className="mt-0.5 truncate font-mono text-caption text-muted-foreground tabular-nums">
                        {db.engine} {db.version} · :{db.port}
                        {db.db_name ? ` / ${db.db_name}` : ''}
                      </div>
                    </div>
                  </div>
                  <div className="flex shrink-0 items-center gap-2.5">
                    <Status tone={statusTone(db.status)} size="compact">
                      {db.status}
                    </Status>
                    <ChevronRight className="size-4 text-muted-foreground/60 transition-transform duration-100 group-hover:translate-x-0.5 group-hover:text-foreground" />
                  </div>
                </button>
              </li>
            ))}
          </ul>
        </Panel>
      )}

      {/* Recent Activity — full-width compact feed (no stretched side column) */}
      <Panel
        title={
          <>
            <Radio className="size-4 text-primary" />
            Recent Activity
          </>
        }
        description={
          recentEvents.length > 0 ? (
            <span className="tabular-nums">
              {recentEvents.length} {recentEvents.length === 1 ? 'event' : 'events'}
            </span>
          ) : undefined
        }
        flush
      >
        {recentEvents.length === 0 ? (
          <EmptyState icon={Radio} title="No recent server events" className="py-6" />
        ) : (
          <div className="max-h-72 divide-y divide-border/80 overflow-y-auto">
            {[...recentEvents].reverse().map((ev) => {
              const clickable = Boolean(ev.app_id)
              const content = (
                <>
                  <div className="flex items-center justify-between gap-4">
                    <span className="min-w-0 truncate font-medium text-foreground">{ev.title}</span>
                    <span className="shrink-0 text-micro text-muted-foreground tabular-nums">
                      {relativeTime(ev.at)}
                    </span>
                  </div>
                  {ev.detail && (
                    <p className="mt-0.5 truncate text-caption text-muted-foreground">
                      {ev.detail}
                    </p>
                  )}
                </>
              )
              return clickable ? (
                <button
                  key={ev.id}
                  type="button"
                  onClick={() =>
                    onOpenApp(ev.app_id!, ev.kind.startsWith('app.') ? 'logs' : 'deployments')
                  }
                  className="block w-full px-5 py-3 text-left text-body transition-colors hover:bg-hover"
                >
                  {content}
                </button>
              ) : (
                <div key={ev.id} className="px-5 py-3 text-body">
                  {content}
                </div>
              )
            })}
          </div>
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
}: {
  label: string
  used: number
  detail: string
  ready: boolean
}) {
  const tone = used >= 95 ? 'bg-fail' : used >= 85 ? 'bg-warn' : 'bg-foreground/85'
  return (
    <div className="flex flex-col gap-2 px-5 py-4">
      <dt className="text-caption font-medium text-muted-foreground">{label}</dt>
      <dd className="flex flex-col gap-2.5">
        {ready ? (
          <span className="flex items-baseline gap-2.5">
            <span className="text-display leading-none font-semibold tracking-tight text-foreground tabular-nums">
              <SlidingNumber value={used} format={(n) => `${n}%`} />
            </span>
            <span className="truncate text-caption text-muted-foreground tabular-nums">
              {detail}
            </span>
          </span>
        ) : (
          <span className="flex items-baseline gap-2.5">
            <span className="h-[26px] w-14 animate-pulse rounded bg-muted" />
            <span className="h-3.5 w-20 animate-pulse rounded bg-muted/70" />
          </span>
        )}
        <span
          role="meter"
          aria-label={`${label} in use`}
          aria-valuemin={0}
          aria-valuemax={100}
          aria-valuenow={ready ? used : 0}
          className="h-1.5 overflow-hidden rounded-full bg-muted"
        >
          <span
            className={cn('block h-full rounded-full transition-[width] duration-300', tone)}
            style={{ width: `${ready ? Math.min(100, Math.max(used, 2)) : 0}%` }}
          />
        </span>
      </dd>
    </div>
  )
}

function Health({ tone, label, children }: { tone: Tone; label: string; children: ReactNode }) {
  return (
    <div className="flex items-center justify-between gap-3">
      <span className="text-muted-foreground">{label}</span>
      <Status tone={tone} size="compact" variant="ghost" className="min-w-0 truncate font-medium text-foreground">
        {children}
      </Status>
    </div>
  )
}
