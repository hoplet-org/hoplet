import { useQuery, useQueryClient } from '@tanstack/react-query'
import { AlertTriangle, Check, RefreshCw, ShieldAlert, ShieldCheck, X } from 'lucide-react'
import { useState } from 'react'
import { Panel } from '@hoplet/ui/app/page'
import { MAX_DECISION_REASON } from '@hoplet/ui/app/approvals'
import { EmptyState } from '@hoplet/ui/app/state'
import { Badge } from '@hoplet/ui/badge'
import { Banner, BannerDescription, BannerTitle } from '@hoplet/ui/banner'
import { Button } from '@hoplet/ui/button'
import { Checkbox } from '@hoplet/ui/checkbox'
import { ConfirmDialog } from '@hoplet/ui/confirm-dialog'
import { Input } from '@hoplet/ui/input'
import { toast } from '@hoplet/ui/toast'
import { SkeletonRows } from '../components/SkeletonRows'
import { formatBytes, relativeTime } from '@/lib/format'
import { desktopApi } from '@/lib/ipc'
import type { SpecPlan } from '@/lib/types'
import { cn } from '@hoplet/ui/lib/utils'

interface ApprovalInboxProps {
  serverId: string
  projectId: string
  role?: 'owner' | 'admin' | 'developer' | 'viewer' | string
  onApplied?: () => void
}

export function ApprovalInbox({ serverId, projectId, role, onApplied }: ApprovalInboxProps) {
  const qc = useQueryClient()
  const [busyId, setBusyId] = useState<string | null>(null)
  const [reasons, setReasons] = useState<Record<string, string>>({})
  const [ackWarningsByPlan, setAckWarningsByPlan] = useState<Record<string, boolean>>({})
  const [confirmDestructivePlan, setConfirmDestructivePlan] = useState<SpecPlan | null>(null)

  const canApprove = role === 'admin' || role === 'owner'

  const plansQuery = useQuery({
    queryKey: ['desktop', serverId, 'spec-plans', projectId],
    queryFn: () => desktopApi.listSpecPlans(serverId, projectId),
  })

  const plans = plansQuery.data ?? []

  async function executeApproveAndApply(plan: SpecPlan) {
    setBusyId(plan.id)
    try {
      const hasWarnings = plan.warnings.length > 0 || plan.budget.status === 'warning'
      const outcome = await desktopApi.approveAndApplySpecPlan(
        serverId,
        projectId,
        plan.id,
        hasWarnings ? Boolean(ackWarningsByPlan[plan.id]) : false,
      )
      if (outcome.outcome === 'applied') {
        toast.success(
          `Approved and applied plan (rev ${outcome.result.revision ?? plan.target_revision})`,
          outcome.result.message ? { description: outcome.result.message } : undefined,
        )
      } else if (outcome.outcome === 'pending_approval') {
        toast.info('Plan is still awaiting approval.')
      } else {
        toast.warning('Project spec changed concurrently — please re-plan.')
      }
      await qc.invalidateQueries({ queryKey: ['desktop', serverId, 'spec-plans', projectId] })
      await qc.invalidateQueries({ queryKey: ['desktop', serverId, 'project-spec', projectId] })
      onApplied?.()
    } finally {
      setBusyId(null)
    }
  }

  function handleApproveClick(plan: SpecPlan) {
    if (plan.destructive_ops.length > 0) {
      setConfirmDestructivePlan(plan)
      return
    }
    void executeApproveAndApply(plan).catch((err) => toast.error(String(err)))
  }

  async function handleReject(plan: SpecPlan) {
    setBusyId(plan.id)
    try {
      await desktopApi.decideApproval(serverId, plan.id, 'reject', reasons[plan.id]?.trim() || undefined)
      await qc.invalidateQueries({ queryKey: ['desktop', serverId, 'approvals'] })
      toast.success('Plan rejected')
      await qc.invalidateQueries({ queryKey: ['desktop', serverId, 'spec-plans', projectId] })
    } catch (err) {
      toast.error(String(err))
    } finally {
      setBusyId(null)
    }
  }

  if (plansQuery.isLoading) {
    return (
      <Panel flush>
        <SkeletonRows rows={3} />
      </Panel>
    )
  }

  if (plansQuery.isError) {
    return (
      <EmptyState
        icon={AlertTriangle}
        title="Could not load pending plans"
        action={
          <Button
            type="button"
            variant="tertiary"
            size="compact"
            leadingIcon={RefreshCw}
            onClick={() => void plansQuery.refetch()}
          >
            Try again
          </Button>
        }
      >
        {String(plansQuery.error)}
      </EmptyState>
    )
  }

  if (plans.length === 0) {
    return (
      <EmptyState icon={ShieldCheck} title="No pending plans">
        Plans created by MCP agents or destructive hoplet.toml changes requiring approval appear here.
      </EmptyState>
    )
  }

  return (
    <div className="space-y-3">
      {plans.map((plan) => {
        const pending = plan.approval_status === 'pending'
        const hasDestructive = plan.destructive_ops.length > 0
        const hasErrors = plan.errors.length > 0 || plan.budget.status === 'error'
        const hasWarnings = plan.warnings.length > 0 || plan.budget.status === 'warning'
        const warningsAcked = !hasWarnings || Boolean(ackWarningsByPlan[plan.id])
        const expired = Boolean(plan.expires_at && new Date(plan.expires_at).getTime() <= Date.now())

        return (
          <div
            key={plan.id}
            className="rounded-xl border border-border/80 bg-card p-4 space-y-3"
          >
            <div className="flex flex-wrap items-center justify-between gap-2">
              <div className="flex flex-wrap items-center gap-2">
                <ShieldAlert
                  className={cn('size-4', pending ? 'text-warn-text' : 'text-muted-foreground')}
                />
                <span className="text-body font-medium text-foreground tabular-nums">
                  Plan {plan.id.slice(-8)} (rev {plan.base_revision} → {plan.target_revision})
                </span>
                <Badge
                  variant="solid"
                  color={
                    expired
                      ? 'red'
                      : plan.approval_status === 'pending'
                        ? 'amber'
                        : plan.approval_status === 'approved'
                          ? 'emerald'
                          : 'gray'
                  }
                  size="compact"
                >
                  {expired ? 'expired' : plan.approval_status}
                </Badge>
                <Badge variant="solid" color="gray" size="compact">
                  {plan.origin}
                </Badge>
                {hasDestructive && (
                  <Badge variant="solid" color="red" size="compact">
                    Destructive
                  </Badge>
                )}
              </div>
              <span className="text-caption text-muted-foreground tabular-nums">
                {relativeTime(plan.created_at)}
                {plan.expires_at ? ` · expires ${relativeTime(plan.expires_at)}` : ''}
              </span>
            </div>

            {hasDestructive && (
              <Banner status="error" contrast="low" size="compact">
                <BannerTitle>Destructive operations ({plan.destructive_ops.length})</BannerTitle>
                <BannerDescription>
                  <ul className="mt-1 list-disc space-y-0.5 pl-4 font-mono text-caption">
                    {plan.destructive_ops.map((op, i) => (
                      <li key={i}>{op}</li>
                    ))}
                  </ul>
                </BannerDescription>
              </Banner>
            )}

            {hasErrors && (
              <Banner role="alert" status="error" contrast="high" size="compact">
                <BannerTitle>Blocking errors ({plan.errors.length})</BannerTitle>
                <BannerDescription>
                  <ul className="mt-1 list-disc space-y-0.5 pl-4 text-caption">
                    {plan.errors.map((err, i) => (
                      <li key={i}>{err}</li>
                    ))}
                  </ul>
                </BannerDescription>
              </Banner>
            )}

            {hasWarnings && (
              <Banner status="warning" contrast="low" size="compact">
                <BannerTitle>Warnings ({plan.warnings.length})</BannerTitle>
                <BannerDescription>
                  <ul className="mt-1 list-disc space-y-0.5 pl-4 text-caption">
                    {plan.warnings.map((w, i) => (
                      <li key={i}>{w}</li>
                    ))}
                  </ul>
                </BannerDescription>
              </Banner>
            )}

            <div className="flex flex-wrap items-center gap-x-4 gap-y-1 rounded-lg border border-border/60 bg-surface/40 px-3 py-2 text-caption text-muted-foreground tabular-nums">
              <span>
                RAM guaranteed:{' '}
                <strong className="font-mono font-medium text-foreground">
                  {formatBytes(plan.budget.guaranteed_high_bytes)}
                </strong>{' '}
                / {formatBytes(plan.budget.available_bytes)}
              </span>
              <span>
                Burst:{' '}
                <strong className="font-mono font-medium text-foreground">
                  {formatBytes(plan.budget.worst_case_max_bytes)}
                </strong>
              </span>
              <span>
                Overcommit:{' '}
                <strong className="font-mono font-medium text-foreground">
                  {(plan.budget.overcommit_ratio ?? 0).toFixed(2)}x
                </strong>
              </span>
            </div>

            <div className="divide-y divide-border/50 overflow-hidden rounded-lg border border-border/70 bg-surface/40 font-mono text-caption">
              {plan.changes.length === 0 ? (
                <div className="px-3 py-2 text-muted-foreground">No changes.</div>
              ) : (
                plan.changes.map((c, idx) => (
                  <div
                    key={`${c.path}-${idx}`}
                    className={cn(
                      'flex flex-wrap items-baseline gap-2 border-l-2 px-3 py-1.5',
                      c.op === 'add'
                        ? 'border-l-ok bg-ok/[0.06] text-foreground'
                        : c.op === 'remove'
                          ? 'border-l-fail bg-fail/[0.06] text-foreground'
                          : 'border-l-busy bg-busy/[0.06] text-foreground',
                    )}
                  >
                    <span
                      className={cn(
                        'w-3 shrink-0 font-bold',
                        c.op === 'add'
                          ? 'text-ok-text'
                          : c.op === 'remove'
                            ? 'text-fail'
                            : 'text-busy',
                      )}
                    >
                      {c.op === 'add' ? '+' : c.op === 'remove' ? '-' : '~'}
                    </span>
                    <span className="font-medium">{c.path}</span>
                    {c.old !== undefined && c.old !== null && (
                      <span className="text-muted-foreground line-through">
                        {JSON.stringify(c.old)}
                      </span>
                    )}
                    {c.new !== undefined && c.new !== null && (
                      <span className="text-ok-text">→ {JSON.stringify(c.new)}</span>
                    )}
                  </div>
                ))
              )}
            </div>

            {pending && (
              <div className="flex flex-wrap items-center justify-between gap-2 pt-1">
                {canApprove && hasWarnings ? (
                  <label className="inline-flex cursor-pointer items-center gap-2 text-caption text-muted-foreground select-none">
                    <Checkbox
                      checked={Boolean(ackWarningsByPlan[plan.id])}
                      onCheckedChange={(checked) =>
                        setAckWarningsByPlan((prev) => ({
                          ...prev,
                          [plan.id]: Boolean(checked),
                        }))
                      }
                    />
                    Acknowledge warnings
                  </label>
                ) : (
                  <span className="text-caption text-muted-foreground">
                    {!canApprove ? 'Admin role required to approve or reject.' : ''}
                  </span>
                )}
                {canApprove && (
                  <div className="flex flex-wrap items-center gap-2">
                    <Input
                      size="compact"
                      value={reasons[plan.id] ?? ''}
                      onChange={(e) => setReasons((prev) => ({ ...prev, [plan.id]: e.target.value }))}
                      maxLength={MAX_DECISION_REASON}
                      placeholder="Rejection reason (optional)"
                      aria-label="Rejection reason"
                      className="w-56"
                    />
                    <Button
                      type="button"
                      variant="tertiary"
                      size="compact"
                      leadingIcon={X}
                      loading={busyId === plan.id}
                      disabled={expired}
                      onClick={() => void handleReject(plan)}
                    >
                      Reject
                    </Button>
                    <Button
                      type="button"
                      variant={hasDestructive ? 'destructive' : 'primary'}
                      size="compact"
                      leadingIcon={Check}
                      loading={busyId === plan.id}
                      disabled={expired || hasErrors || !warningsAcked}
                      onClick={() => handleApproveClick(plan)}
                    >
                      Approve & Apply
                    </Button>
                  </div>
                )}
              </div>
            )}
          </div>
        )
      })}

      <ConfirmDialog
        open={Boolean(confirmDestructivePlan)}
        onOpenChange={(open) => !open && setConfirmDestructivePlan(null)}
        title="Approve destructive plan?"
        description={
          confirmDestructivePlan
            ? `This will permanently apply: ${confirmDestructivePlan.destructive_ops.join(', ')}.`
            : ''
        }
        confirmLabel="Approve & Apply"
        tone="danger"
        onConfirm={async () => {
          if (confirmDestructivePlan) await executeApproveAndApply(confirmDestructivePlan)
        }}
      />
    </div>
  )
}
