import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import { useMatches } from '@tanstack/react-router'
import { useCallback, useEffect } from 'react'
import { TelemetryNotice, TelemetryPanel } from '@hoplet/ui/app/telemetry'
import { api, unwrap } from '@/api/client'
import { telemetryQuery } from '@/api/queries'
import { screenName } from '@/lib/screen-name'

const openDocs = (url: string) => void window.open(url, '_blank', 'noopener,noreferrer')

function useSetTelemetry() {
  const queryClient = useQueryClient()
  return useMutation({
    mutationFn: (enabled: boolean) => unwrap(api.PUT('/api/v1/system/telemetry', { body: { enabled } })),
    onSuccess: (data) => queryClient.setQueryData(telemetryQuery.queryKey, data),
  })
}

/** Under the header for admins, until they answer or reports start. */
export function TelemetryBar() {
  const queryClient = useQueryClient()
  const { data } = useQuery(telemetryQuery)
  const set = useSetTelemetry()
  const onShown = useCallback(() => {
    unwrap(api.POST('/api/v1/system/telemetry/notice'))
      .then((info) => queryClient.setQueryData(telemetryQuery.queryKey, info))
      // Not recorded, so nothing is sent, and the notice shows again next time.
      .catch(() => {})
  }, [queryClient])
  if (!data) return null
  return (
    <TelemetryNotice
      info={data}
      storageKey="hoplet-telemetry-notice"
      onShown={onShown}
      onTurnOff={() => set.mutate(false)}
      onOpenDocs={openDocs}
      className="rounded-none border-x-0 border-t-0 border-b border-border/70"
    />
  )
}

export function TelemetrySettings() {
  const { data } = useQuery(telemetryQuery)
  const set = useSetTelemetry()
  if (!data) return null
  return (
    <TelemetryPanel
      info={data}
      pending={set.isPending}
      onChange={(enabled) => set.mutate(enabled)}
      loadReport={async () => (await unwrap(api.GET('/api/v1/system/telemetry/preview'))).report}
      onOpenDocs={openDocs}
    />
  )
}

/** Counts screens by the route's own name. The server ignores this while telemetry is off. */
export function useCountScreens(enabled: boolean) {
  const routeId = useMatches({ select: (matches) => matches[matches.length - 1]?.routeId as string | undefined })
  const view = enabled && routeId ? screenName(routeId) : null
  useEffect(() => {
    if (view) void api.POST('/api/v1/system/telemetry/views', { body: { view } }).catch(() => {})
  }, [view])
}
