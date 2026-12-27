import { ApprovalList } from '@hoplet/ui/app/approvals'
import { Page } from '@hoplet/ui/app/page'
import { useQuery, useQueryClient } from '@tanstack/react-query'
import { createFileRoute } from '@tanstack/react-router'
import { approvalsQuery, decideApproval, getApproval } from '@/api/approvals'
import { meQuery } from '@/api/queries'
import { hasRole } from '@/lib/nav'

export const Route = createFileRoute('/_app/approvals/{-$planId}')({
  staticData: { crumb: 'Approvals' },
  component: ApprovalsPage,
})

function ApprovalsPage() {
  const { planId } = Route.useParams()
  const queryClient = useQueryClient()
  const me = useQuery(meQuery).data
  const approvals = useQuery(approvalsQuery)

  return (
    <Page title="Approvals" className="max-w-3xl">
      <ApprovalList
        approvals={approvals.data}
        error={approvals.error?.message}
        onRetry={() => void approvals.refetch()}
        canDecide={me ? hasRole(me.role, 'admin') : false}
        focusId={planId}
        loadOne={getApproval}
        onDecide={async (id, decision, reason) => {
          try {
            await decideApproval(id, decision, reason)
          } finally {
            // A conflict means someone else decided, so refresh either way.
            void queryClient.invalidateQueries({ queryKey: approvalsQuery.queryKey })
            void queryClient.invalidateQueries({ queryKey: ['projects'] })
          }
        }}
      />
    </Page>
  )
}
