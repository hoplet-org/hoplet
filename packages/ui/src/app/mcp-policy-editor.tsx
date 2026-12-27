import { useId, useState, type ReactNode } from 'react'
import { Button } from '../components/button'
import { Checkbox } from '../components/checkbox'
import { Dialog, DialogBody, DialogContent, DialogFooter, DialogHeader, DialogTitle } from '../components/dialog'
import { Input } from '../components/input'
import { Select, SelectContent, SelectItem, SelectTrigger } from '../components/select'
import {
  MCP_APPROVAL_RULES,
  MCP_CAPABILITIES,
  MCP_ENVIRONMENTS,
  MCP_PRESETS,
  MCP_SENSITIVE_ACTIONS,
  applyPreset,
  defaultPolicy,
  expiryFromDays,
  isCapabilityGrantable,
  isPresetGrantable,
  isSensitiveActionReachable,
  normalizePolicy,
  policyError,
  toggleCapability,
  type McpApprovalRule,
  type McpPolicyRole,
  type McpScopePolicy,
} from '../lib/mcp-policy'
import { cn } from '../lib/utils'

export interface McpPolicyProject {
  id: string
  name: string
}

interface McpPolicyEditorProps {
  value: McpScopePolicy | null
  onChange: (policy: McpScopePolicy) => void
  /** `undefined` while loading. */
  projects: readonly McpPolicyProject[] | undefined
  projectsError?: string
  maxRole: McpPolicyRole
  disabled?: boolean
}

function Group({ legend, children }: { legend: string; children: ReactNode }) {
  return (
    <fieldset className="min-w-0 space-y-2">
      <legend className="mb-2 text-caption font-medium text-muted-foreground">{legend}</legend>
      {children}
    </fieldset>
  )
}

function CheckRow({
  label,
  hint,
  checked,
  disabled,
  onChange,
}: {
  label: string
  hint?: string
  checked: boolean
  disabled?: boolean
  onChange: (checked: boolean) => void
}) {
  const id = useId()
  return (
    <div className="flex min-h-8 items-center gap-2.5">
      <Checkbox id={id} checked={checked} disabled={disabled} onCheckedChange={onChange} />
      <label htmlFor={id} className={cn('min-w-0 truncate text-body text-foreground', disabled && 'opacity-60')}>
        {label}
      </label>
      {hint ? <span className="shrink-0 text-caption text-muted-foreground">{hint}</span> : null}
    </div>
  )
}

/** Preset picker plus, for Custom, the full permission profile. Controlled. */
export function McpPolicyEditor({
  value,
  onChange,
  projects,
  projectsError,
  maxRole,
  disabled = false,
}: McpPolicyEditorProps) {
  const name = useId()
  const custom = value?.preset === 'custom'

  function setPreset(id: McpScopePolicy['preset']) {
    onChange(applyPreset(value ?? defaultPolicy('observer'), id))
  }

  return (
    <div className="space-y-5">
      <Group legend="Access">
        <div className="space-y-2">
          {MCP_PRESETS.map((preset) => {
            const checked = value?.preset === preset.id
            const grantable = isPresetGrantable(preset.id, maxRole)
            return (
              <label
                key={preset.id}
                className={cn(
                  'flex items-start gap-3 rounded-lg p-3 shadow-[0_0_0_1px_var(--border)] has-[:focus-visible]:ring-2 has-[:focus-visible]:ring-[color:var(--focus-ring)]',
                  checked ? 'bg-tint shadow-[0_0_0_1.5px_var(--foreground)]' : 'hover:bg-hover',
                  disabled || !grantable ? 'cursor-not-allowed opacity-60' : 'cursor-pointer',
                )}
              >
                <input
                  type="radio"
                  name={name}
                  className="mt-0.5 size-4 shrink-0 accent-[var(--foreground)] outline-none"
                  checked={checked}
                  disabled={disabled || !grantable}
                  onChange={() => setPreset(preset.id)}
                />
                <span className="min-w-0 flex-1">
                  <span className="block text-body font-medium text-foreground">{preset.label}</span>
                  <span className="mt-0.5 block text-caption leading-snug text-muted-foreground">
                    {grantable ? preset.description : 'Needs a higher role than yours.'}
                  </span>
                </span>
              </label>
            )
          })}
        </div>
      </Group>

      {value ? (
        <>
          <Group legend="Projects">
            <Select
              size="compact"
              value={value.project_ids === null ? 'all' : 'selected'}
              disabled={disabled || value.preset === 'project_developer'}
              onValueChange={(v) => onChange({ ...value, project_ids: v === 'all' ? null : [] })}
            >
              <SelectTrigger aria-label="Project scope" className="w-48" />
              <SelectContent>
                <SelectItem index={0} value="all">
                  All projects
                </SelectItem>
                <SelectItem index={1} value="selected">
                  Chosen projects
                </SelectItem>
              </SelectContent>
            </Select>
            {value.project_ids !== null ? (
              projectsError ? (
                <p role="alert" className="text-caption text-fail-text">
                  {projectsError}
                </p>
              ) : !projects ? (
                <p className="text-caption text-muted-foreground">Loading projects…</p>
              ) : projects.length === 0 ? (
                <p className="text-caption text-muted-foreground">No projects yet.</p>
              ) : (
                <div className="max-h-44 overflow-y-auto rounded-lg px-1 py-1">
                  {projects.map((project) => (
                    <CheckRow
                      key={project.id}
                      label={project.name}
                      disabled={disabled}
                      checked={value.project_ids!.includes(project.id)}
                      onChange={(on) =>
                        onChange({
                          ...value,
                          project_ids: on
                            ? [...value.project_ids!, project.id]
                            : value.project_ids!.filter((id) => id !== project.id),
                        })
                      }
                    />
                  ))}
                </div>
              )
            ) : null}
          </Group>

          {custom ? (
            <>
              <Group legend="Environments">
                <div className="flex flex-wrap gap-x-5 px-1">
                  {MCP_ENVIRONMENTS.map((env) => (
                    <CheckRow
                      key={env.id}
                      label={env.label}
                      disabled={disabled}
                      checked={value.environments.includes(env.id)}
                      onChange={(on) =>
                        onChange({
                          ...value,
                          environments: MCP_ENVIRONMENTS.map((e) => e.id).filter((id) =>
                            id === env.id ? on : value.environments.includes(id),
                          ),
                        })
                      }
                    />
                  ))}
                </div>
              </Group>

              <Group legend="Permissions">
                <div className="grid gap-x-4 px-1 sm:grid-cols-2">
                  {MCP_CAPABILITIES.map((cap) => {
                    const grantable = isCapabilityGrantable(cap.id, maxRole)
                    const checked = value.capabilities.includes(cap.id)
                    return (
                      <CheckRow
                        key={cap.id}
                        label={cap.label}
                        hint={grantable ? undefined : cap.role === 'admin' ? 'Admin' : 'Developer'}
                        // A granted permission above your role can still be removed.
                        disabled={disabled || (!grantable && !checked)}
                        checked={checked}
                        onChange={(on) => onChange(toggleCapability(value, cap.id, on))}
                      />
                    )
                  })}
                </div>
              </Group>

              <Group legend="Sensitive actions">
                <div className="divide-y divide-border/80 px-1">
                  {MCP_SENSITIVE_ACTIONS.map((action) => {
                    const reachable = isSensitiveActionReachable(value, action.id)
                    return (
                      <div key={action.id} className="flex items-center justify-between gap-3 py-1.5">
                        <span className={cn('min-w-0 text-body text-foreground', !reachable && 'opacity-60')}>
                          {action.label}
                        </span>
                        <Select
                          size="compact"
                          value={reachable ? value.approvals[action.id] : 'block'}
                          disabled={disabled || !reachable}
                          onValueChange={(v) =>
                            onChange({
                              ...value,
                              approvals: { ...value.approvals, [action.id]: v as McpApprovalRule },
                            })
                          }
                        >
                          <SelectTrigger aria-label={action.label} className="w-32 shrink-0" />
                          <SelectContent>
                            {MCP_APPROVAL_RULES.map((rule, index) => (
                              <SelectItem key={rule.value} index={index} value={rule.value}>
                                {rule.label}
                              </SelectItem>
                            ))}
                          </SelectContent>
                        </Select>
                      </div>
                    )
                  })}
                </div>
              </Group>
            </>
          ) : null}

          <Group legend="Limits">
            <div className="divide-y divide-border/80 px-1">
              {value.capabilities.includes('previews:manage') ? (
                <>
                  <NumberRow
                    label="Previews at once"
                    min={1}
                    step={1}
                    disabled={disabled}
                    value={value.max_previews}
                    onChange={(max_previews) => onChange({ ...value, max_previews })}
                  />
                  <NumberRow
                    label="Total preview memory (MB)"
                    min={64}
                    step={64}
                    disabled={disabled}
                    value={value.preview_ram_limit_mb}
                    onChange={(preview_ram_limit_mb) => onChange({ ...value, preview_ram_limit_mb })}
                  />
                </>
              ) : null}
              <ExpiryRow value={value} onChange={onChange} disabled={disabled} />
            </div>
          </Group>
        </>
      ) : null}
    </div>
  )
}

function NumberRow({
  label,
  value,
  onChange,
  ...props
}: {
  label: string
  value: number | null
  onChange: (value: number | null) => void
  min: number
  step: number
  disabled: boolean
}) {
  return (
    <label className="flex items-center justify-between gap-3 py-1.5 text-body text-foreground">
      <span className="min-w-0">{label}</span>
      <Input
        size="compact"
        type="number"
        inputMode="numeric"
        placeholder="Default"
        className="w-32 shrink-0 tabular-nums"
        value={value ?? ''}
        onChange={(e) => onChange(e.target.value === '' ? null : Number(e.target.value))}
        {...props}
      />
    </label>
  )
}

function ExpiryRow({
  value,
  onChange,
  disabled,
}: {
  value: McpScopePolicy
  onChange: (policy: McpScopePolicy) => void
  disabled: boolean
}) {
  // An expiry already on the connection is kept until another choice replaces it.
  const [initial] = useState(value.expires_at)
  const [choice, setChoice] = useState(initial ? 'current' : 'never')
  return (
    <div className="flex items-center justify-between gap-3 py-1.5">
      <span className="min-w-0 text-body text-foreground">Access expires</span>
      <Select
        size="compact"
        value={value.expires_at === null ? 'never' : choice}
        disabled={disabled}
        onValueChange={(v) => {
          setChoice(v)
          onChange({
            ...value,
            expires_at: v === 'never' ? null : v === 'current' ? initial : expiryFromDays(Number(v)),
          })
        }}
      >
        <SelectTrigger aria-label="Access expires" className="w-32 shrink-0" />
        <SelectContent>
          <SelectItem index={0} value="never">
            Never
          </SelectItem>
          <SelectItem index={1} value="7">
            In 7 days
          </SelectItem>
          <SelectItem index={2} value="30">
            In 30 days
          </SelectItem>
          {initial ? (
            <SelectItem index={3} value="current">
              {new Date(initial).toLocaleDateString()}
            </SelectItem>
          ) : null}
        </SelectContent>
      </Select>
    </div>
  )
}

interface McpPolicyDialogProps extends Omit<McpPolicyEditorProps, 'value' | 'onChange' | 'disabled'> {
  open: boolean
  onOpenChange: (open: boolean) => void
  connectionName: string
  /** The connection's saved policy; `null` for one that only has a role. */
  policy: McpScopePolicy | null
  /** Rejects with the message to show; the dialog stays open. */
  onSave: (policy: McpScopePolicy) => Promise<unknown>
}

/** Edits a live connection. Changes apply to its next request. */
export function McpPolicyDialog({
  open,
  onOpenChange,
  connectionName,
  policy,
  onSave,
  ...editor
}: McpPolicyDialogProps) {
  return (
    <Dialog open={open} onOpenChange={onOpenChange}>
      <DialogContent size="lg" className="flex max-h-[85dvh] flex-col">
        <DialogHeader>
          <DialogTitle className="[overflow-wrap:anywhere]">Access for {connectionName}</DialogTitle>
        </DialogHeader>
        {open ? (
          <PolicyForm policy={policy} onSave={onSave} onClose={() => onOpenChange(false)} {...editor} />
        ) : null}
      </DialogContent>
    </Dialog>
  )
}

function PolicyForm({
  policy,
  onSave,
  onClose,
  ...editor
}: Pick<McpPolicyDialogProps, 'policy' | 'onSave' | 'projects' | 'projectsError' | 'maxRole'> & {
  onClose: () => void
}) {
  const [draft, setDraft] = useState(() => (policy ? normalizePolicy(policy) : null))
  const [saving, setSaving] = useState(false)
  const [error, setError] = useState('')
  const invalid = draft ? policyError(draft, editor.maxRole) : 'Choose an access level.'

  async function save() {
    if (!draft || invalid) return
    setSaving(true)
    setError('')
    try {
      await onSave(draft)
      onClose()
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e))
    } finally {
      setSaving(false)
    }
  }

  return (
    <>
      <DialogBody className="-mx-1 px-1 py-1">
        <McpPolicyEditor value={draft} onChange={setDraft} disabled={saving} {...editor} />
      </DialogBody>
      <p aria-live="polite" className={cn('mt-3 text-caption', error ? 'text-fail-text' : 'text-muted-foreground')}>
        {error || (draft ? invalid : null) || 'Applies to the next request.'}
      </p>
      <DialogFooter className="mt-3">
        <Button type="button" variant="secondary" disabled={saving} onClick={onClose}>
          Cancel
        </Button>
        <Button type="button" loading={saving} disabled={Boolean(invalid)} onClick={() => void save()}>
          Save
        </Button>
      </DialogFooter>
    </>
  )
}
