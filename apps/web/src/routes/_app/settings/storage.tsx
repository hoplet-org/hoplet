import { BackupStorageSettings, type BackupStorageActions } from '@hoplet/ui/app/backup-storage'
import { Page, Panel } from '@hoplet/ui/app/page'
import { useQuery, useQueryClient } from '@tanstack/react-query'
import { Link, createFileRoute } from '@tanstack/react-router'
import { ShieldAlert } from 'lucide-react'
import { api, unwrap } from '@/api/client'
import { backupStorageQuery, databasesQuery, meQuery } from '@/api/queries'
import { EmptyState, ErrorState } from '@/components/app/state'
import { buttonVariants } from '@/components/ui/button'
import { Skeleton } from '@/components/ui/skeleton'
import { bytes, timeAgo } from '@/lib/format'
import { hasRole } from '@/lib/nav'

export const Route = createFileRoute('/_app/settings/storage')({
  staticData: { crumb: 'Backup storage' },
  loader: ({ context }) => {
    const me = context.queryClient.getQueryData(meQuery.queryKey)
    if (!me || !hasRole(me.role, 'admin')) return
    void context.queryClient.prefetchQuery(backupStorageQuery)
  },
  component: StoragePage,
})

const actions: BackupStorageActions = {
  connect: (body) => unwrap(api.PUT('/api/v1/backup-storage', { body })),
  check: () => unwrap(api.POST('/api/v1/backup-storage/check')),
  revealKey: async () => (await unwrap(api.POST('/api/v1/backup-storage/recovery-key'))).recovery_key,
  disconnect: () => unwrap(api.DELETE('/api/v1/backup-storage')),
  listCopies: () => unwrap(api.GET('/api/v1/backup-storage/copies')),
  deleteCopy: (key) => unwrap(api.DELETE('/api/v1/backup-storage/copies', { params: { query: { key } } })),
  importCopy: (id, key) =>
    unwrap(api.POST('/api/v1/databases/{id}/backups/import', { params: { path: { id } }, body: { key } })),
}

function StoragePage() {
  const queryClient = useQueryClient()
  const me = useQuery(meQuery).data
  const isAdmin = me ? hasRole(me.role, 'admin') : false
  const status = useQuery({ ...backupStorageQuery, enabled: isAdmin })
  const databases = useQuery({ ...databasesQuery, enabled: isAdmin }).data

  if (!isAdmin) {
    return (
      <Page title="Backup storage">
        <EmptyState
          icon={ShieldAlert}
          title="Admin access required"
          action={
            <Link to="/" className={buttonVariants({ variant: 'outline', size: 'sm' })}>
              Go to overview
            </Link>
          }
        >
          Ask an admin or owner to manage backup storage.
        </EmptyState>
      </Page>
    )
  }

  return (
    <Page title="Backup storage" className="max-w-3xl">
      {status.isPending ? (
        <Panel>
          <div className="space-y-2">
            {Array.from({ length: 4 }, (_, i) => (
              <Skeleton key={i} className="h-8" />
            ))}
          </div>
        </Panel>
      ) : status.isError ? (
        <ErrorState error={status.error} onRetry={() => void status.refetch()} />
      ) : (
        <BackupStorageSettings
          storage={status.data.storage ?? null}
          databases={databases ?? []}
          actions={actions}
          timeAgo={timeAgo}
          formatBytes={bytes}
          onChanged={() => {
            void queryClient.invalidateQueries({ queryKey: backupStorageQuery.queryKey })
            void queryClient.invalidateQueries({ queryKey: databasesQuery.queryKey })
          }}
        />
      )}
    </Page>
  )
}
