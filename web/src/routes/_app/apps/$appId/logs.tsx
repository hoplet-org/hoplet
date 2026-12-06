import { useQuery } from '@tanstack/react-query'
import { createFileRoute, useNavigate } from '@tanstack/react-router'
import { ScrollText } from 'lucide-react'

import { appQuery, composeServicesQuery } from '@/api/queries'
import { LogViewer } from '@/components/app/log-viewer'
import { Panel } from '@rig/ui/app/page'
import { EmptyState, Status } from '@/components/app/state'
import { useLogStream } from '@/hooks/use-log-stream'
import { cn } from '@rig/ui/lib/utils'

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
  const isCompose = app?.build_type === 'compose'
  const services = useQuery({
    ...composeServicesQuery(appId),
    enabled: Boolean(isCompose),
  })
  const running = app?.status === 'running'
  const activeService = isCompose ? service ?? 'all' : undefined
  const serviceParam =
    isCompose && activeService && activeService !== 'all'
      ? `&service=${encodeURIComponent(activeService)}`
      : ''
  // Keyed on the deployment & selected compose service so switching reconnects cleanly.
  const url = running
    ? `/api/v1/apps/${appId}/logs?d=${app.current_deployment_id ?? ''}${serviceParam}`
    : null
  const { lines, state } = useLogStream(url, { replays: true })

  if (!app) return null
  if (!running) {
    return (
      <Panel>
        <EmptyState icon={ScrollText} title="No container to read from">
          Logs appear here while the {isCompose ? 'compose stack' : 'app'} is running. Build output is under
          Deployments.
        </EmptyState>
      </Panel>
    )
  }

  const serviceList = services.data ?? []

  return (
    <div className="flex flex-col gap-3">
      {isCompose && serviceList.length > 0 ? (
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
      ) : null}

      <LogViewer
        lines={lines}
        className="h-[calc(100dvh-19rem)] min-h-80"
        status={
          state === 'live' ? (
            <Status tone="ok">
              {isCompose && activeService && activeService !== 'all' ? `Live · ${activeService}` : 'Live'}
            </Status>
          ) : state === 'error' ? (
            <Status tone="fail">Disconnected</Status>
          ) : (
            <Status tone="busy">Connecting</Status>
          )
        }
        empty="The container has not written anything yet."
      />
    </div>
  )
}
