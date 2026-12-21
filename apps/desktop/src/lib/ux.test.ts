import assert from 'node:assert/strict'
import test from 'node:test'
import {
  formatDeploymentTrigger,
  formatSessionAgent,
  parseReminderDays,
  roleSettingsTabsSummary,
  summarizeIncidents,
} from './ux.ts'

test('formatSessionAgent detects iPhone and iPad before macOS', () => {
  const iphoneUa =
    'Mozilla/5.0 (iPhone; CPU iPhone OS 17_5 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/17.5 Mobile/15E148 Safari/604.1'
  const ipadUa =
    'Mozilla/5.0 (iPad; CPU OS 17_5 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) CriOS/125.0.0.0 Mobile/15E148 Safari/604.1'
  const macUa =
    'Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/125.0.0.0 Safari/537.36'
  const androidUa =
    'Mozilla/5.0 (Linux; Android 14; Pixel 8) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/125.0.0.0 Mobile Safari/537.36'
  const winUa =
    'Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Edg/125.0.0.0'

  assert.equal(formatSessionAgent(iphoneUa), 'Safari on iOS')
  assert.equal(formatSessionAgent(ipadUa), 'Chrome on iOS')
  assert.equal(formatSessionAgent(macUa), 'Chrome on macOS')
  assert.equal(formatSessionAgent(androidUa), 'Chrome on Android')
  assert.equal(formatSessionAgent(winUa), 'Edge on Windows')
  assert.equal(formatSessionAgent(null), 'Browser session')
})

test('formatDeploymentTrigger formats triggers into readable labels', () => {
  assert.equal(formatDeploymentTrigger('manual'), 'Manual')
  assert.equal(formatDeploymentTrigger('push'), 'Git push')
  assert.equal(formatDeploymentTrigger('git_push'), 'Git push')
  assert.equal(formatDeploymentTrigger('webhook'), 'Webhook')
  assert.equal(formatDeploymentTrigger('rollback'), 'Rollback')
  assert.equal(formatDeploymentTrigger('local'), 'Local deploy')
  assert.equal(formatDeploymentTrigger('snapshot_restore'), 'Snapshot restore')
  assert.equal(formatDeploymentTrigger('custom_hook'), 'Custom hook')
  assert.equal(formatDeploymentTrigger(null), 'Deployment')
})

test('summarizeIncidents tracks failed, deploying, stopped, and sleeping independently', () => {
  const summary = summarizeIncidents(
    [
      { id: 'a1', name: 'api', project_name: 'Core', status: 'failed', sleeping: false, last_crash: null },
      { id: 'a2', name: 'web', project_name: 'Core', status: 'deploying', sleeping: false, last_crash: null },
      { id: 'a3', name: 'docs', project_name: 'Core', status: 'stopped', sleeping: true, last_crash: null },
      { id: 'a4', name: 'worker', project_name: 'Core', status: 'running', sleeping: false, last_crash: null },
    ],
    [
      { id: 'd1', name: 'pg', project_name: 'Core', status: 'stopped', error: null },
      { id: 'd2', name: 'redis', project_name: 'Core', status: 'failed', error: 'oom' },
    ],
  )
  assert.deepEqual(summary.counts, {
    failed: 2,
    deploying: 1,
    stopped: 1,
    sleeping: 1,
    running: 1,
  })
  assert.equal(summary.hasIncidents, true)
  assert.equal(summary.failedApps.length, 1)
  assert.equal(summary.deployingApps.length, 1)
  assert.equal(summary.failedDatabases.length, 1)
})

test('parseReminderDays validates multi-digit whole days between 1 and 365', () => {
  assert.deepEqual(parseReminderDays('14'), { valid: true, days: 14 })
  assert.deepEqual(parseReminderDays('365'), { valid: true, days: 365 })
  assert.equal(parseReminderDays('0').valid, false)
  assert.equal(parseReminderDays('366').valid, false)
  assert.equal(parseReminderDays('7.5').valid, false)
  assert.equal(parseReminderDays('').valid, false)
})

test('roleSettingsTabsSummary hides admin-only tabs from viewers and developers', () => {
  assert.equal(roleSettingsTabsSummary('viewer'), 'General, GitHub, Devices, Backup')
  assert.equal(roleSettingsTabsSummary('developer'), 'General, GitHub, Devices, Backup')
  assert.equal(
    roleSettingsTabsSummary('admin'),
    'General, GitHub, Team, Devices, Alerts, Backup, Audit',
  )
  assert.equal(
    roleSettingsTabsSummary('owner'),
    'General, GitHub, Team, Devices, Alerts, Backup, Audit',
  )
})
