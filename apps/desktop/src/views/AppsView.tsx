import { isCatalogStack } from '@hoplet/ui/lib/catalog'
import { useQuery, useQueryClient } from '@tanstack/react-query'
import {
  Activity,
  AlertTriangle,
  ArrowLeft,
  Box,
  ChevronRight,
  Copy,
  Ellipsis,
  ExternalLink,
  FileCode2,
  FolderGit2,
  FolderPlus,
  GitBranch,
  Globe,
  HardDrive,
  KeyRound,
  Layers,
  Lock,
  Pencil,
  Play,
  Plus,
  RefreshCw,
  Rocket,
  RotateCcw,
  Save,
  ScrollText,
  Search,
  Settings,
  ShieldCheck,
  Square,
  Terminal,
  Trash2,
  Webhook,
  X,
} from 'lucide-react'
import { lazy, Suspense, useEffect, useMemo, useRef, useState, type ComponentType, type FormEvent } from 'react'
import { toast } from '@hoplet/ui/toast'
import { JobChip, type JobStatus } from '@hoplet/ui/job-chip'
import { KeyReveal } from '@hoplet/ui/key-reveal'
import { copyText } from '@hoplet/ui/lib/clipboard'
import { EnvDiffPanel } from '../panels/EnvDiffPanel'
import { LocalBuildLogPanel } from '../panels/LocalBuildLogPanel'
import { LocalGitPanel } from '../panels/LocalGitPanel'
import { LogStreamView } from '../panels/LogStreamView'
import { PreviewsPanel } from '../panels/PreviewsPanel'
import { AppEnvironmentSection } from '../panels/AppEnvironmentSection'
import { DeleteProjectDialog, EditProjectDialog } from '../modals/ProjectDialogs'
import { SearchInput } from '../components/SearchInput'
import { SegmentedControl } from '../components/SegmentedControl'
import { SkeletonRows } from '../components/SkeletonRows'
import { UsagePanel } from '../panels/UsagePanel'
import {
  ACCESS_KEYS,
  ACCESS_LABEL,
  normalizeSleepValue,
  sleepOptionsFor,
  TLS_KEYS,
  TLS_LABEL,
  type DomainAccessMode,
  type DomainTlsMode,
} from '@hoplet/ui/app/domain'
import { Page, Panel } from '@hoplet/ui/app/page'
import { EmptyState, Status, statusTone } from '@hoplet/ui/app/state'
import { Badge } from '@hoplet/ui/badge'
import { Banner, BannerAction, BannerActions, BannerDescription, BannerTitle } from '@hoplet/ui/banner'
import { Button } from '@hoplet/ui/button'
import { Checkbox } from '@hoplet/ui/checkbox'
import {
  Combobox,
  ComboboxContent,
  ComboboxEmpty,
  ComboboxInput,
  ComboboxItem,
  ComboboxList,
} from '@hoplet/ui/combobox'
import { ConfirmDialog } from '@hoplet/ui/confirm-dialog'
import {
  DropdownContent,
  DropdownMenu,
  DropdownSeparator,
  DropdownTrigger,
  MenuItem,
} from '@hoplet/ui/dropdown'
import { Field, FieldDescription, FieldError, FieldLabel } from '@hoplet/ui/field'
import { Input } from '@hoplet/ui/input'
import { Select, SelectContent, SelectItem, SelectTrigger } from '@hoplet/ui/select'
import { Switch } from '@hoplet/ui/switch'
import { Tabs, TabsItem } from '@hoplet/ui/tabs'
import {
  domainToUrl,
  formatBytes,
  relativeTime,
  WORKLOAD_STATUS_ORDER,
} from '@/lib/format'
import { formatDeploymentTrigger } from '@/lib/ux'
import { desktopApi } from '@/lib/ipc'
import {
  stageLabel,
  useAppLocalBuildJobs,
  type LocalDeployTargetKind,
} from '@/lib/localBuilds'
import type {
  App,
  AppWebhook,
  BuildType,
  ComposeServiceStatus,
  Database,
  GithubRepo,
  Project,
  Role,
  SystemInfo,
} from '@/lib/types'
import { cn } from '@hoplet/ui/lib/utils'

const BUILD_TYPE_OPTIONS: { id: BuildType; label: string; hint: string }[] = [
  { id: 'auto', label: 'Auto-detect', hint: 'Dockerfile if present, else Railpack' },
  { id: 'dockerfile', label: 'Dockerfile', hint: 'Build from a Dockerfile path' },
  { id: 'compose', label: 'Docker Compose', hint: 'Multi-service compose stack' },
  { id: 'railpack', label: 'Railpack', hint: 'Zero-config buildpacks' },
  { id: 'spa', label: 'Static / SPA', hint: 'Serve static bundle via Caddy' },
]

function buildTypeLabel(bt?: BuildType) {
  switch (bt) {
    case 'dockerfile':
      return 'Dockerfile'
    case 'compose':
      return 'Compose'
    case 'railpack':
      return 'Railpack'
    case 'spa':
      return 'Static / SPA'
    default:
      return null
  }
}

function normalizeGitCloneUrl(url: string): string {
  return url.trim().replace(/\/+$/, '').replace(/\.git$/i, '').toLowerCase()
}

function parseGithubOwnerRepo(
  rawUrl: string,
  githubWeb?: string | null,
  repos?: GithubRepo[],
): { owner: string; repo: string } | null {
  const raw = rawUrl.trim()
  if (!raw) return null

  if (repos && repos.length > 0) {
    const normalized = normalizeGitCloneUrl(raw)
    const matched = repos.find((r) => normalizeGitCloneUrl(r.clone_url) === normalized)
    if (matched) {
      const [owner, repo] = matched.full_name.split('/')
      if (owner && repo) return { owner, repo }
    }
  }

  const base = (githubWeb?.trim() || 'https://github.com').replace(/\/+$/, '')
  let webAuthority = 'github.com'
  let webHost = 'github.com'
  try {
    const parsed = new URL(base.includes('://') ? base : `https://${base}`)
    webAuthority = parsed.host.toLowerCase()
    webHost = parsed.hostname.toLowerCase()
  } catch {
    const stripped = base.replace(/^https?:\/\//i, '').split('/')[0]?.toLowerCase()
    if (stripped) {
      webAuthority = stripped
      webHost = stripped.replace(/:\d+$/, '')
    }
  }

  const trimmed = raw.replace(/\/+$/, '')
  let rest: string | null = null
  const httpMatch = /^https?:\/\/([^/]+)\/(.+)$/i.exec(trimmed)
  if (httpMatch) {
    const authority = httpMatch[1].replace(/^[^@]+@/, '').toLowerCase()
    if (authority === webAuthority) rest = httpMatch[2]
  } else {
    const scpMatch = /^git@([^:]+):(.+)$/i.exec(trimmed)
    if (scpMatch && scpMatch[1].toLowerCase() === webHost) {
      rest = scpMatch[2]
    } else {
      const sshMatch = /^ssh:\/\/git@([^/]+)\/(.+)$/i.exec(trimmed)
      if (sshMatch) {
        const sshHost = sshMatch[1].replace(/:\d+$/, '').toLowerCase()
        if (sshHost === webHost) rest = sshMatch[2]
      }
    }
  }

  if (!rest) return null
  const cleaned = rest.replace(/\.git$/i, '')
  const parts = cleaned.split('/')
  if (parts.length !== 2) return null
  const [owner, repo] = parts
  const valid = /^[A-Za-z0-9_.-]+$/
  if (!owner || !repo || owner.startsWith('.') || repo.startsWith('.')) return null
  if (!valid.test(owner) || !valid.test(repo)) return null
  return { owner, repo }
}

const TerminalTabs = lazy(() =>
  import('../panels/TerminalTabs').then((m) => ({ default: m.TerminalTabs })),
)

export type AppDetailTab =
  | 'services'
  | 'deployments'
  | 'metrics'
  | 'logs'
  | 'env'
  | 'local-git'
  | 'domains'
  | 'previews'
  | 'terminal'
  | 'settings'

interface AppsViewProps {
  serverId: string
  serverUrl: string
  role?: Role
  projects: Project[]
  apps: App[]
  databases: Database[]
  system?: SystemInfo | null
  selectedAppId: string | null
  activeTab: AppDetailTab
  autoOpenTerminal?: boolean
  onConsumeAutoOpenTerminal?: () => void
  onSelectApp: (id: string | null) => void
  onSelectTab: (tab: AppDetailTab) => void
  onRefreshServer: () => void
  onDeployNew: () => void
}

const DEPLOYMENT_JOB: Record<string, { status: JobStatus; label?: string }> = {
  queued: { status: 'queued' },
  building: { status: 'running', label: 'Building' },
  deploying: { status: 'running', label: 'Deploying' },
  running: { status: 'success', label: 'Running' },
  superseded: { status: 'success', label: 'Superseded' },
  failed: { status: 'error' },
  cancelled: { status: 'cancelled' },
}

function DeploymentChip({
  status,
  startedAt,
  finishedAt,
}: {
  status: string
  startedAt?: string | null
  finishedAt?: string | null
}) {
  const job = DEPLOYMENT_JOB[status] ?? { status: 'queued' as const, label: status }
  return (
    <JobChip
      size="compact"
      status={job.status}
      label={job.label}
      startedAt={startedAt}
      finishedAt={finishedAt}
    />
  )
}

function copyWithToast(text: string, message: string) {
  void copyText(text).then((ok) => (ok ? toast.success(message) : toast.error('Copy blocked')))
}

export function AppsView({
  serverId,
  serverUrl,
  role,
  projects,
  apps,
  databases,
  system,
  selectedAppId,
  activeTab,
  autoOpenTerminal = false,
  onConsumeAutoOpenTerminal,
  onSelectApp,
  onSelectTab,
  onRefreshServer,
  onDeployNew,
}: AppsViewProps) {
  const canDeploy = role === 'developer' || role === 'admin' || role === 'owner'
  const canAdmin = role === 'admin' || role === 'owner'
  const [projectFilter, setProjectFilter] = useState<string>('all')
  const [appSearch, setAppSearch] = useState('')
  const [newProjectOpen, setNewProjectOpen] = useState(false)
  const [newProjectName, setNewProjectName] = useState('')
  const [newProjectDesc, setNewProjectDesc] = useState('')
  const [creatingProject, setCreatingProject] = useState(false)
  const [editingProject, setEditingProject] = useState<Project | null>(null)
  const [deletingProject, setDeletingProject] = useState<Project | null>(null)

  const [confirmState, setConfirmRequest] = useState<{
    title: string
    description: string
    target?: string
    requireTypedTarget?: boolean
    confirmLabel: string
    tone: 'danger' | 'warning'
    action: () => Promise<void>
  } | null>(null)
  const [confirmOpen, setConfirmOpen] = useState(false)

  function setConfirmState(request: NonNullable<typeof confirmState>) {
    setConfirmRequest(request)
    setConfirmOpen(true)
  }

  const [newDomainHost, setNewDomainHost] = useState('')
  const [newDomainPath, setNewDomainPath] = useState('/')
  const [newDomainStripPath, setNewDomainStripPath] = useState(false)
  const [newDomainInternalPath, setNewDomainInternalPath] = useState('')
  const [newDomainContainerPort, setNewDomainContainerPort] = useState('')
  const [newDomainService, setNewDomainService] = useState('')
  const [newDomainListenerPort, setNewDomainListenerPort] = useState('')
  const [showAdvancedDomain, setShowAdvancedDomain] = useState(false)
  const [newDomainTls, setNewDomainTls] = useState('auto')
  const [newDomainAccess, setNewDomainAccess] = useState('public')
  const [newDomainError, setNewDomainError] = useState<string | null>(null)
  const [lastDomainWarning, setLastDomainWarning] = useState<string | null>(null)
  const domainDefaultsHydratedRef = useRef<string | null>(null)
  const [composeLogService, setComposeLogService] = useState<string>('all')
  const [composeTermService, setComposeTermService] = useState<string | null>(null)
  const [showComposeFile, setShowComposeFile] = useState(false)
  const [busyServiceKey, setBusyServiceKey] = useState<string | null>(null)
  const [busyActionId, setBusyActionId] = useState<string | null>(null)
  const [inspectDeployId, setInspectDeployId] = useState<string | null>(null)
  const [localDeployTarget, setLocalDeployTarget] = useState<LocalDeployTargetKind>('main')
  const qc = useQueryClient()

  const { runningJob: activeLocalBuild, latestJob: latestLocalBuild } = useAppLocalBuildJobs(
    serverId,
    selectedAppId ?? '',
  )

  const detailQuery = useQuery({
    queryKey: ['desktop', serverId, 'app', selectedAppId],
    queryFn: () => desktopApi.getAppDetail(serverId, selectedAppId!),
    enabled: Boolean(selectedAppId),
    refetchInterval: (query) => {
      const deps = query.state.data?.deployments ?? []
      const anyActive = deps.some(
        (d) => d.status === 'queued' || d.status === 'building' || d.status === 'deploying',
      )
      return anyActive ? 4_000 : false
    },
  })

  const detail = detailQuery.data
  const selectedApp = detail?.app ?? apps.find((a) => a.id === selectedAppId)
  const isSelectedCompose = selectedApp?.build_type === 'compose'

  const composeServicesQuery = useQuery({
    queryKey: ['desktop', serverId, 'app', selectedAppId, 'compose-services'],
    queryFn: () => desktopApi.listComposeServices(serverId, selectedAppId!),
    enabled: Boolean(selectedAppId && isSelectedCompose),
    refetchInterval: activeTab === 'services' ? 5_000 : false,
  })

  const serverSettingsQuery = useQuery({
    queryKey: ['desktop', serverId, 'settings'],
    queryFn: () => desktopApi.getServerSettings(serverId),
    enabled: Boolean(selectedAppId && activeTab === 'domains'),
    staleTime: 30_000,
    retry: false,
  })
  const network = serverSettingsQuery.data?.network ?? null

  const composeFileQuery = useQuery({
    queryKey: ['desktop', serverId, 'app', selectedAppId, 'compose-file'],
    queryFn: () => desktopApi.getComposeFile(serverId, selectedAppId!),
    enabled: Boolean(selectedAppId && isSelectedCompose && showComposeFile),
    retry: false,
  })
  const [editName, setEditName] = useState('')
  const [editImage, setEditImage] = useState('')
  const [editGitUrl, setEditGitUrl] = useState('')
  const [editGitBranch, setEditGitBranch] = useState('')
  const [editBuildType, setEditBuildType] = useState<BuildType>('auto')
  const [editDockerfile, setEditDockerfile] = useState('')
  const [editComposePath, setEditComposePath] = useState('docker-compose.yml')
  const [editComposeService, setEditComposeService] = useState('')
  const [editStaticOutput, setEditStaticOutput] = useState('dist')
  const [editSpaFallback, setEditSpaFallback] = useState(true)
  const [editBuildCmd, setEditBuildCmd] = useState('')
  const [editStartCmd, setEditStartCmd] = useState('')
  const [editReleaseCmd, setEditReleaseCmd] = useState('')
  const [editSleepSecs, setEditSleepSecs] = useState('0')
  const [editPort, setEditPort] = useState(3000)
  const [editMemoryMb, setEditMemoryMb] = useState('')
  const [editCpuCores, setEditCpuCores] = useState('')
  const [editVolumes, setEditVolumes] = useState<string[]>([])
  const [newVolumePath, setNewVolumePath] = useState('')
  const [editHealthPath, setEditHealthPath] = useState('')
  const [gitUrlInputMode, setGitUrlInputMode] = useState<'auto' | 'picker' | 'custom'>('auto')
  const [autoDeployPending, setAutoDeployPending] = useState(false)
  const [autoDeployOptimistic, setAutoDeployOptimistic] = useState<boolean | null>(null)
  const [settingsDirty, setSettingsDirty] = useState(false)
  const [savingSettings, setSavingSettings] = useState(false)
  const [webhook, setWebhook] = useState<AppWebhook | null>(null)
  const [webhookLoading, setWebhookLoading] = useState(false)
  const [autoOpenTermSession, setAutoOpenTermSession] = useState(false)
  const hydratedAppIdRef = useRef<string | null>(null)

  const githubStatusQuery = useQuery({
    queryKey: ['desktop', serverId, 'github-status'],
    queryFn: () => desktopApi.getGithubStatus(serverId),
    enabled: Boolean(
      selectedAppId && activeTab === 'settings' && selectedApp?.source_kind === 'git',
    ),
    retry: false,
  })

  const ghAppConnected = Boolean(githubStatusQuery.data?.app)

  const githubReposQuery = useQuery({
    queryKey: ['desktop', serverId, 'github-repos'],
    queryFn: () => desktopApi.listGithubRepos(serverId),
    enabled: Boolean(
      selectedAppId &&
        activeTab === 'settings' &&
        selectedApp?.source_kind === 'git' &&
        canDeploy &&
        ghAppConnected,
    ),
    retry: false,
  })

  const githubRepoItems = useMemo(
    () =>
      (githubReposQuery.data ?? []).map((r) => ({
        value: r.full_name,
        label: r.full_name,
        repo: r,
      })),
    [githubReposQuery.data],
  )

  const matchedGithubRepo = useMemo(() => {
    const raw = editGitUrl.trim()
    if (!raw || !githubReposQuery.data?.length) return null
    const target = normalizeGitCloneUrl(raw)
    return githubReposQuery.data.find((r) => normalizeGitCloneUrl(r.clone_url) === target) ?? null
  }, [editGitUrl, githubReposQuery.data])

  const parsedGithubRepo = useMemo(
    () =>
      parseGithubOwnerRepo(
        editGitUrl || selectedApp?.git_url || '',
        githubStatusQuery.data?.github_web,
        githubReposQuery.data,
      ),
    [editGitUrl, selectedApp?.git_url, githubStatusQuery.data?.github_web, githubReposQuery.data],
  )

  const appBranchesQuery = useQuery({
    queryKey: ['desktop', serverId, 'app-gh-branches', parsedGithubRepo?.owner, parsedGithubRepo?.repo],
    queryFn: () =>
      desktopApi.listGithubBranches(serverId, parsedGithubRepo!.owner, parsedGithubRepo!.repo),
    enabled: Boolean(
      selectedAppId &&
        activeTab === 'settings' &&
        selectedApp?.source_kind === 'git' &&
        canDeploy &&
        ghAppConnected &&
        parsedGithubRepo,
    ),
    retry: false,
  })

  const appBranchItems = useMemo(
    () =>
      (appBranchesQuery.data ?? []).map((b) => ({
        value: b.name,
        label: b.name,
        branch: b,
      })),
    [appBranchesQuery.data],
  )

  useEffect(() => {
    setInspectDeployId(null)
    setWebhook(null)
    setLocalDeployTarget('main')
    setGitUrlInputMode('auto')
    setAutoDeployOptimistic(null)
    setSettingsDirty(false)
    setComposeLogService('all')
    setComposeTermService(null)
    setShowComposeFile(false)
    setNewDomainHost('')
    setNewDomainPath('/')
    setNewDomainStripPath(false)
    setNewDomainInternalPath('')
    setNewDomainContainerPort('')
    setNewDomainService('')
    setNewDomainListenerPort('')
    setNewDomainTls('auto')
    setNewDomainAccess('public')
    setNewDomainError(null)
    setLastDomainWarning(null)
    setShowAdvancedDomain(false)
    domainDefaultsHydratedRef.current = null
    hydratedAppIdRef.current = null
  }, [selectedAppId])

  useEffect(() => {
    if (!selectedApp) return
    const key = isSelectedCompose
      ? `${selectedApp.id}:compose:${(composeServicesQuery.data ?? []).map((s) => s.name).join(',')}`
      : `${selectedApp.id}:single`
    if (domainDefaultsHydratedRef.current === key) return
    if (isSelectedCompose) {
      const svcs = composeServicesQuery.data ?? []
      if (svcs.length > 0) {
        const primary = svcs.find((s) => s.is_primary) ?? svcs[0]
        setNewDomainService(primary.name)
        setNewDomainContainerPort(String(primary.ports?.[0] ?? selectedApp.port))
        domainDefaultsHydratedRef.current = key
      }
    } else {
      setNewDomainContainerPort(String(selectedApp.port))
      domainDefaultsHydratedRef.current = key
    }
  }, [composeServicesQuery.data, isSelectedCompose, selectedApp])

  useEffect(() => {
    if (autoOpenTerminal && activeTab === 'terminal') {
      setAutoOpenTermSession(true)
      onConsumeAutoOpenTerminal?.()
    } else if (activeTab !== 'terminal') {
      setAutoOpenTermSession(false)
    }
  }, [activeTab, autoOpenTerminal, onConsumeAutoOpenTerminal])

  useEffect(() => {
    if (!selectedApp) return
    const hideLocalAndPreviews =
      selectedApp.source_kind === 'image' || Boolean(selectedApp.parent_app_id)
    if (hideLocalAndPreviews && (activeTab === 'local-git' || activeTab === 'previews')) {
      onSelectTab(selectedApp.build_type === 'compose' ? 'services' : 'deployments')
    } else if (selectedApp.build_type !== 'compose' && activeTab === 'services') {
      onSelectTab('deployments')
    } else if (selectedApp.build_type === 'spa' && activeTab === 'terminal') {
      onSelectTab('deployments')
    }
  }, [selectedApp, activeTab, onSelectTab])

  function hydrateSettingsForm(app: App) {
    setEditName(app.name)
    setEditImage(app.image ?? '')
    setEditGitUrl(app.git_url ?? '')
    setEditGitBranch(app.git_branch ?? '')
    setEditBuildType(app.build_type ?? (app.service_kind === 'static' ? 'spa' : 'auto'))
    setEditDockerfile(app.dockerfile_path ?? '')
    setEditComposePath(app.compose_path ?? 'docker-compose.yml')
    setEditComposeService(app.compose_service ?? '')
    setEditStaticOutput(app.static_site?.output ?? 'dist')
    setEditSpaFallback(app.static_site?.spa ?? true)
    setEditBuildCmd(app.build_cmd ?? '')
    setEditStartCmd(app.start_cmd ?? '')
    setEditReleaseCmd(app.release_cmd ?? '')
    setEditSleepSecs(normalizeSleepValue(app.sleep_after_secs))
    setEditPort(app.port)
    setEditMemoryMb(app.memory_mb ? String(app.memory_mb) : '')
    setEditCpuCores(
      app.cpu_millis && app.cpu_millis > 0 ? String(app.cpu_millis / 1000) : '',
    )
    setEditVolumes(app.volumes ?? [])
    setNewVolumePath('')
    setEditHealthPath(app.health_path ?? '')
    setGitUrlInputMode('auto')
    setSettingsDirty(false)
    hydratedAppIdRef.current = app.id
  }

  useEffect(() => {
    if (!selectedApp) return
    // Only re-hydrate when switching apps or when the form has no unsaved local edits.
    if (hydratedAppIdRef.current !== selectedApp.id || !settingsDirty) {
      hydrateSettingsForm(selectedApp)
    }
  }, [selectedApp, settingsDirty])

  async function performAction(
    appId: string,
    appName: string,
    action: 'deploy' | 'start' | 'restart' | 'stop',
  ) {
    setBusyActionId(`${appId}:${action}`)
    try {
      const result = await desktopApi.appAction(serverId, appId, action)
      if (action === 'deploy' && result && 'id' in result && appId === selectedAppId) {
        const depId = result.id
        toast.success(`Triggered deploy on ${appName}`, {
          action: {
            label: 'Build Logs',
            onClick: () => {
              onSelectTab('deployments')
              setInspectDeployId(depId)
            },
          },
        })
      } else {
        toast.success(`Triggered ${action} on ${appName}`)
      }
      void qc.invalidateQueries({ queryKey: ['desktop', serverId, 'app', appId] })
      onRefreshServer()
    } finally {
      setBusyActionId(null)
    }
  }

  async function runAction(...args: Parameters<typeof performAction>) {
    try {
      await performAction(...args)
    } catch (e) {
      toast.error(String(e))
    }
  }

  async function handleCreateProject(e: FormEvent) {
    e.preventDefault()
    if (!newProjectName.trim()) return
    setCreatingProject(true)
    try {
      const p = await desktopApi.createProject(serverId, newProjectName.trim(), newProjectDesc.trim())
      toast.success(`Created project "${p.name}"`)
      setNewProjectName('')
      setNewProjectDesc('')
      setNewProjectOpen(false)
      onRefreshServer()
    } catch (err) {
      toast.error(String(err))
    } finally {
      setCreatingProject(false)
    }
  }

  const selectedProject = useMemo(
    () => (projectFilter === 'all' ? null : projects.find((p) => p.id === projectFilter) ?? null),
    [projectFilter, projects],
  )

  const primaryApps = useMemo(() => apps.filter((a) => !a.parent_app_id), [apps])
  const runningPrimaryCount = useMemo(
    () => primaryApps.filter((a) => a.status === 'running').length,
    [primaryApps],
  )
  const query = appSearch.trim().toLowerCase()
  const filteredApps = useMemo(() => {
    const list = primaryApps.filter((a) => {
      if (projectFilter !== 'all' && a.project_id !== projectFilter) return false
      if (!query) return true
      return (
        a.name.toLowerCase().includes(query) ||
        a.project_name.toLowerCase().includes(query) ||
        a.source_kind.toLowerCase().includes(query) ||
        a.domains.some((d) => d.toLowerCase().includes(query))
      )
    })
    return [...list].sort(
      (a, b) =>
        (WORKLOAD_STATUS_ORDER[a.status] ?? 5) - (WORKLOAD_STATUS_ORDER[b.status] ?? 5) ||
        a.name.localeCompare(b.name),
    )
  }, [primaryApps, projectFilter, query])

  if (selectedAppId) {
    const app = selectedApp

    async function handleAddDomain(e: FormEvent) {
      e.preventDefault()
      if (!selectedAppId || !newDomainHost.trim()) return
      setNewDomainError(null)
      const isSpaTarget = selectedApp?.build_type === 'spa' || selectedApp?.service_kind === 'static'
      const cleanPath = newDomainPath.trim() || '/'
      const parsedContainerPort =
        !isSpaTarget && newDomainContainerPort.trim()
          ? Number(newDomainContainerPort.trim())
          : null
      const parsedListenerPort = newDomainListenerPort.trim()
        ? Number(newDomainListenerPort.trim())
        : null
      try {
        const created = await desktopApi.addDomain(serverId, selectedAppId, {
          host: newDomainHost.trim(),
          tls_mode: newDomainTls,
          access: newDomainAccess,
          port: parsedListenerPort && Number.isFinite(parsedListenerPort) ? parsedListenerPort : null,
          path: cleanPath,
          strip_path: newDomainStripPath,
          internal_path: newDomainInternalPath.trim() || null,
          container_port:
            parsedContainerPort && Number.isFinite(parsedContainerPort)
              ? parsedContainerPort
              : null,
          service_name: isSelectedCompose ? newDomainService.trim() || null : null,
        })
        setNewDomainHost('')
        setNewDomainPath('/')
        setNewDomainStripPath(false)
        setNewDomainInternalPath('')
        setNewDomainListenerPort('')
        setNewDomainError(null)
        setLastDomainWarning(created.proxy_warning ?? null)
        toast.success('Domain added')
        void qc.invalidateQueries({ queryKey: ['desktop', serverId, 'app', selectedAppId] })
        onRefreshServer()
      } catch (err) {
        const msg = err instanceof Error ? err.message : String(err)
        setNewDomainError(msg)
        toast.error(msg)
      }
    }

    async function performComposeServiceAction(
      serviceName: string,
      action: 'start' | 'stop' | 'restart',
    ) {
      if (!selectedAppId) return
      setBusyServiceKey(`${serviceName}:${action}`)
      try {
        await desktopApi.composeServiceAction(serverId, selectedAppId, serviceName, action)
        toast.success(
          `${action === 'start' ? 'Started' : action === 'stop' ? 'Stopped' : 'Restarted'} service "${serviceName}"`,
        )
        void composeServicesQuery.refetch()
        void detailQuery.refetch()
        onRefreshServer()
      } finally {
        setBusyServiceKey(null)
      }
    }

    async function handleComposeServiceAction(
      ...args: Parameters<typeof performComposeServiceAction>
    ) {
      try {
        await performComposeServiceAction(...args)
      } catch (err) {
        toast.error(String(err))
      }
    }

    async function handleSaveSettings(e: FormEvent) {
      e.preventDefault()
      if (!selectedAppId || !app) return
      setSavingSettings(true)
      try {
        const cpuNum = editCpuCores.trim() ? Number(editCpuCores) : 0
        const cpuMillis =
          editCpuCores.trim() === ''
            ? 0
            : Number.isFinite(cpuNum) && cpuNum > 0
              ? Math.round(cpuNum * 1000)
              : undefined

        const memTrimmed = editMemoryMb.trim()
        const memNum = memTrimmed ? Number(memTrimmed) : 0
        const memoryMb =
          memTrimmed === ''
            ? 0
            : Number.isFinite(memNum) && memNum > 0
              ? Math.round(memNum)
              : undefined

        const sleepSecs = Number(editSleepSecs)
        const isSpa = app.source_kind !== 'image' && editBuildType === 'spa'
        const isCompose = app.source_kind !== 'image' && editBuildType === 'compose'
        await desktopApi.updateApp(serverId, selectedAppId, {
          name: editName.trim() || undefined,
          build_type: app.source_kind !== 'image' ? editBuildType : undefined,
          service_kind: app.source_kind !== 'image' ? (isSpa ? 'static' : 'server') : undefined,
          image: app.source_kind === 'image' ? editImage.trim() || undefined : undefined,
          git_url: app.source_kind === 'git' ? editGitUrl.trim() || undefined : undefined,
          git_branch: app.source_kind === 'git' ? editGitBranch.trim() : undefined,
          dockerfile_path:
            app.source_kind !== 'image' && (editBuildType === 'dockerfile' || editBuildType === 'auto')
              ? editDockerfile.trim() || 'Dockerfile'
              : undefined,
          compose_path: isCompose ? editComposePath.trim() || 'docker-compose.yml' : undefined,
          compose_service: isCompose ? editComposeService.trim() : undefined,
          static_site: isSpa
            ? {
                output: editStaticOutput.trim() || 'dist',
                spa: editSpaFallback,
                headers: app.static_site?.headers,
                redirects: app.static_site?.redirects,
              }
            : undefined,
          build_cmd: app.source_kind !== 'image' && !isCompose ? editBuildCmd.trim() : undefined,
          start_cmd: !isSpa && !isCompose ? editStartCmd.trim() : undefined,
          release_cmd: !isSpa && !isCompose ? editReleaseCmd.trim() : undefined,
          sleep_after_secs:
            isSpa || isCompose
              ? undefined
              : Number.isFinite(sleepSecs) && sleepSecs > 0
                ? sleepSecs
                : 0,
          port: isSpa ? 80 : Number(editPort) || app.port,
          memory_mb: isSpa || isCompose ? undefined : memoryMb,
          cpu_millis: isSpa || isCompose ? undefined : cpuMillis,
          health_path: isSpa ? '' : editHealthPath.trim(),
          volumes: isSpa || isCompose ? undefined : editVolumes,
        })
        setSettingsDirty(false)
        toast.success('Saved app settings (takes effect on next deploy)')
        void qc.invalidateQueries({ queryKey: ['desktop', serverId, 'app', selectedAppId] })
        onRefreshServer()
      } catch (err) {
        toast.error(String(err))
      } finally {
        setSavingSettings(false)
      }
    }

    async function handleToggleAutoDeploy(next: boolean) {
      if (!selectedAppId || autoDeployPending) return
      setAutoDeployPending(true)
      setAutoDeployOptimistic(next)
      try {
        await desktopApi.updateApp(serverId, selectedAppId, { auto_deploy: next })
        toast.success(next ? 'Deploy on push enabled' : 'Deploy on push disabled')
        await qc.invalidateQueries({ queryKey: ['desktop', serverId, 'app', selectedAppId] })
        onRefreshServer()
      } catch (err) {
        toast.error(String(err))
      } finally {
        setAutoDeployPending(false)
        setAutoDeployOptimistic(null)
      }
    }

    async function handleRevealWebhook() {
      if (!selectedAppId) return
      if (webhook) {
        setWebhook(null)
        return
      }
      setWebhookLoading(true)
      try {
        const res = await desktopApi.getAppWebhook(serverId, selectedAppId)
        setWebhook(res)
      } catch (err) {
        toast.error(String(err))
      } finally {
        setWebhookLoading(false)
      }
    }

    async function handleRotateWebhook() {
      if (!selectedAppId) return
      setWebhookLoading(true)
      try {
        const res = await desktopApi.rotateAppWebhook(serverId, selectedAppId)
        setWebhook(res)
        toast.success('Rotated deploy webhook secret')
      } finally {
        setWebhookLoading(false)
      }
    }

    async function handleDeleteApp() {
      if (!selectedAppId || !app) return
      setSavingSettings(true)
      try {
        await desktopApi.deleteApp(serverId, selectedAppId)
        toast.success(`Deleted ${app.name}`)
        onSelectApp(null)
        onRefreshServer()
      } finally {
        setSavingSettings(false)
      }
    }

    const isPreviewApp = Boolean(app?.parent_app_id)
    const parentApp = isPreviewApp
      ? apps.find((a) => a.id === app?.parent_app_id) ?? null
      : null
    const supportsLocalAndPreviews = app?.source_kind !== 'image' && !isPreviewApp && !isCatalogStack(app)
    const isComposeApp = app?.build_type === 'compose'
    const isSpaApp = app?.build_type === 'spa' || app?.service_kind === 'static'
    const composeServices = composeServicesQuery.data ?? []
    const runningComposeCount = composeServices.filter((s) => s.status === 'running').length

    // Consolidate sub-views (Local + Previews under Deploys, Metrics under Logs) so the
    // top-level tab strip stays <= 6-7 items and never clips at Hoplet Desktop's 960x640 minimum width.
    const tabs: {
      id: AppDetailTab
      label: string
      icon: ComponentType<{ size?: number; strokeWidth?: number; className?: string }>
      matches?: AppDetailTab[]
    }[] = [
      ...(isComposeApp
        ? [
            {
              id: 'services' as const,
              label: composeServices.length ? `Services (${composeServices.length})` : 'Services',
              icon: Layers,
            },
          ]
        : []),
      {
        id: 'deployments',
        label: 'Deploys',
        icon: Box,
        matches: ['deployments', 'local-git', 'previews'],
      },
      {
        id: 'logs',
        label: 'Logs',
        icon: ScrollText,
        matches: ['logs', 'metrics'],
      },
      { id: 'env', label: detail?.env.length ? `Env (${detail.env.length})` : 'Env', icon: KeyRound },
      {
        id: 'domains',
        label: detail?.domains.length ? `Domains (${detail.domains.length})` : 'Domains',
        icon: Globe,
      },
      ...(!isSpaApp ? [{ id: 'terminal' as const, label: 'Shell', icon: Terminal }] : []),
      { id: 'settings', label: 'Settings', icon: Settings },
    ]
    const activeTabIndex = Math.max(
      0,
      tabs.findIndex((t) => t.id === activeTab || t.matches?.includes(activeTab)),
    )

    const primaryDomainObj = detail?.domains[0] ?? null
    const primaryDomainHost = primaryDomainObj?.host ?? app?.domains[0] ?? null
    const primaryPathSuffix =
      primaryDomainObj?.path && primaryDomainObj.path !== '/' ? primaryDomainObj.path : ''
    const primaryDomainLabel = primaryDomainObj
      ? `${primaryDomainObj.host}${primaryDomainObj.port ? `:${primaryDomainObj.port}` : ''}${primaryPathSuffix}`
      : app?.primary_url
        ? app.primary_url.replace(/^https?:\/\//i, '')
        : primaryDomainHost
    const primaryDomainUrl = primaryDomainObj
      ? domainToUrl(
          primaryDomainObj.host,
          primaryDomainObj.tls_mode,
          primaryDomainObj.port,
          primaryDomainObj.path,
        )
      : app?.primary_url ?? (primaryDomainHost ? domainToUrl(primaryDomainHost) : null)
    const isDeploying = Boolean(
      app && (app.status === 'deploying' || app.status === 'building'),
    )
    const isRunning = Boolean(app && !app.sleeping && app.status === 'running')
    const hasPriorRelease = Boolean(
      app?.current_deployment_id ||
        (detail?.deployments ?? []).some(
          (d) => d.status === 'running' || d.status === 'superseded' || d.image_ref,
        ),
    )

    return (
      <div className="mx-auto flex h-full min-h-0 w-full max-w-6xl flex-col gap-6 px-4 py-6 md:px-8 md:py-8">
        <header className="flex flex-wrap items-center justify-between gap-4">
          <div className="flex min-w-0 items-center gap-3">
            <Button
              type="button"
              variant="tertiary"
              size="icon"
              onClick={() => {
                if (isPreviewApp && app?.parent_app_id) {
                  onSelectApp(app.parent_app_id)
                  onSelectTab('previews')
                } else {
                  onSelectApp(null)
                }
              }}
              aria-label={
                isPreviewApp && parentApp
                  ? `Back to ${parentApp.name}`
                  : 'Back to applications'
              }
            >
              <ArrowLeft />
            </Button>
            <div className="min-w-0">
              <div className="flex flex-wrap items-center gap-2.5">
                <h1 className="truncate text-title font-semibold tracking-tight text-foreground">
                  {app?.name ?? 'Loading…'}
                </h1>
                {app && (
                  <Status tone={statusTone(app.sleeping ? 'stopped' : app.status)} variant="dot" size="compact">
                    {app.sleeping ? 'sleeping' : app.status}
                  </Status>
                )}
                {isPreviewApp && (
                  <Badge variant="solid" color="blue" size="compact" icon={GitBranch}>
                    Preview{parentApp ? ` of ${parentApp.name}` : ''}
                  </Badge>
                )}
              </div>
              {app && (
                <div className="mt-0.5 flex flex-wrap items-center gap-x-2 gap-y-0.5 font-mono text-caption text-muted-foreground">
                  <span className="truncate">
                    {app.project_name ? `${app.project_name} · ` : ''}
                    {app.framework ? `${app.framework} · ` : ''}
                    {isComposeApp ? (
                      <>
                        compose · {app.compose_path || 'docker-compose.yml'}
                        {composeServices.length > 0
                          ? ` · ${runningComposeCount}/${composeServices.length} running`
                          : ''}
                        {app.git_url ? ` · ${app.git_url}` : ''}
                      </>
                    ) : (
                      <>
                        {app.source_kind !== 'image' && buildTypeLabel(app.build_type)
                          ? `${buildTypeLabel(app.build_type)} · `
                          : ''}
                        {isCatalogStack(app) ? 'Catalog' : app.source_kind === 'local' ? 'local (hoplet up)' : app.source_kind}
                        {!isSpaApp ? ` · port ${app.port}` : ''}
                        {!isSpaApp && app.host_port ? ` → :${app.host_port}` : ''}
                        {app.image ? ` · ${app.image}` : ''}
                        {app.git_url ? ` · ${app.git_url}` : ''}
                      </>
                    )}
                  </span>
                  {primaryDomainUrl && primaryDomainLabel && (
                    <button
                      type="button"
                      onClick={() => void desktopApi.openExternalUrl(primaryDomainUrl)}
                      className="inline-flex items-center gap-1 font-mono text-primary hover:underline"
                      title={`Open ${primaryDomainUrl}`}
                    >
                      {primaryDomainLabel}
                      <ExternalLink className="size-3" />
                    </button>
                  )}
                </div>
              )}
            </div>
          </div>

          {canDeploy && (
          <div className="flex flex-wrap items-center gap-2">
            {app?.sleeping && (
              <Button
                type="button"
                variant="secondary"
                leadingIcon={Play}
                loading={busyActionId === `${app.id}:wake`}
                disabled={busyActionId !== null}
                onClick={async () => {
                  setBusyActionId(`${app.id}:wake`)
                  try {
                    await desktopApi.wakeApp(serverId, app.id)
                    toast.success(`Woke ${app.name}`)
                    await detailQuery.refetch()
                    onRefreshServer()
                  } catch (e) {
                    toast.error(String(e))
                  } finally {
                    setBusyActionId(null)
                  }
                }}
              >
                Wake
              </Button>
            )}
            {activeTab === 'local-git' ? null : activeLocalBuild ? (
              <Button
                type="button"
                variant="secondary"
                loading
                onClick={() => onSelectTab('local-git')}
              >
                {stageLabel(activeLocalBuild.stage, activeLocalBuild.mode)}
              </Button>
            ) : app?.source_kind === 'local' && !isCatalogStack(app) ? (
              !isPreviewApp && (
                <Button
                  type="button"
                  variant="primary"
                  leadingIcon={Rocket}
                  onClick={() => onSelectTab('local-git')}
                >
                  Local Deploy
                </Button>
              )
            ) : (
              <Button
                type="button"
                variant="primary"
                leadingIcon={Play}
                loading={busyActionId === `${app?.id}:deploy`}
                disabled={busyActionId !== null || isDeploying}
                onClick={() => app && void runAction(app.id, app.name, 'deploy')}
              >
                {isDeploying ? 'Deploying…' : 'Deploy'}
              </Button>
            )}
            {isRunning && !isSpaApp && (
              <Button
                type="button"
                variant="tertiary"
                leadingIcon={RotateCcw}
                loading={busyActionId === `${app?.id}:restart`}
                disabled={busyActionId !== null || isDeploying}
                onClick={() => app && void runAction(app.id, app.name, 'restart')}
              >
                Restart
              </Button>
            )}
            {isRunning ? (
              <Button
                type="button"
                variant="destructive"
                leadingIcon={Square}
                disabled={busyActionId !== null || isDeploying}
                onClick={() =>
                  app &&
                  setConfirmState({
                    title: isComposeApp ? 'Stop Compose Stack' : 'Stop Application',
                    description: isComposeApp
                      ? 'Stops all services in this Docker Compose stack immediately. Routed domains will fail until you start or deploy the stack again.'
                      : isSpaApp
                        ? 'Takes this static site off the proxy immediately. Routed domains will stop answering until you start or deploy it again.'
                        : 'Stops the running container immediately. Traffic routed to this application will fail until you start or deploy it again.',
                    target: app.name,
                    confirmLabel: isComposeApp ? 'Stop Stack' : 'Stop App',
                    tone: 'warning',
                    action: () => performAction(app.id, app.name, 'stop'),
                  })
                }
              >
                Stop
              </Button>
            ) : (
              !app?.sleeping &&
              !isDeploying &&
              (app?.status === 'stopped' || app?.status === 'failed') &&
              hasPriorRelease && (
                <Button
                  type="button"
                  variant="secondary"
                  leadingIcon={Play}
                  loading={busyActionId === `${app?.id}:start`}
                  disabled={busyActionId !== null}
                  onClick={() => app && void runAction(app.id, app.name, 'start')}
                >
                  Start
                </Button>
              )
            )}
          </div>
          )}
        </header>

        {/* High-signal app alerts (crash reason or pending secret restart) */}
        {app?.last_crash?.reason && (
          <Banner role="alert" status="error" contrast="high" size="compact" icon={AlertTriangle}>
            <BannerTitle>
              Container crashed ({app.last_crash.restarts}{' '}
              {app.last_crash.restarts === 1 ? 'restart' : 'restarts'} ·{' '}
              {relativeTime(app.last_crash.at)})
            </BannerTitle>
            <BannerDescription className="font-mono text-caption">
              {app.last_crash.reason}
            </BannerDescription>
            <BannerActions>
              <BannerAction onClick={() => onSelectTab('logs')}>Inspect Logs</BannerAction>
            </BannerActions>
          </Banner>
        )}

        {app?.secrets_restart_needed && (
          <Banner status="warning" contrast="high" size="compact">
            <BannerTitle>
              {isSpaApp || app.status !== 'running'
                ? 'Redeploy needed to apply updated environment'
                : 'Restart needed to apply updated environment'}
            </BannerTitle>
            <BannerDescription>
              {app.source_kind === 'local' && !isCatalogStack(app) && (isSpaApp || app.status !== 'running')
                ? 'Environment variables or vault secrets changed since the last deploy. Push a new build with hoplet up to apply.'
                : 'Environment variables or vault secrets changed since the last deploy.'}
            </BannerDescription>
            {canDeploy &&
              !(app.source_kind === 'local' && !isCatalogStack(app) && (isSpaApp || app.status !== 'running')) && (
                <BannerActions>
                  {app.status === 'running' && !isSpaApp ? (
                    <BannerAction
                      disabled={busyActionId !== null}
                      onClick={() => void runAction(app.id, app.name, 'restart')}
                    >
                      Restart Now
                    </BannerAction>
                  ) : (
                    <BannerAction
                      disabled={busyActionId !== null}
                      onClick={() => void runAction(app.id, app.name, 'deploy')}
                    >
                      Redeploy
                    </BannerAction>
                  )}
                </BannerActions>
              )}
          </Banner>
        )}

        {/* Fluid App Sub-Navigation Tabs */}
        <div className="scroll-fade-x overflow-x-auto border-b border-border/80 pb-2.5 scrollbar-hide">
          <Tabs
            variant="underline"
            size="compact"
            aria-label="Application sections"
            selectedIndex={activeTabIndex}
            onSelect={(idx) => {
              const target = tabs[idx]
              if (target) onSelectTab(target.id)
            }}
          >
            {tabs.map((t, idx) => (
              <TabsItem key={t.id} index={idx} label={t.label} />
            ))}
          </Tabs>
        </div>

        <div className="flex min-h-0 flex-1 flex-col overflow-y-auto">
          {(activeTab === 'deployments' ||
            activeTab === 'local-git' ||
            activeTab === 'previews') &&
            supportsLocalAndPreviews && (
              <div className="mb-4">
                <SegmentedControl<'deployments' | 'local-git' | 'previews'>
                  aria-label="Deployment views"
                  value={activeTab}
                  onChange={(next) => onSelectTab(next)}
                  options={[
                    { value: 'deployments', label: 'History', icon: Box },
                    { value: 'local-git', label: 'Local', icon: FolderGit2 },
                    { value: 'previews', label: 'Previews', icon: GitBranch },
                  ]}
                />
              </div>
            )}

          {(activeTab === 'logs' || activeTab === 'metrics') && !isSpaApp && (
            <div className="mb-4">
              <SegmentedControl<'logs' | 'metrics'>
                aria-label="Observability views"
                value={activeTab}
                onChange={(next) => onSelectTab(next)}
                options={[
                  { value: 'logs', label: 'Live Logs', icon: ScrollText },
                  { value: 'metrics', label: 'Metrics', icon: Activity },
                ]}
              />
            </div>
          )}

          {activeTab === 'services' && isComposeApp && app && (
            <div className="flex min-h-0 flex-1 flex-col gap-5">
              <div className="flex flex-wrap items-center justify-between gap-3">
                <div className="flex flex-wrap items-center gap-2.5 text-body text-muted-foreground">
                  <span className="font-mono text-foreground">
                    {app.compose_path || 'docker-compose.yml'}
                  </span>
                  <span>·</span>
                  <span>
                    {composeServices.length > 0
                      ? `${runningComposeCount} of ${composeServices.length} services running`
                      : 'No services discovered yet'}
                  </span>
                </div>
                <div className="flex items-center gap-2">
                  <Button
                    type="button"
                    variant={showComposeFile ? 'secondary' : 'tertiary'}
                    size="compact"
                    leadingIcon={FileCode2}
                    onClick={() => setShowComposeFile((v) => !v)}
                  >
                    {showComposeFile ? 'Hide Compose File' : 'View Compose File'}
                  </Button>
                  <Button
                    type="button"
                    variant="tertiary"
                    size="compact"
                    leadingIcon={RefreshCw}
                    loading={composeServicesQuery.isFetching}
                    onClick={() => void composeServicesQuery.refetch()}
                  >
                    Refresh
                  </Button>
                </div>
              </div>

              {showComposeFile && (
                <Panel
                  title={
                    <span className="flex items-center gap-2 font-mono text-body">
                      <FileCode2 className="size-4 text-primary" />
                      {composeFileQuery.data?.path ?? (app.compose_path || 'docker-compose.yml')}
                    </span>
                  }
                  actions={
                    composeFileQuery.data ? (
                      <Button
                        type="button"
                        variant="ghost"
                        size="compact"
                        leadingIcon={Copy}
                        onClick={() => {
                          copyWithToast(composeFileQuery.data!.content, 'Copied compose file')
                        }}
                      >
                        Copy
                      </Button>
                    ) : undefined
                  }
                >
                  {composeFileQuery.isPending ? (
                    <div className="py-4 text-body text-muted-foreground">
                      Loading compose file…
                    </div>
                  ) : composeFileQuery.isError ? (
                    <div className="py-2 text-body text-muted-foreground">
                      Compose file is available after the first deployment.
                    </div>
                  ) : (
                    <pre className="max-h-80 overflow-auto rounded-lg border border-border/80 bg-terminal p-3.5 font-mono text-caption leading-relaxed text-terminal-foreground">
                      {composeFileQuery.data?.content}
                    </pre>
                  )}
                </Panel>
              )}

              <Panel flush>
                {composeServicesQuery.isPending ? (
                  <SkeletonRows rows={3} />
                ) : composeServices.length === 0 ? (
                  <div className="p-6">
                    <EmptyState icon={Layers} title="No compose services yet">
                      Deploy this Docker Compose stack to inspect and control each service
                      individually, route domains to specific services, and stream per-service logs.
                    </EmptyState>
                  </div>
                ) : (
                  <div className="divide-y divide-border/80">
                    {composeServices.map((svc: ComposeServiceStatus) => {
                      const isSvcRunning = svc.status === 'running'
                      const svcPorts = svc.ports ?? []
                      const svcDomains = (detail?.domains ?? []).filter(
                        (d) => (d.service_name || (svc.is_primary ? svc.name : null)) === svc.name,
                      )
                      return (
                        <div
                          key={svc.name}
                          className="flex flex-wrap items-start justify-between gap-4 px-5 py-4"
                        >
                          <div className="min-w-0 flex-1 space-y-1.5">
                            <div className="flex flex-wrap items-center gap-2">
                              <span className="font-mono text-subtitle font-medium text-foreground">
                                {svc.name}
                              </span>
                              {svc.is_primary && (
                                <Badge variant="solid" color="blue" size="compact">
                                  Default ingress
                                </Badge>
                              )}
                              <Status
                                tone={statusTone(
                                  svc.status === 'running'
                                    ? 'running'
                                    : svc.status === 'restarting'
                                      ? 'deploying'
                                      : svc.status === 'exited' || svc.status === 'dead'
                                        ? 'failed'
                                        : 'stopped',
                                )}
                                size="compact"
                                variant="dot"
                              >
                                {svc.status.replace('_', ' ')}
                              </Status>
                              {(svc.restart_count ?? 0) > 0 && (
                                <Badge variant="solid" color="amber" size="compact">
                                  {svc.restart_count} restart{svc.restart_count === 1 ? '' : 's'}
                                </Badge>
                              )}
                            </div>

                            <div className="flex flex-wrap items-center gap-x-2.5 gap-y-1 font-mono text-caption text-muted-foreground tabular-nums">
                              {svc.image && <span className="truncate">{svc.image}</span>}
                              {svcPorts.length > 0 && (
                                <span>{svcPorts.map((p) => `:${p}`).join(', ')}</span>
                              )}
                              {isSvcRunning && svc.cpu_percent != null && (
                                <span>CPU {svc.cpu_percent.toFixed(1)}%</span>
                              )}
                              {isSvcRunning && svc.memory_bytes != null && (
                                <span>
                                  RAM {formatBytes(svc.memory_bytes)}
                                  {svc.memory_limit ? ` / ${formatBytes(svc.memory_limit)}` : ''}
                                </span>
                              )}
                            </div>

                            {svcDomains.length > 0 && (
                              <div className="flex flex-wrap items-center gap-1.5 pt-0.5">
                                {svcDomains.map((d) => {
                                  const pfx = d.path && d.path !== '/' ? d.path : ''
                                  return (
                                    <span
                                      key={d.id}
                                      className="inline-flex items-center gap-1 font-mono text-caption text-primary"
                                    >
                                      <Globe className="size-3" strokeWidth={1.75} />
                                      {d.host}
                                      {pfx}
                                    </span>
                                  )
                                })}
                              </div>
                            )}
                          </div>

                          <div className="flex flex-wrap items-center gap-1.5">
                            {canDeploy && (isSvcRunning ? (
                              <>
                                <Button
                                  type="button"
                                  variant="tertiary"
                                  size="compact"
                                  leadingIcon={RotateCcw}
                                  loading={busyServiceKey === `${svc.name}:restart`}
                                  disabled={busyServiceKey !== null}
                                  onClick={() => void handleComposeServiceAction(svc.name, 'restart')}
                                >
                                  Restart
                                </Button>
                                <Button
                                  type="button"
                                  variant="ghost"
                                  size="compact"
                                  leadingIcon={Square}
                                  loading={busyServiceKey === `${svc.name}:stop`}
                                  disabled={busyServiceKey !== null}
                                  onClick={() =>
                                    setConfirmState({
                                      title: 'Stop Service',
                                      description:
                                        'Stops this service immediately. Traffic and services that depend on it will fail until you start it again.',
                                      target: svc.name,
                                      confirmLabel: 'Stop Service',
                                      tone: 'warning',
                                      action: () => performComposeServiceAction(svc.name, 'stop'),
                                    })
                                  }
                                  className="text-muted-foreground hover:text-fail"
                                >
                                  Stop
                                </Button>
                              </>
                            ) : (
                              <Button
                                type="button"
                                variant="secondary"
                                size="compact"
                                leadingIcon={Play}
                                loading={busyServiceKey === `${svc.name}:start`}
                                disabled={busyServiceKey !== null}
                                onClick={() => void handleComposeServiceAction(svc.name, 'start')}
                              >
                                Start
                              </Button>
                            ))}
                            <Button
                              type="button"
                              variant="ghost"
                              size="compact"
                              leadingIcon={ScrollText}
                              onClick={() => {
                                setComposeLogService(svc.name)
                                onSelectTab('logs')
                              }}
                            >
                              Logs
                            </Button>
                            <Button
                              type="button"
                              variant="ghost"
                              size="compact"
                              leadingIcon={Terminal}
                              disabled={!isSvcRunning}
                              onClick={() => {
                                setComposeTermService(svc.name)
                                setAutoOpenTermSession(true)
                                onSelectTab('terminal')
                              }}
                            >
                              Shell
                            </Button>
                            <Button
                              type="button"
                              variant="ghost"
                              size="compact"
                              leadingIcon={Globe}
                              onClick={() => {
                                setNewDomainService(svc.name)
                                setNewDomainContainerPort(String(svcPorts[0] ?? app.port))
                                onSelectTab('domains')
                              }}
                            >
                              Route
                            </Button>
                          </div>
                        </div>
                      )
                    })}
                  </div>
                )}
              </Panel>
            </div>
          )}

          {activeTab === 'deployments' && (
            <div className="flex min-h-0 flex-1 flex-col gap-5">
              {latestLocalBuild && (
                <LocalBuildLogPanel
                  job={latestLocalBuild}
                  compact
                  onOpenDeployment={(depId) => setInspectDeployId(depId)}
                  onOpenPreview={() => onSelectTab('previews')}
                />
              )}
              {inspectDeployId && (
                <div className="flex h-80 flex-col gap-2">
                  <div className="flex items-center justify-between text-body">
                    <span className="font-mono text-muted-foreground">
                      Build & Deploy Logs · {inspectDeployId.slice(-8)}
                    </span>
                    <Button
                      type="button"
                      variant="ghost"
                      size="compact"
                      leadingIcon={X}
                      onClick={() => setInspectDeployId(null)}
                    >
                      Close Logs
                    </Button>
                  </div>
                  <LogStreamView
                    mode="deploy"
                    serverId={serverId}
                    deploymentId={inspectDeployId}
                    title={`Deploy ${inspectDeployId.slice(-8)}`}
                  />
                </div>
              )}

              <Panel flush>
                <div className="divide-y divide-border/80">
                  {(detail?.deployments ?? []).length === 0 ? (
                    <div className="p-6">
                      <EmptyState icon={Box} title="No deployments yet">
                        {app?.source_kind === 'local' && !isCatalogStack(app)
                          ? 'Upload or build locally from the Local Deploy tab.'
                          : 'Click Deploy above or push local changes from the Local Deploy tab.'}
                      </EmptyState>
                    </div>
                  ) : (
                    (detail?.deployments ?? []).map((dep) => {
                      const inProgress =
                        dep.status === 'queued' ||
                        dep.status === 'building' ||
                        dep.status === 'deploying'
                      const triggerLabel = formatDeploymentTrigger(dep.trigger)
                      const headline = dep.commit_msg?.trim() || `${triggerLabel} deployment`
                      return (
                        <div
                          key={dep.id}
                          className="flex flex-wrap items-center justify-between gap-3 px-5 py-3.5 text-body"
                        >
                          <div className="min-w-0 flex-1">
                            <div className="flex flex-wrap items-center gap-2">
                              <span className="min-w-0 truncate font-medium text-foreground">
                                {headline}
                              </span>
                              <DeploymentChip
                                status={dep.status}
                                startedAt={dep.started_at}
                                finishedAt={dep.finished_at}
                              />
                              <Badge variant="solid" color="gray" size="compact">
                                {triggerLabel}
                              </Badge>
                            </div>
                            <div className="mt-1 flex flex-wrap items-center gap-x-2.5 gap-y-0.5 font-mono text-micro text-muted-foreground tabular-nums">
                              <span>{dep.id.slice(-8)}</span>
                              {dep.commit_sha && <span>{dep.commit_sha.slice(0, 8)}</span>}
                            </div>
                            {dep.error && (
                              <div className="mt-1.5 text-caption text-fail">{dep.error}</div>
                            )}
                          </div>
                          <div className="flex flex-wrap items-center gap-2">
                            <span className="text-caption text-muted-foreground tabular-nums">
                              {relativeTime(dep.created_at)}
                            </span>
                            <Button
                              type="button"
                              variant={inProgress ? 'secondary' : 'tertiary'}
                              size="compact"
                              leadingIcon={ScrollText}
                              active={inspectDeployId === dep.id}
                              onClick={() =>
                                setInspectDeployId((cur) => (cur === dep.id ? null : dep.id))
                              }
                            >
                              {inProgress ? 'Watch Logs' : 'Build Logs'}
                            </Button>
                            {inProgress && canDeploy && (
                              <Button
                                type="button"
                                variant="destructive"
                                size="compact"
                                onClick={() =>
                                  setConfirmState({
                                    title: 'Cancel Deployment',
                                    description:
                                      'Aborts this in-progress build and deployment. The previous release will remain active.',
                                    target: `Deployment ${dep.id.slice(-8)}`,
                                    confirmLabel: 'Cancel Deployment',
                                    tone: 'danger',
                                    action: async () => {
                                      await desktopApi.cancelDeployment(serverId, dep.id)
                                      toast.success('Deployment cancelled')
                                      void detailQuery.refetch()
                                    },
                                  })
                                }
                              >
                                Cancel
                              </Button>
                            )}
                            {dep.status === 'superseded' &&
                              canDeploy &&
                              !isComposeApp &&
                              (Boolean(dep.image_ref) || isSpaApp) && (
                              <Button
                                type="button"
                                variant="secondary"
                                size="compact"
                                onClick={() =>
                                  setConfirmState({
                                    title: 'Rollback Deployment',
                                    description: isSpaApp
                                      ? 'Atomically switches Caddy back to this earlier static release.'
                                      : 'Replaces the current live container with this earlier deployment artifact.',
                                    target: `Deployment ${dep.id.slice(-8)}`,
                                    confirmLabel: 'Rollback',
                                    tone: 'warning',
                                    action: async () => {
                                      await desktopApi.rollbackDeployment(serverId, dep.id)
                                      toast.success('Rollback started')
                                      void detailQuery.refetch()
                                    },
                                  })
                                }
                              >
                                Rollback
                              </Button>
                            )}
                          </div>
                        </div>
                      )
                    })
                  )}
                </div>
              </Panel>
            </div>
          )}

          {activeTab === 'metrics' && (
            <div className="space-y-5">
              {app && (
                <dl className="grid grid-cols-2 gap-3 rounded-xl bg-card p-4 text-body shadow-[var(--shadow-2)] sm:grid-cols-4">
                  <div>
                    <dt className="text-caption text-muted-foreground">Memory Limit</dt>
                    <dd className="mt-0.5 font-semibold text-foreground tabular-nums">
                      {app.memory_mb ? `${app.memory_mb} MB` : '512 MB (default)'}
                    </dd>
                  </div>
                  <div>
                    <dt className="text-caption text-muted-foreground">CPU Limit</dt>
                    <dd className="mt-0.5 font-semibold text-foreground tabular-nums">
                      {app.cpu_millis ? `${(app.cpu_millis / 1000).toFixed(2).replace(/\.00$/, '')} cores` : 'Unlimited'}
                    </dd>
                  </div>
                  <div>
                    <dt className="text-caption text-muted-foreground">Container Port</dt>
                    <dd className="mt-0.5 font-mono font-semibold text-foreground tabular-nums">
                      :{app.port}
                      {app.host_port ? ` → :${app.host_port}` : ''}
                    </dd>
                  </div>
                  <div>
                    <dt className="text-caption text-muted-foreground">Volumes</dt>
                    <dd className="mt-0.5 font-semibold text-foreground tabular-nums">
                      {app.volumes.length > 0 ? `${app.volumes.length} mounted` : 'Stateless'}
                    </dd>
                  </div>
                </dl>
              )}
              <UsagePanel
                serverId={serverId}
                target={{ kind: 'app', id: selectedAppId }}
                title={`${app?.name ?? 'App'} · Usage`}
              />
            </div>
          )}

          {activeTab === 'logs' && (
            <div className="flex min-h-0 flex-1 flex-col gap-3">
              {app && (app.status === 'failed' || app.status === 'stopped') && (() => {
                const latestDep = detail?.deployments?.[0]
                return (
                  <Banner
                    role="status"
                    status={app.status === 'failed' ? 'error' : 'info'}
                    contrast="low"
                    size="compact"
                  >
                    <BannerTitle>
                      {app.status === 'failed'
                        ? app.last_crash?.reason
                          ? `Last crash: ${app.last_crash.reason}`
                          : 'App is in a failed state'
                        : app.sleeping
                          ? 'App is sleeping — retained container output is shown if available.'
                          : 'App is stopped — retained container output is shown if available.'}
                    </BannerTitle>
                    {latestDep && (
                      <BannerDescription>
                        Latest deployment: {latestDep.commit_msg?.trim() || formatDeploymentTrigger(latestDep.trigger)}{' '}
                        <DeploymentChip
                          status={latestDep.status}
                          startedAt={latestDep.started_at}
                          finishedAt={latestDep.finished_at}
                        />
                      </BannerDescription>
                    )}
                    {latestDep && (
                      <BannerActions>
                        <BannerAction
                          onClick={() => {
                            setInspectDeployId(latestDep.id)
                            onSelectTab('deployments')
                          }}
                        >
                          Open Build Logs
                        </BannerAction>
                      </BannerActions>
                    )}
                  </Banner>
                )
              })()}
              {isComposeApp && composeServices.length > 0 && (
                <div className="scroll-fade-x overflow-x-auto scrollbar-hide">
                  <SegmentedControl<string>
                    aria-label="Filter compose service logs"
                    value={composeLogService}
                    onChange={setComposeLogService}
                    options={[
                      { value: 'all', label: `All (${composeServices.length})` },
                      ...composeServices.map((svc) => ({
                        value: svc.name,
                        label: svc.name,
                      })),
                    ]}
                  />
                </div>
              )}
              <LogStreamView
                mode="app"
                serverId={serverId}
                appId={selectedAppId}
                service={isComposeApp && composeLogService !== 'all' ? composeLogService : null}
                title={
                  isComposeApp
                    ? `${app?.name ?? 'Stack'} · ${composeLogService === 'all' ? 'All Services' : composeLogService}`
                    : `${app?.name ?? 'App'} · Container Logs`
                }
              />
            </div>
          )}

          {activeTab === 'env' && (
            <div className="space-y-4">
              {isComposeApp && (
                <Banner status="info" size="compact">
                  <BannerTitle>Compose environment file (.env)</BannerTitle>
                  <BannerDescription>
                    Variables defined here are written to the Compose project&apos;s <code className="font-mono">.env</code> file for <code className="font-mono">${'{VAR}'}</code> substitution across all services in <code className="font-mono">{app?.compose_path || 'docker-compose.yml'}</code>, and injected into the primary service.
                  </BannerDescription>
                </Banner>
              )}
              <EnvDiffPanel
                key={`${serverId}:${selectedAppId}`}
                serverId={serverId}
                appId={selectedAppId}
                appName={app?.slug}
                canEdit={canDeploy}
                env={detail?.env ?? []}
                onApplied={() => void detailQuery.refetch()}
              />
            </div>
          )}

          {activeTab === 'local-git' && app && (
            <LocalGitPanel
              serverId={serverId}
              app={app}
              canDeploy={canDeploy}
              initialTarget={localDeployTarget}
              onDeployed={(depId) => {
                if (depId) setInspectDeployId(depId)
                onSelectTab('deployments')
                void detailQuery.refetch()
              }}
              onOpenPreviews={() => onSelectTab('previews')}
              onRefreshServer={onRefreshServer}
            />
          )}

          {activeTab === 'domains' && (() => {
            const tailnetName = network?.tailscale?.dns_name ?? null
            const tailscaleUnavailable = Boolean(network && !network.tailscale)
            return (
            <div className="space-y-5">
              {system && (!system.proxy_ready || system.proxy_sync_ok === false) && (
                <Banner
                  role="alert"
                  status={!system.proxy_ready ? 'error' : 'warning'}
                  contrast="high"
                >
                  <BannerDescription>
                    {!system.proxy_ready
                      ? 'Caddy is unreachable — domain changes are saved but not routed until Caddy recovers.'
                      : `Caddy failed to apply the latest proxy config: ${system.proxy_sync_error ?? 'unknown error'}`}
                  </BannerDescription>
                </Banner>
              )}
              {lastDomainWarning && (
                <Banner role="status" status="warning">
                  <BannerDescription>{lastDomainWarning}</BannerDescription>
                </Banner>
              )}
              {canDeploy && (
              <Panel
                title={isComposeApp ? 'Add Compose Route' : 'Add Domain'}
              >
                <form onSubmit={handleAddDomain} className="space-y-3.5">
                  <div className="grid grid-cols-1 gap-3 sm:grid-cols-12">
                    {isComposeApp && (
                      <Field className="sm:col-span-4">
                        <FieldLabel htmlFor="desktop-domain-service">Service</FieldLabel>
                        {composeServices.length > 0 ? (
                          <Select
                            value={newDomainService}
                            onValueChange={(svcName) => {
                              setNewDomainService(svcName)
                              if (newDomainError) setNewDomainError(null)
                              const found = composeServices.find((s) => s.name === svcName)
                              const ports = found?.ports ?? []
                              if (ports.length > 0) {
                                setNewDomainContainerPort(String(ports[0]))
                              }
                            }}
                          >
                            <SelectTrigger id="desktop-domain-service" placeholder="Select service" />
                            <SelectContent>
                              {composeServices.map((svc, idx) => {
                                const ports = svc.ports ?? []
                                return (
                                  <SelectItem key={svc.name} index={idx} value={svc.name}>
                                    {svc.name}
                                    {ports.length > 0 ? ` (:${ports.join(', :')})` : ''}
                                  </SelectItem>
                                )
                              })}
                            </SelectContent>
                          </Select>
                        ) : (
                          <Input
                            id="desktop-domain-service"
                            type="text"
                            required
                            value={newDomainService}
                            onChange={(e) => {
                              setNewDomainService(e.target.value)
                              if (newDomainError) setNewDomainError(null)
                            }}
                            placeholder="e.g. web, api"
                            className="font-mono"
                          />
                        )}
                      </Field>
                    )}

                    <Field
                      className={
                        isComposeApp
                          ? 'sm:col-span-4'
                          : isSpaApp
                            ? 'sm:col-span-8'
                            : 'sm:col-span-5'
                      }
                    >
                      <FieldLabel htmlFor="desktop-domain-host">Host</FieldLabel>
                      <Input
                        id="desktop-domain-host"
                        type="text"
                        required
                        aria-invalid={Boolean(newDomainError)}
                        value={newDomainHost}
                        onChange={(e) => {
                          setNewDomainHost(e.target.value)
                          if (newDomainError) setNewDomainError(null)
                        }}
                        placeholder="app.example.com"
                        className="font-mono"
                      />
                      {newDomainError && <FieldError>{newDomainError}</FieldError>}
                      {tailnetName && newDomainHost !== tailnetName && (
                        <FieldDescription>
                          <button
                            type="button"
                            className="font-medium text-foreground underline underline-offset-4"
                            onClick={() => {
                              setNewDomainHost(tailnetName)
                              setNewDomainTls('tailscale')
                              setNewDomainAccess('tailscale')
                              setShowAdvancedDomain(true)
                              setNewDomainError(null)
                            }}
                          >
                            Use {tailnetName}
                          </button>{' '}
                          for Tailscale access.
                        </FieldDescription>
                      )}
                    </Field>

                    <Field
                      className={
                        isComposeApp
                          ? 'sm:col-span-2'
                          : isSpaApp
                            ? 'sm:col-span-4'
                            : 'sm:col-span-4'
                      }
                    >
                      <FieldLabel htmlFor="desktop-domain-path">Path</FieldLabel>
                      <Input
                        id="desktop-domain-path"
                        type="text"
                        value={newDomainPath}
                        onChange={(e) => {
                          setNewDomainPath(e.target.value)
                          if (newDomainError) setNewDomainError(null)
                        }}
                        placeholder="/"
                        className="font-mono"
                      />
                    </Field>

                    {!isSpaApp && (
                      <Field className={isComposeApp ? 'sm:col-span-2' : 'sm:col-span-3'}>
                        <FieldLabel htmlFor="desktop-domain-cport">Container Port</FieldLabel>
                        <Input
                          id="desktop-domain-cport"
                          type="number"
                          min={1}
                          max={65535}
                          required={isComposeApp}
                          value={newDomainContainerPort}
                          onChange={(e) => {
                            setNewDomainContainerPort(e.target.value)
                            if (newDomainError) setNewDomainError(null)
                          }}
                          placeholder={String(app?.port ?? 3000)}
                          className="font-mono"
                        />
                      </Field>
                    )}
                  </div>

                  {isComposeApp && (() => {
                    const selSvc = composeServices.find((s) => s.name === newDomainService)
                    const selPorts = selSvc?.ports ?? []
                    if (!selSvc || selPorts.length <= 1) return null
                    return (
                      <div className="flex flex-wrap items-center gap-1.5 text-caption text-muted-foreground">
                        <span>Detected ports on {selSvc.name}:</span>
                        {selPorts.map((p) => (
                          <button
                            key={p}
                            type="button"
                            onClick={() => setNewDomainContainerPort(String(p))}
                            className={cn(
                              'rounded border px-2 py-0.5 font-mono text-micro transition-colors',
                              newDomainContainerPort === String(p)
                                ? 'border-primary/70 bg-primary/12 text-foreground'
                                : 'border-border/80 bg-surface text-muted-foreground hover:text-foreground',
                            )}
                          >
                            :{p}
                          </button>
                        ))}
                      </div>
                    )
                  })()}

                  <div className="flex flex-wrap items-center gap-3">
                    <Select
                      value={newDomainTls}
                      onValueChange={(v) => {
                        setNewDomainTls(v)
                        if (newDomainError) setNewDomainError(null)
                        if (v === 'tailscale') setShowAdvancedDomain(true)
                      }}
                    >
                      <SelectTrigger className="w-[185px]" placeholder="TLS" />
                      <SelectContent>
                        {TLS_KEYS.map((key, idx) => {
                          const disabled = key === 'tailscale' && tailscaleUnavailable
                          return (
                            <SelectItem key={key} index={idx} value={key} disabled={disabled}>
                              TLS: {TLS_LABEL[key]}
                              {disabled ? ' (not running)' : ''}
                            </SelectItem>
                          )
                        })}
                      </SelectContent>
                    </Select>
                    <Select
                      value={newDomainAccess}
                      onValueChange={(v) => {
                        setNewDomainAccess(v)
                        if (newDomainError) setNewDomainError(null)
                      }}
                    >
                      <SelectTrigger className="w-[165px]" placeholder="Reachable by" />
                      <SelectContent>
                        {ACCESS_KEYS.map((key, idx) => {
                          const disabled = key === 'tailscale' && tailscaleUnavailable
                          return (
                            <SelectItem key={key} index={idx} value={key} disabled={disabled}>
                              {ACCESS_LABEL[key]}
                              {disabled ? ' (not running)' : ''}
                            </SelectItem>
                          )
                        })}
                      </SelectContent>
                    </Select>

                    <label className="inline-flex cursor-pointer items-center gap-2 rounded-lg border border-border/80 bg-surface/60 px-3 py-1.5 text-body text-foreground select-none">
                      <Checkbox
                        checked={newDomainStripPath}
                        onCheckedChange={(v) => setNewDomainStripPath(Boolean(v))}
                      />
                      Strip path
                    </label>

                    <button
                      type="button"
                      onClick={() => setShowAdvancedDomain((v) => !v)}
                      className="text-caption text-muted-foreground underline-offset-4 hover:text-foreground hover:underline"
                    >
                      {showAdvancedDomain ? 'Hide advanced' : 'Advanced'}
                    </button>

                    <Button type="submit" variant="primary" leadingIcon={Plus} className="ml-auto">
                      Add Domain
                    </Button>
                  </div>

                  {newDomainStripPath && newDomainPath.trim() && newDomainPath.trim() !== '/' && (
                    <div className="font-mono text-caption text-muted-foreground">
                      Rewrite preview: <span className="text-foreground">{newDomainPath.trim()}/…</span>{' '}
                      →{' '}
                      <span className="text-foreground">
                        {newDomainInternalPath.trim() ? `${newDomainInternalPath.trim()}/…` : '/…'}
                      </span>
                    </div>
                  )}

                  {showAdvancedDomain && (
                    <div className="grid grid-cols-1 gap-3 rounded-xl border border-border/80 bg-surface/50 p-3.5 sm:grid-cols-2">
                      <Field>
                        <FieldLabel htmlFor="desktop-domain-internal-path">
                          Internal Path <span className="opacity-70">(optional)</span>
                        </FieldLabel>
                        <Input
                          id="desktop-domain-internal-path"
                          type="text"
                          value={newDomainInternalPath}
                          onChange={(e) => setNewDomainInternalPath(e.target.value)}
                          placeholder="/v1 (prepended when forwarding)"
                          className="font-mono"
                        />
                      </Field>
                      <Field>
                        <FieldLabel htmlFor="desktop-domain-lport">
                          External Listener Port{' '}
                          <span className="opacity-70">
                            {newDomainTls === 'tailscale' ? '(required for Tailscale)' : '(optional)'}
                          </span>
                        </FieldLabel>
                        <Input
                          id="desktop-domain-lport"
                          type="number"
                          min={1024}
                          max={65535}
                          required={newDomainTls === 'tailscale'}
                          value={newDomainListenerPort}
                          onChange={(e) => setNewDomainListenerPort(e.target.value)}
                          placeholder={newDomainTls === 'off' ? '80' : '443'}
                          className="font-mono"
                        />
                      </Field>
                    </div>
                  )}
                </form>
              </Panel>
              )}

              <Panel flush>
                {(detail?.domains ?? []).length === 0 ? (
                  <div className="p-6">
                    <EmptyState icon={Globe} title="No domains attached yet">
                      {isComposeApp
                        ? 'Attach a domain above and select which compose service and container port should handle it.'
                        : 'Attach a custom domain or internal hostname routed via Caddy.'}
                    </EmptyState>
                  </div>
                ) : (
                  <div className="divide-y divide-border/80">
                    {(detail?.domains ?? []).map((dom) => {
                      const pathSuffix = dom.path && dom.path !== '/' ? dom.path : ''
                      const url = `${dom.tls_mode === 'off' ? 'http' : 'https'}://${dom.host}${dom.port ? `:${dom.port}` : ''}${pathSuffix}`
                      const targetPort = dom.container_port ?? app?.port
                      const targetLabel = dom.service_name
                        ? `${dom.service_name}:${targetPort ?? ''}`
                        : targetPort
                          ? `:${targetPort}`
                          : null
                      return (
                        <div
                          key={dom.id}
                          className="flex items-center justify-between gap-3 px-5 py-3.5"
                        >
                          <div className="min-w-0">
                            <div className="flex flex-wrap items-center gap-2">
                              <span className="truncate font-mono text-body font-medium text-foreground">
                                {dom.host}
                                {dom.port ? `:${dom.port}` : ''}
                                {pathSuffix ? (
                                  <span className="text-primary">{pathSuffix}</span>
                                ) : null}
                              </span>
                              {isSpaApp ? (
                                <Badge variant="solid" color="gray" size="compact">
                                  Static (Caddy)
                                </Badge>
                              ) : (
                                targetLabel && (
                                  <Badge variant="solid" color="blue" size="compact">
                                    → {targetLabel}
                                  </Badge>
                                )
                              )}
                              {dom.strip_path && (
                                <Badge variant="solid" color="gray" size="compact">
                                  Strip path
                                  {dom.internal_path ? ` → ${dom.internal_path}` : ''}
                                </Badge>
                              )}
                            </div>
                            <div className="mt-0.5 text-caption text-muted-foreground">
                              {TLS_LABEL[dom.tls_mode as DomainTlsMode] ?? dom.tls_mode} ·{' '}
                              {ACCESS_LABEL[dom.access as DomainAccessMode] ?? dom.access}
                              {dom.port ? ` · Listener :${dom.port}` : ''}
                            </div>
                          </div>
                          <div className="flex shrink-0 items-center gap-1">
                            <Button
                              type="button"
                              variant="ghost"
                              size="icon-compact"
                              aria-label={`Open ${dom.host}`}
                              title={`Open ${url}`}
                              onClick={() => void desktopApi.openExternalUrl(url)}
                            >
                              <ExternalLink />
                            </Button>
                            <Button
                              type="button"
                              variant="ghost"
                              size="icon-compact"
                              aria-label={`Copy ${dom.host}`}
                              title="Copy domain URL"
                              onClick={() => {
                                copyWithToast(url, `Copied ${url}`)
                              }}
                            >
                              <Copy />
                            </Button>
                            {canDeploy && (
                            <Button
                              type="button"
                              variant="ghost"
                              size="icon-compact"
                              aria-label={`Remove ${dom.host}`}
                              onClick={() =>
                                setConfirmState({
                                  title: 'Remove Domain',
                                  description:
                                    'Detaches this route from Caddy and removes its TLS configuration if unused.',
                                  target: `${dom.host}${pathSuffix}`,
                                  confirmLabel: 'Remove Domain',
                                  tone: 'danger',
                                  action: async () => {
                                    await desktopApi.deleteDomain(serverId, selectedAppId, dom.id)
                                    toast.success(`Removed ${dom.host}${pathSuffix}`)
                                    void detailQuery.refetch()
                                  },
                                })
                              }
                              className="text-muted-foreground hover:text-fail"
                            >
                              <Trash2 />
                            </Button>
                            )}
                          </div>
                        </div>
                      )
                    })}
                  </div>
                )}
              </Panel>
            </div>
            )
          })()}

          {activeTab === 'previews' && selectedAppId && app && (
            <PreviewsPanel
              serverId={serverId}
              appId={selectedAppId}
              projectId={app.project_id}
              sourceKind={app.source_kind}
              canDeploy={canDeploy}
              onOpenLocalPreview={
                canDeploy
                  ? () => {
                      setLocalDeployTarget('preview')
                      onSelectTab('local-git')
                    }
                  : undefined
              }
              onInspectPreview={(previewAppId) => {
                onSelectApp(previewAppId)
                onSelectTab('deployments')
              }}
            />
          )}

          {activeTab === 'terminal' && (
            <Suspense
              fallback={
                <Panel className="flex flex-1 items-center justify-center py-12 text-body text-muted-foreground">
                  Loading container terminal…
                </Panel>
              }
            >
              <TerminalTabs
                key={`${serverId}:${selectedAppId}`}
                serverId={serverId}
                appId={selectedAppId}
                appName={app?.name ?? 'App'}
                isRunning={app?.status === 'running' && !app?.sleeping}
                autoOpen={autoOpenTermSession}
                composeServices={isComposeApp ? composeServices : undefined}
                initialService={isComposeApp ? composeTermService : null}
              />
            </Suspense>
          )}

          {activeTab === 'settings' && app && (
            <div className="space-y-5">
              <Panel
                title="Application Configuration"
                actions={
                  settingsDirty ? (
                    <Badge variant="solid" color="amber" size="compact">
                      Unsaved changes
                    </Badge>
                  ) : undefined
                }
              >
                <form
                  onSubmit={handleSaveSettings}
                  onChange={() => setSettingsDirty(true)}
                  className="space-y-4"
                >
                  <fieldset disabled={!canDeploy} className="min-w-0 space-y-4">
                  <div className="grid grid-cols-1 gap-4 sm:grid-cols-2">
                    <Field className={app.source_kind !== 'image' && editBuildType === 'spa' ? 'sm:col-span-2' : undefined}>
                      <FieldLabel htmlFor="app-edit-name">App Name</FieldLabel>
                      <Input
                        id="app-edit-name"
                        type="text"
                        required
                        value={editName}
                        onChange={(e) => setEditName(e.target.value)}
                      />
                    </Field>
                    {!(app.source_kind !== 'image' && editBuildType === 'spa') && (
                      <Field>
                        <FieldLabel htmlFor="app-edit-port">
                          {app.source_kind !== 'image' && editBuildType === 'compose'
                            ? 'Ingress Service Port'
                            : 'Container Port'}
                        </FieldLabel>
                        <Input
                          id="app-edit-port"
                          type="number"
                          min={1}
                          max={65535}
                          value={editPort}
                          onChange={(e) => setEditPort(Number(e.target.value))}
                          className="font-mono"
                        />
                      </Field>
                    )}
                    {!(app.source_kind !== 'image' && (editBuildType === 'spa' || editBuildType === 'compose')) && (
                      <>
                        <Field>
                          <FieldLabel htmlFor="app-edit-mem">Memory Limit (MB)</FieldLabel>
                          <Input
                            id="app-edit-mem"
                            type="number"
                            min={16}
                            max={65536}
                            value={editMemoryMb}
                            onChange={(e) => setEditMemoryMb(e.target.value)}
                            placeholder="512 (default)"
                            className="font-mono"
                          />
                          <FieldDescription>Defaults to 512 MB when empty.</FieldDescription>
                        </Field>
                        <Field>
                          <FieldLabel htmlFor="app-edit-cpu">CPU Limit (cores)</FieldLabel>
                          <Input
                            id="app-edit-cpu"
                            type="number"
                            step="any"
                            min={0.01}
                            max={64}
                            value={editCpuCores}
                            onChange={(e) => setEditCpuCores(e.target.value)}
                            placeholder="No limit"
                            className="font-mono"
                          />
                          <FieldDescription>Leave empty for no CPU cap (e.g. 0.5, 1, 2).</FieldDescription>
                        </Field>
                      </>
                    )}
                    {!(app.source_kind !== 'image' && editBuildType === 'spa') && (
                      <Field className="sm:col-span-2">
                        <FieldLabel htmlFor="app-edit-health">Health Check Path</FieldLabel>
                        <Input
                          id="app-edit-health"
                          type="text"
                          value={editHealthPath}
                          onChange={(e) => setEditHealthPath(e.target.value)}
                          placeholder="/healthz (empty = TCP check)"
                          className="font-mono"
                        />
                      </Field>
                    )}
                  </div>

                  {/* Persistent Volumes */}
                  {!(app.source_kind !== 'image' && (editBuildType === 'spa' || editBuildType === 'compose')) && (
                  <div className="space-y-2.5 border-t border-border/80 pt-4">
                    <div className="flex items-center gap-1.5 text-body font-medium text-foreground">
                      <HardDrive className="size-3.5 text-primary" />
                      Persistent Volumes
                    </div>
                    <p className="text-caption text-muted-foreground">
                      Mount paths inside the container backed by named engine volumes. Retained
                      paths keep their existing volume data across redeploys.
                    </p>
                    <div className="flex items-center gap-2">
                      <Input
                        type="text"
                        value={newVolumePath}
                        onChange={(e) => setNewVolumePath(e.target.value)}
                        onKeyDown={(e) => {
                          if (e.key === 'Enter') {
                            e.preventDefault()
                            const clean = newVolumePath.trim()
                            if (clean.startsWith('/') && !editVolumes.includes(clean)) {
                              setEditVolumes((prev) => [...prev, clean])
                              setNewVolumePath('')
                              setSettingsDirty(true)
                            }
                          }
                        }}
                        placeholder="/data or /var/lib/app"
                        className="flex-1 font-mono"
                      />
                      <Button
                        type="button"
                        variant="secondary"
                        size="compact"
                        leadingIcon={Plus}
                        disabled={!newVolumePath.trim().startsWith('/')}
                        onClick={() => {
                          const clean = newVolumePath.trim()
                          if (clean.startsWith('/') && !editVolumes.includes(clean)) {
                            setEditVolumes((prev) => [...prev, clean])
                            setNewVolumePath('')
                            setSettingsDirty(true)
                          }
                        }}
                      >
                        Add Path
                      </Button>
                    </div>
                    {editVolumes.length > 0 && (
                      <div className="flex flex-wrap gap-1.5 pt-1">
                        {editVolumes.map((vol) => (
                          <span
                            key={vol}
                            className="inline-flex items-center gap-1.5 rounded-md border border-border bg-card px-2.5 py-1 font-mono text-caption text-foreground"
                          >
                            {vol}
                            <button
                              type="button"
                              onClick={() => {
                                const remove = () => {
                                  setEditVolumes((prev) => prev.filter((v) => v !== vol))
                                  setSettingsDirty(true)
                                }
                                // A row added since the last save is only form state.
                                if (!app.volumes?.includes(vol)) {
                                  remove()
                                  return
                                }
                                setConfirmState({
                                  title: 'Remove Volume',
                                  description:
                                    'Unmounts this path on the next deploy after you save the settings.',
                                  target: vol,
                                  confirmLabel: 'Remove Volume',
                                  tone: 'danger',
                                  action: async () => remove(),
                                })
                              }}
                              aria-label={`Remove volume ${vol}`}
                              className="text-muted-foreground hover:text-fail"
                            >
                              <X className="size-3" />
                            </button>
                          </span>
                        ))}
                      </div>
                    )}
                  </div>
                  )}

                  {app.source_kind === 'image' && (
                    <>
                      <Field>
                        <FieldLabel htmlFor="app-edit-image">Container Image</FieldLabel>
                        <Input
                          id="app-edit-image"
                          type="text"
                          value={editImage}
                          onChange={(e) => setEditImage(e.target.value)}
                          className="font-mono"
                        />
                      </Field>
                      <div className="grid grid-cols-1 gap-4 sm:grid-cols-2">
                        <Field>
                          <FieldLabel htmlFor="app-edit-img-start-cmd">Start Command</FieldLabel>
                          <Input
                            id="app-edit-img-start-cmd"
                            type="text"
                            value={editStartCmd}
                            onChange={(e) => setEditStartCmd(e.target.value)}
                            placeholder="(image default)"
                            className="font-mono"
                          />
                        </Field>
                        <Field>
                          <FieldLabel htmlFor="app-edit-img-release-cmd">Release Command</FieldLabel>
                          <Input
                            id="app-edit-img-release-cmd"
                            type="text"
                            value={editReleaseCmd}
                            onChange={(e) => setEditReleaseCmd(e.target.value)}
                            placeholder="(optional)"
                            className="font-mono"
                          />
                        </Field>
                      </div>
                    </>
                  )}

                  {app.source_kind === 'git' && (() => {
                    const hasGithubRepoPicker =
                      canDeploy && ghAppConnected && githubRepoItems.length > 0
                    const showGithubRepoPicker =
                      hasGithubRepoPicker &&
                      (gitUrlInputMode === 'picker' ||
                        (gitUrlInputMode === 'auto' &&
                          (Boolean(matchedGithubRepo) || !editGitUrl.trim())))

                    return (
                    <div className="grid grid-cols-1 gap-4 sm:grid-cols-3">
                      <Field className="sm:col-span-2">
                        <div className="flex items-center justify-between gap-2">
                          <FieldLabel htmlFor="app-edit-git-url" className="mb-0">
                            {showGithubRepoPicker ? 'GitHub Repository' : 'Git Repository URL'}
                          </FieldLabel>
                          {hasGithubRepoPicker && (
                            <Button
                              type="button"
                              variant="ghost"
                              size="compact"
                              className="h-auto px-1.5 py-0.5 text-micro text-muted-foreground hover:text-foreground"
                              onClick={() =>
                                setGitUrlInputMode(showGithubRepoPicker ? 'custom' : 'picker')
                              }
                            >
                              {showGithubRepoPicker ? 'Use custom URL' : 'Pick from GitHub'}
                            </Button>
                          )}
                        </div>
                        {showGithubRepoPicker ? (
                          <Combobox
                            items={githubRepoItems}
                            value={matchedGithubRepo?.full_name ?? ''}
                            onValueChange={(v) => {
                              const found =
                                githubReposQuery.data?.find((r) => r.full_name === v) ?? null
                              if (!found) return
                              const changedRepo =
                                normalizeGitCloneUrl(editGitUrl) !==
                                normalizeGitCloneUrl(found.clone_url)
                              setEditGitUrl(found.clone_url)
                              if (changedRepo && found.default_branch) {
                                setEditGitBranch(found.default_branch)
                              }
                              setSettingsDirty(true)
                            }}
                          >
                            <ComboboxInput
                              id="app-edit-git-url"
                              placeholder={`Search ${githubRepoItems.length} repositories…`}
                            />
                            <ComboboxContent>
                              <ComboboxEmpty>No repository matches.</ComboboxEmpty>
                              <ComboboxList>
                                {(item) => {
                                  const r = (item as (typeof githubRepoItems)[number]).repo
                                  const [owner, name] = r.full_name.split('/')
                                  return (
                                    <ComboboxItem key={r.full_name} value={r.full_name}>
                                      <span className="flex w-full min-w-0 items-center gap-2">
                                        <span className="min-w-0 flex-1 truncate">
                                          <span className="text-muted-foreground">{owner}/</span>
                                          <span className="font-medium text-foreground">
                                            {name}
                                          </span>
                                        </span>
                                        {r.private ? (
                                          <Lock
                                            className="size-3.5 shrink-0 text-muted-foreground"
                                            aria-label="Private"
                                          />
                                        ) : (
                                          <Globe
                                            className="size-3.5 shrink-0 text-muted-foreground/70"
                                            aria-label="Public"
                                          />
                                        )}
                                      </span>
                                    </ComboboxItem>
                                  )
                                }}
                              </ComboboxList>
                            </ComboboxContent>
                          </Combobox>
                        ) : (
                          <Input
                            id="app-edit-git-url"
                            type="text"
                            value={editGitUrl}
                            onChange={(e) => {
                              setEditGitUrl(e.target.value)
                              setSettingsDirty(true)
                            }}
                            className="font-mono"
                          />
                        )}
                      </Field>
                      <Field>
                        <FieldLabel htmlFor="app-edit-git-branch">Branch</FieldLabel>
                        {canDeploy && appBranchesQuery.isSuccess && appBranchItems.length > 0 ? (
                          <Combobox
                            items={appBranchItems}
                            value={
                              appBranchItems.some((i) => i.value === editGitBranch)
                                ? editGitBranch
                                : ''
                            }
                            onValueChange={(v) => {
                              setEditGitBranch(v ? String(v) : '')
                              setSettingsDirty(true)
                            }}
                          >
                            <ComboboxInput
                              id="app-edit-git-branch"
                              placeholder="Select branch…"
                            />
                            <ComboboxContent>
                              <ComboboxEmpty>No branch matches.</ComboboxEmpty>
                              <ComboboxList>
                                {(item) => {
                                  const b = (item as (typeof appBranchItems)[number]).branch
                                  return (
                                    <ComboboxItem key={b.name} value={b.name}>
                                      <span className="flex w-full min-w-0 items-center gap-2">
                                        <GitBranch className="size-3.5 shrink-0 text-muted-foreground" />
                                        <span className="min-w-0 flex-1 truncate font-mono text-body">
                                          {b.name}
                                        </span>
                                        {b.default && (
                                          <Badge variant="solid" color="gray" size="compact">
                                            default
                                          </Badge>
                                        )}
                                        {b.protected && (
                                          <ShieldCheck className="size-3.5 shrink-0 text-muted-foreground" />
                                        )}
                                      </span>
                                    </ComboboxItem>
                                  )
                                }}
                              </ComboboxList>
                            </ComboboxContent>
                          </Combobox>
                        ) : (
                          <Input
                            id="app-edit-git-branch"
                            type="text"
                            value={editGitBranch}
                            onChange={(e) => {
                              setEditGitBranch(e.target.value)
                              setSettingsDirty(true)
                            }}
                            className="font-mono"
                          />
                        )}
                      </Field>
                    </div>
                    )
                  })()}

                  {app.source_kind !== 'image' && (
                    <div className="space-y-4">
                      <div className="space-y-2 border-t border-border/80 pt-4">
                        <div className="text-body font-medium text-foreground">Build Type</div>
                        <div
                          role="radiogroup"
                          aria-label="Build type"
                          className="divide-y divide-border/70 overflow-hidden rounded-lg border border-border/80"
                        >
                          {BUILD_TYPE_OPTIONS.map((opt, idx) => {
                            const selected = editBuildType === opt.id
                            return (
                              <button
                                key={opt.id}
                                type="button"
                                role="radio"
                                aria-checked={selected}
                                onClick={() => {
                                  setEditBuildType(opt.id)
                                  setSettingsDirty(true)
                                }}
                                className={cn(
                                  'flex w-full items-start gap-3 px-3.5 py-2.5 text-left transition-colors',
                                  selected
                                    ? 'bg-primary/8 text-foreground'
                                    : 'text-foreground hover:bg-hover',
                                )}
                              >
                                <span
                                  aria-hidden="true"
                                  className={cn(
                                    'mt-1 flex size-3.5 shrink-0 items-center justify-center rounded-full border',
                                    selected ? 'border-primary' : 'border-input',
                                  )}
                                >
                                  {selected && <span className="size-1.5 rounded-full bg-primary" />}
                                </span>
                                <div className="min-w-0 flex-1">
                                  <div className="flex items-center justify-between gap-2 text-caption font-medium leading-tight">
                                    <span>{opt.label}</span>
                                    {idx === 0 && (
                                      <Badge variant="solid" color="gray" size="compact">
                                        Recommended
                                      </Badge>
                                    )}
                                  </div>
                                  <div className="mt-0.5 text-micro leading-snug text-muted-foreground">
                                    {opt.hint}
                                  </div>
                                </div>
                              </button>
                            )
                          })}
                        </div>
                      </div>

                      {(editBuildType === 'dockerfile' || editBuildType === 'auto') && (
                        <Field>
                          <FieldLabel htmlFor="app-edit-dockerfile">
                            Dockerfile Path{' '}
                            {editBuildType === 'auto' && (
                              <span className="opacity-70">(empty = auto-detect)</span>
                            )}
                          </FieldLabel>
                          <Input
                            id="app-edit-dockerfile"
                            type="text"
                            required={editBuildType === 'dockerfile'}
                            value={editDockerfile}
                            onChange={(e) => setEditDockerfile(e.target.value)}
                            placeholder="Dockerfile"
                            className="font-mono"
                          />
                        </Field>
                      )}

                      {editBuildType === 'compose' && (
                        <div className="grid grid-cols-1 gap-4 sm:grid-cols-2">
                          <Field>
                            <FieldLabel htmlFor="app-edit-compose-path">Compose File Path</FieldLabel>
                            <Input
                              id="app-edit-compose-path"
                              type="text"
                              required
                              value={editComposePath}
                              onChange={(e) => setEditComposePath(e.target.value)}
                              placeholder="docker-compose.yml"
                              className="font-mono"
                            />
                          </Field>
                          <Field>
                            <FieldLabel htmlFor="app-edit-compose-service">
                              Ingress Service <span className="opacity-70">(optional)</span>
                            </FieldLabel>
                            <Input
                              id="app-edit-compose-service"
                              type="text"
                              value={editComposeService}
                              onChange={(e) => setEditComposeService(e.target.value)}
                              placeholder="Auto-detect (e.g. web, api)"
                              className="font-mono"
                            />
                          </Field>
                        </div>
                      )}

                      {editBuildType === 'spa' && (
                        <div className="space-y-3 rounded-xl border border-border/80 bg-surface/60 p-3.5">
                          <div className="grid grid-cols-1 gap-4 sm:grid-cols-2">
                            <Field>
                              <FieldLabel htmlFor="app-edit-spa-build">Build Command</FieldLabel>
                              <Input
                                id="app-edit-spa-build"
                                type="text"
                                value={editBuildCmd}
                                onChange={(e) => setEditBuildCmd(e.target.value)}
                                placeholder="npm run build"
                                className="font-mono"
                              />
                            </Field>
                            <Field>
                              <FieldLabel htmlFor="app-edit-spa-output">Output Directory</FieldLabel>
                              <Input
                                id="app-edit-spa-output"
                                type="text"
                                required
                                value={editStaticOutput}
                                onChange={(e) => setEditStaticOutput(e.target.value)}
                                placeholder="dist"
                                className="font-mono"
                              />
                            </Field>
                          </div>
                          <label className="inline-flex cursor-pointer items-center gap-2.5 text-body text-foreground select-none">
                            <Checkbox
                              checked={editSpaFallback}
                              onCheckedChange={(v) => {
                                setEditSpaFallback(Boolean(v))
                                setSettingsDirty(true)
                              }}
                            />
                            SPA fallback routing (rewrite unknown paths to /index.html)
                          </label>
                        </div>
                      )}

                      {editBuildType === 'dockerfile' && (
                        <div className="grid grid-cols-1 gap-4 sm:grid-cols-2">
                          <Field>
                            <FieldLabel htmlFor="app-edit-df-start-cmd">Start Command</FieldLabel>
                            <Input
                              id="app-edit-df-start-cmd"
                              type="text"
                              value={editStartCmd}
                              onChange={(e) => setEditStartCmd(e.target.value)}
                              placeholder="(Dockerfile CMD)"
                              className="font-mono"
                            />
                          </Field>
                          <Field>
                            <FieldLabel htmlFor="app-edit-df-release-cmd">Release Command</FieldLabel>
                            <Input
                              id="app-edit-df-release-cmd"
                              type="text"
                              value={editReleaseCmd}
                              onChange={(e) => setEditReleaseCmd(e.target.value)}
                              placeholder="(optional)"
                              className="font-mono"
                            />
                          </Field>
                        </div>
                      )}

                      {(editBuildType === 'railpack' || editBuildType === 'auto') && (
                        <div className="grid grid-cols-1 gap-4 sm:grid-cols-3">
                          <Field>
                            <FieldLabel htmlFor="app-edit-build-cmd">Build Command</FieldLabel>
                            <Input
                              id="app-edit-build-cmd"
                              type="text"
                              value={editBuildCmd}
                              onChange={(e) => setEditBuildCmd(e.target.value)}
                              placeholder="(auto)"
                              className="font-mono"
                            />
                          </Field>
                          <Field>
                            <FieldLabel htmlFor="app-edit-start-cmd">Start Command</FieldLabel>
                            <Input
                              id="app-edit-start-cmd"
                              type="text"
                              value={editStartCmd}
                              onChange={(e) => setEditStartCmd(e.target.value)}
                              placeholder="(auto)"
                              className="font-mono"
                            />
                          </Field>
                          <Field>
                            <FieldLabel htmlFor="app-edit-release-cmd">Release Command</FieldLabel>
                            <Input
                              id="app-edit-release-cmd"
                              type="text"
                              value={editReleaseCmd}
                              onChange={(e) => setEditReleaseCmd(e.target.value)}
                              placeholder="(optional)"
                              className="font-mono"
                            />
                          </Field>
                        </div>
                      )}
                    </div>
                  )}

                  {!(app.source_kind !== 'image' && (editBuildType === 'spa' || editBuildType === 'compose')) && (() => {
                    const sleepChoices = sleepOptionsFor(editSleepSecs)
                    return (
                  <div className="flex flex-wrap items-center justify-between gap-4 border-t border-border/80 pt-4">
                    <div>
                      <div className="text-body font-medium text-foreground">
                        Scale-to-zero Idle Sleep
                      </div>
                      <div className="text-caption text-muted-foreground">
                        Stops container after inactivity; wakes on the next HTTP request.
                      </div>
                    </div>
                    <Select
                      value={normalizeSleepValue(editSleepSecs)}
                      onValueChange={(v) => {
                        setEditSleepSecs(v)
                        setSettingsDirty(true)
                      }}
                    >
                      <SelectTrigger className="w-40" placeholder="Never sleep" />
                      <SelectContent>
                        {sleepChoices.map((o, idx) => (
                          <SelectItem key={o.value} index={idx} value={o.value}>
                            {o.label}
                          </SelectItem>
                        ))}
                      </SelectContent>
                    </Select>
                  </div>
                    )
                  })()}

                  {canDeploy ? (
                    <div className="flex items-center justify-end gap-2 border-t border-border/80 pt-4">
                      {settingsDirty && (
                        <Button
                          type="button"
                          variant="ghost"
                          disabled={savingSettings}
                          onClick={() => hydrateSettingsForm(app)}
                        >
                          Discard
                        </Button>
                      )}
                      <Button
                        type="submit"
                        variant="primary"
                        leadingIcon={Save}
                        loading={savingSettings}
                        disabled={!settingsDirty || savingSettings}
                      >
                        Save Changes
                      </Button>
                    </div>
                  ) : (
                    <p className="border-t border-border/80 pt-4 text-caption text-muted-foreground">
                      Developer role or higher required to edit settings.
                    </p>
                  )}
                  </fieldset>
                </form>
              </Panel>

              {canAdmin && !app.parent_app_id && (
                <AppEnvironmentSection key={app.id} serverId={serverId} appId={app.id} appName={app.name} />
              )}

              {app.source_kind === 'git' && (
                <Panel title="Deploy on push">
                  <div className="flex items-center justify-between gap-4">
                    <div className="min-w-0 space-y-0.5">
                      <div className="text-body font-medium text-foreground">
                        Auto-deploy commits on{' '}
                        <code className="font-mono text-caption">
                          {app.git_branch || 'default branch'}
                        </code>
                      </div>
                      <div className="text-caption text-muted-foreground">
                        {githubStatusQuery.data && githubStatusQuery.data.poll_interval === 0
                          ? 'Triggers via GitHub App webhook (branch polling disabled).'
                          : 'Triggers via GitHub App webhook, with branch polling fallback.'}
                      </div>
                    </div>
                    <Switch
                      size="compact"
                      aria-label="Deploy on push"
                      checked={autoDeployOptimistic ?? app.auto_deploy}
                      disabled={!canDeploy || autoDeployPending}
                      onToggle={() =>
                        void handleToggleAutoDeploy(!(autoDeployOptimistic ?? app.auto_deploy))
                      }
                    />
                  </div>
                </Panel>
              )}

              {/* Deploy Webhook (CI / Git Push Trigger) — only applies to Git and Docker Image apps */}
              {canDeploy && (app.source_kind !== 'local' || isCatalogStack(app)) && (
              <Panel
                title={
                  <>
                    <Webhook className="size-4 text-primary" />
                    Deploy Webhook
                  </>
                }
                actions={
                  <Button
                    type="button"
                    variant="tertiary"
                    size="compact"
                    loading={webhookLoading}
                    onClick={() => void handleRevealWebhook()}
                  >
                    {webhook ? 'Hide' : 'Reveal'}
                  </Button>
                }
              >
                {webhook ? (
                  <div className="space-y-3">
                    <div className="space-y-2 rounded-lg border border-border/80 bg-surface p-3 font-mono text-caption">
                      <div className="flex items-center gap-2">
                        <span className="w-12 shrink-0 text-muted-foreground">URL</span>
                        <span className="min-w-0 flex-1 truncate text-foreground">
                          {`${serverUrl.replace(/\/$/, '')}${webhook.path}`}
                        </span>
                        <Button
                          type="button"
                          variant="ghost"
                          size="icon-compact"
                          aria-label="Copy webhook URL"
                          onClick={() => {
                            const full = `${serverUrl.replace(/\/$/, '')}${webhook.path}`
                            copyWithToast(full, 'Copied webhook URL')
                          }}
                        >
                          <Copy />
                        </Button>
                      </div>
                      <div className="flex items-center gap-2">
                        <span className="w-12 shrink-0 text-muted-foreground">Secret</span>
                        <KeyReveal
                          key={webhook.secret}
                          value={webhook.secret}
                          defaultRevealed
                          aria-label="webhook secret"
                          onCopy={() => toast.success('Copied webhook secret')}
                          size="compact"
                          className="flex-1"
                        />
                      </div>
                    </div>
                    <Button
                      type="button"
                      variant="tertiary"
                      size="compact"
                      leadingIcon={RefreshCw}
                      loading={webhookLoading}
                      className="text-fail hover:text-fail"
                      onClick={() =>
                        setConfirmState({
                          title: 'Rotate Deploy Webhook Secret',
                          description:
                            'Generates a new signing secret immediately. Existing CI pipelines or Git webhooks using the old secret will be rejected until updated.',
                          target: app.name,
                          confirmLabel: 'Rotate Secret',
                          tone: 'warning',
                          action: handleRotateWebhook,
                        })
                      }
                    >
                      Rotate Secret
                    </Button>
                  </div>
                ) : (
                  <p className="text-caption leading-relaxed text-muted-foreground">
                    HMAC-SHA256 signed POST trigger for CI pipelines and Git webhooks. Secret is
                    hidden until revealed.
                  </p>
                )}
              </Panel>
              )}

              {canAdmin && (
              <Panel tone="danger" flush>
                <div className="flex flex-wrap items-center justify-between gap-4 px-4 py-3.5">
                  <div className="min-w-0">
                    <div className="text-body font-medium text-fail">Delete Application</div>
                    <p className="mt-0.5 text-caption leading-relaxed text-muted-foreground">
                      {isSpaApp
                        ? `Permanently deletes ${app.name}, its static releases, deployments, domains, and environment variables.`
                        : `Permanently stops containers and deletes ${app.name}, its volumes, deployments, domains, and environment variables.`}
                    </p>
                  </div>
                  <Button
                    type="button"
                    variant="destructive"
                    size="compact"
                    leadingIcon={Trash2}
                    disabled={savingSettings}
                    onClick={() =>
                      setConfirmState({
                        title: 'Delete Application',
                        description: isSpaApp
                          ? 'This permanently removes all static releases, deployments, environment variables, and domains for this app. This cannot be undone.'
                          : 'This permanently stops containers and deletes all volumes, deployments, environment variables, and domains for this app. This cannot be undone.',
                        target: app.name,
                        requireTypedTarget: true,
                        confirmLabel: 'Delete App',
                        tone: 'danger',
                        action: handleDeleteApp,
                      })
                    }
                  >
                    Delete App
                  </Button>
                </div>
              </Panel>
              )}
            </div>
          )}
        </div>

        <ConfirmDialog
          open={confirmOpen}
          onOpenChange={setConfirmOpen}
          title={confirmState?.title ?? ''}
          description={confirmState?.description ?? ''}
          target={confirmState?.target}
          requireTypedTarget={confirmState?.requireTypedTarget}
          confirmLabel={confirmState?.confirmLabel}
          tone={confirmState?.tone}
          onConfirm={async () => {
            await confirmState?.action()
          }}
        />
      </div>
    )
  }

  const projectTabs = [
    { id: 'all', label: `All (${primaryApps.length})` },
    ...projects.map((p) => ({ id: p.id, label: `${p.name} (${p.app_count})` })),
  ]
  const selectedProjectIdx = Math.max(
    0,
    projectTabs.findIndex((t) => t.id === projectFilter),
  )

  return (
    <Page
      title="Apps"
      description={
        primaryApps.length > 0 ? (
          <span className="tabular-nums">
            {runningPrimaryCount}/{primaryApps.length} running · {projects.length}{' '}
            {projects.length === 1 ? 'project' : 'projects'}
          </span>
        ) : undefined
      }
      actions={
        canDeploy ? (
          <>
            <Button
              type="button"
              variant="tertiary"
              leadingIcon={FolderPlus}
              onClick={() => setNewProjectOpen((v) => !v)}
            >
              New Project
            </Button>
            <Button type="button" variant="primary" leadingIcon={Rocket} onClick={onDeployNew}>
              Deploy App
            </Button>
          </>
        ) : undefined
      }
    >
      {newProjectOpen && (
        <Panel>
          <form onSubmit={handleCreateProject} className="flex flex-wrap items-center gap-2.5">
            <Input
              type="text"
              required
              value={newProjectName}
              onChange={(e) => setNewProjectName(e.target.value)}
              placeholder="Project name (e.g. Production, Homelab)"
              className="w-64"
              autoFocus
            />
            <Input
              type="text"
              value={newProjectDesc}
              onChange={(e) => setNewProjectDesc(e.target.value)}
              placeholder="Description (optional)"
              className="min-w-[200px] flex-1"
            />
            <Button
              type="submit"
              variant="primary"
              leadingIcon={Plus}
              loading={creatingProject}
              disabled={!newProjectName.trim()}
            >
              Create Project
            </Button>
            <Button
              type="button"
              variant="ghost"
              size="icon"
              onClick={() => setNewProjectOpen(false)}
              aria-label="Close new project form"
            >
              <X />
            </Button>
          </form>
        </Panel>
      )}

      {/* Fluid Project Filter Tabs + Edit/Delete Project + Search */}
      {(projects.length > 0 || apps.length > 0) && (
        <div className="flex flex-wrap items-center justify-between gap-3 border-b border-border/80 pb-3">
          <div className="flex min-w-0 flex-wrap items-center gap-2">
            {projectTabs.length > 1 ? (
              <div className="max-w-full overflow-x-auto scrollbar-hide">
                <Tabs
                  size="compact"
                  aria-label="Filter by project"
                  selectedIndex={selectedProjectIdx}
                  onSelect={(idx) => {
                    const target = projectTabs[idx]
                    if (target) setProjectFilter(target.id)
                  }}
                >
                  {projectTabs.map((t, idx) => (
                    <TabsItem key={t.id} index={idx} label={t.label} />
                  ))}
                </Tabs>
              </div>
            ) : (
              <span className="text-body text-muted-foreground tabular-nums">
                {primaryApps.length} {primaryApps.length === 1 ? 'app' : 'apps'}
              </span>
            )}
            {selectedProject && (canDeploy || canAdmin) && (
              <div className="flex items-center gap-1">
                {canDeploy && (
                  <Button
                    type="button"
                    variant="ghost"
                    size="compact"
                    leadingIcon={Pencil}
                    onClick={() => setEditingProject(selectedProject)}
                  >
                    Edit
                  </Button>
                )}
                {canAdmin && (
                  <Button
                    type="button"
                    variant="ghost"
                    size="compact"
                    leadingIcon={Trash2}
                    onClick={() => setDeletingProject(selectedProject)}
                    className="text-muted-foreground hover:text-fail"
                  >
                    Delete
                  </Button>
                )}
              </div>
            )}
          </div>
          <SearchInput
            value={appSearch}
            onChange={setAppSearch}
            placeholder="Filter apps or domains…"
            className="w-full sm:w-64"
          />
        </div>
      )}

      {filteredApps.length === 0 ? (
        primaryApps.length > 0 ? (
          <EmptyState
            icon={Search}
            title="No matching apps"
            action={
              <Button
                type="button"
                variant="secondary"
                onClick={() => {
                  setAppSearch('')
                  setProjectFilter('all')
                }}
              >
                Clear filters
              </Button>
            }
          >
            Try a different search query or switch back to all projects.
          </EmptyState>
        ) : (
          <EmptyState
            icon={Rocket}
            title="No apps deployed"
            action={
              canDeploy ? (
                <Button type="button" variant="primary" leadingIcon={Plus} onClick={onDeployNew}>
                  Deploy App
                </Button>
              ) : undefined
            }
          >
            {canDeploy
              ? 'Deploy a local folder, GitHub repository, or container image.'
              : 'Ask a developer or admin to deploy an application.'}
          </EmptyState>
        )
      ) : (
        <Panel flush>
          <ul className="divide-y divide-border/80">
            {filteredApps.map((app) => {
              const primaryDomain = app.domains[0]
              const isSpa = app.build_type === 'spa' || app.service_kind === 'static'
              return (
                <li
                  key={app.id}
                  className="group flex items-center justify-between gap-3 px-5 py-3.5 transition-colors duration-80 hover:bg-hover"
                >
                  <button
                    type="button"
                    onClick={() => {
                      onSelectApp(app.id)
                      onSelectTab(app.build_type === 'compose' ? 'services' : 'deployments')
                    }}
                    className="flex min-w-0 flex-1 flex-col items-start gap-0.5 text-left outline-none focus-visible:underline"
                  >
                    <div className="flex max-w-full items-center gap-2">
                      <span className="truncate text-subtitle font-medium text-foreground group-hover:text-primary transition-colors">
                        {app.name}
                      </span>
                      <Status
                        tone={statusTone(app.sleeping ? 'stopped' : app.status)}
                        size="compact"
                        variant="dot"
                      >
                        {app.sleeping ? 'sleeping' : app.status}
                      </Status>
                    </div>

                    <div className="flex max-w-full flex-wrap items-center gap-x-2 gap-y-0.5 text-caption text-muted-foreground tabular-nums">
                      <span>{app.project_name}</span>
                      <span>·</span>
                      <span>{isCatalogStack(app) ? 'Catalog' : app.source_kind === 'local' ? 'local (hoplet up)' : app.source_kind}</span>
                      {!isSpa && (
                        <>
                          <span>·</span>
                          <span className="font-mono">:{app.port}</span>
                        </>
                      )}
                      {app.git_branch && (
                        <>
                          <span>·</span>
                          <span className="truncate font-mono">{app.git_branch}</span>
                        </>
                      )}
                    </div>

                    {app.last_crash?.reason && (
                      <div className="mt-0.5 flex max-w-full items-center gap-1.5 text-caption text-fail">
                        <AlertTriangle className="size-3.5 shrink-0" />
                        <span className="truncate font-mono">{app.last_crash.reason}</span>
                      </div>
                    )}
                  </button>

                  <div className="flex shrink-0 items-center gap-1.5">
                    {canDeploy && (
                      app.source_kind === 'local' && !isCatalogStack(app) ? (
                        <Button
                          type="button"
                          variant="tertiary"
                          size="compact"
                          leadingIcon={FolderGit2}
                          onClick={() => {
                            onSelectApp(app.id)
                            onSelectTab('local-git')
                          }}
                        >
                          Local
                        </Button>
                      ) : (
                        <Button
                          type="button"
                          variant="tertiary"
                          size="compact"
                          leadingIcon={Play}
                          loading={busyActionId === `${app.id}:deploy`}
                          disabled={busyActionId !== null || app.status === 'deploying' || app.status === 'building'}
                          onClick={() => void runAction(app.id, app.name, 'deploy')}
                        >
                          Deploy
                        </Button>
                      )
                    )}
                    <Button
                      type="button"
                      variant="ghost"
                      size="compact"
                      leadingIcon={ScrollText}
                      onClick={() => {
                        onSelectApp(app.id)
                        onSelectTab('logs')
                      }}
                    >
                      Logs
                    </Button>
                    <DropdownMenu>
                      <DropdownTrigger
                        render={
                          <Button
                            type="button"
                            variant="ghost"
                            size="icon-compact"
                            aria-label={`More actions for ${app.name}`}
                          />
                        }
                      >
                        <Ellipsis className="size-4" strokeWidth={1.75} />
                      </DropdownTrigger>
                      <DropdownContent align="end" className="w-48">
                        <MenuItem
                          index={0}
                          icon={ChevronRight}
                          label="Open details"
                          onSelect={() => {
                            onSelectApp(app.id)
                            onSelectTab(app.build_type === 'compose' ? 'services' : 'deployments')
                          }}
                        />
                        {primaryDomain && (() => {
                          const openUrl = app.primary_url ?? domainToUrl(primaryDomain)
                          return (
                            <MenuItem
                              index={1}
                              icon={ExternalLink}
                              label={`Open ${primaryDomain}`}
                              onSelect={() => void desktopApi.openExternalUrl(openUrl)}
                            />
                          )
                        })()}
                        {canDeploy && !isSpa && app.status === 'running' && !app.sleeping && (
                          <>
                            <DropdownSeparator />
                            <MenuItem
                              index={primaryDomain ? 2 : 1}
                              icon={Terminal}
                              label="Open shell"
                              onSelect={() => {
                                setAutoOpenTermSession(true)
                                onSelectApp(app.id)
                                onSelectTab('terminal')
                              }}
                            />
                          </>
                        )}
                      </DropdownContent>
                    </DropdownMenu>
                    <Button
                      type="button"
                      variant="ghost"
                      size="icon-compact"
                      aria-label={`Open ${app.name}`}
                      onClick={() => {
                        onSelectApp(app.id)
                        onSelectTab(app.build_type === 'compose' ? 'services' : 'deployments')
                      }}
                      className="text-muted-foreground/60 transition-transform duration-100 group-hover:translate-x-0.5 group-hover:text-foreground"
                    >
                      <ChevronRight />
                    </Button>
                  </div>
                </li>
              )
            })}
          </ul>
        </Panel>
      )}

      <EditProjectDialog
        serverId={serverId}
        project={editingProject}
        onClose={() => setEditingProject(null)}
        onSaved={() => onRefreshServer()}
      />

      <DeleteProjectDialog
        serverId={serverId}
        project={deletingProject}
        allProjects={projects}
        databases={databases}
        onClose={() => setDeletingProject(null)}
        onDeleted={(deletedId) => {
          if (projectFilter === deletedId) setProjectFilter('all')
          onRefreshServer()
        }}
      />
    </Page>
  )
}
