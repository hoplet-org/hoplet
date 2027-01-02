import { MachinesSettings, type MachineActions } from '@hoplet/ui/app/machines'
import { Page, Panel } from '@hoplet/ui/app/page'
import { useQuery, useQueryClient } from '@tanstack/react-query'
import { Server, ShieldAlert } from 'lucide-react'
import { api, unwrap } from '@/api/client'
import { machinesQuery, meQuery, metaQuery, projectsQuery } from '@/api/queries'
import { EmptyState, ErrorState } from '@/components/app/state'
import { Skeleton } from '@/components/ui/skeleton'
import { bytes, timeAgo } from '@/lib/format'
import { hasRole } from '@/lib/nav'

const byId = (id: string) => ({ params: { path: { id } } })

const actions: MachineActions = {
  create: (name, roles) => unwrap(api.POST('/api/v1/machines', { body: { name, roles } })),
  invite: (id) => unwrap(api.POST('/api/v1/machines/{id}/invitation', byId(id))),
  drain: (id) => unwrap(api.POST('/api/v1/machines/{id}/drain', byId(id))),
  resume: (id) => unwrap(api.POST('/api/v1/machines/{id}/resume', byId(id))),
  revoke: (id) => unwrap(api.POST('/api/v1/machines/{id}/revoke', byId(id))),
  listProjects: (id) => unwrap(api.GET('/api/v1/machines/{id}/projects', byId(id))),
  grant: (id, project_id) =>
    unwrap(api.PUT('/api/v1/machines/{id}/projects/{project_id}', { params: { path: { id, project_id } } })),
  ungrant: (id, project_id) =>
    unwrap(api.DELETE('/api/v1/machines/{id}/projects/{project_id}', { params: { path: { id, project_id } } })),
  gateway: {
    get: (id) => unwrap(api.GET('/api/v1/machines/{id}/gateway', byId(id))),
    approve: (id, endpoint) => unwrap(api.PUT('/api/v1/machines/{id}/gateway', { ...byId(id), body: endpoint })),
    withdraw: (id) => unwrap(api.DELETE('/api/v1/machines/{id}/gateway', byId(id))),
  },
}

export function MachinesPage() {
  const queryClient = useQueryClient()
  const me = useQuery(meQuery).data
  const meta = useQuery(metaQuery)
  const canRead = me ? hasRole(me.role, 'developer') : false
  const supported = Boolean(meta.data?.mode && meta.data.capabilities?.includes('machines'))
  const enabled = canRead && supported
  const machines = useQuery({ ...machinesQuery, enabled })
  const projects = useQuery({ ...projectsQuery, enabled })

  const blocked = !canRead ? (
    <EmptyState icon={ShieldAlert} title="Developer access required" />
  ) : meta.isError ? (
    <ErrorState error={meta.error} onRetry={() => void meta.refetch()} />
  ) : meta.data && !supported ? (
    <EmptyState icon={Server} title="Machines are not available on this server">
      Check the server version and enable the agent listener.
    </EmptyState>
  ) : null

  const error = machines.error ?? projects.error

  return (
    <Page title="Machines" className="max-w-3xl">
      {blocked ??
        (error ? (
          <ErrorState
            error={error}
            onRetry={() => {
              void machines.refetch()
              void projects.refetch()
            }}
          />
        ) : !machines.data || !projects.data ? (
          <Panel>
            <div className="space-y-2">
              {Array.from({ length: 3 }, (_, i) => (
                <Skeleton key={i} className="h-10" />
              ))}
            </div>
          </Panel>
        ) : (
          <MachinesSettings
            key={me?.role}
            machines={machines.data}
            projects={projects.data}
            canManage={me?.role === 'owner'}
            remoteRuntimes={meta.data?.capabilities?.includes('remote_runtimes') ?? false}
            actions={actions}
            onChanged={() => void queryClient.invalidateQueries({ queryKey: machinesQuery.queryKey })}
            timeAgo={timeAgo}
            formatBytes={bytes}
          />
        ))}
    </Page>
  )
}
