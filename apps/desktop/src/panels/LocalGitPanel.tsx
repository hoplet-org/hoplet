import { useQuery, useQueryClient } from '@tanstack/react-query'
import { open } from '@tauri-apps/plugin-dialog'
import {
  AlertTriangle,
  ChevronDown,
  ChevronRight,
  Cpu,
  FolderGit2,
  FolderOpen,
  GitBranch,
  GitCommitHorizontal,
  Hammer,
  Lock,
  RefreshCw,
  Rocket,
  Unlink,
} from 'lucide-react'
import { useCallback, useEffect, useMemo, useState } from 'react'
import { toast } from 'sonner'
import { Panel } from '@rig/ui/app/page'
import { Badge } from '@rig/ui/badge'
import { Banner, BannerDescription } from '@rig/ui/banner'
import { Button } from '@rig/ui/button'
import { Field, FieldDescription, FieldLabel } from '@rig/ui/field'
import { Input } from '@rig/ui/input'
import { LocalBuildLogPanel } from './LocalBuildLogPanel'
import { SegmentedControl } from '../components/SegmentedControl'
import { desktopApi } from '@/lib/ipc'
import {
  clearLinkedAppFolder,
  findMatchingLocalRepos,
  getLinkedAppFolder,
  loadExtraScanRoots,
  setLinkedAppFolder,
  stageLabel,
  startLocalDeployJob,
  suggestPreviewNameFromBranch,
  useAppLocalBuildJobs,
  type LocalDeployTargetKind,
} from '@/lib/localBuilds'
import type {
  App,
  LocalGitStatus,
} from '@/lib/types'
import { cn } from '@rig/ui/lib/utils'

interface LocalGitPanelProps {
  serverId: string
  app: App
  canDeploy?: boolean
  initialTarget?: LocalDeployTargetKind
  onDeployed?: (deploymentId: string | null | undefined, targetAppId: string) => void
  onOpenPreviews?: () => void
  onRefreshServer?: () => void
}

export function LocalGitPanel({
  serverId,
  app,
  canDeploy = true,
  initialTarget = 'main',
  onDeployed,
  onOpenPreviews,
  onRefreshServer,
}: LocalGitPanelProps) {
  const qc = useQueryClient()
  const { runningJob, latestJob } = useAppLocalBuildJobs(serverId, app.id)
  const isBuildingOrUploading = Boolean(runningJob)

  const [linkedPath, setLinkedPath] = useState<string>(
    () => getLinkedAppFolder(serverId, app.id) ?? '',
  )
  const [manualPath, setManualPath] = useState('')
  const [autoMatched, setAutoMatched] = useState(false)

  const [status, setStatus] = useState<LocalGitStatus | null>(null)
  const [inspecting, setInspecting] = useState(false)
  const [inspectError, setInspectError] = useState<string | null>(null)
  const [dockerfile, setDockerfile] = useState(app.dockerfile_path || 'Dockerfile')
  const [showDiff, setShowDiff] = useState(false)

  const [targetKind, setTargetKind] = useState<LocalDeployTargetKind>(
    app.parent_app_id ? 'main' : initialTarget,
  )
  const [previewName, setPreviewName] = useState('')
  const [previewTouched, setPreviewTouched] = useState(false)

  const canDeployPreview = !app.parent_app_id
  const extraRoots = useMemo(() => loadExtraScanRoots(), [])

  const buildEnvQuery = useQuery({
    queryKey: ['desktop', 'local-build-env'],
    queryFn: () => desktopApi.checkLocalBuildEnv(),
    staleTime: 60_000,
  })
  const buildEnv = buildEnvQuery.data ?? null

  const discoveredReposQuery = useQuery({
    queryKey: ['desktop', 'local-repos', ...extraRoots],
    queryFn: () => desktopApi.discoverLocalRepos(extraRoots.length > 0 ? extraRoots : undefined),
    enabled: !linkedPath,
    staleTime: 60_000,
  })
  const scanningMatch = !linkedPath && discoveredReposQuery.isFetching
  const matchingCandidates = useMemo(
    () => (!linkedPath ? findMatchingLocalRepos(app, discoveredReposQuery.data ?? []) : []),
    [app, discoveredReposQuery.data, linkedPath],
  )

  const diffQuery = useQuery({
    queryKey: ['desktop', 'local-git-diff', linkedPath, status?.dirty_files],
    queryFn: () => desktopApi.inspectLocalGitDiff(linkedPath),
    enabled: Boolean(linkedPath && showDiff && status?.is_git_repo && (status?.dirty_files ?? 0) > 0),
    staleTime: 10_000,
  })

  const previewsQuery = useQuery({
    queryKey: ['desktop', serverId, 'app-previews', app.id],
    queryFn: () => desktopApi.listAppPreviews(serverId, app.id),
    enabled: canDeployPreview,
  })
  const existingPreviews = previewsQuery.data ?? []

  useEffect(() => {
    if (!app.parent_app_id && initialTarget) {
      setTargetKind(initialTarget)
    }
  }, [app.parent_app_id, initialTarget])

  // Keep local linked folder in sync when switching between apps.
  useEffect(() => {
    const saved = getLinkedAppFolder(serverId, app.id) ?? ''
    setLinkedPath(saved)
    setManualPath(saved)
    setAutoMatched(false)
    setStatus(null)
    setInspectError(null)
    setShowDiff(false)
    setDockerfile(app.dockerfile_path || 'Dockerfile')
    setPreviewTouched(false)
  }, [serverId, app.id, app.dockerfile_path])

  const inspect = useCallback(
    async (path: string) => {
      const trimmed = path.trim()
      if (!trimmed) return
      setInspecting(true)
      setInspectError(null)
      try {
        const info = await desktopApi.inspectLocalGit(trimmed)
        setStatus(info)
        setDockerfile(info.has_dockerfile ? app.dockerfile_path || 'Dockerfile' : '')
        if (!previewTouched) {
          const suggested = suggestPreviewNameFromBranch(info.branch)
          if (suggested) setPreviewName(suggested)
        }
      } catch (e) {
        setStatus(null)
        setInspectError(String(e))
      } finally {
        setInspecting(false)
      }
    },
    [app.dockerfile_path, previewTouched],
  )

  // Inspect whenever linkedPath changes.
  useEffect(() => {
    if (linkedPath) {
      void inspect(linkedPath)
    }
  }, [linkedPath, inspect])

  // Auto-link when exactly one local repository matches THIS app.
  useEffect(() => {
    if (linkedPath || matchingCandidates.length !== 1) return
    const only = matchingCandidates[0]!
    setLinkedAppFolder(serverId, app.id, only.path)
    setLinkedPath(only.path)
    setManualPath(only.path)
    setAutoMatched(true)
  }, [app.id, linkedPath, matchingCandidates, serverId])

  function linkFolder(path: string, isAuto = false) {
    const trimmed = path.trim()
    if (!trimmed) return
    setLinkedAppFolder(serverId, app.id, trimmed)
    setLinkedPath(trimmed)
    setManualPath(trimmed)
    setAutoMatched(isAuto)
    setShowDiff(false)
  }

  function unlinkFolder() {
    if (isBuildingOrUploading) return
    clearLinkedAppFolder(serverId, app.id)
    setLinkedPath('')
    setManualPath('')
    setAutoMatched(false)
    setStatus(null)
    setInspectError(null)
    setShowDiff(false)
  }

  async function pickFolder() {
    if (isBuildingOrUploading) return
    const selected = await open({
      directory: true,
      multiple: false,
      title: `Link local folder for ${app.name}`,
    })
    if (typeof selected === 'string' && selected.trim()) {
      linkFolder(selected, false)
    }
  }

  async function pickAndDeployBinary() {
    if (!canDeploy || isBuildingOrUploading) return
    if (targetKind === 'preview' && !sanitizedPreviewName) {
      toast.error('Enter a preview name first (e.g. quick-fix or pr-42)')
      return
    }
    const selected = await open({
      directory: false,
      multiple: false,
      title: `Select pre-compiled Linux ELF binary for ${app.name}`,
    })
    if (typeof selected !== 'string' || !selected.trim()) return

    startLocalDeployJob({
      serverId,
      appId: app.id,
      appName: app.name,
      binaryPath: selected.trim(),
      mode: 'binary',
      targetKind,
      previewName: targetKind === 'preview' ? sanitizedPreviewName : undefined,
      gitBranch: status?.branch ?? null,
      onComplete: () => {
        void qc.invalidateQueries({ queryKey: ['desktop', serverId, 'app', app.id] })
        void qc.invalidateQueries({ queryKey: ['desktop', serverId, 'app-previews', app.id] })
        onRefreshServer?.()
      },
    })
  }

  const canBuildLocally = Boolean(
    canDeploy &&
      buildEnv?.engine &&
      (Boolean(dockerfile.trim()) ||
        status?.has_dockerfile ||
        (buildEnv.has_buildx && (buildEnv.has_railpack || buildEnv.can_auto_fetch_railpack))),
  )

  const canShallowCloneBuildLocally = Boolean(
    canDeploy &&
      app.source_kind === 'git' &&
      app.git_url &&
      buildEnv?.engine &&
      (Boolean(app.dockerfile_path?.trim()) ||
        (buildEnv.has_buildx && (buildEnv.has_railpack || buildEnv.can_auto_fetch_railpack))),
  )

  function triggerShallowCloneLocalBuild() {
    if (!canDeploy || isBuildingOrUploading || !app.git_url) return
    startLocalDeployJob({
      serverId,
      appId: app.id,
      appName: app.name,
      gitUrl: app.git_url,
      gitBranch: app.git_branch ?? null,
      dockerfilePath: app.dockerfile_path?.trim() || undefined,
      mode: 'local',
      targetKind: 'main',
      onComplete: () => {
        void qc.invalidateQueries({ queryKey: ['desktop', serverId, 'app', app.id] })
        void qc.invalidateQueries({ queryKey: ['desktop', serverId, 'app-previews', app.id] })
        onRefreshServer?.()
      },
    })
  }

  const sanitizedPreviewName = useMemo(
    () =>
      previewName
        .trim()
        .toLowerCase()
        .replace(/[^a-z0-9-]+/g, '-')
        .replace(/^-+|-+$/g, ''),
    [previewName],
  )

  const previewTargetInvalid = targetKind === 'preview' && !sanitizedPreviewName

  function triggerDeploy(mode: 'local' | 'remote') {
    if (!canDeploy || isBuildingOrUploading) return
    const path = linkedPath.trim()
    if (!path) return
    if (targetKind === 'preview' && !sanitizedPreviewName) {
      toast.error('Enter a preview name (e.g. quick-fix or pr-42)')
      return
    }

    startLocalDeployJob({
      serverId,
      appId: app.id,
      appName: app.name,
      repoPath: path,
      dockerfilePath: dockerfile.trim() || undefined,
      mode,
      targetKind,
      previewName: targetKind === 'preview' ? sanitizedPreviewName : undefined,
      gitBranch: status?.branch ?? null,
      onComplete: () => {
        void qc.invalidateQueries({ queryKey: ['desktop', serverId, 'app', app.id] })
        void qc.invalidateQueries({ queryKey: ['desktop', serverId, 'app-previews', app.id] })
        onRefreshServer?.()
      },
    })
  }

  const activeStageText = runningJob ? stageLabel(runningJob.stage, runningJob.mode) : null

  return (
    <div className="space-y-3.5">
      {!canDeploy && (
        <Banner status="info" size="compact" icon={Lock}>
          <BannerDescription>
            Read-only viewer role — local builds and uploads require Developer or Admin access.
          </BannerDescription>
        </Banner>
      )}

      {/* Linked Local Folder Panel (flattened sections with hairline dividers, zero nested cards) */}
      <Panel
        title={`Local Workspace · ${app.name}`}
        flush={Boolean(linkedPath)}
        actions={
          <div className="flex items-center gap-1.5">
            {linkedPath && (
              <>
                <Button
                  type="button"
                  variant="ghost"
                  size="compact"
                  leadingIcon={RefreshCw}
                  loading={inspecting}
                  disabled={isBuildingOrUploading}
                  onClick={() => void inspect(linkedPath)}
                >
                  Refresh
                </Button>
                <Button
                  type="button"
                  variant="ghost"
                  size="compact"
                  leadingIcon={Unlink}
                  disabled={isBuildingOrUploading || !canDeploy}
                  onClick={unlinkFolder}
                  title="Unlink this folder from this app"
                >
                  Unlink
                </Button>
              </>
            )}
            <Button
              type="button"
              variant="ghost"
              size="compact"
              leadingIcon={Cpu}
              disabled={!canDeploy || isBuildingOrUploading || previewTargetInvalid}
              title={
                !canDeploy
                  ? 'Deploying requires Developer or Admin access'
                  : 'Upload a pre-compiled Linux ELF binary directly (zero Dockerfile)'
              }
              onClick={() => void pickAndDeployBinary()}
            >
              Deploy Binary…
            </Button>
            <Button
              type="button"
              variant="secondary"
              size="compact"
              leadingIcon={FolderOpen}
              disabled={isBuildingOrUploading || !canDeploy}
              onClick={() => void pickFolder()}
            >
              {linkedPath ? 'Change Folder…' : 'Choose Folder…'}
            </Button>
          </div>
        }
      >
        {!linkedPath ? (
          <div className="space-y-3.5">
            <form
              onSubmit={(e) => {
                e.preventDefault()
                if (canDeploy && manualPath.trim()) linkFolder(manualPath, false)
              }}
              className="flex gap-2.5"
            >
              <Input
                type="text"
                aria-label={`Local checkout folder path for ${app.name}`}
                value={manualPath}
                disabled={isBuildingOrUploading || !canDeploy}
                onChange={(e) => setManualPath(e.target.value)}
                placeholder={`/path/to/${app.slug}`}
                className="flex-1 font-mono"
              />
              <Button
                type="submit"
                variant="primary"
                leadingIcon={FolderGit2}
                disabled={!canDeploy || isBuildingOrUploading || !manualPath.trim()}
              >
                Link Folder
              </Button>
            </form>

            {scanningMatch ? (
              <div className="py-2 text-[12.5px] text-muted-foreground">
                Looking for a local checkout matching{' '}
                <span className="font-mono text-foreground">{app.name}</span>
                {app.git_url ? ` (${app.git_url})` : ''}…
              </div>
            ) : matchingCandidates.length > 0 ? (
              <div className="space-y-2">
                <div className="text-[12px] font-medium text-muted-foreground">
                  Matching local checkouts ({matchingCandidates.length})
                </div>
                <div className="divide-y divide-border/80 overflow-hidden rounded-lg border border-border/80">
                  {matchingCandidates.map((r) => (
                    <button
                      key={r.path}
                      type="button"
                      disabled={!canDeploy || isBuildingOrUploading}
                      onClick={() => linkFolder(r.path, false)}
                      className="flex w-full items-center justify-between gap-2 px-3.5 py-2 text-left text-[13px] transition-colors hover:bg-hover disabled:opacity-50"
                    >
                      <div className="min-w-0">
                        <div className="flex items-center gap-2 font-medium text-foreground">
                          <span className="truncate">{r.name}</span>
                          {r.branch && (
                            <Badge variant="solid" color="gray" size="compact" className="font-mono">
                              {r.branch}
                            </Badge>
                          )}
                        </div>
                        <div className="truncate font-mono text-[11.5px] text-muted-foreground">
                          {r.path}
                        </div>
                      </div>
                      <Badge variant="solid" color="emerald" size="compact" className="shrink-0">
                        Link
                      </Badge>
                    </button>
                  ))}
                </div>
              </div>
            ) : (
              <div className="space-y-2.5 border-t border-border/70 pt-3 text-[12.5px] text-muted-foreground">
                <div>
                  No local checkout matching{' '}
                  <span className="font-mono text-foreground">{app.name}</span> was auto-detected.
                  Enter a path above or click <strong className="text-foreground">Choose Folder…</strong>
                </div>
                {app.source_kind === 'git' && app.git_url && (
                  <div className="flex flex-wrap items-center justify-between gap-2 border-t border-border/60 pt-2.5">
                    <span className="min-w-0 truncate text-[12px]">
                      Shallow-clone{' '}
                      <span className="font-mono text-foreground">{app.git_url}</span>
                      {app.git_branch ? ` (${app.git_branch})` : ''} and build locally:
                    </span>
                    <Button
                      type="button"
                      variant="secondary"
                      size="compact"
                      leadingIcon={Hammer}
                      loading={isBuildingOrUploading}
                      disabled={isBuildingOrUploading || !canShallowCloneBuildLocally}
                      onClick={triggerShallowCloneLocalBuild}
                    >
                      {isBuildingOrUploading
                        ? activeStageText
                        : 'Clone & Build Locally'}
                    </Button>
                  </div>
                )}
              </div>
            )}
          </div>
        ) : (
          <div className="divide-y divide-border/80 text-[13px]">
            {/* Row 1: Path, Git branch/HEAD, stacks */}
            <div className="space-y-2 px-5 py-3.5">
              <div className="flex flex-wrap items-center justify-between gap-2">
                <div className="flex min-w-0 items-center gap-2">
                  <FolderGit2 className="size-4 shrink-0 text-primary" />
                  <span className="truncate font-mono text-[12.5px] text-foreground" title={linkedPath}>
                    {linkedPath}
                  </span>
                </div>
                <div className="flex shrink-0 items-center gap-1.5">
                  {autoMatched && (
                    <Badge variant="solid" color="emerald" size="compact">
                      Auto-matched
                    </Badge>
                  )}
                  {status?.stacks.map((s) => (
                    <Badge
                      key={s}
                      variant="solid"
                      color="gray"
                      size="compact"
                      className="font-mono"
                    >
                      {s}
                    </Badge>
                  ))}
                </div>
              </div>

              {inspectError && (
                <Banner status="error" contrast="high" size="compact">
                  <BannerDescription>{inspectError}</BannerDescription>
                </Banner>
              )}

              {status && (
                <div className="flex flex-wrap items-center gap-x-4 gap-y-1 text-[12.5px]">
                  <div className="flex items-center gap-1.5 font-mono text-foreground">
                    <GitBranch className="size-3.5 text-primary" />
                    <span>
                      {status.branch ?? (status.is_git_repo ? 'detached HEAD' : 'plain folder')}
                    </span>
                  </div>
                  {status.head_sha && (
                    <div className="flex min-w-0 items-center gap-1.5 font-mono text-muted-foreground">
                      <GitCommitHorizontal className="size-3.5 shrink-0" />
                      <span className="shrink-0 text-foreground">{status.head_sha}</span>
                      {status.head_subject && (
                        <span className="max-w-md truncate font-sans">{status.head_subject}</span>
                      )}
                    </div>
                  )}
                  {status.remote_url && (
                    <span className="truncate font-mono text-[11.5px] text-muted-foreground">
                      {status.remote_url}
                    </span>
                  )}
                </div>
              )}

              {status && (status.dirty_files > 0 || status.unpushed_commits > 0) && (
                <div className="space-y-2 pt-1">
                  <div className="flex flex-wrap items-center justify-between gap-2 rounded-lg border border-amber-500/30 bg-amber-500/8 px-3 py-2 text-[12px] text-amber-200/95">
                    <div className="flex items-center gap-2">
                      <AlertTriangle className="size-3.5 shrink-0 text-amber-400" />
                      <span>
                        {status.dirty_files > 0 && (
                          <>
                            <span className="tabular-nums">{status.dirty_files}</span> uncommitted{' '}
                            {status.dirty_files === 1 ? 'file' : 'files'} (working copy will be
                            built/uploaded directly)
                          </>
                        )}
                        {status.dirty_files > 0 && status.unpushed_commits > 0 ? ' · ' : ''}
                        {status.unpushed_commits > 0 && (
                          <>
                            <span className="tabular-nums">{status.unpushed_commits}</span> unpushed{' '}
                            {status.unpushed_commits === 1 ? 'commit' : 'commits'}
                          </>
                        )}
                      </span>
                    </div>
                    {status.is_git_repo && status.dirty_files > 0 && (
                      <button
                        type="button"
                        onClick={() => setShowDiff((v) => !v)}
                        className="inline-flex shrink-0 items-center gap-1 font-medium text-foreground underline-offset-4 hover:underline"
                      >
                        {showDiff ? (
                          <ChevronDown className="size-3.5" />
                        ) : (
                          <ChevronRight className="size-3.5" />
                        )}
                        {showDiff ? 'Hide diff' : 'Inspect changes'}
                      </button>
                    )}
                  </div>

                  {showDiff && (
                    <div className="space-y-2 rounded-lg border border-border/80 bg-surface/80 p-3">
                      {diffQuery.isPending ? (
                        <div className="text-[12px] text-muted-foreground">Loading git diff…</div>
                      ) : diffQuery.data ? (
                        <>
                          {diffQuery.data.files.length > 0 && (
                            <ul className="max-h-28 space-y-0.5 overflow-y-auto font-mono text-[11.5px]">
                              {diffQuery.data.files.map((f) => (
                                <li key={`${f.status}:${f.path}`} className="flex items-center gap-2">
                                  <span className="w-6 shrink-0 text-amber-400">{f.status}</span>
                                  <span className="truncate text-foreground">{f.path}</span>
                                </li>
                              ))}
                            </ul>
                          )}
                          {diffQuery.data.diff && (
                            <pre className="max-h-44 overflow-auto rounded-md bg-terminal p-2.5 font-mono text-[11px] leading-relaxed text-terminal-foreground">
                              {diffQuery.data.diff}
                              {diffQuery.data.truncated ? '\n… (diff truncated at 32 KiB)' : ''}
                            </pre>
                          )}
                        </>
                      ) : (
                        <div className="text-[12px] text-muted-foreground">
                          Could not load diff.
                        </div>
                      )}
                    </div>
                  )}
                </div>
              )}
            </div>

            {/* Row 2: Deploy Target (Main vs Preview) */}
            {status && canDeployPreview && (
              <div className="space-y-2.5 px-5 py-3">
                <div className="flex flex-wrap items-center justify-between gap-2">
                  <span className="text-[12.5px] font-medium text-foreground">Deploy Target</span>
                  <SegmentedControl<LocalDeployTargetKind>
                    aria-label="Deploy target"
                    disabled={isBuildingOrUploading || !canDeploy}
                    value={targetKind}
                    onChange={setTargetKind}
                    options={[
                      { value: 'main', label: 'Main (Production)' },
                      { value: 'preview', label: 'Preview', icon: GitBranch },
                    ]}
                  />
                </div>

                {targetKind === 'preview' && (
                  <div className="space-y-2 pt-1">
                    <Field>
                      <FieldLabel htmlFor="local-preview-name">Preview name</FieldLabel>
                      <Input
                        id="local-preview-name"
                        type="text"
                        disabled={isBuildingOrUploading || !canDeploy}
                        value={previewName}
                        onChange={(e) => {
                          setPreviewName(e.target.value)
                          setPreviewTouched(true)
                        }}
                        placeholder="quick-fix, feat-hero, pr-42…"
                        className="font-mono"
                      />
                      <FieldDescription>
                        Deploys an isolated preview without touching production.
                      </FieldDescription>
                    </Field>

                    {existingPreviews.length > 0 && (
                      <div className="flex flex-wrap items-center gap-1.5 text-[12px]">
                        <span className="text-muted-foreground">Active previews:</span>
                        {existingPreviews.map((p) => (
                          <button
                            key={p.id}
                            type="button"
                            disabled={isBuildingOrUploading || !canDeploy}
                            onClick={() => {
                              setPreviewName(p.preview_name)
                              setPreviewTouched(true)
                            }}
                            className={cn(
                              'rounded-md border px-2 py-0.5 font-mono text-[11.5px] transition-colors disabled:opacity-50',
                              sanitizedPreviewName === p.preview_name
                                ? 'border-primary/70 bg-primary/15 text-primary'
                                : 'border-border/80 bg-card text-muted-foreground hover:text-foreground',
                            )}
                          >
                            {p.preview_name}
                          </button>
                        ))}
                      </div>
                    )}
                  </div>
                )}
              </div>
            )}

            {/* Row 3: Dockerfile + Deploy CTAs + Local Engine Status */}
            {status && (
              <div className="space-y-3 px-5 py-3.5">
                <div className="flex flex-wrap items-end justify-between gap-3">
                  <Field className="w-64">
                    <FieldLabel htmlFor="local-git-df">
                      Dockerfile <span className="opacity-70">(empty = auto-detect)</span>
                    </FieldLabel>
                    <Input
                      id="local-git-df"
                      type="text"
                      disabled={isBuildingOrUploading || !canDeploy}
                      value={dockerfile}
                      onChange={(e) => setDockerfile(e.target.value)}
                      placeholder="Dockerfile"
                      className="font-mono"
                    />
                  </Field>

                  <div className="flex flex-wrap items-center gap-2">
                    <Button
                      type="button"
                      variant={canBuildLocally ? 'primary' : 'secondary'}
                      leadingIcon={Hammer}
                      loading={runningJob?.mode === 'local'}
                      disabled={!canDeploy || isBuildingOrUploading || !canBuildLocally || previewTargetInvalid}
                      title={
                        !canDeploy
                          ? 'Deploying requires Developer or Admin access'
                          : isBuildingOrUploading
                            ? `Already running: ${activeStageText}`
                            : !buildEnv?.engine
                              ? 'Install Docker or Podman locally to build images on this machine'
                              : !canBuildLocally
                                ? 'Install Docker Buildx (or add a Dockerfile) to build locally without a Dockerfile'
                                : previewTargetInvalid
                                  ? 'Enter a preview name first'
                                  : `Build OCI image locally via ${buildEnv.engine}${buildEnv.has_buildx ? ' + buildx' : ''} and upload only changed layers`
                      }
                      onClick={() => triggerDeploy('local')}
                    >
                      {runningJob?.mode === 'local'
                        ? activeStageText
                        : targetKind === 'preview'
                          ? 'Build Locally → Preview'
                          : 'Build Locally & Deploy'}
                    </Button>
                    <Button
                      type="button"
                      variant={canBuildLocally ? 'secondary' : 'primary'}
                      leadingIcon={Rocket}
                      loading={runningJob?.mode === 'remote'}
                      disabled={!canDeploy || isBuildingOrUploading || previewTargetInvalid}
                      title={
                        !canDeploy
                          ? 'Deploying requires Developer or Admin access'
                          : isBuildingOrUploading
                            ? `Already running: ${activeStageText}`
                            : previewTargetInvalid
                              ? 'Enter a preview name first'
                              : 'Upload deduplicated source files and build on the server'
                      }
                      onClick={() => triggerDeploy('remote')}
                    >
                      {runningJob?.mode === 'remote'
                        ? activeStageText
                        : targetKind === 'preview'
                          ? 'Upload → Preview'
                          : 'Upload & Build on Server'}
                    </Button>
                  </div>
                </div>

                {buildEnv && (
                  <div className="flex flex-wrap items-center gap-2 text-[12px] text-muted-foreground">
                    <span>Local builder:</span>
                    {buildEnv.engine ? (
                      <>
                        <Badge variant="solid" color="blue" size="compact" className="font-mono">
                          {buildEnv.engine}
                          {buildEnv.has_buildx ? ' + buildx' : ''}
                        </Badge>
                        <span>
                          Builds on this machine and uploads only changed layers to the server.
                        </span>
                      </>
                    ) : (
                      <>
                        <Badge variant="solid" color="amber" size="compact">
                          no local Docker / Podman detected
                        </Badge>
                        <span>
                          Install Docker or Podman to build locally, or use Upload &amp; Build on
                          Server.
                        </span>
                      </>
                    )}
                  </div>
                )}
              </div>
            )}
          </div>
        )}
      </Panel>

      {/* Persistent live & recent build/upload logs (survives tab switches and navigation) */}
      {latestJob && (
        <LocalBuildLogPanel
          job={latestJob}
          onOpenDeployment={(depId, targetAppId) => onDeployed?.(depId, targetAppId)}
          onOpenPreview={onOpenPreviews}
        />
      )}
    </div>
  )
}
