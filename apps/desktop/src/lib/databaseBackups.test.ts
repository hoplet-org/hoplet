import assert from 'node:assert/strict'
import test from 'node:test'
import { restoreBehaviorNote } from '@hoplet/ui/app/database'
import {
  backupDownloadExtension,
  backupJobStatus,
  backupRowActions,
  databaseActionState,
  databaseActionToast,
  deleteDatabaseConfirmConfig,
  detectDatabaseTransitions,
  restoreConfirmDescription,
} from './databaseBackups.ts'

test('backupRowActions exposes Download for successful Redis backups while gating Restore', () => {
  assert.deepEqual(backupRowActions({ status: 'ok', restorable: false }), {
    canDownload: true,
    canRestore: false,
    canDelete: true,
  })
  assert.deepEqual(backupRowActions({ status: 'ok', restorable: true }), {
    canDownload: true,
    canRestore: true,
    canDelete: true,
  })
  assert.deepEqual(backupRowActions({ status: 'running', restorable: false }), {
    canDownload: false,
    canRestore: false,
    canDelete: false,
  })
  assert.deepEqual(backupRowActions({ status: 'failed', restorable: false }), {
    canDownload: false,
    canRestore: false,
    canDelete: true,
  })
})

test('backupDownloadExtension matches server dump formats', () => {
  assert.equal(backupDownloadExtension('postgres'), 'dump')
  assert.equal(backupDownloadExtension('mysql'), 'sql')
  assert.equal(backupDownloadExtension('mariadb'), 'sql')
  assert.equal(backupDownloadExtension('mongodb'), 'archive')
  assert.equal(backupDownloadExtension('redis'), 'rdb')
})

test('restore wording describes engine behavior and warns later objects remain', () => {
  assert.match(restoreBehaviorNote('postgres'), /pg_restore --clean/)
  assert.match(restoreBehaviorNote('postgres'), /created after this backup can remain/)
  assert.match(restoreBehaviorNote('mysql'), /Replays the dump SQL/)
  assert.match(restoreBehaviorNote('mariadb'), /Replays the dump SQL/)
  assert.match(restoreBehaviorNote('mongodb'), /mongorestore --drop/)
  assert.match(restoreBehaviorNote('mongodb'), /Collections created after this backup can remain/)

  const desc = restoreConfirmDescription('primary', 'postgres', '5m ago')
  assert.match(desc, /Restores the backup from 5m ago into primary/)
  assert.doesNotMatch(desc, /Any data written since this backup was created will be lost/i)
})

test('databaseActionState and toasts distinguish Starting from Ready', () => {
  assert.equal(databaseActionState('creating'), 'starting')
  assert.equal(databaseActionState('running'), 'stop')
  assert.equal(databaseActionState('stopped'), 'start')
  assert.equal(databaseActionState('failed'), 'start')

  assert.equal(databaseActionToast('analytics', 'start'), 'Starting analytics')
  assert.equal(databaseActionToast('analytics', 'stop'), 'Stopped analytics')

  const prev = new Map<string, string>([
    ['db1', 'creating'],
    ['db2', 'creating'],
    ['db3', 'running'],
    ['db4', 'stopped'],
  ])
  const events = detectDatabaseTransitions(prev, [
    { id: 'db1', name: 'pg-main', status: 'running', error: null },
    { id: 'db2', name: 'mongo-a', status: 'failed', error: 'image pull failed' },
    { id: 'db3', name: 'redis-1', status: 'running', error: null },
    { id: 'db4', name: 'mysql-1', status: 'creating', error: null },
  ])
  assert.deepEqual(events, [
    { id: 'db1', name: 'pg-main', kind: 'ready' },
    { id: 'db2', name: 'mongo-a', kind: 'failed', error: 'image pull failed' },
  ])
})

test('deleteDatabaseConfirmConfig warns about backups and requires typing exact name', () => {
  const cfg = deleteDatabaseConfirmConfig({ name: 'orders-db' })
  assert.equal(cfg.target, 'orders-db')
  assert.equal(cfg.requireTypedTarget, true)
  assert.equal(cfg.tone, 'danger')
  assert.match(cfg.description, /all backups on this server/i)
  assert.match(cfg.description, /off-site copies stay/i)
})

test('backupJobStatus maps server statuses onto job states', () => {
  assert.equal(backupJobStatus('ok'), 'success')
  assert.equal(backupJobStatus('running'), 'running')
  assert.equal(backupJobStatus('queued'), 'queued')
  assert.equal(backupJobStatus('failed'), 'error')
})
