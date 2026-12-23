import { restoreBehaviorNote } from '@hoplet/ui/app/database'
import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import { Archive, Download, RotateCcw, Trash2 } from 'lucide-react'
import { useState } from 'react'
import { api, unwrap, type Schemas } from '@/api/client'
import { backupsQuery } from '@/api/queries'
import { EmptyState, ErrorState } from '@/components/app/state'
import { ConfirmDialog } from '@hoplet/ui/confirm-dialog'
import { JobChip, type JobStatus } from '@hoplet/ui/job-chip'
import { Tooltip } from '@hoplet/ui/tooltip'
import { Button, buttonVariants } from '@/components/ui/button'
import { Sheet, SheetContent, SheetDescription, SheetHeader, SheetTitle } from '@/components/ui/sheet'
import { Skeleton } from '@/components/ui/skeleton'
import { bytes, fullDate, timeAgo } from '@/lib/format'
import { BACKUP_STATUS } from '@/lib/status'

type Database = Schemas['Database']
type Backup = Schemas['Backup']
type Pending = { kind: 'restore' | 'delete'; backup: Backup }

const JOB_STATUS: Record<Backup['status'], JobStatus> = { running: 'running', ok: 'success', failed: 'error' }

/** Side panel listing a database's backups, with take / download / restore / delete. */
export function BackupsSheet({
  database,
  canBackup,
  canManage,
  onClose,
}: {
  database: Database | null
  /** Developer and up may take backups. */
  canBackup: boolean
  /** Admins may download, restore and delete them. */
  canManage: boolean
  onClose: () => void
}) {
  return (
    <Sheet open={database !== null} onOpenChange={(open) => (open ? undefined : onClose())}>
      <SheetContent className="gap-0 data-[side=right]:w-full data-[side=right]:sm:max-w-md">
        {database ? <Body database={database} canBackup={canBackup} canManage={canManage} /> : null}
      </SheetContent>
    </Sheet>
  )
}

function Body({ database, canBackup, canManage }: { database: Database; canBackup: boolean; canManage: boolean }) {
  const queryClient = useQueryClient()
  const backups = useQuery(backupsQuery(database.id))
  const [pending, setPending] = useState<Pending | null>(null)
  const refresh = () => queryClient.invalidateQueries({ queryKey: backupsQuery(database.id).queryKey })

  const take = useMutation({
    mutationFn: () =>
      unwrap(api.POST('/api/v1/databases/{id}/backups', { params: { path: { id: database.id } } })),
    meta: { success: 'Backup started' },
    onSettled: refresh,
  })
  const running = backups.data?.some((b) => b.status === 'running') ?? false
  const stopped = database.status !== 'running'

  return (
    <>
      <SheetHeader className="border-b border-border/80 pr-12">
        <SheetTitle>Backups of {database.name}</SheetTitle>
        <SheetDescription>
          Stored on this server. Download copies to keep them off-host.
          {database.engine === 'redis' ? ' Redis backups are download-only.' : null}
        </SheetDescription>
        {canBackup ? (
          <div className="flex items-center gap-3 pt-2">
            <Button
              loading={running || take.isPending}
              disabled={stopped || running || take.isPending}
              onClick={() => take.mutate()}
            >
              <Archive data-icon="inline-start" />
              {running ? 'Backing up' : 'Back up now'}
            </Button>
            {stopped ? <span className="text-caption text-muted-foreground">Start the database first.</span> : null}
          </div>
        ) : null}
      </SheetHeader>

      <div className="min-h-0 flex-1 overflow-y-auto">
        {backups.isPending ? (
          <div className="flex flex-col gap-3 p-4">
            {[0, 1, 2].map((i) => (
              <Skeleton key={i} className="h-12" />
            ))}
          </div>
        ) : backups.isError ? (
          <div className="p-4">
            <ErrorState error={backups.error} onRetry={() => void backups.refetch()} />
          </div>
        ) : backups.data.length === 0 ? (
          <div className="p-4">
            <EmptyState icon={Archive} title="No backups yet">
              {canBackup ? 'Take a snapshot before risky changes.' : 'An admin or developer can take a backup.'}
            </EmptyState>
          </div>
        ) : (
          <ul className="divide-y divide-border/80">
            {backups.data.map((b) => (
              <BackupRow key={b.id} backup={b} canManage={canManage} onAsk={setPending} />
            ))}
          </ul>
        )}
      </div>

      <BackupConfirm database={database} pending={pending} onClose={() => setPending(null)} onDone={refresh} />
    </>
  )
}

function BackupRow({
  backup: b,
  canManage,
  onAsk,
}: {
  backup: Backup
  canManage: boolean
  onAsk: (p: Pending) => void
}) {
  const look = BACKUP_STATUS[b.status]
  const when = fullDate(b.created_at)
  return (
    <li className="flex items-center gap-3 px-4 py-3">
      <div className="min-w-0 flex-1">
        <div className="flex items-center gap-2">
          <span className="truncate font-medium" title={when}>
            {timeAgo(b.created_at)}
          </span>
          {b.size_bytes != null ? (
            <span className="text-caption text-muted-foreground tabular-nums">{bytes(b.size_bytes)}</span>
          ) : null}
        </div>
        <JobChip
          status={JOB_STATUS[b.status]}
          label={look.label}
          startedAt={b.created_at}
          finishedAt={b.finished_at}
          size="compact"
          className="mt-0.5"
        />
        {b.status === 'failed' && b.error ? (
          <p className="mt-0.5 line-clamp-2 text-caption text-destructive" title={b.error}>
            {b.error}
          </p>
        ) : null}
      </div>
      {canManage ? (
        <div className="flex shrink-0 items-center gap-0.5">
          {b.status === 'ok' ? (
            <>
              <Tooltip content="Download">
                <a
                  href={`/api/v1/backups/${b.id}/download`}
                  download
                  aria-label={`Download backup from ${when}`}
                  className={buttonVariants({ variant: 'ghost', size: 'icon-sm' })}
                >
                  <Download />
                </a>
              </Tooltip>
              {b.restorable ? (
                <Tooltip content="Restore">
                  <Button
                    variant="ghost"
                    size="icon-sm"
                    aria-label={`Restore backup from ${when}`}
                    onClick={() => onAsk({ kind: 'restore', backup: b })}
                  >
                    <RotateCcw />
                  </Button>
                </Tooltip>
              ) : null}
            </>
          ) : null}
          {b.status !== 'running' ? (
            <span className={b.status === 'ok' ? 'ml-1 border-l border-border/80 pl-1' : undefined}>
              <Tooltip content="Delete">
                <Button
                  variant="ghost"
                  size="icon-sm"
                  aria-label={`Delete backup from ${when}`}
                  className="hover:text-fail"
                  onClick={() => onAsk({ kind: 'delete', backup: b })}
                >
                  <Trash2 />
                </Button>
              </Tooltip>
            </span>
          ) : null}
        </div>
      ) : null}
    </li>
  )
}

function BackupConfirm({
  database,
  pending,
  onClose,
  onDone,
}: {
  database: Database
  pending: Pending | null
  onClose: () => void
  onDone: () => Promise<void>
}) {
  const restore = useMutation({
    mutationFn: (id: string) => unwrap(api.POST('/api/v1/backups/{id}/restore', { params: { path: { id } } })),
    meta: { success: `${database.name} restored`, quietError: true },
  })
  const remove = useMutation({
    mutationFn: (id: string) => unwrap(api.DELETE('/api/v1/backups/{id}', { params: { path: { id } } })),
    meta: { success: 'Backup deleted', quietError: true },
    onSuccess: onDone,
  })
  const isRestore = pending?.kind === 'restore'
  const when = pending ? timeAgo(pending.backup.created_at) : ''

  return (
    <ConfirmDialog
      open={pending !== null}
      onOpenChange={(open) => (open ? undefined : onClose())}
      icon={isRestore ? RotateCcw : Trash2}
      title={isRestore ? `Restore ${database.name}?` : 'Delete this backup?'}
      description={
        isRestore
          ? `Restores the backup from ${when} into ${database.name}. ${restoreBehaviorNote(database.engine)}`
          : `The backup from ${when} will be permanently deleted from the server.`
      }
      confirmLabel={isRestore ? 'Restore' : 'Delete backup'}
      onConfirm={async () => {
        if (!pending) return
        await (pending.kind === 'restore' ? restore : remove).mutateAsync(pending.backup.id)
      }}
    />
  )
}
