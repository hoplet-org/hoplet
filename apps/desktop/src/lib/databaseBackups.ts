import { restoreBehaviorNote } from '@hoplet/ui/app/database'
import type { JobStatus } from '@hoplet/ui/job-chip'
import type { Backup, Database, DatabaseEngine } from './types'

export interface BackupRowActions {
  canDownload: boolean
  canRestore: boolean
  canDelete: boolean
}

export type DatabaseActionState = 'stop' | 'starting' | 'start'

export interface DatabaseTransitionEvent {
  id: string
  name: string
  kind: 'ready' | 'failed'
  error?: string | null
}

export function isBackupInProgress(status: string): boolean {
  const s = status.toLowerCase()
  return s === 'running' || s === 'pending' || s === 'queued' || s === 'in_progress'
}

export function backupJobStatus(status: string): JobStatus {
  switch (status.toLowerCase()) {
    case 'ok':
      return 'success'
    case 'running':
    case 'in_progress':
      return 'running'
    case 'pending':
    case 'queued':
      return 'queued'
    case 'cancelled':
      return 'cancelled'
    default:
      return 'error'
  }
}

/**
 * Action matrix for a backup row.
 * Any completed (`ok`) backup can be downloaded (including Redis RDB dumps),
 * while in-place Restore is gated separately on `restorable`.
 */
export function backupRowActions(
  backup: Pick<Backup, 'status' | 'restorable'>,
): BackupRowActions {
  const status = backup.status.toLowerCase()
  const isOk = status === 'ok'
  return {
    canDownload: isOk,
    canRestore: isOk && Boolean(backup.restorable),
    canDelete: !isBackupInProgress(status),
  }
}

export function backupDownloadExtension(engine: DatabaseEngine): string {
  switch (engine) {
    case 'postgres':
      return 'dump'
    case 'mysql':
    case 'mariadb':
      return 'sql'
    case 'mongodb':
      return 'archive'
    case 'redis':
      return 'rdb'
    default:
      return 'bin'
  }
}

export function restoreConfirmDescription(
  dbName: string,
  engine: DatabaseEngine,
  whenLabel: string,
): string {
  return `Restores the backup from ${whenLabel} into ${dbName}. ${restoreBehaviorNote(engine)}`
}

export function databaseActionState(status: string): DatabaseActionState {
  switch (status.toLowerCase()) {
    case 'running':
      return 'stop'
    case 'creating':
      return 'starting'
    default:
      return 'start'
  }
}

export function databaseActionToast(dbName: string, action: 'start' | 'stop'): string {
  return action === 'start' ? `Starting ${dbName}` : `Stopped ${dbName}`
}

export function detectDatabaseTransitions(
  previousStatuses: ReadonlyMap<string, string>,
  current: readonly Pick<Database, 'id' | 'name' | 'status' | 'error'>[],
): DatabaseTransitionEvent[] {
  const events: DatabaseTransitionEvent[] = []
  for (const db of current) {
    const prev = previousStatuses.get(db.id)?.toLowerCase()
    const next = db.status.toLowerCase()
    if (prev === 'creating' && next === 'running') {
      events.push({ id: db.id, name: db.name, kind: 'ready' })
    } else if (prev === 'creating' && next === 'failed') {
      events.push({ id: db.id, name: db.name, kind: 'failed', error: db.error })
    }
  }
  return events
}

export function deleteDatabaseConfirmConfig(db: Pick<Database, 'name'>): {
  title: string
  description: string
  target: string
  requireTypedTarget: true
  confirmLabel: string
  tone: 'danger'
} {
  return {
    title: `Delete "${db.name}"?`,
    description:
      'Permanently stops and deletes this database container, its data volume, all stored records, and all backups on this server. Off-site copies stay in backup storage. This cannot be undone.',
    target: db.name,
    requireTypedTarget: true,
    confirmLabel: 'Delete Database',
    tone: 'danger',
  }
}
