import assert from 'node:assert/strict'
import test from 'node:test'
import { referencedDatabases } from './topology.ts'

test('topology only links referenced databases and deduplicates repeated references', () => {
  const env = { URL: '${databases.db.url}', COPY: '${databases.db.url}', OTHER: 'cache' }
  const build_env = { SOURCE: 'prefix-${databases.analytics-db.url}' }
  const names = ['db', 'analytics-db', 'cache']
  assert.deepEqual(referencedDatabases({ env, build_env }, names), ['db', 'analytics-db'])
  assert.deepEqual(referencedDatabases({}, names), [])
  assert.deepEqual(referencedDatabases({ env }, ['cache']), [])
})
