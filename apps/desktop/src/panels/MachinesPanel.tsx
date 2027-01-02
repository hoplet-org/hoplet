import { useMemo } from 'react'
import { useQuery } from '@tanstack/react-query'
import { MachinesSettings, type MachineActions } from '@hoplet/ui/app/machines'
import { Banner, BannerAction, BannerActions, BannerDescription, BannerTitle } from '@hoplet/ui/banner'
import { formatBytes, relativeTime } from '@/lib/format'
import { desktopApi } from '@/lib/ipc'
import type { Project } from '@/lib/types'

export function MachinesPanel({
  serverId,
  projects,
  canManage,
  remoteRuntimes,
}: {
  serverId: string
  projects: Project[]
  canManage: boolean
  remoteRuntimes: boolean
}) {
  const machines = useQuery({
    queryKey: ['desktop', serverId, 'machines'],
    queryFn: () => desktopApi.listMachines(serverId),
    refetchInterval: 5_000,
  })
  const actions = useMemo<MachineActions>(
    () => ({
      create: (name, roles) => desktopApi.createMachine(serverId, name, roles),
      invite: (id) => desktopApi.inviteMachine(serverId, id),
      drain: (id) => desktopApi.drainMachine(serverId, id),
      resume: (id) => desktopApi.resumeMachine(serverId, id),
      revoke: (id) => desktopApi.revokeMachine(serverId, id),
      listProjects: (id) => desktopApi.listMachineProjects(serverId, id),
      grant: (id, projectId) => desktopApi.setMachineGrant(serverId, id, projectId, true),
      ungrant: (id, projectId) => desktopApi.setMachineGrant(serverId, id, projectId, false),
      gateway: {
        get: (id) => desktopApi.getMachineGateway(serverId, id),
        approve: (id, endpoint) => desktopApi.approveMachineGateway(serverId, id, endpoint),
        withdraw: (id) => desktopApi.withdrawMachineGateway(serverId, id),
      },
    }),
    [serverId],
  )

  if (machines.isError) {
    return (
      <Banner role="alert" status="error" contrast="high" size="compact">
        <BannerTitle>Could not load machines</BannerTitle>
        <BannerDescription>{String(machines.error)}</BannerDescription>
        <BannerActions>
          <BannerAction onClick={() => void machines.refetch()}>Retry</BannerAction>
        </BannerActions>
      </Banner>
    )
  }
  if (!machines.data) return <div className="h-32 animate-pulse rounded-xl bg-card" aria-label="Loading machines" />
  return (
    <MachinesSettings
      key={canManage ? 'owner' : 'reader'}
      machines={machines.data}
      projects={projects}
      canManage={canManage}
      remoteRuntimes={remoteRuntimes}
      actions={actions}
      onChanged={() => void machines.refetch()}
      timeAgo={relativeTime}
      formatBytes={formatBytes}
    />
  )
}
