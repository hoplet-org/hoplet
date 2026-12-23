import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import { createFileRoute } from '@tanstack/react-router'
import { Tag } from 'lucide-react'
import { useEffect, useState, type FormEvent } from 'react'
import { api, unwrap, type Schemas } from '@/api/client'
import { mcpPolicyQuery, meQuery, setupStatusQuery } from '@/api/queries'
import { CommandPill } from '@/components/app/command-pill'
import { ImagePicker } from '@/components/app/image-picker'
import { OrgMark } from '@hoplet/ui/app/logo'
import { Page, Panel } from '@hoplet/ui/app/page'
import { Badge } from '@hoplet/ui/badge'
import { Field, FieldGroup, FieldLabel } from '@hoplet/ui/field'
import { Input } from '@hoplet/ui/input'
import { Button } from '@/components/ui/button'
import { Spinner } from '@/components/ui/spinner'
import { hasRole } from '@/lib/nav'
import {
  ENV_COLORS,
  isEnvBadgeColor,
  type EnvBadgeColor,
} from '@/lib/preferences'
import { cn } from '@hoplet/ui/lib/utils'

const snapshotCommand =
  'HOPLET_SNAPSHOT_PASSPHRASE="${HOPLET_SNAPSHOT_PASSPHRASE:?Set a snapshot passphrase}" hoplet snapshot download'

const MCP_POLICY_LABELS: Record<string, string> = {
  allow: 'Allow safe',
  approval: 'Require approval',
  deny: 'Deny all',
}

export const Route = createFileRoute('/_app/settings/general')({
  staticData: { crumb: 'General' },
  component: GeneralSettingsPage,
})

function GeneralSettingsPage() {
  const queryClient = useQueryClient()
  const { data: me } = useQuery(meQuery)
  const isAdmin = me ? hasRole(me.role, 'admin') : false
  const isOwner = me ? hasRole(me.role, 'owner') : false
  const mcpPolicy = useQuery(mcpPolicyQuery)
  const updateMcpPolicy = useMutation({
    mutationFn: (mcp_apply: 'allow' | 'approval' | 'deny') =>
      unwrap(api.PUT('/api/v1/system/mcp-policy', { body: { mcp_apply } })),
    meta: { success: 'MCP apply policy saved' },
    onSuccess: (data) => {
      queryClient.setQueryData(mcpPolicyQuery.queryKey, data)
    },
  })
  const org = me?.org

  const [name, setName] = useState(org?.name ?? '')
  const [envLabel, setEnvLabel] = useState(org?.env_label ?? '')
  const [envColor, setEnvColor] = useState<EnvBadgeColor>(
    isEnvBadgeColor(org?.env_color) ? org.env_color : 'emerald',
  )

  useEffect(() => {
    if (!org) return
    setName(org.name)
    setEnvLabel(org.env_label ?? '')
    setEnvColor(isEnvBadgeColor(org?.env_color) ? org.env_color : 'emerald')
  }, [org?.name, org?.env_label, org?.env_color])

  function applyOrgUpdate(updated: Schemas['Organization']) {
    queryClient.setQueryData<Schemas['Me']>(meQuery.queryKey, (old) => (old ? { ...old, org: updated } : old))
    queryClient.setQueryData<Schemas['SetupStatus']>(setupStatusQuery.queryKey, (old) =>
      old
        ? {
            ...old,
            branding: {
              org_name: updated.name,
              logo_url: updated.logo_url ?? null,
              accent_color: updated.accent_color ?? 'emerald',
              env_label: updated.env_label ?? null,
              env_color: updated.env_color ?? null,
            },
          }
        : old,
    )
  }

  const updateOrg = useMutation({
    mutationFn: (body: Schemas['UpdateOrganizationRequest']) => unwrap(api.PATCH('/api/v1/org', { body })),
    meta: { success: 'Workspace settings saved' },
    onSuccess: applyOrgUpdate,
  })

  const uploadLogo = useMutation({
    mutationFn: (body: Schemas['UploadImageRequest']) => unwrap(api.POST('/api/v1/org/logo', { body })),
    meta: { success: 'Organization logo updated' },
    onSuccess: applyOrgUpdate,
  })

  const removeLogo = useMutation({
    mutationFn: () => unwrap(api.DELETE('/api/v1/org/logo')),
    meta: { success: 'Organization logo reset to default' },
    onSuccess: applyOrgUpdate,
  })

  function saveIdentity(e: FormEvent<HTMLFormElement>) {
    e.preventDefault()
    if (!isAdmin) return
    const trimmedName = name.trim()
    const trimmedEnv = envLabel.trim()
    if (!trimmedName) return
    updateOrg.mutate({
      name: trimmedName,
      env_label: trimmedEnv,
      env_color: trimmedEnv ? envColor : '',
    })
  }

  const nameChanged = org && name.trim() !== org.name
  const envChanged =
    org &&
    (envLabel.trim() !== (org.env_label ?? '') ||
      (envLabel.trim() !== '' && envColor !== (org.env_color ?? 'emerald')))

  const busy = updateOrg.isPending || uploadLogo.isPending || removeLogo.isPending
  const currentPolicy = mcpPolicy.data?.mcp_apply ?? 'approval'
  const orgEnvColor: EnvBadgeColor = isEnvBadgeColor(org?.env_color) ? org.env_color : 'emerald'

  return (
    <Page title="General" className="max-w-3xl">
      <Panel title="Organization identity">
        <div
          className={cn(
            'flex flex-wrap items-center justify-between gap-4 rounded-xl border border-border/80 bg-surface/60 px-4 py-3',
            isAdmin && 'mb-5',
          )}
        >
          <div className="flex min-w-0 items-center gap-3">
            <OrgMark logoUrl={org?.logo_url} name={org?.name} className="size-10 rounded-xl" />
            <div className="min-w-0">
              <div className="flex flex-wrap items-center gap-2">
                <span className="truncate text-subtitle font-semibold text-foreground">
                  {(isAdmin ? name.trim() : org?.name) || org?.name || 'Organization'}
                </span>
                {(isAdmin ? envLabel.trim() : org?.env_label) ? (
                  <Badge variant="solid" color={isAdmin ? envColor : orgEnvColor} size="compact">
                    {isAdmin ? envLabel.trim() : org?.env_label}
                  </Badge>
                ) : null}
              </div>
              {!isAdmin ? (
                <p className="text-caption text-muted-foreground">
                  Admin role required to edit organization settings.
                </p>
              ) : null}
            </div>
          </div>
          <span className="font-mono text-caption text-muted-foreground">/{org?.slug}</span>
        </div>

        {isAdmin ? (
          <form onSubmit={saveIdentity} className="space-y-5">
            <FieldGroup>
              <Field>
                <FieldLabel htmlFor="org-name">Organization name</FieldLabel>
                <Input
                  id="org-name"
                  value={name}
                  onChange={(e) => setName(e.target.value)}
                  required
                  maxLength={80}
                  placeholder="Northstar Labs"
                />
              </Field>

              <Field>
                <FieldLabel htmlFor="org-env">
                  <span className="inline-flex items-center gap-1.5">
                    <Tag className="size-3.5 text-muted-foreground" aria-hidden />
                    Environment badge
                    <span className="font-normal text-muted-foreground">(optional)</span>
                  </span>
                </FieldLabel>
                <div className="flex flex-col gap-3 sm:flex-row sm:items-center">
                  <Input
                    id="org-env"
                    value={envLabel}
                    onChange={(e) => setEnvLabel(e.target.value)}
                    maxLength={24}
                    placeholder="Production, Staging, Homelab…"
                    className="sm:max-w-xs"
                  />
                  {envLabel.trim() ? (
                    <div
                      className="flex flex-wrap items-center gap-1.5"
                      role="radiogroup"
                      aria-label="Environment badge color"
                    >
                      {ENV_COLORS.map((c) => {
                        const active = envColor === c.value
                        return (
                          <button
                            key={c.value}
                            type="button"
                            role="radio"
                            aria-checked={active}
                            title={c.label}
                            onClick={() => setEnvColor(c.value)}
                            className={cn(
                              'inline-flex h-7 items-center gap-1.5 rounded-full border px-2.5 text-caption transition-colors focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring',
                              active
                                ? 'border-foreground/40 bg-accent font-medium text-foreground'
                                : 'border-border/80 bg-card text-muted-foreground hover:text-foreground',
                            )}
                          >
                            <span className={cn('size-2 rounded-full', c.dot)} aria-hidden />
                            {c.label}
                          </button>
                        )
                      })}
                    </div>
                  ) : null}
                </div>
              </Field>
            </FieldGroup>

            <div className="flex flex-wrap items-center gap-2">
              <Button type="submit" size="sm" disabled={busy || (!nameChanged && !envChanged)}>
                {updateOrg.isPending ? <Spinner data-icon="inline-start" /> : null}
                Save changes
              </Button>
              {envLabel.trim() ? (
                <Button
                  type="button"
                  variant="ghost"
                  size="sm"
                  disabled={busy}
                  onClick={() => setEnvLabel('')}
                >
                  Clear badge
                </Button>
              ) : null}
            </div>
          </form>
        ) : null}
      </Panel>

      {isAdmin ? (
        <Panel title="Organization logo" description="Used as favicon and on sign-in.">
          <ImagePicker
            currentUrl={org?.logo_url}
            pending={uploadLogo.isPending || removeLogo.isPending || updateOrg.isPending}
            onUpload={(payload) => uploadLogo.mutate(payload)}
            onSetUrl={(logo_url) => updateOrg.mutate({ logo_url })}
            onRemove={() => removeLogo.mutate()}
            removeLabel="Reset to Hoplet mark"
          />
        </Panel>
      ) : null}

      <Panel
        title="MCP agent config policy"
        description={isAdmin ? 'Applies immediately.' : undefined}
      >
        <div className="flex flex-wrap items-center justify-between gap-3">
          <p className="text-body text-muted-foreground">
            {currentPolicy === 'deny'
              ? 'All MCP and non-interactive config changes are blocked.'
              : 'Destructive operations always require human approval.'}
            {!isAdmin ? ' Admin role required to change.' : ''}
          </p>
          {isAdmin ? (
            <div className="flex flex-wrap items-center gap-2" role="group" aria-label="MCP apply policy">
              {(['allow', 'approval', 'deny'] as const).map((mode) => {
                const active = currentPolicy === mode
                return (
                  <Button
                    key={mode}
                    type="button"
                    size="sm"
                    aria-pressed={active}
                    variant={active ? 'default' : 'outline'}
                    disabled={updateMcpPolicy.isPending}
                    onClick={() => updateMcpPolicy.mutate(mode)}
                  >
                    {MCP_POLICY_LABELS[mode]}
                  </Button>
                )
              })}
            </div>
          ) : (
            <Badge variant="solid" color="gray" size="compact">
              {MCP_POLICY_LABELS[currentPolicy] ?? currentPolicy}
            </Badge>
          )}
        </div>
      </Panel>

      {isAdmin ? (
        <Panel title="Server snapshots" flush>
          <div className="divide-y divide-border/80 text-body">
            <div className="px-4 py-3 text-muted-foreground">
              Portable archives stream directly to local disk via Hoplet Desktop or the CLI.
              {!isOwner ? ' Owner role is required to export or restore; Admins can inspect.' : ''}
            </div>
            <div className="flex flex-wrap items-center justify-between gap-3 px-4 py-3">
              <div className="min-w-0">
                <div className="font-medium text-foreground">Hoplet Desktop</div>
                <div className="text-caption text-muted-foreground">
                  Encrypted exports, dry-run inspection, cross-server restore, and local reminders.
                </div>
              </div>
              <span className="shrink-0 rounded-md border border-border/80 bg-surface/60 px-2.5 py-1 text-caption font-medium text-foreground">
                Settings / Backup
              </span>
            </div>
            <div className="space-y-2 px-4 py-3">
              <div className="font-medium text-foreground">Hoplet CLI</div>
              <p className="text-caption text-muted-foreground">
                Set <code className="font-mono">HOPLET_SNAPSHOT_PASSPHRASE</code> in your shell to encrypt the archive.
              </p>
              <CommandPill
                command={snapshotCommand}
                label="Copy snapshot download command"
                className="w-full sm:w-full"
              />
              <div className="flex flex-wrap items-center gap-x-4 gap-y-1 text-caption text-muted-foreground">
                <span>
                  Inspect: <code className="font-mono text-foreground">hoplet snapshot inspect &lt;file&gt;</code>
                </span>
                <span>
                  Restore: <code className="font-mono text-foreground">hoplet snapshot restore &lt;file&gt;</code>
                </span>
              </div>
            </div>
          </div>
        </Panel>
      ) : null}
    </Page>
  )
}
