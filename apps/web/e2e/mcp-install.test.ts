import assert from 'node:assert/strict'
import test from 'node:test'
import {
  MCP_CLIENTS,
  REMOTE_MCP_ISSUES,
  formatMcpClientCommand,
  isHttpMcpInstallUrl,
  isMcpClientBlockedByIssue,
  type RemoteMcpIssue,
} from '../../../packages/ui/src/lib/mcp-clients.ts'
import {
  LOCAL_MCP_TARGET,
  mcpInstallLinks,
  normalizeMcpUrl,
} from '../../../packages/ui/src/lib/mcp-install.ts'

function decodeBase64Json(encoded: string): unknown {
  const bytes = Uint8Array.from(atob(encoded), (ch) => ch.charCodeAt(0))
  return JSON.parse(new TextDecoder().decode(bytes))
}

test('normalizeMcpUrl normalizes valid hosts and rejects invalid or credentialed URLs', () => {
  assert.equal(normalizeMcpUrl('hoplet.example.com'), 'https://hoplet.example.com/mcp')
  assert.equal(normalizeMcpUrl('  hoplet.example.com  '), 'https://hoplet.example.com/mcp')
  assert.equal(normalizeMcpUrl('hoplet.example.com:8443'), 'https://hoplet.example.com:8443/mcp')
  assert.equal(normalizeMcpUrl('http://192.168.1.10:3000'), 'http://192.168.1.10:3000/mcp')
  assert.equal(
    normalizeMcpUrl('https://hoplet.example.com/some/nested/path?foo=bar#baz'),
    'https://hoplet.example.com/mcp',
  )
  assert.equal(normalizeMcpUrl('https://hoplet.example.com/mcp'), 'https://hoplet.example.com/mcp')
  assert.equal(normalizeMcpUrl(''), null)
  assert.equal(normalizeMcpUrl('   '), null)
  assert.equal(normalizeMcpUrl('https://user:pass@hoplet.example.com'), null)
  assert.equal(normalizeMcpUrl('https://token@hoplet.example.com/mcp'), null)
  assert.equal(normalizeMcpUrl('javascript:alert(1)'), null)
  assert.equal(normalizeMcpUrl('data:text/html,<script>alert(1)</script>'), null)
  assert.equal(normalizeMcpUrl('file:///etc/passwd'), null)
  assert.equal(normalizeMcpUrl('not a url'), null)
})

test('mcpInstallLinks remote links decode to exact config with no credentials', () => {
  const url = 'https://hoplet.example.com/mcp'
  const links = mcpInstallLinks({ kind: 'remote', url })
  const byId = new Map(links.map((l) => [l.id, l.href]))

  assert.deepEqual(
    links.map((l) => l.id),
    ['cursor', 'vscode', 'vscode-insiders', 'lmstudio', 'claude'],
  )

  const cursor = new URL(byId.get('cursor')!)
  assert.equal(cursor.protocol, 'cursor:')
  assert.equal(cursor.host, 'anysphere.cursor-deeplink')
  assert.equal(cursor.pathname, '/mcp/install')
  assert.equal(cursor.searchParams.get('name'), 'hoplet')
  assert.deepEqual(decodeBase64Json(cursor.searchParams.get('config')!), { url })

  for (const id of ['vscode', 'vscode-insiders'] as const) {
    const href = byId.get(id)!
    const prefix = `${id}:mcp/install?`
    assert.ok(href.startsWith(prefix))
    assert.deepEqual(JSON.parse(decodeURIComponent(href.slice(prefix.length))), {
      name: 'hoplet',
      type: 'http',
      url,
    })
  }

  const lmstudio = new URL(byId.get('lmstudio')!)
  assert.equal(lmstudio.protocol, 'lmstudio:')
  assert.equal(lmstudio.host, 'add_mcp')
  assert.equal(lmstudio.searchParams.get('name'), 'hoplet')
  assert.deepEqual(decodeBase64Json(lmstudio.searchParams.get('config')!), { url })

  const claude = new URL(byId.get('claude')!)
  assert.equal(claude.origin, 'https://claude.ai')
  assert.equal(claude.pathname, '/customize/connectors')
  assert.equal(claude.searchParams.get('modal'), 'add-custom-connector')
  assert.equal(claude.searchParams.get('connectorName'), 'Hoplet')
  assert.equal(claude.searchParams.get('connectorUrl'), url)

  for (const link of links) {
    assert.doesNotMatch(link.href, /bearer|authorization|token|password|secret/i)
  }
})

test('mcpInstallLinks local links omit Claude and decode to stdio config', () => {
  const links = mcpInstallLinks(LOCAL_MCP_TARGET)
  const byId = new Map(links.map((l) => [l.id, l.href]))

  assert.deepEqual(
    links.map((l) => l.id),
    ['cursor', 'vscode', 'vscode-insiders', 'lmstudio'],
  )

  const cursor = new URL(byId.get('cursor')!)
  assert.deepEqual(decodeBase64Json(cursor.searchParams.get('config')!), {
    command: 'hoplet',
    args: ['mcp'],
  })

  const vscodePrefix = 'vscode:mcp/install?'
  assert.deepEqual(
    JSON.parse(decodeURIComponent(byId.get('vscode')!.slice(vscodePrefix.length))),
    {
      name: 'hoplet',
      type: 'stdio',
      command: 'hoplet',
      args: ['mcp'],
    },
  )
})

test('cloud clients are blocked by every remote MCP issue while local clients stay available', () => {
  const issues = Object.keys(REMOTE_MCP_ISSUES) as RemoteMcpIssue[]
  const cloudIds = new Set(['claude', 'chatgpt', 'gemini'])

  for (const client of MCP_CLIENTS) {
    assert.equal(isMcpClientBlockedByIssue(client, null), false)
    assert.equal(isMcpClientBlockedByIssue(client, undefined), false)
    for (const issue of issues) {
      assert.equal(
        isMcpClientBlockedByIssue(client, issue),
        cloudIds.has(client.id),
        `${client.id} vs ${issue}`,
      )
    }
  }
})

test('MCP_CLIENTS wires install links, CLI commands, and http detection', () => {
  const url = 'https://hoplet.example.com/mcp'
  const byId = new Map(MCP_CLIENTS.map((c) => [c.id, c]))

  assert.equal(byId.get('cursor')?.installClientId, 'cursor')
  assert.equal(byId.get('vscode')?.installClientId, 'vscode')
  assert.deepEqual(byId.get('vscode')?.extraInstallClientIds, ['vscode-insiders'])
  assert.equal(byId.get('lmstudio')?.installClientId, 'lmstudio')
  assert.equal(byId.get('claude')?.installClientId, 'claude')

  assert.equal(
    formatMcpClientCommand(byId.get('claude-code')!, url),
    `claude mcp add --transport http hoplet ${url}`,
  )
  assert.equal(
    formatMcpClientCommand(byId.get('codex')!, url),
    `codex mcp add hoplet --url ${url}`,
  )
  assert.equal(
    formatMcpClientCommand(byId.get('gemini-cli')!, url),
    `gemini mcp add --transport http hoplet ${url}`,
  )

  for (const link of mcpInstallLinks({ kind: 'remote', url })) {
    assert.equal(isHttpMcpInstallUrl(link.href), link.id === 'claude')
  }
})
