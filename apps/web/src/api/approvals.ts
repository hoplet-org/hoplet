import type { ApprovalChannelInput, ApprovalDecisionKind } from '@hoplet/ui/app/approvals'
import { queryOptions } from '@tanstack/react-query'
import { ApiError, api, unwrap } from './client'

export const approvalsQuery = queryOptions({
  queryKey: ['approvals'],
  queryFn: () => unwrap(api.GET('/api/v1/approvals')),
  // Events drive updates; this covers a dropped stream and expiry.
  refetchInterval: 60_000,
})

export const getApproval = (planId: string) =>
  unwrap(api.GET('/api/v1/approvals/{plan_id}', { params: { path: { plan_id: planId } } }))

export const decideApproval = (planId: string, decision: ApprovalDecisionKind, reason?: string) =>
  unwrap(
    api.POST('/api/v1/approvals/{plan_id}/decide', {
      params: { path: { plan_id: planId } },
      body: { decision, reason },
    }),
  )

export async function getApprovalChannel(id: string) {
  try {
    return await unwrap(api.GET('/api/v1/alerts/channels/{id}/approvals', { params: { path: { id } } }))
  } catch (e) {
    // Approval buttons are not set up on this channel.
    if (e instanceof ApiError && e.status === 404) return null
    throw e
  }
}

export const saveApprovalChannel = (id: string, body: ApprovalChannelInput) =>
  unwrap(api.PUT('/api/v1/alerts/channels/{id}/approvals', { params: { path: { id } }, body }))

export const disableApprovalChannel = (id: string) =>
  unwrap(api.DELETE('/api/v1/alerts/channels/{id}/approvals', { params: { path: { id } } }))
