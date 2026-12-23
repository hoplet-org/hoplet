import { ExternalLink } from 'lucide-react'
import { useMemo } from 'react'
import { Button } from '../components/button'
import { InputCopy } from '../components/input-copy'
import { Select, SelectContent, SelectItem, SelectTrigger } from '../components/select'
import {
  MCP_CLIENTS,
  REMOTE_MCP_ISSUES,
  formatMcpClientCommand,
  isHttpMcpInstallUrl,
  isMcpClientBlockedByIssue,
  type McpClientId,
  type RemoteMcpIssue,
} from '../lib/mcp-clients'
import { mcpInstallLinks, normalizeMcpUrl, type McpInstallLink } from '../lib/mcp-install'
import { cn } from '../lib/utils'

export interface McpClientSetupProps {
  /** Real server MCP URL from `/api/v1/mcp`, or null when unavailable. */
  url: string | null | undefined
  /** Blocking server issue reported by `/api/v1/mcp`, if any. */
  issue?: RemoteMcpIssue | null
  /** DOM id of the warning banner explaining `issue`, for disabled buttons. */
  issueDescriptionId?: string
  selectedClientId: McpClientId
  onSelectedClientChange: (id: McpClientId) => void
  /**
   * Desktop passes this to open links via Tauri's scoped opener plugin.
   * When omitted (web dashboard), real `<a>` elements are rendered.
   */
  onOpenLink?: (link: McpInstallLink) => void
  size?: 'default' | 'compact'
  className?: string
}

function InstallActionButton({
  link,
  label,
  variant,
  size,
  disabled,
  disabledReason,
  disabledDescribedBy,
  onOpenLink,
}: {
  link: McpInstallLink
  label: string
  variant: 'primary' | 'secondary'
  size: 'default' | 'compact'
  disabled: boolean
  disabledReason?: string
  disabledDescribedBy?: string
  onOpenLink?: (link: McpInstallLink) => void
}) {
  const isHttp = isHttpMcpInstallUrl(link.href)

  if (disabled) {
    return (
      <Button
        type="button"
        variant={variant}
        size={size}
        disabled
        title={disabledReason}
        aria-describedby={disabledDescribedBy}
        trailingIcon={isHttp ? ExternalLink : undefined}
      >
        {label}
      </Button>
    )
  }

  if (onOpenLink) {
    return (
      <Button
        type="button"
        variant={variant}
        size={size}
        trailingIcon={isHttp ? ExternalLink : undefined}
        onClick={() => onOpenLink(link)}
      >
        {label}
      </Button>
    )
  }

  return (
    <Button
      variant={variant}
      size={size}
      trailingIcon={isHttp ? ExternalLink : undefined}
      render={
        isHttp ? (
          <a href={link.href} target="_blank" rel="noopener noreferrer" />
        ) : (
          <a href={link.href} />
        )
      }
    >
      {label}
    </Button>
  )
}

/** Shared AI client selector, one-click install button, CLI command, and manual fallback steps. */
export function McpClientSetup({
  url,
  issue,
  issueDescriptionId,
  selectedClientId,
  onSelectedClientChange,
  onOpenLink,
  size = 'default',
  className,
}: McpClientSetupProps) {
  const activeClient =
    MCP_CLIENTS.find((c) => c.id === selectedClientId) ?? MCP_CLIENTS[0]

  const normalizedUrl = useMemo(() => (url ? normalizeMcpUrl(url) : null), [url])

  const linksById = useMemo(() => {
    const map = new Map<string, McpInstallLink>()
    if (!normalizedUrl) return map
    for (const link of mcpInstallLinks({ kind: 'remote', url: normalizedUrl })) {
      map.set(link.id, link)
    }
    return map
  }, [normalizedUrl])

  const primaryLink = activeClient.installClientId
    ? linksById.get(activeClient.installClientId) ?? null
    : null
  const secondaryLinks = (activeClient.extraInstallClientIds ?? [])
    .map((id) => linksById.get(id))
    .filter((link): link is McpInstallLink => link !== undefined)

  const blockedByIssue = isMcpClientBlockedByIssue(activeClient, issue)
  const disabledReason = blockedByIssue && issue ? REMOTE_MCP_ISSUES[issue].problem : undefined
  const command = formatMcpClientCommand(activeClient, normalizedUrl ?? url ?? '<url>')
  const compact = size === 'compact'

  return (
    <div className={cn('space-y-3', className)}>
      <div className="flex flex-wrap items-center gap-2">
        <div className="w-full min-w-0 sm:w-52">
          <Select
            size={size}
            value={activeClient.id}
            onValueChange={(value) => onSelectedClientChange(value as McpClientId)}
          >
            <SelectTrigger aria-label="AI client" className="w-full" />
            <SelectContent>
              {MCP_CLIENTS.map((client, index) => (
                <SelectItem key={client.id} index={index} value={client.id}>
                  {client.label}
                </SelectItem>
              ))}
            </SelectContent>
          </Select>
        </div>

        {primaryLink ? (
          <InstallActionButton
            link={primaryLink}
            label={`Add to ${primaryLink.label}`}
            variant="primary"
            size={size}
            disabled={blockedByIssue}
            disabledReason={disabledReason}
            disabledDescribedBy={blockedByIssue ? issueDescriptionId : undefined}
            onOpenLink={onOpenLink}
          />
        ) : null}

        {secondaryLinks.map((link) => (
          <InstallActionButton
            key={link.id}
            link={link}
            label={link.label}
            variant="secondary"
            size={size}
            disabled={blockedByIssue}
            disabledReason={disabledReason}
            disabledDescribedBy={blockedByIssue ? issueDescriptionId : undefined}
            onOpenLink={onOpenLink}
          />
        ))}
      </div>

      <ol
        className={cn(
          'list-decimal space-y-1.5 pl-5',
          compact ? 'text-caption text-muted-foreground' : 'text-body text-foreground',
        )}
      >
        {activeClient.steps.map((step) => (
          <li key={step}>{step}</li>
        ))}
      </ol>

      {command ? (
        <InputCopy
          label={compact ? undefined : 'Command'}
          value={command}
          size={size}
          variant="button"
        />
      ) : null}

      {activeClient.note ? (
        <p className="text-caption text-muted-foreground">{activeClient.note}</p>
      ) : null}
    </div>
  )
}
