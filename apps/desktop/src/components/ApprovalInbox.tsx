import { useQuery, useQueryClient } from '@tanstack/react-query'
import { Check, ShieldAlert, ShieldCheck, X } from 'lucide-react'
import { useState } from 'react'
import { toast } from 'sonner'
import { Panel } from '@rig/ui/app/page'
import { EmptyState } from '@rig/ui/app/state'
import { Badge } from '@rig/ui/badge'
import { Button } from '@rig/ui/button'
import { SkeletonRows } from './SkeletonRows'
import { relativeTime } from '@/lib/format'
import { desktopApi } from '@/lib/ipc'
import type { SpecPlan } from '@/lib/types'
import { cn } from '@rig/ui/lib/utils'

interface ApprovalInboxProps {
  serverId: string
  projectId: string
  onApplied?: () => void
}

export function ApprovalInbox({ serverId, projectId, onApplied }: ApprovalInboxProps) {
  const qc = useQueryClient()
  const [busyId, setBusyId] = useState<string | null>(null)

  const plansQuery = useQuery({
    queryKey: ['desktop', serverId, 'spec-plans', projectId],
    queryFn: () => desktopApi.listSpecPlans(serverId, projectId),
  })

  const plans = plansQuery.data ?? []

  async function handleApproveAndApply(plan: SpecPlan) {
    setBusyId(plan.id)
    try {
      await desktopApi.approveSpecPlan(serverId, projectId, plan.id)
      const outcome = await desktopApi.applyProjectSpec(serverId, projectId, {
        plan_id: plan.id,
        expected_head: plan.head_revision,
        acknowledge_warnings: true,
      })
      if (outcome.outcome === 'applied') {
        toast.success(`Approved and applied plan (rev ${outcome.result.revision ?? plan.target_revision})`)
      } else {
        toast.warning('Plan approved, but project spec changed concurrently — please re-plan.')
      }
      await qc.invalidateQueries({ queryKey: ['desktop', serverId, 'spec-plans', projectId] })
      await qc.invalidateQueries({ queryKey: ['desktop', serverId, 'project-spec', projectId] })
      onApplied?.()
    } catch (err) {
      toast.error(String(err))
    } finally {
      setBusyId(null)
    }
  }

  async function handleReject(plan: SpecPlan) {
    setBusyId(plan.id)
    try {
      await desktopApi.rejectSpecPlan(serverId, projectId, plan.id, 'Rejected in Rig Desktop')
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

  if (plans.length === 0) {
    return (
      <EmptyState icon={ShieldCheck} title="No pending plans">
        Plans created by MCP agents or destructive rig.toml changes requiring approval appear here.
      </EmptyState>
    )
  }

  return (
    <div className="space-y-3">
      {plans.map((plan) => {
        const pending = plan.approval_status === 'pending'
        const hasDestructive = plan.destructive_ops.length > 0
        return (
          <div
            key={plan.id}
            className="rounded-xl border border-border/80 bg-card p-4 space-y-3"
          >
            <div className="flex flex-wrap items-center justify-between gap-2">
              <div className="flex flex-wrap items-center gap-2">
                <ShieldAlert
                  className={cn('size-4', pending ? 'text-warn' : 'text-muted-foreground')}
                />
                <span className="text-[13.5px] font-medium text-foreground">
                  Plan {plan.id.slice(-8)} (rev {plan.base_revision} → {plan.target_revision})
                </span>
                <Badge
                  variant="solid"
                  color={
                    plan.approval_status === 'pending'
                      ? 'amber'
                      : plan.approval_status === 'approved'
                        ? 'emerald'
                        : 'gray'
                  }
                  size="compact"
                >
                  {plan.approval_status}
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
              <span className="text-[12px] text-muted-foreground">
                {relativeTime(plan.created_at)}
              </span>
            </div>

            <div className="rounded-lg border border-border/70 bg-surface/60 p-2.5 font-mono text-[12px] space-y-1">
              {plan.changes.length === 0 ? (
                <div className="text-muted-foreground">No changes.</div>
              ) : (
                plan.changes.map((c, idx) => (
                  <div
                    key={`${c.path}-${idx}`}
                    className={cn(
                      'flex flex-wrap items-baseline gap-2',
                      c.op === 'add'
                        ? 'text-ok'
                        : c.op === 'remove'
                          ? 'text-fail'
                          : 'text-foreground',
                    )}
                  >
                    <span className="w-3 shrink-0 font-bold">
                      {c.op === 'add' ? '+' : c.op === 'remove' ? '-' : '~'}
                    </span>
                    <span className="font-medium">{c.path}</span>
                    {c.old !== undefined && c.old !== null && (
                      <span className="text-muted-foreground line-through">
                        {JSON.stringify(c.old)}
                      </span>
                    )}
                    {c.new !== undefined && c.new !== null && (
                      <span>→ {JSON.stringify(c.new)}</span>
                    )}
                  </div>
                ))
              )}
            </div>

            {pending && (
              <div className="flex items-center justify-end gap-2">
                <Button
                  type="button"
                  variant="tertiary"
                  size="compact"
                  leadingIcon={X}
                  loading={busyId === plan.id}
                  onClick={() => void handleReject(plan)}
                >
                  Reject
                </Button>
                <Button
                  type="button"
                  variant="primary"
                  size="compact"
                  leadingIcon={Check}
                  loading={busyId === plan.id}
                  onClick={() => void handleApproveAndApply(plan)}
                >
                  Approve & Apply
                </Button>
              </div>
            )}
          </div>
        )
      })}
    </div>
  )
}
