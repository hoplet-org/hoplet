import { AutomationWebhooks, type WebhookActions } from '@hoplet/ui/app/automation-webhooks'
import { useQuery } from '@tanstack/react-query'
import { api, unwrap } from '@/api/client'
import { appsQuery, projectsQuery } from '@/api/queries'
import { timeAgo } from '@/lib/format'

const actions: WebhookActions = {
  create: (body) => unwrap(api.POST('/api/v1/webhooks', { body })),
  update: (id, body) => unwrap(api.PATCH('/api/v1/webhooks/{id}', { params: { path: { id } }, body })),
  remove: (id) => unwrap(api.DELETE('/api/v1/webhooks/{id}', { params: { path: { id } } })),
  test: (id) => unwrap(api.POST('/api/v1/webhooks/{id}/test', { params: { path: { id } } })),
  deliveries: (id) => unwrap(api.GET('/api/v1/webhooks/{id}/deliveries', { params: { path: { id } } })),
}

/** Admins only; the alerts page guards that. */
export function AutomationWebhooksSection() {
  const webhooks = useQuery({
    queryKey: ['webhooks'],
    queryFn: () => unwrap(api.GET('/api/v1/webhooks')),
    refetchInterval: 30_000,
  })
  const projects = useQuery(projectsQuery).data
  const apps = useQuery(appsQuery).data

  return (
    <AutomationWebhooks
      webhooks={webhooks.data}
      error={webhooks.error?.message ?? null}
      onRetry={() => void webhooks.refetch()}
      projects={projects ?? []}
      apps={apps ?? []}
      actions={actions}
      onChanged={() => void webhooks.refetch()}
      timeAgo={timeAgo}
    />
  )
}
