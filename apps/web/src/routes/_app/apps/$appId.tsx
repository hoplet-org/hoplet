import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import { createFileRoute, Outlet, useLocation, useNavigate } from '@tanstack/react-router'
import { ExternalLink, FileCode2, GitBranch, Layers, Package, Play, RefreshCw, RotateCw, Square } from 'lucide-react'
import { useState } from 'react'

import { api, unwrap } from '@/api/client'
import { appQuery, deploymentsQuery, domainsQuery, meQuery } from '@/api/queries'
import { CopyButton } from '@/components/app/copy-button'
import { ErrorState, Status } from '@/components/app/state'
import { Badge } from '@rig/ui/badge'
import { Banner, BannerAction, BannerActions, BannerDescription, BannerTitle } from '@rig/ui/banner'
import { Tabs, TabsItem } from '@rig/ui/tabs'
import {
  AlertDialog,
  AlertDialogAction,
  AlertDialogCancel,
  AlertDialogContent,
  AlertDialogDescription,
  AlertDialogFooter,
  AlertDialogHeader,
  AlertDialogTitle,
} from '@/components/ui/alert-dialog'
import { Button } from '@/components/ui/button'
import { Skeleton } from '@/components/ui/skeleton'
import { Spinner } from '@/components/ui/spinner'
import { hasRole } from '@/lib/nav'
import { APP_STATUS } from '@/lib/status'

export const Route = createFileRoute('/_app/apps/$appId')({
  loader: async ({ context, params }) => {
    const app = await context.queryClient.ensureQueryData(appQuery(params.appId))
    return {
      crumb: app.name,
      parents: [
        { label: 'Projects', to: '/projects' },
        { label: app.project_name, to: `/projects/${app.project_id}` },
      ],
    }
  },
  errorComponent: ({ error, reset }) => (
    <div className="mx-auto w-full max-w-6xl px-4 py-6 md:px-8 md:py-8">
      <ErrorState error={error} onRetry={reset} />
    </div>
  ),
  component: AppLayout,
})

const TABS = [
  { to: '/apps/$appId', suffix: '', label: 'Overview' },
  { to: '/apps/$appId/deployments', suffix: '/deployments', label: 'Deployments' },
  { to: '/apps/$appId/logs', suffix: '/logs', label: 'Logs' },
  { to: '/apps/$appId/terminal', suffix: '/terminal', label: 'Terminal' },
  { to: '/apps/$appId/environment', suffix: '/environment', label: 'Environment' },
  { to: '/apps/$appId/domains', suffix: '/domains', label: 'Domains' },
  { to: '/apps/$appId/settings', suffix: '/settings', label: 'Settings' },
] as const

function domainHref(d: { host: string; port?: number | null; path?: string | null; tls_mode?: string }) {
  const pathSuffix = d.path && d.path !== '/' ? d.path : ''
  return `${d.tls_mode === 'off' ? 'http' : 'https'}://${d.host}${d.port ? `:${d.port}` : ''}${pathSuffix}`
}

function AppLayout() {
  const { appId } = Route.useParams()
  const { data: me } = useQuery(meQuery)
  const { data: app } = useQuery(appQuery(appId))
  const { data: domains } = useQuery(domainsQuery(appId))
  const { data: deployments } = useQuery(deploymentsQuery(appId))
  const queryClient = useQueryClient()
  const navigate = useNavigate()
  const [confirmStop, setConfirmStop] = useState(false)
  const canDeploy = me ? hasRole(me.role, 'developer') : false
  const { pathname } = useLocation()

  const refresh = () => queryClient.invalidateQueries({ queryKey: ['apps'] })

  const deploy = useMutation({
    mutationFn: () => unwrap(api.POST('/api/v1/apps/{id}/deploy', { params: { path: { id: appId } } })),
    meta: { success: 'Deployment started' },
    onSuccess: async () => {
      await refresh()
      await navigate({ to: '/apps/$appId/deployments', params: { appId } })
    },
  })

  const start = useMutation({
    mutationFn: () => unwrap(api.POST('/api/v1/apps/{id}/start', { params: { path: { id: appId } } })),
    meta: { success: 'Starting app' },
    onSuccess: async () => {
      await refresh()
      await navigate({ to: '/apps/$appId/deployments', params: { appId } })
    },
  })

  const restart = useMutation({
    mutationFn: () => unwrap(api.POST('/api/v1/apps/{id}/restart', { params: { path: { id: appId } } })),
    meta: { success: 'Restarting app' },
    onSuccess: async () => {
      await refresh()
      await navigate({ to: '/apps/$appId/deployments', params: { appId } })
    },
  })

  const stop = useMutation({
    mutationFn: () => unwrap(api.POST('/api/v1/apps/{id}/stop', { params: { path: { id: appId } } })),
    meta: { success: 'App stopped' },
    onSuccess: () => {
      setConfirmStop(false)
      return refresh()
    },
  })

  const wake = useMutation({
    mutationFn: () => unwrap(api.POST('/api/v1/apps/{id}/wake', { params: { path: { id: appId } } })),
    meta: { success: 'App awake' },
    onSuccess: refresh,
  })

  if (!app) {
    return (
      <div className="mx-auto flex w-full max-w-6xl flex-col gap-4 px-4 py-6 md:px-8 md:py-8">
        <Skeleton className="h-8 w-56" />
        <Skeleton className="h-9 w-full" />
        <Skeleton className="h-48 w-full" />
      </div>
    )
  }

  const status = APP_STATUS[app.status]
  const busy = app.status === 'deploying'
  const firstDomain = domains?.[0]
  const firstPathSuffix = firstDomain?.path && firstDomain.path !== '/' ? firstDomain.path : ''
  const url = firstDomain
    ? `${firstDomain.host}${firstDomain.port ? `:${firstDomain.port}` : ''}${firstPathSuffix}`
    : app.primary_url
      ? app.primary_url.replace(/^https?:\/\//i, '')
      : app.domains[0]
  const urlHref = firstDomain
    ? domainHref(firstDomain)
    : app.primary_url ?? (url ? `https://${url}` : null)
  const SourceIcon = app.source_kind === 'git' ? GitBranch : Package
  const basePath = `/apps/${appId}`
  const isCompose = app.build_type === 'compose'
  const isSpa = app.build_type === 'spa' || app.service_kind === 'static'
  const isLocal = app.source_kind === 'local'
  const hasPriorRelease = Boolean(
    app.current_deployment_id ||
      deployments?.some((d) => d.status === 'running' || d.status === 'superseded' || d.image_ref),
  )
  const bannerNeedsAction = Boolean(
    app.secrets_restart_needed && canDeploy && !(isLocal && (isSpa || app.status !== 'running')),
  )
  const bannerShowsRestart = bannerNeedsAction && app.status === 'running' && !isSpa
  const bannerShowsRedeploy = bannerNeedsAction && !(app.status === 'running' && !isSpa)
  const visibleTabs = TABS.filter((t) => {
    if (isSpa && t.suffix === '/terminal') return false
    return true
  }).map((t) => (isCompose && t.suffix === '' ? { ...t, label: 'Services' } : t))
  const selectedIndex = Math.max(
    0,
    visibleTabs.findIndex((t) =>
      t.suffix === ''
        ? pathname === basePath || pathname === `${basePath}/`
        : t.suffix === '/deployments'
          ? pathname.startsWith(`${basePath}/deployments`) || pathname.startsWith(`${basePath}/previews`)
          : pathname.startsWith(`${basePath}${t.suffix}`),
    ),
  )

  return (
    <div className="mx-auto flex w-full max-w-6xl flex-col gap-6 px-4 py-6 md:px-8 md:py-8">
      <header className="flex flex-col gap-4 sm:flex-row sm:items-start sm:justify-between">
        <div className="flex min-w-0 flex-col gap-1.5">
          <div className="flex flex-wrap items-center gap-x-3 gap-y-1">
            <h1 className="truncate text-xl font-semibold tracking-tight">{app.name}</h1>
            <Status tone={app.sleeping ? 'idle' : status.tone} variant="solid">
              {app.sleeping ? 'Sleeping' : status.label}
            </Status>
            {isCompose ? (
              <Badge variant="solid" color="blue" size="compact" icon={Layers}>
                Docker Compose
              </Badge>
            ) : app.build_type === 'spa' ? (
              <Badge variant="solid" color="blue" size="compact">
                Static / SPA
              </Badge>
            ) : null}
            {app.framework ? (
              <Badge variant="solid" color="purple" size="compact">
                {app.framework}
              </Badge>
            ) : null}
          </div>
          <div className="flex min-w-0 flex-wrap items-center gap-x-4 gap-y-1 text-[13px] text-muted-foreground">
            <span className="flex min-w-0 items-center gap-1.5">
              <SourceIcon className="size-3.5 shrink-0" aria-hidden />
              <span className="truncate font-mono text-xs">
                {app.source_kind === 'git'
                  ? app.git_url
                  : isLocal
                    ? 'Local upload (rig up)'
                    : app.image}
              </span>
            </span>
            {isCompose ? (
              <span className="flex items-center gap-1.5 font-mono text-xs">
                <FileCode2 className="size-3.5 shrink-0" aria-hidden />
                {app.compose_path || 'docker-compose.yml'}
              </span>
            ) : null}
            {url && urlHref ? (
              <a
                href={urlHref}
                target="_blank"
                rel="noreferrer"
                className="flex items-center gap-1 text-foreground underline-offset-4 hover:underline"
              >
                {url}
                <ExternalLink className="size-3" aria-hidden />
              </a>
            ) : null}
          </div>
        </div>
        {canDeploy ? (
          <div className="flex shrink-0 flex-wrap items-center gap-2 [&>button]:whitespace-nowrap">
            {app.sleeping ? (
              <Button variant="outline" onClick={() => wake.mutate()} disabled={wake.isPending}>
                <Play data-icon="inline-start" />
                Wake
              </Button>
            ) : null}
            {app.status === 'running' && !isSpa && !app.sleeping && !bannerShowsRestart ? (
              <Button
                variant="outline"
                onClick={() => restart.mutate()}
                disabled={busy || restart.isPending}
              >
                {restart.isPending ? (
                  <Spinner data-icon="inline-start" />
                ) : (
                  <RefreshCw data-icon="inline-start" />
                )}
                Restart
              </Button>
            ) : null}
            {app.status === 'running' ? (
              <Button variant="outline" onClick={() => setConfirmStop(true)} disabled={busy}>
                <Square data-icon="inline-start" />
                Stop
              </Button>
            ) : null}
            {isLocal ? (
              app.status === 'stopped' || app.status === 'failed' ? (
                hasPriorRelease ? (
                  <Button onClick={() => start.mutate()} disabled={busy || start.isPending}>
                    {start.isPending ? <Spinner data-icon="inline-start" /> : <Play data-icon="inline-start" />}
                    Start
                  </Button>
                ) : (
                  <span className="inline-flex items-center gap-1.5 rounded-md border border-border/80 bg-card py-1 pr-1 pl-2.5 font-mono text-xs text-muted-foreground">
                    <span>rig up --app {app.project_name}/{app.slug}</span>
                    <CopyButton
                      value={`rig up --app ${app.project_name}/${app.slug}`}
                      label="Copy rig up command"
                    />
                  </span>
                )
              ) : app.status === 'idle' ? (
                <span className="inline-flex items-center gap-1.5 rounded-md border border-border/80 bg-card py-1 pr-1 pl-2.5 font-mono text-xs text-muted-foreground">
                  <span>rig up --app {app.project_name}/{app.slug}</span>
                  <CopyButton
                    value={`rig up --app ${app.project_name}/${app.slug}`}
                    label="Copy rig up command"
                  />
                </span>
              ) : null
            ) : (
              <>
                {(app.status === 'stopped' || app.status === 'failed') && hasPriorRelease ? (
                  <Button
                    variant="outline"
                    onClick={() => start.mutate()}
                    disabled={busy || start.isPending}
                  >
                    {start.isPending ? <Spinner data-icon="inline-start" /> : <Play data-icon="inline-start" />}
                    Start
                  </Button>
                ) : null}
                {!bannerShowsRedeploy ? (
                  <Button onClick={() => deploy.mutate()} disabled={busy || deploy.isPending}>
                    {busy || deploy.isPending ? (
                      <Spinner data-icon="inline-start" />
                    ) : app.current_deployment_id ? (
                      <RotateCw data-icon="inline-start" />
                    ) : (
                      <Play data-icon="inline-start" />
                    )}
                    {busy ? 'Deploying' : app.current_deployment_id ? 'Redeploy' : 'Deploy'}
                  </Button>
                ) : null}
              </>
            )}
          </div>
        ) : null}
      </header>

      {app.secrets_restart_needed ? (
        <Banner status="warning" contrast="high" size="compact">
          <BannerTitle>
            {isSpa || app.status !== 'running'
              ? app.current_deployment_id
                ? 'Redeploy needed to apply updated environment'
                : 'Deploy needed to apply environment'
              : 'Restart needed to apply updated environment'}
          </BannerTitle>
          <BannerDescription>
            {isLocal && (isSpa || app.status !== 'running')
              ? 'Environment variables or vault secrets changed since the last deploy. Push a new build with rig up to apply.'
              : 'Environment variables or vault secrets changed since the last deploy.'}
          </BannerDescription>
          {bannerNeedsAction ? (
            <BannerActions>
              {bannerShowsRestart ? (
                <BannerAction
                  disabled={busy || restart.isPending}
                  onClick={() => restart.mutate()}
                >
                  Restart now
                </BannerAction>
              ) : (
                <BannerAction
                  disabled={busy || deploy.isPending}
                  onClick={() => deploy.mutate()}
                >
                  {app.current_deployment_id ? 'Redeploy' : 'Deploy'}
                </BannerAction>
              )}
            </BannerActions>
          ) : null}
        </Banner>
      ) : null}

      <div className="relative -mx-4 md:mx-0">
        <div className="overflow-x-auto px-4 md:px-0">
          <Tabs
            selectedIndex={selectedIndex}
            onSelect={(i) => {
              const target = visibleTabs[i]
              if (target) void navigate({ to: target.to, params: { appId } })
            }}
            aria-label="App sections"
            className="w-fit border border-border/80 bg-card/70"
          >
            {visibleTabs.map((tab, i) => (
              <TabsItem key={tab.to} index={i} label={tab.label} />
            ))}
          </Tabs>
        </div>
        <div
          aria-hidden="true"
          className="pointer-events-none absolute inset-y-0 right-0 w-8 bg-gradient-to-l from-background to-transparent md:hidden"
        />
      </div>

      <Outlet />

      <AlertDialog open={confirmStop} onOpenChange={setConfirmStop}>
        <AlertDialogContent>
          <AlertDialogHeader>
            <AlertDialogTitle>Stop {app.name}?</AlertDialogTitle>
            <AlertDialogDescription>
              {isCompose
                ? 'All services in this Docker Compose stack are stopped and routed domains stop answering until the next deploy. Settings and history stay intact.'
                : 'The container is removed and domains stop answering until the next deploy. Settings and history stay intact.'}
            </AlertDialogDescription>
          </AlertDialogHeader>
          <AlertDialogFooter>
            <AlertDialogCancel>Keep running</AlertDialogCancel>
            <AlertDialogAction
              variant="destructive"
              disabled={stop.isPending}
              onClick={(e) => {
                e.preventDefault()
                stop.mutate()
              }}
            >
              {stop.isPending ? <Spinner data-icon="inline-start" /> : null}
              {isCompose ? 'Stop stack' : 'Stop app'}
            </AlertDialogAction>
          </AlertDialogFooter>
        </AlertDialogContent>
      </AlertDialog>
    </div>
  )
}
