import { ApprovalCenter } from './panels/ApprovalCenter'
import { APPROVAL_EVENTS } from '@hoplet/ui/app/approvals'
import { useQuery, useQueryClient } from '@tanstack/react-query'
import {
  AlertTriangle,
  Box,
  ChevronRight,
  Database,
  Download,
  FolderGit2,
  Keyboard,
  KeyRound,
  Layers,
  LayoutDashboard,
  LayoutGrid,
  PanelLeftClose,
  PanelLeftOpen,
  RefreshCw,
  Search,
  Server,
  Settings,
  ShieldAlert,
  User as UserIcon,
} from 'lucide-react'
import {
  lazy,
  Suspense,
  useCallback,
  useEffect,
  useMemo,
  useRef,
  useState,
  type ComponentType,
} from 'react'
import { AccountSettingsPanel } from './panels/AccountSettingsPanel'
import { AddServerModal } from './modals/AddServerModal'
import { AppsView, type AppDetailTab } from './views/AppsView'
import { CommandPalette } from './components/CommandPalette'
import { DeployModal } from './modals/DeployModal'
import type { DesktopSettingsTab } from './views/DesktopSettingsView'
import { ErrorBoundary } from './components/ErrorBoundary'
import { UserAvatar } from './components/MediaImage'
import { OverviewView } from './views/OverviewView'
import { ServerRail } from './components/ServerRail'
import { SkeletonRows } from './components/SkeletonRows'
import type { SettingsTab } from './views/SettingsView'
import type { TopologyTab } from './views/TopologyView'
import { VerifyTlsPinModal } from './modals/VerifyTlsPinModal'
import { EmptyState } from '@hoplet/ui/app/state'
import { ProfileMenu } from '@hoplet/ui/profile-menu'
import { StatusIsland, type IslandTask } from '@hoplet/ui/status-island'
import { toast } from '@hoplet/ui/toast'
import { Page, Panel } from '@hoplet/ui/app/page'
import { Button } from '@hoplet/ui/button'
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogHeader,
  DialogTitle,
} from '@hoplet/ui/dialog'
import { FluidHoverHighlight } from '@hoplet/ui/fluid-hover-highlight'
import { Tooltip, TooltipGroup } from '@hoplet/ui/tooltip'
import { useFluidHover, useRegisterFluidHoverItem } from '@hoplet/ui/hooks/use-fluid-hover'
import { countTelemetry, desktopApi } from './lib/ipc'
import { TelemetryBar } from './components/Telemetry'
import { healthDotClass, MOD_KEY } from './lib/format'
import { canDeployWorkloads } from './lib/team'
import { stageLabel, useLocalBuildJobs, type LocalBuildJob } from './lib/localBuilds'
import { checkForUpdatesQuietly, useDesktopUpdate } from './lib/updates'
import { CHECK_INTERVAL_MS, updatePercent, updatePillLabel } from './lib/updateStatus'
import { KeyCaps } from '@hoplet/ui/lib/key-cap'
import { usePreferences } from './lib/preferences'
import { useShape } from '@hoplet/ui/lib/shape-context'
import type { ServerView } from './lib/types'
import { cn } from '@hoplet/ui/lib/utils'

const CatalogView = lazy(() =>
  import('./views/CatalogView').then((m) => ({ default: m.CatalogView })),
)
const DatabasesView = lazy(() =>
  import('./views/DatabasesView').then((m) => ({ default: m.DatabasesView })),
)
const DesktopSettingsView = lazy(() =>
  import('./views/DesktopSettingsView').then((m) => ({ default: m.DesktopSettingsView })),
)
const LocalReposView = lazy(() =>
  import('./views/LocalReposView').then((m) => ({ default: m.LocalReposView })),
)
const SettingsView = lazy(() =>
  import('./views/SettingsView').then((m) => ({ default: m.SettingsView })),
)
const TopologyView = lazy(() =>
  import('./views/TopologyView').then((m) => ({ default: m.TopologyView })),
)

type Section =
  | 'overview'
  | 'topology'
  | 'apps'
  | 'catalog'
  | 'local'
  | 'databases'
  | 'settings'
  | 'account'

interface NavItemDef {
  id: Section
  label: string
  icon: ComponentType<{ className?: string; size?: number; strokeWidth?: number }>
  badge?: number
}

const ISLAND_STATUS = {
  running: 'running',
  succeeded: 'success',
  failed: 'error',
  cancelled: 'cancelled',
} as const

function jobDetail(job: LocalBuildJob): string | undefined {
  if (job.status === 'succeeded') return job.summary ?? undefined
  if (job.status === 'failed') return job.error?.split('\n')[0]
  return stageLabel(job.stage, job.mode)
}

function SidebarNavItem({
  item,
  index,
  active,
  compact,
  registerItem,
  onClick,
}: {
  item: NavItemDef
  index: number
  active: boolean
  compact: boolean
  registerItem: (index: number, el: HTMLElement | null) => void
  onClick: () => void
}) {
  const ref = useRef<HTMLButtonElement>(null)
  const shape = useShape()
  const Icon = item.icon
  useRegisterFluidHoverItem(registerItem, index, ref)

  const button = (
    <button
      ref={ref}
      type="button"
      data-fluid-hover-index={index}
      onClick={onClick}
      aria-current={active ? 'page' : undefined}
      className={cn(
        'relative z-10 flex items-center text-body transition-colors duration-80 outline-none select-none',
        'focus-visible:ring-1 focus-visible:ring-[color:var(--focus-ring)]',
        shape.item,
        compact ? 'size-10 justify-center' : 'h-9 w-full gap-2.5 px-3',
        active
          ? 'bg-active font-medium text-foreground'
          : 'text-sidebar-foreground hover:text-foreground',
      )}
    >
      <Icon
        size={16}
        strokeWidth={1.75}
        className={cn('shrink-0 transition-colors', active ? 'text-primary' : 'text-muted-foreground')}
      />
      {!compact && <span className="min-w-0 flex-1 truncate text-left">{item.label}</span>}
      {!compact && item.badge !== undefined && (
        <span className="text-micro text-muted-foreground tabular-nums">
          {item.badge}
        </span>
      )}
    </button>
  )

  if (compact) {
    return (
      <Tooltip side="right" content={item.label}>
        {button}
      </Tooltip>
    )
  }
  return button
}

export default function App() {
  const qc = useQueryClient()
  const { prefs, resolvedTheme, updatePrefs, zoomIn, zoomOut, resetZoom } = usePreferences()
  const shape = useShape()
  const [section, setSection] = useState<Section>(() => prefs.defaultSection)
  const [settingsTab, setSettingsTab] = useState<SettingsTab>('general')
  const [topologyTab, setTopologyTab] = useState<TopologyTab>('services')
  const [focusProjectId, setFocusProjectId] = useState<string | null>(null)
  const [appSettingsOpen, setAppSettingsOpen] = useState(false)
  const [appSettingsTab, setAppSettingsTab] = useState<DesktopSettingsTab>('general')
  const [selectedAppId, setSelectedAppId] = useState<string | null>(null)
  const [appTab, setAppTab] = useState<AppDetailTab>('deployments')
  const [autoOpenTerminal, setAutoOpenTerminal] = useState(false)
  const [focusDbId, setFocusDbId] = useState<string | null>(null)
  const [reconnecting, setReconnecting] = useState(false)
  const [addOpen, setAddOpen] = useState(false)
  const [reauthServer, setReauthServer] = useState<ServerView | null>(null)
  const [approvalInbox, setApprovalInbox] = useState<{ planId: string | null } | null>(null)
  const [verifyTlsServer, setVerifyTlsServer] = useState<ServerView | null>(null)
  const [lastSwitchMs, setLastSwitchMs] = useState<number | null>(null)
  const [paletteOpen, setPaletteOpen] = useState(false)
  const [shortcutsOpen, setShortcutsOpen] = useState(false)
  const [narrowViewport, setNarrowViewport] = useState(() =>
    typeof window !== 'undefined' ? window.matchMedia('(max-width: 1080px)').matches : false,
  )
  const [sidebarNarrowOverride, setSidebarNarrowOverride] = useState<boolean | null>(null)
  const [autoOpenCreateDb, setAutoOpenCreateDb] = useState(false)
  const [deployModal, setDeployModal] = useState<{
    open: boolean
    initialLocalPath?: string | null
    initialName?: string | null
    initialBuildLocally?: boolean
  }>({ open: false })

  const notificationsEnabledRef = useRef(prefs.notificationsEnabled)
  notificationsEnabledRef.current = prefs.notificationsEnabled

  const navListRef = useRef<HTMLDivElement>(null)
  const navHover = useFluidHover(navListRef)

  const serversQuery = useQuery({
    queryKey: ['desktop', 'servers'],
    queryFn: () => desktopApi.listServers(),
  })

  const servers = serversQuery.data?.servers ?? []
  const activeServerId = serversQuery.data?.active_server_id ?? servers[0]?.id ?? null
  const activeServer: ServerView | null = useMemo(
    () => servers.find((s) => s.id === activeServerId) ?? null,
    [activeServerId, servers],
  )

  const meQuery = useQuery({
    queryKey: ['desktop', activeServerId, 'me'],
    queryFn: () => desktopApi.getMe(activeServerId!),
    enabled: Boolean(activeServerId),
    staleTime: 5 * 60_000,
    retry: 1,
  })
  const activeMe = meQuery.data
  const canDeploy = canDeployWorkloads(activeMe?.role)
  const canAdopt = activeMe?.role === 'admin' || activeMe?.role === 'owner'

  const snapshotQuery = useQuery({
    queryKey: ['desktop', 'snapshot', activeServerId],
    queryFn: () => desktopApi.getServerSnapshot(activeServerId!),
    enabled: Boolean(activeServerId),
    placeholderData: () => {
      if (!activeServer) return undefined
      return {
        server_id: activeServer.id,
        from_cache: true,
        system: activeServer.cache.system ?? null,
        projects: activeServer.cache.projects ?? [],
        apps: activeServer.cache.apps ?? [],
        databases: activeServer.cache.databases ?? [],
        recent_events: [],
        meta: activeServer.meta ?? null,
        fetch_ms: 0,
      }
    },
  })

  // Auto-collapse sidebar below 1080px so narrow windows (960px min) keep room for content.
  useEffect(() => {
    if (typeof window === 'undefined') return
    const mq = window.matchMedia('(max-width: 1080px)')
    const onChange = (e: MediaQueryListEvent) => {
      setNarrowViewport(e.matches)
      setSidebarNarrowOverride(null)
    }
    setNarrowViewport(mq.matches)
    mq.addEventListener('change', onChange)
    return () => mq.removeEventListener('change', onChange)
  }, [])

  // Subscribe to Rust ConnectionManager push events (health dots + real-time server events + backup reminders).
  const openApproval = useCallback(
    (serverId: string, planId?: string | null) => {
      void desktopApi.selectServer(serverId).then(async () => {
        // Open only once the shell shows that server, or the card is looked up on the old one.
        await qc.invalidateQueries({ queryKey: ['desktop', 'servers'] })
        setApprovalInbox({ planId: planId || null })
      })
    },
    [qc],
  )

  useEffect(() => {
    let unlistenStatus: (() => void) | undefined
    let unlistenEvent: (() => void) | undefined
    let unlistenBackup: (() => void) | undefined
    let unlistenBackupOpen: (() => void) | undefined
    const invalidateTimers = new Map<string, ReturnType<typeof setTimeout>>()

    const scheduleSnapshotInvalidate = (serverId: string) => {
      if (invalidateTimers.has(serverId)) return
      const timer = setTimeout(() => {
        invalidateTimers.delete(serverId)
        void qc.invalidateQueries({ queryKey: ['desktop', 'snapshot', serverId] })
      }, 300)
      invalidateTimers.set(serverId, timer)
    }

    void desktopApi
      .onServerStatus(({ server_id, health, error, meta }) => {
        qc.setQueryData<{ active_server_id?: string | null; servers: ServerView[] }>(
          ['desktop', 'servers'],
          (prev) => {
            if (!prev) return prev
            return {
              ...prev,
              servers: prev.servers.map((s) =>
                s.id === server_id
                  ? { ...s, health, health_error: error, ...(meta ? { meta } : {}) }
                  : s,
              ),
            }
          },
        )
      })
      .then((fn) => {
        unlistenStatus = fn
      })

    void desktopApi
      .onServerEvent(({ server_id, server_name, event }) => {
        if (notificationsEnabledRef.current) {
          if (
            event.kind === 'deploy.failed' ||
            event.kind === 'app.crashed' ||
            event.kind === 'app.down'
          ) {
            toast.error(`${server_name}: ${event.title}`, {
              description: event.detail ?? undefined,
            })
          } else if (event.kind === 'deploy.finished') {
            toast.success(`${server_name}: ${event.title}`)
          } else if (event.kind === 'plan.approval_requested') {
            toast.info(`${server_name}: ${event.title}`, {
              description: event.detail ?? undefined,
              action: {
                label: 'Review',
                onClick: () => openApproval(server_id, (event as { plan_id?: string | null }).plan_id),
              },
            })
          }
        }
        const isApproval = (APPROVAL_EVENTS as readonly string[]).includes(event.kind)
        if (isApproval) void qc.invalidateQueries({ queryKey: ['desktop', server_id, 'approvals'] })
        if (isApproval || event.kind === 'spec.approval_needed' || event.kind === 'spec.applied') {
          void qc.invalidateQueries({ queryKey: ['desktop', server_id, 'project-spec'] })
          void qc.invalidateQueries({ queryKey: ['desktop', server_id, 'spec-plans'] })
          void qc.invalidateQueries({ queryKey: ['desktop', server_id, 'spec-revisions'] })
          void qc.invalidateQueries({ queryKey: ['desktop', server_id, 'project-drift'] })
          void qc.invalidateQueries({ queryKey: ['desktop', server_id, 'system-budget'] })
        }
        if (event.kind === 'env.updated') {
          if (event.app_id) {
            void qc.invalidateQueries({
              queryKey: ['desktop', server_id, 'app-detail', event.app_id],
            })
          } else {
            void qc.invalidateQueries({ queryKey: ['desktop', server_id, 'app-detail'] })
          }
          window.dispatchEvent(
            new CustomEvent('hoplet:env-updated', {
              detail: { serverId: server_id, appId: event.app_id ?? null },
            }),
          )
        } else if (event.kind === 'secret.updated') {
          const projectMatch = event.detail?.match(/^project:([^\s]+)/)
          const projectId = projectMatch?.[1] ?? null
          if (projectId) {
            void qc.invalidateQueries({
              queryKey: ['desktop', server_id, 'project-secrets', projectId],
            })
          } else {
            void qc.invalidateQueries({ queryKey: ['desktop', server_id, 'project-secrets'] })
          }
          void qc.invalidateQueries({ queryKey: ['desktop', server_id, 'app-detail'] })
          window.dispatchEvent(
            new CustomEvent('hoplet:secret-updated', {
              detail: { serverId: server_id, projectId },
            }),
          )
        }
        scheduleSnapshotInvalidate(server_id)
        if (event.app_id) {
          void qc.invalidateQueries({ queryKey: ['desktop', server_id, 'app', event.app_id] })
        }
      })
      .then((fn) => {
        unlistenEvent = fn
      })

    void desktopApi
      .onBackupReminderDue(({ server_id, server_name, interval_days }) => {
        toast.warning(`Snapshot backup due for ${server_name}`, {
          description: `Scheduled every ${interval_days} day${interval_days === 1 ? '' : 's'}.`,
          action: {
            label: 'Back up',
            onClick: () => {
              setAppSettingsOpen(false)
              setSelectedAppId(null)
              setSettingsTab('backup')
              setSection('settings')
              void desktopApi.selectServer(server_id)
              void qc.invalidateQueries({ queryKey: ['desktop', 'servers'] })
            },
          },
        })
        void qc.invalidateQueries({ queryKey: ['desktop', 'servers'] })
      })
      .then((fn) => {
        unlistenBackup = fn
      })

    void desktopApi
      .onBackupReminderOpen(({ server_id }) => {
        setAppSettingsOpen(false)
        setSelectedAppId(null)
        setSettingsTab('backup')
        setSection('settings')
        void desktopApi.selectServer(server_id)
        void qc.invalidateQueries({ queryKey: ['desktop', 'servers'] })
      })
      .then((fn) => {
        unlistenBackupOpen = fn
      })

    let unlistenApprovalOpen: (() => void) | undefined
    void desktopApi
      .onApprovalOpen(({ server_id, plan_id }) => openApproval(server_id, plan_id))
      .then((fn) => {
        unlistenApprovalOpen = fn
      })

    return () => {
      for (const t of invalidateTimers.values()) clearTimeout(t)
      invalidateTimers.clear()
      unlistenStatus?.()
      unlistenEvent?.()
      unlistenBackup?.()
      unlistenBackupOpen?.()
      unlistenApprovalOpen?.()
    }
  }, [qc, openApproval])

  const openAppSettings = useCallback((tab: DesktopSettingsTab = 'general') => {
    setAppSettingsTab(tab)
    setAppSettingsOpen(true)
  }, [])

  const handleSelectServer = useCallback(
    async (id: string) => {
      setAppSettingsOpen(false)
      if (id === activeServerId) return
      const started = performance.now()
      setDeployModal({ open: false })
      setFocusDbId(null)
      setAutoOpenTerminal(false)
      qc.setQueryData<{ active_server_id?: string | null; servers: ServerView[] }>(
        ['desktop', 'servers'],
        (prev) => (prev ? { ...prev, active_server_id: id } : prev),
      )
      setSelectedAppId(null)
      await desktopApi.selectServer(id)
      setLastSwitchMs(Math.max(0.1, performance.now() - started))
    },
    [activeServerId, qc],
  )

  const handleReconnectServer = useCallback(async () => {
    if (!activeServerId) return
    setReconnecting(true)
    try {
      await desktopApi.reconnectServer(activeServerId)
      await Promise.all([
        qc.invalidateQueries({ queryKey: ['desktop', 'servers'] }),
        qc.invalidateQueries({ queryKey: ['desktop', 'snapshot', activeServerId] }),
        qc.invalidateQueries({ queryKey: ['desktop', 'app-info'] }),
      ])
      toast.success(`Reconnecting to ${activeServer?.name ?? 'server'}…`)
    } catch (e) {
      toast.error(String(e))
    } finally {
      setReconnecting(false)
    }
  }, [activeServer?.name, activeServerId, qc])

  const handleRemoveServer = useCallback(
    async (id: string) => {
      await desktopApi.removeServer(id)
      toast.success('Server removed from Hoplet Desktop')
      setSelectedAppId(null)
      await Promise.all([
        qc.invalidateQueries({ queryKey: ['desktop', 'servers'] }),
        qc.invalidateQueries({ queryKey: ['desktop', 'app-info'] }),
      ])
    },
    [qc],
  )

  const handleReorderServers = useCallback(
    async (orderedIds: string[]) => {
      qc.setQueryData<{ active_server_id?: string | null; servers: ServerView[] }>(
        ['desktop', 'servers'],
        (prev) => {
          if (!prev) return prev
          const byId = new Map(prev.servers.map((s) => [s.id, s]))
          const next = orderedIds
            .map((id) => byId.get(id))
            .filter((s): s is ServerView => Boolean(s))
          return { ...prev, servers: next }
        },
      )
      await desktopApi.reorderServers(orderedIds)
    },
    [qc],
  )

  // Global keyboard shortcuts & Ctrl+Wheel zoom:
  // Cmd/Ctrl+K (palette), Cmd/Ctrl+1..9 (server switch), Cmd/Ctrl+N (add server),
  // Cmd/Ctrl+=/+/-/0 (zoom in/out/reset), Ctrl+Wheel (smooth zoom).
  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      // Allow Esc to close App Settings when no modal/dialog or palette is open.
      if (
        e.key === 'Escape' &&
        appSettingsOpen &&
        !addOpen &&
        !reauthServer &&
        !verifyTlsServer &&
        !paletteOpen &&
        !deployModal.open &&
        !document.querySelector('[role="dialog"], [role="alertdialog"]')
      ) {
        e.preventDefault()
        setAppSettingsOpen(false)
        return
      }

      const mod = e.metaKey || e.ctrlKey
      if (!mod) return
      const key = e.key.toLowerCase()
      const inTerminal =
        e.target instanceof Element && Boolean(e.target.closest('.xterm'))

      // On Linux/Windows (Ctrl), let standard readline/shell sequences pass through to xterm.js
      // unless Shift is held (e.g. Ctrl+Shift+K for command palette inside terminal).
      if (inTerminal && !e.metaKey && !e.shiftKey && (key === 'k' || key === 'n' || key === '0')) {
        return
      }

      if (key === 'k') {
        e.preventDefault()
        setPaletteOpen((v) => !v)
      } else if (
        e.key === '?' &&
        !(e.target instanceof HTMLInputElement || e.target instanceof HTMLTextAreaElement)
      ) {
        e.preventDefault()
        setShortcutsOpen((v) => !v)
      } else if (key === ',') {
        e.preventDefault()
        setAppSettingsOpen((v) => !v)
      } else if (key === 'n') {
        e.preventDefault()
        setAddOpen(true)
      } else if (e.key === '=' || e.key === '+' || e.code === 'Equal' || e.code === 'NumpadAdd') {
        e.preventDefault()
        zoomIn()
      } else if (e.key === '-' || e.key === '_' || e.code === 'Minus' || e.code === 'NumpadSubtract') {
        e.preventDefault()
        zoomOut()
      } else if (e.key === '0' || e.code === 'Digit0' || e.code === 'Numpad0') {
        if (!e.shiftKey) {
          e.preventDefault()
          resetZoom()
        }
      } else if (key >= '1' && key <= '9') {
        const idx = Number(key) - 1
        if (servers[idx]) {
          e.preventDefault()
          void handleSelectServer(servers[idx].id)
        }
      }
    }

    const onWheel = (e: WheelEvent) => {
      if (!e.ctrlKey && !e.metaKey) return
      e.preventDefault()
      if (e.deltaY < 0) zoomIn()
      else if (e.deltaY > 0) zoomOut()
    }

    window.addEventListener('keydown', onKeyDown)
    window.addEventListener('wheel', onWheel, { passive: false })
    return () => {
      window.removeEventListener('keydown', onKeyDown)
      window.removeEventListener('wheel', onWheel)
    }
  }, [
    addOpen,
    appSettingsOpen,
    deployModal.open,
    handleSelectServer,
    paletteOpen,
    reauthServer,
    resetZoom,
    servers,
    verifyTlsServer,
    zoomIn,
    zoomOut,
  ])

  const openDeployModal = useCallback(
    (initialLocalPath?: string, initialName?: string, initialBuildLocally?: boolean) => {
      if (!canDeploy) return
      setDeployModal({
        open: true,
        initialLocalPath: initialLocalPath ?? null,
        initialName: initialName ?? null,
        initialBuildLocally: Boolean(initialBuildLocally),
      })
    },
    [canDeploy],
  )

  const openCreateDatabase = useCallback(() => {
    if (!canDeploy) return
    setSelectedAppId(null)
    setSection('databases')
    setAutoOpenCreateDb(true)
  }, [canDeploy])

  const localBuildJobs = useLocalBuildJobs()
  const update = useDesktopUpdate()
  const updateLabel = updatePillLabel(update)

  useEffect(() => {
    if (!prefs.autoCheckUpdates) return
    // Leave startup to the servers.
    const first = window.setTimeout(() => void checkForUpdatesQuietly(), 10_000)
    const repeat = window.setInterval(() => void checkForUpdatesQuietly(), CHECK_INTERVAL_MS)
    return () => {
      window.clearTimeout(first)
      window.clearInterval(repeat)
    }
  }, [prefs.autoCheckUpdates])

  // Dismissal only hides a job from the header; its logs stay in the store.
  const [dismissedJobs, setDismissedJobs] = useState<ReadonlySet<string>>(() => new Set())
  const primaryAppsCount = useMemo(
    () => (snapshotQuery.data?.apps ?? []).filter((a) => !a.parent_app_id).length,
    [snapshotQuery.data?.apps],
  )

  const navGroups: { id: string; items: NavItemDef[] }[] = [
    {
      id: 'workloads',
      items: [
        { id: 'overview', label: 'Overview', icon: LayoutDashboard },
        {
          id: 'apps',
          label: 'Apps',
          icon: Box,
          badge: snapshotQuery.data ? primaryAppsCount : undefined,
        },
        {
          id: 'databases',
          label: 'Databases',
          icon: Database,
          badge: snapshotQuery.data?.databases.length,
        },
        {
          id: 'topology',
          label: 'Topology',
          icon: Layers,
          badge: snapshotQuery.data?.projects.length,
        },
      ],
    },
    {
      id: 'sources',
      items: [
        { id: 'local', label: 'Local Repos', icon: FolderGit2 },
        { id: 'catalog', label: 'Catalog', icon: LayoutGrid },
      ],
    },
    {
      id: 'config',
      items: [{ id: 'settings', label: 'Settings', icon: Settings }],
    },
  ]

  const compactNav =
    sidebarNarrowOverride !== null
      ? sidebarNarrowOverride
      : narrowViewport || prefs.sidebarLayout === 'compact'
  const toggleSidebar = () => {
    if (narrowViewport) {
      setSidebarNarrowOverride(!compactNav)
    } else {
      setSidebarNarrowOverride(null)
      updatePrefs({ sidebarLayout: compactNav ? 'expanded' : 'compact' })
    }
  }
  const selectedAppName = useMemo(
    () => snapshotQuery.data?.apps.find((a) => a.id === selectedAppId)?.name ?? null,
    [selectedAppId, snapshotQuery.data?.apps],
  )
  const zoomPercent = Math.round(prefs.zoom * 100)

  const sectionLabel =
    section === 'local'
      ? 'Local Repos'
      : section === 'topology'
        ? 'Topology'
        : section === 'catalog'
          ? 'Catalog'
          : section === 'overview'
            ? 'Overview'
            : section === 'apps'
              ? 'Apps'
              : section === 'databases'
                ? 'Databases'
                : section === 'account'
                  ? 'Account'
                  : 'Settings'

  const view = appSettingsOpen ? `app-settings.${appSettingsTab}` : section === 'apps' && selectedAppId ? `app.${appTab}` : section
  useEffect(() => countTelemetry('view', view), [view])

  const openBuildJob = (job: LocalBuildJob) => {
    setAppSettingsOpen(false)
    if (job.serverId !== activeServerId) {
      void handleSelectServer(job.serverId)
    }
    setSelectedAppId(job.appId)
    setAppTab('local-git')
    setSection('apps')
  }
  const islandTasks: IslandTask[] = localBuildJobs
    .filter((job) => !dismissedJobs.has(job.id))
    .map((job) => ({
      id: job.id,
      label: job.previewName ? `${job.appName} (preview: ${job.previewName})` : job.appName,
      detail: jobDetail(job),
      status: ISLAND_STATUS[job.status],
      startedAt: job.startedAt,
      finishedAt: job.finishedAt,
      onOpen: () => openBuildJob(job),
    }))
  if (update.phase === 'downloading') {
    islandTasks.push({
      id: 'desktop-update',
      label: `Hoplet Desktop v${update.result?.latest_version}`,
      detail: 'Downloading update',
      status: 'running',
      progress: updatePercent(update.progress),
      onOpen: () => openAppSettings('updates'),
    })
  }

  const accountName = activeMe?.user.name || activeServer?.user_email || 'Account'
  const accountAvatar = (className: string) =>
    activeMe && activeServer ? (
      <UserAvatar
        serverId={activeServer.id}
        name={activeMe.user.name}
        avatarUrl={activeMe.user.avatar_url}
        className={className}
      />
    ) : (
      <span className={cn('flex shrink-0 items-center justify-center text-muted-foreground', className)}>
        <UserIcon size={16} strokeWidth={1.75} aria-hidden />
      </span>
    )

  return (
    <div className="flex h-screen w-screen overflow-hidden bg-background text-foreground">
      {/* Multi-Server Switcher Rail */}
      <ServerRail
        servers={servers}
        activeId={activeServerId}
        appSettingsOpen={appSettingsOpen}
        onSelect={(id) => void handleSelectServer(id)}
        onAdd={() => setAddOpen(true)}
        onReorder={(ids) => void handleReorderServers(ids)}
        onOpenAppSettings={() => openAppSettings('general')}
        theme={resolvedTheme}
        onToggleTheme={() => updatePrefs({ theme: resolvedTheme === 'dark' ? 'light' : 'dark' })}
      />

      {/* Active Server Navigation Sidebar */}
      {activeServer && !appSettingsOpen && (
        <nav
          aria-label="Server navigation"
          className={cn(
            'flex shrink-0 flex-col border-r border-sidebar-border bg-sidebar transition-[width] duration-150',
            compactNav ? 'w-[56px] items-center' : 'w-56',
          )}
        >
          <div className={cn('border-b border-sidebar-border/80', compactNav ? 'flex flex-col items-center p-2' : 'px-3 py-2.5')}>
            {compactNav ? (
              <Tooltip side="right" content="Expand sidebar">
                <Button
                  type="button"
                  variant="ghost"
                  size="icon"
                  onClick={toggleSidebar}
                  aria-label="Expand sidebar"
                  className="size-9 text-muted-foreground hover:text-foreground"
                >
                  <PanelLeftOpen className="size-4" strokeWidth={1.75} />
                </Button>
              </Tooltip>
            ) : (
              <div className="flex items-center justify-between gap-2 pl-0.5">
                <div className="flex min-w-0 items-center gap-2">
                  <span
                    aria-hidden="true"
                    className={cn(
                      'size-2 shrink-0 rounded-full',
                      healthDotClass(activeServer.health),
                    )}
                  />
                  <span className="truncate text-body font-semibold tracking-tight text-foreground">
                    {activeServer.name}
                  </span>
                </div>
                <Tooltip side="right" content="Collapse sidebar">
                  <Button
                    type="button"
                    variant="ghost"
                    size="icon-compact"
                    onClick={toggleSidebar}
                    aria-label="Collapse sidebar"
                    className="shrink-0 text-muted-foreground hover:text-foreground"
                  >
                    <PanelLeftClose className="size-4" strokeWidth={1.75} />
                  </Button>
                </Tooltip>
              </div>
            )}
          </div>

          <TooltipGroup>
            <div
              ref={navListRef}
              onMouseEnter={navHover.handlers.onMouseEnter}
              onMouseMove={navHover.handlers.onMouseMove}
              onMouseLeave={navHover.handlers.onMouseLeave}
              onClick={navHover.handlers.onClick}
              className={cn(
                'relative flex-1 overflow-y-auto p-2',
                compactNav && 'flex flex-col items-center',
              )}
            >
              <FluidHoverHighlight hover={navHover} className={cn('z-0', shape.item)} />
              {(() => {
                let runningIdx = 0
                return navGroups.map((group, gIdx) => (
                  <div
                    key={group.id}
                    className={cn(
                      'space-y-0.5',
                      gIdx > 0 &&
                        (compactNav
                          ? 'mt-2 border-t border-sidebar-border/70 pt-2'
                          : 'mt-2.5 border-t border-sidebar-border/60 pt-2.5'),
                      compactNav && 'flex w-full flex-col items-center',
                    )}
                  >
                    {group.items.map((item) => {
                      const idx = runningIdx++
                      return (
                        <SidebarNavItem
                          key={item.id}
                          item={item}
                          index={idx}
                          active={section === item.id}
                          compact={compactNav}
                          registerItem={navHover.registerItem}
                          onClick={() => {
                            setSection(item.id)
                            if (item.id !== 'apps') setSelectedAppId(null)
                          }}
                        />
                      )
                    })}
                  </div>
                ))
              })()}
            </div>
          </TooltipGroup>

          <div className={cn('border-t border-sidebar-border/80', compactNav ? 'flex justify-center p-2' : 'p-2')}>
            <ProfileMenu
              name={accountName}
              detail={activeMe ? <span className="capitalize">{activeMe.role}</span> : undefined}
              menuDetail={activeMe?.user.email ?? activeServer.user_email ?? undefined}
              avatar={accountAvatar('size-7 rounded-md text-micro')}
              menuAvatar={accountAvatar('size-9 rounded-lg text-caption')}
              collapsed={compactNav}
              items={[
                {
                  id: 'account',
                  label: 'Account',
                  icon: UserIcon,
                  active: section === 'account',
                  onSelect: () => {
                    setSelectedAppId(null)
                    setSection('account')
                  },
                },
                {
                  id: 'app-settings',
                  label: 'App settings',
                  icon: Settings,
                  onSelect: () => openAppSettings('general'),
                },
              ]}
              theme={prefs.theme}
              onThemeChange={(theme) => updatePrefs({ theme })}
            />
          </div>
        </nav>
      )}

      {/* Main Content Area */}
      <div className="flex min-w-0 flex-1 flex-col overflow-hidden bg-background">
        <header className="flex h-10 shrink-0 items-center justify-between gap-3 border-b border-border/80 bg-background px-5">
          {/* Interactive Breadcrumb */}
          <nav aria-label="Breadcrumb" className="flex min-w-0 items-center gap-1.5 text-body text-muted-foreground">
            {appSettingsOpen ? (
              <>
                <button
                  type="button"
                  onClick={() => setAppSettingsOpen(false)}
                  className="truncate transition-colors hover:text-foreground"
                >
                  Hoplet Desktop
                </button>
                <ChevronRight aria-hidden="true" className="size-3.5 shrink-0 text-muted-foreground/60" />
                <span className="truncate font-medium text-foreground">App Settings</span>
              </>
            ) : (
              <>
                <button
                  type="button"
                  onClick={() => {
                    setSelectedAppId(null)
                    setSection('overview')
                  }}
                  className="truncate font-medium text-foreground transition-colors hover:text-primary"
                >
                  {activeServer ? activeServer.name : 'Hoplet Desktop'}
                </button>
                {activeServer && (
                  <>
                    <ChevronRight aria-hidden="true" className="size-3.5 shrink-0 text-muted-foreground/60" />
                    <button
                      type="button"
                      onClick={() => setSelectedAppId(null)}
                      className={cn(
                        'truncate transition-colors',
                        selectedAppName
                          ? 'hover:text-foreground'
                          : 'font-medium text-foreground',
                      )}
                    >
                      {sectionLabel}
                    </button>
                    {selectedAppName && (
                      <>
                        <ChevronRight aria-hidden="true" className="size-3.5 shrink-0 text-muted-foreground/60" />
                        <span className="truncate font-medium text-foreground">{selectedAppName}</span>
                      </>
                    )}
                  </>
                )}
              </>
            )}
          </nav>

          <div className="flex shrink-0 items-center gap-2">
            {/* Live and finished local builds / uploads; each row opens its logs. */}
            <StatusIsland
              tasks={islandTasks}
              onDismiss={(id) => setDismissedJobs((prev) => new Set(prev).add(id))}
            />

            {updateLabel && (
              <Button
                type="button"
                variant="secondary"
                size="compact"
                leadingIcon={Download}
                onClick={() => openAppSettings('updates')}
              >
                {updateLabel}
              </Button>
            )}

            {/* Show a subtle reset pill only when zoomed away from 100% */}
            {prefs.zoom !== 1 && (
              <button
                type="button"
                onClick={resetZoom}
                title={`Reset zoom to 100% (${MOD_KEY}+0)`}
                className={cn(
                  'inline-flex h-7 items-center border border-border bg-card/70 px-2 text-micro font-medium text-primary tabular-nums transition-colors hover:bg-hover',
                  shape.button,
                )}
              >
                {zoomPercent}%
              </button>
            )}

            <button
              type="button"
              onClick={() => setPaletteOpen(true)}
              className={cn(
                'inline-flex h-7 min-w-40 items-center justify-between gap-3 border border-border/80 bg-card px-2.5 text-caption text-muted-foreground transition-colors hover:bg-hover hover:text-foreground outline-none focus-visible:ring-2 focus-visible:ring-[color:var(--focus-ring)]',
                shape.button,
              )}
            >
              <span className="inline-flex items-center gap-1.5">
                <Search className="size-3.5 shrink-0" strokeWidth={1.75} />
                <span>Jump to…</span>
              </span>
              <KeyCaps keys={[MOD_KEY, 'K']} />
            </button>

            <Tooltip side="bottom" content="Keyboard shortcuts">
              <Button
                type="button"
                variant="ghost"
                size="icon-compact"
                aria-label="Keyboard shortcuts"
                onClick={() => setShortcutsOpen(true)}
                className="text-muted-foreground hover:text-foreground"
              >
                <Keyboard className="size-4" strokeWidth={1.75} />
              </Button>
            </Tooltip>
          </div>
        </header>

        <TelemetryBar />
        <main className="flex min-h-0 flex-1 flex-col overflow-y-auto">
          {activeServer ? (
            <ApprovalCenter
              key={activeServer.id}
              serverId={activeServer.id}
              role={activeMe?.role}
              open={approvalInbox}
              onOpen={(planId) => setApprovalInbox({ planId })}
              onClose={() => setApprovalInbox(null)}
            />
          ) : null}
          {!appSettingsOpen &&
            activeServer &&
            (activeServer.health === 'tls_mismatch' ||
              activeServer.health === 'unauthorized' ||
              activeServer.health === 'offline' ||
              activeServer.health === 'degraded') && (
              <div
                role="alert"
                className={cn(
                  'flex shrink-0 flex-wrap items-center justify-between gap-3 border-b px-5 py-2 text-caption',
                  activeServer.health === 'degraded'
                    ? 'border-warn/30 bg-warn/10 text-foreground'
                    : 'border-fail/30 bg-fail/10 text-foreground',
                )}
              >
                <div className="flex min-w-0 items-center gap-2">
                  {activeServer.health === 'tls_mismatch' ? (
                    <ShieldAlert aria-hidden="true" className="size-3.5 shrink-0 text-fail" />
                  ) : activeServer.health === 'unauthorized' ? (
                    <KeyRound aria-hidden="true" className="size-3.5 shrink-0 text-fail" />
                  ) : (
                    <AlertTriangle
                      aria-hidden="true"
                      className={cn(
                        'size-3.5 shrink-0',
                        activeServer.health === 'degraded' ? 'text-warn-text' : 'text-fail',
                      )}
                    />
                  )}
                  <span className="font-medium">
                    {activeServer.health === 'tls_mismatch'
                      ? `${activeServer.name} TLS certificate changed`
                      : activeServer.health === 'unauthorized'
                        ? `${activeServer.name} device token expired or revoked`
                        : activeServer.health === 'offline'
                          ? `${activeServer.name} is offline${snapshotQuery.data?.from_cache ? ' · showing cached snapshot' : ''}`
                          : `${activeServer.name} reported an issue`}
                  </span>
                  {activeServer.health_error && (
                    <span className="truncate font-mono text-caption text-muted-foreground">
                      — {activeServer.health_error}
                    </span>
                  )}
                </div>
                <div className="flex shrink-0 items-center gap-1.5">
                  {activeServer.health === 'tls_mismatch' ? (
                    <Button
                      type="button"
                      variant="primary"
                      size="compact"
                      leadingIcon={ShieldAlert}
                      onClick={() => setVerifyTlsServer(activeServer)}
                    >
                      Verify New Certificate
                    </Button>
                  ) : activeServer.health === 'unauthorized' ? (
                    <Button
                      type="button"
                      variant="primary"
                      size="compact"
                      leadingIcon={KeyRound}
                      onClick={() => setReauthServer(activeServer)}
                    >
                      Re-authenticate
                    </Button>
                  ) : (
                    <Button
                      type="button"
                      variant="tertiary"
                      size="compact"
                      leadingIcon={RefreshCw}
                      loading={reconnecting}
                      onClick={() => void handleReconnectServer()}
                    >
                      Reconnect
                    </Button>
                  )}
                </div>
              </div>
            )}
          <ErrorBoundary
            resetKey={`${activeServerId ?? ''}:${section}:${selectedAppId ?? ''}:${appSettingsOpen ? '1' : '0'}`}
          >
          <Suspense
            fallback={
              <Page title="Loading…">
                <Panel flush>
                  <SkeletonRows rows={5} />
                </Panel>
              </Page>
            }
          >
          {appSettingsOpen ? (
            <DesktopSettingsView
              tab={appSettingsTab}
              onTabChange={setAppSettingsTab}
              onClose={() => setAppSettingsOpen(false)}
              lastSwitchMs={lastSwitchMs}
              servers={servers}
              activeServerId={activeServerId}
              onSelectServer={(id) => void handleSelectServer(id)}
              onAddServer={() => setAddOpen(true)}
              onReauthServer={(srv) => setReauthServer(srv)}
              onVerifyTlsServer={(srv) => setVerifyTlsServer(srv)}
              onRemoveServer={handleRemoveServer}
              onReorderServers={(ids) => void handleReorderServers(ids)}
            />
          ) : !activeServer ? (
            <EmptyState
              icon={Server}
              title="No Hoplet servers paired"
              className="flex-1"
              action={
                <>
                  <Button
                    type="button"
                    variant="primary"
                    leadingIcon={Server}
                    onClick={() => setAddOpen(true)}
                  >
                    Add Hoplet Server
                  </Button>
                  <Button
                    type="button"
                    variant="tertiary"
                    leadingIcon={Settings}
                    onClick={() => openAppSettings('general')}
                  >
                    App Settings
                  </Button>
                </>
              }
            >
              Connect over HTTPS, LAN, or Tailscale to manage apps, databases, and logs.
            </EmptyState>
          ) : (
            <>
              {section === 'overview' && (
                <OverviewView
                  server={activeServer}
                  snapshot={snapshotQuery.data}
                  role={activeMe?.role}
                  loading={snapshotQuery.isFetching}
                  onRefresh={() => void snapshotQuery.refetch()}
                  onOpenApps={() => {
                    setSelectedAppId(null)
                    setSection('apps')
                  }}
                  onOpenApp={(appId, tab = 'deployments') => {
                    setSelectedAppId(appId)
                    setAppTab(tab)
                    setSection('apps')
                  }}
                  onDeployApp={() => openDeployModal()}
                  onOpenBackup={() => {
                    setSelectedAppId(null)
                    setSettingsTab('backup')
                    setSection('settings')
                  }}
                  onServersChanged={() => void qc.invalidateQueries({ queryKey: ['desktop', 'servers'] })}
                  onOpenLocalRepos={() => {
                    setSelectedAppId(null)
                    setSection('local')
                  }}
                  onOpenDatabases={(dbId) => {
                    setSelectedAppId(null)
                    setFocusDbId(dbId ?? null)
                    setSection('databases')
                  }}
                  onCreateDatabase={openCreateDatabase}
                />
              )}
              {section === 'topology' && (
                <TopologyView
                  key={activeServer.id}
                  serverId={activeServer.id}
                  serverUrl={activeServer.url}
                  role={activeMe?.role}
                  projects={snapshotQuery.data?.projects ?? []}
                  apps={snapshotQuery.data?.apps ?? []}
                  databases={snapshotQuery.data?.databases ?? []}
                  initialTab={topologyTab}
                  focusProjectId={focusProjectId}
                  onConsumeFocusProject={() => setFocusProjectId(null)}
                  onOpenApp={(appId) => {
                    const targetApp = (snapshotQuery.data?.apps ?? []).find((a) => a.id === appId)
                    setSelectedAppId(appId)
                    setAppTab(targetApp?.build_type === 'compose' ? 'services' : 'deployments')
                    setSection('apps')
                  }}
                  onOpenDatabase={(dbId) => {
                    setSelectedAppId(null)
                    setFocusDbId(dbId)
                    setSection('databases')
                  }}
                  onRefreshServer={() => void snapshotQuery.refetch()}
                />
              )}
              {section === 'apps' && (
                <AppsView
                  key={activeServer.id}
                  serverId={activeServer.id}
                  serverUrl={activeServer.url}
                  role={activeMe?.role}
                  projects={snapshotQuery.data?.projects ?? []}
                  apps={snapshotQuery.data?.apps ?? []}
                  databases={snapshotQuery.data?.databases ?? []}
                  system={snapshotQuery.data?.system ?? null}
                  selectedAppId={selectedAppId}
                  activeTab={appTab}
                  autoOpenTerminal={autoOpenTerminal}
                  onConsumeAutoOpenTerminal={() => setAutoOpenTerminal(false)}
                  onSelectApp={setSelectedAppId}
                  onSelectTab={setAppTab}
                  onRefreshServer={() => void snapshotQuery.refetch()}
                  onDeployNew={() => openDeployModal()}
                />
              )}
              {section === 'catalog' && (
                <CatalogView
                  supportsStacks={Boolean((snapshotQuery.data?.meta ?? activeServer.meta)?.capabilities.includes('catalog_stacks'))}
                  key={activeServer.id}
                  serverId={activeServer.id}
                  projects={snapshotQuery.data?.projects ?? []}
                  canDeploy={canDeploy}
                  canAdopt={canAdopt}
                  onDeployed={(app) => {
                    void snapshotQuery.refetch()
                    setSelectedAppId(app.id)
                    setAppTab('deployments')
                    setSection('apps')
                  }}
                />
              )}
              {section === 'local' && (
                <LocalReposView
                  key={activeServer.id}
                  serverId={activeServer.id}
                  serverName={activeServer.name}
                  apps={snapshotQuery.data?.apps ?? []}
                  canDeploy={canDeploy}
                  onDeployRepo={(path, name, buildLocally) =>
                    openDeployModal(path, name, buildLocally)
                  }
                  onOpenExistingApp={(appId, tab) => {
                    setSelectedAppId(appId)
                    setAppTab(tab)
                    setSection('apps')
                  }}
                />
              )}
              {section === 'databases' && (
                <DatabasesView
                  key={activeServer.id}
                  serverId={activeServer.id}
                  role={activeMe?.role}
                  projects={snapshotQuery.data?.projects ?? []}
                  databases={snapshotQuery.data?.databases ?? []}
                  focusDbId={focusDbId}
                  onConsumeFocusDb={() => setFocusDbId(null)}
                  autoOpenCreate={autoOpenCreateDb}
                  onConsumeAutoCreate={() => setAutoOpenCreateDb(false)}
                  onOpenProject={(projectId) => {
                    setSelectedAppId(null)
                    setFocusProjectId(projectId)
                    setTopologyTab('services')
                    setSection('topology')
                  }}
                  onRefresh={() => void snapshotQuery.refetch()}
                />
              )}
              {section === 'settings' && (
                <SettingsView
                  key={activeServer.id}
                  databases={snapshotQuery.data?.databases ?? []}
                  projects={snapshotQuery.data?.projects ?? []}
                  server={activeServer}
                  servers={servers}
                  tab={settingsTab}
                  onTabChange={setSettingsTab}
                  onServersChanged={() => void qc.invalidateQueries({ queryKey: ['desktop', 'servers'] })}
                  onRefreshServer={() => void snapshotQuery.refetch()}
                />
              )}
              {section === 'account' && <DesktopAccountView key={activeServer.id} server={activeServer} />}
            </>
          )}
          </Suspense>
          </ErrorBoundary>
        </main>
      </div>

      <AddServerModal
        open={addOpen || Boolean(reauthServer)}
        reauthServer={reauthServer}
        onClose={() => {
          setAddOpen(false)
          setReauthServer(null)
        }}
        onAdded={(srv) => {
          const wasReauth = Boolean(reauthServer)
          setAddOpen(false)
          setReauthServer(null)
          if (!wasReauth) {
            setAppSettingsOpen(false)
            setSection(prefs.defaultSection)
          }
          void qc.invalidateQueries({ queryKey: ['desktop', 'servers'] })
          void qc.invalidateQueries({ queryKey: ['desktop', 'app-info'] })
          void qc.invalidateQueries({ queryKey: ['desktop', 'snapshot', srv.id] })
          void qc.invalidateQueries({ queryKey: ['desktop', srv.id, 'me'] })
          void qc.invalidateQueries({ queryKey: ['desktop', srv.id, 'settings'] })
        }}
      />

      <VerifyTlsPinModal
        server={verifyTlsServer}
        onClose={() => setVerifyTlsServer(null)}
        onUpdated={(srv) => {
          void qc.invalidateQueries({ queryKey: ['desktop', 'servers'] })
          void qc.invalidateQueries({ queryKey: ['desktop', 'app-info'] })
          void qc.invalidateQueries({ queryKey: ['desktop', 'snapshot', srv.id] })
          void qc.invalidateQueries({ queryKey: ['desktop', srv.id, 'me'] })
          void qc.invalidateQueries({ queryKey: ['desktop', srv.id, 'settings'] })
        }}
      />

      {activeServer && (
        <DeployModal
          open={deployModal.open}
          serverId={activeServer.id}
          serverUrl={activeServer.url}
          projects={snapshotQuery.data?.projects ?? []}
          initialLocalPath={deployModal.initialLocalPath}
          initialName={deployModal.initialName}
          initialBuildLocally={deployModal.initialBuildLocally}
          onClose={() => setDeployModal({ open: false })}
          onDeployed={(app, initialTab = 'deployments') => {
            void snapshotQuery.refetch()
            setAppSettingsOpen(false)
            setSelectedAppId(app.id)
            setAppTab(initialTab)
            setSection('apps')
          }}
        />
      )}

      <CommandPalette
        open={paletteOpen}
        onClose={() => setPaletteOpen(false)}
        servers={servers}
        activeServer={activeServer}
        activeRole={activeMe?.role}
        apps={snapshotQuery.data?.apps ?? []}
        databases={snapshotQuery.data?.databases ?? []}
        onSelectServer={(id) => void handleSelectServer(id)}
        onNavigate={(sec, appId, tab) => {
          setAppSettingsOpen(false)
          setSection(sec)
          if (appId) setSelectedAppId(appId)
          else setSelectedAppId(null)
          if (tab) {
            if (sec === 'settings') setSettingsTab(tab as SettingsTab)
            else if (sec === 'topology') setTopologyTab(tab as TopologyTab)
            else {
              setAppTab(tab as AppDetailTab)
              if (tab === 'terminal') setAutoOpenTerminal(true)
            }
          }
        }}
        onOpenDatabase={(dbId) => {
          setAppSettingsOpen(false)
          setSelectedAppId(null)
          setFocusDbId(dbId)
          setSection('databases')
        }}
        onRefreshServer={() => {
          void snapshotQuery.refetch()
          toast.success(`Refreshing ${activeServer?.name ?? 'server'}…`)
        }}
        onReconnectServer={() => void handleReconnectServer()}
        onAddServer={() => setAddOpen(true)}
        onDeployApp={() => openDeployModal()}
        onCreateDatabase={openCreateDatabase}
        onOpenAppSettings={openAppSettings}
      />

      <Dialog open={shortcutsOpen} onOpenChange={setShortcutsOpen}>
        <DialogContent className="max-w-sm">
          <DialogHeader>
            <DialogTitle>Keyboard Shortcuts</DialogTitle>
            <DialogDescription>Navigate servers, views, and UI zoom.</DialogDescription>
          </DialogHeader>
          <div className="divide-y divide-border/70 text-body">
            {[
              ['Command menu', [MOD_KEY, 'K']],
              ['Switch server', [MOD_KEY, '1–9']],
              ['Add server', [MOD_KEY, 'N']],
              ['App settings', [MOD_KEY, ',']],
              ['Zoom in / out', [MOD_KEY, '+/-']],
              ['Reset zoom', [MOD_KEY, '0']],
            ].map(([label, keys]) => (
              <div key={label as string} className="flex items-center justify-between py-2.5">
                <span className="text-foreground">{label as string}</span>
                <KeyCaps keys={keys as string[]} />
              </div>
            ))}
          </div>
        </DialogContent>
      </Dialog>
    </div>
  )
}

function DesktopAccountView({ server }: { server: ServerView }) {
  const settingsQuery = useQuery({
    queryKey: ['desktop', server.id, 'settings'],
    queryFn: () => desktopApi.getServerSettings(server.id),
  })

  return (
    <Page
      title="Account"
      description={
        <span className="inline-flex flex-wrap items-center gap-2 font-mono text-caption">
          <span className="font-sans font-medium text-foreground">{server.name}</span>
          <span>·</span>
          <span>{settingsQuery.data?.me?.user.email ?? server.user_email ?? server.url}</span>
        </span>
      }
      actions={
        <Button
          type="button"
          variant="tertiary"
          leadingIcon={RefreshCw}
          loading={settingsQuery.isFetching}
          onClick={() => void settingsQuery.refetch()}
        >
          Refresh
        </Button>
      }
    >
      <AccountSettingsPanel
        serverId={server.id}
        serverName={server.name}
        serverUrl={server.url}
        me={settingsQuery.data?.me}
        tokens={settingsQuery.data?.tokens ?? []}
        onChanged={() => void settingsQuery.refetch()}
      />
    </Page>
  )
}
