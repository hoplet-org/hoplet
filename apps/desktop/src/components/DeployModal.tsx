import { useQuery, useQueryClient } from '@tanstack/react-query'
import { open as openDialog } from '@tauri-apps/plugin-dialog'
import {
  ArrowLeft,
  ArrowRight,
  Check,
  ChevronDown,
  ChevronRight,
  Cloud,
  Cpu,
  ExternalLink,
  FolderGit2,
  GitBranch,
  Globe,
  Hammer,
  HardDrive,
  Link2,
  Lock,
  Package,
  Plus,
  RefreshCw,
  Rocket,
  ShieldCheck,
  SlidersHorizontal,
  Square,
  X,
} from 'lucide-react'
import { useEffect, useMemo, useRef, useState, type FormEvent, type KeyboardEvent } from 'react'
import { toast } from 'sonner'
import { GithubConnectPanel } from './GithubConnectPanel'
import { LocalBuildLogPanel } from './LocalBuildLogPanel'
import { SearchInput } from './SearchInput'
import { SegmentedControl } from './SegmentedControl'
import { Badge } from '@rig/ui/badge'
import { Banner, BannerDescription, BannerTitle } from '@rig/ui/banner'
import { Button } from '@rig/ui/button'
import { Checkbox } from '@rig/ui/checkbox'
import {
  Combobox,
  ComboboxContent,
  ComboboxEmpty,
  ComboboxInput,
  ComboboxItem,
  ComboboxList,
} from '@rig/ui/combobox'
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from '@rig/ui/dialog'
import { Field, FieldDescription, FieldLabel } from '@rig/ui/field'
import { Input } from '@rig/ui/input'
import { Select, SelectContent, SelectItem, SelectTrigger } from '@rig/ui/select'
import { suggestAppName } from '@/lib/format'
import { desktopApi } from '@/lib/ipc'
import {
  cancelLocalBuildJob,
  loadExtraScanRoots,
  normalizeGitUrl,
  setLinkedAppFolder,
  stageLabel,
  startLocalDeployJob,
  useLocalBuildJobs,
} from '@/lib/localBuilds'
import type {
  App,
  BuildType,
  DetectReport,
  GithubRepo,
  Project,
  SourceKind,
} from '@/lib/types'
import { cn } from '@rig/ui/lib/utils'

interface DeployModalProps {
  open: boolean
  serverId: string
  serverUrl?: string
  projects: Project[]
  initialLocalPath?: string | null
  initialName?: string | null
  initialBuildLocally?: boolean
  onClose: () => void
  onDeployed: (app: App, initialTab?: 'deployments' | 'local-git') => void
}

type DeploySourceMode = 'github' | 'local' | 'image' | 'git-url'
type WizardStep = 0 | 1

const STEPS: { id: WizardStep; label: string }[] = [
  { id: 0, label: 'Source' },
  { id: 1, label: 'Configure & Deploy' },
]

const SOURCE_CARDS: {
  id: DeploySourceMode
  label: string
  hint: string
  icon: typeof GitBranch
}[] = [
  {
    id: 'github',
    label: 'GitHub',
    hint: 'Pick a repo with deploy-on-push',
    icon: GitBranch,
  },
  {
    id: 'local',
    label: 'Local Folder',
    hint: 'Build locally or upload from disk',
    icon: FolderGit2,
  },
  {
    id: 'image',
    label: 'Docker Image',
    hint: 'Pull a prebuilt registry image',
    icon: Package,
  },
  {
    id: 'git-url',
    label: 'Git URL',
    hint: 'Any public HTTPS Git repository',
    icon: Link2,
  },
]

const MEMORY_PRESETS = [256, 512, 1024, 2048]

const BUILD_TYPE_OPTIONS: { id: BuildType; label: string; hint: string }[] = [
  { id: 'auto', label: 'Auto-detect', hint: 'Dockerfile if present, else Railpack' },
  { id: 'dockerfile', label: 'Dockerfile', hint: 'Build from a Dockerfile path' },
  { id: 'compose', label: 'Docker Compose', hint: 'Multi-service compose stack' },
  { id: 'railpack', label: 'Railpack', hint: 'Zero-config buildpacks' },
  { id: 'spa', label: 'Static / SPA', hint: 'Serve static build via Caddy (0 MB RAM)' },
]

/** Prevents Enter inside a Combobox input from prematurely advancing/submitting the form. */
function keepComboboxEnter(e: KeyboardEvent<HTMLFormElement>) {
  if (e.key !== 'Enter') return
  const target = e.target as HTMLElement | null
  if (target?.getAttribute('role') === 'combobox') {
    e.preventDefault()
  }
}

function defaultPortForImage(rawImage: string): number {
  const base = rawImage.trim().toLowerCase().split('/').pop()?.split(':')[0] ?? ''
  if (base === 'nginx' || base === 'caddy' || base === 'httpd' || base === 'apache' || base === 'traefik') {
    return 80
  }
  return 3000
}

export function DeployModal({
  open,
  serverId,
  serverUrl,
  projects,
  initialLocalPath,
  initialName,
  initialBuildLocally = false,
  onClose,
  onDeployed,
}: DeployModalProps) {
  const qc = useQueryClient()
  const [step, setStep] = useState<WizardStep>(0)
  const [sourceMode, setSourceMode] = useState<DeploySourceMode>('github')
  const [projectId, setProjectId] = useState<string>(projects[0]?.id ?? '__new__')
  const [newProjectName, setNewProjectName] = useState('Default')
  const [appName, setAppName] = useState('')
  const [nameTouched, setNameTouched] = useState(false)
  const [port, setPort] = useState(3000)
  const [portTouched, setPortTouched] = useState(false)
  const [healthPath, setHealthPath] = useState('')
  const [deployNow, setDeployNow] = useState(true)
  const [memoryMb, setMemoryMb] = useState(512)
  const [cpuCores, setCpuCores] = useState('')
  const [volumes, setVolumes] = useState<string[]>([])
  const [volumeInput, setVolumeInput] = useState('')
  const [buildType, setBuildType] = useState<BuildType>('auto')
  const [buildTypeTouched, setBuildTypeTouched] = useState(false)
  const [dockerfilePath, setDockerfilePath] = useState('Dockerfile')
  const [composePath, setComposePath] = useState('docker-compose.yml')
  const [composeService, setComposeService] = useState('')
  const [staticOutput, setStaticOutput] = useState('dist')
  const [spaFallback, setSpaFallback] = useState(true)

  // Progressive disclosure toggles
  const [showBuildOverrides, setShowBuildOverrides] = useState(false)
  const [showResources, setShowResources] = useState(false)

  // GitHub connected account state
  const [selectedRepo, setSelectedRepo] = useState<GithubRepo | null>(null)
  const [githubBranch, setGithubBranch] = useState('')
  const [autoDeploy, setAutoDeploy] = useState(true)

  // Manual image / Git URL state
  const [image, setImage] = useState('nginx:alpine')
  const [gitUrl, setGitUrl] = useState('')
  const [gitBranch, setGitBranch] = useState('main')

  // Local folder / direct binary state
  const [localKind, setLocalKind] = useState<'folder' | 'binary'>('folder')
  const [localPath, setLocalPath] = useState('')
  const [repoSearch, setRepoSearch] = useState('')
  const [detectReport, setDetectReport] = useState<DetectReport | null>(null)
  const [detecting, setDetecting] = useState(false)
  const [buildCmd, setBuildCmd] = useState('')
  const [startCmd, setStartCmd] = useState('')
  const [releaseCmd, setReleaseCmd] = useState('')
  const [buildLocally, setBuildLocally] = useState(initialBuildLocally)
  const [buildLocallyTouched, setBuildLocallyTouched] = useState(false)
  const [gitLocalSource, setGitLocalSource] = useState<'clone' | 'local-clone'>('clone')
  const [createdApp, setCreatedApp] = useState<App | null>(null)
  const [activeJobId, setActiveJobId] = useState<string | null>(null)
  const defaultProjectIdRef = useRef<string>(projects[0]?.id ?? '__new__')
  defaultProjectIdRef.current = projects[0]?.id ?? '__new__'

  const [creatingApp, setCreatingApp] = useState(false)
  const [error, setError] = useState<string | null>(null)

  const allLocalJobs = useLocalBuildJobs()
  const activeJob = useMemo(
    () => (activeJobId ? allLocalJobs.find((j) => j.id === activeJobId) ?? null : null),
    [activeJobId, allLocalJobs],
  )
  const busy = creatingApp || activeJob?.status === 'running'
  const isLocalBinary = sourceMode === 'local' && localKind === 'binary'

  const supportsLocalBuild =
    sourceMode !== 'image' && !isLocalBinary && buildType !== 'compose' && buildType !== 'spa'

  const extraRoots = useMemo(() => loadExtraScanRoots(), [open])

  // Lazily discover local repos & local Docker/Railpack env when needed (Local mode on any step,
  // or GitHub / Git URL mode once entering Step 2), cached for 60s via TanStack Query.
  const localReposQuery = useQuery({
    queryKey: ['desktop', 'local-repos', ...extraRoots],
    queryFn: () => desktopApi.discoverLocalRepos(extraRoots.length > 0 ? extraRoots : undefined),
    enabled: open && (sourceMode === 'local' || (supportsLocalBuild && step >= 1)),
    staleTime: 60_000,
  })
  const localBuildEnvQuery = useQuery({
    queryKey: ['desktop', 'local-build-env'],
    queryFn: () => desktopApi.checkLocalBuildEnv(),
    enabled: open && (sourceMode === 'local' || (supportsLocalBuild && step >= 1)),
    staleTime: 60_000,
  })
  const localRepos = localReposQuery.data ?? []
  const scanning = localReposQuery.isFetching
  const localBuildEnv = localBuildEnvQuery.data ?? null

  const githubStatusQuery = useQuery({
    queryKey: ['desktop', serverId, 'github-status'],
    queryFn: () => desktopApi.getGithubStatus(serverId),
    enabled: open && sourceMode === 'github',
  })

  const ghApp = githubStatusQuery.data?.app ?? null

  const githubReposQuery = useQuery({
    queryKey: ['desktop', serverId, 'github-repos'],
    queryFn: () => desktopApi.listGithubRepos(serverId),
    enabled: open && sourceMode === 'github' && Boolean(ghApp),
  })

  const [repoOwner, repoName] = selectedRepo ? selectedRepo.full_name.split('/') : ['', '']

  const githubBranchesQuery = useQuery({
    queryKey: ['desktop', serverId, 'github-branches', selectedRepo?.full_name],
    queryFn: () => desktopApi.listGithubBranches(serverId, repoOwner, repoName),
    enabled: open && sourceMode === 'github' && Boolean(repoOwner && repoName),
  })

  useEffect(() => {
    if (!open) return
    setError(null)
    setProjectId(defaultProjectIdRef.current)
    setNewProjectName('Default')
    setSelectedRepo(null)
    setGithubBranch('')
    setAutoDeploy(true)
    setPort(3000)
    setPortTouched(false)
    setHealthPath('')
    setDeployNow(true)
    setMemoryMb(512)
    setCpuCores('')
    setVolumes([])
    setVolumeInput('')
    setBuildType('auto')
    setBuildTypeTouched(false)
    setDockerfilePath('Dockerfile')
    setComposePath('docker-compose.yml')
    setComposeService('')
    setStaticOutput('dist')
    setSpaFallback(true)
    setImage('nginx:alpine')
    setGitUrl('')
    setGitBranch('main')
    setRepoSearch('')
    setDetectReport(null)
    setDetecting(false)
    setBuildCmd('')
    setStartCmd('')
    setReleaseCmd('')
    setNameTouched(false)
    setCreatedApp(null)
    setActiveJobId(null)
    setCreatingApp(false)
    setShowBuildOverrides(false)
    setShowResources(false)
    setLocalKind('folder')
    setBuildLocally(Boolean(initialBuildLocally))
    setBuildLocallyTouched(Boolean(initialBuildLocally))
    setGitLocalSource('clone')
    if (initialLocalPath) {
      setSourceMode('local')
      setLocalPath(initialLocalPath)
      const folderName = suggestAppName(initialName || initialLocalPath) || 'my-app'
      setAppName(folderName)
      setStep(1)
    } else {
      setSourceMode('github')
      setLocalPath('')
      setAppName('')
      setStep(0)
    }
  }, [initialBuildLocally, initialLocalPath, initialName, open])

  useEffect(() => {
    if (!open || sourceMode !== 'local' || localKind !== 'folder' || !localPath.trim()) {
      setDetectReport(null)
      setDetecting(false)
      return
    }
    let cancelled = false
    setDetecting(true)
    void desktopApi
      .detectLocalFolder(localPath.trim())
      .then((rep) => {
        if (cancelled) return
        setDetectReport(rep)
        if (rep.port > 0) setPort(rep.port)
        setBuildCmd(rep.build_cmd ?? '')
        setStartCmd(rep.start_cmd ?? '')
        setReleaseCmd(rep.release_cmd ?? '')
        setDockerfilePath(rep.has_dockerfile ? 'Dockerfile' : '')
        if (rep.compose_file) setComposePath(rep.compose_file)
        if (rep.static_output) setStaticOutput(rep.static_output)
        setSpaFallback(rep.spa ?? true)
        if (!buildTypeTouched && rep.recommended_build_type) {
          setBuildType(rep.recommended_build_type)
        }
      })
      .catch(() => {
        if (!cancelled) setDetectReport(null)
      })
      .finally(() => {
        if (!cancelled) setDetecting(false)
      })
    return () => {
      cancelled = true
    }
  }, [open, sourceMode, localPath])

  const filteredLocalRepos = useMemo(() => {
    const q = repoSearch.trim().toLowerCase()
    if (!q) return localRepos
    return localRepos.filter(
      (r) =>
        r.name.toLowerCase().includes(q) ||
        r.path.toLowerCase().includes(q) ||
        r.stacks.some((s) => s.toLowerCase().includes(q)),
    )
  }, [repoSearch, localRepos])

  const githubRepoItems = useMemo(
    () =>
      (githubReposQuery.data ?? []).map((r) => ({
        value: r.full_name,
        label: r.full_name,
        repo: r,
      })),
    [githubReposQuery.data],
  )

  const githubBranchItems = useMemo(
    () =>
      (githubBranchesQuery.data ?? []).map((b) => ({
        value: b.name,
        label: b.name,
        branch: b,
      })),
    [githubBranchesQuery.data],
  )

  const selectedGitUrl =
    sourceMode === 'github'
      ? (selectedRepo?.clone_url ?? '')
      : sourceMode === 'git-url'
        ? gitUrl.trim()
        : ''

  const matchedLocalClone = useMemo(() => {
    if (sourceMode !== 'github' && sourceMode !== 'git-url') return null
    const want = normalizeGitUrl(selectedGitUrl)
    if (!want) return null
    return localRepos.find((r) => normalizeGitUrl(r.remote_url) === want) ?? null
  }, [sourceMode, selectedGitUrl, localRepos])

  // Auto-prefer an existing local clone when one is found on disk for a Git repo (zero clone time!).
  useEffect(() => {
    if (matchedLocalClone) {
      setGitLocalSource('local-clone')
    } else {
      setGitLocalSource('clone')
    }
  }, [matchedLocalClone?.path])

  const canBuildLocally = Boolean(
    localBuildEnv?.engine &&
      (Boolean(dockerfilePath.trim()) ||
        detectReport?.has_dockerfile ||
        matchedLocalClone?.has_dockerfile ||
        (localBuildEnv.has_buildx &&
          (localBuildEnv.has_railpack || localBuildEnv.can_auto_fetch_railpack))),
  )

  // Match CLI `rig up` default: prefer local build on local folders when local Docker/Podman
  // is capable, unless the user explicitly toggled Build on Server.
  useEffect(() => {
    if (!open || buildLocallyTouched) return
    if (sourceMode === 'local' && localKind === 'folder' && canBuildLocally) {
      setBuildLocally(true)
    }
  }, [open, buildLocallyTouched, sourceMode, localKind, canBuildLocally])

  const effectiveBuildLocally = supportsLocalBuild && buildLocally && canBuildLocally

  const sourceValid = useMemo(() => {
    if (sourceMode === 'github') return Boolean(ghApp && selectedRepo)
    if (sourceMode === 'local') return Boolean(localPath.trim())
    if (sourceMode === 'image') return Boolean(image.trim())
    return Boolean(gitUrl.trim())
  }, [sourceMode, ghApp, selectedRepo, localPath, image, gitUrl])

  const configValid = useMemo(() => {
    if (!appName.trim()) return false
    if (projectId === '__new__' && !newProjectName.trim()) return false
    return true
  }, [appName, projectId, newProjectName])

  const sourceSummaryLabel = useMemo(() => {
    if (sourceMode === 'github') {
      const b = githubBranch.trim() || selectedRepo?.default_branch
      return selectedRepo ? `${selectedRepo.full_name}${b ? ` (${b})` : ''}` : 'GitHub repository'
    }
    if (sourceMode === 'local') return localPath.trim() || 'Local folder'
    if (sourceMode === 'image') return image.trim() || 'Docker image'
    return `${gitUrl.trim()}${gitBranch.trim() ? ` (${gitBranch.trim()})` : ''}`
  }, [sourceMode, selectedRepo, githubBranch, localPath, image, gitUrl, gitBranch])

  function autoFillName(raw: string) {
    if (!nameTouched) {
      const suggested = suggestAppName(raw)
      if (suggested) setAppName(suggested)
    }
  }

  async function pickFolder() {
    const selected = await openDialog({
      directory: localKind === 'folder',
      multiple: false,
      title:
        localKind === 'binary'
          ? 'Select pre-compiled Linux ELF binary to deploy'
          : 'Select local project folder to deploy',
    })
    if (typeof selected === 'string') {
      setLocalPath(selected)
      autoFillName(selected)
    }
  }

  function validateSource(): string | null {
    if (sourceMode === 'github' && !selectedRepo) {
      return 'Choose a repository from your connected GitHub account'
    }
    if (sourceMode === 'local' && !localPath.trim()) {
      return 'Choose or enter a local folder to deploy'
    }
    if (sourceMode === 'image' && !image.trim()) {
      return 'Enter a Docker image (e.g. nginx:alpine)'
    }
    if (sourceMode === 'git-url' && !gitUrl.trim()) {
      return 'Enter a Git repository URL'
    }
    return null
  }

  function validateDeploy(): string | null {
    const srcErr = validateSource()
    if (srcErr) return srcErr
    if (!appName.trim()) return 'Enter an app name'
    if (projectId === '__new__' && !newProjectName.trim()) return 'Enter a project name'
    return null
  }

  function goToStep(next: WizardStep) {
    if (busy) return
    if (next > step) {
      const err = validateSource()
      if (err) {
        setError(err)
        return
      }
    }
    setError(null)
    setStep(next)
  }

  async function runDeploy() {
    if (busy) return
    const err = validateDeploy()
    if (err) {
      setError(err)
      return
    }
    setError(null)
    setCreatingApp(true)
    try {
      let created = createdApp
      if (!created) {
        let targetProjectId = projectId
        if (targetProjectId === '__new__') {
          const proj = await desktopApi.createProject(
            serverId,
            newProjectName.trim() || 'Default',
            '',
          )
          targetProjectId = proj.id
          setProjectId(proj.id)
          void qc.invalidateQueries({ queryKey: ['desktop', 'snapshot', serverId] })
        }

        const apiSourceKind: SourceKind =
          sourceMode === 'github' || sourceMode === 'git-url' ? 'git' : sourceMode

        const resolvedGitUrl =
          sourceMode === 'github'
            ? (selectedRepo?.clone_url ?? null)
            : sourceMode === 'git-url'
              ? gitUrl.trim()
              : null

        const resolvedGitBranch =
          sourceMode === 'github'
            ? githubBranch.trim() || selectedRepo?.default_branch || null
            : sourceMode === 'git-url'
              ? gitBranch.trim() || 'main'
              : null

        const parsedCpu = cpuCores.trim() ? Number(cpuCores) : NaN
        const cpuMillis =
          Number.isFinite(parsedCpu) && parsedCpu > 0 ? Math.round(parsedCpu * 1000) : null

        // Local OCI image builds produce a container image, so always deploy as a container service.
        const effectiveBuildType: BuildType = sourceMode === 'image' ? 'auto' : buildType
        const isStatic =
          !effectiveBuildLocally &&
          (effectiveBuildType === 'spa' ||
            (effectiveBuildType === 'auto' && detectReport?.kind === 'static'))
        const isCompose = effectiveBuildType === 'compose'
        created = await desktopApi.createApp(serverId, {
          project_id: targetProjectId,
          name: appName.trim(),
          source_kind: apiSourceKind,
          build_type: sourceMode === 'image' ? undefined : effectiveBuildType,
          image: sourceMode === 'image' ? image.trim() : null,
          git_url: resolvedGitUrl,
          git_branch: resolvedGitBranch,
          dockerfile_path:
            sourceMode === 'image'
              ? null
              : effectiveBuildType === 'dockerfile'
                ? dockerfilePath.trim() || 'Dockerfile'
                : 'Dockerfile',
          compose_path: isCompose ? composePath.trim() || 'docker-compose.yml' : null,
          compose_service: isCompose ? composeService.trim() || null : null,
          port: isStatic ? 80 : Number(port) || 3000,
          memory_mb: isStatic ? undefined : Number(memoryMb) || 512,
          cpu_millis: isStatic ? undefined : cpuMillis,
          volumes: isStatic || isCompose ? undefined : volumes.length > 0 ? volumes : undefined,
          framework:
            detectReport && detectReport.framework_id !== 'unknown'
              ? detectReport.framework_id
              : undefined,
          service_kind: isStatic ? 'static' : 'server',
          build_cmd: buildCmd.trim() || undefined,
          start_cmd: isStatic || isCompose ? undefined : startCmd.trim() || undefined,
          release_cmd: isStatic || isCompose ? undefined : releaseCmd.trim() || undefined,
          static_site: isStatic
            ? {
                output: staticOutput.trim() || detectReport?.static_output || 'dist',
                spa: spaFallback,
              }
            : undefined,
          health_path: isStatic
            ? undefined
            : healthPath.trim() || detectReport?.health.path || undefined,
          health_grace_secs:
            !isStatic && detectReport && detectReport.health.grace_secs > 0
              ? detectReport.health.grace_secs
              : undefined,
        })

        if (sourceMode === 'github' && autoDeploy) {
          created = await desktopApi
            .updateApp(serverId, created.id, { auto_deploy: true })
            .catch(() => created!)
        }

        setCreatedApp(created)
        void qc.invalidateQueries({ queryKey: ['desktop', 'snapshot', serverId] })
      }

      if (sourceMode === 'local' || effectiveBuildLocally) {
        const useExistingLocalClone =
          sourceMode !== 'local' && gitLocalSource === 'local-clone' && Boolean(matchedLocalClone)
        const resolvedLocalPath =
          sourceMode === 'local'
            ? localPath.trim()
            : useExistingLocalClone
              ? matchedLocalClone!.path
              : undefined
        const resolvedGitForClone =
          sourceMode === 'github'
            ? (selectedRepo?.clone_url ?? undefined)
            : sourceMode === 'git-url'
              ? gitUrl.trim() || undefined
              : undefined
        const resolvedBranchForClone =
          sourceMode === 'github'
            ? githubBranch.trim() || selectedRepo?.default_branch || undefined
            : sourceMode === 'git-url'
              ? gitBranch.trim() || 'main'
              : undefined

        if (resolvedLocalPath) {
          setLinkedAppFolder(serverId, created.id, resolvedLocalPath)
        }
        const { job, promise } = startLocalDeployJob(
          isLocalBinary
            ? {
                serverId,
                appId: created.id,
                appName: created.name,
                binaryPath: localPath.trim(),
                binaryPort: Number(port) || 3000,
                mode: 'binary',
                targetKind: 'main',
                onComplete: () => {
                  void qc.invalidateQueries({ queryKey: ['desktop', 'snapshot', serverId] })
                  void qc.invalidateQueries({ queryKey: ['desktop', serverId, 'app', created!.id] })
                },
              }
            : {
                serverId,
                appId: created.id,
                appName: created.name,
                repoPath: resolvedLocalPath,
                gitUrl: resolvedLocalPath ? undefined : resolvedGitForClone,
                gitBranch: resolvedBranchForClone ?? null,
                dockerfilePath: dockerfilePath.trim() || undefined,
                mode: effectiveBuildLocally ? 'local' : 'remote',
                targetKind: 'main',
                onComplete: () => {
                  void qc.invalidateQueries({ queryKey: ['desktop', 'snapshot', serverId] })
                  void qc.invalidateQueries({ queryKey: ['desktop', serverId, 'app', created!.id] })
                },
              },
        )
        setActiveJobId(job.id)
        setCreatingApp(false)

        const finished = await promise
        if (finished.status === 'succeeded') {
          // Hand off to the app view; logs stay persisted in LocalBuildStore!
          onDeployed(created, 'deployments')
          onClose()
        }
        return
      }

      if (!deployNow) {
        toast.success(`Created ${created.name}. Deploy it when you are ready`)
        onDeployed(created, 'deployments')
        onClose()
        return
      }

      await desktopApi.appAction(serverId, created.id, 'deploy')
      toast.success(`Created & deploying ${created.name}`)
      onDeployed(created, 'deployments')
      onClose()
    } catch (e) {
      setError(String(e))
    } finally {
      setCreatingApp(false)
    }
  }

  function handleSubmit(e: FormEvent) {
    e.preventDefault()
    if (busy) return
    if (step === 0) {
      goToStep(1)
      return
    }
    void runDeploy()
  }

  return (
    <Dialog
      open={open}
      dismissible={!busy}
      onOpenChange={(next) => {
        if (!next && !busy) {
          void desktopApi.cancelGithubConnect()
          onClose()
        }
      }}
    >
      <DialogContent
        size="xl"
        showCloseButton={!busy}
        className="flex max-h-[88vh] max-w-2xl flex-col overflow-hidden p-0"
      >
        {/* Header + Stepper */}
        <DialogHeader className="mb-0 shrink-0 space-y-3 border-b border-border/80 px-6 py-4 pr-12">
          <div>
            <DialogTitle className="flex items-center gap-2.5">
              <Rocket className="size-4.5 text-primary" />
              Deploy New Application
            </DialogTitle>
            <DialogDescription className="mt-0.5">
              {step === 0 && 'Choose where your code or container image comes from.'}
              {step === 1 && 'Configure app details, build strategy, and optional resources.'}
            </DialogDescription>
          </div>

          <nav aria-label="Deployment steps" className="flex items-center gap-2 pt-0.5">
            {STEPS.map((s, idx) => {
              const active = step === s.id
              const completed = step > s.id
              const clickable = !busy && (s.id < step || (s.id === 1 && sourceValid))
              return (
                <div key={s.id} className="flex flex-1 items-center gap-2">
                  <button
                    type="button"
                    disabled={!clickable && !active}
                    onClick={() => goToStep(s.id)}
                    className={cn(
                      'flex items-center gap-2 rounded-lg px-2 py-1 text-left text-[12.5px] font-medium transition-colors',
                      active
                        ? 'text-foreground'
                        : completed
                          ? 'text-foreground/80 hover:text-foreground cursor-pointer'
                          : clickable
                            ? 'text-muted-foreground hover:text-foreground cursor-pointer'
                            : 'text-muted-foreground/60 cursor-default',
                    )}
                  >
                    <span
                      className={cn(
                        'flex size-5 shrink-0 items-center justify-center rounded-full text-[11px] font-semibold transition-colors',
                        active
                          ? 'bg-primary text-primary-foreground'
                          : completed
                            ? 'bg-primary/20 text-primary'
                            : 'border border-border bg-surface text-muted-foreground',
                      )}
                    >
                      {completed ? <Check className="size-3" strokeWidth={2.5} /> : idx + 1}
                    </span>
                    <span className="truncate">{s.label}</span>
                  </button>
                  {idx < STEPS.length - 1 && (
                    <div
                      className={cn(
                        'h-px flex-1 transition-colors',
                        completed ? 'bg-primary/40' : 'bg-border/80',
                      )}
                    />
                  )}
                </div>
              )
            })}
          </nav>
        </DialogHeader>

        {/* Scrollable Step Body */}
        <form
          id="deploy-app-form"
          onSubmit={handleSubmit}
          onKeyDown={keepComboboxEnter}
          className="min-h-0 flex-1 space-y-4 overflow-y-auto px-6 py-5"
        >
          {error && (
            <Banner role="alert" status="error" contrast="high" size="compact">
              <BannerDescription>{error}</BannerDescription>
            </Banner>
          )}

          {/* ======================== STEP 1: SOURCE ======================== */}
          {step === 0 && (
            <div className="space-y-4">
              <div className="grid grid-cols-2 gap-2.5">
                {SOURCE_CARDS.map((card) => {
                  const Icon = card.icon
                  const selected = sourceMode === card.id
                  return (
                    <button
                      key={card.id}
                      type="button"
                      onClick={() => {
                        setSourceMode(card.id)
                        if (!portTouched) {
                          setPort(card.id === 'image' ? defaultPortForImage(image) : 3000)
                        }
                        if (card.id === 'image' && !nameTouched) {
                          autoFillName(image)
                        }
                        setError(null)
                      }}
                      className={cn(
                        'flex items-start gap-3 rounded-xl border p-3.5 text-left transition-colors',
                        selected
                          ? 'border-primary/70 bg-primary/8 text-foreground'
                          : 'border-border/80 bg-card/70 text-foreground hover:border-foreground/20 hover:bg-card',
                      )}
                    >
                      <div
                        className={cn(
                          'mt-0.5 flex size-8 shrink-0 items-center justify-center rounded-lg transition-colors',
                          selected
                            ? 'bg-primary/18 text-primary'
                            : 'bg-surface text-muted-foreground',
                        )}
                      >
                        <Icon className="size-4" />
                      </div>
                      <div className="min-w-0">
                        <div className="text-[13.5px] font-medium leading-tight">{card.label}</div>
                        <div className="mt-0.5 text-[12px] leading-snug text-muted-foreground">
                          {card.hint}
                        </div>
                      </div>
                    </button>
                  )
                })}
              </div>

              {/* GITHUB SOURCE */}
              {sourceMode === 'github' && (
                <div className="space-y-3.5">
                  {githubStatusQuery.isPending ? (
                    <div className="rounded-xl border border-border/80 bg-card px-4 py-6 text-center text-[13px] text-muted-foreground">
                      Checking GitHub connection on this server…
                    </div>
                  ) : githubStatusQuery.isError ? (
                    <Banner status="error" contrast="high" size="compact">
                      <BannerTitle>Could not reach GitHub settings</BannerTitle>
                      <BannerDescription>{String(githubStatusQuery.error)}</BannerDescription>
                    </Banner>
                  ) : !ghApp ? (
                    <GithubConnectPanel
                      serverId={serverId}
                      serverUrl={serverUrl}
                      compact
                      onConnected={(status) => {
                        qc.setQueryData(['desktop', serverId, 'github-status'], status)
                        void qc.invalidateQueries({ queryKey: ['desktop', serverId, 'settings'] })
                        void qc.invalidateQueries({
                          queryKey: ['desktop', serverId, 'github-repos'],
                        })
                      }}
                      onUseGitUrl={() => setSourceMode('git-url')}
                    />
                  ) : (
                    <div className="space-y-3.5 rounded-xl border border-border/80 bg-card/60 p-4">
                      <div className="flex flex-wrap items-center justify-between gap-2.5 rounded-lg border border-border/80 bg-surface px-3.5 py-2.5">
                        <div className="flex min-w-0 items-center gap-2.5">
                          <div className="flex size-8 shrink-0 items-center justify-center rounded-lg bg-primary/12 text-primary">
                            <GitBranch className="size-4" />
                          </div>
                          <div className="min-w-0 leading-tight">
                            <div className="truncate text-[13.5px] font-medium text-foreground">
                              {ghApp.owner}
                            </div>
                            <div className="truncate text-[12px] text-muted-foreground">
                              Connected via {ghApp.name}
                            </div>
                          </div>
                        </div>
                        <div className="flex shrink-0 items-center gap-1.5">
                          <Button
                            type="button"
                            variant="ghost"
                            size="compact"
                            leadingIcon={RefreshCw}
                            loading={githubReposQuery.isFetching}
                            onClick={() => void githubReposQuery.refetch()}
                          >
                            Refresh
                          </Button>
                          <Button
                            type="button"
                            variant="tertiary"
                            size="compact"
                            trailingIcon={ExternalLink}
                            onClick={() => void desktopApi.openExternalUrl(ghApp.install_url)}
                          >
                            Configure
                          </Button>
                        </div>
                      </div>

                      <Field>
                        <FieldLabel htmlFor="deploy-gh-repo">Repository</FieldLabel>
                        {githubReposQuery.isPending ? (
                          <div className="rounded-lg border border-border bg-surface px-3.5 py-2.5 text-[13px] text-muted-foreground">
                            Loading repositories from GitHub…
                          </div>
                        ) : githubReposQuery.isError ? (
                          <Banner status="error" contrast="high" size="compact">
                            <BannerDescription>{String(githubReposQuery.error)}</BannerDescription>
                          </Banner>
                        ) : githubRepoItems.length === 0 ? (
                          <Banner status="info" contrast="low" size="compact">
                            <BannerTitle>No repositories granted yet</BannerTitle>
                            <BannerDescription>
                              Click &ldquo;Configure&rdquo; above to grant{' '}
                              <span className="font-medium text-foreground">{ghApp.name}</span>{' '}
                              access, then click Refresh.
                            </BannerDescription>
                          </Banner>
                        ) : (
                          <Combobox
                            items={githubRepoItems}
                            value={selectedRepo?.full_name ?? ''}
                            onValueChange={(v) => {
                              const found =
                                githubReposQuery.data?.find((r) => r.full_name === v) ?? null
                              setSelectedRepo(found)
                              setGithubBranch(found?.default_branch ?? '')
                              if (found) autoFillName(found.full_name)
                            }}
                          >
                            <ComboboxInput
                              id="deploy-gh-repo"
                              placeholder={`Search ${githubRepoItems.length} repositories…`}
                              clearable
                            />
                            <ComboboxContent>
                              <ComboboxEmpty>
                                No repository matches. Use &ldquo;Configure&rdquo; to grant more.
                              </ComboboxEmpty>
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
                        )}
                      </Field>

                      {selectedRepo && (
                        <div className="grid grid-cols-1 gap-3 sm:grid-cols-2">
                          <Field>
                            <FieldLabel htmlFor="deploy-gh-branch">Branch</FieldLabel>
                            {githubBranchesQuery.isPending ? (
                              <div className="rounded-lg border border-border bg-surface px-3.5 py-2 text-[13px] text-muted-foreground">
                                Loading branches…
                              </div>
                            ) : githubBranchesQuery.isSuccess && githubBranchItems.length > 0 ? (
                              <Combobox
                                items={githubBranchItems}
                                value={
                                  githubBranchItems.some((i) => i.value === githubBranch)
                                    ? githubBranch
                                    : ''
                                }
                                onValueChange={(v) => {
                                  if (v) setGithubBranch(String(v))
                                }}
                              >
                                <ComboboxInput
                                  id="deploy-gh-branch"
                                  placeholder={`Search ${githubBranchItems.length} branches…`}
                                />
                                <ComboboxContent>
                                  <ComboboxEmpty>No branch matches.</ComboboxEmpty>
                                  <ComboboxList>
                                    {(item) => {
                                      const b = (item as (typeof githubBranchItems)[number]).branch
                                      return (
                                        <ComboboxItem key={b.name} value={b.name}>
                                          <span className="flex w-full min-w-0 items-center gap-2">
                                            <GitBranch className="size-3.5 shrink-0 text-muted-foreground" />
                                            <span className="min-w-0 flex-1 truncate font-mono text-[13px]">
                                              {b.name}
                                            </span>
                                            {b.default && (
                                              <Badge variant="solid" color="gray" size="compact">
                                                default
                                              </Badge>
                                            )}
                                            {b.protected && (
                                              <ShieldCheck
                                                className="size-3.5 shrink-0 text-muted-foreground"
                                                aria-label="Protected"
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
                                id="deploy-gh-branch"
                                type="text"
                                value={githubBranch}
                                onChange={(e) => setGithubBranch(e.target.value)}
                                placeholder={selectedRepo.default_branch || 'main'}
                                className="font-mono"
                              />
                            )}
                          </Field>

                          <label className="flex cursor-pointer items-start gap-2.5 self-end rounded-lg border border-border/80 bg-surface px-3.5 py-2 select-none">
                            <Checkbox
                              className="mt-0.5"
                              checked={autoDeploy}
                              onCheckedChange={(v) => setAutoDeploy(Boolean(v))}
                              aria-label="Deploy on push"
                            />
                            <span className="min-w-0">
                              <span className="block text-[13px] font-medium text-foreground">
                                Deploy on push
                              </span>
                              <span className="block truncate text-[11.5px] text-muted-foreground">
                                Auto-deploy new commits
                              </span>
                            </span>
                          </label>
                        </div>
                      )}
                    </div>
                  )}
                </div>
              )}

              {/* LOCAL FOLDER SOURCE */}
              {sourceMode === 'local' && (
                <div className="space-y-3 rounded-xl border border-border/80 bg-card/60 p-4">
                  <div className="flex flex-wrap items-center justify-between gap-2">
                    <FieldLabel htmlFor="deploy-local-path" className="mb-0 text-[13px] font-medium text-foreground">
                      {localKind === 'binary' ? 'Linux ELF binary' : 'Project directory'}
                    </FieldLabel>
                    <div className="flex items-center gap-2">
                      <SegmentedControl<'folder' | 'binary'>
                        aria-label="Local source type"
                        value={localKind}
                        onChange={(next) => {
                          setLocalKind(next)
                          setLocalPath('')
                        }}
                        options={[
                          { value: 'folder', label: 'Folder', icon: FolderGit2 },
                          { value: 'binary', label: 'Linux Binary', icon: Cpu },
                        ]}
                      />
                      <Button
                        type="button"
                        variant="secondary"
                        size="compact"
                        leadingIcon={localKind === 'binary' ? Cpu : FolderGit2}
                        onClick={pickFolder}
                      >
                        {localKind === 'binary' ? 'Browse Binary…' : 'Browse Folder…'}
                      </Button>
                    </div>
                  </div>
                  <Input
                    id="deploy-local-path"
                    type="text"
                    aria-label={localKind === 'binary' ? 'Linux ELF binary path' : 'Project directory path'}
                    value={localPath}
                    onChange={(e) => {
                      setLocalPath(e.target.value)
                      autoFillName(e.target.value)
                    }}
                    placeholder={
                      localKind === 'binary'
                        ? '/home/you/code/my-app/target/x86_64-unknown-linux-musl/release/app'
                        : '/home/you/code/my-app'
                    }
                    className="font-mono"
                  />
                  {localKind === 'binary' && (
                    <div className="text-[12px] text-muted-foreground">
                      Zero Dockerfile required — static ELF binaries wrap directly in{' '}
                      <code className="font-mono text-foreground">FROM scratch</code>; dynamic ELF
                      binaries wrap on distroless.
                    </div>
                  )}

                  {detectReport && (
                    <div className="flex flex-wrap items-center gap-2 rounded-lg border border-border/80 bg-surface px-3 py-2 text-[12.5px]">
                      <span className="font-medium text-foreground">
                        {detectReport.framework_label}
                      </span>
                      <Badge variant="solid" color="purple" size="compact">
                        {detectReport.runtime}
                      </Badge>
                      <Badge
                        variant="solid"
                        color={detectReport.kind === 'static' ? 'blue' : 'emerald'}
                        size="compact"
                      >
                        {detectReport.kind === 'static' ? 'Static' : detectReport.kind}
                      </Badge>
                      {detectReport.package_manager && (
                        <Badge variant="solid" color="gray" size="compact">
                          {detectReport.package_manager}
                        </Badge>
                      )}
                    </div>
                  )}

                  {localKind === 'folder' && (
                    <div className="pt-1">
                      <div className="mb-2 flex items-center justify-between gap-2">
                        <span className="text-[12px] font-medium text-muted-foreground">
                          Discovered local repos ({filteredLocalRepos.length})
                        </span>
                        <div className="flex items-center gap-1.5">
                          <SearchInput
                            value={repoSearch}
                            onChange={setRepoSearch}
                            placeholder="Filter repos…"
                            className="w-44"
                          />
                          <Button
                            type="button"
                            variant="ghost"
                            size="icon-compact"
                            onClick={() => void localReposQuery.refetch()}
                            title="Rescan local repos"
                            aria-label="Rescan local repos"
                          >
                            <RefreshCw className={cn('size-3.5', scanning && 'animate-spin')} />
                          </Button>
                        </div>
                      </div>
                      <div className="max-h-44 divide-y divide-border/70 overflow-y-auto rounded-lg border border-border/80 bg-surface">
                        {filteredLocalRepos.length === 0 ? (
                          <div className="px-4 py-5 text-center text-[12.5px] text-muted-foreground">
                            {scanning
                              ? 'Scanning ~/code, ~/projects, ~/src…'
                              : 'No repos matched — use Browse Folder above.'}
                          </div>
                        ) : (
                          filteredLocalRepos.map((r) => {
                            const active = localPath === r.path
                            return (
                              <button
                                key={r.path}
                                type="button"
                                onClick={() => {
                                  setLocalPath(r.path)
                                  autoFillName(r.name)
                                  setDockerfilePath(r.has_dockerfile ? 'Dockerfile' : '')
                                }}
                                className={cn(
                                  'flex w-full items-center justify-between gap-2 px-3.5 py-2.5 text-left text-[13px] transition-colors',
                                  active ? 'bg-primary/12 text-foreground' : 'hover:bg-hover',
                                )}
                              >
                                <div className="min-w-0">
                                  <div className="flex items-center gap-2 font-medium text-foreground">
                                    <span className="truncate">{r.name}</span>
                                    {r.branch && (
                                      <Badge
                                        variant="solid"
                                        color="gray"
                                        size="compact"
                                        className="font-mono"
                                      >
                                        {r.branch}
                                      </Badge>
                                    )}
                                  </div>
                                  <div className="truncate font-mono text-[11.5px] text-muted-foreground">
                                    {r.path}
                                  </div>
                                </div>
                                <div className="flex shrink-0 items-center gap-1">
                                  {r.stacks.slice(0, 2).map((s) => (
                                    <Badge key={s} variant="solid" color="emerald" size="compact">
                                      {s}
                                    </Badge>
                                  ))}
                                </div>
                              </button>
                            )
                          })
                        )}
                      </div>
                    </div>
                  )}
                </div>
              )}

              {/* DOCKER IMAGE SOURCE */}
              {sourceMode === 'image' && (
                <div className="rounded-xl border border-border/80 bg-card/60 p-4">
                  <Field>
                    <FieldLabel htmlFor="deploy-image">Container Image</FieldLabel>
                    <Input
                      id="deploy-image"
                      type="text"
                      value={image}
                      onChange={(e) => {
                        const nextImg = e.target.value
                        setImage(nextImg)
                        autoFillName(nextImg)
                        if (!portTouched) {
                          setPort(defaultPortForImage(nextImg))
                        }
                      }}
                      placeholder="nginx:alpine or ghcr.io/org/service:latest"
                      className="font-mono"
                    />
                    <FieldDescription>
                      Any public image from Docker Hub, GHCR, or a registry configured on the
                      server.
                    </FieldDescription>
                  </Field>
                </div>
              )}

              {/* MANUAL GIT URL SOURCE */}
              {sourceMode === 'git-url' && (
                <div className="grid grid-cols-1 gap-3.5 rounded-xl border border-border/80 bg-card/60 p-4 sm:grid-cols-3">
                  <Field className="sm:col-span-2">
                    <FieldLabel htmlFor="deploy-git-url">Git Repository URL</FieldLabel>
                    <Input
                      id="deploy-git-url"
                      type="text"
                      value={gitUrl}
                      onChange={(e) => {
                        setGitUrl(e.target.value)
                        autoFillName(e.target.value)
                      }}
                      placeholder="https://github.com/owner/repo.git"
                      className="font-mono"
                    />
                    <FieldDescription>
                      Public repositories only. Use GitHub for private repos.
                    </FieldDescription>
                  </Field>
                  <Field>
                    <FieldLabel htmlFor="deploy-git-branch">Branch</FieldLabel>
                    <Input
                      id="deploy-git-branch"
                      type="text"
                      value={gitBranch}
                      onChange={(e) => setGitBranch(e.target.value)}
                      placeholder="main"
                      className="font-mono"
                    />
                  </Field>
                </div>
              )}
            </div>
          )}

          {/* ======================== STEP 2: CONFIGURE & DEPLOY ======================== */}
          {step === 1 && (
            <div className="space-y-3">
              {/* Selected source context bar */}
              <div className="flex items-center justify-between gap-3 rounded-xl border border-border/80 bg-card/70 px-3.5 py-2">
                <div className="flex min-w-0 items-center gap-2">
                  <Badge variant="solid" color="gray" size="compact" className="shrink-0 capitalize">
                    {isLocalBinary ? 'Binary' : sourceMode === 'git-url' ? 'Git URL' : sourceMode}
                  </Badge>
                  <span
                    className="min-w-0 truncate font-mono text-[12.5px] text-foreground"
                    title={sourceSummaryLabel}
                  >
                    {sourceSummaryLabel}
                  </span>
                  {detecting && sourceMode === 'local' && !isLocalBinary ? (
                    <Badge variant="solid" color="gray" size="compact" className="shrink-0">
                      Detecting stack…
                    </Badge>
                  ) : detectReport && detectReport.framework_id !== 'unknown' ? (
                    <Badge variant="solid" color="purple" size="compact" className="shrink-0">
                      {detectReport.framework_label}
                    </Badge>
                  ) : null}
                </div>
                <Button
                  type="button"
                  variant="ghost"
                  size="compact"
                  className="shrink-0"
                  disabled={busy || Boolean(createdApp)}
                  onClick={() => goToStep(0)}
                >
                  Change
                </Button>
              </div>

              {/* Identity & Runtime Port */}
              <div
                className={cn(
                  'grid grid-cols-1 gap-3.5',
                  sourceMode !== 'image' && buildType === 'spa'
                    ? 'sm:grid-cols-2'
                    : 'sm:grid-cols-[1fr_1fr_120px]',
                )}
              >
                <Field>
                  <FieldLabel htmlFor="deploy-app-name">App Name</FieldLabel>
                  <Input
                    id="deploy-app-name"
                    type="text"
                    required
                    value={appName}
                    onChange={(e) => {
                      setAppName(e.target.value)
                      setNameTouched(true)
                    }}
                    placeholder="api, web, worker…"
                    autoFocus
                  />
                </Field>
                <Field>
                  <FieldLabel>Project</FieldLabel>
                  <Select value={projectId} onValueChange={setProjectId}>
                    <SelectTrigger className="w-full" placeholder="Select project" />
                    <SelectContent>
                      {projects.map((p, idx) => (
                        <SelectItem key={p.id} index={idx} value={p.id}>
                          {p.name}
                        </SelectItem>
                      ))}
                      <SelectItem index={projects.length} value="__new__">
                        + Create new project…
                      </SelectItem>
                    </SelectContent>
                  </Select>
                </Field>
                {!(sourceMode !== 'image' && buildType === 'spa') && (
                  <Field>
                    <FieldLabel htmlFor="deploy-port">
                      {buildType === 'compose' ? 'Svc Port' : 'Port'}
                    </FieldLabel>
                    <Input
                      id="deploy-port"
                      type="text"
                      inputMode="numeric"
                      pattern="[0-9]*"
                      value={port ? String(port) : ''}
                      onChange={(e) => {
                        const digits = e.target.value.replace(/[^0-9]/g, '')
                        setPortTouched(true)
                        setPort(digits ? Math.min(65535, Number(digits)) : 0)
                      }}
                      placeholder="80"
                      className="font-mono tabular-nums"
                    />
                  </Field>
                )}
              </div>

              {projectId === '__new__' && (
                <Field>
                  <FieldLabel htmlFor="deploy-new-proj">New Project Name</FieldLabel>
                  <Input
                    id="deploy-new-proj"
                    type="text"
                    required
                    value={newProjectName}
                    onChange={(e) => setNewProjectName(e.target.value)}
                    placeholder="Production, Homelab…"
                  />
                </Field>
              )}

              {/* Build Type Selector (for non-image sources) */}
              {sourceMode !== 'image' && !isLocalBinary && (
                <div className="space-y-2">
                  <div className="flex items-center justify-between gap-2">
                    <span className="text-[12.5px] font-medium text-foreground">Build Type</span>
                    {detectReport?.recommended_build_type && (
                      <span className="text-[11.5px] text-muted-foreground">
                        Detected:{' '}
                        <span className="font-mono text-foreground">
                          {detectReport.recommended_build_type}
                        </span>
                      </span>
                    )}
                  </div>
                  <div
                    role="radiogroup"
                    aria-label="Build type"
                    className="grid grid-cols-1 gap-2 sm:grid-cols-2"
                  >
                    {BUILD_TYPE_OPTIONS.map((opt, idx) => {
                      const selected = buildType === opt.id
                      return (
                        <button
                          key={opt.id}
                          type="button"
                          role="radio"
                          aria-checked={selected}
                          onClick={() => {
                            setBuildType(opt.id)
                            setBuildTypeTouched(true)
                          }}
                          className={cn(
                            'rounded-xl border px-3.5 py-2.5 text-left transition-colors',
                            idx === 0 && 'sm:col-span-2',
                            selected
                              ? 'border-primary/70 bg-primary/8 text-foreground'
                              : 'border-border/80 bg-card/70 text-foreground hover:border-foreground/20 hover:bg-card',
                          )}
                        >
                          <div className="flex items-center justify-between gap-2 text-[12.5px] font-medium leading-tight">
                            <span>{opt.label}</span>
                            {idx === 0 && (
                              <Badge variant="solid" color="gray" size="compact">
                                Recommended
                              </Badge>
                            )}
                          </div>
                          <div className="mt-0.5 text-[11.5px] leading-snug text-muted-foreground">
                            {opt.hint}
                          </div>
                        </button>
                      )
                    })}
                  </div>

                  {buildType === 'dockerfile' && (
                    <div className="rounded-xl border border-border/80 bg-card/60 p-3.5">
                      <Field>
                        <FieldLabel htmlFor="deploy-dockerfile-explicit">Dockerfile Path</FieldLabel>
                        <Input
                          id="deploy-dockerfile-explicit"
                          size="compact"
                          type="text"
                          required
                          value={dockerfilePath}
                          onChange={(e) => setDockerfilePath(e.target.value)}
                          placeholder="Dockerfile or docker/api.Dockerfile"
                          className="font-mono text-[12.5px]"
                        />
                        <FieldDescription>
                          Path to the Dockerfile relative to the repository root.
                        </FieldDescription>
                      </Field>
                    </div>
                  )}

                  {buildType === 'compose' && (
                    <div className="grid grid-cols-1 gap-3 rounded-xl border border-border/80 bg-card/60 p-3.5 sm:grid-cols-2">
                      <Field>
                        <FieldLabel htmlFor="deploy-compose-path">Compose File Path</FieldLabel>
                        <Input
                          id="deploy-compose-path"
                          size="compact"
                          type="text"
                          required
                          value={composePath}
                          onChange={(e) => setComposePath(e.target.value)}
                          placeholder="docker-compose.yml"
                          className="font-mono text-[12.5px]"
                        />
                        <FieldDescription>
                          E.g. <code className="font-mono">docker-compose.yml</code> or{' '}
                          <code className="font-mono">compose.yaml</code>.
                        </FieldDescription>
                      </Field>
                      <Field>
                        <FieldLabel htmlFor="deploy-compose-service">
                          Ingress Service <span className="opacity-70">(optional)</span>
                        </FieldLabel>
                        <Input
                          id="deploy-compose-service"
                          size="compact"
                          type="text"
                          value={composeService}
                          onChange={(e) => setComposeService(e.target.value)}
                          placeholder="Auto-detect (e.g. web, api)"
                          className="font-mono text-[12.5px]"
                        />
                        <FieldDescription>
                          Service receiving HTTP/domain traffic on port {port}.
                        </FieldDescription>
                      </Field>
                    </div>
                  )}

                  {buildType === 'spa' && (
                    <div className="space-y-3 rounded-xl border border-border/80 bg-card/60 p-3.5">
                      <div className="grid grid-cols-1 gap-3 sm:grid-cols-2">
                        <Field>
                          <FieldLabel htmlFor="deploy-spa-build">Build Command</FieldLabel>
                          <Input
                            id="deploy-spa-build"
                            size="compact"
                            type="text"
                            value={buildCmd}
                            onChange={(e) => setBuildCmd(e.target.value)}
                            placeholder="npm run build"
                            className="font-mono text-[12.5px]"
                          />
                        </Field>
                        <Field>
                          <FieldLabel htmlFor="deploy-spa-output">Output Directory</FieldLabel>
                          <Input
                            id="deploy-spa-output"
                            size="compact"
                            type="text"
                            required
                            value={staticOutput}
                            onChange={(e) => setStaticOutput(e.target.value)}
                            placeholder="dist"
                            className="font-mono text-[12.5px]"
                          />
                        </Field>
                      </div>
                      <label className="inline-flex cursor-pointer items-center gap-2.5 text-[12.5px] text-foreground select-none">
                        <Checkbox
                          checked={spaFallback}
                          onCheckedChange={(v) => setSpaFallback(Boolean(v))}
                        />
                        SPA fallback routing (rewrite unknown paths to /index.html)
                      </label>
                    </div>
                  )}
                </div>
              )}

              {/* Build location picker (Local Folder, GitHub, and Git URL modes) */}
              {supportsLocalBuild && (
                <div className="space-y-2">
                  <div className="text-[12.5px] font-medium text-foreground">Where to build</div>
                  <div className="grid grid-cols-1 gap-2 sm:grid-cols-2">
                    <button
                      type="button"
                      disabled={!canBuildLocally}
                      onClick={() => {
                        setBuildLocallyTouched(true)
                        setBuildLocally(true)
                      }}
                      className={cn(
                        'flex items-start gap-2.5 rounded-xl border p-3 text-left transition-colors',
                        effectiveBuildLocally
                          ? 'border-primary/70 bg-primary/8 text-foreground'
                          : 'border-border/80 bg-card/70 text-foreground hover:border-foreground/20 hover:bg-card',
                        !canBuildLocally && 'cursor-not-allowed opacity-50',
                      )}
                    >
                      <div
                        className={cn(
                          'mt-0.5 flex size-7 shrink-0 items-center justify-center rounded-lg',
                          effectiveBuildLocally
                            ? 'bg-primary/18 text-primary'
                            : 'bg-surface text-muted-foreground',
                        )}
                      >
                        <Hammer className="size-3.5" />
                      </div>
                      <div className="min-w-0 space-y-0.5">
                        <div className="flex flex-wrap items-center gap-1.5 text-[12.5px] font-medium">
                          <span>Build Locally</span>
                          {localBuildEnv?.engine && (
                            <Badge variant="solid" color="blue" size="compact" className="shrink-0 font-mono">
                              {localBuildEnv.engine}
                              {localBuildEnv.has_buildx ? ' + buildx' : ''}
                            </Badge>
                          )}
                        </div>
                        <div className="text-[11.5px] leading-snug text-muted-foreground">
                          {canBuildLocally
                            ? sourceMode === 'local'
                              ? 'Build on this machine and upload only changed layers.'
                              : 'Build on this machine (keeps Git repo linked) and upload only changed layers.'
                            : 'Requires Docker + Buildx (or a Dockerfile) installed locally.'}
                        </div>
                      </div>
                    </button>

                    <button
                      type="button"
                      onClick={() => {
                        setBuildLocallyTouched(true)
                        setBuildLocally(false)
                      }}
                      className={cn(
                        'flex items-start gap-2.5 rounded-xl border p-3 text-left transition-colors',
                        !effectiveBuildLocally
                          ? 'border-primary/70 bg-primary/8 text-foreground'
                          : 'border-border/80 bg-card/70 text-foreground hover:border-foreground/20 hover:bg-card',
                      )}
                    >
                      <div
                        className={cn(
                          'mt-0.5 flex size-7 shrink-0 items-center justify-center rounded-lg',
                          !effectiveBuildLocally
                            ? 'bg-primary/18 text-primary'
                            : 'bg-surface text-muted-foreground',
                        )}
                      >
                        <Cloud className="size-3.5" />
                      </div>
                      <div className="min-w-0 space-y-0.5">
                        <div className="text-[12.5px] font-medium">Build on Server</div>
                        <div className="text-[11.5px] leading-snug text-muted-foreground">
                          {sourceMode === 'local'
                            ? 'Upload changed source files and build remotely on the server.'
                            : 'Clone and build directly on the Rig server.'}
                        </div>
                      </div>
                    </button>
                  </div>

                  {/* For GitHub / Git URL local builds: let the user pick existing local clone (instant) vs fresh shallow clone */}
                  {effectiveBuildLocally && sourceMode !== 'local' && (
                    <div className="rounded-xl border border-border/80 bg-surface/65 px-3.5 py-2.5 text-[12px]">
                      {matchedLocalClone ? (
                        <div className="space-y-2">
                          <div className="flex flex-wrap items-center justify-between gap-2">
                            <span className="font-medium text-foreground">
                              Local clone found on this machine
                            </span>
                            <SegmentedControl<'local-clone' | 'clone'>
                              aria-label="Git local build source"
                              value={gitLocalSource}
                              onChange={setGitLocalSource}
                              options={[
                                { value: 'local-clone', label: 'Use local clone' },
                                { value: 'clone', label: 'Fresh shallow clone' },
                              ]}
                            />
                          </div>
                          {gitLocalSource === 'local-clone' ? (
                            <div className="flex flex-wrap items-center gap-2 font-mono text-[11.5px] text-muted-foreground">
                              <span className="truncate text-foreground/90">
                                {matchedLocalClone.path}
                              </span>
                              {matchedLocalClone.branch && (
                                <Badge variant="solid" color="gray" size="compact">
                                  {matchedLocalClone.branch}
                                </Badge>
                              )}
                              {matchedLocalClone.dirty_files > 0 && (
                                <Badge variant="solid" color="amber" size="compact">
                                  {matchedLocalClone.dirty_files} uncommitted
                                </Badge>
                              )}
                            </div>
                          ) : (
                            <div className="text-muted-foreground">
                              Will shallow-clone{' '}
                              <span className="font-mono text-foreground">
                                {githubBranch.trim() ||
                                  selectedRepo?.default_branch ||
                                  gitBranch.trim() ||
                                  'default branch'}
                              </span>{' '}
                              into a temporary directory, build locally, and remove the temp copy.
                            </div>
                          )}
                        </div>
                      ) : (
                        <div className="text-muted-foreground">
                          Will shallow-clone{' '}
                          <span className="font-mono text-foreground">
                            {githubBranch.trim() ||
                              selectedRepo?.default_branch ||
                              gitBranch.trim() ||
                              'default branch'}
                          </span>{' '}
                          into a temporary directory on this machine, build via{' '}
                          <span className="font-mono text-foreground">{localBuildEnv?.engine}</span>,
                          and upload only changed layers. Your app stays connected to Git.
                        </div>
                      )}
                    </div>
                  )}
                </div>
              )}

              {/* Detection hints (if any) */}
              {sourceMode === 'local' && detectReport && detectReport.hints.length > 0 && (
                <Banner status="warning" contrast="low" size="compact">
                  <BannerDescription>
                    <ul className="space-y-1">
                      {detectReport.hints.map((h, i) => (
                        <li key={i}>• {h.message}</li>
                      ))}
                    </ul>
                  </BannerDescription>
                </Banner>
              )}

              {/* Collapsible Build & Start Overrides (for Image / Auto / Railpack / Dockerfile) */}
              {!(sourceMode !== 'image' && (buildType === 'compose' || buildType === 'spa')) && (
                <div className="rounded-xl border border-border/80 bg-card/50">
                  <button
                    type="button"
                    onClick={() => setShowBuildOverrides((v) => !v)}
                    className="flex w-full items-center justify-between gap-2 rounded-xl px-4 py-3 text-left text-[13px] font-medium text-foreground transition-colors hover:bg-hover/60"
                  >
                    <span className="flex items-center gap-2">
                      <SlidersHorizontal className="size-3.5 text-muted-foreground" />
                      {sourceMode === 'image' || buildType === 'dockerfile'
                        ? 'Start & Release Overrides'
                        : 'Build & Start Overrides'}
                      <span className="font-normal text-muted-foreground">(optional)</span>
                    </span>
                    {showBuildOverrides ? (
                      <ChevronDown className="size-4 text-muted-foreground" />
                    ) : (
                      <ChevronRight className="size-4 text-muted-foreground" />
                    )}
                  </button>
                  {showBuildOverrides && (
                    <div className="space-y-3 border-t border-border/70 px-4 py-3.5">
                      <div className="grid grid-cols-1 gap-3 sm:grid-cols-2">
                        {sourceMode !== 'image' && buildType !== 'dockerfile' && (
                          <Field>
                            <FieldLabel htmlFor="deploy-dockerfile">
                              Dockerfile <span className="opacity-70">(empty = auto)</span>
                            </FieldLabel>
                            <Input
                              id="deploy-dockerfile"
                              size="compact"
                              type="text"
                              value={dockerfilePath}
                              onChange={(e) => setDockerfilePath(e.target.value)}
                              placeholder="Dockerfile"
                              className="font-mono text-[12px]"
                            />
                          </Field>
                        )}
                        {sourceMode !== 'image' && buildType !== 'dockerfile' && (
                          <Field>
                            <FieldLabel htmlFor="detect-build-cmd">Build command</FieldLabel>
                            <Input
                              id="detect-build-cmd"
                              size="compact"
                              value={buildCmd}
                              onChange={(e) => setBuildCmd(e.target.value)}
                              placeholder="(auto)"
                              className="font-mono text-[12px]"
                            />
                          </Field>
                        )}
                        <Field>
                          <FieldLabel htmlFor="detect-start-cmd">Start command</FieldLabel>
                          <Input
                            id="detect-start-cmd"
                            size="compact"
                            value={startCmd}
                            onChange={(e) => setStartCmd(e.target.value)}
                            placeholder={
                              !effectiveBuildLocally && detectReport?.kind === 'static'
                                ? 'Served by Caddy'
                                : sourceMode === 'image'
                                  ? '(image default)'
                                  : '(auto)'
                            }
                            disabled={!effectiveBuildLocally && detectReport?.kind === 'static'}
                            className="font-mono text-[12px]"
                          />
                        </Field>
                        <Field>
                          <FieldLabel htmlFor="detect-release-cmd">Release command</FieldLabel>
                          <Input
                            id="detect-release-cmd"
                            size="compact"
                            value={releaseCmd}
                            onChange={(e) => setReleaseCmd(e.target.value)}
                            placeholder="(optional)"
                            className="font-mono text-[12px]"
                          />
                        </Field>
                      </div>
                    </div>
                  )}
                </div>
              )}

              {/* Collapsible Health, Resources & Storage */}
              {!(sourceMode !== 'image' && buildType === 'spa') && (
              <div className="rounded-xl border border-border/80 bg-card/50">
                <button
                  type="button"
                  onClick={() => setShowResources((v) => !v)}
                  className="flex w-full items-center justify-between gap-2 rounded-xl px-4 py-3 text-left text-[13px] font-medium text-foreground transition-colors hover:bg-hover/60"
                >
                  <span className="flex flex-wrap items-center gap-2">
                    <HardDrive className="size-3.5 text-muted-foreground" />
                    {sourceMode !== 'image' && buildType === 'compose'
                      ? 'Health Check'
                      : 'Health, Resources & Storage'}
                    {!(sourceMode !== 'image' && buildType === 'compose') && (
                      <span className="font-mono text-[11.5px] font-normal text-muted-foreground">
                        {memoryMb >= 1024 ? `${memoryMb / 1024} GB` : `${memoryMb} MB`}
                        {cpuCores.trim() ? ` · ${cpuCores} CPU` : ''}
                      </span>
                    )}
                    {healthPath.trim() && (
                      <Badge variant="solid" color="gray" size="compact" className="font-mono">
                        {healthPath.trim()}
                      </Badge>
                    )}
                    {volumes.length > 0 && (
                      <Badge variant="solid" color="emerald" size="compact">
                        {volumes.length} {volumes.length === 1 ? 'volume' : 'volumes'}
                      </Badge>
                    )}
                  </span>
                  {showResources ? (
                    <ChevronDown className="size-4 text-muted-foreground" />
                  ) : (
                    <ChevronRight className="size-4 text-muted-foreground" />
                  )}
                </button>
                {showResources && (
                  <div className="space-y-4 border-t border-border/70 px-4 py-3.5">
                    <Field>
                      <FieldLabel htmlFor="deploy-health-path">Health Check Path</FieldLabel>
                      <Input
                        id="deploy-health-path"
                        size="compact"
                        type="text"
                        value={healthPath}
                        onChange={(e) => setHealthPath(e.target.value)}
                        placeholder={detectReport?.health.path || '/healthz (empty = TCP check)'}
                        className="font-mono"
                      />
                    </Field>
                    {!(sourceMode !== 'image' && buildType === 'compose') && (
                    <>
                    <div className="grid grid-cols-1 gap-3.5 sm:grid-cols-2">
                      <Field>
                        <FieldLabel htmlFor="deploy-mem">Memory (MB)</FieldLabel>
                        <Input
                          id="deploy-mem"
                          size="compact"
                          type="number"
                          min={16}
                          max={65536}
                          value={memoryMb}
                          onChange={(e) => setMemoryMb(Number(e.target.value))}
                          className="font-mono"
                        />
                        <div className="mt-1.5 flex flex-wrap gap-1">
                          {MEMORY_PRESETS.map((mb) => (
                            <button
                              key={mb}
                              type="button"
                              onClick={() => setMemoryMb(mb)}
                              className={cn(
                                'rounded-md border px-1.5 py-0.5 font-mono text-[11px] transition-colors',
                                memoryMb === mb
                                  ? 'border-primary/70 bg-primary/15 text-primary'
                                  : 'border-border/80 bg-surface text-muted-foreground hover:text-foreground',
                              )}
                            >
                              {mb >= 1024 ? `${mb / 1024}G` : `${mb}M`}
                            </button>
                          ))}
                        </div>
                      </Field>
                      <Field>
                        <FieldLabel htmlFor="deploy-cpu">CPU (cores)</FieldLabel>
                        <Input
                          id="deploy-cpu"
                          size="compact"
                          type="number"
                          step="any"
                          min={0.01}
                          max={64}
                          value={cpuCores}
                          onChange={(e) => setCpuCores(e.target.value)}
                          placeholder="No limit"
                          className="font-mono"
                        />
                      </Field>
                    </div>

                    <Field>
                      <FieldLabel htmlFor="deploy-vol">Persistent Volumes</FieldLabel>
                      <div className="flex items-center gap-2">
                        <Input
                          id="deploy-vol"
                          size="compact"
                          type="text"
                          value={volumeInput}
                          onChange={(e) => setVolumeInput(e.target.value)}
                          onKeyDown={(e) => {
                            if (e.key === 'Enter') {
                              e.preventDefault()
                              const clean = volumeInput.trim()
                              if (clean.startsWith('/') && !volumes.includes(clean)) {
                                setVolumes((prev) => [...prev, clean])
                                setVolumeInput('')
                              }
                            }
                          }}
                          placeholder="/data or /app/uploads"
                          className="flex-1 font-mono"
                        />
                        <Button
                          type="button"
                          variant="secondary"
                          size="compact"
                          leadingIcon={Plus}
                          disabled={!volumeInput.trim().startsWith('/')}
                          onClick={() => {
                            const clean = volumeInput.trim()
                            if (clean.startsWith('/') && !volumes.includes(clean)) {
                              setVolumes((prev) => [...prev, clean])
                              setVolumeInput('')
                            }
                          }}
                        >
                          Add
                        </Button>
                      </div>
                      {volumes.length > 0 && (
                        <div className="mt-2 flex flex-wrap gap-1.5">
                          {volumes.map((v) => (
                            <span
                              key={v}
                              className="inline-flex items-center gap-1.5 rounded-md border border-border bg-surface px-2 py-0.5 font-mono text-[12px] text-foreground"
                            >
                              <HardDrive className="size-3 text-primary" />
                              {v}
                              <button
                                type="button"
                                onClick={() => setVolumes((prev) => prev.filter((x) => x !== v))}
                                aria-label={`Remove volume ${v}`}
                                className="text-muted-foreground hover:text-fail"
                              >
                                <X className="size-3" />
                              </button>
                            </span>
                          ))}
                        </div>
                      )}
                    </Field>
                    </>
                    )}
                  </div>
                )}
              </div>
              )}

              {/* Persistent live local build & layer upload log output */}
              {activeJob && <LocalBuildLogPanel job={activeJob} compact />}
            </div>
          )}
        </form>

        {/* Footer navigation */}
        <DialogFooter className="mt-0 shrink-0 justify-between border-t border-border/80 bg-surface/60 px-6 py-3.5">
          <div>
            {step > 0 ? (
              <Button
                type="button"
                variant="ghost"
                leadingIcon={ArrowLeft}
                disabled={busy || Boolean(createdApp)}
                onClick={() => goToStep(0)}
              >
                Back
              </Button>
            ) : (
              <Button
                type="button"
                variant="ghost"
                disabled={busy}
                onClick={() => {
                  void desktopApi.cancelGithubConnect()
                  onClose()
                }}
              >
                Cancel
              </Button>
            )}
          </div>

          <div className="flex flex-wrap items-center gap-3">
            {step === 1 && !effectiveBuildLocally && sourceMode !== 'local' && !createdApp && (
              <label className="inline-flex cursor-pointer items-center gap-2 text-[12.5px] text-muted-foreground select-none">
                <Checkbox
                  checked={deployNow}
                  onCheckedChange={(v) => setDeployNow(Boolean(v))}
                />
                Deploy right after creating
              </label>
            )}
            {step === 1 && activeJob?.status === 'running' && (
              <Button
                type="button"
                variant="secondary"
                leadingIcon={Square}
                onClick={() => void cancelLocalBuildJob(activeJob.id)}
              >
                Cancel Build
              </Button>
            )}
            {step === 1 && createdApp && activeJob?.status === 'running' && (
              <Button
                type="button"
                variant="tertiary"
                onClick={() => {
                  onDeployed(createdApp, 'local-git')
                  onClose()
                }}
              >
                Continue in App
              </Button>
            )}
            {step === 0 ? (
              <Button
                type="submit"
                form="deploy-app-form"
                variant="primary"
                trailingIcon={ArrowRight}
                disabled={!sourceValid}
              >
                Continue
              </Button>
            ) : (
              <Button
                type="submit"
                form="deploy-app-form"
                variant="primary"
                leadingIcon={effectiveBuildLocally ? Hammer : Rocket}
                loading={busy}
                disabled={busy || !configValid}
              >
                {activeJob?.status === 'running'
                  ? stageLabel(activeJob.stage, activeJob.mode)
                  : createdApp && activeJob?.status === 'failed'
                    ? effectiveBuildLocally
                      ? 'Retry Local Build'
                      : 'Retry Upload'
                    : isLocalBinary
                      ? 'Upload Binary & Deploy'
                      : effectiveBuildLocally
                        ? 'Build Locally & Deploy'
                        : sourceMode === 'local'
                          ? 'Upload & Deploy'
                          : deployNow
                            ? 'Create & Deploy'
                            : 'Create App'}
              </Button>
            )}
          </div>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  )
}
