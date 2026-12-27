import { useState } from 'react'
import { useQuery, useQueryClient } from '@tanstack/react-query'
import { AppEnvironmentPanel, type AppEnvironment } from '@hoplet/ui/app/app-environment'
import { toast } from '@hoplet/ui/toast'
import { desktopApi } from '../lib/ipc'

export function AppEnvironmentSection({
  serverId,
  appId,
  appName,
}: {
  serverId: string
  appId: string
  appName: string
}) {
  const qc = useQueryClient()
  const queryKey = ['desktop', serverId, 'apps', appId, 'environment']
  const setting = useQuery({
    queryKey,
    queryFn: () => desktopApi.getAppEnvironment(serverId, appId),
  })
  const [pending, setPending] = useState(false)

  async function change(environment: AppEnvironment) {
    setPending(true)
    try {
      qc.setQueryData(queryKey, await desktopApi.setAppEnvironment(serverId, appId, environment))
      toast.success('Saved')
    } catch (error) {
      toast.error(String(error))
      throw error
    } finally {
      setPending(false)
    }
  }

  return (
    <AppEnvironmentPanel
      appName={appName}
      value={setting.data?.environment}
      pending={pending}
      error={setting.isError ? String(setting.error) : null}
      onRetry={() => void setting.refetch()}
      onChange={change}
    />
  )
}
