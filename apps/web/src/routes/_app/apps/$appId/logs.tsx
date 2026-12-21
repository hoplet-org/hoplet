import { useQuery } from '@tanstack/react-query'
import { createFileRoute, Link, useNavigate } from '@tanstack/react-router'
import { useEffect, useState } from 'react'
import { RefreshCw, ScrollText, TriangleAlert } from 'lucide-react'

import { appQuery, composeServicesQuery, deploymentsQuery } from '@/api/queries'
import { LogViewer } from '@/components/app/log-viewer'
import { Panel } from '@rig/ui/app/page'
import { EmptyState, Status } from '@/components/app/state'
import { Banner, BannerAction, BannerActions, BannerDescription, BannerTitle } from '@rig/ui/banner'
import { Button } from '@/components/ui/button'
import { useLogStream } from '@/hooks/use-log-stream'
import { fullDate, timeAgo } from '@/lib/format'
import { cn } from '@rig/ui/lib/utils'

interface ProbeResult {
  url: string
  kind: 'missing_container' | 'stream_error'
  status?: number
  message: string
}

export const Route = createFileRoute('/_app/apps/$appId/logs')({
  staticData: { crumb: 'Logs' },
  validateSearch: (search: Record<string, unknown>): { service?: string } => ({
    service: typeof search.service === 'string' && search.service ? search.service : undefined,
  }),
  component: AppLogs,
})

function AppLogs() {
  const { appId } = Route.useParams()
  const { service } = Route.useSearch()
  const navigate = useNavigate()
  const { data: app } = useQuery(appQuery(appId))
  const deployments = useQuery(deploymentsQuery(appId))
  const isCompose = app?.build_type === 'compose'
  const services = useQuery({
    ...composeServicesQuery(appId),
    enabled: Boolean(isCompose),
  })

  const serviceList = services.data ?? []
  const activeService = isCompose ? service ?? 'all' : undefined
  const serviceParam =
    isCompose && activeService && activeService !== 'all'
      ? `&service=${encodeURIComponent(activeService)}`
      : ''

  // Try streaming whenever a deployment/container may exist — including failed or
  // stopped apps whose retained container can still have diagnostic output.
  const canAttemptLogs = Boolean(
    app &&
      (app.status === 'running' ||
        app.current_deployment_id ||
        (isCompose && serviceList.length > 0) ||
        app.status === 'failed' ||
        app.status === 'stopped'),
  )
  // Keyed on the deployment & selected compose service so switching reconnects cleanly.
  const url =
    app && canAttemptLogs
      ? `/api/v1/apps/${appId}/logs?d=${app.current_deployment_id ?? ''}${serviceParam}`
      : null
  const { lines, state, errorMessage, droppedCount, totalReceived, retry } = useLogStream(url, {
    replays: true,
  })
  const [probe, setProbe] = useState<ProbeResult | null>(null)

  // EventSource hides HTTP status codes and JSON error bodies; probe once on a
  // connection error so missing containers (404/409) are distinct from stream errors.
  useEffect(() => {
    if (!url || state !== 'error' || lines.some((l) => !l._synthetic)) return
    const controller = new AbortController()
    let active = true
    const probeUrl = `${url}&follow=false&tail=1`
    fetch(probeUrl, { credentials: 'same-origin', signal: controller.signal })
      .then(async (res) => {
        if (!active) return
        if (res.ok) {
          controller.abort()
          setProbe({
            url,
            kind: 'stream_error',
            status: res.status,
            message: errorMessage ?? 'Log stream disconnected before delivering output.',
          })
          return
        }
        let serverMessage: string | null = null
        try {
          const json = (await res.json()) as { error?: { message?: string } }
          if (typeof json?.error?.message === 'string' && json.error.message.trim()) {
            serverMessage = json.error.message.trim()
          }
        } catch {
          // Ignore non-JSON error bodies.
        }
        if (res.status === 404 || res.status === 409) {
          setProbe({
            url,
            kind: 'missing_container',
            status: res.status,
            message:
              serverMessage ??
              (activeService && activeService !== 'all'
                ? `No container found for compose service "${activeService}".`
                : 'No container is currently available for this app.'),
          })
        } else {
          setProbe({
            url,
            kind: 'stream_error',
            status: res.status,
            message: serverMessage ?? `Log stream returned HTTP ${res.status}.`,
          })
        }
      })
      .catch(() => {
        if (!active || controller.signal.aborted) return
        setProbe({
          url,
          kind: 'stream_error',
          message: 'Could not reach the server to inspect container logs.',
        })
      })
    return () => {
      active = false
      controller.abort()
    }
  }, [url, state, errorMessage, activeService, lines])

  if (!app) return null

  const relevantDeploymentId = app.current_deployment_id ?? deployments.data?.[0]?.id
  const activeProbe = probe && probe.url === url ? probe : null
  const isRetainedState = app.status === 'failed' || app.status === 'stopped'
  const hasRealLines = lines.some((l) => !l._synthetic)
  const probing = Boolean(url && state === 'error' && !hasRealLines && !activeProbe)

  const buildLink = (
    <Button
      variant="outline"
      size="sm"
      nativeButton={false}
      render={
        <Link
          to="/apps/$appId/deployments"
          params={{ appId }}
          search={relevantDeploymentId ? { d: relevantDeploymentId } : {}}
        />
      }
    >
      View build output
    </Button>
  )

  const crashBanner = app.last_crash ? (
    <Banner role="alert" status={app.status === 'failed' ? 'error' : 'warning'} contrast="high" size="compact" icon={TriangleAlert}>
      <BannerTitle>
        {app.status === 'failed' ? 'App is down' : 'Last crash'}
        <span className="ml-1.5 font-normal text-muted-foreground">
          <time dateTime={app.last_crash.at} title={fullDate(app.last_crash.at)}>
            {timeAgo(app.last_crash.at)}
          </time>
          {app.last_crash.restarts > 0
            ? ` · ${app.last_crash.restarts} restart${app.last_crash.restarts === 1 ? '' : 's'}`
            : null}
        </span>
      </BannerTitle>
      <BannerDescription>It {app.last_crash.reason}.</BannerDescription>
      <BannerActions>
        <BannerAction
          onClick={() =>
            void navigate({
              to: '/apps/$appId/deployments',
              params: { appId },
              search: relevantDeploymentId ? { d: relevantDeploymentId } : {},
            })
          }
        >
          View build
        </BannerAction>
      </BannerActions>
    </Banner>
  ) : null

  const serviceSelector =
    isCompose && serviceList.length > 0 ? (
      <div className="flex flex-wrap items-center gap-1.5">
        <button
          type="button"
          onClick={() => void navigate({ to: '/apps/$appId/logs', params: { appId }, search: {} })}
          className={cn(
            'rounded-lg border px-2.5 py-1 text-[12.5px] font-medium transition-colors',
            activeService === 'all'
              ? 'border-primary/70 bg-primary/10 text-foreground'
              : 'border-border/80 bg-card/70 text-muted-foreground hover:text-foreground',
          )}
        >
          All services ({serviceList.length})
        </button>
        {serviceList.map((svc) => (
          <button
            key={svc.name}
            type="button"
            onClick={() =>
              void navigate({ to: '/apps/$appId/logs', params: { appId }, search: { service: svc.name } })
            }
            className={cn(
              'inline-flex items-center gap-1.5 rounded-lg border px-2.5 py-1 font-mono text-xs transition-colors',
              activeService === svc.name
                ? 'border-primary/70 bg-primary/10 font-medium text-foreground'
                : 'border-border/80 bg-card/70 text-muted-foreground hover:text-foreground',
            )}
          >
            <span
              className={cn(
                'size-1.5 rounded-full',
                svc.status === 'running' ? 'bg-emerald-500' : 'bg-muted-foreground/50',
              )}
            />
            {svc.name}
          </button>
        ))}
      </div>
    ) : null

  const handleRetry = () => {
    setProbe(null)
    retry()
  }

  if (!canAttemptLogs) {
    return (
      <div className="flex flex-col gap-3">
        {crashBanner}
        <Panel>
          <EmptyState icon={ScrollText} title="No container to read from" action={buildLink}>
            Deploy the {isCompose ? 'compose stack' : 'app'} to stream container output. Build output is recorded under
            Deployments.
          </EmptyState>
        </Panel>
      </div>
    )
  }

  if (state === 'error' && !hasRealLines && activeProbe?.kind === 'missing_container') {
    const missingSingleService = isCompose && activeService && activeService !== 'all'
    return (
      <div className="flex flex-col gap-3">
        {crashBanner}
        {serviceSelector}
        <Panel>
          <EmptyState
            icon={ScrollText}
            title={missingSingleService ? `No container for ${activeService}` : 'No container available'}
            action={
              <div className="flex flex-wrap items-center justify-center gap-2">
                {missingSingleService ? (
                  <Button
                    variant="outline"
                    size="sm"
                    onClick={() => void navigate({ to: '/apps/$appId/logs', params: { appId }, search: {} })}
                  >
                    All services
                  </Button>
                ) : null}
                {buildLink}
                <Button variant="ghost" size="sm" onClick={handleRetry}>
                  <RefreshCw data-icon="inline-start" />
                  Check again
                </Button>
              </div>
            }
          >
            {activeProbe.message}
          </EmptyState>
        </Panel>
      </div>
    )
  }

  const noticeText =
    activeProbe?.message ??
    errorMessage ??
    (state === 'reconnecting'
      ? 'Connection interrupted. Reconnecting…'
      : state === 'ended'
        ? isRetainedState
          ? `Showing retained logs (${app.status === 'failed' ? 'failed' : 'stopped'}).`
          : 'Container log stream ended.'
        : 'Log stream disconnected.')

  return (
    <div className="flex flex-col gap-3">
      {crashBanner}
      {serviceSelector}

      <LogViewer
        lines={lines}
        earlierCount={droppedCount}
        totalLines={totalReceived > lines.length ? totalReceived : undefined}
        className="h-[calc(100dvh-19rem)] min-h-80"
        notice={
          state === 'error' || state === 'reconnecting' || state === 'ended' || errorMessage || (isRetainedState && hasRealLines) ? (
            <div
              role={state === 'error' ? 'alert' : 'status'}
              className={cn(
                'flex shrink-0 flex-wrap items-center justify-between gap-2 border-b px-3 py-1.5 text-xs',
                state === 'error'
                  ? 'border-fail/30 bg-fail/[0.06] text-fail'
                  : 'border-amber-500/30 bg-amber-500/[0.07] text-foreground',
              )}
            >
              <span className="min-w-0 flex-1">
                {probing
                  ? 'Checking whether a container is available…'
                  : state === 'live' && isRetainedState
                    ? `Reading retained container logs (${app.status === 'failed' ? 'app failed' : 'app stopped'}).`
                    : noticeText}
              </span>
              <div className="flex shrink-0 items-center gap-1.5">
                {isRetainedState ? (
                  <Button
                    type="button"
                    size="xs"
                    variant="outline"
                    nativeButton={false}
                    render={
                      <Link
                        to="/apps/$appId/deployments"
                        params={{ appId }}
                        search={relevantDeploymentId ? { d: relevantDeploymentId } : {}}
                      />
                    }
                  >
                    Build logs
                  </Button>
                ) : null}
                <Button type="button" size="xs" variant="outline" onClick={handleRetry}>
                  <RefreshCw data-icon="inline-start" />
                  {state === 'ended' ? 'Reconnect' : 'Retry'}
                </Button>
              </div>
            </div>
          ) : null
        }
        status={
          state === 'live' ? (
            <Status tone={isRetainedState ? 'warn' : 'ok'}>
              {isRetainedState
                ? `Retained · ${app.status === 'failed' ? 'Failed' : 'Stopped'}`
                : isCompose && activeService && activeService !== 'all'
                  ? `Live · ${activeService}`
                  : 'Live'}
            </Status>
          ) : state === 'reconnecting' ? (
            <Status tone="busy">Reconnecting</Status>
          ) : state === 'ended' ? (
            <Status tone="idle">Stream ended</Status>
          ) : state === 'error' ? (
            <Status tone="fail">Stream error</Status>
          ) : (
            <Status tone="busy">Connecting</Status>
          )
        }
        empty={
          isRetainedState
            ? 'No retained container output recorded.'
            : 'The container has not written anything yet.'
        }
      />
    </div>
  )
}
