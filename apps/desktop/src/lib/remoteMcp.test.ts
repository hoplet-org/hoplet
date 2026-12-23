import assert from 'node:assert/strict'
import test from 'node:test'
import {
  LOCAL_MCP_TARGET,
  MCP_CLIENTS,
  MCP_ROLE_LABELS,
  REMOTE_MCP_ISSUES,
  formatMcpClientCommand,
  grantableMcpRoles,
  isHttpMcpInstallUrl,
  isMcpClientBlockedByIssue,
  mcpInstallLinks,
  normalizeMcpUrl,
  remoteMcpIssueAction,
  shouldConfirmDisableRemoteMcp,
  tokenKindLabel,
  type RemoteMcpIssue,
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
    [
      'cursor',
      'vscode',
      'lmstudio',
      'claude',
      'chatgpt',
      'gemini',
      'claude-code',
      'codex',
      'gemini-cli',
      'other',
    ],
  )

  const url = 'https://hoplet.example.com/mcp'
  const claudeCode = MCP_CLIENTS.find((c) => c.id === 'claude-code')!
  assert.equal(
    formatMcpClientCommand(claudeCode, url),
    `claude mcp add --transport http hoplet ${url}`,
  )
  const codex = MCP_CLIENTS.find((c) => c.id === 'codex')!
  assert.equal(formatMcpClientCommand(codex, url), `codex mcp add hoplet --url ${url}`)
  const geminiCli = MCP_CLIENTS.find((c) => c.id === 'gemini-cli')!
  assert.equal(
    formatMcpClientCommand(geminiCli, url),
    `gemini mcp add --transport http hoplet ${url}`,
  )
  assert.equal(formatMcpClientCommand(MCP_CLIENTS[0], url), null)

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

function decodeBase64Config(encoded: string): unknown {
  const bytes = Uint8Array.from(atob(encoded), (ch) => ch.charCodeAt(0))
  return JSON.parse(new TextDecoder().decode(bytes))
}

test('normalizeMcpUrl handles bare hosts, ports, stripped paths, and rejects unsafe input', () => {
  assert.equal(normalizeMcpUrl('hoplet.example.com'), 'https://hoplet.example.com/mcp')
  assert.equal(normalizeMcpUrl('hoplet.example.com:8080'), 'https://hoplet.example.com:8080/mcp')
  assert.equal(normalizeMcpUrl('http://10.0.0.5:3000/custom/path'), 'http://10.0.0.5:3000/mcp')
  assert.equal(normalizeMcpUrl('https://user:pass@hoplet.example.com'), null)
  assert.equal(normalizeMcpUrl('javascript:alert(1)'), null)
  assert.equal(normalizeMcpUrl(''), null)
})

test('mcpInstallLinks encodes remote and local client links accurately without tokens', () => {
  const url = 'https://hoplet.example.com/mcp'
  const remote = mcpInstallLinks({ kind: 'remote', url })
  const byId = new Map(remote.map((l) => [l.id, l.href]))

  const cursor = new URL(byId.get('cursor')!)
  assert.equal(cursor.protocol, 'cursor:')
  assert.deepEqual(decodeBase64Config(cursor.searchParams.get('config')!), { url })

  const vscodeHref = byId.get('vscode')!
  assert.ok(vscodeHref.startsWith('vscode:mcp/install?'))
  assert.deepEqual(
    JSON.parse(decodeURIComponent(vscodeHref.slice('vscode:mcp/install?'.length))),
    { name: 'hoplet', type: 'http', url },
  )

  const insidersHref = byId.get('vscode-insiders')!
  assert.ok(insidersHref.startsWith('vscode-insiders:mcp/install?'))

  const lmstudio = new URL(byId.get('lmstudio')!)
  assert.equal(lmstudio.protocol, 'lmstudio:')
  assert.deepEqual(decodeBase64Config(lmstudio.searchParams.get('config')!), { url })

  const claude = new URL(byId.get('claude')!)
  assert.equal(claude.origin, 'https://claude.ai')
  assert.equal(claude.searchParams.get('connectorUrl'), url)

  for (const link of remote) {
    assert.equal(isHttpMcpInstallUrl(link.href), link.id === 'claude')
    assert.doesNotMatch(link.href, /bearer|authorization|token|password|secret/i)
  }

  const local = mcpInstallLinks(LOCAL_MCP_TARGET)
  assert.equal(local.some((l) => l.id === 'claude'), false)
})

test('isMcpClientBlockedByIssue blocks cloud clients per issue and allows local clients', () => {
  const issues = Object.keys(REMOTE_MCP_ISSUES) as RemoteMcpIssue[]
  const claude = MCP_CLIENTS.find((c) => c.id === 'claude')!
  const chatgpt = MCP_CLIENTS.find((c) => c.id === 'chatgpt')!
  const cursor = MCP_CLIENTS.find((c) => c.id === 'cursor')!
  const vscode = MCP_CLIENTS.find((c) => c.id === 'vscode')!
  const lmstudio = MCP_CLIENTS.find((c) => c.id === 'lmstudio')!
  const claudeCode = MCP_CLIENTS.find((c) => c.id === 'claude-code')!

  for (const issue of issues) {
    assert.equal(isMcpClientBlockedByIssue(claude, issue), true)
    assert.equal(isMcpClientBlockedByIssue(chatgpt, issue), true)
    assert.equal(isMcpClientBlockedByIssue(cursor, issue), false)
    assert.equal(isMcpClientBlockedByIssue(vscode, issue), false)
    assert.equal(isMcpClientBlockedByIssue(lmstudio, issue), false)
    assert.equal(isMcpClientBlockedByIssue(claudeCode, issue), false)
  }
})
