import { useQuery } from '@tanstack/react-query'
import { createFileRoute, useNavigate } from '@tanstack/react-router'
import { SquareTerminal } from 'lucide-react'
import { lazy, Suspense } from 'react'

import { appQuery, composeServicesQuery, meQuery } from '@/api/queries'
import { ComposeServiceFilter } from '@/components/app/compose-service-filter'
import { Panel } from '@hoplet/ui/app/page'
import { EmptyState } from '@/components/app/state'
import { Skeleton } from '@/components/ui/skeleton'
import { hasRole } from '@/lib/nav'

// xterm is the heaviest thing in the dashboard; only this tab pays for it.
const Terminal = lazy(() => import('@/components/app/terminal'))

export const Route = createFileRoute('/_app/apps/$appId/terminal')({
  staticData: { crumb: 'Terminal' },
  validateSearch: (search: Record<string, unknown>): { service?: string } => ({
    service: typeof search.service === 'string' && search.service ? search.service : undefined,
  }),
  component: AppTerminal,
})

const SIZE = 'h-[calc(100dvh-19rem)] min-h-80'

function AppTerminal() {
  const { appId } = Route.useParams()
  const { service } = Route.useSearch()
  const navigate = useNavigate()
  const { data: me } = useQuery(meQuery)
  const { data: app } = useQuery(appQuery(appId))
  const isCompose = app?.build_type === 'compose'
  const services = useQuery({
    ...composeServicesQuery(appId),
    enabled: Boolean(isCompose),
  })

  if (!app || !me) return null
  if (!hasRole(me.role, 'developer')) {
    return (
      <Panel>
        <EmptyState icon={SquareTerminal} title="Your role cannot open a shell">
          A shell can read the app's secrets, so it needs the developer role or above. Ask an admin to change yours.
        </EmptyState>
      </Panel>
    )
  }
  if (app.status !== 'running') {
    return (
      <Panel>
        <EmptyState icon={SquareTerminal} title="No container to connect to">
          Deploy the {isCompose ? 'compose stack' : 'app'}, then open a shell in a running container here.
        </EmptyState>
      </Panel>
    )
  }

  const serviceList = services.data ?? []
  const runningServices = serviceList.filter((s) => s.status === 'running')
  const activeService = isCompose
    ? service ??
      runningServices.find((s) => s.is_primary)?.name ??
      runningServices[0]?.name ??
      serviceList.find((s) => s.is_primary)?.name ??
      serviceList[0]?.name
    : undefined

  return (
    <div className="flex flex-col gap-3">
      {isCompose && serviceList.length > 0 ? (
        <ComposeServiceFilter
          services={serviceList}
          activeService={activeService}
          disableStopped
          label="Service:"
          onSelect={(svc) =>
            void navigate({ to: '/apps/$appId/terminal', params: { appId }, search: svc ? { service: svc } : {} })
          }
        />
      ) : null}

      <Suspense fallback={<Skeleton className={SIZE} />}>
        {/* Keyed on the deployment + compose service: switching containers starts a fresh shell. */}
        <Terminal
          key={`${app.current_deployment_id ?? ''}:${activeService ?? ''}`}
          appId={appId}
          service={activeService}
          className={SIZE}
        />
      </Suspense>
      <p className="text-caption text-muted-foreground">
        Changes made here live only in this container and are gone after the next deployment. Every shell is recorded
        in the audit log.
      </p>
    </div>
  )
}
