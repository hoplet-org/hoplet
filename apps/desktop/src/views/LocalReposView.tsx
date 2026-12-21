import { useQuery } from '@tanstack/react-query'
import { useVirtualizer } from '@tanstack/react-virtual'
import { open as openDialog } from '@tauri-apps/plugin-dialog'
import {
  AlertTriangle,
  ArrowUpRight,
  FolderGit2,
  FolderPlus,
  GitBranch,
  GitCommitHorizontal,
  Lock,
  RefreshCw,
  Rocket,
  X,
} from 'lucide-react'
import { useMemo, useRef, useState } from 'react'
import { toast } from 'sonner'
import { Page, Panel } from '@rig/ui/app/page'
import { EmptyState } from '@rig/ui/app/state'
import { Badge } from '@rig/ui/badge'
import { Banner, BannerDescription } from '@rig/ui/banner'
import { Button } from '@rig/ui/button'
import { SearchInput } from '../components/SearchInput'
import { SkeletonRows } from '../components/SkeletonRows'
import { desktopApi } from '@/lib/ipc'
import {
  findMatchingAppForRepo,
  loadExtraScanRoots,
  saveExtraScanRoots,
  setLinkedAppFolder,
} from '@/lib/localBuilds'
import type { App } from '@/lib/types'

interface LocalReposViewProps {
  serverId: string
  serverName: string
  apps: App[]
  canDeploy?: boolean
  onDeployRepo: (path: string, name: string, buildLocally?: boolean) => void
  onOpenExistingApp: (appId: string, tab: 'deployments' | 'local-git') => void
}

function shortenHome(path: string): string {
  return path.replace(/^\/(?:home|Users)\/[^/]+/, '~')
}

export function LocalReposView({
  serverId,
  serverName,
  apps,
  canDeploy = true,
  onDeployRepo,
  onOpenExistingApp,
}: LocalReposViewProps) {
  const [extraRoots, setExtraRoots] = useState<string[]>(loadExtraScanRoots)
  const [search, setSearch] = useState('')
  const listScrollRef = useRef<HTMLDivElement>(null)

  function updateExtraRoots(updater: (prev: string[]) => string[]) {
    setExtraRoots((prev) => {
      const next = updater(prev)
      saveExtraScanRoots(next)
      return next
    })
  }

  const defaultRootsQuery = useQuery({
    queryKey: ['desktop', 'default-scan-roots'],
    queryFn: () => desktopApi.getDefaultScanRoots(),
    staleTime: 300_000,
  })
  const defaultRoots = defaultRootsQuery.data ?? []

  const reposQuery = useQuery({
    queryKey: ['desktop', 'local-repos', ...extraRoots],
    queryFn: async () => {
      try {
        return await desktopApi.discoverLocalRepos(extraRoots.length > 0 ? extraRoots : undefined)
      } catch (e) {
        toast.error(String(e))
        throw e
      }
    },
    staleTime: 60_000,
  })
  const repos = reposQuery.data ?? []
  const scanning = reposQuery.isFetching

  async function addCustomRoot() {
    const selected = await openDialog({
      directory: true,
      multiple: false,
      title: 'Select a parent directory to scan for local repositories',
    })
    if (typeof selected === 'string' && selected.trim()) {
      updateExtraRoots((prev) => Array.from(new Set([...prev, selected.trim()])))
      toast.success(`Added scan root ${selected.trim()}`)
    }
  }

  async function browseAndDeployDirect() {
    if (!canDeploy) return
    const selected = await openDialog({
      directory: true,
      multiple: false,
      title: `Pick any local project folder to deploy to ${serverName}`,
    })
    if (typeof selected === 'string') {
      const name = selected.split('/').filter(Boolean).pop() || 'my-app'
      onDeployRepo(selected, name)
    }
  }

  const filtered = useMemo(() => {
    const q = search.trim().toLowerCase()
    if (!q) return repos
    return repos.filter(
      (r) =>
        r.name.toLowerCase().includes(q) ||
        r.path.toLowerCase().includes(q) ||
        r.stacks.some((s) => s.toLowerCase().includes(q)) ||
        (r.branch && r.branch.toLowerCase().includes(q)),
    )
  }, [repos, search])

  const useVirtual = filtered.length > 20
  const rowVirtualizer = useVirtualizer({
    count: useVirtual ? filtered.length : 0,
    getScrollElement: () => listScrollRef.current,
    estimateSize: () => 86,
    overscan: 8,
  })

  const defaultRootsLabel =
    defaultRoots.length > 0
      ? defaultRoots.map(shortenHome).join(', ')
      : '~/code, ~/projects, ~/src, ~/dev, ~/workspace'

  const renderRepoRow = (repo: (typeof filtered)[number]) => {
    const matchedApp = findMatchingAppForRepo(serverId, repo, apps)
    return (
      <div className="flex flex-wrap items-center justify-between gap-4 px-5 py-3.5 transition-colors duration-80 hover:bg-hover">
        <div className="min-w-0 flex-1 space-y-1">
          <div className="flex flex-wrap items-center gap-2">
            <span className="truncate text-[14.5px] font-semibold text-foreground">
              {repo.name}
            </span>
            {matchedApp && (
              <Badge variant="solid" color="blue" size="compact">
                Deployed: {matchedApp.name}
              </Badge>
            )}
            {repo.stacks.map((s) => (
              <Badge
                key={s}
                variant="solid"
                color="emerald"
                size="compact"
                className="font-mono"
              >
                {s}
              </Badge>
            ))}
            {(repo.dirty_files > 0 || repo.unpushed_commits > 0) && (
              <Badge variant="solid" color="amber" size="compact" icon={AlertTriangle}>
                {repo.dirty_files > 0 ? `${repo.dirty_files} dirty` : ''}
                {repo.dirty_files > 0 && repo.unpushed_commits > 0 ? ' · ' : ''}
                {repo.unpushed_commits > 0 ? `${repo.unpushed_commits} unpushed` : ''}
              </Badge>
            )}
          </div>

          <div className="flex flex-wrap items-center gap-x-3 gap-y-0.5 font-mono text-[12px] text-muted-foreground">
            <span className="truncate" title={repo.path}>
              {repo.path}
            </span>
            {repo.branch && (
              <span className="inline-flex shrink-0 items-center gap-1 text-foreground">
                <GitBranch className="size-3 text-primary" />
                {repo.branch}
              </span>
            )}
            {repo.head_sha && (
              <span className="inline-flex shrink-0 items-center gap-1">
                <GitCommitHorizontal className="size-3" />
                {repo.head_sha}
              </span>
            )}
          </div>

          {repo.head_subject && (
            <p className="truncate text-[12.5px] text-muted-foreground">
              {repo.head_subject}
            </p>
          )}
        </div>

        <div className="flex shrink-0 items-center gap-1.5">
          {matchedApp ? (
            <>
              <Button
                type="button"
                variant="tertiary"
                size="compact"
                trailingIcon={ArrowUpRight}
                onClick={() => onOpenExistingApp(matchedApp.id, 'deployments')}
              >
                Open
              </Button>
              <Button
                type="button"
                variant="secondary"
                size="compact"
                leadingIcon={Rocket}
                disabled={!canDeploy}
                title={canDeploy ? undefined : 'Deploying requires Developer or Admin access'}
                onClick={() => {
                  setLinkedAppFolder(serverId, matchedApp.id, repo.path)
                  onOpenExistingApp(matchedApp.id, 'local-git')
                }}
              >
                Deploy Update
              </Button>
            </>
          ) : (
            <Button
              type="button"
              variant="secondary"
              size="compact"
              leadingIcon={Rocket}
              disabled={!canDeploy}
              title={canDeploy ? undefined : 'Deploying requires Developer or Admin access'}
              onClick={() => onDeployRepo(repo.path, repo.name)}
            >
              Deploy…
            </Button>
          )}
        </div>
      </div>
    )
  }

  return (
    <Page
      title="Local Repos"
      description={
        <span className="tabular-nums">
          {repos.length}
          {repos.length >= 80 ? ' (showing first 80)' : ''}{' '}
          {repos.length === 1 ? 'repository' : 'repositories'} discovered · target{' '}
          <span className="font-medium text-foreground">{serverName}</span>
        </span>
      }
      actions={
        <>
          <Button
            type="button"
            variant="primary"
            leadingIcon={FolderGit2}
            disabled={!canDeploy}
            title={canDeploy ? undefined : 'Deploying requires Developer or Admin access'}
            onClick={browseAndDeployDirect}
          >
            Browse Folder…
          </Button>
          <Button type="button" variant="tertiary" leadingIcon={FolderPlus} onClick={addCustomRoot}>
            Add Scan Root
          </Button>
          <Button
            type="button"
            variant="tertiary"
            size="icon"
            loading={scanning}
            onClick={() => void reposQuery.refetch()}
            aria-label="Rescan local repositories"
            title="Rescan local repositories"
          >
            <RefreshCw className="size-4" />
          </Button>
        </>
      }
    >
      {!canDeploy && (
        <Banner status="info" size="compact" icon={Lock}>
          <BannerDescription>
            Read-only viewer role on <span className="font-medium text-foreground">{serverName}</span>
            — deploying local folders requires Developer or Admin access.
          </BannerDescription>
        </Banner>
      )}

      <div className="space-y-2.5">
        <div className="flex flex-wrap items-center justify-between gap-3">
          <SearchInput
            value={search}
            onChange={setSearch}
            size="default"
            placeholder="Filter by name, path, branch, or stack…"
            className="w-full max-w-md"
          />
          {search.trim() && (
            <span className="font-mono text-[12px] text-muted-foreground tabular-nums">
              {filtered.length} / {repos.length}
            </span>
          )}
        </div>

        <div className="flex flex-wrap items-center gap-1.5 text-[12px] text-muted-foreground">
          <span>Scanned roots:</span>
          <span className="font-mono text-[11.5px]">{defaultRootsLabel}</span>
          {extraRoots.map((root) => (
            <span
              key={root}
              className="inline-flex items-center gap-1.5 rounded-md border border-border/80 bg-card px-2 py-0.5 font-mono text-[11.5px] text-foreground"
            >
              <span className="max-w-[260px] truncate" title={root}>
                {shortenHome(root)}
              </span>
              <button
                type="button"
                onClick={() => updateExtraRoots((prev) => prev.filter((r) => r !== root))}
                aria-label={`Remove scan root ${root}`}
                className="text-muted-foreground hover:text-fail"
              >
                <X className="size-3" />
              </button>
            </span>
          ))}
        </div>
      </div>

      {reposQuery.isPending ? (
        <Panel flush>
          <SkeletonRows rows={5} />
        </Panel>
      ) : filtered.length === 0 ? (
        <EmptyState
          icon={FolderGit2}
          title={search.trim() ? 'No matching repositories' : 'No local repositories found'}
          action={
            search.trim() ? (
              <Button type="button" variant="tertiary" onClick={() => setSearch('')}>
                Clear filter
              </Button>
            ) : canDeploy ? (
              <Button
                type="button"
                variant="primary"
                leadingIcon={FolderGit2}
                onClick={browseAndDeployDirect}
              >
                Browse Folder…
              </Button>
            ) : undefined
          }
        >
          {search.trim()
            ? 'Try another name, branch, or stack.'
            : `Scanned ${defaultRootsLabel}. Pick any local folder or add a custom scan root.`}
        </EmptyState>
      ) : useVirtual ? (
        <Panel flush>
          <div
            ref={listScrollRef}
            className="max-h-[calc(100vh-250px)] overflow-y-auto"
          >
            <div
              className="relative w-full"
              style={{ height: `${rowVirtualizer.getTotalSize()}px` }}
            >
              {rowVirtualizer.getVirtualItems().map((vItem) => {
                const repo = filtered[vItem.index]!
                return (
                  <div
                    key={repo.path}
                    data-index={vItem.index}
                    ref={rowVirtualizer.measureElement}
                    className="absolute top-0 left-0 w-full border-b border-border/80 last:border-b-0"
                    style={{ transform: `translateY(${vItem.start}px)` }}
                  >
                    {renderRepoRow(repo)}
                  </div>
                )
              })}
            </div>
          </div>
        </Panel>
      ) : (
        <Panel flush>
          <ul className="divide-y divide-border/80">
            {filtered.map((repo) => (
              <li key={repo.path}>{renderRepoRow(repo)}</li>
            ))}
          </ul>
        </Panel>
      )}
    </Page>
  )
}
