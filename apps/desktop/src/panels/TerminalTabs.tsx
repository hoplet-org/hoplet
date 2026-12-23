import '@xterm/xterm/css/xterm.css'
import { FitAddon } from '@xterm/addon-fit'
import { Terminal } from '@xterm/xterm'
import { Plus, RotateCw, Terminal as TerminalIcon, X } from 'lucide-react'
import { useCallback, useEffect, useRef, useState } from 'react'
import { toast } from '@hoplet/ui/toast'
import { EmptyState } from '@hoplet/ui/app/state'
import { Button } from '@hoplet/ui/button'
import { Select, SelectContent, SelectItem, SelectTrigger } from '@hoplet/ui/select'
import { terminalTheme } from '@hoplet/ui/terminal-theme'
import { desktopApi } from '@/lib/ipc'
import { usePreferences } from '@/lib/preferences'
import type { ComposeServiceStatus } from '@/lib/types'
import { cn } from '@hoplet/ui/lib/utils'

interface TerminalTab {
  id: string
  label: string
  state: string
  service?: string | null
}

interface SingleTerminalPaneProps {
  serverId: string
  appId: string
  sessionId: string
  service?: string | null
  active: boolean
  onStateChange: (state: string) => void
}

function SingleTerminalPane({
  serverId,
  appId,
  sessionId,
  service,
  active,
  fontSize,
  isDark,
  onStateChange,
}: SingleTerminalPaneProps & { fontSize: number; isDark: boolean }) {
  const hostRef = useRef<HTMLDivElement>(null)
  const fitRef = useRef<FitAddon | null>(null)
  const termRef = useRef<Terminal | null>(null)

  useEffect(() => {
    const container = hostRef.current
    if (!container) return

    const term = new Terminal({
      cursorBlink: true,
      fontFamily: "'JetBrains Mono Variable', ui-monospace, monospace",
      fontSize,
      lineHeight: 1.35,
      scrollback: 5000,
      theme: terminalTheme(isDark),
    })
    const fit = new FitAddon()
    term.loadAddon(fit)
    term.open(container)
    fit.fit()
    termRef.current = term
    fitRef.current = fit

    const encoder = new TextEncoder()
    const dataDisp = term.onData((text) => {
      const bytes = Array.from(encoder.encode(text))
      void desktopApi.writeTerminal(sessionId, bytes)
    })

    const resizeDisp = term.onResize(({ cols, rows }) => {
      void desktopApi.resizeTerminal(sessionId, cols, rows)
    })

    const ro = new ResizeObserver(() => {
      fit.fit()
    })
    ro.observe(container)

    onStateChange('connecting')
    void desktopApi
      .openTerminal(
        serverId,
        appId,
        sessionId,
        term.cols || 80,
        term.rows || 24,
        (frame) => {
          if (frame.type === 'output') {
            term.write(new Uint8Array(frame.data))
          } else if (frame.type === 'state') {
            onStateChange(frame.state)
            if (frame.state === 'error' && frame.message) {
              term.writeln(`\r\n\x1b[31m[terminal error: ${frame.message}]\x1b[0m`)
            } else if (frame.state === 'closed') {
              term.writeln('\r\n\x1b[90m[session closed]\x1b[0m')
            }
          }
        },
        service ?? null,
      )
      .catch((err) => {
        onStateChange('error')
        toast.error(String(err))
        term.writeln(`\x1b[31mFailed to open terminal: ${String(err)}\x1b[0m`)
      })

    return () => {
      ro.disconnect()
      dataDisp.dispose()
      resizeDisp.dispose()
      void desktopApi.closeTerminal(sessionId)
      term.dispose()
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [appId, serverId, service, sessionId])

  useEffect(() => {
    if (termRef.current) {
      termRef.current.options.theme = terminalTheme(isDark)
    }
  }, [isDark])

  useEffect(() => {
    if (termRef.current) {
      termRef.current.options.fontSize = fontSize
      fitRef.current?.fit()
    }
  }, [fontSize])

  useEffect(() => {
    if (active) {
      fitRef.current?.fit()
      termRef.current?.focus()
    }
  }, [active])

  return (
    <div
      ref={hostRef}
      style={{ backgroundColor: terminalTheme(isDark).background }}
      className={cn('h-full w-full p-2.5', active ? 'block' : 'hidden')}
    />
  )
}

interface TerminalTabsProps {
  serverId: string
  appId: string
  appName: string
  isRunning: boolean
  autoOpen?: boolean
  composeServices?: ComposeServiceStatus[]
  initialService?: string | null
}

export function TerminalTabs({
  serverId,
  appId,
  appName,
  isRunning,
  autoOpen = false,
  composeServices,
  initialService,
}: TerminalTabsProps) {
  const { prefs, resolvedTheme } = usePreferences()
  const isDark = resolvedTheme === 'dark'
  const runningServices = composeServices?.filter((s) => s.status === 'running') ?? []
  const selectableServices = composeServices ?? []
  const defaultService =
    initialService ??
    runningServices.find((s) => s.is_primary)?.name ??
    runningServices[0]?.name ??
    selectableServices.find((s) => s.is_primary)?.name ??
    selectableServices[0]?.name ??
    null
  const [selectedService, setSelectedService] = useState<string>(defaultService ?? '')
  const [tabs, setTabs] = useState<TerminalTab[]>([])
  const [activeId, setActiveId] = useState<string | null>(null)
  const counterRef = useRef(1)
  const didAutoOpenRef = useRef(false)

  useEffect(() => {
    if (initialService) {
      setSelectedService(initialService)
    } else if (!selectedService && defaultService) {
      setSelectedService(defaultService)
    }
  }, [defaultService, initialService, selectedService])

  const openNewTab = useCallback(
    (svcOverride?: string | null) => {
      const targetSvc =
        composeServices && composeServices.length > 0
          ? (svcOverride ?? (selectedService || defaultService))
          : null
      const n = counterRef.current++
      const id = `term-${serverId}-${appId}-${targetSvc ?? 'app'}-${n}-${Date.now()}`
      const label = targetSvc ? `${targetSvc} #${n}` : `shell #${n}`
      setTabs((prev) => [...prev, { id, label, state: 'connecting', service: targetSvc }])
      setActiveId(id)
    },
    [appId, composeServices, defaultService, selectedService, serverId],
  )

  useEffect(() => {
    if (autoOpen && isRunning && !didAutoOpenRef.current && tabs.length === 0) {
      didAutoOpenRef.current = true
      openNewTab(initialService)
    }
  }, [autoOpen, initialService, isRunning, openNewTab, tabs.length])

  function reconnectTab(oldTab: TerminalTab) {
    void desktopApi.closeTerminal(oldTab.id)
    const nextId = `term-${serverId}-${appId}-${counterRef.current++}-${Date.now()}`
    setTabs((prev) =>
      prev.map((t) => (t.id === oldTab.id ? { ...t, id: nextId, state: 'connecting' } : t)),
    )
    if (activeId === oldTab.id) {
      setActiveId(nextId)
    }
  }

  function closeTab(id: string) {
    void desktopApi.closeTerminal(id)
    setTabs((prev) => {
      const next = prev.filter((t) => t.id !== id)
      if (activeId === id) {
        setActiveId(next[next.length - 1]?.id ?? null)
      }
      return next
    })
  }

  if (!isRunning) {
    return (
      <EmptyState icon={TerminalIcon} title="Container is not running">
        Start or deploy <span className="font-medium text-foreground">{appName}</span> before
        opening an interactive shell.
      </EmptyState>
    )
  }

  return (
    <div className="flex min-h-[440px] flex-1 flex-col overflow-hidden rounded-xl bg-card shadow-[var(--shadow-2)]">
      <div
        role="tablist"
        aria-label="Terminal sessions"
        className="flex flex-wrap items-center gap-1.5 border-b border-border/80 bg-surface/60 px-3 py-2"
      >
        {tabs.map((tab) => (
          <div
            key={tab.id}
            className={cn(
              'group flex items-center rounded-lg transition-colors',
              tab.id === activeId
                ? 'bg-active font-medium text-foreground'
                : 'text-muted-foreground hover:bg-hover hover:text-foreground',
            )}
          >
            <button
              type="button"
              role="tab"
              aria-selected={tab.id === activeId}
              onClick={() => setActiveId(tab.id)}
              className="flex items-center gap-2 rounded-l-lg py-1.5 pl-3 pr-1.5 text-body outline-none focus-visible:ring-1 focus-visible:ring-ring"
            >
              <span
                aria-hidden="true"
                className={cn(
                  'size-2 rounded-full',
                  tab.state === 'connected'
                    ? 'bg-ok'
                    : tab.state === 'connecting'
                      ? 'bg-warn'
                      : tab.state === 'error'
                        ? 'bg-fail'
                        : 'bg-idle',
                )}
              />
              <span className="font-mono">{tab.label}</span>
            </button>
            <div className="flex items-center gap-0.5 pr-1.5">
              {(tab.state === 'closed' || tab.state === 'error') && (
                <button
                  type="button"
                  onClick={() => reconnectTab(tab)}
                  title="Reconnect shell"
                  aria-label={`Reconnect ${tab.label}`}
                  className="rounded p-0.5 text-primary hover:bg-hover"
                >
                  <RotateCw className="size-3.5" />
                </button>
              )}
              <button
                type="button"
                onClick={() => closeTab(tab.id)}
                aria-label={`Close ${tab.label}`}
                className="rounded p-0.5 text-muted-foreground hover:bg-hover hover:text-foreground"
              >
                <X className="size-3.5" />
              </button>
            </div>
          </div>
        ))}
        {selectableServices.length > 0 && (
          <Select value={selectedService} onValueChange={setSelectedService}>
            <SelectTrigger className="w-[165px]" placeholder="Select service" />
            <SelectContent>
              {selectableServices.map((svc, idx) => (
                <SelectItem key={svc.name} index={idx} value={svc.name}>
                  {svc.name}
                  {svc.status !== 'running' ? ` (${svc.status.replace('_', ' ')})` : ''}
                </SelectItem>
              ))}
            </SelectContent>
          </Select>
        )}
        <Button
          type="button"
          variant="ghost"
          size="compact"
          leadingIcon={Plus}
          onClick={() => openNewTab()}
        >
          New shell
        </Button>
      </div>

      <div className="relative min-h-0 flex-1 bg-terminal">
        {tabs.length === 0 ? (
          <div className="flex h-full flex-col items-center justify-center p-10 text-center">
            <div className="mb-3.5 flex size-11 items-center justify-center rounded-xl bg-white/5 text-primary">
              <TerminalIcon className="size-5" strokeWidth={1.6} />
            </div>
            <div className="text-subtitle font-medium text-terminal-foreground">
              {selectableServices.length > 0 ? 'Compose Service Shell' : 'Container Shell'}
            </div>
            <p className="mt-1.5 max-w-sm text-body leading-relaxed text-terminal-muted">
              {selectableServices.length > 0
                ? 'Select a running service above to open an interactive shell.'
                : `Open an interactive shell inside ${appName}.`}
            </p>
            <Button
              type="button"
              variant="primary"
              leadingIcon={TerminalIcon}
              onClick={() => openNewTab()}
              className="mt-5"
            >
              {selectedService ? `Open shell in ${selectedService}` : 'Open Shell'}
            </Button>
          </div>
        ) : (
          tabs.map((tab) => (
            <SingleTerminalPane
              key={tab.id}
              serverId={serverId}
              appId={appId}
              sessionId={tab.id}
              service={tab.service}
              active={tab.id === activeId}
              fontSize={prefs.logFontSize}
              isDark={isDark}
              onStateChange={(st) =>
                setTabs((prev) => prev.map((t) => (t.id === tab.id ? { ...t, state: st } : t)))
              }
            />
          ))
        )}
      </div>
    </div>
  )
}
