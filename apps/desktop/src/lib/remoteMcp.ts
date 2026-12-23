import {
  MCP_CLIENTS,
  MCP_ROLE_LABELS,
  MCP_ROLE_OPTIONS,
  REMOTE_MCP_ISSUES,
  formatMcpClientCommand,
  isHttpMcpInstallUrl,
  isMcpClientBlockedByIssue,
  type McpClientGuide,
  type McpClientId,
  type McpConnectionRole,
  type McpRoleOption,
  type RemoteMcpIssue,
  type RemoteMcpIssueCopy,
} from '../../../../packages/ui/src/lib/mcp-clients.ts'
import {
  LOCAL_MCP_TARGET,
  mcpInstallLinks,
  normalizeMcpUrl,
  type McpInstallClientId,
  type McpInstallLink,
  type McpTarget,
} from '../../../../packages/ui/src/lib/mcp-install.ts'
import { hasRole } from './team.ts'
import type { Role, TokenKind } from './types.ts'

export {
  LOCAL_MCP_TARGET,
  MCP_CLIENTS,
  MCP_ROLE_LABELS,
  MCP_ROLE_OPTIONS,
  REMOTE_MCP_ISSUES,
  formatMcpClientCommand,
  isHttpMcpInstallUrl,
  isMcpClientBlockedByIssue,
  mcpInstallLinks,
  normalizeMcpUrl,
  type McpClientGuide,
  type McpClientId,
  type McpConnectionRole,
  type McpInstallClientId,
  type McpInstallLink,
  type McpRoleOption,
  type McpTarget,
  type RemoteMcpIssue,
  type RemoteMcpIssueCopy,
}

export interface RemoteMcpIssueAction {
  label: string
  targetId: string
}

/** Display label for the credential kind attached to an audit entry or token. */
export function tokenKindLabel(kind?: TokenKind | null): string {
  switch (kind) {
    case 'oauth':
      return 'Connected app'
    case 'device':
      return 'Paired device'
    default:
      return 'API token'
  }
}

/**
 * Returns MCP connection roles grantable by `actorRole`.
 * Owner is never granted to remote MCP connections.
 */
export function grantableMcpRoles(actorRole: Role | undefined): McpRoleOption[] {
  if (!actorRole) return []
  return MCP_ROLE_OPTIONS.filter((opt) => hasRole(actorRole, opt.value))
}

/** Returns the target settings control that fixes a blocking remote MCP issue, if one exists. */
export function remoteMcpIssueAction(issue: RemoteMcpIssue): RemoteMcpIssueAction | null {
  switch (issue) {
    case 'no_domain':
      return { label: 'Set domain', targetId: 'desktop-dashboard-host' }
    case 'no_https':
      return { label: 'Turn on TLS', targetId: 'desktop-dashboard-tls' }
    case 'private_certificate':
      return { label: 'Use automatic TLS', targetId: 'desktop-dashboard-tls' }
    case 'not_public':
      return { label: 'Change access', targetId: 'desktop-dashboard-access' }
    case 'headless':
      return null
  }
}

/** Turning remote MCP off asks for confirmation only when at least one app is connected. */
export function shouldConfirmDisableRemoteMcp(
  nextEnabled: boolean,
  connectionCount: number,
): boolean {
  return !nextEnabled && connectionCount > 0
}
