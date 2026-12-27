import { Check, ShieldCheck, X } from 'lucide-react'
import { useEffect, useRef, useState, type FormEvent } from 'react'
import { Badge } from '../components/badge'
import { Banner, BannerAction, BannerActions, BannerDescription, BannerTitle } from '../components/banner'
import { Button } from '../components/button'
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
import { Select, SelectContent, SelectItem, SelectTrigger } from '../components/select'
import { toast } from '../components/toast'
import { copyText } from '../lib/clipboard'
import { cn } from '../lib/utils'
import { EmptyState } from './state'

// Wire types of `/api/v1/approvals` (crates/hoplet-api/src/approvals.rs).

export type ApprovalDecisionKind = 'approve' | 'reject'
export type ApprovalSource = 'web' | 'desktop' | 'slack' | 'discord' | 'webhook'
export type ApprovalStatus = 'pending' | 'approved' | 'rejected' | 'expired' | 'applied' | 'consumed'
export type ApprovalPlatform = 'slack' | 'discord' | 'webhook'

export interface ApprovalRequestInfo {
  plan_id: string
  project_id: string
  project_name: string
  status: ApprovalStatus
  requester: { name: string; origin: string; user_email?: string | null }
  summary: string
  changes?: { path: string; op: string; old?: unknown; new?: unknown }[]
  destructive_ops?: string[]
  warnings?: string[]
  budget: { guaranteed_high_bytes: number; available_bytes: number; worst_case_max_bytes: number }
  last_backup_at?: string | null
  last_offsite_backup_at?: string | null
  created_at: string
  expires_at: string
  approval_url?: string | null
  decision?: {
    decision: ApprovalDecisionKind
    source: ApprovalSource
    actor: string
    reason?: string | null
    decided_at: string
  } | null
}

export interface ApproverMapping {
  external_id: string
  user_id: string
}

export interface ApprovalChannelConfig {
  channel_id: string
  platform: ApprovalPlatform
  approvers?: ApproverMapping[]
  callback_url?: string | null
}

export interface ApprovalChannelInput {
  platform: ApprovalPlatform
  slack_signing_secret?: string
  discord_public_key?: string
  approvers: ApproverMapping[]
}

export const APPROVAL_EVENTS = ['plan.approval_requested', 'plan.approval_decided'] as const
export const MAX_DECISION_REASON = 500

const STATUS_BADGE: Record<ApprovalStatus, { label: string; color: 'amber' | 'emerald' | 'red' | 'gray' }> = {
  pending: { label: 'Pending', color: 'amber' },
  approved: { label: 'Approved', color: 'emerald' },
  applied: { label: 'Applied', color: 'emerald' },
  consumed: { label: 'Approval used', color: 'gray' },
  rejected: { label: 'Rejected', color: 'red' },
  expired: { label: 'Expired', color: 'gray' },
}

const SOURCE_LABEL: Record<ApprovalSource, string> = {
  web: 'Web',
  desktop: 'Desktop',
  slack: 'Slack',
  discord: 'Discord',
  webhook: 'webhook',
}

function message(e: unknown): string {
  return e instanceof Error ? e.message : String(e)
}

function formatRam(n: number): string {
  if (n >= 1024 ** 3) return `${(n / 1024 ** 3).toFixed(1)} GB`
  return `${Math.round(n / 1024 ** 2)} MB`
}

function when(iso: string): string {
  return new Date(iso).toLocaleString(undefined, {
    month: 'short',
    day: 'numeric',
    hour: '2-digit',
    minute: '2-digit',
  })
}

export function isAwaitingDecision(a: ApprovalRequestInfo): boolean {
  return a.status === 'pending' && new Date(a.expires_at).getTime() > Date.now()
}

/** One request: what was asked, what it touches, and the decision. */
export function ApprovalCard({
  approval,
  canDecide,
  onDecide,
}: {
  approval: ApprovalRequestInfo
  canDecide: boolean
  /** Rejects with a readable error. */
  onDecide: (decision: ApprovalDecisionKind, reason?: string) => Promise<unknown>
}) {
  const [reason, setReason] = useState('')
  const [busy, setBusy] = useState<ApprovalDecisionKind | null>(null)
  const [error, setError] = useState<string | null>(null)
  const [confirming, setConfirming] = useState(false)

  const destructive = approval.destructive_ops ?? []
  const warnings = approval.warnings ?? []
  const changes = approval.changes ?? []
  const pending = isAwaitingDecision(approval)
  const status =
    STATUS_BADGE[approval.status === 'pending' && !pending ? 'expired' : approval.status]
  const { decision, budget } = approval

  async function decide(kind: ApprovalDecisionKind) {
    await onDecide(kind, reason.trim() || undefined)
    toast.success(kind === 'approve' ? 'Request approved' : 'Request rejected')
  }

  async function run(kind: ApprovalDecisionKind) {
    setBusy(kind)
    setError(null)
    try {
      await decide(kind)
    } catch (e) {
      setError(message(e))
    } finally {
      setBusy(null)
    }
  }

  return (
    <article className="space-y-3 rounded-xl border border-border/80 bg-card p-4" aria-label={approval.summary}>
      <div className="flex flex-wrap items-center justify-between gap-2">
        <div className="flex min-w-0 flex-wrap items-center gap-2">
          <Badge variant="solid" color={status.color} size="compact">
            {status.label}
          </Badge>
          <span className="min-w-0 truncate text-body font-medium text-foreground">
            {approval.requester.name}
          </span>
          <span className="text-caption text-muted-foreground">
            {approval.project_name} · via {approval.requester.origin}
          </span>
        </div>
        <span className="text-caption text-muted-foreground tabular-nums">
          {pending ? `Expires ${when(approval.expires_at)}` : when(approval.created_at)}
        </span>
      </div>

      <p className="text-body text-foreground [overflow-wrap:anywhere]">{approval.summary}</p>

      {destructive.length > 0 ? (
        <Banner status="error" contrast="low" size="compact">
          <BannerTitle>Can overwrite or delete data ({destructive.length})</BannerTitle>
          <BannerDescription>
            <ul className="list-disc pl-4 font-mono text-caption [overflow-wrap:anywhere]">
              {destructive.map((op) => (
                <li key={op}>{op}</li>
              ))}
            </ul>
          </BannerDescription>
        </Banner>
      ) : null}

      {warnings.length > 0 ? (
        <Banner status="warning" contrast="low" size="compact">
          <BannerTitle>Warnings ({warnings.length})</BannerTitle>
          <BannerDescription>
            <ul className="list-disc pl-4 text-caption">
              {warnings.map((w) => (
                <li key={w}>{w}</li>
              ))}
            </ul>
          </BannerDescription>
        </Banner>
      ) : null}

      {changes.length > 0 ? (
        <ul
          aria-label="Changes"
          className="max-h-56 space-y-1 overflow-auto rounded-lg bg-surface/60 p-3 font-mono text-caption [overflow-wrap:anywhere]"
        >
          {changes.map((c, i) => (
            <li key={`${c.path}-${i}`} className="flex gap-2">
              <span
                className={cn(
                  'w-3 shrink-0 font-bold',
                  c.op === 'add' ? 'text-ok-text' : c.op === 'remove' ? 'text-fail' : 'text-warn-text',
                )}
              >
                {c.op === 'add' ? '+' : c.op === 'remove' ? '-' : '~'}
              </span>
              <span className="min-w-0">
                {c.path}
                {c.old != null ? <span className="text-muted-foreground line-through"> {JSON.stringify(c.old)}</span> : null}
                {c.new != null ? <span> → {JSON.stringify(c.new)}</span> : null}
              </span>
            </li>
          ))}
        </ul>
      ) : null}

      <dl className="flex flex-wrap gap-x-5 gap-y-1 text-caption text-muted-foreground tabular-nums">
        <Fact label="RAM guaranteed">
          {formatRam(budget.guaranteed_high_bytes)} / {formatRam(budget.available_bytes)}
        </Fact>
        <Fact label="Burst">{formatRam(budget.worst_case_max_bytes)}</Fact>
        <Fact label="Last backup">{approval.last_backup_at ? when(approval.last_backup_at) : 'None'}</Fact>
        <Fact label="Off-site">
          {approval.last_offsite_backup_at ? when(approval.last_offsite_backup_at) : 'None'}
        </Fact>
      </dl>

      {decision ? (
        <p className="border-t border-border/60 pt-3 text-caption text-muted-foreground [overflow-wrap:anywhere]">
          {decision.decision === 'approve' ? 'Approved' : 'Rejected'} by {decision.actor} via{' '}
          {SOURCE_LABEL[decision.source]} · {when(decision.decided_at)}
          {decision.reason ? <span className="mt-1 block text-foreground">{decision.reason}</span> : null}
        </p>
      ) : null}

      {pending && canDecide ? (
        <form
          className="flex flex-wrap items-center gap-2 border-t border-border/60 pt-3"
          // Enter in the reason field must not pick a decision.
          onSubmit={(e) => e.preventDefault()}
        >
          <Input
            size="compact"
            value={reason}
            onChange={(e) => setReason(e.target.value)}
            maxLength={MAX_DECISION_REASON}
            placeholder="Reason for the requester (optional)"
            aria-label="Reason"
            className="min-w-48 flex-1"
          />
          <Button
            type="button"
            variant="tertiary"
            size="compact"
            leadingIcon={X}
            loading={busy === 'reject'}
            disabled={busy !== null}
            onClick={() => void run('reject')}
          >
            Reject
          </Button>
          <Button
            type="button"
            variant={destructive.length > 0 ? 'destructive' : 'primary'}
            size="compact"
            leadingIcon={Check}
            loading={busy === 'approve'}
            disabled={busy !== null}
            onClick={() => (destructive.length > 0 ? setConfirming(true) : void run('approve'))}
          >
            Approve
          </Button>
        </form>
      ) : pending ? (
        <p className="text-caption text-muted-foreground">Admin role required to approve or reject.</p>
      ) : null}

      {error ? (
        <p role="alert" className="text-caption text-fail">
          {error}
        </p>
      ) : null}

      <ConfirmDialog
        open={confirming}
        onOpenChange={setConfirming}
        title="Approve destructive change?"
        description={`This lets the requester proceed with the following change. ${destructive.join(', ')}.`}
        confirmLabel="Approve"
        onConfirm={() => decide('approve')}
      />
    </article>
  )
}

function Fact({ label, children }: { label: string; children: React.ReactNode }) {
  return (
    <div className="flex items-baseline gap-1.5">
      <dt>{label}</dt>
      <dd className="font-medium text-foreground">{children}</dd>
    </div>
  )
}

/** Pending requests first. `focusId` comes from a deep link and is scrolled into view. */
export function ApprovalList({
  approvals,
  error,
  onRetry,
  canDecide,
  onDecide,
  focusId,
  loadOne,
}: {
  /** `undefined` while loading. */
  approvals: ApprovalRequestInfo[] | undefined
  error?: string | null
  onRetry: () => void
  canDecide: boolean
  onDecide: (planId: string, decision: ApprovalDecisionKind, reason?: string) => Promise<unknown>
  focusId?: string | null
  /** The list holds pending requests only; this fetches a linked one that was decided. */
  loadOne: (planId: string) => Promise<ApprovalRequestInfo>
}) {
  const focused = useRef<HTMLDivElement>(null)
  const listed = Boolean(focusId && approvals?.some((a) => a.plan_id === focusId))
  const missing = Boolean(focusId && approvals && !listed)
  const [linked, setLinked] = useState<{ id: string; approval: ApprovalRequestInfo | null }>()
  const loadRef = useRef(loadOne)
  loadRef.current = loadOne
  useEffect(() => {
    if (!missing || !focusId) return
    let live = true
    loadRef.current(focusId).then(
      (approval) => live && setLinked({ id: focusId, approval }),
      () => live && setLinked({ id: focusId, approval: null }),
    )
    return () => {
      live = false
    }
  }, [missing, focusId])
  const answer = missing && linked && linked.id === focusId ? linked : null
  const extra = answer?.approval ?? null
  const gone = answer !== null && !answer.approval
  const found = listed || Boolean(extra)
  useEffect(() => {
    if (found) focused.current?.scrollIntoView({ block: 'nearest' })
  }, [found, focusId])

  if (!approvals) {
    return error ? (
      <Banner role="alert" status="error" contrast="high" size="compact">
        <BannerTitle>Could not load approvals</BannerTitle>
        <BannerDescription>{error}</BannerDescription>
        <BannerActions>
          <BannerAction onClick={onRetry}>Retry</BannerAction>
        </BannerActions>
      </Banner>
    ) : (
      <div role="status" aria-label="Loading" className="space-y-2">
        <div className="h-32 animate-pulse rounded-xl bg-muted" />
      </div>
    )
  }

  const sorted = [...approvals, ...(extra ? [extra] : [])].sort(
    (a, b) =>
      Number(isAwaitingDecision(b)) - Number(isAwaitingDecision(a)) ||
      b.created_at.localeCompare(a.created_at),
  )

  return (
    <div className="space-y-3">
      {gone ? (
        <Banner status="warning" contrast="low" size="compact">
          <BannerTitle>Could not open that request</BannerTitle>
          <BannerDescription>It may belong to another server or no longer exist.</BannerDescription>
        </Banner>
      ) : null}
      {sorted.length === 0 ? (
        <EmptyState icon={ShieldCheck} title="No approval requests">
          {null}
        </EmptyState>
      ) : (
        sorted.map((a) => (
          <div
            key={a.plan_id}
            ref={a.plan_id === focusId ? focused : undefined}
            className={cn(a.plan_id === focusId && 'rounded-xl ring-2 ring-[color:var(--focus-ring)]')}
          >
            <ApprovalCard
              approval={a}
              canDecide={canDecide}
              onDecide={(decision, reason) => onDecide(a.plan_id, decision, reason)}
            />
          </div>
        ))
      )}
    </div>
  )
}

/** Shell prompt shown while something waits for a person. */
export function ApprovalPrompt({
  approvals,
  onReview,
}: {
  approvals: ApprovalRequestInfo[] | undefined
  onReview: (planId: string) => void
}) {
  const waiting = (approvals ?? []).filter(isAwaitingDecision)
  const first = waiting[0]
  if (!first) return null
  return (
    <Banner status="warning" contrast="low" size="compact">
      <BannerTitle>
        {waiting.length === 1 ? 'Approval needed' : `${waiting.length} approvals needed`}
      </BannerTitle>
      <BannerDescription>{first.summary}</BannerDescription>
      <BannerActions>
        <BannerAction onClick={() => onReview(first.plan_id)}>Review</BannerAction>
      </BannerActions>
    </Banner>
  )
}

export interface ApproverOption {
  user_id: string
  label: string
}

const PLATFORMS: { value: ApprovalPlatform | 'off'; label: string }[] = [
  { value: 'off', label: 'Off' },
  { value: 'slack', label: 'Slack' },
  { value: 'discord', label: 'Discord' },
  { value: 'webhook', label: 'Signed webhook' },
]

/** Approve and Reject buttons for one alert channel. Admins only. */
export function ApprovalChannelDialog({
  channelName,
  members,
  load,
  save,
  disable,
  onClose,
}: {
  channelName: string
  /** Admins and owners who can be mapped to a chat user. */
  members: ApproverOption[]
  /** `null` when the channel has no approval buttons. */
  load: () => Promise<ApprovalChannelConfig | null>
  save: (input: ApprovalChannelInput) => Promise<ApprovalChannelConfig>
  disable: () => Promise<unknown>
  onClose: () => void
}) {
  const [current, setCurrent] = useState<ApprovalChannelConfig | null>()
  const [platform, setPlatform] = useState<ApprovalPlatform | 'off'>('off')
  const [secret, setSecret] = useState('')
  const [publicKey, setPublicKey] = useState('')
  const [approvers, setApprovers] = useState<ApproverMapping[]>([{ external_id: '', user_id: '' }])
  const [busy, setBusy] = useState(false)
  const [error, setError] = useState<string | null>(null)

  const loadRef = useRef(load)
  useEffect(() => {
    let live = true
    loadRef.current().then(
      (config) => {
        if (!live) return
        setCurrent(config)
        if (!config) return
        setPlatform(config.platform)
        if (config.approvers?.length) setApprovers(config.approvers)
      },
      (e) => live && setError(message(e)),
    )
    return () => {
      live = false
    }
  }, [])

  const mapped = platform === 'slack' || platform === 'discord'
  const complete = approvers.filter((a) => a.external_id.trim() && a.user_id)
  // The server takes the secret or key again on every save.
  const kept = current?.platform === platform
  const ready =
    current !== undefined &&
    (!mapped ||
      (complete.length > 0 && Boolean(platform === 'slack' ? secret.trim() : publicKey.trim())))

  async function submit(e: FormEvent) {
    e.preventDefault()
    if (!ready || busy) return
    setBusy(true)
    setError(null)
    try {
      if (platform === 'off') {
        if (current) await disable()
        toast.success('Approval buttons turned off')
        onClose()
        return
      }
      const saved = await save({
        platform,
        slack_signing_secret: platform === 'slack' ? secret.trim() || undefined : undefined,
        discord_public_key: platform === 'discord' ? publicKey.trim() || undefined : undefined,
        approvers: mapped ? complete.map((a) => ({ ...a, external_id: a.external_id.trim() })) : [],
      })
      setCurrent(saved)
      setSecret('')
      toast.success('Approval buttons saved')
      // Slack and Discord still need the URL entered on their side.
      if (platform === 'webhook') onClose()
    } catch (err) {
      setError(message(err))
    } finally {
      setBusy(false)
    }
  }

  function patch(index: number, next: Partial<ApproverMapping>) {
    setApprovers((rows) => rows.map((row, i) => (i === index ? { ...row, ...next } : row)))
  }

  return (
    <Dialog open onOpenChange={(open) => (open || busy ? undefined : onClose())}>
      <DialogContent size="lg">
        <form onSubmit={submit} className="contents">
          <DialogHeader>
            <DialogTitle>Approval buttons</DialogTitle>
            <DialogDescription>{channelName}</DialogDescription>
          </DialogHeader>
          <FieldGroup>
            <Field>
              <FieldLabel>Platform</FieldLabel>
              <Select value={platform} onValueChange={(v) => setPlatform(v as ApprovalPlatform | 'off')}>
                <SelectTrigger aria-label="Platform" />
                <SelectContent>
                  {PLATFORMS.map((p, i) => (
                    <SelectItem key={p.value} index={i} value={p.value}>
                      {p.label}
                    </SelectItem>
                  ))}
                </SelectContent>
              </Select>
              {platform === 'webhook' ? (
                <FieldDescription>Decisions made with this webhook are recorded as yours.</FieldDescription>
              ) : null}
            </Field>

            {platform === 'slack' ? (
              <Field>
                <FieldLabel htmlFor="approval-secret">Slack signing secret</FieldLabel>
                <Input
                  id="approval-secret"
                  type="password"
                  value={secret}
                  onChange={(e) => setSecret(e.target.value)}
                  autoComplete="off"
                  spellCheck={false}
                />
                {kept ? <FieldDescription>Enter it again to save changes.</FieldDescription> : null}
              </Field>
            ) : null}
            {platform === 'discord' ? (
              <Field>
                <FieldLabel htmlFor="approval-key">Discord application public key</FieldLabel>
                <Input
                  id="approval-key"
                  value={publicKey}
                  onChange={(e) => setPublicKey(e.target.value)}
                  autoComplete="off"
                  spellCheck={false}
                  className="font-mono"
                />
                {kept ? <FieldDescription>Enter it again to save changes.</FieldDescription> : null}
              </Field>
            ) : null}

            {mapped ? (
              <fieldset className="space-y-2">
                <legend className="text-body font-medium text-foreground">Approvers</legend>
                {approvers.map((row, index) => (
                  <div key={index} className="flex items-center gap-2">
                    <Input
                      size="compact"
                      value={row.external_id}
                      onChange={(e) => patch(index, { external_id: e.target.value })}
                      placeholder={platform === 'slack' ? 'Member ID (U…)' : 'Discord user ID'}
                      aria-label={platform === 'slack' ? 'Slack member ID' : 'Discord user ID'}
                      spellCheck={false}
                      className="min-w-0 flex-1 font-mono"
                    />
                    <Select value={row.user_id} onValueChange={(v) => patch(index, { user_id: v })}>
                      <SelectTrigger aria-label="Hoplet user" placeholder="Hoplet user" className="min-w-0 flex-1" />
                      <SelectContent>
                        {members.map((m, i) => (
                          <SelectItem key={m.user_id} index={i} value={m.user_id}>
                            {m.label}
                          </SelectItem>
                        ))}
                      </SelectContent>
                    </Select>
                    <Button
                      type="button"
                      variant="ghost"
                      size="compact"
                      aria-label="Remove approver"
                      disabled={approvers.length === 1}
                      onClick={() => setApprovers((rows) => rows.filter((_, i) => i !== index))}
                    >
                      <X className="size-3.5" aria-hidden="true" />
                    </Button>
                  </div>
                ))}
                <Button
                  type="button"
                  variant="tertiary"
                  size="compact"
                  onClick={() => setApprovers((rows) => [...rows, { external_id: '', user_id: '' }])}
                >
                  Add approver
                </Button>
              </fieldset>
            ) : null}

            {mapped && kept && !current?.callback_url ? (
              <FieldDescription>Set a dashboard domain to get the interactivity endpoint URL.</FieldDescription>
            ) : null}
            {mapped && kept && current?.callback_url ? (
              <Field>
                <FieldLabel>Interactivity endpoint URL</FieldLabel>
                <div className="flex items-center gap-2">
                  <code className="min-w-0 flex-1 rounded-md bg-surface/60 px-2.5 py-1.5 font-mono text-caption break-all">
                    {current.callback_url}
                  </code>
                  <Button
                    type="button"
                    variant="tertiary"
                    size="compact"
                    onClick={() => {
                      void copyText(current.callback_url!).then(() => toast.success('Copied URL'))
                    }}
                  >
                    Copy
                  </Button>
                </div>
                <FieldDescription>
                  Enter this in the {platform === 'slack' ? 'Slack' : 'Discord'} app settings.
                </FieldDescription>
              </Field>
            ) : null}
          </FieldGroup>
          {error ? (
            <p role="alert" className="text-caption text-fail">
              {error}
            </p>
          ) : null}
          <DialogFooter>
            <Button type="button" variant="tertiary" onClick={onClose} disabled={busy}>
              Close
            </Button>
            <Button type="submit" loading={busy} disabled={!ready}>
              Save
            </Button>
          </DialogFooter>
        </form>
      </DialogContent>
    </Dialog>
  )
}
