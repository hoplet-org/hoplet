import assert from 'node:assert/strict'
import test from 'node:test'
import {
  dismissDomainWarning,
  domainWarningsStorageKey,
  pruneDomainWarnings,
  readDomainWarnings,
  saveDomainWarning,
} from '../src/lib/domain-warnings.ts'
import {
  createEmptyProjectCounts,
  recordProjectService,
  summarizeProjectHealth,
} from '../src/lib/project-health.ts'

function createMemoryStorage() {
  const data = new Map<string, string>()
  return {
    getItem: (k: string) => data.get(k) ?? null,
    setItem: (k: string, v: string) => {
      data.set(k, v)
    },
    removeItem: (k: string) => {
      data.delete(k)
    },
  }
}

test('summarizeProjectHealth distinguishes running, idle, and intentionally stopped services', () => {
  const counts = createEmptyProjectCounts()
  recordProjectService(counts, 'app', 'running', '2026-12-21T10:00:00Z')
  recordProjectService(counts, 'app', 'idle', '2026-12-21T10:01:00Z')
  recordProjectService(counts, 'database', 'stopped', '2026-12-21T10:02:00Z')

  assert.deepEqual(summarizeProjectHealth(counts), [
    { tone: 'warn', label: '1 stopped' },
    { tone: 'idle', label: '1 idle' },
  ])
  assert.equal(counts.lastChange, '2026-12-21T10:02:00Z')
})

test('summarizeProjectHealth never lets failures mask active deployments', () => {
  const counts = createEmptyProjectCounts()
  recordProjectService(counts, 'app', 'failed', '2026-12-21T10:00:00Z')
  recordProjectService(counts, 'app', 'deploying', '2026-12-21T10:01:00Z')
  recordProjectService(counts, 'database', 'creating', '2026-12-21T10:02:00Z')

  assert.deepEqual(summarizeProjectHealth(counts), [
    { tone: 'fail', label: '1 failed' },
    { tone: 'busy', label: '2 deploying' },
  ])
})

test('summarizeProjectHealth reports Healthy only when all services are running, and Empty with zero services', () => {
  assert.deepEqual(summarizeProjectHealth(undefined), [{ tone: 'idle', label: 'Empty' }])
  assert.deepEqual(summarizeProjectHealth(createEmptyProjectCounts()), [{ tone: 'idle', label: 'Empty' }])

  const healthy = createEmptyProjectCounts()
  recordProjectService(healthy, 'app', 'running', '2026-12-21T10:00:00Z')
  recordProjectService(healthy, 'database', 'running', '2026-12-21T10:00:00Z')
  assert.deepEqual(summarizeProjectHealth(healthy), [{ tone: 'ok', label: 'Healthy' }])
})

test('domain warnings persist across reloads, ignore blank messages, prune deleted domains, and dismiss cleanly', () => {
  const storage = createMemoryStorage()
  const appId = 'app-1'

  saveDomainWarning(
    appId,
    { domainId: 'dom-1', host: 'api.example.com', warning: 'Caddy sync delayed', recordedAt: '2026-12-21T12:00:00Z' },
    storage,
  )
  saveDomainWarning(
    appId,
    { domainId: 'dom-2', host: 'old.example.com', warning: 'DNS pending', recordedAt: '2026-12-21T12:01:00Z' },
    storage,
  )
  saveDomainWarning(appId, { domainId: 'dom-3', host: 'blank.example.com', warning: '   ' }, storage)

  const loaded = readDomainWarnings(appId, storage)
  assert.deepEqual(Object.keys(loaded), ['dom-1', 'dom-2'])
  assert.equal(loaded['dom-1'].warning, 'Caddy sync delayed')

  const pruned = pruneDomainWarnings(appId, ['dom-1'], storage)
  assert.deepEqual(Object.keys(pruned), ['dom-1'])

  const dismissed = dismissDomainWarning(appId, 'dom-1', storage)
  assert.deepEqual(dismissed, {})
  assert.equal(storage.getItem(domainWarningsStorageKey(appId)), null)
})

test('domain warnings handle corrupt JSON and throwing storage safely', () => {
  const storage = createMemoryStorage()
  storage.setItem(domainWarningsStorageKey('app-corrupt'), '{not-json')
  assert.deepEqual(readDomainWarnings('app-corrupt', storage), {})

  storage.setItem(
    domainWarningsStorageKey('app-bad-shape'),
    JSON.stringify({ 'dom-1': { domainId: 'wrong-id', host: 'a.test', warning: 'w', recordedAt: 't' } }),
  )
  assert.deepEqual(readDomainWarnings('app-bad-shape', storage), {})

  const broken = {
    getItem() {
      throw new Error('denied')
    },
    setItem() {
      throw new Error('quota')
    },
    removeItem() {
      throw new Error('denied')
    },
  }
  assert.deepEqual(readDomainWarnings('app-1', broken), {})
  assert.doesNotThrow(() =>
    saveDomainWarning('app-1', { domainId: 'd', host: 'h', warning: 'warn' }, broken),
  )
})
