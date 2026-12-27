import { useQuery, useQueryClient } from '@tanstack/react-query'
import { Plug, SlidersHorizontal, Trash2 } from 'lucide-react'
import { useId, useState } from 'react'
import { SkeletonRows } from '../components/SkeletonRows'
import { McpClientSetup } from '@hoplet/ui/app/mcp-client-setup'
import { McpPolicyDialog } from '@hoplet/ui/app/mcp-policy-editor'
import { roleForPolicy, summarizePolicy } from '@hoplet/ui/lib/mcp-policy'
import { Panel } from '@hoplet/ui/app/page'
import { EmptyState } from '@hoplet/ui/app/state'
import { Banner, BannerAction, BannerActions, BannerDescription, BannerTitle } from '@hoplet/ui/banner'
import { Button } from '@hoplet/ui/button'
import { ConfirmDialog } from '@hoplet/ui/confirm-dialog'
import { InputCopy } from '@hoplet/ui/input-copy'
import { Select, SelectContent, SelectItem, SelectTrigger } from '@hoplet/ui/select'
import { Switch } from '@hoplet/ui/switch'
import { toast } from '@hoplet/ui/toast'
import { relativeTime } from '@/lib/format'
import { desktopApi } from '@/lib/ipc'
import {
  MCP_ROLE_LABELS,
  REMOTE_MCP_ISSUES,
  grantableMcpRoles,
  isHttpMcpInstallUrl,
  remoteMcpIssueAction,
  shouldConfirmDisableRemoteMcp,
  type McpClientId,
} from '@/lib/remoteMcp'
import type { McpConnection, Role } from '@/lib/types'

interface RemoteMcpPanelProps {
  scopedOAuth: boolean
  serverId: string
  role: Role | undefined
  isAdmin: boolean
}

function focusControl(targetId: string) {
  const el = document.getElementById(targetId)
  if (!el) return
  el.scrollIntoView({ behavior: 'smooth', block: 'center' })
  if (el instanceof HTMLElement) {
    el.focus({ preventScroll: true })
  }
}

export function RemoteMcpPanel({ serverId, role, isAdmin, scopedOAuth }: RemoteMcpPanelProps) {
  const qc = useQueryClient()
  const issueBannerId = useId()
  const [selectedClient, setSelectedClient] = useState<McpClientId>('cursor')
  const [toggling, setToggling] = useState(false)
  const [updatingRoleId, setUpdatingRoleId] = useState<string | null>(null)
  const [confirmDisableOpen, setConfirmDisableOpen] = useState(false)
  const [pendingDisconnect, setPendingDisconnect] = useState<McpConnection | null>(null)

  const [editing, setEditing] = useState<McpConnection | null>(null)
  const [editorOpen, setEditorOpen] = useState(false)

  const projectsQuery = useQuery({
    queryKey: ['desktop', 'snapshot', serverId],
    queryFn: () => desktopApi.getServerSnapshot(serverId),
    enabled: editorOpen,
  })

  const maxRole = role === 'owner' ? 'admin' : (role ?? 'viewer')

  const statusQuery = useQuery({
    queryKey: ['desktop', serverId, 'remote-mcp'],
    queryFn: () => desktopApi.getRemoteMcp(serverId),
    retry: 1,
  })

  const supported = statusQuery.data !== null && statusQuery.data !== undefined

  const connectionsQuery = useQuery({
    queryKey: ['desktop', serverId, 'mcp-connections'],
    queryFn: () => desktopApi.listMcpConnections(serverId),
    enabled: supported,
    retry: 1,
  })

  // Older servers without `/api/v1/mcp` return 404 (mapped to null); hide quietly.
  if (statusQuery.data === null) {
    return null
  }

  if (statusQuery.isPending) {
    return (
      <Panel title="Remote MCP" flush>
        <SkeletonRows rows={2} />
      </Panel>
    )
  }

  if (statusQuery.isError) {
    return (
      <Panel title="Remote MCP">
        <Banner role="alert" status="error" contrast="high" size="compact">
          <BannerTitle>Could not load remote MCP settings</BannerTitle>
          <BannerDescription>{String(statusQuery.error)}</BannerDescription>
          <BannerActions>
            <BannerAction onClick={() => void statusQuery.refetch()}>Retry</BannerAction>
          </BannerActions>
        </Banner>
      </Panel>
    )
  }

  const status = statusQuery.data
  const connections = connectionsQuery.data ?? []
  const allowedRoles = grantableMcpRoles(role)
  const issueCopy = status.issue ? REMOTE_MCP_ISSUES[status.issue] : null
  const issueAction = status.issue ? remoteMcpIssueAction(status.issue) : null
  const showConnectionsSection =
    status.enabled || connections.length > 0 || connectionsQuery.isError

  async function applyToggle(nextEnabled: boolean) {
    setToggling(true)
    try {
      const updated = await desktopApi.setRemoteMcp(serverId, nextEnabled)
      qc.setQueryData(['desktop', serverId, 'remote-mcp'], updated)
      toast.success(nextEnabled ? 'Remote MCP enabled' : 'Remote MCP turned off')
      void connectionsQuery.refetch()
    } finally {
      setToggling(false)
    }
  }

  function handleToggle() {
    if (!isAdmin || toggling) return
    const nextEnabled = !status.enabled
    if (shouldConfirmDisableRemoteMcp(nextEnabled, connections.length)) {
      setConfirmDisableOpen(true)
      return
    }
    void applyToggle(nextEnabled).catch((err) => toast.error(String(err)))
  }

  async function handleRoleChange(conn: McpConnection, nextRole: Role) {
    if (nextRole === conn.role) return
    setUpdatingRoleId(conn.id)
    try {
      await desktopApi.updateMcpConnection(serverId, conn.id, nextRole)
      toast.success(`Updated ${conn.name} to ${nextRole}`)
      void connectionsQuery.refetch()
    } catch (err) {
      toast.error(String(err))
    } finally {
      setUpdatingRoleId(null)
    }
  }

  return (
    <Panel title="Remote MCP" flush>
      <div className="divide-y divide-border/80">
        {/* Enable/disable row */}
        <div className="flex flex-wrap items-center justify-between gap-x-4 gap-y-2.5 px-4 py-3.5">
          <div className="min-w-0">
            <label
              htmlFor="remote-mcp-toggle"
              className="block text-body font-medium text-foreground"
            >
              Allow chat apps to connect
            </label>
            {!isAdmin && (
              <div className="mt-0.5 text-caption text-muted-foreground">
                Admin role required to change.
              </div>
            )}
          </div>
          <Switch
            id="remote-mcp-toggle"
            checked={status.enabled}
            disabled={toggling || !isAdmin}
            onToggle={handleToggle}
            aria-label="Allow chat apps to connect"
          />
        </div>

        {/* URL, blocking issue, and per-app setup steps */}
        {status.enabled && (
          <div className="space-y-4 px-4 py-3.5">
            {issueCopy && (
              <Banner id={issueBannerId} role="alert" status="warning" contrast="high" size="compact">
                <BannerTitle>{issueCopy.problem}</BannerTitle>
                <BannerDescription>{issueCopy.fix}</BannerDescription>
                {issueAction && (
                  <BannerActions>
                    <BannerAction onClick={() => focusControl(issueAction.targetId)}>
                      {issueAction.label}
                    </BannerAction>
                  </BannerActions>
                )}
              </Banner>
            )}

            {status.url && (
              <InputCopy
                label="MCP URL"
                value={status.url}
                size="compact"
                variant="button"
              />
            )}

            <McpClientSetup
              url={status.url}
              issue={status.issue}
              issueDescriptionId={issueCopy ? issueBannerId : undefined}
              selectedClientId={selectedClient}
              onSelectedClientChange={setSelectedClient}
              size="compact"
              onOpenLink={(link) => {
                void desktopApi.openMcpInstallLink(link.href).catch(() => {
                  toast.error(
                    isHttpMcpInstallUrl(link.href)
                      ? `Could not open ${link.label}`
                      : `Could not open ${link.label}. Make sure it is installed.`,
                  )
                })
              }}
            />
          </div>
        )}

        {/* Connected apps */}
        {showConnectionsSection && (
          <div>
            <div className="flex items-center justify-between gap-3 border-b border-border/70 px-4 py-2.5">
              <span className="text-caption font-medium text-muted-foreground tabular-nums">
                Connected apps ({connections.length})
              </span>
            </div>

            {connectionsQuery.isPending ? (
              <SkeletonRows rows={2} />
            ) : connectionsQuery.isError ? (
              <div className="p-4">
                <Banner role="alert" status="error" contrast="high" size="compact">
                  <BannerTitle>Could not load connected apps</BannerTitle>
                  <BannerDescription>{String(connectionsQuery.error)}</BannerDescription>
                  <BannerActions>
                    <BannerAction onClick={() => void connectionsQuery.refetch()}>
                      Retry
                    </BannerAction>
                  </BannerActions>
                </Banner>
              </div>
            ) : connections.length === 0 ? (
              <EmptyState icon={Plug} title="No connected apps" />
            ) : (
              <div className="divide-y divide-border/70 text-body">
                {connections.map((conn) => {
                  const canEditRole =
                    allowedRoles.length > 0 &&
                    allowedRoles.some((opt) => opt.value === conn.role)
                  const roleTitle =
                    conn.role === 'viewer' || conn.role === 'developer' || conn.role === 'admin'
                      ? MCP_ROLE_LABELS[conn.role]
                      : conn.role

                  return (
                    <div
                      key={conn.id}
                      className="flex flex-wrap items-center justify-between gap-3 px-4 py-3"
                    >
                      <div className="min-w-0 flex-1">
                        <div className="flex flex-wrap items-baseline gap-x-2 gap-y-0.5">
                          <span className="truncate font-medium text-foreground">
                            {conn.name}
                          </span>
                          <span className="truncate font-mono text-caption text-muted-foreground">
                            {conn.client_host}
                          </span>
                        </div>
                        <div className="mt-0.5 truncate font-mono text-caption text-muted-foreground tabular-nums">
                          {conn.last_used_at
                            ? `Last used ${relativeTime(conn.last_used_at)}`
                            : 'Never used'}
                          {conn.last_ip ? ` · ${conn.last_ip}` : ''}
                          {conn.scope_policy ? ` · ${summarizePolicy(conn.scope_policy)}` : ''}
                        </div>
                      </div>

                      <div className="flex shrink-0 items-center gap-2">
                        {/* A policy sets its own role. */}
                        {conn.scope_policy ? null : (
                        <Select
                          size="compact"
                          value={conn.role}
                          disabled={!canEditRole || updatingRoleId === conn.id}
                          onValueChange={(v) => {
                            void handleRoleChange(conn, v as Role)
                          }}
                        >
                          <SelectTrigger
                            aria-label={`Role for ${conn.name}`}
                            title={roleTitle}
                            className="w-[126px]"
                          />
                          <SelectContent>
                            {allowedRoles.map((opt, idx) => (
                              <SelectItem
                                key={opt.value}
                                index={idx}
                                value={opt.value}
                                title={opt.description}
                              >
                                {opt.label}
                              </SelectItem>
                            ))}
                          </SelectContent>
                        </Select>
                        )}

                        {scopedOAuth && (
                          <Button
                            type="button"
                            variant="ghost"
                            size="icon-compact"
                            aria-label={`Edit access for ${conn.name}`}
                            title="Edit access"
                            className="text-muted-foreground"
                            onClick={() => {
                              setEditing(conn)
                              setEditorOpen(true)
                            }}
                          >
                            <SlidersHorizontal />
                          </Button>
                        )}

                        <Button
                          type="button"
                          variant="ghost"
                          size="icon-compact"
                          aria-label={`Disconnect ${conn.name}`}
                          title="Disconnect"
                          className="text-muted-foreground hover:text-fail"
                          onClick={() => setPendingDisconnect(conn)}
                        >
                          <Trash2 />
                        </Button>
                      </div>
                    </div>
                  )
                })}
              </div>
            )}
          </div>
        )}
      </div>

      <McpPolicyDialog
        open={editorOpen}
        onOpenChange={setEditorOpen}
        connectionName={editing?.name ?? 'app'}
        policy={editing?.scope_policy ?? null}
        projects={projectsQuery.data?.projects}
        projectsError={projectsQuery.error ? String(projectsQuery.error) : undefined}
        maxRole={maxRole}
        onSave={async (scopePolicy) => {
          if (!editing) return
          await desktopApi.updateMcpConnection(
            serverId,
            editing.id,
            roleForPolicy(scopePolicy, maxRole),
            scopePolicy,
          )
          toast.success(`Updated access for ${editing.name}`)
          void connectionsQuery.refetch()
        }}
      />

      <ConfirmDialog
        open={confirmDisableOpen}
        onOpenChange={setConfirmDisableOpen}
        title="Turn off remote MCP"
        description={`This disconnects ${connections.length} connected ${connections.length === 1 ? 'app' : 'apps'} until remote MCP is turned on again.`}
        confirmLabel="Turn off"
        tone="warning"
        onConfirm={() => applyToggle(false)}
      />

      <ConfirmDialog
        open={Boolean(pendingDisconnect)}
        onOpenChange={(open) => {
          if (!open) setPendingDisconnect(null)
        }}
        title="Disconnect app"
        description="Removes access immediately. This app must sign in again to reconnect."
        target={
          pendingDisconnect
            ? `${pendingDisconnect.name} (${pendingDisconnect.client_host})`
            : undefined
        }
        confirmLabel="Disconnect"
        tone="danger"
        onConfirm={async () => {
          if (!pendingDisconnect) return
          const target = pendingDisconnect
          await desktopApi.revokeMcpConnection(serverId, target.id)
          toast.success(`Disconnected ${target.name}`)
          void connectionsQuery.refetch()
        }}
      />
    </Panel>
  )
}
