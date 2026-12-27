import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import { Link, createFileRoute } from '@tanstack/react-router'
import { Bell, Pencil, Plus, Send, ShieldAlert, ShieldCheck, Trash2 } from 'lucide-react'
import { useMemo, useState, type FormEvent } from 'react'
import { toast } from '@hoplet/ui/toast'
import { disableApprovalChannel, getApprovalChannel, saveApprovalChannel } from '@/api/approvals'
import { api, unwrap, type Schemas } from '@/api/client'
import { alertChannelsQuery, membersQuery, meQuery } from '@/api/queries'
import { AutomationWebhooksSection } from '@/components/app/automation-webhooks-section'
import { SecretRevealDialog } from '@/components/app/secret-reveal'
import { ApprovalChannelDialog } from '@hoplet/ui/app/approvals'
import { Page, Panel } from '@hoplet/ui/app/page'
import { EmptyState, ErrorState } from '@/components/app/state'
import { Badge } from '@hoplet/ui/badge'
import { CheckboxGroup, CheckboxItem } from '@hoplet/ui/checkbox-group'
import { ConfirmDialog } from '@hoplet/ui/confirm-dialog'
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from '@hoplet/ui/dialog'
import { Field, FieldDescription, FieldGroup, FieldLabel, FieldLegend } from '@hoplet/ui/field'
import { Input } from '@hoplet/ui/input'
import { KeyReveal } from '@hoplet/ui/key-reveal'
import { Switch } from '@hoplet/ui/switch'
import { Tooltip } from '@hoplet/ui/tooltip'
import { Button, buttonVariants } from '@/components/ui/button'
import { Skeleton } from '@/components/ui/skeleton'
import { Spinner } from '@/components/ui/spinner'
import { timeAgo } from '@/lib/format'
import { hasRole } from '@/lib/nav'

type Channel = Schemas['AlertChannel']
type AlertEvent = Schemas['AlertEvent']

const EVENTS: { value: AlertEvent; label: string; hint: string }[] = [
  { value: 'deploy_failed', label: 'Deploy failed', hint: 'A deployment did not go live' },
  { value: 'app_crashed', label: 'App crashed', hint: 'The container died and was restarted' },
  { value: 'app_down', label: 'App down', hint: 'The container stopped and stayed stopped' },
  { value: 'backup_failed', label: 'Backup failed', hint: 'A database backup did not finish' },
  { value: 'disk_low', label: 'Disk low', hint: 'Under 5 GB or 10% free on the data disk' },
]
const ALL_EVENTS = EVENTS.map((e) => e.value)

export const Route = createFileRoute('/_app/settings/alerts')({
  staticData: { crumb: 'Alerts' },
  loader: ({ context }) => {
    const me = context.queryClient.getQueryData(meQuery.queryKey)
    if (!me || !hasRole(me.role, 'admin')) return
    void context.queryClient.prefetchQuery(alertChannelsQuery)
  },
  component: AlertsPage,
})

function AlertsPage() {
  const me = useQuery(meQuery).data
  const isAdmin = me ? hasRole(me.role, 'admin') : false
  const channels = useQuery({ ...alertChannelsQuery, enabled: isAdmin })
  const [creating, setCreating] = useState(false)
  const [created, setCreated] = useState<Schemas['CreatedAlertChannel'] | null>(null)
  const [editing, setEditing] = useState<Channel | null>(null)
  const [removing, setRemoving] = useState<Channel | null>(null)
  const [approvalsFor, setApprovalsFor] = useState<Channel | null>(null)
  const members = useQuery({ ...membersQuery, enabled: isAdmin && approvalsFor !== null })

  if (!isAdmin) {
    return (
      <Page title="Alerts">
        <EmptyState
          icon={ShieldAlert}
          title="Admin access required"
          action={
            <Link to="/" className={buttonVariants({ variant: 'outline', size: 'sm' })}>
              Go to overview
            </Link>
          }
        >
          Ask an admin or owner to view or manage alert channels.
        </EmptyState>
      </Page>
    )
  }

  const newButton = (
    <Button onClick={() => setCreating(true)}>
      <Plus data-icon="inline-start" />
      New channel
    </Button>
  )

  return (
    <Page
      title="Alerts"
      className="max-w-3xl"
      actions={channels.data?.length ? newButton : undefined}
    >
      {channels.isPending ? (
        <Panel>
          <div className="space-y-2">
            {Array.from({ length: 2 }, (_, i) => (
              <Skeleton key={i} className="h-14" />
            ))}
          </div>
        </Panel>
      ) : channels.isError ? (
        <ErrorState error={channels.error} onRetry={() => void channels.refetch()} />
      ) : channels.data.length === 0 ? (
        <EmptyState icon={Bell} title="No alert channels" action={newButton}>
          Add a webhook to get notified on failed deploys, crashes, failed backups, or low disk space.
        </EmptyState>
      ) : (
        <Panel flush>
          <ul className="divide-y divide-border/80">
            {channels.data.map((c) => (
              <ChannelRow
                key={c.id}
                channel={c}
                onEdit={() => setEditing(c)}
                onRemove={() => setRemoving(c)}
                onApprovals={() => setApprovalsFor(c)}
              />
            ))}
          </ul>
        </Panel>
      )}

      <AutomationWebhooksSection />

      <CreateChannelDialog open={creating} onOpenChange={setCreating} onCreated={setCreated} />
      {approvalsFor && (
        <ApprovalChannelDialog
          channelName={approvalsFor.name}
          members={(members.data ?? [])
            .filter((m) => hasRole(m.role, 'admin'))
            .map((m) => ({ user_id: m.user_id, label: m.name || m.email }))}
          load={() => getApprovalChannel(approvalsFor.id)}
          save={(input) => saveApprovalChannel(approvalsFor.id, input)}
          disable={() => disableApprovalChannel(approvalsFor.id)}
          onClose={() => setApprovalsFor(null)}
        />
      )}
      {editing && <EditChannelDialog channel={editing} onClose={() => setEditing(null)} />}
      <SecretDialog created={created} onClose={() => setCreated(null)} />
      <RemoveDialog channel={removing} onClose={() => setRemoving(null)} />
    </Page>
  )
}

function useUpdateChannel(id: string) {
  const queryClient = useQueryClient()
  return useMutation({
    mutationFn: (body: Schemas['UpdateAlertChannelRequest']) =>
      unwrap(api.PATCH('/api/v1/alerts/channels/{id}', { params: { path: { id } }, body })),
    onSuccess: (updated) => {
      queryClient.setQueryData(alertChannelsQuery.queryKey, (old) =>
        old?.map((c) => (c.id === updated.id ? updated : c)),
      )
    },
  })
}

function ChannelRow({
  channel,
  onEdit,
  onRemove,
  onApprovals,
}: {
  channel: Channel
  onEdit: () => void
  onRemove: () => void
  onApprovals: () => void
}) {
  const queryClient = useQueryClient()
  const update = useUpdateChannel(channel.id)
  const test = useMutation({
    mutationFn: () =>
      unwrap(api.POST('/api/v1/alerts/channels/{id}/test', { params: { path: { id: channel.id } } })),
    onSuccess: async (result) => {
      if (result.ok) toast.success(`Test alert sent to ${channel.name}`)
      else toast.error(`${channel.name} did not accept the test alert`, { description: result.error ?? undefined })
      await queryClient.invalidateQueries({ queryKey: alertChannelsQuery.queryKey })
    },
  })
  const labels = EVENTS.filter((e) => channel.events.includes(e.value)).map((e) => e.label)
  const lastAttemptAt = channel.last_attempt_at ?? (channel.last_error ? channel.last_sent_at : null)
  const deliverySummary = channel.last_error
    ? [
        lastAttemptAt ? `last attempt ${timeAgo(lastAttemptAt)} (failed)` : 'last attempt failed',
        channel.last_sent_at && channel.last_sent_at !== lastAttemptAt
          ? `last delivered ${timeAgo(channel.last_sent_at)}`
          : null,
      ]
        .filter(Boolean)
        .join(' · ')
    : channel.last_sent_at
      ? `last delivered ${timeAgo(channel.last_sent_at)}`
      : channel.last_attempt_at
        ? `last attempt ${timeAgo(channel.last_attempt_at)}`
        : 'no deliveries yet'

  return (
    <li className="flex flex-col gap-3 px-4 py-3.5 sm:flex-row sm:items-center">
      <div className="min-w-0 flex-1 space-y-1">
        <div className="flex flex-wrap items-center gap-2">
          <span className="truncate font-medium text-foreground">{channel.name}</span>
          <Badge variant="solid" color="gray" size="compact" className="font-mono text-muted-foreground">
            {channel.url_host}
          </Badge>
          {!channel.enabled ? (
            <Badge variant="solid" color="amber" size="compact">
              Paused
            </Badge>
          ) : null}
        </div>
        <p className="text-caption text-muted-foreground tabular-nums">
          {labels.length === EVENTS.length ? 'All events' : labels.join(', ')}
          {' · '}
          {deliverySummary}
        </p>
        {channel.last_error ? (
          <p className="text-caption break-words text-fail" role="status">
            Last attempt failed: {channel.last_error}
          </p>
        ) : null}
      </div>
      <div className="flex shrink-0 items-center gap-3">
        <Switch
          checked={channel.enabled}
          disabled={update.isPending}
          onToggle={() => update.mutate({ enabled: !channel.enabled })}
          aria-label={`Send alerts to ${channel.name}`}
        />
        <div className="flex items-center gap-1.5 border-l border-border/80 pl-3">
          <Tooltip
            content={
              channel.enabled
                ? 'Send a test alert now'
                : 'Send a test alert (runs even while automatic alerts are paused)'
            }
          >
            <Button
              variant="outline"
              size="sm"
              aria-label={`Send test alert to ${channel.name}`}
              disabled={test.isPending}
              onClick={() => test.mutate()}
            >
              {test.isPending ? <Spinner data-icon="inline-start" /> : <Send data-icon="inline-start" />}
              Test
            </Button>
          </Tooltip>
          <Tooltip content="Approval buttons">
            <Button
              variant="ghost"
              size="icon-sm"
              aria-label={`Approval buttons for ${channel.name}`}
              onClick={onApprovals}
            >
              <ShieldCheck />
            </Button>
          </Tooltip>
          <Button variant="ghost" size="icon-sm" aria-label={`Edit ${channel.name}`} onClick={onEdit}>
            <Pencil />
          </Button>
          <Button
            variant="ghost"
            size="icon-sm"
            className="text-muted-foreground hover:bg-destructive-light hover:text-fail focus-visible:text-fail"
            aria-label={`Remove ${channel.name}`}
            onClick={onRemove}
          >
            <Trash2 />
          </Button>
        </div>
      </div>
    </li>
  )
}

function CreateChannelDialog({
  open,
  onOpenChange,
  onCreated,
}: {
  open: boolean
  onOpenChange: (open: boolean) => void
  onCreated: (c: Schemas['CreatedAlertChannel']) => void
}) {
  const queryClient = useQueryClient()
  const [events, setEvents] = useState<AlertEvent[]>(ALL_EVENTS)

  const checkedIndices = useMemo(() => {
    const s = new Set<number>()
    EVENTS.forEach((ev, idx) => {
      if (events.includes(ev.value)) s.add(idx)
    })
    return s
  }, [events])

  const create = useMutation({
    mutationFn: (body: Schemas['CreateAlertChannelRequest']) =>
      unwrap(api.POST('/api/v1/alerts/channels', { body })),
    onSuccess: async (result) => {
      onOpenChange(false)
      setEvents(ALL_EVENTS)
      onCreated(result)
      await queryClient.invalidateQueries({ queryKey: alertChannelsQuery.queryKey })
    },
  })

  function submit(e: FormEvent<HTMLFormElement>) {
    e.preventDefault()
    const form = new FormData(e.currentTarget)
    create.mutate({
      name: String(form.get('name') ?? ''),
      url: String(form.get('url') ?? '').trim(),
      events: EVENTS.map((x) => x.value).filter((v) => events.includes(v)),
    })
  }

  function toggle(value: AlertEvent) {
    setEvents((prev) => (prev.includes(value) ? prev.filter((v) => v !== value) : [...prev, value]))
  }

  return (
    <Dialog open={open} onOpenChange={onOpenChange}>
      <DialogContent size="lg">
        <form onSubmit={submit} className="contents">
          <DialogHeader>
            <DialogTitle>New alert channel</DialogTitle>
            <DialogDescription>Hoplet sends a signed JSON POST to this webhook URL.</DialogDescription>
          </DialogHeader>
          <FieldGroup>
            <Field>
              <FieldLabel htmlFor="alert-name">Name</FieldLabel>
              <Input id="alert-name" name="name" required maxLength={60} placeholder="Ops channel" autoFocus autoComplete="off" />
            </Field>
            <Field>
              <FieldLabel htmlFor="alert-url">Webhook URL</FieldLabel>
              <Input
                id="alert-url"
                name="url"
                type="url"
                required
                maxLength={2048}
                placeholder="https://hooks.slack.com/services/…"
                autoComplete="off"
                spellCheck={false}
              />
              <FieldDescription>Encrypted at rest; only the hostname is shown later.</FieldDescription>
            </Field>
            <fieldset className="grid gap-2">
              <FieldLegend variant="label" className="text-body font-medium text-foreground">
                Events
              </FieldLegend>
              <CheckboxGroup checkedIndices={checkedIndices} size="compact">
                {EVENTS.map((ev, index) => (
                  <CheckboxItem
                    key={ev.value}
                    index={index}
                    label={`${ev.label} — ${ev.hint}`}
                    checked={events.includes(ev.value)}
                    onToggle={() => toggle(ev.value)}
                  />
                ))}
              </CheckboxGroup>
            </fieldset>
          </FieldGroup>
          <DialogFooter>
            <Button type="button" variant="outline" onClick={() => onOpenChange(false)}>
              Cancel
            </Button>
            <Button type="submit" disabled={create.isPending || events.length === 0}>
              {create.isPending ? <Spinner data-icon="inline-start" /> : null}
              Add channel
            </Button>
          </DialogFooter>
        </form>
      </DialogContent>
    </Dialog>
  )
}

function EditChannelDialog({ channel, onClose }: { channel: Channel; onClose: () => void }) {
  const [name, setName] = useState(channel.name)
  const [events, setEvents] = useState<AlertEvent[]>(channel.events)
  const update = useUpdateChannel(channel.id)

  const checkedIndices = useMemo(() => {
    const s = new Set<number>()
    EVENTS.forEach((ev, idx) => {
      if (events.includes(ev.value)) s.add(idx)
    })
    return s
  }, [events])

  function toggle(value: AlertEvent) {
    setEvents((prev) => (prev.includes(value) ? prev.filter((v) => v !== value) : [...prev, value]))
  }

  function submit(e: FormEvent<HTMLFormElement>) {
    e.preventDefault()
    if (!name.trim() || events.length === 0) return
    update.mutate(
      {
        name: name.trim(),
        events: EVENTS.map((x) => x.value).filter((v) => events.includes(v)),
      },
      {
        onSuccess: () => {
          toast.success('Alert channel updated')
          onClose()
        },
      },
    )
  }

  return (
    <Dialog open onOpenChange={(open) => (open ? undefined : onClose())}>
      <DialogContent size="lg">
        <form onSubmit={submit} className="contents">
          <DialogHeader>
            <DialogTitle>Edit alert channel</DialogTitle>
          </DialogHeader>
          <FieldGroup>
            <Field>
              <FieldLabel htmlFor="edit-alert-name">Name</FieldLabel>
              <Input
                id="edit-alert-name"
                value={name}
                onChange={(e) => setName(e.target.value)}
                required
                maxLength={60}
                autoFocus
                autoComplete="off"
              />
            </Field>
            <Field>
              <FieldLabel>Destination</FieldLabel>
              <div className="rounded-lg border border-border/80 bg-surface/60 px-3 py-2 font-mono text-caption text-muted-foreground">
                {channel.url_host}
              </div>
              <FieldDescription>
                Webhook URLs cannot be changed in place. To replace the destination, add a new channel and remove this
                one.
              </FieldDescription>
            </Field>
            <fieldset className="grid gap-2">
              <FieldLegend variant="label" className="text-body font-medium text-foreground">
                Events
              </FieldLegend>
              <CheckboxGroup checkedIndices={checkedIndices} size="compact">
                {EVENTS.map((ev, index) => (
                  <CheckboxItem
                    key={ev.value}
                    index={index}
                    label={`${ev.label} — ${ev.hint}`}
                    checked={events.includes(ev.value)}
                    onToggle={() => toggle(ev.value)}
                  />
                ))}
              </CheckboxGroup>
            </fieldset>
          </FieldGroup>
          <DialogFooter>
            <Button type="button" variant="outline" onClick={onClose}>
              Cancel
            </Button>
            <Button type="submit" disabled={update.isPending || !name.trim() || events.length === 0}>
              {update.isPending ? <Spinner data-icon="inline-start" /> : null}
              Save changes
            </Button>
          </DialogFooter>
        </form>
      </DialogContent>
    </Dialog>
  )
}

function SecretDialog({ created, onClose }: { created: Schemas['CreatedAlertChannel'] | null; onClose: () => void }) {
  return (
    <SecretRevealDialog
      open={created !== null}
      size="sm"
      title="Channel added"
      description={
        <>
          Alerts to “{created?.channel.name}” include <code className="font-mono">x-hoplet-signature: sha256=…</code>.
          Shown once.
        </>
      }
      onDone={onClose}
    >
      <KeyReveal
        key={created?.signing_secret}
        label="Signing secret"
        value={created?.signing_secret ?? ''}
        defaultRevealed
      />
    </SecretRevealDialog>
  )
}

function RemoveDialog({ channel, onClose }: { channel: Channel | null; onClose: () => void }) {
  const queryClient = useQueryClient()
  const remove = useMutation({
    mutationFn: (id: string) => unwrap(api.DELETE('/api/v1/alerts/channels/{id}', { params: { path: { id } } })),
    meta: { quietError: true, success: 'Alert channel removed' },
    onSuccess: async () => {
      await queryClient.invalidateQueries({ queryKey: alertChannelsQuery.queryKey })
    },
  })
  // Keeps the text in place while the dialog closes.
  const [shown, setShown] = useState(channel)
  if (channel && channel !== shown) setShown(channel)

  return (
    <ConfirmDialog
      open={channel !== null}
      onOpenChange={(open) => (open ? undefined : onClose())}
      title={`Remove “${shown?.name ?? ''}”?`}
      description="Hoplet will stop sending alerts to this destination."
      target={shown?.url_host}
      confirmLabel="Remove channel"
      onConfirm={async () => {
        if (channel) await remove.mutateAsync(channel.id)
      }}
    />
  )
}
