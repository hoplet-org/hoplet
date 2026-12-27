import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import { Link, createFileRoute } from '@tanstack/react-router'
import { Plug, SlidersHorizontal, Trash2 } from 'lucide-react'
import { useId, useState } from 'react'
import { api, unwrap, type Schemas } from '@/api/client'
import { mcpConnectionsQuery, mcpPolicyQuery, meQuery, projectsQuery, remoteMcpQuery } from '@/api/queries'
import { SegmentedControl } from '@/components/app/segmented-control'
import { EmptyState, ErrorState } from '@/components/app/state'
import { McpClientSetup } from '@hoplet/ui/app/mcp-client-setup'
import { McpPolicyDialog } from '@hoplet/ui/app/mcp-policy-editor'
import { normalizePolicy, roleForPolicy, summarizePolicy, type McpScopePolicy } from '@hoplet/ui/lib/mcp-policy'
import { Page, Panel } from '@hoplet/ui/app/page'
import { Badge } from '@hoplet/ui/badge'
import { Banner, BannerActions, BannerDescription, BannerTitle } from '@hoplet/ui/banner'
import { ConfirmDialog } from '@hoplet/ui/confirm-dialog'
import { InputCopy } from '@hoplet/ui/input-copy'
import { Select, SelectContent, SelectItem, SelectTrigger } from '@hoplet/ui/select'
import { Switch } from '@hoplet/ui/switch'
import { Tooltip } from '@hoplet/ui/tooltip'
import { Button, buttonVariants } from '@/components/ui/button'
import { Skeleton } from '@/components/ui/skeleton'
import { fullDateWithSeconds, timeAgo } from '@/lib/format'
import { hasRole } from '@/lib/nav'
import {
  MCP_ROLE_OPTIONS,
  REMOTE_MCP_ISSUES,
  type McpClientId,
  type McpConnectionRole,
  type RemoteMcpIssue,
} from '@hoplet/ui/lib/mcp-clients'

type McpConnection = Schemas['McpConnection']
type Role = Schemas['Role']

const POLICY_OPTIONS = [
  { value: 'allow', label: 'Allow safe' },
  { value: 'approval', label: 'Require approval' },
  { value: 'deny', label: 'Deny all' },
] as const

type McpPolicyMode = (typeof POLICY_OPTIONS)[number]['value']

const ISSUE_ACTION_LABEL: Partial<Record<RemoteMcpIssue, string>> = {
  no_domain: 'Open Network',
  no_https: 'Open Network',
  not_public: 'Open Network',
  private_certificate: 'Open Network',
}

export const Route = createFileRoute('/_app/settings/connections')({
  staticData: { crumb: 'Connections' },
  loader: ({ context }) => {
    void context.queryClient.prefetchQuery(remoteMcpQuery)
    void context.queryClient.prefetchQuery(mcpConnectionsQuery)
    void context.queryClient.prefetchQuery(mcpPolicyQuery)
  },
  component: ConnectionsPage,
})

function ConnectionsPage() {
  const queryClient = useQueryClient()
  const { data: me } = useQuery(meQuery)
  const isAdmin = me ? hasRole(me.role, 'admin') : false
  const maxRole = me?.role === 'owner' ? 'admin' : (me?.role ?? 'viewer')

  const statusQuery = useQuery(remoteMcpQuery)
  const connectionsQuery = useQuery(mcpConnectionsQuery)
  const policyQuery = useQuery(mcpPolicyQuery)

  const issueBannerId = useId()
  const [selectedClientId, setSelectedClientId] = useState<McpClientId>('cursor')
  const [confirmDisable, setConfirmDisable] = useState(false)
  const [disconnecting, setDisconnecting] = useState<McpConnection | null>(null)

  const toggleRemoteMcp = useMutation({
    mutationFn: (enabled: boolean) =>
      unwrap(api.PUT('/api/v1/mcp', { body: { enabled } })),
    meta: { quietError: true },
    onSuccess: (data) => {
      queryClient.setQueryData(remoteMcpQuery.queryKey, data)
    },
  })

  const updateConnectionRole = useMutation({
    mutationFn: ({ id, role }: { id: string; role: McpConnectionRole }) =>
      unwrap(
        api.PATCH('/api/v1/mcp/connections/{id}', {
          params: { path: { id } },
          body: { role },
        }),
      ),
    meta: { success: 'Connection role updated' },
    onSuccess: async () => {
      await queryClient.invalidateQueries({ queryKey: mcpConnectionsQuery.queryKey })
    },
  })

  const [editing, setEditing] = useState<McpConnection | null>(null)
  const [editorOpen, setEditorOpen] = useState(false)
  const projectList = useQuery({ ...projectsQuery, enabled: editorOpen })
  const updateConnectionPolicy = useMutation({
    mutationFn: ({ id, scope_policy }: { id: string; scope_policy: McpScopePolicy }) => {
      const body = { role: roleForPolicy(scope_policy, maxRole), scope_policy }
      return unwrap(api.PATCH('/api/v1/mcp/connections/{id}', { params: { path: { id } }, body }))
    },
    meta: { quietError: true, success: 'Access updated' },
    onSuccess: async () => {
      await queryClient.invalidateQueries({ queryKey: mcpConnectionsQuery.queryKey })
    },
  })

  const disconnectConnection = useMutation({
    mutationFn: (id: string) =>
      unwrap(api.DELETE('/api/v1/mcp/connections/{id}', { params: { path: { id } } })),
    meta: { quietError: true, success: 'App disconnected' },
    onSuccess: async () => {
      await queryClient.invalidateQueries({ queryKey: mcpConnectionsQuery.queryKey })
    },
  })

  const updateMcpPolicy = useMutation({
    mutationFn: (mcp_apply: McpPolicyMode) =>
      unwrap(api.PUT('/api/v1/system/mcp-policy', { body: { mcp_apply } })),
    meta: { success: 'MCP apply policy saved' },
    onSuccess: (data) => {
      queryClient.setQueryData(mcpPolicyQuery.queryKey, data)
    },
  })

  const status = statusQuery.data
  const connections: McpConnection[] = connectionsQuery.data ?? []
  const allowedRoles = MCP_ROLE_OPTIONS.filter((opt) => me && hasRole(me.role, opt.value))
  const issueCopy = status?.issue ? REMOTE_MCP_ISSUES[status.issue] : null
  const issueActionLabel = status?.issue ? ISSUE_ACTION_LABEL[status.issue] : undefined
  const currentPolicy = (
    policyQuery.data?.mcp_apply === 'allow' ||
    policyQuery.data?.mcp_apply === 'approval' ||
    policyQuery.data?.mcp_apply === 'deny'
      ? policyQuery.data.mcp_apply
      : 'approval'
  ) as McpPolicyMode

  function handleToggle() {
    if (!status || !isAdmin || toggleRemoteMcp.isPending) return
    if (status.enabled && connections.length > 0) {
      setConfirmDisable(true)
      return
    }
    toggleRemoteMcp.mutate(!status.enabled)
  }

  return (
    <Page title="Connections" className="max-w-3xl">
      <Panel title="Remote MCP" flush>
        {statusQuery.isPending ? (
          <div className="space-y-3 p-4">
            <Skeleton className="h-8 w-full" />
            <Skeleton className="h-12 w-full" />
          </div>
        ) : statusQuery.isError || !status ? (
          <div className="p-4">
            <ErrorState error={statusQuery.error} onRetry={() => void statusQuery.refetch()} />
          </div>
        ) : (
          <div className="divide-y divide-border/80">
            <div className="flex flex-wrap items-center justify-between gap-3 px-4 py-3.5">
              <div className="min-w-0 flex-1 space-y-0.5">
                <div className="flex flex-wrap items-center gap-2">
                  <span className="text-body font-medium text-foreground">Enable remote MCP</span>
                  <Badge variant="solid" color={status.enabled ? 'emerald' : 'gray'} size="compact">
                    {status.enabled ? 'On' : 'Off'}
                  </Badge>
                </div>
                {!isAdmin ? (
                  <p className="text-caption text-muted-foreground">
                    Admin role required to change.
                  </p>
                ) : null}
              </div>
              {isAdmin ? (
                <Switch
                  aria-label="Enable remote MCP"
                  checked={status.enabled}
                  disabled={toggleRemoteMcp.isPending}
                  onToggle={handleToggle}
                />
              ) : null}
            </div>

            {toggleRemoteMcp.isError ? (
              <div role="alert" className="px-4 py-3 text-body text-fail-text">
                {toggleRemoteMcp.error.message}
              </div>
            ) : null}

            {status.enabled ? (
              <div className="space-y-4 px-4 py-4">
                {issueCopy ? (
                  <Banner id={issueBannerId} status="warning" contrast="high" size="compact">
                    <BannerTitle>{issueCopy.problem}</BannerTitle>
                    <BannerDescription>{issueCopy.fix}</BannerDescription>
                    {issueActionLabel ? (
                      <BannerActions>
                        <Link
                          to="/settings/network"
                          className={buttonVariants({ variant: 'secondary', size: 'sm' })}
                        >
                          {issueActionLabel}
                        </Link>
                      </BannerActions>
                    ) : null}
                  </Banner>
                ) : null}

                {status.url ? (
                  <InputCopy label="Server URL" value={status.url} />
                ) : null}

                <McpClientSetup
                  url={status.url}
                  issue={status.issue}
                  issueDescriptionId={issueCopy ? issueBannerId : undefined}
                  selectedClientId={selectedClientId}
                  onSelectedClientChange={setSelectedClientId}
                />
              </div>
            ) : null}
          </div>
        )}
      </Panel>

      <Panel
        title={connectionsQuery.data?.length ? `Connected apps (${connectionsQuery.data.length})` : 'Connected apps'}
        flush
      >
        {connectionsQuery.isPending ? (
          <div className="space-y-2 p-4">
            {Array.from({ length: 2 }, (_, i) => (
              <Skeleton key={i} className="h-12" />
            ))}
          </div>
        ) : connectionsQuery.isError ? (
          <div className="p-4">
            <ErrorState error={connectionsQuery.error} onRetry={() => void connectionsQuery.refetch()} />
          </div>
        ) : connections.length === 0 ? (
          <div className="p-4">
            <EmptyState icon={Plug} title="No connected apps">
              Apps you connect to this server appear here.
            </EmptyState>
          </div>
        ) : (
          <ul className="divide-y divide-border/80">
            {connections.map((conn) => (
              <ConnectionRow
                key={conn.id}
                connection={conn}
                allowedRoles={allowedRoles}
                pendingRole={
                  updateConnectionRole.isPending &&
                  updateConnectionRole.variables?.id === conn.id
                }
                onRoleChange={(role) => updateConnectionRole.mutate({ id: conn.id, role })}
                onDisconnect={() => setDisconnecting(conn)}
                onEditAccess={() => {
                  setEditing(conn)
                  setEditorOpen(true)
                }}
              />
            ))}
          </ul>
        )}
      </Panel>

      <Panel
        title="MCP agent config policy"
        description={isAdmin ? 'Applies immediately.' : undefined}
      >
        <div className="flex flex-wrap items-center justify-between gap-3">
          <p className="min-w-0 flex-1 text-body text-muted-foreground">
            {currentPolicy === 'deny'
              ? 'Config changes from connected apps and API tokens are blocked.'
              : 'Destructive config changes require human approval.'}
            {!isAdmin ? ' Admin role required to change.' : ''}
          </p>
          {isAdmin ? (
            <SegmentedControl
              value={currentPolicy}
              options={POLICY_OPTIONS}
              onChange={(mode) => {
                if (mode !== currentPolicy && !updateMcpPolicy.isPending) {
                  updateMcpPolicy.mutate(mode)
                }
              }}
              aria-label="MCP apply policy"
            />
          ) : (
            <Badge variant="solid" color="gray" size="compact">
              {POLICY_OPTIONS.find((o) => o.value === currentPolicy)?.label ?? currentPolicy}
            </Badge>
          )}
        </div>
      </Panel>

      <ConfirmDialog
        open={confirmDisable}
        onOpenChange={setConfirmDisable}
        tone="warning"
        title="Turn off remote MCP?"
        description="Connected apps stop working immediately until remote MCP is turned back on."
        target={`${connections.length} connected ${connections.length === 1 ? 'app' : 'apps'}`}
        confirmLabel="Turn off"
        onConfirm={async () => {
          await toggleRemoteMcp.mutateAsync(false)
        }}
      />

      <McpPolicyDialog
        open={editorOpen}
        onOpenChange={setEditorOpen}
        connectionName={editing?.name ?? 'app'}
        policy={editing?.scope_policy ? normalizePolicy(editing.scope_policy) : null}
        projects={projectList.data}
        projectsError={projectList.error?.message}
        maxRole={maxRole}
        onSave={async (scope_policy) => {
          if (editing) await updateConnectionPolicy.mutateAsync({ id: editing.id, scope_policy })
        }}
      />

      <DisconnectDialog
        connection={disconnecting}
        onClose={() => setDisconnecting(null)}
        onConfirm={async (id) => {
          await disconnectConnection.mutateAsync(id)
        }}
      />
    </Page>
  )
}

function ConnectionRow({
  connection,
  allowedRoles,
  pendingRole,
  onRoleChange,
  onDisconnect,
  onEditAccess,
}: {
  connection: McpConnection
  allowedRoles: readonly { value: McpConnectionRole; label: string; description: string }[]
  pendingRole: boolean
  onRoleChange: (role: McpConnectionRole) => void
  onDisconnect: () => void
  onEditAccess: () => void
}) {
  const scoped = connection.scope_policy
  const roleLabel =
    allowedRoles.find((r) => r.value === connection.role)?.label ??
    MCP_ROLE_OPTIONS.find((r) => r.value === connection.role)?.label ??
    formatRoleFallback(connection.role)

  const hasCurrentRoleInOptions = allowedRoles.some((r) => r.value === connection.role)
  const canChangeRole = allowedRoles.length > 0

  return (
    <li className="flex flex-wrap items-center justify-between gap-3 px-4 py-3">
      <div className="min-w-0 flex-1 space-y-0.5">
        <div className="flex flex-wrap items-baseline gap-x-2 gap-y-0.5">
          <span className="truncate text-body font-medium text-foreground">
            {connection.name}
          </span>
          <code className="truncate font-mono text-caption text-muted-foreground">
            {connection.client_host}
          </code>
        </div>
        <div className="text-caption text-muted-foreground tabular-nums">
          {connection.last_used_at ? (
            <Tooltip content={fullDateWithSeconds(connection.last_used_at)}>
              <span>Last used {timeAgo(connection.last_used_at)}</span>
            </Tooltip>
          ) : (
            <span>Never used</span>
          )}
          {scoped ? <span> · {summarizePolicy(normalizePolicy(scoped))}</span> : null}
        </div>
      </div>

      <div className="flex shrink-0 items-center gap-2">
        {/* A policy sets its own role, so the role picker is only for role-only connections. */}
        {scoped ? null : canChangeRole ? (
          <Select
            size="compact"
            value={connection.role}
            disabled={pendingRole}
            onValueChange={(value) => onRoleChange(value as McpConnectionRole)}
          >
            <SelectTrigger aria-label={`Role for ${connection.name}`} className="w-32" />
            <SelectContent>
              {allowedRoles.map((opt, index) => (
                <SelectItem key={opt.value} index={index} value={opt.value}>
                  {opt.label}
                </SelectItem>
              ))}
              {!hasCurrentRoleInOptions ? (
                <SelectItem
                  index={allowedRoles.length}
                  value={connection.role}
                  disabled
                >
                  {roleLabel}
                </SelectItem>
              ) : null}
            </SelectContent>
          </Select>
        ) : (
          <Badge variant="solid" color="gray" size="compact">
            {roleLabel}
          </Badge>
        )}
        <Button
          type="button"
          variant="ghost"
          size="icon-sm"
          className="text-muted-foreground"
          aria-label={`Edit access for ${connection.name}`}
          title="Edit access"
          onClick={onEditAccess}
        >
          <SlidersHorizontal />
        </Button>
        <Button
          type="button"
          variant="ghost"
          size="icon-sm"
          className="text-muted-foreground hover:bg-destructive-light hover:text-fail focus-visible:text-fail"
          aria-label={`Disconnect ${connection.name}`}
          onClick={onDisconnect}
        >
          <Trash2 />
        </Button>
      </div>
    </li>
  )
}

function formatRoleFallback(role: Role): string {
  return role.charAt(0).toUpperCase() + role.slice(1)
}

function DisconnectDialog({
  connection,
  onClose,
  onConfirm,
}: {
  connection: McpConnection | null
  onClose: () => void
  onConfirm: (id: string) => Promise<void>
}) {
  const [shown, setShown] = useState(connection)
  if (connection && connection !== shown) setShown(connection)

  return (
    <ConfirmDialog
      open={connection !== null}
      onOpenChange={(open) => (open ? undefined : onClose())}
      title={`Disconnect ${shown?.name ?? 'app'}?`}
      description="All tokens for this connection stop working immediately. You can connect it again later."
      target={shown ? `${shown.name} (${shown.client_host})` : undefined}
      confirmLabel="Disconnect"
      onConfirm={async () => {
        if (connection) await onConfirm(connection.id)
      }}
    />
  )
}
