import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import { openUrl } from '@tauri-apps/plugin-opener'
import { useCallback } from 'react'
import { TelemetryNotice, TelemetryPanel, type TelemetryInfo } from '@hoplet/ui/app/telemetry'
import { toast } from '@hoplet/ui/toast'
import { desktopApi } from '../lib/ipc'

const KEY = ['desktop', 'telemetry']
const openDocs = (url: string) => void openUrl(url)

function useTelemetry() {
  const qc = useQueryClient()
  const query = useQuery({ queryKey: KEY, queryFn: desktopApi.getTelemetry })
  const save = useCallback((info: TelemetryInfo) => qc.setQueryData(KEY, info), [qc])
  const set = useMutation({
    mutationFn: desktopApi.setTelemetry,
    onSuccess: save,
    onError: (e) => toast.error(String(e)),
  })
  return { info: query.data, save, set }
}

/** Hoplet Desktop's own notice. Servers show theirs in their dashboard. */
export function TelemetryBar() {
  const { info, save, set } = useTelemetry()
  const onShown = useCallback(() => {
    // If this isn't recorded, nothing is sent and the notice shows again next time.
    desktopApi.telemetryNoticeShown().then(save).catch(() => {})
  }, [save])
  if (!info) return null
  return (
    <TelemetryNotice
      info={info}
      storageKey="hoplet-desktop-telemetry-notice"
      onShown={onShown}
      onTurnOff={() => set.mutate(false)}
      onOpenDocs={openDocs}
      className="rounded-none border-x-0 border-t-0 border-b border-border/70"
    />
  )
}

export function TelemetrySettings() {
  const { info, set } = useTelemetry()
  if (!info) return null
  return (
    <TelemetryPanel
      info={info}
      pending={set.isPending}
      onChange={(enabled) => set.mutate(enabled)}
      loadReport={desktopApi.previewTelemetry}
      onOpenDocs={openDocs}
    />
  )
}
