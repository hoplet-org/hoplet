import assert from 'node:assert/strict'
import test from 'node:test'
import {
  collectIncidents,
  formatAppsSummary,
  formatDatabasesSummary,
  formatStepSeconds,
  niceCeiling,
  summarizeApps,
  summarizeDatabases,
} from '../src/lib/monitoring.ts'

test('summarizeApps counts running, sleeping, deploying, failed, stopped, idle, and restarted independently', () => {
  const apps = [
    { id: '1', name: 'web', project_name: 'core', status: 'running', sleeping: false },
    { id: '2', name: 'idle-api', project_name: 'core', status: 'running', sleeping: true },
    { id: '3', name: 'worker', project_name: 'core', status: 'deploying' },
    { id: '4', name: 'broken', project_name: 'core', status: 'failed', last_crash: { at: '2026-12-21T10:00:00Z', reason: 'exited with code 1', restarts: 3 } },
    { id: '5', name: 'paused', project_name: 'core', status: 'stopped' },
    { id: '6', name: 'fresh', project_name: 'core', status: 'idle' },
    { id: '7', name: 'flaky', project_name: 'core', status: 'running', sleeping: false, last_crash: { at: '2026-12-21T10:05:00Z', reason: 'OOM killed', restarts: 2 } },
  ]
  const counts = summarizeApps(apps)
  assert.deepEqual(counts, {
    total: 7,
    running: 2,
    sleeping: 1,
    deploying: 1,
    failed: 1,
    stopped: 1,
    idle: 1,
    restarted: 1,
  })
  assert.equal(
    formatAppsSummary(counts),
    '2/7 running · 1 failed · 1 deploying · 1 sleeping · 1 stopped · 1 not deployed',
  )
})

test('summarizeDatabases preserves stopped and failed separately from running', () => {
  const dbs = [
    { id: 'd1', name: 'pg-main', project_name: 'core', status: 'running' },
    { id: 'd2', name: 'redis-old', project_name: 'core', status: 'stopped' },
    { id: 'd3', name: 'mongo-bad', project_name: 'core', status: 'failed', error: 'port in use' },
    { id: 'd4', name: 'mysql-new', project_name: 'core', status: 'creating' },
  ]
  const counts = summarizeDatabases(dbs)
  assert.deepEqual(counts, { total: 4, running: 1, starting: 1, failed: 1, stopped: 1 })
  assert.equal(formatDatabasesSummary(counts), '1/4 databases · 1 failed · 1 starting · 1 stopped')
})

test('collectIncidents prioritizes failed apps and databases ahead of restarted apps', () => {
  const incidents = collectIncidents(
    [
      { id: 'a1', name: 'healthy', project_name: 'p', status: 'running' },
      { id: 'a2', name: 'stopped', project_name: 'p', status: 'stopped' },
      { id: 'a3', name: 'restarted', project_name: 'p', status: 'running', last_crash: { at: '2026-12-21T10:05:00Z', reason: 'OOM', restarts: 2 } },
      { id: 'a4', name: 'down', project_name: 'p', status: 'failed', last_crash: { at: '2026-12-21T10:06:00Z', reason: 'crash loop', restarts: 5 } },
    ],
    [
      { id: 'd1', name: 'db-down', project_name: 'p', status: 'failed', error: 'volume full' },
      { id: 'd2', name: 'db-stopped', project_name: 'p', status: 'stopped' },
    ],
  )
  assert.deepEqual(
    incidents.map((i) => [i.severity, i.kind, i.name, i.reason]),
    [
      ['fail', 'app', 'down', 'crash loop'],
      ['fail', 'database', 'db-down', 'volume full'],
      ['warn', 'app', 'restarted', 'OOM'],
    ],
  )
})

test('niceCeiling chooses clean percent and binary byte scale ceilings', () => {
  assert.equal(niceCeiling(0, 'percent'), 10)
  assert.equal(niceCeiling(0.4, 'percent'), 1)
  assert.equal(niceCeiling(3.2, 'percent'), 5)
  assert.equal(niceCeiling(140, 'percent'), 200)
  assert.equal(niceCeiling(0, 'bytes'), 1024)
  assert.equal(niceCeiling(500, 'bytes'), 1024)
  assert.equal(niceCeiling(1500, 'bytes'), 2048)
  assert.equal(niceCeiling(50 * 1024 * 1024, 'bytes'), 64 * 1024 * 1024)
})

test('formatStepSeconds renders readable bucket cadences', () => {
  assert.equal(formatStepSeconds(30), '30s')
  assert.equal(formatStepSeconds(180), '3m')
  assert.equal(formatStepSeconds(720), '12m')
  assert.equal(formatStepSeconds(3600), '1h')
})
