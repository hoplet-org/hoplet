import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import { createFileRoute } from '@tanstack/react-router'
import { Check, Tag } from 'lucide-react'
import { useEffect, useState, type FormEvent } from 'react'
import { api, unwrap, type Schemas } from '@/api/client'
import { mcpPolicyQuery, meQuery, setupStatusQuery } from '@/api/queries'
import { CopyButton } from '@/components/app/copy-button'
import { ImagePicker } from '@/components/app/image-picker'
import { OrgMark } from '@rig/ui/app/logo'
import { Page, Panel } from '@rig/ui/app/page'
import { Badge } from '@rig/ui/badge'
import { Field, FieldGroup, FieldLabel } from '@rig/ui/field'
import { Input } from '@rig/ui/input'
import { Button } from '@/components/ui/button'
import { Spinner } from '@/components/ui/spinner'
import { hasRole } from '@/lib/nav'
import {
  ACCENT_PRESETS,
  ENV_COLORS,
  isEnvBadgeColor,
  type AccentPreset,
  type EnvBadgeColor,
} from '@/lib/preferences'
import { useTheme } from '@/lib/theme'
import { cn } from '@rig/ui/lib/utils'

const snapshotCommand =
  'RIG_SNAPSHOT_PASSPHRASE="${RIG_SNAPSHOT_PASSPHRASE:?Set a snapshot passphrase}" rig snapshot download'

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
  const { resolved } = useTheme()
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
  const currentAccent = ACCENT_PRESETS.find((p) => p.value === (org?.accent_color ?? 'emerald')) ?? ACCENT_PRESETS[0]
  const currentAccentSwatch = resolved === 'dark' ? currentAccent.swatchDark : currentAccent.swatchLight
  const currentPolicy = mcpPolicy.data?.mcp_apply ?? 'approval'
  const orgEnvColor: EnvBadgeColor = isEnvBadgeColor(org?.env_color) ? org.env_color : 'emerald'

  return (
    <Page title="General">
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
                <span className="truncate text-[15px] font-semibold text-foreground">
                  {(isAdmin ? name.trim() : org?.name) || org?.name || 'Organization'}
                </span>
                {(isAdmin ? envLabel.trim() : org?.env_label) ? (
                  <Badge variant="solid" color={isAdmin ? envColor : orgEnvColor} size="compact">
                    {isAdmin ? envLabel.trim() : org?.env_label}
                  </Badge>
                ) : null}
              </div>
              <p className="text-[12px] text-muted-foreground">
                {isAdmin ? 'Sidebar & sign-in preview' : 'Admin role required to edit organization settings.'}
              </p>
            </div>
          </div>
          <span className="font-mono text-[11.5px] text-muted-foreground">/{org?.slug}</span>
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
                              'inline-flex h-7 items-center gap-1.5 rounded-full border px-2.5 text-[12px] transition-colors focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring',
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
                  onClick={() => {
                    setEnvLabel('')
                    if (org?.env_label) {
                      updateOrg.mutate({ env_label: '', env_color: '' })
                    }
                  }}
                >
                  Clear badge
                </Button>
              ) : null}
            </div>
          </form>
        ) : (
          <dl className="mt-4 grid gap-x-6 gap-y-2.5 text-[13px] sm:grid-cols-[11rem_1fr]">
            <dt className="text-muted-foreground">Brand accent</dt>
            <dd className="inline-flex flex-wrap items-center gap-2 text-foreground">
              <span
                className="size-3.5 shrink-0 rounded-full ring-1 ring-border/60"
                style={{ backgroundColor: currentAccentSwatch }}
                aria-hidden
              />
              <span>{currentAccent.label}</span>
              <span className="text-[12px] text-muted-foreground">· override in Account settings</span>
            </dd>
          </dl>
        )}
      </Panel>

      {isAdmin ? (
        <>
          <Panel title="Organization logo" description="Used as favicon and on sign-in.">
            <ImagePicker
              currentUrl={org?.logo_url}
              pending={uploadLogo.isPending || removeLogo.isPending || updateOrg.isPending}
              onUpload={(payload) => uploadLogo.mutate(payload)}
              onSetUrl={(logo_url) => updateOrg.mutate({ logo_url })}
              onRemove={() => removeLogo.mutate()}
              removeLabel="Reset to Rig mark"
            />
          </Panel>

          <Panel
            title="Brand accent color"
            description="Org default. Members can override in Account settings."
          >
            <div className="flex flex-wrap gap-2" role="group" aria-label="Brand accent color">
              {ACCENT_PRESETS.map((preset) => {
                const active = (org?.accent_color ?? 'emerald') === preset.value
                const swatch = resolved === 'dark' ? preset.swatchDark : preset.swatchLight
                return (
                  <button
                    key={preset.value}
                    type="button"
                    disabled={updateOrg.isPending}
                    aria-pressed={active}
                    onClick={() => updateOrg.mutate({ accent_color: preset.value as AccentPreset })}
                    className={cn(
                      'inline-flex items-center gap-2 rounded-full border px-3 py-1.5 text-left transition-colors focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring',
                      active
                        ? 'border-primary bg-primary/[0.08] text-foreground shadow-[0_0_0_1px_var(--primary)]'
                        : 'border-border/80 bg-card text-foreground hover:bg-hover',
                    )}
                  >
                    <span
                      className="grid size-4 shrink-0 place-items-center rounded-full shadow-xs"
                      style={{ backgroundColor: swatch }}
                      aria-hidden
                    >
                      {active ? <Check className="size-2.5 text-white mix-blend-difference" /> : null}
                    </span>
                    <span className="text-[13px] font-medium">{preset.label}</span>
                  </button>
                )
              })}
            </div>
          </Panel>
        </>
      ) : null}

      <Panel title="MCP agent config policy">
        <div className="flex flex-wrap items-center justify-between gap-3">
          <p className="text-[13px] text-muted-foreground">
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
          <div className="divide-y divide-border/80 text-[13px]">
            <div className="px-4 py-3 text-muted-foreground">
              Portable archives stream directly to local disk via Rig Desktop or the CLI.
              {!isOwner ? ' Owner role is required to export or restore; Admins can inspect.' : ''}
            </div>
            <div className="flex flex-wrap items-center justify-between gap-3 px-4 py-3">
              <div className="min-w-0">
                <div className="font-medium text-foreground">Rig Desktop</div>
                <div className="text-[12px] text-muted-foreground">
                  Encrypted exports, dry-run inspection, cross-server restore, and local reminders.
                </div>
              </div>
              <span className="shrink-0 rounded-md border border-border/80 bg-surface/60 px-2.5 py-1 font-mono text-[12px] text-foreground">
                Settings &rarr; Backup
              </span>
            </div>
            <div className="space-y-2 px-4 py-3">
              <div className="font-medium text-foreground">Rig CLI</div>
              <p className="text-xs text-muted-foreground">
                Set <code>RIG_SNAPSHOT_PASSPHRASE</code> in your shell to encrypt the archive.
              </p>
              <div className="flex min-w-0 items-start justify-between gap-2 rounded-lg border border-border/80 bg-surface/60 px-3 py-1.5 sm:items-center">
                <code className="min-w-0 flex-1 break-words font-mono text-[12px] leading-snug text-foreground [overflow-wrap:anywhere]">
                  {snapshotCommand}
                </code>
                <span className="shrink-0">
                  <CopyButton
                    value={snapshotCommand}
                    label="Copy snapshot download command"
                  />
                </span>
              </div>
              <div className="flex flex-wrap items-center gap-x-4 gap-y-1 text-[12px] text-muted-foreground">
                <span>
                  Inspect: <code className="font-mono text-foreground">rig snapshot inspect &lt;file&gt;</code>
                </span>
                <span>
                  Restore: <code className="font-mono text-foreground">rig snapshot restore &lt;file&gt;</code>
                </span>
              </div>
            </div>
          </div>
        </Panel>
      ) : null}
    </Page>
  )
}
