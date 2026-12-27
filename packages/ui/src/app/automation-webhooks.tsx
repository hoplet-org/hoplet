import { History, Pencil, Plus, RefreshCw, Send, Trash2, Webhook as WebhookIcon, X } from 'lucide-react'
import { useCallback, useEffect, useState, type FormEvent, type ReactNode } from 'react'
import { Badge } from '../components/badge'
import { Banner, BannerAction, BannerActions, BannerDescription, BannerTitle } from '../components/banner'
import { Button } from '../components/button'
import { CheckboxGroup, CheckboxItem } from '../components/checkbox-group'
import { ConfirmDialog } from '../components/confirm-dialog'
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from '../components/dialog'
import { Field, FieldDescription, FieldGroup, FieldLabel } from '../components/field'
import { Input } from '../components/input'
import { KeyReveal } from '../components/key-reveal'
import { Select, SelectContent, SelectItem, SelectTrigger } from '../components/select'
import { Switch } from '../components/switch'
import { Table, TableBody, TableCell, TableHead, TableHeader, TableRow } from '../components/table'
import { toast } from '../components/toast'
import { Tooltip } from '../components/tooltip'
import { Panel } from './page'
import { EmptyState, Status } from './state'

// Wire types of `/api/v1/webhooks` (crates/hoplet-api/src/webhooks.rs).

export type WebhookEventName =
  | 'app.crashed'
  | 'app.oom_killed'
  | 'app.healthcheck_failed'
  | 'deploy.failed'
  | 'backup.failed'
  | 'plan.approval_requested'
  | 'disk.threshold_exceeded'

export type WebhookKind = 'json' | 'github'
export type GithubDispatchMode = 'repository_dispatch' | 'workflow_dispatch'

export interface GithubWebhookTarget {
  mode: GithubDispatchMode
  repository?: string | null
  workflow?: string | null
  ref?: string | null
}

export interface WebhookFilter {
  project_ids?: string[]
  app_ids?: string[]
  environments?: string[]
}

export interface WebhookInfo {
  id: string
  name: string
  kind: WebhookKind
  url_host?: string | null
  header_names: string[]
  github?: GithubWebhookTarget | null
  events: WebhookEventName[]
  filter: WebhookFilter
  cooldown_seconds: number
  max_per_hour: number
  enabled: boolean
  last_attempt_at?: string | null
  last_success_at?: string | null
  last_error?: string | null
  created_at: string
}

export interface CreateWebhookInput {
  name: string
  kind: WebhookKind
  url?: string
  headers?: { name: string; value: string }[]
  github?: GithubWebhookTarget
  events: WebhookEventName[]
  filter: WebhookFilter
  cooldown_seconds: number
  max_per_hour: number
}

/** Fields left out are unchanged. */
export type UpdateWebhookInput = Partial<Omit<CreateWebhookInput, 'kind'>> & { enabled?: boolean }

export interface WebhookDeliveryInfo {
  id: string
  event_id: string
  event_type: string
  status: 'pending' | 'delivered' | 'failed'
  attempts: number
  response_status?: number | null
  error?: string | null
  next_attempt_at?: string | null
  created_at: string
  finished_at?: string | null
}

/** What the screen needs from the app around it. Every call rejects with a readable error. */
export interface WebhookActions {
  create: (input: CreateWebhookInput) => Promise<{ webhook: WebhookInfo; signing_secret?: string | null }>
  update: (id: string, input: UpdateWebhookInput) => Promise<unknown>
  remove: (id: string) => Promise<unknown>
  test: (id: string) => Promise<WebhookDeliveryInfo>
  deliveries: (id: string) => Promise<WebhookDeliveryInfo[]>
}

export interface WebhookProjectOption {
  id: string
  name: string
}

export interface WebhookAppOption {
  id: string
  name: string
  project_name: string
}

const EVENTS: { value: WebhookEventName; label: string }[] = [
  { value: 'app.crashed', label: 'App crashed' },
  { value: 'app.oom_killed', label: 'App out of memory' },
  { value: 'app.healthcheck_failed', label: 'Health check failed' },
  { value: 'deploy.failed', label: 'Deploy failed' },
  { value: 'backup.failed', label: 'Backup failed' },
  { value: 'plan.approval_requested', label: 'Approval requested' },
  { value: 'disk.threshold_exceeded', label: 'Disk low' },
]

const ENVIRONMENTS = [
  { value: 'production', label: 'Production' },
  { value: 'staging', label: 'Staging' },
  { value: 'preview', label: 'Preview' },
]

const DISPATCH_MODES: { value: GithubDispatchMode; label: string }[] = [
  { value: 'repository_dispatch', label: 'repository_dispatch' },
  { value: 'workflow_dispatch', label: 'workflow_dispatch' },
]

const HEADER_CLASS = 'text-body font-medium text-foreground'

function message(e: unknown): string {
  return e instanceof Error ? e.message : String(e)
}

function count(n: number, noun: string): string {
  return `${n} ${noun}${n === 1 ? '' : 's'}`
}

function eventLabel(type: string): string {
  if (type === 'webhook.test') return 'Test event'
  return EVENTS.find((e) => e.value === type)?.label ?? type
}

function eventsSummary(events: WebhookEventName[]): string {
  if (events.length === EVENTS.length) return 'All events'
  return events.map(eventLabel).join(', ')
}

function filterSummary({ project_ids = [], app_ids = [], environments = [] }: WebhookFilter): string {
  const parts = [
    project_ids.length ? count(project_ids.length, 'project') : null,
    app_ids.length ? count(app_ids.length, 'app') : null,
    ...environments,
  ].filter(Boolean)
  return parts.length ? parts.join(', ') : 'All apps'
}

function cooldownLabel(seconds: number): string {
  if (seconds % 3600 === 0) return `${seconds / 3600} h`
  if (seconds % 60 === 0) return `${seconds / 60} min`
  return `${seconds} s`
}

function destination(w: WebhookInfo): string {
  if (w.kind === 'json') return w.url_host ?? 'JSON'
  return w.github?.repository || "App's repository"
}

/** Outbound event webhooks, shared by the dashboard and Hoplet Desktop. Admins only. */
export function AutomationWebhooks({
  webhooks,
  error,
  onRetry,
  projects,
  apps,
  actions,
  onChanged,
  timeAgo,
}: {
  /** `undefined` while loading. */
  webhooks: WebhookInfo[] | undefined
  error?: string | null
  onRetry: () => void
  projects: WebhookProjectOption[]
  apps: WebhookAppOption[]
  actions: WebhookActions
  /** Refetch the list. */
  onChanged: () => void
  timeAgo: (iso: string) => string
}) {
  const [editing, setEditing] = useState<WebhookInfo | 'new' | null>(null)
  const [logsFor, setLogsFor] = useState<WebhookInfo | null>(null)
  const [removing, setRemoving] = useState<WebhookInfo | null>(null)
  const [created, setCreated] = useState<{ name: string; secret: string } | null>(null)

  if (error && !webhooks) {
    return (
      <Banner role="alert" status="error" contrast="high" size="compact">
        <BannerTitle>Could not load automation webhooks</BannerTitle>
        <BannerDescription>{error}</BannerDescription>
        <BannerActions>
          <BannerAction onClick={onRetry}>Retry</BannerAction>
        </BannerActions>
      </Banner>
    )
  }

  return (
    <>
      <Panel
        flush
        title={
          <span className="tabular-nums">Automation webhooks{webhooks ? ` (${webhooks.length})` : ''}</span>
        }
        actions={
          <Button size="sm" variant="tertiary" leadingIcon={Plus} disabled={!webhooks} onClick={() => setEditing('new')}>
            Add webhook
          </Button>
        }
      >
        {!webhooks ? (
          <div role="status" aria-label="Loading" className="space-y-2 p-4">
            <div className="h-10 animate-pulse rounded-md bg-muted" />
            <div className="h-10 animate-pulse rounded-md bg-muted" />
          </div>
        ) : webhooks.length === 0 ? (
          <EmptyState icon={WebhookIcon} title="No automation webhooks">
            Wake an agent or a CI workflow when an app crashes or a deploy fails.
          </EmptyState>
        ) : (
          <ul className="divide-y divide-border/80">
            {webhooks.map((w) => (
              <WebhookRow
                key={w.id}
                webhook={w}
                actions={actions}
                onChanged={onChanged}
                timeAgo={timeAgo}
                onEdit={() => setEditing(w)}
                onLogs={() => setLogsFor(w)}
                onRemove={() => setRemoving(w)}
              />
            ))}
          </ul>
        )}
      </Panel>

      {editing ? (
        <WebhookDialog
          webhook={editing === 'new' ? null : editing}
          projects={projects}
          apps={apps}
          actions={actions}
          onClose={() => setEditing(null)}
          onSaved={(secret) => {
            setEditing(null)
            if (secret) setCreated(secret)
            onChanged()
          }}
        />
      ) : null}

      {logsFor ? (
        <DeliveriesDialog webhook={logsFor} actions={actions} timeAgo={timeAgo} onClose={() => setLogsFor(null)} />
      ) : null}

      <Dialog open={created !== null} dismissible={false} onOpenChange={() => undefined}>
        <DialogContent size="sm" showCloseButton={false}>
          <DialogHeader>
            <DialogTitle>Webhook added</DialogTitle>
            <DialogDescription>
              Requests to “{created?.name}” are signed in <code className="font-mono">X-Hoplet-Signature-256</code>. The
              secret is shown once.
            </DialogDescription>
          </DialogHeader>
          <KeyReveal
            key={created?.secret}
            label="Signing secret"
            value={created?.secret ?? ''}
            defaultRevealed
            wrap
            onCopy={() => toast.success('Copied signing secret')}
          />
          <DialogFooter>
            <Button onClick={() => setCreated(null)}>Done</Button>
          </DialogFooter>
        </DialogContent>
      </Dialog>

      <ConfirmDialog
        open={removing !== null}
        onOpenChange={(open) => (open ? undefined : setRemoving(null))}
        title={`Remove “${removing?.name ?? ''}”?`}
        description="Pending deliveries and the delivery log are deleted."
        target={removing ? destination(removing) : undefined}
        confirmLabel="Remove webhook"
        onConfirm={async () => {
          if (!removing) return
          await actions.remove(removing.id)
          toast.success('Webhook removed')
          onChanged()
        }}
      />
    </>
  )
}

function WebhookRow({
  webhook: w,
  actions,
  onChanged,
  timeAgo,
  onEdit,
  onLogs,
  onRemove,
}: {
  webhook: WebhookInfo
  actions: WebhookActions
  onChanged: () => void
  timeAgo: (iso: string) => string
  onEdit: () => void
  onLogs: () => void
  onRemove: () => void
}) {
  const [toggling, setToggling] = useState(false)
  const [testing, setTesting] = useState(false)

  async function toggle() {
    setToggling(true)
    try {
      await actions.update(w.id, { enabled: !w.enabled })
    } catch (e) {
      toast.error(`Could not ${w.enabled ? 'pause' : 'resume'} ${w.name}`, { description: message(e) })
    } finally {
      setToggling(false)
      onChanged()
    }
  }

  async function test() {
    setTesting(true)
    try {
      const delivery = await actions.test(w.id)
      if (delivery.status === 'delivered') toast.success(`Test event delivered to ${w.name}`)
      else if (delivery.status === 'pending') toast.success(`Test event queued for ${w.name}`)
      else toast.error(`Test event to ${w.name} failed`, { description: delivery.error ?? undefined })
    } catch (e) {
      toast.error(`Test event to ${w.name} failed`, { description: message(e) })
    } finally {
      setTesting(false)
      onChanged()
    }
  }

  return (
    <li className="flex flex-col gap-3 px-4 py-3.5 sm:flex-row sm:items-center">
      <div className="min-w-0 flex-1 space-y-1">
        <div className="flex min-w-0 flex-wrap items-center gap-2">
          <span className="truncate font-medium text-foreground">{w.name}</span>
          {w.kind === 'github' ? (
            <Badge variant="solid" color="gray" size="compact">
              GitHub
            </Badge>
          ) : null}
          <Badge variant="solid" color="gray" size="compact" className="max-w-full font-mono text-muted-foreground">
            {destination(w)}
          </Badge>
          {!w.enabled ? (
            <Badge variant="solid" color="amber" size="compact">
              Paused
            </Badge>
          ) : null}
        </div>
        <p className="text-caption text-muted-foreground tabular-nums">
          {eventsSummary(w.events)} · {filterSummary(w.filter)} · {cooldownLabel(w.cooldown_seconds)} cooldown ·{' '}
          {w.max_per_hour}/h max ·{' '}
          {w.last_success_at
            ? `delivered ${timeAgo(w.last_success_at)}`
            : w.last_attempt_at
              ? `tried ${timeAgo(w.last_attempt_at)}`
              : 'no deliveries yet'}
        </p>
        {w.last_error ? (
          <p className="text-caption break-words text-fail-text" role="status">
            Last attempt failed: {w.last_error}
          </p>
        ) : null}
      </div>
      <div className="flex shrink-0 items-center gap-3">
        <Switch
          checked={w.enabled}
          disabled={toggling}
          onToggle={() => void toggle()}
          aria-label={`Send events to ${w.name}`}
        />
        <div className="flex items-center gap-1.5 border-l border-border/80 pl-3">
          <Button
            size="sm"
            variant="tertiary"
            leadingIcon={Send}
            loading={testing}
            disabled={testing}
            aria-label={`Send test event to ${w.name}`}
            onClick={() => void test()}
          >
            Test
          </Button>
          <Tooltip content="Delivery log">
            <Button size="icon-sm" variant="ghost" aria-label={`Delivery log of ${w.name}`} onClick={onLogs}>
              <History />
            </Button>
          </Tooltip>
          <Tooltip content="Edit">
            <Button size="icon-sm" variant="ghost" aria-label={`Edit ${w.name}`} onClick={onEdit}>
              <Pencil />
            </Button>
          </Tooltip>
          <Tooltip content="Remove">
            <Button
              size="icon-sm"
              variant="ghost"
              className="text-muted-foreground hover:bg-destructive-light hover:text-fail-text"
              aria-label={`Remove ${w.name}`}
              onClick={onRemove}
            >
              <Trash2 />
            </Button>
          </Tooltip>
        </div>
      </div>
    </li>
  )
}

function CheckList<T extends string>({
  label,
  options,
  selected,
  onChange,
  children,
}: {
  label: string
  options: { value: T; label: string }[]
  selected: T[]
  onChange: (next: T[]) => void
  children?: ReactNode
}) {
  const checked = new Set<number>()
  options.forEach((o, i) => {
    if (selected.includes(o.value)) checked.add(i)
  })
  return (
    <fieldset className="grid min-w-0 gap-2">
      <legend className={HEADER_CLASS}>{label}</legend>
      <div className="max-h-52 overflow-y-auto">
        <CheckboxGroup checkedIndices={checked} size="compact" aria-label={label}>
          {options.map((o, index) => (
            <CheckboxItem
              key={o.value}
              index={index}
              label={o.label}
              checked={selected.includes(o.value)}
              onToggle={() =>
                onChange(selected.includes(o.value) ? selected.filter((v) => v !== o.value) : [...selected, o.value])
              }
            />
          ))}
        </CheckboxGroup>
      </div>
      {children}
    </fieldset>
  )
}

/** Options plus any saved id that no longer exists, so it can still be unticked. */
function withMissing(options: { value: string; label: string }[], saved: string[], noun: string) {
  const known = new Set(options.map((o) => o.value))
  return [
    ...options,
    ...saved.filter((id) => !known.has(id)).map((id) => ({ value: id, label: `Removed ${noun} (${id.slice(-6)})` })),
  ]
}

function WebhookDialog({
  webhook,
  projects,
  apps,
  actions,
  onClose,
  onSaved,
}: {
  /** `null` creates one. */
  webhook: WebhookInfo | null
  projects: WebhookProjectOption[]
  apps: WebhookAppOption[]
  actions: WebhookActions
  onClose: () => void
  onSaved: (secret: { name: string; secret: string } | null) => void
}) {
  const [name, setName] = useState(webhook?.name ?? '')
  const [kind, setKind] = useState<WebhookKind>(webhook?.kind ?? 'json')
  const [url, setUrl] = useState('')
  // `null` keeps the saved headers, which are never sent back.
  const [headers, setHeaders] = useState<{ name: string; value: string }[] | null>(
    webhook?.header_names.length ? null : [],
  )
  const [mode, setMode] = useState<GithubDispatchMode>(webhook?.github?.mode ?? 'repository_dispatch')
  const [repository, setRepository] = useState(webhook?.github?.repository ?? '')
  const [workflow, setWorkflow] = useState(webhook?.github?.workflow ?? '')
  const [gitRef, setGitRef] = useState(webhook?.github?.ref ?? '')
  const [events, setEvents] = useState<WebhookEventName[]>(
    webhook?.events ?? ['app.crashed', 'deploy.failed', 'backup.failed'],
  )
  const [environments, setEnvironments] = useState<string[]>(webhook?.filter.environments ?? [])
  const [projectIds, setProjectIds] = useState<string[]>(webhook?.filter.project_ids ?? [])
  const [appIds, setAppIds] = useState<string[]>(webhook?.filter.app_ids ?? [])
  const [cooldown, setCooldown] = useState(String((webhook?.cooldown_seconds ?? 300) / 60))
  const [maxPerHour, setMaxPerHour] = useState(String(webhook?.max_per_hour ?? 12))
  const [saving, setSaving] = useState(false)

  const projectOptions = withMissing(
    projects.map((p) => ({ value: p.id, label: p.name })),
    webhook?.filter.project_ids ?? [],
    'project',
  )
  const appOptions = withMissing(
    apps.map((a) => ({ value: a.id, label: `${a.project_name}/${a.name}` })),
    webhook?.filter.app_ids ?? [],
    'app',
  )

  async function submit(e: FormEvent) {
    e.preventDefault()
    if (events.length === 0) return
    const input = {
      name: name.trim(),
      events: EVENTS.map((x) => x.value).filter((v) => events.includes(v)),
      filter: { project_ids: projectIds, app_ids: appIds, environments },
      cooldown_seconds: Math.round(Number(cooldown) * 60),
      max_per_hour: Number(maxPerHour),
      ...(kind === 'github'
        ? {
            github: {
              mode,
              repository: repository.trim() || null,
              workflow: mode === 'workflow_dispatch' ? workflow.trim() : null,
              ref: mode === 'workflow_dispatch' ? gitRef.trim() || null : null,
            },
          }
        : {
            ...(url.trim() ? { url: url.trim() } : {}),
            ...(headers ? { headers: headers.filter((h) => h.name.trim()) } : {}),
          }),
    }
    setSaving(true)
    try {
      if (webhook) {
        await actions.update(webhook.id, input)
        toast.success('Webhook saved')
        onSaved(null)
      } else {
        const result = await actions.create({ ...input, kind })
        if (result.signing_secret) onSaved({ name: result.webhook.name, secret: result.signing_secret })
        else {
          toast.success('Webhook added')
          onSaved(null)
        }
      }
    } catch (error) {
      toast.error('Could not save the webhook', { description: message(error) })
    } finally {
      setSaving(false)
    }
  }

  return (
    <Dialog open onOpenChange={(open) => (open || saving ? undefined : onClose())}>
      <DialogContent size="lg">
        <form onSubmit={(e) => void submit(e)} className="contents">
          <DialogHeader>
            <DialogTitle>{webhook ? 'Edit webhook' : 'New webhook'}</DialogTitle>
          </DialogHeader>
          <FieldGroup>
            <Field>
              <FieldLabel htmlFor="webhook-name">Name</FieldLabel>
              <Input
                id="webhook-name"
                value={name}
                onChange={(e) => setName(e.target.value)}
                required
                maxLength={60}
                autoFocus
                autoComplete="off"
              />
            </Field>

            {webhook ? null : (
              <Field>
                <FieldLabel>Type</FieldLabel>
                <Select value={kind} onValueChange={(v) => setKind(v as WebhookKind)}>
                  <SelectTrigger aria-label="Type" className="w-full" />
                  <SelectContent>
                    <SelectItem index={0} value="json">
                      Signed JSON
                    </SelectItem>
                    <SelectItem index={1} value="github">
                      GitHub dispatch
                    </SelectItem>
                  </SelectContent>
                </Select>
              </Field>
            )}

            {kind === 'json' ? (
              <>
                <Field>
                  <FieldLabel htmlFor="webhook-url">URL</FieldLabel>
                  <Input
                    id="webhook-url"
                    type="url"
                    value={url}
                    onChange={(e) => setUrl(e.target.value)}
                    required={!webhook}
                    maxLength={2048}
                    placeholder={webhook?.url_host ? `Unchanged (${webhook.url_host})` : 'https://…'}
                    autoComplete="off"
                    spellCheck={false}
                  />
                  {webhook ? (
                    <FieldDescription>Only the path can change. For another host, add a new webhook.</FieldDescription>
                  ) : null}
                </Field>
                <fieldset className="grid gap-2">
                  <legend className={HEADER_CLASS}>Headers</legend>
                  {headers === null ? (
                    <div className="flex items-center justify-between gap-3">
                      <span className="min-w-0 truncate font-mono text-caption text-muted-foreground">
                        {webhook?.header_names.join(', ')}
                      </span>
                      <Button type="button" size="sm" variant="tertiary" onClick={() => setHeaders([])}>
                        Replace
                      </Button>
                    </div>
                  ) : (
                    <>
                      {headers.map((h, i) => (
                        <div key={i} className="flex items-center gap-2">
                          <Input
                            aria-label={`Header ${i + 1} name`}
                            placeholder="Authorization"
                            value={h.name}
                            onChange={(e) =>
                              setHeaders(headers.map((x, j) => (j === i ? { ...x, name: e.target.value } : x)))
                            }
                            autoComplete="off"
                            spellCheck={false}
                          />
                          <Input
                            aria-label={`Header ${i + 1} value`}
                            type="password"
                            placeholder="Value"
                            value={h.value}
                            onChange={(e) =>
                              setHeaders(headers.map((x, j) => (j === i ? { ...x, value: e.target.value } : x)))
                            }
                            required={Boolean(h.name.trim())}
                            autoComplete="off"
                          />
                          <Button
                            type="button"
                            size="icon-sm"
                            variant="ghost"
                            aria-label={`Remove header ${i + 1}`}
                            onClick={() => setHeaders(headers.filter((_, j) => j !== i))}
                          >
                            <X />
                          </Button>
                        </div>
                      ))}
                      <div>
                        <Button
                          type="button"
                          size="sm"
                          variant="ghost"
                          leadingIcon={Plus}
                          onClick={() => setHeaders([...headers, { name: '', value: '' }])}
                        >
                          Add header
                        </Button>
                      </div>
                    </>
                  )}
                </fieldset>
              </>
            ) : (
              <>
                <Field>
                  <FieldLabel>Dispatch</FieldLabel>
                  <Select value={mode} onValueChange={(v) => setMode(v as GithubDispatchMode)}>
                    <SelectTrigger aria-label="Dispatch" className="w-full" />
                    <SelectContent>
                      {DISPATCH_MODES.map((m, index) => (
                        <SelectItem key={m.value} index={index} value={m.value}>
                          {m.label}
                        </SelectItem>
                      ))}
                    </SelectContent>
                  </Select>
                  <FieldDescription>
                    {mode === 'repository_dispatch'
                      ? 'The GitHub App needs “Contents: write”.'
                      : 'The GitHub App needs “Actions: write”. The workflow gets a hoplet_event input.'}
                  </FieldDescription>
                </Field>
                <Field>
                  <FieldLabel htmlFor="webhook-repository">Repository</FieldLabel>
                  <Input
                    id="webhook-repository"
                    value={repository}
                    onChange={(e) => setRepository(e.target.value)}
                    placeholder="owner/name"
                    pattern="[^/\s]+/[^/\s]+"
                    autoComplete="off"
                    spellCheck={false}
                  />
                  <FieldDescription>Blank uses the repository the failing app deploys from.</FieldDescription>
                </Field>
                {mode === 'workflow_dispatch' ? (
                  <div className="grid gap-4 sm:grid-cols-2">
                    <Field>
                      <FieldLabel htmlFor="webhook-workflow">Workflow file</FieldLabel>
                      <Input
                        id="webhook-workflow"
                        value={workflow}
                        onChange={(e) => setWorkflow(e.target.value)}
                        required
                        placeholder="triage.yml"
                        pattern="[A-Za-z0-9_\-][A-Za-z0-9_.\-]*"
                        autoComplete="off"
                        spellCheck={false}
                      />
                    </Field>
                    <Field>
                      <FieldLabel htmlFor="webhook-ref">Branch or tag</FieldLabel>
                      <Input
                        id="webhook-ref"
                        value={gitRef}
                        onChange={(e) => setGitRef(e.target.value)}
                        placeholder="main"
                        autoComplete="off"
                        spellCheck={false}
                      />
                    </Field>
                  </div>
                ) : null}
              </>
            )}

            <CheckList label="Events" options={EVENTS} selected={events} onChange={setEvents} />

            <CheckList label="Environments" options={ENVIRONMENTS} selected={environments} onChange={setEnvironments}>
              <FieldDescription>
                Nothing ticked means everything. Disk events ignore these filters.
              </FieldDescription>
            </CheckList>
            {projectOptions.length ? (
              <CheckList label="Projects" options={projectOptions} selected={projectIds} onChange={setProjectIds} />
            ) : null}
            {appOptions.length ? (
              <CheckList label="Apps" options={appOptions} selected={appIds} onChange={setAppIds} />
            ) : null}

            <div className="grid gap-4 sm:grid-cols-2">
              <Field>
                <FieldLabel htmlFor="webhook-cooldown">Cooldown (minutes)</FieldLabel>
                <Input
                  id="webhook-cooldown"
                  type="number"
                  min={1}
                  max={1440}
                  step="any"
                  required
                  value={cooldown}
                  onChange={(e) => setCooldown(e.target.value)}
                />
                <FieldDescription>Per app and event.</FieldDescription>
              </Field>
              <Field>
                <FieldLabel htmlFor="webhook-max">Maximum per hour</FieldLabel>
                <Input
                  id="webhook-max"
                  type="number"
                  min={1}
                  max={60}
                  step={1}
                  required
                  value={maxPerHour}
                  onChange={(e) => setMaxPerHour(e.target.value)}
                />
              </Field>
            </div>
          </FieldGroup>
          <DialogFooter>
            <Button type="button" variant="ghost" disabled={saving} onClick={onClose}>
              Cancel
            </Button>
            <Button type="submit" loading={saving} disabled={saving || !name.trim() || events.length === 0}>
              {webhook ? 'Save changes' : 'Add webhook'}
            </Button>
          </DialogFooter>
        </form>
      </DialogContent>
    </Dialog>
  )
}

const DELIVERY_STATUS = {
  pending: { tone: 'busy', label: 'Pending' },
  delivered: { tone: 'ok', label: 'Delivered' },
  failed: { tone: 'fail', label: 'Failed' },
} as const

function DeliveriesDialog({
  webhook,
  actions,
  timeAgo,
  onClose,
}: {
  webhook: WebhookInfo
  actions: WebhookActions
  timeAgo: (iso: string) => string
  onClose: () => void
}) {
  const [rows, setRows] = useState<WebhookDeliveryInfo[] | null>(null)
  const [error, setError] = useState<string | null>(null)
  const [loading, setLoading] = useState(false)
  const { deliveries } = actions

  const load = useCallback(async () => {
    setLoading(true)
    try {
      setRows(await deliveries(webhook.id))
      setError(null)
    } catch (e) {
      setError(message(e))
    } finally {
      setLoading(false)
    }
  }, [deliveries, webhook.id])

  useEffect(() => void load(), [load])

  const pending = rows?.some((d) => d.status === 'pending') ?? false
  useEffect(() => {
    if (!pending) return
    const timer = setInterval(() => void load(), 3_000)
    return () => clearInterval(timer)
  }, [pending, load])

  return (
    <Dialog open onOpenChange={(open) => (open ? undefined : onClose())}>
      <DialogContent size="xl">
        <DialogHeader>
          <DialogTitle className="truncate">Delivery log: {webhook.name}</DialogTitle>
        </DialogHeader>
        {error ? (
          <p role="alert" className="text-body text-fail-text">
            {error}
          </p>
        ) : null}
        {rows === null ? (
          error ? null : (
            <div role="status" aria-label="Loading" className="h-24 animate-pulse rounded-md bg-muted" />
          )
        ) : rows.length === 0 ? (
          <EmptyState icon={History} title="No deliveries yet" />
        ) : (
          <div className="overflow-x-auto">
            <Table size="compact">
              <TableHeader>
                <TableRow>
                  <TableHead>Event</TableHead>
                  <TableHead>Status</TableHead>
                  <TableHead numeric>HTTP</TableHead>
                  <TableHead numeric>Attempts</TableHead>
                  <TableHead numeric>When</TableHead>
                </TableRow>
              </TableHeader>
              <TableBody>
                {rows.map((d, index) => (
                  <TableRow key={d.id} index={index}>
                    <TableCell>
                      <div title={d.event_id}>{eventLabel(d.event_type)}</div>
                      {d.error ? <div className="max-w-md text-caption break-words text-fail-text">{d.error}</div> : null}
                      {d.status === 'pending' && d.next_attempt_at ? (
                        <div className="text-caption text-muted-foreground tabular-nums">
                          Next attempt {new Date(d.next_attempt_at).toLocaleTimeString()}
                        </div>
                      ) : null}
                    </TableCell>
                    <TableCell>
                      <Status tone={DELIVERY_STATUS[d.status].tone} size="compact">
                        {DELIVERY_STATUS[d.status].label}
                      </Status>
                    </TableCell>
                    <TableCell numeric>{d.response_status ?? '—'}</TableCell>
                    <TableCell numeric>{d.attempts}</TableCell>
                    <TableCell numeric>
                      <span title={new Date(d.created_at).toLocaleString()}>{timeAgo(d.created_at)}</span>
                    </TableCell>
                  </TableRow>
                ))}
              </TableBody>
            </Table>
          </div>
        )}
        <DialogFooter>
          <Button variant="ghost" leadingIcon={RefreshCw} loading={loading} disabled={loading} onClick={() => void load()}>
            Refresh
          </Button>
          <Button onClick={onClose}>Close</Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  )
}
