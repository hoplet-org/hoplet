import { terminalTheme } from '@hoplet/ui/terminal-theme'
import { FitAddon } from '@xterm/addon-fit'
import { Terminal as Xterm } from '@xterm/xterm'
import '@xterm/xterm/css/xterm.css'
import { RotateCw } from 'lucide-react'
import { useEffect, useRef, useState } from 'react'

import { Status } from '@/components/app/state'
import { Button } from '@/components/ui/button'
import { usePreferences } from '@/lib/preferences'
import { cn } from '@hoplet/ui/lib/utils'

type Phase = 'connecting' | 'open' | 'closed'

function isDarkMode(): boolean {
  return document.documentElement.classList.contains('dark')
}

/**
 * An interactive shell in an app's container, over the terminal WebSocket.
 * Binary frames carry terminal bytes both ways; a JSON text frame resizes.
 */
export default function Terminal({
  appId,
  service,
  className,
}: {
  appId: string
  service?: string
  className?: string
}) {
  const host = useRef<HTMLDivElement>(null)
  const termRef = useRef<Xterm | null>(null)
  const fitRef = useRef<FitAddon | null>(null)
  const { prefs } = usePreferences()
  const [phase, setPhase] = useState<Phase>('connecting')
  const [reason, setReason] = useState('')
  const [attempt, setAttempt] = useState(0)

  useEffect(() => {
    const el = host.current
    if (!el) return
    setPhase('connecting')
    setReason('')

    const term = new Xterm({
      cursorBlink: true,
      fontFamily: getComputedStyle(document.documentElement).getPropertyValue('--font-mono') || 'monospace',
      fontSize: prefs.logFontSize,
      lineHeight: 1.25,
      scrollback: 5000,
      theme: terminalTheme(isDarkMode()),
    })
    const fit = new FitAddon()
    termRef.current = term
    fitRef.current = fit
    term.loadAddon(fit)
    term.open(el)
    fit.fit()

    const scheme = location.protocol === 'https:' ? 'wss' : 'ws'
    const serviceQuery = service ? `&service=${encodeURIComponent(service)}` : ''
    const socket = new WebSocket(
      `${scheme}://${location.host}/api/v1/apps/${encodeURIComponent(appId)}/terminal?cols=${term.cols}&rows=${term.rows}${serviceQuery}`,
    )
    socket.binaryType = 'arraybuffer'
    const encoder = new TextEncoder()
    let opened = false

    socket.onopen = () => {
      opened = true
      setPhase('open')
      term.focus()
    }
    socket.onmessage = (e) => {
      if (e.data instanceof ArrayBuffer) term.write(new Uint8Array(e.data))
    }
    socket.onclose = (e) => {
      setPhase('closed')
      // A refused upgrade gives the browser no status or body to show.
      setReason(e.reason || (opened ? 'The connection was lost' : 'Could not open a shell. Is the app still running?'))
    }

    const send = (data: string | Uint8Array<ArrayBuffer>) => {
      if (socket.readyState === WebSocket.OPEN) socket.send(data)
    }
    const input = term.onData((data) => send(encoder.encode(data)))
    const binary = term.onBinary((data) => send(Uint8Array.from(data, (c) => c.charCodeAt(0))))
    const resized = term.onResize(({ cols, rows }) => send(JSON.stringify({ type: 'resize', cols, rows })))

    // One fit per frame however often the layout changes.
    let frame = 0
    const sizes = new ResizeObserver(() => {
      frame ||= requestAnimationFrame(() => {
        frame = 0
        fit.fit()
      })
    })
    sizes.observe(el)

    const themes = new MutationObserver(() => {
      term.options.theme = terminalTheme(isDarkMode())
    })
    themes.observe(document.documentElement, { attributes: true, attributeFilter: ['class'] })

    return () => {
      cancelAnimationFrame(frame)
      sizes.disconnect()
      themes.disconnect()
      input.dispose()
      binary.dispose()
      resized.dispose()
      socket.onclose = null
      socket.close()
      term.dispose()
      termRef.current = null
      fitRef.current = null
    }
  }, [appId, attempt, service])

  useEffect(() => {
    const term = termRef.current
    if (!term) return
    term.options.fontSize = prefs.logFontSize
    fitRef.current?.fit()
  }, [prefs.logFontSize])

  return (
    <div className={cn('flex min-h-0 flex-col overflow-hidden rounded-xl border border-border/80 bg-surface', className)}>
      <div className="flex h-10 shrink-0 items-center gap-3 border-b border-border/80 bg-card pr-2 pl-3">
        <div className="flex min-w-0 flex-1 items-center gap-2 text-body text-muted-foreground" aria-live="polite">
          {phase === 'open' ? (
            <Status tone="ok" className="shrink-0">{service ? `Connected · ${service}` : 'Connected'}</Status>
          ) : phase === 'connecting' ? (
            <Status tone="busy" className="shrink-0">{service ? `Connecting · ${service}` : 'Connecting'}</Status>
          ) : (
            <>
              <Status tone="idle" className="shrink-0">Disconnected</Status>
              {reason ? (
                <span className="min-w-0 truncate text-caption text-muted-foreground" title={reason}>
                  {reason}
                </span>
              ) : null}
            </>
          )}
        </div>
        {phase === 'closed' ? (
          <Button variant="ghost" size="sm" onClick={() => setAttempt((n) => n + 1)}>
            <RotateCw data-icon="inline-start" />
            New shell
          </Button>
        ) : null}
      </div>
      <div ref={host} className={cn('min-h-0 flex-1 p-2', phase === 'closed' && 'opacity-60')} />
    </div>
  )
}
