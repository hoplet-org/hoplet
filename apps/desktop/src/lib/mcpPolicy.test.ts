import assert from 'node:assert/strict'
import { test } from 'node:test'
import {
  defaultPolicy,
  isPresetGrantable,
  normalizePolicy,
  policyError,
  roleForPolicy,
  toggleCapability,
} from '../../../../packages/ui/src/lib/mcp-policy.ts'

test('presets stay within their role', () => {
  assert.equal(roleForPolicy(defaultPolicy('observer'), 'admin'), 'viewer')
  assert.equal(roleForPolicy(defaultPolicy('preview_sandbox'), 'admin'), 'developer')
  assert.equal(roleForPolicy(defaultPolicy('project_developer'), 'admin'), 'developer')
  assert.equal(isPresetGrantable('preview_sandbox', 'viewer'), false)
})

test('project developer needs chosen projects', () => {
  const policy = defaultPolicy('project_developer')
  assert.deepEqual(policy.project_ids, [])
  assert.equal(policyError(policy, 'admin'), 'Choose at least one project.')
  assert.equal(policyError({ ...policy, project_ids: ['p1'] }, 'developer'), null)
})

test('permissions carry what they depend on', () => {
  const added = toggleCapability(defaultPolicy('observer'), 'env:write', true)
  assert.equal(added.preset, 'custom')
  assert.ok(added.capabilities.includes('env:read_keys'))
  const removed = toggleCapability(added, 'env:read_keys', false)
  assert.ok(!removed.capabilities.includes('env:write'))
})

test('omitted grants stay empty', () => {
  const policy = normalizePolicy({ preset: 'custom' })
  assert.deepEqual(policy.capabilities, [])
  assert.deepEqual(policy.environments, [])
  assert.equal(policy.approvals.destructive, 'block')
})

test('asking for approval does not elevate a custom database grant to admin', () => {
  const policy = defaultPolicy('project_developer')
  policy.preset = 'custom'
  assert.equal(roleForPolicy(policy, 'admin'), 'developer')
  policy.approvals = { ...policy.approvals, destructive: 'allow' }
  assert.equal(roleForPolicy(policy, 'admin'), 'admin')
})
