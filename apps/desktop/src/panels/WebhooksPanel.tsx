import { AutomationWebhooks, type WebhookActions } from '@hoplet/ui/app/automation-webhooks'
import { useQuery } from '@tanstack/react-query'
import { useMemo } from 'react'
import { relativeTime } from '@/lib/format'
import { desktopApi } from '@/lib/ipc'

/** Outbound event webhooks. Admins only. */
export function WebhooksPanel({ serverId }: { serverId: string }) {
  const webhooks = useQuery({
    queryKey: ['desktop', serverId, 'webhooks'],
    queryFn: () => desktopApi.listWebhooks(serverId),
    refetchInterval: 30_000,
    retry: 1,
  })
  // Same key as App's snapshot, so projects and apps are not fetched twice.
  const snapshot = useQuery({
    queryKey: ['desktop', 'snapshot', serverId],
    queryFn: () => desktopApi.getServerSnapshot(serverId),
  }).data
  const actions = useMemo<WebhookActions>(
    () => ({
      create: (input) => desktopApi.createWebhook(serverId, input),
      update: (id, input) => desktopApi.updateWebhook(serverId, id, input),
      remove: (id) => desktopApi.deleteWebhook(serverId, id),
      test: (id) => desktopApi.testWebhook(serverId, id),
      deliveries: (id) => desktopApi.listWebhookDeliveries(serverId, id),
    }),
    [serverId],
  )

  return (
    <AutomationWebhooks
      webhooks={webhooks.data}
      error={webhooks.isError ? String(webhooks.error) : null}
      onRetry={() => void webhooks.refetch()}
      projects={snapshot?.projects ?? []}
      apps={snapshot?.apps ?? []}
      actions={actions}
      onChanged={() => void webhooks.refetch()}
      timeAgo={relativeTime}
    />
  )
}
