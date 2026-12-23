import { isCatalogStack } from '@hoplet/ui/lib/catalog'
import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import { createFileRoute, Link, useNavigate } from '@tanstack/react-router'
import {
  FileCode2,
  Globe,
  Layers,
  Play,
  RefreshCw,
  RotateCw,
  ScrollText,
  Square,
  SquareTerminal,
  TriangleAlert,
} from 'lucide-react'
import { useState, type ReactNode } from 'react'

import { api, unwrap, type Schemas } from '@/api/client'
import {
  appQuery,
  composeFileQuery,
  composeServicesQuery,
  deploymentsQuery,
  domainsQuery,
  meQuery,
} from '@/api/queries'
import { CopyButton } from '@/components/app/copy-button'
import { DeploymentChip } from '@/components/app/deployments-sub-nav'
import { Panel } from '@hoplet/ui/app/page'
import { EmptyState, Status } from '@/components/app/state'
import { UsagePanel } from '@/components/app/usage'
import { Badge } from '@hoplet/ui/badge'
import { Banner, BannerAction, BannerActions, BannerDescription, BannerTitle } from '@hoplet/ui/banner'
import { Tooltip } from '@hoplet/ui/tooltip'
import { Button } from '@/components/ui/button'
import { ConfirmDialog } from '@hoplet/ui/confirm-dialog'
import { Skeleton } from '@/components/ui/skeleton'
import { bytes, fullDate, timeAgo } from '@/lib/format'
import { hasRole } from '@/lib/nav'
import { triggerLabel } from '@/lib/status'

export const Route = createFileRoute('/_app/apps/$appId/')({
  loader: ({ context, params }) => void context.queryClient.prefetchQuery(deploymentsQuery(params.appId)),
  component: AppOverview,
})

function RecentDeploymentRow({ appId, d }: { appId: string; d: Schemas['Deployment'] }) {
  return (
    <li>
      <Link
        to="/apps/$appId/deployments"
        params={{ appId }}
        search={{ d: d.id }}
        className="flex items-center gap-3 px-4 py-2.5 text-body transition-colors hover:bg-hover"
      >
        <span className="flex w-36 shrink-0">
          <DeploymentChip deployment={d} />
        </span>
        <span className="min-w-0 flex-1 truncate">
          <span
            className={
              !d.commit_msg && d.image_ref
                ? 'font-mono text-caption text-foreground'
                : 'font-medium text-foreground'
            }
          >
            {d.commit_msg ?? d.image_ref ?? triggerLabel(d.trigger)}
          </span>
          <span className="ml-2 hidden text-caption text-muted-foreground sm:inline">
            {triggerLabel(d.trigger)}
            {d.commit_sha ? ` · ${d.commit_sha.slice(0, 7)}` : ''}
          </span>
        </span>
        <time
          dateTime={d.created_at}
          title={fullDate(d.created_at)}
          className="w-28 shrink-0 whitespace-nowrap text-right text-caption text-muted-foreground tabular-nums"
        >
          {timeAgo(d.created_at)}
        </time>
      </Link>
    </li>
  )
}

function formatCrashReason(reason: string): string {
  const trimmed = reason.trim()
  if (!trimmed) return ''
  const capped = trimmed.charAt(0).toUpperCase() + trimmed.slice(1)
  return capped.endsWith('.') ? capped : `${capped}.`
}

function AppOverview() {
  const { appId } = Route.useParams()
  const { data: app } = useQuery(appQuery(appId))
  const deployments = useQuery(deploymentsQuery(appId))
  const domains = useQuery(domainsQuery(appId))
  if (!app) return null

  if (app.build_type === 'compose') {
    return <ComposeStackOverview app={app} deployments={deployments} />
  }

  const isSpa = app.build_type === 'spa' || app.service_kind === 'static'
  const recent = deployments.data?.slice(0, 5) ?? []
  const local = !isSpa && app.host_port ? `http://127.0.0.1:${app.host_port}` : null
  const domainList = domains.data ?? []

  const configRows: { label: string; value: ReactNode }[] = [
    { label: 'Project', value: app.project_name },
    {
      label: 'Source',
      value:
        app.source_kind === 'git'
          ? 'Git repository'
          : app.source_kind === 'local'
            ? 'Local upload (hoplet up)'
            : 'Container image',
    },
    ...(app.source_kind !== 'image'
      ? [
          {
            label: 'Build type',
            value:
              app.build_type === 'dockerfile'
                ? 'Dockerfile'
                : app.build_type === 'railpack'
                  ? 'Railpack'
                  : app.build_type === 'spa'
                    ? 'Static / SPA'
                    : 'Auto-detect',
          },
        ]
      : []),
    ...(app.source_kind === 'git'
      ? [{ label: 'Branch', value: app.git_branch ?? 'Default branch' }]
      : []),
    ...(app.source_kind !== 'image' && (app.build_type === 'dockerfile' || app.build_type === 'auto')
      ? [{ label: 'Dockerfile', value: <span className="font-mono text-xs">{app.dockerfile_path}</span> }]
      : []),
    ...(isSpa
      ? [
          {
            label: 'Static output',
            value: (
              <span className="font-mono text-xs">
                {app.static_site?.output ?? 'dist'}
                {app.static_site?.spa === false ? ' (MPA)' : ' (SPA)'}
              </span>
            ),
          },
        ]
      : [
          { label: 'Container port', value: <span className="tabular-nums">{app.port}</span> },
          {
            label: 'Health check',
            value: app.health_path ? <span className="font-mono text-xs">{app.health_path}</span> : 'Port check',
          },
          { label: 'Memory limit', value: app.memory_mb ? `${app.memory_mb} MB` : '512 MB (default)' },
          { label: 'CPU limit', value: app.cpu_millis ? `${app.cpu_millis / 1000} CPU` : 'Unlimited' },
          {
            label: 'Persistent paths',
            value: app.volumes.length ? (
              <span className="font-mono text-xs">{app.volumes.join(', ')}</span>
            ) : (
              <Tooltip content="Stateless apps swap cleanly with zero downtime">
                <span className="cursor-default font-normal text-muted-foreground">None (zero-downtime)</span>
              </Tooltip>
            ),
          },
        ]),
    ...(app.release_cmd
      ? [{ label: 'Release command', value: <span className="font-mono text-xs">{app.release_cmd}</span> }]
      : []),
    {
      label: 'Created',
      value: (
        <time dateTime={app.created_at} title={fullDate(app.created_at)}>
          {timeAgo(app.created_at)}
        </time>
      ),
    },
  ]

  const hasEndpoints = domainList.length > 0 || app.domains.length > 0 || local !== null
  const prioritizeDiagnostics = Boolean(app.last_crash || app.status === 'failed')

  const endpointsPanel = (
    <Panel
      title="Endpoints"
      actions={
        hasEndpoints ? (
          <Button
            variant="outline"
            size="sm"
            nativeButton={false}
            render={<Link to="/apps/$appId/domains" params={{ appId }} />}
          >
            Manage domains
          </Button>
        ) : undefined
      }
      flush={hasEndpoints}
    >
      {!hasEndpoints ? (
        <div className="flex flex-wrap items-center justify-between gap-3">
          <span className="inline-flex items-center gap-2 text-body text-muted-foreground">
            <Globe className="size-4 shrink-0" aria-hidden="true" />
            No public address yet
          </span>
          <Button
            variant="outline"
            size="sm"
            nativeButton={false}
            render={<Link to="/apps/$appId/domains" params={{ appId }} />}
          >
            Manage domains
          </Button>
        </div>
      ) : (
        <ul className="divide-y divide-border/80">
          {domainList.length > 0
            ? domainList.map((d) => {
                const pathSuffix = d.path && d.path !== '/' ? d.path : ''
                const href = `${d.tls_mode === 'off' ? 'http' : 'https'}://${d.host}${d.port ? `:${d.port}` : ''}${pathSuffix}`
                return (
                  <li key={d.id} className="flex items-center justify-between gap-3 px-4 py-2.5">
                    <a
                      href={href}
                      target="_blank"
                      rel="noreferrer"
                      className="truncate font-mono text-caption underline-offset-4 hover:underline"
                    >
                      {d.host}
                      {d.port ? `:${d.port}` : ''}
                      {pathSuffix}
                    </a>
                    <CopyButton value={href} label="Copy URL" />
                  </li>
                )
              })
            : app.domains.map((host) => (
                <li key={host} className="flex items-center justify-between gap-3 px-4 py-2.5">
                  <a
                    href={`https://${host}`}
                    target="_blank"
                    rel="noreferrer"
                    className="truncate font-mono text-caption underline-offset-4 hover:underline"
                  >
                    {host}
                  </a>
                  <CopyButton value={`https://${host}`} label="Copy URL" />
                </li>
              ))}
          {local ? (
            <li className="flex items-center justify-between gap-3 px-4 py-2.5">
              <span className="flex min-w-0 items-baseline gap-2">
                <span className="truncate font-mono text-caption">{local}</span>
                <span className="shrink-0 text-caption text-muted-foreground">localhost only</span>
              </span>
              <CopyButton value={local} label="Copy URL" />
            </li>
          ) : null}
        </ul>
      )}
    </Panel>
  )

  const usagePanel =
    app.current_deployment_id && !isSpa ? <UsagePanel target={{ kind: 'app', id: appId }} /> : null

  const recentPanel = (
    <Panel
      title="Recent deployments"
      actions={
        <Button
          variant="outline"
          size="sm"
          nativeButton={false}
          render={<Link to="/apps/$appId/deployments" params={{ appId }} />}
        >
          View all
        </Button>
      }
      flush={deployments.isPending || recent.length > 0}
    >
      {deployments.isPending ? (
        <div className="flex flex-col gap-2 p-4">
          <Skeleton className="h-5 w-full" />
          <Skeleton className="h-5 w-4/5" />
        </div>
      ) : recent.length === 0 ? (
        app.source_kind === 'local' && !isCatalogStack(app) ? (
          <EmptyState icon={Play} title="Not deployed yet">
            <div className="flex flex-col items-center gap-2">
              <span>
                Run this from your project folder, or deploy via Hoplet Desktop → Local Repos.
              </span>
              <span className="inline-flex items-center gap-1.5 rounded-md border border-border/80 bg-card py-1 pr-1 pl-2.5 font-mono text-caption text-foreground">
                <span>hoplet up --app {app.project_name}/{app.slug}</span>
                <CopyButton
                  value={`hoplet up --app ${app.project_name}/${app.slug}`}
                  label="Copy hoplet up command"
                />
              </span>
            </div>
          </EmptyState>
        ) : (
          <EmptyState icon={Play} title="Not deployed yet">
            Use Deploy above to build and start this app.
          </EmptyState>
        )
      ) : (
        <ul className="divide-y divide-border/80">
          {recent.map((d) => (
            <RecentDeploymentRow key={d.id} appId={appId} d={d} />
          ))}
        </ul>
      )}
    </Panel>
  )

  return (
    <div className="flex flex-col gap-6">
      {app.last_crash ? (
        <CrashNotice
          appId={appId}
          crash={app.last_crash}
          failed={app.status === 'failed'}
          deploymentId={app.current_deployment_id ?? deployments.data?.[0]?.id}
        />
      ) : null}
      {prioritizeDiagnostics ? (
        <>
          {usagePanel}
          {recentPanel}
          {endpointsPanel}
        </>
      ) : (
        <>
          {endpointsPanel}
          {usagePanel}
          {recentPanel}
        </>
      )}

      <Panel title="Configuration" flush>
        <dl className="divide-y divide-border/70">
          {configRows.map((row) => (
            <div key={row.label} className="flex items-center justify-between gap-4 px-4 py-2.5 text-body">
              <dt className="shrink-0 text-muted-foreground">{row.label}</dt>
              <dd className="min-w-0 truncate text-right font-medium text-foreground">{row.value}</dd>
            </div>
          ))}
        </dl>
      </Panel>
    </div>
  )
}

function serviceTone(state: string): 'ok' | 'busy' | 'fail' | 'idle' {
  if (state === 'running') return 'ok'
  if (state === 'restarting' || state === 'created') return 'busy'
  if (state === 'exited' || state === 'dead') return 'fail'
  return 'idle'
}

function ComposeStackOverview({
  app,
  deployments,
}: {
  app: Schemas['App']
  deployments: ReturnType<typeof useQuery<Schemas['Deployment'][]>>
}) {
  const appId = app.id
  const queryClient = useQueryClient()
  const { data: me } = useQuery(meQuery)
  const canDeploy = me ? hasRole(me.role, 'developer') : false
  const services = useQuery(composeServicesQuery(appId))
  const domains = useQuery(domainsQuery(appId))
  const [showFile, setShowFile] = useState(false)
  const composeFile = useQuery({
    ...composeFileQuery(appId),
    enabled: showFile,
  })
  const [busyKey, setBusyKey] = useState<string | null>(null)

  const serviceAction = useMutation({
    mutationFn: ({ service, action }: { service: string; action: 'start' | 'restart' }) =>
      unwrap(
        api.POST('/api/v1/apps/{id}/compose/services/{service}/{action}', {
          params: { path: { id: appId, service, action } },
        }),
      ),
    onMutate: ({ service, action }) => setBusyKey(`${service}:${action}`),
    onSettled: () => setBusyKey(null),
    onSuccess: async () => {
      await queryClient.invalidateQueries({ queryKey: ['apps', appId] })
    },
  })

  const [stopTarget, setStopTarget] = useState('')
  const [confirmStop, setConfirmStop] = useState(false)
  const stopService = useMutation({
    mutationFn: (service: string) =>
      unwrap(
        api.POST('/api/v1/apps/{id}/compose/services/{service}/{action}', {
          params: { path: { id: appId, service, action: 'stop' } },
        }),
      ),
    meta: { quietError: true },
    onMutate: (service) => setBusyKey(`${service}:stop`),
    onSettled: () => setBusyKey(null),
    onSuccess: () => queryClient.invalidateQueries({ queryKey: ['apps', appId] }),
  })

  const serviceList = services.data ?? []
  const runningCount = serviceList.filter((s) => s.status === 'running').length
  const ratioColor =
    runningCount === serviceList.length
      ? 'emerald'
      : runningCount > 0
        ? 'amber'
        : app.status === 'stopped' || app.status === 'idle'
          ? 'gray'
          : 'red'
  const domainList = domains.data ?? []
  const recent = deployments.data?.slice(0, 4) ?? []

  const stackConfigRows: { label: string; value: ReactNode }[] = [
    { label: 'Project', value: app.project_name },
    { label: 'Source', value: app.source_kind === 'git' ? 'Git repository' : isCatalogStack(app) ? 'Catalog' : 'Local upload (hoplet up)' },
    { label: 'Build type', value: 'Docker Compose' },
    ...(app.source_kind === 'git' ? [{ label: 'Branch', value: app.git_branch ?? 'Default branch' }] : []),
    {
      label: 'Compose file',
      value: <span className="font-mono text-caption">{app.compose_path || 'docker-compose.yml'}</span>,
    },
    {
      label: 'Default ingress',
      value: <span className="font-mono text-caption">{app.compose_service ?? 'Auto-detect'}</span>,
    },
    { label: 'Default port', value: <span className="tabular-nums">{app.port}</span> },
    {
      label: 'Health check',
      value: app.health_path ? <span className="font-mono text-caption">{app.health_path}</span> : 'Port check',
    },
    {
      label: 'Created',
      value: (
        <time dateTime={app.created_at} title={fullDate(app.created_at)}>
          {timeAgo(app.created_at)}
        </time>
      ),
    },
  ]

  return (
    <div className="flex flex-col gap-6">
      {app.last_crash ? (
        <CrashNotice
          appId={appId}
          crash={app.last_crash}
          failed={app.status === 'failed'}
          deploymentId={app.current_deployment_id ?? deployments.data?.[0]?.id}
        />
      ) : null}

      <Panel
        title={
          <span className="flex items-center gap-2">
            <Layers className="size-4 text-muted-foreground" aria-hidden />
            <span>Services</span>
            {serviceList.length > 0 ? (
              <Badge variant="solid" color={ratioColor} size="compact">
                {runningCount}/{serviceList.length} running
              </Badge>
            ) : null}
          </span>
        }
          actions={
            <div className="flex items-center gap-1.5">
              <Button variant="outline" size="sm" onClick={() => setShowFile((v) => !v)}>
                <FileCode2 data-icon="inline-start" />
                {showFile ? 'Hide compose file' : 'Compose file'}
              </Button>
              <Button
                variant="ghost"
                size="icon-sm"
                aria-label="Refresh services"
                onClick={() => void services.refetch()}
              >
                <RefreshCw className={services.isFetching ? 'animate-spin' : undefined} />
              </Button>
            </div>
          }
          flush={services.isPending || serviceList.length > 0}
        >
          {services.isPending ? (
            <div className="flex flex-col gap-2 p-4">
              <Skeleton className="h-14 w-full" />
              <Skeleton className="h-14 w-full" />
            </div>
          ) : serviceList.length === 0 ? (
            <EmptyState icon={Layers} title="No services running yet">
              Deploy this Docker Compose stack to inspect and control each service individually.
            </EmptyState>
          ) : (
            <ul className="divide-y divide-border/80">
              {serviceList.map((svc) => {
                const isRunning = svc.status === 'running'
                const svcPorts = svc.ports ?? []
                const svcRoutes = domainList.filter(
                  (d) => (d.service_name || (svc.is_primary ? svc.name : null)) === svc.name,
                )
                return (
                  <li key={svc.name} className="flex flex-col gap-3 px-4 py-3.5 sm:flex-row sm:items-start sm:justify-between">
                    <div className="min-w-0 flex-1 space-y-1.5">
                      <div className="flex flex-wrap items-center gap-2">
                        <span className="font-mono text-body font-semibold text-foreground">{svc.name}</span>
                        {svc.is_primary ? (
                          <Badge variant="solid" color="gray" size="compact">
                            Default ingress
                          </Badge>
                        ) : null}
                        <Status tone={serviceTone(svc.status)}>{svc.status.replace('_', ' ')}</Status>
                        {(svc.restart_count ?? 0) > 0 ? (
                          <Badge variant="solid" color="amber" size="compact">
                            {svc.restart_count} restart{svc.restart_count === 1 ? '' : 's'}
                          </Badge>
                        ) : null}
                      </div>

                      <div className="flex flex-wrap items-center gap-x-3 gap-y-1 font-mono text-xs text-muted-foreground">
                        {svc.image ? <span className="truncate">{svc.image}</span> : null}
                        {isRunning && svc.cpu_percent != null ? (
                          <span className="tabular-nums">CPU {svc.cpu_percent.toFixed(1)}%</span>
                        ) : null}
                        {isRunning && svc.memory_bytes != null ? (
                          <span className="tabular-nums">
                            RAM {bytes(svc.memory_bytes)}
                            {svc.memory_limit ? ` / ${bytes(svc.memory_limit)}` : ''}
                          </span>
                        ) : null}
                      </div>

                      {(svcPorts.length > 0 || svcRoutes.length > 0) ? (
                        <div className="flex flex-wrap items-center gap-1.5 pt-0.5">
                          {svcPorts.map((p) => (
                            <span
                              key={p}
                              className="rounded border border-border/80 bg-surface px-1.5 py-0.5 font-mono text-micro text-muted-foreground"
                            >
                              :{p}
                            </span>
                          ))}
                          {svcRoutes.map((d) => {
                            const pfx = d.path && d.path !== '/' ? d.path : ''
                            return (
                              <span
                                key={d.id}
                                className="inline-flex items-center gap-1 rounded bg-ok/12 px-1.5 py-0.5 font-mono text-micro text-ok-text"
                              >
                                <Globe className="size-2.5" aria-hidden />
                                {d.host}
                                {pfx}
                              </span>
                            )
                          })}
                        </div>
                      ) : null}
                    </div>

                    <div className="flex shrink-0 flex-wrap items-center gap-1 [&>a]:whitespace-nowrap [&>button]:whitespace-nowrap">
                      {canDeploy ? (
                        isRunning ? (
                          <>
                            <Button
                              variant="outline"
                              size="sm"
                              loading={busyKey === `${svc.name}:restart`}
                              disabled={busyKey !== null}
                              onClick={() => serviceAction.mutate({ service: svc.name, action: 'restart' })}
                            >
                              <RotateCw data-icon="inline-start" />
                              Restart
                            </Button>
                            <Button
                              variant="ghost"
                              size="sm"
                              loading={busyKey === `${svc.name}:stop`}
                              disabled={busyKey !== null}
                              onClick={() => {
                                setStopTarget(svc.name)
                                setConfirmStop(true)
                              }}
                            >
                              <Square data-icon="inline-start" />
                              Stop
                            </Button>
                          </>
                        ) : (
                          <Button
                            variant="outline"
                            size="sm"
                            loading={busyKey === `${svc.name}:start`}
                            disabled={busyKey !== null}
                            onClick={() => serviceAction.mutate({ service: svc.name, action: 'start' })}
                          >
                            <Play data-icon="inline-start" />
                            Start
                          </Button>
                        )
                      ) : null}
                      {canDeploy ? (
                        <span aria-hidden="true" className="mx-0.5 hidden h-4 w-px bg-border/80 sm:inline-block" />
                      ) : null}
                      <Button
                        variant="ghost"
                        size="sm"
                        nativeButton={false}
                        render={
                          <Link
                            to="/apps/$appId/logs"
                            params={{ appId }}
                            search={{ service: svc.name }}
                          />
                        }
                      >
                        <ScrollText data-icon="inline-start" />
                        Logs
                      </Button>
                      {canDeploy ? (
                        <Button
                          variant="ghost"
                          size="sm"
                          disabled={!isRunning}
                          nativeButton={false}
                          render={
                            <Link
                              to="/apps/$appId/terminal"
                              params={{ appId }}
                              search={{ service: svc.name }}
                            />
                          }
                        >
                          <SquareTerminal data-icon="inline-start" />
                          Shell
                        </Button>
                      ) : null}
                      {canDeploy ? (
                        <Button
                          variant="ghost"
                          size="sm"
                          nativeButton={false}
                          render={
                            <Link
                              to="/apps/$appId/domains"
                              params={{ appId }}
                              search={{ service: svc.name, port: svcPorts[0] }}
                            />
                          }
                        >
                          <Globe data-icon="inline-start" />
                          Route
                        </Button>
                      ) : null}
                    </div>
                  </li>
                )
              })}
            </ul>
          )}
        </Panel>

        {showFile ? (
          <Panel
            title={<span className="font-mono text-xs">{composeFile.data?.path ?? app.compose_path}</span>}
            actions={
              composeFile.data ? (
                <CopyButton value={composeFile.data.content} label="Copy compose file" />
              ) : undefined
            }
          >
            {composeFile.isPending ? (
              <Skeleton className="h-32 w-full" />
            ) : composeFile.isError ? (
              <p className="text-body text-muted-foreground">
                The compose file becomes visible here after the first deployment.
              </p>
            ) : (
              <pre className="max-h-96 overflow-auto rounded-lg border border-border/80 bg-surface p-3.5 font-mono text-xs leading-relaxed text-foreground">
                {composeFile.data.content}
              </pre>
            )}
          </Panel>
        ) : null}

        <Panel
          title="Domain Routes"
          actions={
            <Button
              variant="outline"
              size="sm"
              nativeButton={false}
              render={<Link to="/apps/$appId/domains" params={{ appId }} />}
            >
              Manage domains
            </Button>
          }
          flush={domainList.length > 0}
        >
          {domainList.length === 0 ? (
            <EmptyState icon={Globe} title="No domains routed yet">
              Attach domains and map each host or path prefix to any service and port in this compose stack.
            </EmptyState>
          ) : (
            <ul className="divide-y divide-border/80">
              {domainList.map((d) => {
                const pathSuffix = d.path && d.path !== '/' ? d.path : ''
                const href = `${d.tls_mode === 'off' ? 'http' : 'https'}://${d.host}${d.port ? `:${d.port}` : ''}${pathSuffix}`
                const targetSvc = d.service_name || app.compose_service || serviceList.find((s) => s.is_primary)?.name
                const targetPort = d.container_port ?? app.port
                return (
                  <li key={d.id} className="flex flex-wrap items-center justify-between gap-3 px-4 py-2.5">
                    <div className="flex min-w-0 flex-wrap items-center gap-2">
                      <a
                        href={href}
                        target="_blank"
                        rel="noreferrer"
                        className="truncate font-mono text-caption font-medium underline-offset-4 hover:underline"
                      >
                        {d.host}
                        {d.port ? `:${d.port}` : ''}
                        {pathSuffix ? <span className="text-primary">{pathSuffix}</span> : null}
                      </a>
                      <Badge variant="solid" color="gray" size="compact" className="font-mono tabular-nums">
                        → {targetSvc ? `${targetSvc}:${targetPort}` : `:${targetPort}`}
                      </Badge>
                      {d.strip_path ? (
                        <Badge variant="solid" color="gray" size="compact">
                          Strip path{d.internal_path ? ` → ${d.internal_path}` : ''}
                        </Badge>
                      ) : null}
                    </div>
                    <CopyButton value={href} label="Copy URL" />
                  </li>
                )
              })}
            </ul>
          )}
        </Panel>

        <Panel
          title="Recent deployments"
          actions={
            <Button
              variant="outline"
              size="sm"
              nativeButton={false}
              render={<Link to="/apps/$appId/deployments" params={{ appId }} />}
            >
              View all
            </Button>
          }
          flush={deployments.isPending || recent.length > 0}
        >
          {deployments.isPending ? (
            <div className="flex flex-col gap-2 p-4">
              <Skeleton className="h-5 w-full" />
              <Skeleton className="h-5 w-4/5" />
            </div>
          ) : recent.length === 0 ? (
            <EmptyState icon={Play} title="Not deployed yet">
              Use Deploy above to build and start this compose stack.
            </EmptyState>
          ) : (
            <ul className="divide-y divide-border/80">
              {recent.map((d) => (
                <RecentDeploymentRow key={d.id} appId={appId} d={d} />
              ))}
            </ul>
          )}
        </Panel>

        <ConfirmDialog
          open={confirmStop}
          onOpenChange={setConfirmStop}
          tone="warning"
          icon={Square}
          title={`Stop ${stopTarget}?`}
          description="The service stops answering until it is started again."
          confirmLabel="Stop service"
          cancelLabel="Keep running"
          onConfirm={async () => {
            await stopService.mutateAsync(stopTarget)
          }}
        />

        <Panel title="Stack Configuration" flush>
          <dl className="divide-y divide-border/70">
            {stackConfigRows.map((row) => (
              <div key={row.label} className="flex items-center justify-between gap-4 px-4 py-2.5 text-body">
                <dt className="shrink-0 text-muted-foreground">{row.label}</dt>
                <dd className="min-w-0 truncate text-right font-medium text-foreground">{row.value}</dd>
              </div>
            ))}
          </dl>
        </Panel>
    </div>
  )
}

function CrashNotice({
  appId,
  crash,
  failed,
  deploymentId,
}: {
  appId: string
  crash: Schemas['AppCrash']
  failed: boolean
  deploymentId?: string | null
}) {
  const navigate = useNavigate()
  return (
    <Banner role="alert" status="error" contrast="high" icon={TriangleAlert}>
      <BannerTitle>
        {failed ? 'App is down' : 'App crashed and restarted'}
        <span className="ml-1.5 font-normal text-muted-foreground">
          <time dateTime={crash.at} title={fullDate(crash.at)}>
            {timeAgo(crash.at)}
          </time>
          {crash.restarts > 0 ? ` · ${crash.restarts} restart${crash.restarts === 1 ? '' : 's'}` : null}
        </span>
      </BannerTitle>
      <BannerDescription>{formatCrashReason(crash.reason)}</BannerDescription>
      <BannerActions>
        <BannerAction onClick={() => void navigate({ to: '/apps/$appId/logs', params: { appId } })}>
          Open logs
        </BannerAction>
        <BannerAction
          onClick={() =>
            void navigate({
              to: '/apps/$appId/deployments',
              params: { appId },
              search: deploymentId ? { d: deploymentId } : {},
            })
          }
        >
          View build
        </BannerAction>
        <BannerAction onClick={() => void navigate({ to: '/apps/$appId/settings', params: { appId } })}>
          Adjust limits
        </BannerAction>
      </BannerActions>
    </Banner>
  )
}
