import { BackupStorageSettings, type BackupStorageActions } from '@hoplet/ui/app/backup-storage'
import { Panel } from '@hoplet/ui/app/page'
import { Banner, BannerAction, BannerActions, BannerDescription, BannerTitle } from '@hoplet/ui/banner'
import { useQuery } from '@tanstack/react-query'
import { useMemo } from 'react'
import { SkeletonRows } from '../components/SkeletonRows'
import { formatBytes, relativeTime } from '@/lib/format'
import { desktopApi } from '@/lib/ipc'
import type { Database } from '@/lib/types'

/** The bucket database backups are copied to. Admins only; older servers do not have it. */
export function BackupStoragePanel({
  serverId,
  databases,
  onChanged,
}: {
  serverId: string
  databases: Database[]
  onChanged: () => void
}) {
  const status = useQuery({
    queryKey: ['desktop', serverId, 'backup-storage'],
    queryFn: () => desktopApi.backupStorage(serverId),
    refetchInterval: (q) => (q.state.data?.storage?.pending ? 3_000 : 30_000),
    retry: 1,
  })
  const actions = useMemo<BackupStorageActions>(
    () => ({
      connect: (input) => desktopApi.connectBackupStorage(serverId, input),
      check: () => desktopApi.checkBackupStorage(serverId),
      revealKey: () => desktopApi.revealBackupRecoveryKey(serverId),
      disconnect: () => desktopApi.disconnectBackupStorage(serverId),
      listCopies: () => desktopApi.listOffsiteCopies(serverId),
      deleteCopy: (key) => desktopApi.deleteOffsiteCopy(serverId, key),
      importCopy: (dbId, key) => desktopApi.importBackup(serverId, dbId, key),
    }),
    [serverId],
  )

  if (status.isPending) {
    return (
      <Panel title="Backup storage" flush>
        <SkeletonRows rows={3} />
      </Panel>
    )
  }
  if (status.isError) {
    return (
      <Banner role="alert" status="error" contrast="high" size="compact">
        <BannerTitle>Could not load backup storage</BannerTitle>
        <BannerDescription>{String(status.error)}</BannerDescription>
        <BannerActions>
          <BannerAction onClick={() => void status.refetch()}>Retry</BannerAction>
        </BannerActions>
      </Banner>
    )
  }
  return (
    <BackupStorageSettings
      storage={status.data.storage ?? null}
      databases={databases}
      actions={actions}
      timeAgo={relativeTime}
      formatBytes={formatBytes}
      onChanged={() => {
        void status.refetch()
        onChanged()
      }}
    />
  )
}
