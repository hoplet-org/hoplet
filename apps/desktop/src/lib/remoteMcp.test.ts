import assert from 'node:assert/strict'
import test from 'node:test'
import {
  MCP_CLIENTS,
  MCP_ROLE_LABELS,
  REMOTE_MCP_ISSUES,
  formatMcpClientCommand,
  grantableMcpRoles,
  remoteMcpIssueAction,
  shouldConfirmDisableRemoteMcp,
  tokenKindLabel,
} from './remoteMcp.ts'

test('tokenKindLabel labels oauth, device, and api tokens', () => {
  assert.equal(tokenKindLabel('oauth'), 'Connected app')
  assert.equal(tokenKindLabel('device'), 'Paired device')
  assert.equal(tokenKindLabel('api'), 'API token')
  assert.equal(tokenKindLabel(null), 'API token')
  assert.equal(tokenKindLabel(undefined), 'API token')
})

test('grantableMcpRoles caps at actor role and never grants owner', () => {
  assert.deepEqual(grantableMcpRoles(undefined), [])
  assert.deepEqual(
    grantableMcpRoles('viewer').map((r) => r.value),
    ['viewer'],
  )
  assert.deepEqual(
    grantableMcpRoles('developer').map((r) => r.value),
    ['viewer', 'developer'],
  )
  assert.deepEqual(
    grantableMcpRoles('admin').map((r) => r.value),
    ['viewer', 'developer', 'admin'],
  )
  assert.deepEqual(
    grantableMcpRoles('owner').map((r) => r.value),
    ['viewer', 'developer', 'admin'],
  )
})

test('remoteMcpIssueAction links fixable issues and omits headless', () => {
  assert.equal(remoteMcpIssueAction('no_domain')?.targetId, 'desktop-dashboard-host')
  assert.equal(remoteMcpIssueAction('no_https')?.targetId, 'desktop-dashboard-tls')
  assert.equal(remoteMcpIssueAction('private_certificate')?.targetId, 'desktop-dashboard-tls')
  assert.equal(remoteMcpIssueAction('not_public')?.targetId, 'desktop-dashboard-access')
  assert.equal(remoteMcpIssueAction('headless'), null)
})

test('shouldConfirmDisableRemoteMcp confirms only when turning off with active connections', () => {
  assert.equal(shouldConfirmDisableRemoteMcp(true, 0), false)
  assert.equal(shouldConfirmDisableRemoteMcp(true, 3), false)
  assert.equal(shouldConfirmDisableRemoteMcp(false, 0), false)
  assert.equal(shouldConfirmDisableRemoteMcp(false, 1), true)
})

test('mcp-clients shared data covers all clients, issues, and role descriptions', () => {
  assert.deepEqual(
    MCP_CLIENTS.map((c) => c.id),
    ['chatgpt', 'gemini', 'claude', 'claude-code', 'other'],
  )

  const claudeCode = MCP_CLIENTS.find((c) => c.id === 'claude-code')!
  assert.equal(
    formatMcpClientCommand(claudeCode, 'https://hoplet.example.com/mcp'),
    'claude mcp add --transport http hoplet https://hoplet.example.com/mcp',
  )
  assert.equal(formatMcpClientCommand(MCP_CLIENTS[0], 'https://hoplet.example.com/mcp'), null)

  assert.equal(MCP_ROLE_LABELS.viewer, 'Read only')
  assert.equal(MCP_ROLE_LABELS.developer, 'Can deploy and change apps')
  assert.equal(MCP_ROLE_LABELS.admin, 'Full control, including deleting databases')

  for (const key of [
    'no_domain',
    'no_https',
    'not_public',
    'private_certificate',
    'headless',
  ] as const) {
    assert.ok(REMOTE_MCP_ISSUES[key].problem.length > 0)
    assert.ok(REMOTE_MCP_ISSUES[key].fix.length > 0)
  }
  assert.match(REMOTE_MCP_ISSUES.not_public.problem, /clients on the same network can/i)
  assert.match(REMOTE_MCP_ISSUES.not_public.problem, /cloud apps such as ChatGPT/i)
  assert.match(REMOTE_MCP_ISSUES.private_certificate.problem, /cloud apps such as ChatGPT/i)
})
