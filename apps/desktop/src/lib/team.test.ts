import assert from 'node:assert/strict'
import test from 'node:test'
import { canAccessAudit, canManageMember, formatAuditSpan, grantableRoles } from './team.ts'

test('canManageMember mirrors server role ladder and self-protection', () => {
  // Nobody manages themselves.
  assert.equal(canManageMember('owner', 'u1', { user_id: 'u1', role: 'owner' }), false)
  assert.equal(canManageMember('admin', 'u2', { user_id: 'u2', role: 'admin' }), false)

  // Viewers and developers cannot manage anyone.
  assert.equal(canManageMember('viewer', 'u3', { user_id: 'u4', role: 'viewer' }), false)
  assert.equal(canManageMember('developer', 'u3', { user_id: 'u4', role: 'viewer' }), false)

  // Admins can manage viewers and developers, never admins or owners.
  assert.equal(canManageMember('admin', 'u2', { user_id: 'u3', role: 'viewer' }), true)
  assert.equal(canManageMember('admin', 'u2', { user_id: 'u4', role: 'developer' }), true)
  assert.equal(canManageMember('admin', 'u2', { user_id: 'u5', role: 'admin' }), false)
  assert.equal(canManageMember('admin', 'u2', { user_id: 'u1', role: 'owner' }), false)

  // Owners can manage everyone else, including other admins and owners.
  assert.equal(canManageMember('owner', 'u1', { user_id: 'u2', role: 'admin' }), true)
  assert.equal(canManageMember('owner', 'u1', { user_id: 'u6', role: 'owner' }), true)
})

test('grantableRoles caps options at the caller role', () => {
  assert.deepEqual(
    grantableRoles('admin').map((r) => r.value),
    ['viewer', 'developer', 'admin'],
  )
  assert.deepEqual(
    grantableRoles('owner').map((r) => r.value),
    ['viewer', 'developer', 'admin', 'owner'],
  )
  assert.deepEqual(grantableRoles(undefined), [])
})

test('canAccessAudit gates to admin and owner only', () => {
  assert.equal(canAccessAudit(undefined), false)
  assert.equal(canAccessAudit('viewer'), false)
  assert.equal(canAccessAudit('developer'), false)
  assert.equal(canAccessAudit('admin'), true)
  assert.equal(canAccessAudit('owner'), true)
})

test('formatAuditSpan formats oldest to newest loaded timestamps', () => {
  assert.equal(formatAuditSpan([], (s) => s), null)
  assert.equal(
    formatAuditSpan([{ created_at: '2026-11-22T12:00:00Z' }], (s) => s.slice(0, 10)),
    '2026-11-22',
  )
  assert.equal(
    formatAuditSpan(
      [
        { created_at: '2026-11-22T12:00:00Z' },
        { created_at: '2026-11-20T08:00:00Z' },
      ],
      (s) => s.slice(0, 10),
    ),
    '2026-11-20 – 2026-11-22',
  )
})
