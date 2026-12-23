/**
 * Persistent local build & upload job store + per-app local folder linking.
 *
 * Lives outside React component trees so switching tabs, closing DeployModal,
 * or navigating across views NEVER cancels a build/upload, NEVER re-enables
 * deploy buttons prematurely, and NEVER drops live or finished build logs.
 */
import { useSyncExternalStore } from 'react'
import { toast } from '@hoplet/ui/toast'
import { formatBytes } from './format'
import { desktopApi } from './ipc'
import type { App, DiscoveredRepo, LocalBuildProgress } from './types'

const MAX_LOG_LINES = 1000
const MAX_RETAINED_JOBS = 20

export type LocalDeployTargetKind = 'main' | 'preview'
export type LocalDeployMode = 'local' | 'remote' | 'binary'
export type LocalBuildJobStatus = 'running' | 'succeeded' | 'failed' | 'cancelled'

const EXTRA_ROOTS_STORAGE_KEY = 'hoplet.desktop.localScanRoots'

export function loadExtraScanRoots(): string[] {
  try {
    const raw = localStorage.getItem(EXTRA_ROOTS_STORAGE_KEY)
    if (!raw) return []
    const parsed = JSON.parse(raw)
    return Array.isArray(parsed)
      ? parsed.filter((x): x is string => typeof x === 'string' && x.trim().length > 0)
      : []
  } catch {
    return []
  }
}

export function saveExtraScanRoots(roots: string[]): void {
  try {
    localStorage.setItem(EXTRA_ROOTS_STORAGE_KEY, JSON.stringify(roots))
  } catch {
    // ignore storage quota errors
  }
}

export interface LocalBuildJob {
  id: string
  serverId: string
  /** Parent/primary app id (used for grouping in AppsView). */
  appId: string
  /** Actual target app id deployed to (equals appId for main, or preview.id for preview). */
  targetAppId: string
  appName: string
  targetKind: LocalDeployTargetKind
  previewName?: string
  previewUrl?: string | null
  repoPath: string
  mode: LocalDeployMode
  status: LocalBuildJobStatus
  stage: string
  logs: LocalBuildProgress[]
  startedAt: number
  finishedAt?: number
  deploymentId?: string | null
  summary?: string | null
  error?: string | null
}

// ---------------------------------------------------------------------------
// Per-app linked local folder persistence & matching
// ---------------------------------------------------------------------------

function appFolderKey(serverId: string, appId: string) {
  return `hoplet.desktop.appLocalDir.${serverId}.${appId}`
}

export function getLinkedAppFolder(serverId: string, appId: string): string | null {
  try {
    const val = localStorage.getItem(appFolderKey(serverId, appId))
    return val && val.trim() ? val.trim() : null
  } catch {
    return null
  }
}

export function setLinkedAppFolder(serverId: string, appId: string, path: string): void {
  const trimmed = path.trim()
  if (!trimmed) return
  try {
    localStorage.setItem(appFolderKey(serverId, appId), trimmed)
  } catch {
    // ignore storage quota errors
  }
}

export function clearLinkedAppFolder(serverId: string, appId: string): void {
  try {
    localStorage.removeItem(appFolderKey(serverId, appId))
  } catch {
    // ignore
  }
}

/**
 * Normalizes SSH / HTTPS Git URLs into a canonical `host/owner/repo` string
 * so `git@github.com:user/portfolio.git` matches `https://github.com/user/portfolio`.
 */
export function normalizeGitUrl(raw?: string | null): string | null {
  if (!raw) return null
  let s = raw.trim()
  if (!s) return null
  // SCP-style SSH: git@github.com:owner/repo.git
  const scp = /^(?:[^@]+@)?([^:/]+):(.+)$/.exec(s)
  if (scp && !s.includes('://')) {
    s = `${scp[1]}/${scp[2]}`
  } else {
    s = s.replace(/^[a-zA-Z][a-zA-Z0-9+.-]*:\/\//, '')
    s = s.replace(/^[^@/]+@/, '')
  }
  s = s.replace(/\/+$/, '').replace(/\.git$/i, '').toLowerCase()
  return s || null
}

function normalizeName(raw?: string | null): string {
  return (raw ?? '')
    .trim()
    .toLowerCase()
    .replace(/[^a-z0-9]+/g, '-')
    .replace(/^-+|-+$/g, '')
}

/**
 * Finds local repositories that specifically match THIS app (never unrelated repos):
 * 1. Exact `hoplet.toml` app/project match (synced with CLI `hoplet link`).
 * 2. Exact normalized Git remote URL match (`app.git_url` == `repo.remote_url`).
 * 3. Exact repo folder name match against `app.name` or `app.slug`.
 */
export function findMatchingLocalRepos(
  app: Pick<App, 'name' | 'slug' | 'git_url' | 'project_name'>,
  repos: DiscoveredRepo[],
): DiscoveredRepo[] {
  const appSlug = normalizeName(app.slug)
  const appName = normalizeName(app.name)
  const appProject = normalizeName(app.project_name)
  const byHopletToml = repos.filter((r) => {
    const linkedApp = normalizeName(r.hoplet_toml_app)
    if (!linkedApp) return false
    const matchesApp = linkedApp === appSlug || linkedApp === appName
    if (!matchesApp) return false
    const linkedProj = normalizeName(r.hoplet_toml_project)
    return !linkedProj || !appProject || linkedProj === appProject
  })
  if (byHopletToml.length > 0) return byHopletToml

  const appGit = normalizeGitUrl(app.git_url)
  if (appGit) {
    const byUrl = repos.filter((r) => normalizeGitUrl(r.remote_url) === appGit)
    if (byUrl.length > 0) return byUrl
  }
  return repos.filter((r) => {
    const repoNorm = normalizeName(r.name)
    return Boolean(repoNorm && (repoNorm === appSlug || repoNorm === appName))
  })
}

/**
 * Finds an existing non-preview app on this server that corresponds to a discovered
 * local repository (checking saved folder links first, then `hoplet.toml`, then Git remote URL,
 * then name/slug).
 */
export function findMatchingAppForRepo(
  serverId: string,
  repo: Pick<DiscoveredRepo, 'name' | 'path' | 'remote_url' | 'hoplet_toml_app' | 'hoplet_toml_project'>,
  apps: App[],
): App | null {
  const primaryApps = apps.filter((a) => !a.parent_app_id)
  // 1. Explicitly linked local folder
  for (const app of primaryApps) {
    const linked = getLinkedAppFolder(serverId, app.id)
    if (linked && linked === repo.path) return app
  }
  // 2. `hoplet.toml` link match (keeps Desktop aligned with CLI `hoplet link`)
  const tomlApp = normalizeName(repo.hoplet_toml_app)
  if (tomlApp) {
    const tomlProj = normalizeName(repo.hoplet_toml_project)
    const byToml = primaryApps.find((a) => {
      const appMatch = normalizeName(a.slug) === tomlApp || normalizeName(a.name) === tomlApp
      if (!appMatch) return false
      return !tomlProj || normalizeName(a.project_name) === tomlProj
    })
    if (byToml) return byToml
  }
  // 3. Exact Git remote URL match
  const repoGit = normalizeGitUrl(repo.remote_url)
  if (repoGit) {
    const byUrl = primaryApps.find((a) => normalizeGitUrl(a.git_url) === repoGit)
    if (byUrl) return byUrl
  }
  // 4. Exact name / slug match
  const repoNorm = normalizeName(repo.name)
  if (repoNorm) {
    const byName = primaryApps.find(
      (a) => normalizeName(a.slug) === repoNorm || normalizeName(a.name) === repoNorm,
    )
    if (byName) return byName
  }
  return null
}

/**
 * Suggests a DNS-safe preview name from a git branch (skipping main/master/HEAD).
 */
export function suggestPreviewNameFromBranch(branch?: string | null): string {
  if (!branch) return ''
  const trimmed = branch.trim()
  if (
    !trimmed ||
    trimmed === 'HEAD' ||
    trimmed === 'main' ||
    trimmed === 'master' ||
    trimmed === 'production'
  ) {
    return ''
  }
  return trimmed
    .toLowerCase()
    .replace(/[^a-z0-9]+/g, '-')
    .replace(/^-+|-+$/g, '')
    .slice(0, 40)
    .replace(/-+$/, '')
}

export function stageLabel(stage: string, mode: LocalDeployMode): string {
  switch (stage) {
    case 'preview':
      return 'Preparing preview…'
    case 'clone':
      return 'Cloning repository…'
    case 'prepare':
      return 'Preparing build plan…'
    case 'build':
      return 'Building locally…'
    case 'export':
      return 'Exporting image layers…'
    case 'upload':
      return mode === 'local'
        ? 'Uploading layers…'
        : mode === 'binary'
          ? 'Uploading binary…'
          : 'Uploading source…'
    case 'deploy':
      return 'Starting deployment…'
    case 'done':
      return 'Deployed'
    case 'cancelled':
      return 'Cancelled'
    case 'error':
      return 'Failed'
    default:
      return mode === 'local' ? 'Building…' : 'Uploading…'
  }
}

// ---------------------------------------------------------------------------
// Persistent singleton job store
// ---------------------------------------------------------------------------

let jobs: LocalBuildJob[] = []
const listeners = new Set<() => void>()

function emit() {
  for (const l of listeners) l()
}

function subscribe(listener: () => void) {
  listeners.add(listener)
  return () => {
    listeners.delete(listener)
  }
}

function getSnapshot(): LocalBuildJob[] {
  return jobs
}

function updateJob(jobId: string, updater: (job: LocalBuildJob) => LocalBuildJob) {
  jobs = jobs.map((j) => (j.id === jobId ? updater(j) : j))
  emit()
}

function appendLog(jobId: string, evt: LocalBuildProgress) {
  updateJob(jobId, (j) => {
    const nextLogs = [...j.logs, evt]
    return {
      ...j,
      stage: evt.stage || j.stage,
      logs: nextLogs.length > MAX_LOG_LINES ? nextLogs.slice(-MAX_LOG_LINES) : nextLogs,
    }
  })
}

export function isAppBuildRunning(serverId: string, appId: string): boolean {
  return jobs.some((j) => j.serverId === serverId && j.appId === appId && j.status === 'running')
}

export function getActiveJobForApp(serverId: string, appId: string): LocalBuildJob | undefined {
  return jobs.find((j) => j.serverId === serverId && j.appId === appId && j.status === 'running')
}

export function getLatestJobForApp(serverId: string, appId: string): LocalBuildJob | undefined {
  return jobs.find((j) => j.serverId === serverId && j.appId === appId)
}

export function dismissLocalBuildJob(jobId: string): void {
  const target = jobs.find((j) => j.id === jobId)
  if (!target || target.status === 'running') return
  jobs = jobs.filter((j) => j.id !== jobId)
  emit()
}

export async function cancelLocalBuildJob(jobId: string): Promise<void> {
  const target = jobs.find((j) => j.id === jobId)
  if (!target || target.status !== 'running') return
  appendLog(jobId, {
    stage: 'cancelled',
    line: 'Cancelling local build/upload…',
  })
  try {
    await desktopApi.cancelLocalBuild(jobId)
  } catch {
    // ignore if already finished
  }
}

export interface StartLocalDeployOptions {
  serverId: string
  appId: string
  appName: string
  /** Optional local folder path (omit to shallow-clone `gitUrl` into a temporary directory). */
  repoPath?: string
  /** Optional pre-compiled Linux ELF binary path (when `mode === 'binary'`). */
  binaryPath?: string
  /** Optional port override for direct binary deploys. */
  binaryPort?: number
  /** Optional CLI arguments for direct binary deploys. */
  binaryArgs?: string[]
  /** Optional base image override for direct binary deploys. */
  binaryBaseImage?: string
  /** Optional Git repository URL for temporary shallow-clone local builds. */
  gitUrl?: string
  dockerfilePath?: string
  mode: LocalDeployMode
  targetKind: LocalDeployTargetKind
  previewName?: string
  gitBranch?: string | null
  onComplete?: (job: LocalBuildJob) => void
}

/**
 * Starts a local build or source upload job in the persistent global store.
 * Strictly prevents concurrent jobs for the same `(serverId, appId)`.
 */
export function startLocalDeployJob(opts: StartLocalDeployOptions): {
  job: LocalBuildJob
  promise: Promise<LocalBuildJob>
} {
  const existing = getActiveJobForApp(opts.serverId, opts.appId)
  if (existing) {
    toast.info(`A local deploy is already running for ${opts.appName}`)
    return { job: existing, promise: Promise.resolve(existing) }
  }

  const repoPath = opts.repoPath?.trim() ?? ''
  const binaryPath = opts.binaryPath?.trim() ?? ''
  const gitUrl = opts.gitUrl?.trim() ?? ''
  if (repoPath && opts.mode !== 'binary') {
    setLinkedAppFolder(opts.serverId, opts.appId, repoPath)
  }

  const id = `local-${Date.now()}-${Math.random().toString(36).slice(2, 7)}`
  const initialStage =
    opts.targetKind === 'preview'
      ? 'preview'
      : opts.mode === 'binary'
        ? 'upload'
        : !repoPath && gitUrl
          ? 'clone'
          : opts.mode === 'local'
            ? 'prepare'
            : 'upload'

  const sourceDesc = binaryPath || repoPath || gitUrl || opts.appName
  const initialJob: LocalBuildJob = {
    id,
    serverId: opts.serverId,
    appId: opts.appId,
    targetAppId: opts.appId,
    appName: opts.appName,
    targetKind: opts.targetKind,
    previewName: opts.targetKind === 'preview' ? opts.previewName?.trim() : undefined,
    previewUrl: null,
    repoPath: sourceDesc,
    mode: opts.mode,
    status: 'running',
    stage: initialStage,
    logs: [
      {
        stage: initialStage,
        line:
          opts.targetKind === 'preview'
            ? `Preparing preview "${opts.previewName?.trim()}" for ${opts.appName} from ${sourceDesc}…`
            : opts.mode === 'binary'
              ? `Preparing direct Linux ELF binary deploy for ${opts.appName} (${sourceDesc})…`
              : !repoPath && gitUrl
                ? `Cloning ${gitUrl}${opts.gitBranch ? ` (${opts.gitBranch})` : ''} to build ${opts.appName} locally…`
                : opts.mode === 'local'
                  ? `Starting local build for ${opts.appName} from ${sourceDesc}…`
                  : `Scanning & deduplicating files from ${sourceDesc}…`,
      },
    ],
    startedAt: Date.now(),
  }

  // Keep running jobs + most recent finished jobs, removing previous finished jobs for the same app
  // only if we exceed MAX_RETAINED_JOBS.
  jobs = [initialJob, ...jobs].slice(0, MAX_RETAINED_JOBS)
  emit()

  const promise = (async (): Promise<LocalBuildJob> => {
    try {
      let targetAppId = opts.appId
      let previewName = opts.previewName?.trim()
      let previewUrl: string | null = null

      if (opts.targetKind === 'preview') {
        if (!previewName) {
          throw new Error('Preview name is required (e.g. quick-fix or pr-42)')
        }
        const createdPreview = await desktopApi.createAppPreview(opts.serverId, opts.appId, {
          preview_name: previewName,
          git_branch: opts.gitBranch ?? null,
          defer_deploy: true,
        })
        targetAppId = createdPreview.id
        previewName = createdPreview.preview_name
        previewUrl = createdPreview.url ?? null
        updateJob(id, (j) => ({
          ...j,
          targetAppId,
          previewName,
          previewUrl,
        }))
        appendLog(id, {
          stage: 'preview',
          line: previewUrl
            ? `Preview "${previewName}" ready (${previewUrl})`
            : `Preview "${previewName}" ready on server`,
        })
      }

      if (opts.mode === 'local') {
        const res =
          !repoPath && gitUrl
            ? await desktopApi.buildAndDeployGitLocal(
                opts.serverId,
                targetAppId,
                gitUrl,
                opts.gitBranch ?? undefined,
                undefined,
                opts.dockerfilePath?.trim() || undefined,
                (evt) => {
                  appendLog(id, evt)
                },
                id,
              )
            : await desktopApi.buildAndDeployLocalGit(
                opts.serverId,
                targetAppId,
                repoPath,
                opts.dockerfilePath?.trim() || undefined,
                (evt) => {
                  appendLog(id, evt)
                },
                id,
              )
        const transfer =
          res.uploaded_layers > 0
            ? `${res.uploaded_layers}/${res.total_layers} layers · ${formatBytes(res.uploaded_bytes_compressed)}`
            : `all ${res.total_layers} layers cached`
        const summary = `${transfer} · deploy ${res.deployment.id.slice(-6)}`
        updateJob(id, (j) => ({
          ...j,
          status: 'succeeded',
          stage: 'done',
          finishedAt: Date.now(),
          deploymentId: res.deployment.id,
          summary,
        }))
        const label =
          opts.targetKind === 'preview' && previewName
            ? `${opts.appName} (preview: ${previewName})`
            : opts.appName
        toast.success(`Built locally & deployed ${label}`, {
          description: transfer,
        })
      } else if (opts.mode === 'binary') {
        if (!binaryPath) {
          throw new Error('Select a Linux ELF binary file first')
        }
        const dep = await desktopApi.deployLocalBinary(
          opts.serverId,
          targetAppId,
          binaryPath,
          {
            port: opts.binaryPort,
            args: opts.binaryArgs,
            baseImage: opts.binaryBaseImage,
          },
          id,
          (evt) => {
            appendLog(id, evt)
          },
        )
        appendLog(id, {
          stage: 'deploy',
          line: `Binary deployment ${dep.id.slice(-6)} queued on server`,
        })
        updateJob(id, (j) => ({
          ...j,
          status: 'succeeded',
          stage: 'done',
          finishedAt: Date.now(),
          deploymentId: dep.id,
          summary: `Binary wrapped · deploy ${dep.id.slice(-6)}`,
        }))
        const label =
          opts.targetKind === 'preview' && previewName
            ? `${opts.appName} (preview: ${previewName})`
            : opts.appName
        toast.success(`Uploaded binary & deploying ${label}`)
      } else {
        if (!repoPath) {
          throw new Error('A local folder path is required for source upload')
        }
        const dep = await desktopApi.deployLocalGit(
          opts.serverId,
          targetAppId,
          repoPath,
          opts.dockerfilePath?.trim() || undefined,
          id,
          (evt) => {
            appendLog(id, evt)
          },
        )
        appendLog(id, {
          stage: 'deploy',
          line: `Deployment ${dep.id.slice(-6)} queued on server`,
        })
        updateJob(id, (j) => ({
          ...j,
          status: 'succeeded',
          stage: 'done',
          finishedAt: Date.now(),
          deploymentId: dep.id,
          summary: `Uploaded source · deploy ${dep.id.slice(-6)}`,
        }))
        const label =
          opts.targetKind === 'preview' && previewName
            ? `${opts.appName} (preview: ${previewName})`
            : opts.appName
        toast.success(`Uploaded & deploying ${label}`)
      }
    } catch (e) {
      const msg = String(e)
      if (msg.includes('LOCAL_BUILD_CANCELLED')) {
        appendLog(id, {
          stage: 'cancelled',
          line: 'Cancelled by user.',
        })
        updateJob(id, (j) => ({
          ...j,
          status: 'cancelled',
          stage: 'cancelled',
          finishedAt: Date.now(),
          error: null,
        }))
        toast.info(`Cancelled local deploy for ${opts.appName}`)
      } else {
        appendLog(id, {
          stage: 'error',
          line: msg,
        })
        updateJob(id, (j) => ({
          ...j,
          status: 'failed',
          stage: 'error',
          finishedAt: Date.now(),
          error: msg,
        }))
        const firstLine = msg.split('\n')[0]?.slice(0, 140) || 'See build logs for details'
        toast.error(`Local deploy failed for ${opts.appName}`, {
          description: firstLine,
        })
      }
    }

    const finished = jobs.find((j) => j.id === id) ?? initialJob
    opts.onComplete?.(finished)
    return finished
  })()

  return { job: initialJob, promise }
}

export function useLocalBuildJobs(): LocalBuildJob[] {
  return useSyncExternalStore(subscribe, getSnapshot, getSnapshot)
}

export function useAppLocalBuildJobs(serverId: string, appId: string): {
  runningJob: LocalBuildJob | undefined
  latestJob: LocalBuildJob | undefined
  appJobs: LocalBuildJob[]
} {
  const all = useLocalBuildJobs()
  const appJobs = all.filter((j) => j.serverId === serverId && j.appId === appId)
  const runningJob = appJobs.find((j) => j.status === 'running')
  const latestJob = runningJob ?? appJobs[0]
  return { runningJob, latestJob, appJobs }
}
