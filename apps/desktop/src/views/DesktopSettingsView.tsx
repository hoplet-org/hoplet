import { useQuery, useQueryClient } from '@tanstack/react-query'
import {
  Activity,
  ArrowDown,
  ArrowUp,
  Bot,
  Check,
  Copy,
  ExternalLink,
  Info,
  KeyRound,
  Keyboard,
  Minus,
  Monitor,
  Moon,
  Palette,
  Pencil,
  Play,
  Plus,
  RefreshCw,
  RotateCcw,
  Server,
  ShieldAlert,
  ShieldCheck,
  Sliders,
  Sun,
  Terminal,
  Trash2,
  X,
} from 'lucide-react'
import { useEffect, useRef, useState, type ComponentType } from 'react'
import { Page, Panel } from '@hoplet/ui/app/page'
import { EmptyState, Status, statusTone } from '@hoplet/ui/app/state'
import { Badge } from '@hoplet/ui/badge'
import { Banner, BannerAction, BannerActions, BannerDescription, BannerTitle } from '@hoplet/ui/banner'
import { Button } from '@hoplet/ui/button'
import { ConfirmDialog } from '@hoplet/ui/confirm-dialog'
import { Input } from '@hoplet/ui/input'
import { copyText } from '@hoplet/ui/lib/clipboard'
import { KeyCaps } from '@hoplet/ui/lib/key-cap'
import { Switch } from '@hoplet/ui/switch'
import { Tabs, TabsItem } from '@hoplet/ui/tabs'
import { toast } from '@hoplet/ui/toast'
import { SegmentedControl } from '../components/SegmentedControl'
import {
  ACCENT_COLORS,
  accentHex,
  formatDurationMs,
  formatExactTime,
  healthLabel,
  initials,
  MOD_KEY,
  relativeTime,
} from '@/lib/format'
import { TelemetrySettings } from '../components/Telemetry'
import { desktopApi } from '@/lib/ipc'
import { summarizeTokenStorage } from '@/lib/tokenStorage'
import {
  MAX_ZOOM,
  MIN_ZOOM,
  SURFACE_PRESETS,
  ZOOM_PRESETS,
  usePreferences,
  type DefaultSection,
  type LogFontSize,
  type SidebarLayout,
  type ThemeMode,
  type TimeStyle,
  type TimeZoneMode,
  type UiDensity,
} from '@/lib/preferences'
import type { ShapeVariant } from '@hoplet/ui/lib/shape-context'
import type { ServerView } from '@/lib/types'
import { checkForUpdates, downloadUpdate, installUpdate, useDesktopUpdate } from '@/lib/updates'
import { updateBanner } from '@/lib/updateStatus'
import { cn } from '@hoplet/ui/lib/utils'

export type DesktopSettingsTab = 'general' | 'appearance' | 'servers' | 'cli' | 'updates'

interface DesktopSettingsViewProps {
  tab: DesktopSettingsTab
  onTabChange: (tab: DesktopSettingsTab) => void
  onClose?: () => void
  lastSwitchMs?: number | null
  servers: ServerView[]
  activeServerId: string | null
  onSelectServer: (id: string) => void
  onAddServer: () => void
  onReauthServer?: (server: ServerView) => void
  onVerifyTlsServer?: (server: ServerView) => void
  onRemoveServer: (id: string) => Promise<void>
  onReorderServers: (orderedIds: string[]) => void
}

const SERVER_ACCENT_KEYS = Object.keys(ACCENT_COLORS)

async function copy(text: string, done: string) {
  if (await copyText(text)) toast.success(done)
  else toast.error('Copy blocked. Select the text.')
}

function SettingRow({
  title,
  description,
  children,
  stacked = false,
}: {
  title: string
  description?: React.ReactNode
  children: React.ReactNode
  stacked?: boolean
}) {
  return (
    <div
      className={cn(
        'px-4 py-3',
        stacked ? 'space-y-2.5' : 'flex flex-wrap items-center justify-between gap-x-4 gap-y-2',
      )}
    >
      <div className="min-w-0">
        <div className="text-body font-medium text-foreground">{title}</div>
        {description ? (
          <div className="mt-0.5 text-caption text-muted-foreground">{description}</div>
        ) : null}
      </div>
      <div className={cn(!stacked && 'shrink-0')}>{children}</div>
    </div>
  )
}

function CopyableCodeRow({ label, command }: { label: string; command: string }) {
  return (
    <div className="flex items-start justify-between gap-3 rounded-lg border border-border/80 bg-surface/70 px-3.5 py-2.5">
      <div className="min-w-0 flex-1">
        <div className="text-caption font-medium text-muted-foreground">{label}</div>
        <code className="mt-0.5 block whitespace-pre-wrap break-all font-mono text-caption text-foreground">
          {command}
        </code>
      </div>
      <Button
        type="button"
        variant="ghost"
        size="icon-compact"
        aria-label={`Copy ${label}`}
        onClick={() => void copy(command, `Copied ${label}`)}
      >
        <Copy />
      </Button>
    </div>
  )
}

export function DesktopSettingsView({
  tab,
  onTabChange,
  onClose,
  lastSwitchMs = null,
  servers,
  activeServerId,
  onSelectServer,
  onAddServer,
  onReauthServer,
  onVerifyTlsServer,
  onRemoveServer,
  onReorderServers,
}: DesktopSettingsViewProps) {
  const qc = useQueryClient()
  const { prefs, resolvedTheme, updatePrefs, zoomIn, zoomOut, resetZoom, resetPrefs } =
    usePreferences()
  const [mcpClientTab, setMcpClientTab] = useState<'claude-code' | 'json' | 'codex'>('claude-code')
  const [editingServerId, setEditingServerId] = useState<string | null>(null)
  const [editName, setEditName] = useState('')
  const [editAccent, setEditAccent] = useState('emerald')
  const [savingServer, setSavingServer] = useState(false)
  const [confirmRemove, setConfirmRemove] = useState<ServerView | null>(null)
  const [confirmReset, setConfirmReset] = useState(false)
  const update = useDesktopUpdate()
  const [benchRunning, setBenchRunning] = useState(false)
  const [benchResult, setBenchResult] = useState<{
    lines_generated: number
    scheduled_lines: number
    target_lines_per_sec: number
    target_duration_ms: number
    elapsed_ms: number
    timer_overrun_ms: number
    actual_lines_per_sec: number
    batches_emitted: number
    dropped_lines: number
    ipc_batches_received: number
    ui_frames: number
    avg_ui_fps: number
    max_frame_gap_ms: number
  } | null>(null)
  const benchStreamRef = useRef<string | null>(null)
  const benchRafRef = useRef<number | null>(null)

  useEffect(() => {
    return () => {
      if (benchRafRef.current !== null) {
        cancelAnimationFrame(benchRafRef.current)
      }
      if (benchStreamRef.current) {
        void desktopApi.stopLogStream(benchStreamRef.current)
      }
    }
  }, [])

  async function runLogBenchmark() {
    if (benchRunning) return
    const streamId = `bench-${Date.now()}`
    benchStreamRef.current = streamId
    setBenchRunning(true)
    setBenchResult(null)

    let ipcBatches = 0
    let uiFrames = 0
    let maxFrameGapMs = 0
    const startedAt = performance.now()
    let lastFrameAt = startedAt
    let active = true

    const stopRaf = () => {
      active = false
      if (benchRafRef.current !== null) {
        cancelAnimationFrame(benchRafRef.current)
        benchRafRef.current = null
      }
    }

    const tickFrame = (now: number) => {
      if (!active) return
      const gap = now - lastFrameAt
      lastFrameAt = now
      if (uiFrames > 0 && gap > maxFrameGapMs) {
        maxFrameGapMs = gap
      }
      uiFrames += 1
      benchRafRef.current = requestAnimationFrame(tickFrame)
    }
    benchRafRef.current = requestAnimationFrame(tickFrame)

    try {
      await desktopApi.startLogBenchmark(streamId, 5000, 3, (frame) => {
        if (frame.type === 'batch') {
          ipcBatches += 1
        } else if (frame.type === 'bench_summary') {
          stopRaf()
          const uiDurationSec = Math.max(0.001, (performance.now() - startedAt) / 1000)
          const avgFps = uiFrames / uiDurationSec
          setBenchResult({
            lines_generated: frame.lines_generated,
            scheduled_lines: frame.scheduled_lines,
            target_lines_per_sec: frame.target_lines_per_sec,
            target_duration_ms: frame.target_duration_ms,
            elapsed_ms: frame.elapsed_ms,
            timer_overrun_ms: frame.timer_overrun_ms,
            actual_lines_per_sec: frame.actual_lines_per_sec,
            batches_emitted: frame.batches_emitted,
            dropped_lines: frame.dropped_lines,
            ipc_batches_received: ipcBatches,
            ui_frames: uiFrames,
            avg_ui_fps: avgFps,
            max_frame_gap_ms: maxFrameGapMs,
          })
          setBenchRunning(false)
          benchStreamRef.current = null
        } else if (frame.type === 'status' && (frame.state === 'ended' || frame.state === 'error')) {
          stopRaf()
          setBenchRunning(false)
          benchStreamRef.current = null
        }
      })
    } catch (e) {
      stopRaf()
      toast.error(String(e))
      setBenchRunning(false)
      benchStreamRef.current = null
    }
  }

  const appInfoQuery = useQuery({
    queryKey: ['desktop', 'app-info'],
    queryFn: () => desktopApi.getAppInfo(),
  })

  const perfQuery = useQuery({
    queryKey: ['desktop', 'perf-diagnostics'],
    queryFn: () => desktopApi.getPerfDiagnostics(),
    enabled: tab === 'updates',
  })

  const sampleIso = new Date(Date.now() - 4 * 60_000).toISOString()
  const zoomPercent = Math.round(prefs.zoom * 100)
  const appInfo = appInfoQuery.data
  const tokenStorage = summarizeTokenStorage(appInfo)

  const tabs: {
    id: DesktopSettingsTab
    label: string
    icon: ComponentType<{ size?: number; strokeWidth?: number; className?: string }>
  }[] = [
    { id: 'general', label: 'General', icon: Sliders },
    { id: 'appearance', label: 'Appearance', icon: Palette },
    { id: 'servers', label: servers.length ? `Servers (${servers.length})` : 'Servers', icon: Server },
    { id: 'cli', label: 'CLI & MCP', icon: Terminal },
    { id: 'updates', label: 'Versions & Updates', icon: Info },
  ]
  const activeTabIndex = Math.max(
    0,
    tabs.findIndex((t) => t.id === tab),
  )

  function beginEditServer(s: ServerView) {
    setEditingServerId(s.id)
    setEditName(s.name)
    setEditAccent(s.accent || 'emerald')
  }

  async function saveEditServer(id: string) {
    if (!editName.trim()) return
    setSavingServer(true)
    try {
      await desktopApi.updateServer(id, {
        name: editName.trim(),
        accent: editAccent,
      })
      toast.success('Updated server profile')
      setEditingServerId(null)
      await qc.invalidateQueries({ queryKey: ['desktop', 'servers'] })
    } catch (e) {
      toast.error(String(e))
    } finally {
      setSavingServer(false)
    }
  }

  function moveServer(index: number, delta: -1 | 1) {
    const target = index + delta
    if (target < 0 || target >= servers.length) return
    const ids = servers.map((s) => s.id)
    const [moved] = ids.splice(index, 1)
    ids.splice(target, 0, moved)
    onReorderServers(ids)
  }

  const activeServer = servers.find((s) => s.id === activeServerId) ?? servers[0] ?? null
  const banner = updateBanner(update, relativeTime(update.result?.checked_at ?? ''))
  const hopletBin = appInfo?.cli.binary_path || 'hoplet'
  const mcpSnippet = JSON.stringify(
    {
      mcpServers: {
        hoplet: {
          command: hopletBin,
          args: ['mcp'],
        },
      },
    },
    null,
    2,
  )
  const claudeCodeCmd = `claude mcp add hoplet -- ${hopletBin} mcp`
  const codexCmd = `codex mcp add hoplet -- ${hopletBin} mcp`

  return (
    <Page
      title="App Settings"
      description={
        <span className="inline-flex flex-wrap items-center gap-2 font-mono text-caption">
          <span className="font-sans">Saved locally on this machine</span>
          {appInfo && (
            <>
              <span>·</span>
              <span>v{appInfo.app_version}</span>
              <span>·</span>
              <span>
                {appInfo.os}/{appInfo.arch}
              </span>
            </>
          )}
        </span>
      }
      actions={
        onClose ? (
          <Button type="button" variant="tertiary" size="compact" leadingIcon={X} onClick={onClose}>
            Done
          </Button>
        ) : undefined
      }
    >
      {appInfo?.registry_recovery_notice && (
        <Banner role="alert" status="warning" contrast="high" size="compact">
          <BannerTitle>Server registry recovered</BannerTitle>
          <BannerDescription>{appInfo.registry_recovery_notice}</BannerDescription>
        </Banner>
      )}

      {tokenStorage.legacyFilePath && (
        <Banner role="alert" status="warning" contrast="high" size="compact">
          <BannerTitle>Legacy plaintext token file found</BannerTitle>
          <BannerDescription>
            Hoplet Desktop no longer reads or writes this file. Revoke old device tokens on your
            server, then delete{' '}
            <span className="break-all font-mono">{tokenStorage.legacyFilePath}</span> manually.
          </BannerDescription>
        </Banner>
      )}

      <div className="scroll-fade-x overflow-x-auto border-b border-border/80 pb-2.5 scrollbar-hide">
        <Tabs
          variant="underline"
          size="compact"
          selectedIndex={activeTabIndex}
          onSelect={(idx) => {
            const next = tabs[idx]
            if (next) onTabChange(next.id)
          }}
          aria-label="App settings sections"
        >
          {tabs.map((item, idx) => (
            <TabsItem key={item.id} index={idx} label={item.label} />
          ))}
        </Tabs>
      </div>

      {/* GENERAL */}
      {tab === 'general' && (
        <div className="space-y-4">
          <Panel title="Workspace" flush>
            <div className="divide-y divide-border/80">
              <SettingRow
                title="Default landing view"
                description="Opens first on launch or when pairing a new server."
              >
                <SegmentedControl<DefaultSection>
                  aria-label="Default landing view"
                  value={prefs.defaultSection}
                  onChange={(defaultSection) => updatePrefs({ defaultSection })}
                  options={[
                    { value: 'overview', label: 'Overview' },
                    { value: 'apps', label: 'Apps' },
                    { value: 'databases', label: 'Databases' },
                    { value: 'topology', label: 'Topology' },
                    { value: 'local', label: 'Local Repos' },
                  ]}
                />
              </SettingRow>

              <SettingRow title="Navigation sidebar">
                <SegmentedControl<SidebarLayout>
                  aria-label="Navigation sidebar layout"
                  value={prefs.sidebarLayout}
                  onChange={(sidebarLayout) => updatePrefs({ sidebarLayout })}
                  options={[
                    { value: 'expanded', label: 'Expanded' },
                    { value: 'compact', label: 'Icon only' },
                  ]}
                />
              </SettingRow>

              <SettingRow title="Sidebar shortcut hints">
                <Switch
                  aria-label="Show sidebar shortcut hints"
                  size="compact"
                  checked={prefs.showShortcutHints}
                  onToggle={() => updatePrefs({ showShortcutHints: !prefs.showShortcutHints })}
                />
              </SettingRow>

              <SettingRow
                title="Event notifications"
                description="In-app toasts and OS alerts for deploy results and container crashes."
              >
                <Switch
                  aria-label="Enable event notifications"
                  size="compact"
                  checked={prefs.notificationsEnabled}
                  onToggle={() =>
                    updatePrefs({ notificationsEnabled: !prefs.notificationsEnabled })
                  }
                />
              </SettingRow>
            </div>
          </Panel>

          <Panel title="Logs, Terminal & Time" flush>
            <div className="divide-y divide-border/80">
              <SettingRow title="Log & terminal font size">
                <SegmentedControl<LogFontSize>
                  aria-label="Log and terminal font size"
                  value={prefs.logFontSize}
                  onChange={(logFontSize) => updatePrefs({ logFontSize })}
                  options={[
                    { value: 12, label: '12px' },
                    { value: 13, label: '13px' },
                    { value: 14, label: '14px' },
                    { value: 15, label: '15px' },
                  ]}
                />
              </SettingRow>

              <SettingRow title="Wrap long log lines">
                <Switch
                  aria-label="Wrap long log lines"
                  size="compact"
                  checked={prefs.logWrap}
                  onToggle={() => updatePrefs({ logWrap: !prefs.logWrap })}
                />
              </SettingRow>

              <SettingRow
                title="Timestamps"
                description={
                  <span className="font-mono tabular-nums">
                    <span className="text-foreground">{relativeTime(sampleIso)}</span> ·{' '}
                    <span>{formatExactTime(sampleIso)}</span>
                  </span>
                }
              >
                <div className="flex flex-wrap items-center gap-2">
                  <SegmentedControl<TimeStyle>
                    aria-label="Timestamp style"
                    value={prefs.timeStyle}
                    onChange={(timeStyle) => updatePrefs({ timeStyle })}
                    options={[
                      { value: 'relative', label: 'Relative' },
                      { value: 'exact', label: 'Exact' },
                    ]}
                  />
                  <SegmentedControl<TimeZoneMode>
                    aria-label="Timezone"
                    value={prefs.timeZone}
                    onChange={(timeZone) => updatePrefs({ timeZone })}
                    options={[
                      { value: 'local', label: 'Local' },
                      { value: 'utc', label: 'UTC' },
                    ]}
                  />
                </div>
              </SettingRow>
            </div>
          </Panel>

          <Panel
            title={
              <>
                <Keyboard className="size-4 text-muted-foreground" />
                Keyboard Shortcuts
              </>
            }
          >
            <div className="grid grid-cols-1 gap-x-8 text-body sm:grid-cols-2">
              {[
                { label: 'Command menu', keys: [MOD_KEY, 'K'] },
                { label: 'Switch server (1–9)', keys: [MOD_KEY, '1-9'] },
                { label: 'Add Hoplet server', keys: [MOD_KEY, 'N'] },
                { label: 'App settings', keys: [MOD_KEY, ','] },
                { label: 'Zoom in / out', keys: [MOD_KEY, '+/-'] },
                { label: 'Reset zoom to 100%', keys: [MOD_KEY, '0'] },
              ].map((row, idx) => (
                <div
                  key={row.label}
                  className={cn(
                    'flex items-center justify-between border-b border-border/50 py-2',
                    idx === 5 && 'border-b-0',
                    idx >= 4 && 'sm:border-b-0',
                  )}
                >
                  <span className="text-muted-foreground">{row.label}</span>
                  <KeyCaps keys={row.keys} />
                </div>
              ))}
            </div>
          </Panel>

          <Panel flush>
            <div className="flex flex-wrap items-center justify-between gap-4 px-4 py-3.5">
              <div className="min-w-0">
                <div className="text-body font-medium text-foreground">Reset Preferences</div>
                <div className="mt-0.5 text-caption text-muted-foreground">
                  Restores theme, zoom, sidebar, log, and notification defaults. Paired servers stay
                  intact.
                </div>
              </div>
              <Button
                type="button"
                variant="tertiary"
                size="compact"
                leadingIcon={RotateCcw}
                onClick={() => setConfirmReset(true)}
              >
                Reset Defaults
              </Button>
            </div>
          </Panel>
          <TelemetrySettings />
        </div>
      )}

      {/* APPEARANCE */}
      {tab === 'appearance' && (
        <div className="space-y-4">
          <Panel flush>
            <div className="divide-y divide-border/80">
              <SettingRow
                title="Interface zoom"
                description={`Shortcuts: ${MOD_KEY}+ / ${MOD_KEY}− / ${MOD_KEY}0 or ${MOD_KEY}+Scroll.`}
                stacked
              >
                <div className="flex flex-wrap items-center gap-2.5">
                  <div className="inline-flex items-center gap-1 rounded-lg border border-border bg-surface p-1">
                    <Button
                      type="button"
                      variant="ghost"
                      size="icon-compact"
                      onClick={zoomOut}
                      disabled={prefs.zoom <= MIN_ZOOM}
                      aria-label="Zoom out"
                    >
                      <Minus />
                    </Button>
                    <span className="min-w-[54px] text-center font-mono text-body font-medium text-foreground tabular-nums">
                      {zoomPercent}%
                    </span>
                    <Button
                      type="button"
                      variant="ghost"
                      size="icon-compact"
                      onClick={zoomIn}
                      disabled={prefs.zoom >= MAX_ZOOM}
                      aria-label="Zoom in"
                    >
                      <Plus />
                    </Button>
                  </div>

                  <div className="flex flex-wrap items-center gap-1.5">
                    {ZOOM_PRESETS.map((preset) => {
                      const active = Math.abs(prefs.zoom - preset) < 0.01
                      return (
                        <Button
                          key={preset}
                          type="button"
                          variant={active ? 'primary' : 'tertiary'}
                          size="compact"
                          aria-pressed={active}
                          onClick={() => updatePrefs({ zoom: preset })}
                          className="font-mono tabular-nums"
                        >
                          {Math.round(preset * 100)}%
                        </Button>
                      )
                    })}
                    {prefs.zoom !== 1 && (
                      <Button type="button" variant="ghost" size="compact" onClick={resetZoom}>
                        Reset
                      </Button>
                    )}
                  </div>
                </div>
              </SettingRow>

              <SettingRow title="Theme">
                <SegmentedControl<ThemeMode>
                  aria-label="Theme"
                  value={prefs.theme}
                  onChange={(theme) => updatePrefs({ theme })}
                  options={[
                    { value: 'dark', label: 'Dark', icon: Moon },
                    { value: 'light', label: 'Light', icon: Sun },
                    { value: 'system', label: 'System', icon: Monitor },
                  ]}
                />
              </SettingRow>

              {resolvedTheme === 'dark' && (
                <SettingRow
                  title="Dark surface tone"
                  description="Warm Graphite matches the Hoplet web dashboard."
                  stacked
                >
                  <div className="grid grid-cols-2 gap-2.5 sm:grid-cols-4">
                    {SURFACE_PRESETS.map((preset) => {
                      const active = prefs.surface === preset.value
                      return (
                        <button
                          key={preset.value}
                          type="button"
                          aria-pressed={active}
                          onClick={() => updatePrefs({ surface: preset.value })}
                          className={cn(
                            'flex items-center gap-2.5 rounded-lg border px-3 py-2.5 text-left text-body transition-colors duration-80',
                            active
                              ? 'border-primary bg-primary/10 font-medium text-foreground'
                              : 'border-border bg-surface text-muted-foreground hover:bg-hover hover:text-foreground',
                          )}
                        >
                          <span
                            className="flex size-5 shrink-0 items-end justify-end rounded border border-white/15 p-0.5"
                            style={{ backgroundColor: preset.bg }}
                          >
                            <span
                              className="size-2.5 rounded-[2px]"
                              style={{ backgroundColor: preset.card }}
                            />
                          </span>
                          <span className="truncate">{preset.label}</span>
                        </button>
                      )
                    })}
                  </div>
                </SettingRow>
              )}

              <SettingRow title="Control density">
                <SegmentedControl<UiDensity>
                  aria-label="Control density"
                  value={prefs.density}
                  onChange={(density) => updatePrefs({ density })}
                  options={[
                    { value: 'compact', label: 'Compact' },
                    { value: 'default', label: 'Default' },
                    { value: 'comfortable', label: 'Comfortable' },
                  ]}
                />
              </SettingRow>

              <SettingRow title="Corner shape">
                <SegmentedControl<ShapeVariant>
                  aria-label="Corner shape"
                  value={prefs.shape}
                  onChange={(shape) => updatePrefs({ shape })}
                  options={[
                    { value: 'sharp', label: 'Sharp' },
                    { value: 'rounded', label: 'Rounded' },
                    { value: 'pill', label: 'Pill' },
                  ]}
                />
              </SettingRow>
            </div>
          </Panel>
        </div>
      )}

      {/* SERVERS */}
      {tab === 'servers' && (
        <div className="space-y-4">
          <Panel
            title="Paired Hoplet Servers"
            actions={
              <Button
                type="button"
                variant="primary"
                size="compact"
                leadingIcon={Plus}
                onClick={onAddServer}
              >
                Add Server
              </Button>
            }
            flush={servers.length > 0}
          >
            {servers.length === 0 ? (
              <EmptyState
                icon={Server}
                title="No Hoplet servers paired yet"
                action={
                  <Button type="button" variant="primary" leadingIcon={Plus} onClick={onAddServer}>
                    Add Hoplet Server
                  </Button>
                }
              >
                Pair a headless or full Hoplet server over public HTTPS, LAN internal CA, or Tailscale.
              </EmptyState>
            ) : (
              <div className="divide-y divide-border/80">
                {servers.map((srv, idx) => {
                  const isEditing = editingServerId === srv.id
                  const isActive = srv.id === activeServerId
                  const color = accentHex(srv.accent)

                  if (isEditing) {
                    return (
                      <form
                        key={srv.id}
                        onSubmit={(e) => {
                          e.preventDefault()
                          void saveEditServer(srv.id)
                        }}
                        className="space-y-3 bg-hover/60 px-4 py-3.5"
                      >
                        <div className="flex flex-wrap items-center gap-2.5">
                          <Input
                            size="compact"
                            type="text"
                            aria-label="Server display name"
                            value={editName}
                            onChange={(e) => setEditName(e.target.value)}
                            placeholder="Display name"
                            className="w-60"
                            autoFocus
                          />
                          <div className="flex flex-wrap items-center gap-1.5" role="group" aria-label="Server accent color">
                            {SERVER_ACCENT_KEYS.map((key) => {
                              const hex = ACCENT_COLORS[key]
                              const picked = editAccent === key
                              return (
                                <button
                                  key={key}
                                  type="button"
                                  title={key}
                                  aria-label={`Accent ${key}`}
                                  aria-pressed={picked}
                                  onClick={() => setEditAccent(key)}
                                  className={cn(
                                    'flex size-6 items-center justify-center rounded-full transition-transform',
                                    picked && 'ring-2 ring-foreground ring-offset-2 ring-offset-card scale-105',
                                  )}
                                  style={{ backgroundColor: hex }}
                                >
                                  {picked && <Check className="size-3 text-white" strokeWidth={2.5} />}
                                </button>
                              )
                            })}
                          </div>
                          <div className="ml-auto flex items-center gap-1.5">
                            <Button
                              type="submit"
                              variant="primary"
                              size="compact"
                              leadingIcon={Check}
                              loading={savingServer}
                              disabled={!editName.trim()}
                            >
                              Save
                            </Button>
                            <Button
                              type="button"
                              variant="ghost"
                              size="icon-compact"
                              aria-label="Cancel edit"
                              onClick={() => setEditingServerId(null)}
                            >
                              <X />
                            </Button>
                          </div>
                        </div>
                      </form>
                    )
                  }

                  return (
                    <div
                      key={srv.id}
                      className="flex flex-wrap items-center justify-between gap-3 px-4 py-3"
                    >
                      <div className="flex min-w-0 items-center gap-3.5">
                        <div
                          className="flex size-10 shrink-0 items-center justify-center rounded-xl text-caption font-semibold text-white shadow-[var(--shadow-2)]"
                          style={{ backgroundColor: color }}
                        >
                          {initials(srv.name)}
                        </div>
                        <div className="min-w-0">
                          <div className="flex flex-wrap items-center gap-2">
                            <span className="truncate text-body font-semibold text-foreground">
                              {srv.name}
                            </span>
                            <Status tone={statusTone(srv.health)} size="compact" variant="dot">
                              {healthLabel(srv.health)}
                            </Status>
                            {isActive && (
                              <Badge variant="solid" color="emerald" size="compact">
                                Active
                              </Badge>
                            )}
                            {srv.pinned_tls_sha256 && (
                              <Badge variant="solid" color="gray" size="compact">
                                TLS Pinned
                              </Badge>
                            )}
                          </div>
                          <div className="mt-0.5 truncate font-mono text-caption text-muted-foreground">
                            {srv.url}
                            {srv.user_email ? ` · ${srv.user_email}` : ''}
                            {srv.meta ? ` · v${srv.meta.server_version}` : ''}
                          </div>
                        </div>
                      </div>

                      <div className="flex flex-wrap items-center gap-1.5">
                        {srv.health === 'tls_mismatch' && onVerifyTlsServer ? (
                          <Button
                            type="button"
                            variant="secondary"
                            size="compact"
                            leadingIcon={ShieldAlert}
                            onClick={() => onVerifyTlsServer(srv)}
                          >
                            Verify TLS
                          </Button>
                        ) : srv.health === 'unauthorized' && onReauthServer ? (
                          <Button
                            type="button"
                            variant="secondary"
                            size="compact"
                            leadingIcon={KeyRound}
                            onClick={() => onReauthServer(srv)}
                          >
                            Re-authenticate
                          </Button>
                        ) : (
                          <Button
                            type="button"
                            variant="tertiary"
                            size="compact"
                            onClick={() => onSelectServer(srv.id)}
                          >
                            Open
                          </Button>
                        )}
                        <Button
                          type="button"
                          variant="ghost"
                          size="icon-compact"
                          disabled={idx === 0}
                          onClick={() => moveServer(idx, -1)}
                          title="Move up"
                          aria-label={`Move ${srv.name} up`}
                        >
                          <ArrowUp />
                        </Button>
                        <Button
                          type="button"
                          variant="ghost"
                          size="icon-compact"
                          disabled={idx === servers.length - 1}
                          onClick={() => moveServer(idx, 1)}
                          title="Move down"
                          aria-label={`Move ${srv.name} down`}
                        >
                          <ArrowDown />
                        </Button>
                        <Button
                          type="button"
                          variant="ghost"
                          size="icon-compact"
                          onClick={() => void copy(srv.url, `Copied ${srv.url}`)}
                          title="Copy server URL"
                          aria-label={`Copy ${srv.name} URL`}
                        >
                          <Copy />
                        </Button>
                        <Button
                          type="button"
                          variant="ghost"
                          size="icon-compact"
                          onClick={() => beginEditServer(srv)}
                          title="Rename or change accent"
                          aria-label={`Edit ${srv.name}`}
                        >
                          <Pencil />
                        </Button>
                        <Button
                          type="button"
                          variant="ghost"
                          size="icon-compact"
                          onClick={() => setConfirmRemove(srv)}
                          title="Remove server"
                          aria-label={`Remove ${srv.name}`}
                          className="text-muted-foreground hover:text-fail"
                        >
                          <Trash2 />
                        </Button>
                      </div>
                    </div>
                  )
                })}
              </div>
            )}
          </Panel>

          <Panel
            title={
              <>
                <ShieldCheck className="size-4 text-muted-foreground" />
                Local Storage &amp; Keychain
              </>
            }
            actions={
              <Button
                type="button"
                variant="tertiary"
                size="compact"
                leadingIcon={RefreshCw}
                loading={appInfoQuery.isFetching}
                onClick={() => void appInfoQuery.refetch()}
              >
                Refresh
              </Button>
            }
            flush
          >
            <dl className="divide-y divide-border/70 text-body">
              <div className="grid grid-cols-1 gap-1 px-4 py-2.5 sm:grid-cols-[168px_minmax(0,1fr)] sm:items-center sm:gap-4">
                <dt className="text-caption text-muted-foreground">Server Registry File</dt>
                <dd className="break-all font-mono text-caption text-foreground">
                  {appInfo?.registry_path ?? '—'}
                </dd>
              </div>
              <div className="grid grid-cols-1 gap-1 px-4 py-2.5 sm:grid-cols-[168px_minmax(0,1fr)] sm:items-start sm:gap-4">
                <dt className="text-caption text-muted-foreground sm:pt-0.5">
                  Device Token Storage
                </dt>
                <dd className="space-y-1 text-foreground">
                  {tokenStorage.backend === 'session_memory' ? (
                    <>
                      <div className="flex flex-wrap items-center gap-2">
                        <Badge variant="solid" color="amber" size="compact">
                          {tokenStorage.label}
                        </Badge>
                        {tokenStorage.sessionTokenLabel && (
                          <span className="font-mono text-caption text-muted-foreground tabular-nums">
                            {tokenStorage.sessionTokenLabel}
                          </span>
                        )}
                      </div>
                      {tokenStorage.detail && (
                        <p className="text-caption text-muted-foreground">{tokenStorage.detail}</p>
                      )}
                    </>
                  ) : (
                    <span>{tokenStorage.label}</span>
                  )}
                </dd>
              </div>
            </dl>
          </Panel>
        </div>
      )}

      {/* CLI & MCP */}
      {tab === 'cli' && (
        <div className="space-y-4">
          <Panel
            title={
              <>
                <Terminal className="size-4 text-muted-foreground" />
                Hoplet CLI Status
              </>
            }
            actions={
              <Button
                type="button"
                variant="tertiary"
                size="compact"
                leadingIcon={RefreshCw}
                loading={appInfoQuery.isFetching}
                onClick={() => void appInfoQuery.refetch()}
              >
                Re-detect
              </Button>
            }
            flush
          >
            <dl className="divide-y divide-border/70 text-body">
              <div className="grid grid-cols-1 gap-1 px-4 py-2.5 sm:grid-cols-[168px_minmax(0,1fr)] sm:items-center sm:gap-4">
                <dt className="text-caption text-muted-foreground">Binary Status</dt>
                <dd className="flex flex-wrap items-center gap-2">
                  <Status tone={appInfo?.cli.installed ? 'ok' : 'idle'} size="compact" variant="dot">
                    {appInfo?.cli.installed ? 'Installed' : 'Not found on PATH'}
                  </Status>
                  {appInfo?.cli.version && (
                    <span className="font-mono text-caption text-foreground tabular-nums">
                      {appInfo.cli.version.replace(/^v?/, 'v')}
                    </span>
                  )}
                </dd>
              </div>
              <div className="grid grid-cols-1 gap-1 px-4 py-2.5 sm:grid-cols-[168px_minmax(0,1fr)] sm:items-center sm:gap-4">
                <dt className="text-caption text-muted-foreground">Binary Path</dt>
                <dd className="break-all font-mono text-caption text-foreground">
                  {appInfo?.cli.binary_path ?? '—'}
                </dd>
              </div>
              <div className="grid grid-cols-1 gap-1 px-4 py-2.5 sm:grid-cols-[168px_minmax(0,1fr)] sm:items-center sm:gap-4">
                <dt className="text-caption text-muted-foreground">CLI Config File</dt>
                <dd className="break-all font-mono text-caption text-foreground">
                  {appInfo?.cli.config_path ?? '~/.config/hoplet/config.toml'}
                  {appInfo?.cli.config_exists ? '' : ' (not created yet)'}
                </dd>
              </div>
              <div className="grid grid-cols-1 gap-1 px-4 py-2.5 sm:grid-cols-[168px_minmax(0,1fr)] sm:items-center sm:gap-4">
                <dt className="text-caption text-muted-foreground">Saved CLI Contexts</dt>
                <dd className="font-mono text-caption text-foreground tabular-nums">
                  {appInfo?.cli.contexts_count ?? 0} context
                  {appInfo?.cli.contexts_count === 1 ? '' : 's'}
                  {appInfo?.cli.active_context ? ` · active: ${appInfo.cli.active_context}` : ''}
                </dd>
              </div>
            </dl>
          </Panel>

          <Panel title="Common Commands">
            <div className="space-y-2.5">
              <CopyableCodeRow
                label="Log CLI into your active server"
                command={
                  activeServer
                    ? `hoplet login ${activeServer.url}`
                    : 'hoplet login https://hoplet.example.com'
                }
              />
              <CopyableCodeRow
                label="Deploy current directory directly"
                command="hoplet up"
              />
              <CopyableCodeRow
                label="Generate a one-time device pairing code"
                command="hoplet devices pair"
              />
              <CopyableCodeRow
                label="Install or upgrade Hoplet on a Linux host"
                command="curl -fsSL https://github.com/hoplet-org/hoplet/releases/latest/download/install.sh | sudo bash"
              />
            </div>
          </Panel>

          <Panel
            title={
              <>
                <Bot className="size-4 text-muted-foreground" />
                AI Agent &amp; MCP Server Setup
              </>
            }
            actions={
              <Button
                type="button"
                variant="tertiary"
                size="compact"
                leadingIcon={Copy}
                onClick={() => {
                  const text =
                    mcpClientTab === 'claude-code'
                      ? claudeCodeCmd
                      : mcpClientTab === 'codex'
                        ? codexCmd
                        : mcpSnippet
                  void copy(text, 'Copied MCP setup')
                }}
              >
                Copy
              </Button>
            }
          >
            <div className="space-y-4">
              <p className="text-caption text-muted-foreground">
                Configure server-side MCP approval policy in each server&apos;s Settings → General.
              </p>

              <SegmentedControl<'claude-code' | 'codex' | 'json'>
                aria-label="MCP client"
                value={mcpClientTab}
                onChange={setMcpClientTab}
                options={[
                  { value: 'claude-code', label: 'Claude Code' },
                  { value: 'codex', label: 'Codex CLI' },
                  { value: 'json', label: 'Cursor / Claude Desktop JSON' },
                ]}
              />

              <pre className="overflow-x-auto rounded-lg border border-border/80 bg-terminal p-3.5 font-mono text-caption leading-relaxed text-terminal-foreground">
                {mcpClientTab === 'claude-code'
                  ? claudeCodeCmd
                  : mcpClientTab === 'codex'
                    ? codexCmd
                    : mcpSnippet}
              </pre>
            </div>
          </Panel>
        </div>
      )}

      {/* VERSIONS & UPDATES */}
      {tab === 'updates' && (
        <div className="space-y-4">
          <Panel
            title="Hoplet Desktop Version & Updates"
            actions={
              <div className="flex items-center gap-2">
                <Button
                  type="button"
                  variant="tertiary"
                  size="compact"
                  leadingIcon={ExternalLink}
                  onClick={() =>
                    void desktopApi.openExternalUrl(
                      update.result?.release_url ?? 'https://github.com/hoplet-org/hoplet/releases',
                    )
                  }
                >
                  Releases
                </Button>
                <Button
                  type="button"
                  variant="secondary"
                  size="compact"
                  leadingIcon={RefreshCw}
                  loading={update.phase === 'checking'}
                  disabled={update.phase !== 'idle'}
                  onClick={() => void checkForUpdates()}
                >
                  Check for Updates
                </Button>
              </div>
            }
          >
            <dl className="grid grid-cols-2 gap-4 text-body sm:grid-cols-4">
              <div>
                <dt className="text-caption text-muted-foreground">Hoplet Desktop</dt>
                <dd className="mt-1 font-mono font-semibold text-foreground tabular-nums">
                  v{appInfo?.app_version ?? perfQuery.data?.client_version ?? '0.0.1'}
                </dd>
              </div>
              <div>
                <dt className="text-caption text-muted-foreground">Platform</dt>
                <dd className="mt-1 font-mono text-foreground">
                  {appInfo ? `${appInfo.os}/${appInfo.arch}` : '—'}
                </dd>
              </div>
              <div>
                <dt className="text-caption text-muted-foreground">Session Uptime</dt>
                <dd className="mt-1 font-mono text-foreground tabular-nums">
                  {perfQuery.data ? formatDurationMs(perfQuery.data.uptime_ms) : '—'}
                </dd>
              </div>
              <div>
                <dt className="text-caption text-muted-foreground">Active Streams</dt>
                <dd className="mt-1 font-mono text-foreground tabular-nums">
                  {perfQuery.data
                    ? `${perfQuery.data.server_count} srv · ${perfQuery.data.log_buffers.length} ${perfQuery.data.log_buffers.length === 1 ? 'log' : 'logs'}`
                    : '—'}
                </dd>
              </div>
            </dl>

            {banner && (
              <div className="mt-4">
                <Banner role="status" status={banner.status} contrast="high" size="compact">
                  <BannerTitle>{banner.title}</BannerTitle>
                  {banner.detail && <BannerDescription>{banner.detail}</BannerDescription>}
                  {update.phase === 'ready' && tokenStorage.sessionTokenLabel && (
                    <BannerDescription>
                      Your keychain is unavailable, so you will need to pair again after the restart.
                    </BannerDescription>
                  )}
                  {update.phase === 'ready' ? (
                    <BannerActions>
                      <BannerAction onClick={() => void installUpdate()}>Restart and update</BannerAction>
                    </BannerActions>
                  ) : update.phase === 'idle' && update.result?.update_available ? (
                    <BannerActions>
                      {update.result.can_install ? (
                        <BannerAction onClick={() => void downloadUpdate()}>
                          {update.error ? 'Try again' : 'Download update'}
                        </BannerAction>
                      ) : (
                        <BannerAction
                          onClick={() => void desktopApi.openExternalUrl(update.result!.release_url)}
                        >
                          Open download page
                        </BannerAction>
                      )}
                    </BannerActions>
                  ) : null}
                </Banner>
              </div>
            )}

            <div className="-mx-4 mt-4 -mb-4 border-t border-border/60">
              <SettingRow title="Check for updates automatically">
                <Switch
                  aria-label="Check for updates automatically"
                  size="compact"
                  checked={prefs.autoCheckUpdates}
                  onToggle={() => updatePrefs({ autoCheckUpdates: !prefs.autoCheckUpdates })}
                />
              </SettingRow>
            </div>
          </Panel>

          <Panel
            title={
              <>
                <Activity className="size-4 text-muted-foreground" />
                Desktop Performance Diagnostics
              </>
            }
            actions={
              <Button
                type="button"
                variant="secondary"
                size="compact"
                leadingIcon={Play}
                loading={benchRunning}
                onClick={() => void runLogBenchmark()}
              >
                Run Log Benchmark
              </Button>
            }
            flush
          >
            <dl className="divide-y divide-border/70 text-body">
              <div className="grid grid-cols-1 gap-1 px-4 py-2.5 sm:grid-cols-[168px_minmax(0,1fr)] sm:items-center sm:gap-4">
                <dt className="text-caption text-muted-foreground">Last Server Switch</dt>
                <dd className="flex flex-wrap items-center gap-2 font-mono text-caption text-foreground tabular-nums">
                  <span className={lastSwitchMs === null ? 'font-sans' : undefined}>{lastSwitchMs !== null ? `${lastSwitchMs.toFixed(1)} ms` : 'Switch servers to measure'}</span>
                  {lastSwitchMs !== null && (
                    <Badge
                      variant="solid"
                      color={lastSwitchMs < 100 ? 'emerald' : 'amber'}
                      size="compact"
                    >
                      {lastSwitchMs < 100 ? 'Within 100 ms budget' : 'Over 100 ms budget'}
                    </Badge>
                  )}
                </dd>
              </div>
              <div className="grid grid-cols-1 gap-1 px-4 py-2.5 sm:grid-cols-[168px_minmax(0,1fr)] sm:items-center sm:gap-4">
                <dt className="text-caption text-muted-foreground">Log Engine Generator</dt>
                <dd className="flex flex-wrap items-center gap-2 font-mono text-caption text-foreground tabular-nums">
                  {benchRunning ? (
                    <span className="text-muted-foreground">
                      Pacing 5,000 lines/s for 3s (15,000 scheduled)…
                    </span>
                  ) : benchResult ? (
                    (() => {
                      const deliveredAll = benchResult.lines_generated >= benchResult.scheduled_lines
                      const overrunOk = benchResult.timer_overrun_ms <= 250
                      const badgeColor = deliveredAll && overrunOk ? 'emerald' : 'amber'
                      const badgeText = !deliveredAll
                        ? `Under-delivered (${benchResult.lines_generated.toLocaleString()} / ${benchResult.scheduled_lines.toLocaleString()})`
                        : !overrunOk
                          ? `Timer overrun (+${benchResult.timer_overrun_ms} ms)`
                          : 'All scheduled lines delivered'
                      return (
                        <>
                          <span>
                            {benchResult.lines_generated.toLocaleString()} /{' '}
                            {benchResult.scheduled_lines.toLocaleString()} lines
                          </span>
                          <span className="text-muted-foreground">
                            ({Math.round(benchResult.actual_lines_per_sec).toLocaleString()} lines/s wall ·{' '}
                            {benchResult.elapsed_ms} ms
                            {benchResult.timer_overrun_ms > 0
                              ? `, +${benchResult.timer_overrun_ms} ms timer overhead`
                              : ''}
                            )
                          </span>
                          <Badge variant="solid" color={badgeColor} size="compact">
                            {badgeText}
                          </Badge>
                        </>
                      )
                    })()
                  ) : (
                    <span className="font-sans text-muted-foreground">
                      Paced generator: 15,000 lines over 3s (60Hz Rust ring buffer + IPC)
                    </span>
                  )}
                </dd>
              </div>
              {benchResult && (
                <div className="grid grid-cols-1 gap-1 px-4 py-2.5 sm:grid-cols-[168px_minmax(0,1fr)] sm:items-center sm:gap-4">
                  <dt className="text-caption text-muted-foreground">UI Frame Pacing</dt>
                  <dd className="flex flex-wrap items-center gap-2 font-mono text-caption text-foreground tabular-nums">
                    <span>{Math.round(benchResult.avg_ui_fps)} fps avg</span>
                    <span className="text-muted-foreground">
                      (max frame {Math.round(benchResult.max_frame_gap_ms)} ms ·{' '}
                      {benchResult.ipc_batches_received} IPC batches; does not render log rows)
                    </span>
                    <Badge
                      variant="solid"
                      color={benchResult.avg_ui_fps >= 45 && benchResult.max_frame_gap_ms <= 64 ? 'emerald' : 'amber'}
                      size="compact"
                    >
                      {benchResult.avg_ui_fps >= 45 && benchResult.max_frame_gap_ms <= 64
                        ? 'IPC pacing smooth'
                        : 'Frame stall observed'}
                    </Badge>
                  </dd>
                </div>
              )}
            </dl>
          </Panel>

          <Panel title="Version Matrix" flush>
            <div className="divide-y divide-border/80 text-body">
              <div className="flex items-center justify-between gap-3 px-4 py-2.5">
                <div>
                  <div className="font-medium text-foreground">Hoplet Desktop</div>
                  <div className="text-caption text-muted-foreground">This app</div>
                </div>
                <Badge variant="solid" color="emerald" size="compact" className="font-mono tabular-nums">
                  v{appInfo?.app_version ?? '0.0.1'}
                </Badge>
              </div>

              <div className="flex items-center justify-between gap-3 px-4 py-2.5">
                <div className="min-w-0">
                  <div className="font-medium text-foreground">Hoplet CLI</div>
                  <div className="truncate font-mono text-caption text-muted-foreground">
                    {appInfo?.cli.binary_path ?? 'Not found on PATH'}
                  </div>
                </div>
                <Badge
                  variant="solid"
                  color={appInfo?.cli.installed ? 'gray' : 'amber'}
                  size="compact"
                  className="shrink-0 font-mono tabular-nums"
                >
                  {appInfo?.cli.version ?? 'Not installed'}
                </Badge>
              </div>

              {servers.map((s) => {
                const ver = s.meta?.server_version
                const matches = Boolean(ver && appInfo && ver === appInfo.app_version)
                return (
                  <div key={s.id} className="flex items-center justify-between gap-3 px-4 py-2.5">
                    <div className="min-w-0">
                      <div className="truncate font-medium text-foreground">{s.name}</div>
                      <div className="truncate font-mono text-caption text-muted-foreground">
                        {s.url}
                        {s.meta?.mode ? ` · ${s.meta.mode}` : ''}
                        {s.meta?.api_version ? ` · API v${s.meta.api_version}` : ''}
                      </div>
                    </div>
                    <Badge
                      variant="solid"
                      color={!ver ? 'gray' : matches ? 'emerald' : 'amber'}
                      size="compact"
                      className="shrink-0 font-mono tabular-nums"
                    >
                      {ver ? `v${ver}` : 'Unknown'}
                    </Badge>
                  </div>
                )
              })}
            </div>
          </Panel>
        </div>
      )}

      <ConfirmDialog
        open={confirmReset}
        onOpenChange={setConfirmReset}
        title="Reset App Preferences"
        description="Restores theme, zoom, sidebar, log, and notification settings to defaults on this machine. Paired servers are kept."
        confirmLabel="Reset Defaults"
        tone="warning"
        onConfirm={() => {
          resetPrefs()
          toast.success('Reset desktop preferences to defaults')
        }}
      />

      <ConfirmDialog
        open={Boolean(confirmRemove)}
        onOpenChange={(open) => {
          if (!open) setConfirmRemove(null)
        }}
        title="Disconnect Server"
        description="Removes this server from Hoplet Desktop, revokes its device token on the server when reachable, and deletes the local credential. Running apps on the server are unaffected."
        target={confirmRemove ? `${confirmRemove.name} (${confirmRemove.url})` : undefined}
        confirmLabel="Remove Server"
        tone="danger"
        onConfirm={async () => {
          if (confirmRemove) await onRemoveServer(confirmRemove.id)
        }}
      />
    </Page>
  )
}
