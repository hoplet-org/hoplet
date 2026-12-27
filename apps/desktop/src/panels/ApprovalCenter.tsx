import { ApprovalList, ApprovalPrompt } from '@hoplet/ui/app/approvals'
import { Dialog, DialogContent, DialogHeader, DialogTitle } from '@hoplet/ui/dialog'
import { useQuery, useQueryClient } from '@tanstack/react-query'
import { desktopApi } from '@/lib/ipc'

/** Prompt and inbox for the active server. Mounted per server. */
export function ApprovalCenter({
  serverId,
  role,
  open,
  onOpen,
  onClose,
}: {
  serverId: string
  role?: string
  open: { planId: string | null } | null
  onOpen: (planId: string) => void
  onClose: () => void
}) {
  const queryClient = useQueryClient()
  const approvals = useQuery({
    queryKey: ['desktop', serverId, 'approvals'],
    queryFn: () => desktopApi.listApprovals(serverId),
    // Events drive updates; this covers a dropped stream and expiry.
    refetchInterval: 60_000,
    // Servers without approvals support answer 404; stay quiet about it.
    retry: false,
  })

  return (
    <>
      <div className="px-4 pt-3 empty:hidden">
        <ApprovalPrompt approvals={approvals.data} onReview={onOpen} />
      </div>
      <Dialog open={open !== null} onOpenChange={(next) => (next ? undefined : onClose())}>
        <DialogContent size="lg" className="max-h-[85vh] overflow-y-auto">
          <DialogHeader>
            <DialogTitle>Approvals</DialogTitle>
          </DialogHeader>
          <ApprovalList
            approvals={approvals.data}
            error={approvals.error ? String(approvals.error) : null}
            onRetry={() => void approvals.refetch()}
            canDecide={role === 'admin' || role === 'owner'}
            focusId={open?.planId}
            loadOne={(planId) => desktopApi.getApproval(serverId, planId)}
            onDecide={async (planId, decision, reason) => {
              try {
                await desktopApi.decideApproval(serverId, planId, decision, reason)
              } finally {
                void queryClient.invalidateQueries({ queryKey: ['desktop', serverId] })
              }
            }}
          />
        </DialogContent>
      </Dialog>
    </>
  )
}
