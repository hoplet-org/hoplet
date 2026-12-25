import { useEffect, useRef, useState } from 'react'
import { Banner, BannerAction, BannerActions, BannerDescription } from '../components/banner'
import { Button } from '../components/button'
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogHeader,
  DialogTitle,
} from '../components/dialog'
import { Switch } from '../components/switch'
import { Panel } from './page'

export const TELEMETRY_DOCS_URL = 'https://hoplet.sauravcodes.in/docs/operations/telemetry/'

export interface TelemetryInfo {
  /** False in builds that cannot send reports. */
  available: boolean
  enabled: boolean
  locked_by?: string | null
  notice_due: boolean
  sends_from?: string | null
  last_sent?: string | null
}

interface NoticeProps {
  info: TelemetryInfo
  /** Records that the notice is on screen, which starts the day's wait before the first report. */
  onShown: () => void
  onTurnOff: () => void
  onOpenDocs: (url: string) => void
  /** Where "OK" is remembered, so this and the other notice never hide each other. */
  storageKey: string
  className?: string
}

/** Shown until someone answers, or until reports start. */
export function TelemetryNotice({ info, onShown, onTurnOff, onOpenDocs, storageKey, className }: NoticeProps) {
  const [dismissed, setDismissed] = useState(() => localStorage.getItem(storageKey))
  const waiting = info.notice_due || (!!info.sends_from && Date.parse(info.sends_from) > Date.now())
  // Dismissing remembers which notice was read, so a later, different one still shows.
  const open = info.enabled && waiting && (info.notice_due || dismissed !== info.sends_from)

  const shown = useRef(false)
  useEffect(() => {
    if (!open || !info.notice_due || shown.current) return
    shown.current = true
    onShown()
  }, [open, info.notice_due, onShown])

  if (!open) return null

  function dismiss() {
    const value = info.sends_from ?? ''
    localStorage.setItem(storageKey, value)
    setDismissed(value)
  }

  return (
    <Banner role="status" variant="inline" status="default" className={className}>
      <BannerDescription>
        Hoplet sends anonymous usage counts and error codes to help improve it.
      </BannerDescription>
      <BannerActions>
        <BannerAction onClick={onTurnOff}>Turn off</BannerAction>
        <BannerAction onClick={() => onOpenDocs(TELEMETRY_DOCS_URL)}>What’s sent</BannerAction>
        <BannerAction onClick={dismiss} disabled={info.notice_due}>
          OK
        </BannerAction>
      </BannerActions>
    </Banner>
  )
}

interface PanelProps {
  info: TelemetryInfo
  pending?: boolean
  canChange?: boolean
  onChange: (enabled: boolean) => void
  /** Fetches the report that would be sent now. */
  loadReport: () => Promise<unknown>
  onOpenDocs: (url: string) => void
}

export function TelemetryPanel({ info, pending, canChange = true, onChange, loadReport, onOpenDocs }: PanelProps) {
  const [open, setOpen] = useState(false)
  const [report, setReport] = useState<string | null>(null)
  const [error, setError] = useState<string | null>(null)

  async function view() {
    setReport(null)
    setError(null)
    setOpen(true)
    try {
      setReport(JSON.stringify(await loadReport(), null, 2))
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e))
    }
  }

  return (
    <Panel title="Telemetry" flush>
      <div className="flex flex-wrap items-center justify-between gap-x-4 gap-y-2 px-4 py-3">
        <div className="min-w-0">
          <div className="text-body font-medium text-foreground">Send anonymous usage reports</div>
          <div className="mt-0.5 text-caption text-muted-foreground">{caption(info)}</div>
        </div>
        <div className="flex shrink-0 items-center gap-2">
          <Button type="button" variant="ghost" size="compact" onClick={() => onOpenDocs(TELEMETRY_DOCS_URL)}>
            What’s sent
          </Button>
          <Button type="button" variant="ghost" size="compact" onClick={() => void view()}>
            View data
          </Button>
          <Switch
            aria-label="Send anonymous usage reports"
            size="compact"
            checked={info.enabled}
            disabled={pending || !canChange || !info.available || !!info.locked_by}
            onToggle={() => onChange(!info.enabled)}
          />
        </div>
      </div>
      <Dialog open={open} onOpenChange={setOpen}>
        <DialogContent size="lg">
          <DialogHeader>
            <DialogTitle>Next report</DialogTitle>
            <DialogDescription>
              {info.enabled ? 'Exactly what would be sent now.' : 'Telemetry is off, so this won’t be sent.'}
            </DialogDescription>
          </DialogHeader>
          <pre
            aria-busy={!report && !error}
            tabIndex={0}
            className="max-h-[50vh] overflow-auto rounded-lg border border-border/80 bg-surface/70 p-3 font-mono text-caption text-foreground"
          >
            {error ?? report ?? 'Loading…'}
          </pre>
        </DialogContent>
      </Dialog>
    </Panel>
  )
}

function caption(info: TelemetryInfo): string {
  if (!info.available) return 'Not part of this build. Nothing is sent.'
  if (info.locked_by) return `Turned off by ${info.locked_by}.`
  if (!info.enabled) return 'Nothing is sent.'
  const when = (iso: string) => new Date(iso).toLocaleString(undefined, { dateStyle: 'medium', timeStyle: 'short' })
  if (info.last_sent) return `At most once a day. Last sent ${when(info.last_sent)}.`
  if (info.sends_from && Date.parse(info.sends_from) > Date.now()) return `Nothing is sent before ${when(info.sends_from)}.`
  return 'At most once a day.'
}
