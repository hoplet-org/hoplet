export type RemoteMcpIssue =
  | 'no_domain'
  | 'no_https'
  | 'not_public'
  | 'private_certificate'
  | 'headless'

export type McpConnectionRole = 'viewer' | 'developer' | 'admin'

export type McpClientId =
  | 'chatgpt'
  | 'gemini'
  | 'claude'
  | 'claude-code'
  | 'other'

export interface McpClientGuide {
  id: McpClientId
  label: string
  steps: readonly string[]
  /** Template command containing `<url>` when setup uses a CLI command. */
  commandTemplate?: string
  note?: string
}

export interface RemoteMcpIssueCopy {
  problem: string
  fix: string
}

export interface McpRoleOption {
  value: McpConnectionRole
  label: string
  description: string
}

export const MCP_CLIENTS: readonly McpClientGuide[] = [
  {
    id: 'chatgpt',
    label: 'ChatGPT',
    steps: [
      'Turn on Developer mode in Settings → Security and login.',
      'In Settings → Plugins, add an app, paste the URL, and choose OAuth.',
    ],
  },
  {
    id: 'gemini',
    label: 'Gemini',
    steps: [
      'Open gemini.google.com on a computer.',
      'Go to Settings → Connected Apps → Custom apps → Add a custom app and paste the URL.',
    ],
    note: 'Personal Google accounts in the US, 18+, with History turned on.',
  },
  {
    id: 'claude',
    label: 'Claude',
    steps: [
      'Go to Settings → Connectors → Add custom connector and paste the URL.',
    ],
  },
  {
    id: 'claude-code',
    label: 'Claude Code',
    commandTemplate: 'claude mcp add --transport http hoplet <url>',
    steps: [
      'Run the command below.',
      'Run /mcp to sign in.',
    ],
  },
  {
    id: 'other',
    label: 'Other clients',
    steps: [
      'Connect any MCP client with Streamable HTTP.',
      'Sign in with OAuth, or send Authorization: Bearer <API token>.',
    ],
  },
]

export function formatMcpClientCommand(client: McpClientGuide, url: string): string | null {
  if (!client.commandTemplate) return null
  return client.commandTemplate.replace('<url>', url)
}

export const REMOTE_MCP_ISSUES: Record<RemoteMcpIssue, RemoteMcpIssueCopy> = {
  no_domain: {
    problem: 'No dashboard domain is set, so cloud apps such as ChatGPT cannot connect.',
    fix: 'Set a dashboard domain.',
  },
  no_https: {
    problem: 'The dashboard domain uses plain HTTP, so cloud apps such as ChatGPT cannot connect.',
    fix: 'Turn on TLS for the dashboard domain.',
  },
  not_public: {
    problem:
      'Dashboard access is limited to LAN, tailnet, or this machine, so cloud apps such as ChatGPT cannot reach it, but clients on the same network can.',
    fix: 'Set dashboard access to Anywhere for cloud apps.',
  },
  private_certificate: {
    problem: 'Cloud apps such as ChatGPT do not trust this certificate.',
    fix: 'Use automatic TLS.',
  },
  headless: {
    problem: 'Headless servers need the dashboard to approve connections.',
    fix: 'Use an API token instead.',
  },
}

export const MCP_ROLE_LABELS: Record<McpConnectionRole, string> = {
  viewer: 'Read only',
  developer: 'Can deploy and change apps',
  admin: 'Full control, including deleting databases',
}

export const MCP_ROLE_OPTIONS: readonly McpRoleOption[] = [
  { value: 'viewer', label: 'Read only', description: MCP_ROLE_LABELS.viewer },
  { value: 'developer', label: 'Developer', description: MCP_ROLE_LABELS.developer },
  { value: 'admin', label: 'Admin', description: MCP_ROLE_LABELS.admin },
]
