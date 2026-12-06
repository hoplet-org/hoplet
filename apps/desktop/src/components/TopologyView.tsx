import { useQuery, useQueryClient } from '@tanstack/react-query'
import { open as openDialog } from '@tauri-apps/plugin-dialog'
import {
  Activity,
  AlertTriangle,
  ArrowDownToLine,
  ArrowUpFromLine,
  Check,
  Copy,
  FileCode2,
  FolderOpen,
  GitBranch,
  History,
  KeyRound,
  Layers,
  Play,
  RefreshCw,
  RotateCcw,
  ShieldAlert,
  Unlink,
} from 'lucide-react'
import { useEffect, useMemo, useState } from 'react'
import { toast } from 'sonner'
import { Page, Panel } from '@rig/ui/app/page'
import { EmptyState, Status, statusTone } from '@rig/ui/app/state'
import { Badge } from '@rig/ui/badge'
import { Banner, BannerDescription, BannerTitle } from '@rig/ui/banner'
import { Button } from '@rig/ui/button'
import { ConfirmDialog } from '@rig/ui/confirm-dialog'
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from '@rig/ui/dialog'
import { Select, SelectContent, SelectItem, SelectTrigger } from '@rig/ui/select'
import { Tabs, TabsItem } from '@rig/ui/tabs'
import { ApprovalInbox } from './ApprovalInbox'
import { ConflictResolverModal } from './ConflictResolverModal'
import { SecretsPanel } from './SecretsPanel'
import { SegmentedControl } from './SegmentedControl'
import { SkeletonRows } from './SkeletonRows'
import { formatBytes, relativeTime } from '@/lib/format'
import { desktopApi } from '@/lib/ipc'
import type {
  App,
  Project,
  ProjectSpec,
  SpecConflict,
  SpecMergeResponse,
  SpecPlan,
} from '@/lib/types'
import { cn } from '@rig/ui/lib/utils'

export type TopologyTab = 'services' | 'toml' | 'revisions' | 'secrets' | 'approvals' | 'drift'

interface TopologyViewProps {
  serverId: string
  serverUrl: string
  projects: Project[]
  apps: App[]
  initialTab?: TopologyTab
  onOpenApp: (appId: string) => void
  onRefreshServer: () => void
}

const SLEEP_OPTIONS = [
  { value: '0', label: 'Never sleep' },
  { value: '300', label: 'After 5m idle' },
  { value: '900', label: 'After 15m idle' },
  { value: '1800', label: 'After 30m idle' },
  { value: '3600', label: 'After 1h idle' },
]

function linkedFolderKey(serverId: string, projectId: string) {
  return `rig.desktop.linkedDir.${serverId}.${projectId}`
}

export function TopologyView({
  serverId,
  serverUrl,
  projects,
  apps,
  initialTab = 'services',
  onOpenApp,
  onRefreshServer,
}: TopologyViewProps) {
  const qc = useQueryClient()
  const [selectedProjectId, setSelectedProjectId] = useState<string>(projects[0]?.id ?? '')
  const [tab, setTab] = useState<TopologyTab>(initialTab)
  const [tomlViewSource, setTomlViewSource] = useState<'server' | 'local'>('server')
  const [linkedDir, setLinkedDir] = useState<string>('')
  const [planPreview, setPlanPreview] = useState<SpecPlan | null>(null)
  const [conflictState, setConflictState] = useState<{
    conflict: SpecConflict
    ours: ProjectSpec
  } | null>(null)
  const [diffDialog, setDiffDialog] = useState<{ before: string; after: string } | null>(null)
  const [busyKey, setBusyKey] = useState<string | null>(null)
  const [memoryDraft, setMemoryDraft] = useState<Record<string, number>>({})
  const [inspectRev, setInspectRev] = useState<number | null>(null)
  const [confirmRevertRev, setConfirmRevertRev] = useState<number | null>(null)

  useEffect(() => {
    setTab(initialTab)
  }, [initialTab])

  useEffect(() => {
    setMemoryDraft({})
    setTomlViewSource('server')
  }, [selectedProjectId])

  useEffect(() => {
    if (!projects.length) {
      setSelectedProjectId('')
      return
    }
    if (!projects.some((p) => p.id === selectedProjectId)) {
      setSelectedProjectId(projects[0].id)
    }
  }, [projects, selectedProjectId])

  useEffect(() => {
    if (!selectedProjectId) {
      setLinkedDir('')
      return
    }
    const saved = localStorage.getItem(linkedFolderKey(serverId, selectedProjectId)) ?? ''
    setLinkedDir(saved)
  }, [serverId, selectedProjectId])

  // Watch linked local rig.toml for external edits from editor / CLI / MCP.
  useEffect(() => {
    if (!linkedDir) return
    let unlisten: (() => void) | undefined
    void desktopApi.startRigTomlWatch(linkedDir).catch(() => {})
    void desktopApi
      .onRigTomlChanged((payload) => {
        if (payload.dir === linkedDir) {
          void qc.invalidateQueries({ queryKey: ['desktop', 'local-toml', linkedDir] })
        }
      })
      .then((fn) => {
        unlisten = fn
      })
    return () => {
      unlisten?.()
    }
  }, [linkedDir, qc])

  const headQuery = useQuery({
    queryKey: ['desktop', serverId, 'project-spec', selectedProjectId],
    queryFn: () => desktopApi.getProjectSpec(serverId, selectedProjectId),
    enabled: Boolean(selectedProjectId),
  })

  const budgetQuery = useQuery({
    queryKey: ['desktop', serverId, 'system-budget'],
    queryFn: () => desktopApi.getSystemBudget(serverId),
  })

  const localTomlQuery = useQuery({
    queryKey: ['desktop', 'local-toml', linkedDir],
    queryFn: () => desktopApi.readLocalRigToml(linkedDir),
    enabled: Boolean(linkedDir),
  })

  const revisionsQuery = useQuery({
    queryKey: ['desktop', serverId, 'spec-revisions', selectedProjectId],
    queryFn: () => desktopApi.listSpecRevisions(serverId, selectedProjectId),
    enabled: Boolean(selectedProjectId) && tab === 'revisions',
  })

  const revisionDetailQuery = useQuery({
    queryKey: ['desktop', serverId, 'spec-revision', selectedProjectId, inspectRev],
    queryFn: () => desktopApi.getSpecRevision(serverId, selectedProjectId, inspectRev!),
    enabled: Boolean(selectedProjectId) && inspectRev !== null,
  })

  const plansQuery = useQuery({
    queryKey: ['desktop', serverId, 'spec-plans', selectedProjectId],
    queryFn: () => desktopApi.listSpecPlans(serverId, selectedProjectId),
    enabled: Boolean(selectedProjectId),
  })

  const driftQuery = useQuery({
    queryKey: ['desktop', serverId, 'project-drift', selectedProjectId],
    queryFn: () => desktopApi.getProjectDrift(serverId, selectedProjectId),
    enabled: Boolean(selectedProjectId) && tab === 'drift',
  })

  const head = headQuery.data
  const budget = budgetQuery.data
  const localToml = localTomlQuery.data
  const pendingPlansCount = (plansQuery.data ?? []).filter(
    (p) => p.approval_status === 'pending',
  ).length

  const projectAppsBySlug = useMemo(() => {
    const map = new Map<string, App>()
    for (const a of apps) {
      if (a.project_id === selectedProjectId) {
        map.set(a.slug, a)
        map.set(a.name, a)
      }
    }
    return map
  }, [apps, selectedProjectId])

  // Compute bidirectional sync status pill
  const syncStatus = useMemo(() => {
    if (headQuery.isError) return { state: 'error' as const, label: 'Spec API unavailable' }
    if (!head) return { state: 'loading' as const, label: 'Loading…' }
    if (!linkedDir || !localToml?.exists) {
      return {
        state: 'unlinked' as const,
        label: `Server · rev ${head.revision}`,
      }
    }
    if (localToml.parse_error) {
      return { state: 'error' as const, label: 'rig.toml parse error' }
    }
    const localHash = localToml.spec_hash
    const baseRev = localToml.sync_state?.base_revision ?? 0
    const baseHash = localToml.sync_state?.base_hash ?? ''
    if (localHash === head.hash) {
      return { state: 'synced' as const, label: `In sync · rev ${head.revision}` }
    }
    const localDirty = Boolean(baseHash && localHash !== baseHash)
    const serverAhead = baseRev > 0 && head.revision > baseRev
    if (localDirty && serverAhead) {
      return { state: 'conflict' as const, label: 'Conflict · Resolve' }
    }
    if (serverAhead && !localDirty) {
      return {
        state: 'pull' as const,
        label: `Server: ${head.revision - baseRev} newer · Pull`,
      }
    }
    return { state: 'push' as const, label: 'rig.toml: unapplied · Plan' }
  }, [head, headQuery.isError, linkedDir, localToml])

  function unlinkFolder() {
    if (!selectedProjectId) return
    localStorage.removeItem(linkedFolderKey(serverId, selectedProjectId))
    setLinkedDir('')
    setTomlViewSource('server')
    toast.success('Unlinked local folder')
  }

  async function chooseLinkedFolder() {
    if (!selectedProjectId) return
    const picked = await openDialog({ directory: true, multiple: false })
    if (typeof picked === 'string' && picked.trim()) {
      localStorage.setItem(linkedFolderKey(serverId, selectedProjectId), picked)
      setLinkedDir(picked)
    }
  }

  async function refreshAll() {
    await Promise.all([
      qc.invalidateQueries({ queryKey: ['desktop', serverId, 'project-spec', selectedProjectId] }),
      qc.invalidateQueries({ queryKey: ['desktop', serverId, 'system-budget'] }),
      qc.invalidateQueries({ queryKey: ['desktop', serverId, 'spec-plans', selectedProjectId] }),
      qc.invalidateQueries({ queryKey: ['desktop', serverId, 'spec-revisions', selectedProjectId] }),
      qc.invalidateQueries({ queryKey: ['desktop', serverId, 'project-drift', selectedProjectId] }),
      linkedDir
        ? qc.invalidateQueries({ queryKey: ['desktop', 'local-toml', linkedDir] })
        : Promise.resolve(),
    ])
    onRefreshServer()
  }

  async function handlePlanFromLocal() {
    if (!selectedProjectId || !localToml?.spec) return
    setBusyKey('plan')
    try {
      const plan = await desktopApi.planProjectSpec(serverId, selectedProjectId, {
        spec: localToml.spec,
        toml: localToml.raw_text ?? null,
        base_revision: localToml.sync_state?.base_revision || head?.revision || 0,
        origin: 'desktop',
      })
      setPlanPreview(plan)
    } catch (e) {
      toast.error(String(e))
    } finally {
      setBusyKey(null)
    }
  }

  async function handleApplyPlan(plan: SpecPlan) {
    setBusyKey('apply-plan')
    try {
      const outcome = await desktopApi.applyProjectSpec(serverId, selectedProjectId, {
        plan_id: plan.id,
        expected_head: plan.head_revision,
        acknowledge_warnings: true,
      })
      setPlanPreview(null)
      if (outcome.outcome === 'conflict') {
        if (localToml?.spec) {
          setConflictState({ conflict: outcome.conflict, ours: localToml.spec })
        }
        return
      }
      if (linkedDir && localToml?.raw_text && outcome.result.revision != null) {
        await desktopApi.writeLocalRigToml({
          dir: linkedDir,
          content: localToml.raw_text,
          baseRevision: outcome.result.revision,
          baseHash: outcome.result.spec_hash ?? plan.spec_hash,
          projectId: selectedProjectId,
          serverUrl,
        })
      }
      toast.success(
        `Applied rev ${outcome.result.revision ?? plan.target_revision} (${plan.changes.length} change(s))`,
      )
      await refreshAll()
    } catch (e) {
      toast.error(String(e))
    } finally {
      setBusyKey(null)
    }
  }

  async function handlePullToLocal() {
    if (!linkedDir || !head) return
    setBusyKey('pull')
    try {
      const text = head.source_text ?? ''
      if (!text) {
        toast.error('Server spec has no rendered rig.toml text')
        return
      }
      const prev = localToml?.raw_text ?? ''
      await desktopApi.writeLocalRigToml({
        dir: linkedDir,
        content: text,
        baseRevision: head.revision,
        baseHash: head.hash,
        projectId: selectedProjectId,
        serverUrl,
      })
      toast.success(`Pulled rev ${head.revision} into rig.toml`, {
        action: prev
          ? {
              label: 'View diff',
              onClick: () => setDiffDialog({ before: prev, after: text }),
            }
          : undefined,
      })
      await refreshAll()
    } catch (e) {
      toast.error(String(e))
    } finally {
      setBusyKey(null)
    }
  }

  async function handleOpenConflict() {
    if (!selectedProjectId || !localToml?.spec || !head) return
    setBusyKey('conflict')
    try {
      const res = await desktopApi.mergeProjectSpec(serverId, selectedProjectId, {
        base_revision: localToml.sync_state?.base_revision || 0,
        spec: localToml.spec,
      })
      if (res.status === 'merged' && res.merged_spec) {
        await handleResolvedMerge(res)
      } else if (res.conflict) {
        setConflictState({
          conflict: res.conflict,
          ours: localToml.spec,
        })
      }
    } catch (e) {
      toast.error(String(e))
    } finally {
      setBusyKey(null)
    }
  }

  async function handleResolvedMerge(merged: SpecMergeResponse) {
    setConflictState(null)
    if (!merged.merged_spec) return
    try {
      const plan = await desktopApi.planProjectSpec(serverId, selectedProjectId, {
        spec: merged.merged_spec,
        base_revision: merged.head_revision,
        origin: 'desktop',
      })
      const outcome = await desktopApi.applyProjectSpec(serverId, selectedProjectId, {
        plan_id: plan.id,
        expected_head: plan.head_revision,
        acknowledge_warnings: true,
      })
      if (outcome.outcome === 'applied') {
        const fresh = await desktopApi.getProjectSpec(serverId, selectedProjectId)
        if (linkedDir && fresh.source_text) {
          await desktopApi.writeLocalRigToml({
            dir: linkedDir,
            content: fresh.source_text,
            baseRevision: fresh.revision,
            baseHash: fresh.hash,
            projectId: selectedProjectId,
            serverUrl,
          })
        }
        toast.success(`Resolved & applied rev ${fresh.revision}`)
        await refreshAll()
      } else {
        setConflictState({ conflict: outcome.conflict, ours: merged.merged_spec })
      }
    } catch (e) {
      toast.error(String(e))
    }
  }

  async function applyServiceMutation(
    serviceName: string,
    mutate: (next: ProjectSpec) => void,
    summary: string,
  ) {
    if (!head || !selectedProjectId) return
    setBusyKey(`svc:${serviceName}`)
    try {
      const nextSpec: ProjectSpec = JSON.parse(JSON.stringify(head.spec))
      mutate(nextSpec)
      const plan = await desktopApi.planProjectSpec(serverId, selectedProjectId, {
        spec: nextSpec,
        base_revision: head.revision,
        origin: 'desktop',
      })
      if (plan.changes.length === 0) return
      const outcome = await desktopApi.applyProjectSpec(serverId, selectedProjectId, {
        plan_id: plan.id,
        expected_head: plan.head_revision,
        acknowledge_warnings: true,
      })
      if (outcome.outcome === 'conflict') {
        setConflictState({ conflict: outcome.conflict, ours: nextSpec })
        return
      }
      // Auto-patch linked local rig.toml preserving comments & style!
      if (linkedDir && localToml?.exists && outcome.result.revision != null) {
        try {
          const patched = await desktopApi.patchLocalRigToml({
            dir: linkedDir,
            changes: plan.changes,
            baseRevision: outcome.result.revision,
            baseHash: outcome.result.spec_hash ?? plan.spec_hash,
            projectId: selectedProjectId,
            serverUrl,
          })
          toast.success(`${summary} · Patched rig.toml`, {
            action: patched.changed
              ? {
                  label: 'View diff',
                  onClick: () =>
                    setDiffDialog({ before: patched.previous_text, after: patched.next_text }),
                }
              : undefined,
          })
        } catch {
          toast.success(`${summary} (rev ${outcome.result.revision})`)
        }
      } else {
        toast.success(`${summary} (rev ${outcome.result.revision ?? plan.target_revision})`)
      }
      setMemoryDraft((prev) => {
        if (!(serviceName in prev)) return prev
        const next = { ...prev }
        delete next[serviceName]
        return next
      })
      await refreshAll()
    } catch (e) {
      toast.error(String(e))
    } finally {
      setBusyKey(null)
    }
  }

  const maxSliderMb = useMemo(() => {
    const availMb = budget ? Math.floor(budget.available_bytes / (1024 * 1024)) : 4096
    return Math.max(256, Math.min(availMb, 16384))
  }, [budget])

  const selectedProjectName = projects.find((p) => p.id === selectedProjectId)?.name
  const serviceEntries = Object.entries(head?.spec?.services ?? {})

  return (
    <Page
      title="Topology"
      description={
        selectedProjectName ? (
          <span className="inline-flex flex-wrap items-center gap-2 font-mono text-[12.5px] tabular-nums">
            <span className="font-sans font-medium text-foreground">{selectedProjectName}</span>
            {head && <span>· rev {head.revision}</span>}
            {head && (
              <span>
                · {serviceEntries.length} {serviceEntries.length === 1 ? 'service' : 'services'}
              </span>
            )}
          </span>
        ) : undefined
      }
      actions={
        <div className="flex flex-wrap items-center gap-2">
          {projects.length > 0 && (
            <Select
              value={selectedProjectId}
              onValueChange={(v) => v && setSelectedProjectId(v)}
            >
              <SelectTrigger placeholder="Select project" className="w-44" />
              <SelectContent>
                {projects.map((p, idx) => (
                  <SelectItem key={p.id} value={p.id} index={idx}>
                    {p.name}
                  </SelectItem>
                ))}
              </SelectContent>
            </Select>
          )}
          <Button
            type="button"
            variant="tertiary"
            leadingIcon={FolderOpen}
            onClick={() => void chooseLinkedFolder()}
          >
            {linkedDir ? 'Change folder' : 'Link local folder'}
          </Button>
          {linkedDir && (
            <Button
              type="button"
              variant="ghost"
              size="icon"
              onClick={unlinkFolder}
              aria-label="Unlink local folder"
              title="Unlink local folder"
            >
              <Unlink className="size-4" />
            </Button>
          )}
          <Button
            type="button"
            variant="tertiary"
            size="icon"
            onClick={() => void refreshAll()}
            aria-label="Refresh topology"
          >
            <RefreshCw className="size-4" />
          </Button>
        </div>
      }
    >
      {!selectedProjectId ? (
        <EmptyState icon={Layers} title="No projects on this server">
          Create a project or deploy an app to manage its topology and rig.toml configuration.
        </EmptyState>
      ) : (
        <>
          {/* Sync Status Bar */}
          <div className="flex flex-wrap items-center justify-between gap-3 rounded-xl border border-border/80 bg-card px-4 py-3">
            <div className="flex flex-wrap items-center gap-2.5">
              <Badge
                variant="dot"
                color={
                  syncStatus.state === 'synced'
                    ? 'emerald'
                    : syncStatus.state === 'push'
                      ? 'amber'
                      : syncStatus.state === 'pull'
                        ? 'blue'
                        : syncStatus.state === 'conflict' || syncStatus.state === 'error'
                          ? 'red'
                          : 'gray'
                }
              >
                {syncStatus.label}
              </Badge>
              {linkedDir && (
                <span className="truncate font-mono text-[12px] text-muted-foreground">
                  {linkedDir}/rig.toml
                </span>
              )}
              {budget && tab !== 'services' && (
                <Badge
                  variant="solid"
                  color={
                    budget.status === 'ok'
                      ? 'emerald'
                      : budget.status === 'warning'
                        ? 'amber'
                        : 'red'
                  }
                  size="compact"
                  className="font-mono"
                >
                  RAM {formatBytes(budget.guaranteed_high_bytes)} / {formatBytes(budget.available_bytes)}
                </Badge>
              )}
            </div>

            <div className="flex items-center gap-2">
              {syncStatus.state === 'push' && (
                <Button
                  type="button"
                  variant="primary"
                  size="compact"
                  leadingIcon={ArrowUpFromLine}
                  loading={busyKey === 'plan'}
                  onClick={() => void handlePlanFromLocal()}
                >
                  Plan & Apply
                </Button>
              )}
              {syncStatus.state === 'pull' && (
                <Button
                  type="button"
                  variant="primary"
                  size="compact"
                  leadingIcon={ArrowDownToLine}
                  loading={busyKey === 'pull'}
                  onClick={() => void handlePullToLocal()}
                >
                  Pull to rig.toml
                </Button>
              )}
              {syncStatus.state === 'conflict' && (
                <Button
                  type="button"
                  variant="primary"
                  size="compact"
                  leadingIcon={AlertTriangle}
                  loading={busyKey === 'conflict'}
                  onClick={() => void handleOpenConflict()}
                >
                  Resolve conflict
                </Button>
              )}
              {linkedDir && !localToml?.exists && head?.source_text && (
                <Button
                  type="button"
                  variant="primary"
                  size="compact"
                  leadingIcon={ArrowDownToLine}
                  loading={busyKey === 'pull'}
                  onClick={() => void handlePullToLocal()}
                >
                  Write rig.toml
                </Button>
              )}
            </div>
          </div>

          {/* Local rig.toml parse / validation errors */}
          {localToml?.parse_error && (
            <Banner role="alert" status="error" contrast="high" size="compact">
              <BannerTitle>Local rig.toml parse error</BannerTitle>
              <BannerDescription className="font-mono text-[12px] whitespace-pre-wrap">
                {localToml.parse_error}
              </BannerDescription>
            </Banner>
          )}

          {localToml && !localToml.parse_error && localToml.validation_errors.length > 0 && (
            <Banner role="alert" status="warning" contrast="high" size="compact">
              <BannerTitle>
                Local rig.toml has {localToml.validation_errors.length} validation{' '}
                {localToml.validation_errors.length === 1 ? 'issue' : 'issues'}
              </BannerTitle>
              <BannerDescription>
                <ul className="mt-1 list-disc space-y-0.5 pl-4 font-mono text-[12px]">
                  {localToml.validation_errors.map((err, i) => (
                    <li key={i}>{err}</li>
                  ))}
                </ul>
              </BannerDescription>
            </Banner>
          )}

          {/* Server spec API error */}
          {headQuery.isError && (
            <Banner status="warning" contrast="high">
              <BannerTitle>Could not load project spec</BannerTitle>
              <BannerDescription>
                {String(headQuery.error)} — make sure this Rig server is upgraded to a version that
                supports the rig.toml v2 spec API.
              </BannerDescription>
            </Banner>
          )}

          {/* Sub-navigation tabs */}
          {(() => {
            const topoTabs: {
              id: TopologyTab
              label: string
              icon: typeof Layers
            }[] = [
              {
                id: 'services',
                label: `Services (${Object.keys(head?.spec.services ?? {}).length})`,
                icon: Layers,
              },
              { id: 'toml', label: 'rig.toml', icon: FileCode2 },
              { id: 'revisions', label: 'Revisions', icon: History },
              { id: 'secrets', label: 'Secrets', icon: KeyRound },
              {
                id: 'approvals',
                label: `Approvals${pendingPlansCount > 0 ? ` (${pendingPlansCount})` : ''}`,
                icon: ShieldAlert,
              },
              { id: 'drift', label: 'Drift', icon: Activity },
            ]
            const activeIdx = Math.max(
              0,
              topoTabs.findIndex((t) => t.id === tab),
            )
            return (
              <Tabs
                selectedIndex={activeIdx}
                onSelect={(idx) => {
                  const next = topoTabs[idx]
                  if (next) setTab(next.id)
                }}
              >
                {topoTabs.map((t, idx) => (
                  <TabsItem key={t.id} index={idx} label={t.label} icon={t.icon} />
                ))}
              </Tabs>
            )
          })()}

          {/* Host RAM Budget Card — shown on Services tab where memory sliders live */}
          {tab === 'services' && budget && (
            <Panel
              title="Host RAM Budget"
              description={
                budget.errors?.[0] ??
                budget.warnings?.[0] ??
                `${formatBytes(budget.guaranteed_high_bytes ?? 0)} guaranteed across ${(budget.items ?? []).length} workload(s)`
              }
              actions={
                <Badge
                  variant="solid"
                  color={
                    budget.status === 'ok'
                      ? 'emerald'
                      : budget.status === 'warning'
                        ? 'amber'
                        : 'red'
                  }
                  className="font-mono tabular-nums"
                >
                  {(budget.overcommit_ratio ?? 0).toFixed(2)}x overcommit
                </Badge>
              }
            >
              <div className="space-y-2.5">
                <div className="grid grid-cols-2 gap-3 text-[12.5px] sm:grid-cols-4">
                  <div>
                    <div className="text-muted-foreground">Host RAM</div>
                    <div className="font-mono font-medium tabular-nums">
                      {formatBytes(budget.host_total_bytes)}
                    </div>
                  </div>
                  <div>
                    <div className="text-muted-foreground">Available (after OS)</div>
                    <div className="font-mono font-medium tabular-nums">
                      {formatBytes(budget.available_bytes)}
                    </div>
                  </div>
                  <div>
                    <div className="text-muted-foreground">Guaranteed RAM</div>
                    <div className="font-mono font-medium text-ok tabular-nums">
                      {formatBytes(budget.guaranteed_high_bytes)}
                    </div>
                  </div>
                  <div>
                    <div className="text-muted-foreground">Max burst RAM</div>
                    <div className="font-mono font-medium tabular-nums">
                      {formatBytes(budget.worst_case_max_bytes)}
                    </div>
                  </div>
                </div>
                <div className="h-2.5 w-full overflow-hidden rounded-full bg-surface">
                  <div className="flex h-full w-full">
                    <div
                      className="h-full bg-ok transition-[width] duration-200"
                      style={{
                        width: `${Math.min(
                          100,
                          budget.available_bytes > 0
                            ? (budget.guaranteed_high_bytes / budget.available_bytes) * 100
                            : 0,
                        )}%`,
                      }}
                    />
                    <div
                      className={cn(
                        'h-full transition-[width] duration-200',
                        budget.status === 'error' ? 'bg-fail' : 'bg-warn',
                      )}
                      style={{
                        width: `${Math.min(
                          100,
                          budget.available_bytes > 0
                            ? (Math.max(0, budget.worst_case_max_bytes - budget.guaranteed_high_bytes) /
                                budget.available_bytes) *
                              100
                            : 0,
                        )}%`,
                      }}
                    />
                  </div>
                </div>
                <div className="flex flex-wrap items-center justify-between text-[11.5px] text-muted-foreground tabular-nums">
                  <span>
                    Soft memory limits:{' '}
                    {budget.memory_high_supported ? 'active' : 'best-effort'}
                  </span>
                  <span>OS reserve: {formatBytes(budget.system_reserve_bytes)}</span>
                </div>
              </div>
            </Panel>
          )}

          {/* Services List (uniform rows — no orphan half-width cards for odd counts) */}
          {tab === 'services' && head && (
            serviceEntries.length === 0 ? (
              <EmptyState icon={Layers} title="No services declared">
                Deploy an app into this project or push a rig.toml spec.
              </EmptyState>
            ) : (
              <Panel flush>
                <div className="divide-y divide-border/80">
                  {serviceEntries.map(([svcName, svc]) => {
                    const liveApp = projectAppsBySlug.get(svcName)
                    const isStatic = svc.kind === 'static' || Boolean(svc.static_site)
                    const currentMaxMb = Math.round(
                      (svc.memory?.max_bytes ?? 512 * 1024 * 1024) / (1024 * 1024),
                    )
                    const draftMb = memoryDraft[svcName] ?? currentMaxMb
                    const sleepVal = String(svc.sleep_after_secs ?? 0)
                    return (
                      <div key={svcName} className="space-y-3 px-5 py-4">
                        <div className="flex flex-wrap items-start justify-between gap-3">
                          <div className="min-w-0 space-y-1">
                            <div className="flex flex-wrap items-center gap-2">
                              <button
                                type="button"
                                className="text-[14.5px] font-semibold text-foreground transition-colors hover:text-primary"
                                onClick={() => liveApp && onOpenApp(liveApp.id)}
                              >
                                {svcName}
                              </button>
                              <Badge variant="solid" color={isStatic ? 'blue' : 'gray'} size="compact">
                                {isStatic ? 'static · 0 MB' : svc.kind ?? 'server'}
                              </Badge>
                              {svc.framework && (
                                <Badge variant="solid" color="purple" size="compact">
                                  {svc.framework}
                                </Badge>
                              )}
                            </div>
                            <div className="flex flex-wrap items-center gap-2 font-mono text-[12px] text-muted-foreground tabular-nums">
                              {svc.port && !isStatic && <span>:{svc.port}</span>}
                              {(svc.domains ?? []).map((d) => (
                                <span key={d} className="text-primary">
                                  {d}
                                </span>
                              ))}
                              {liveApp?.last_request_at && (
                                <span className="font-sans">
                                  · last request {relativeTime(liveApp.last_request_at)}
                                </span>
                              )}
                            </div>
                          </div>
                          <div className="flex items-center gap-1.5">
                            {liveApp && (
                              <Status
                                tone={statusTone(liveApp.sleeping ? 'stopped' : liveApp.status)}
                              >
                                {liveApp.sleeping ? 'sleeping' : liveApp.status}
                              </Status>
                            )}
                            {liveApp?.sleeping && (
                              <Button
                                type="button"
                                variant="tertiary"
                                size="compact"
                                leadingIcon={Play}
                                loading={busyKey === `wake:${liveApp.id}`}
                                onClick={async () => {
                                  setBusyKey(`wake:${liveApp.id}`)
                                  try {
                                    await desktopApi.wakeApp(serverId, liveApp.id)
                                    toast.success(`Waking ${svcName}`)
                                    await refreshAll()
                                  } catch (e) {
                                    toast.error(String(e))
                                  } finally {
                                    setBusyKey(null)
                                  }
                                }}
                              >
                                Wake
                              </Button>
                            )}
                          </div>
                        </div>

                        {!isStatic && (
                          <div className="grid grid-cols-1 gap-4 border-t border-border/60 pt-3 md:grid-cols-[1fr_auto] md:items-center">
                            <div className="space-y-1.5">
                              <div className="flex items-center justify-between text-[12px]">
                                <span className="text-muted-foreground">Memory limit</span>
                                <span className="font-mono font-medium tabular-nums">
                                  {draftMb} MiB
                                </span>
                              </div>
                              <div className="flex items-center gap-2.5">
                                <input
                                  type="range"
                                  aria-label={`Memory limit for ${svcName} in MiB`}
                                  min={128}
                                  max={maxSliderMb}
                                  step={64}
                                  value={Math.min(maxSliderMb, Math.max(128, draftMb))}
                                  onChange={(e) =>
                                    setMemoryDraft((prev) => ({
                                      ...prev,
                                      [svcName]: Number(e.target.value),
                                    }))
                                  }
                                  className="h-1.5 flex-1 accent-primary"
                                />
                                {draftMb !== currentMaxMb && (
                                  <Button
                                    type="button"
                                    variant="primary"
                                    size="compact"
                                    loading={busyKey === `svc:${svcName}`}
                                    onClick={() =>
                                      void applyServiceMutation(
                                        svcName,
                                        (next) => {
                                          const target = next.services[svcName]
                                          if (target) {
                                            const maxBytes = draftMb * 1024 * 1024
                                            target.memory = {
                                              high_bytes: Math.round(maxBytes * 0.75),
                                              max_bytes: maxBytes,
                                            }
                                          }
                                        },
                                        `Set ${svcName} memory to ${draftMb}M`,
                                      )
                                    }
                                  >
                                    Apply
                                  </Button>
                                )}
                              </div>
                            </div>

                            <div className="flex items-center justify-between gap-3 md:justify-end">
                              <span className="text-[12px] text-muted-foreground">Idle sleep</span>
                              <Select
                                value={
                                  SLEEP_OPTIONS.some((o) => o.value === sleepVal) ? sleepVal : '0'
                                }
                                onValueChange={(v) => {
                                  const secs = Number(v)
                                  void applyServiceMutation(
                                    svcName,
                                    (next) => {
                                      const target = next.services[svcName]
                                      if (target) {
                                        target.sleep_after_secs = secs > 0 ? secs : null
                                      }
                                    },
                                    secs > 0
                                      ? `Enable ${svcName} sleep after ${secs}s`
                                      : `Disable ${svcName} idle sleep`,
                                  )
                                }}
                              >
                                <SelectTrigger placeholder="Never sleep" className="w-40" />
                                <SelectContent>
                                  {SLEEP_OPTIONS.map((o, idx) => (
                                    <SelectItem key={o.value} value={o.value} index={idx}>
                                      {o.label}
                                    </SelectItem>
                                  ))}
                                </SelectContent>
                              </Select>
                            </div>
                          </div>
                        )}
                      </div>
                    )
                  })}
                </div>
              </Panel>
            )
          )}

          {/* Rendered Server / Local rig.toml */}
          {tab === 'toml' && head && (() => {
            const showLocal = tomlViewSource === 'local' && Boolean(localToml?.exists)
            const displayedText = showLocal
              ? (localToml?.raw_text ?? '')
              : (head.source_text ?? '# No rendered rig.toml available')
            return (
              <Panel
                title={showLocal ? 'Local rig.toml' : `Server rig.toml · rev ${head.revision}`}
                description={
                  showLocal
                    ? localToml?.path
                    : `Hash ${head.hash.slice(0, 12)}`
                }
                actions={
                  <div className="flex items-center gap-2">
                    {localToml?.exists && (
                      <SegmentedControl<'server' | 'local'>
                        aria-label="rig.toml source"
                        value={showLocal ? 'local' : 'server'}
                        onChange={setTomlViewSource}
                        options={[
                          { value: 'server', label: 'Server' },
                          { value: 'local', label: 'Local file' },
                        ]}
                      />
                    )}
                    <Button
                      type="button"
                      variant="tertiary"
                      size="compact"
                      leadingIcon={Copy}
                      onClick={() => {
                        void navigator.clipboard.writeText(displayedText)
                        toast.success('Copied rig.toml')
                      }}
                    >
                      Copy
                    </Button>
                  </div>
                }
              >
                <pre className="max-h-[65vh] overflow-auto rounded-lg bg-terminal p-4 font-mono text-[12.5px] leading-relaxed text-terminal-foreground">
                  {displayedText}
                </pre>
              </Panel>
            )
          })()}

          {/* Revision History */}
          {tab === 'revisions' && (
            <Panel flush>
              {revisionsQuery.isPending ? (
                <SkeletonRows rows={4} />
              ) : (revisionsQuery.data ?? []).length === 0 ? (
                <div className="px-5 py-10 text-center text-[13px] text-muted-foreground">
                  No revisions recorded yet.
                </div>
              ) : (
                <div className="divide-y divide-border/80">
                  {(revisionsQuery.data ?? []).map((rev) => (
                    <div
                      key={rev.revision}
                      className="flex flex-wrap items-center justify-between gap-3 px-5 py-3.5"
                    >
                      <div className="min-w-0 space-y-0.5">
                        <div className="flex flex-wrap items-center gap-2">
                          <span className="font-mono text-[13px] font-semibold tabular-nums">
                            rev {rev.revision}
                          </span>
                          <Badge variant="solid" color="gray" size="compact">
                            {rev.origin}
                          </Badge>
                          <span className="truncate text-[13px] text-foreground">{rev.summary}</span>
                        </div>
                        <div className="text-[12px] text-muted-foreground tabular-nums">
                          {rev.author_id ?? 'system'} · {relativeTime(rev.created_at)} ·{' '}
                          <code className="font-mono">{rev.hash.slice(0, 12)}</code>
                        </div>
                      </div>
                      <div className="flex items-center gap-2">
                        <Button
                          type="button"
                          variant="tertiary"
                          size="compact"
                          onClick={() => setInspectRev(rev.revision)}
                        >
                          Inspect
                        </Button>
                        {head && rev.revision !== head.revision && (
                          <Button
                            type="button"
                            variant="tertiary"
                            size="compact"
                            leadingIcon={RotateCcw}
                            loading={busyKey === `revert:${rev.revision}`}
                            onClick={() => setConfirmRevertRev(rev.revision)}
                          >
                            Revert
                          </Button>
                        )}
                      </div>
                    </div>
                  ))}
                </div>
              )}
            </Panel>
          )}

          {/* Project Vault Secrets */}
          {tab === 'secrets' && (
            <SecretsPanel serverId={serverId} projectId={selectedProjectId} />
          )}

          {/* Pending MCP Approvals */}
          {tab === 'approvals' && (
            <ApprovalInbox
              serverId={serverId}
              projectId={selectedProjectId}
              onApplied={() => void refreshAll()}
            />
          )}

          {/* Runtime Drift */}
          {tab === 'drift' && (
            <div className="space-y-3">
              {driftQuery.isLoading ? (
                <Panel flush>
                  <SkeletonRows rows={3} />
                </Panel>
              ) : driftQuery.data?.in_sync ? (
                <Banner status="success">
                  <BannerTitle className="flex items-center gap-1.5">
                    <Check className="size-4" />
                    Runtime matches rev {driftQuery.data.head_revision}
                  </BannerTitle>
                  <BannerDescription>
                    No configuration drift detected between rig.toml spec and running containers.
                  </BannerDescription>
                </Banner>
              ) : (
                <div className="divide-y divide-border/70 overflow-hidden rounded-xl border border-border/80 bg-card">
                  {(driftQuery.data?.runtime_drift ?? []).map((item, idx) => (
                    <div key={`${item.service}-${item.kind}-${idx}`} className="px-4 py-3 text-[13px]">
                      <div className="flex flex-wrap items-center gap-2 font-mono">
                        <GitBranch className="size-3.5 text-warn" />
                        <span className="font-semibold">{item.service}</span>
                        <span className="text-muted-foreground">{item.kind}</span>
                      </div>
                      <div className="mt-1 font-mono text-[12px] text-muted-foreground">
                        expected <span className="text-ok">{item.expected}</span> · actual{' '}
                        <span className="text-fail">{item.actual}</span>
                      </div>
                    </div>
                  ))}
                </div>
              )}
            </div>
          )}
        </>
      )}

      {/* Plan Preview Dialog */}
      <Dialog open={Boolean(planPreview)} onOpenChange={(o) => !o && setPlanPreview(null)}>
        <DialogContent className="max-w-2xl">
          <DialogHeader>
            <DialogTitle>Review rig.toml plan</DialogTitle>
            <DialogDescription>
              {planPreview?.changes.length ?? 0} change(s) from rev {planPreview?.base_revision} →{' '}
              {planPreview?.target_revision}.
              {planPreview && planPreview.rebuild_services.length > 0
                ? ` Rebuilds: ${planPreview.rebuild_services.join(', ')}.`
                : ''}
            </DialogDescription>
          </DialogHeader>
          <div className="max-h-[55vh] space-y-3 overflow-y-auto">
            {planPreview && planPreview.errors.length > 0 && (
              <Banner role="alert" status="error" contrast="high" size="compact">
                <BannerTitle>Blocking errors ({planPreview.errors.length})</BannerTitle>
                <BannerDescription>
                  <ul className="mt-1 list-disc space-y-0.5 pl-4 text-[12px]">
                    {planPreview.errors.map((err, i) => (
                      <li key={i}>{err}</li>
                    ))}
                  </ul>
                </BannerDescription>
              </Banner>
            )}
            {planPreview && planPreview.destructive_ops.length > 0 && (
              <Banner status="error" contrast="low" size="compact">
                <BannerTitle>Destructive operations</BannerTitle>
                <BannerDescription>
                  <ul className="mt-1 list-disc space-y-0.5 pl-4 font-mono text-[12px]">
                    {planPreview.destructive_ops.map((op, i) => (
                      <li key={i}>{op}</li>
                    ))}
                  </ul>
                </BannerDescription>
              </Banner>
            )}
            {planPreview && planPreview.warnings.length > 0 && (
              <Banner status="warning" contrast="low" size="compact">
                <BannerTitle>Warnings ({planPreview.warnings.length})</BannerTitle>
                <BannerDescription>
                  <ul className="mt-1 list-disc space-y-0.5 pl-4 text-[12px]">
                    {planPreview.warnings.map((w, i) => (
                      <li key={i}>{w}</li>
                    ))}
                  </ul>
                </BannerDescription>
              </Banner>
            )}
            {planPreview && planPreview.validation_issues.length > 0 && (
              <div className="space-y-1.5 rounded-lg border border-border/80 bg-surface/60 p-3 text-[12px]">
                <div className="font-medium text-foreground">Validation notes</div>
                {planPreview.validation_issues.map((issue, idx) => (
                  <div key={idx} className="font-mono">
                    <span className={issue.severity === 'error' ? 'text-fail' : 'text-warn'}>
                      [{issue.severity}]
                    </span>{' '}
                    <span className="text-foreground">{issue.path}:</span>{' '}
                    <span className="text-muted-foreground">{issue.message}</span>
                    {issue.fix_hint && (
                      <div className="pl-4 text-[11.5px] text-primary">Hint: {issue.fix_hint}</div>
                    )}
                  </div>
                ))}
              </div>
            )}
            <div className="space-y-1.5 rounded-lg border border-border/80 bg-surface/60 p-3 font-mono text-[12px]">
              {(planPreview?.changes ?? []).length === 0 ? (
                <div className="text-muted-foreground">No spec field changes.</div>
              ) : (
                (planPreview?.changes ?? []).map((c, idx) => (
                  <div
                    key={`${c.path}-${idx}`}
                    className={cn(
                      c.op === 'add' ? 'text-ok' : c.op === 'remove' ? 'text-fail' : 'text-foreground',
                    )}
                  >
                    {c.op === 'add' ? '+' : c.op === 'remove' ? '-' : '~'} {c.path}{' '}
                    {c.new !== undefined ? `→ ${JSON.stringify(c.new)}` : ''}
                  </div>
                ))
              )}
            </div>
          </div>
          <DialogFooter>
            <Button type="button" variant="tertiary" onClick={() => setPlanPreview(null)}>
              Cancel
            </Button>
            <Button
              type="button"
              variant={planPreview?.destructive_ops.length ? 'destructive' : 'primary'}
              loading={busyKey === 'apply-plan'}
              disabled={Boolean(planPreview && planPreview.errors.length > 0)}
              onClick={() => planPreview && void handleApplyPlan(planPreview)}
            >
              {planPreview?.requires_approval ? 'Submit for approval' : 'Apply plan'}
            </Button>
          </DialogFooter>
        </DialogContent>
      </Dialog>

      {/* Diff Dialog (after auto-patching rig.toml) */}
      <Dialog open={Boolean(diffDialog)} onOpenChange={(o) => !o && setDiffDialog(null)}>
        <DialogContent className="max-w-3xl">
          <DialogHeader>
            <DialogTitle>rig.toml patch diff</DialogTitle>
            <DialogDescription>
              Comments, formatting, and untouched keys were preserved.
            </DialogDescription>
          </DialogHeader>
          <div className="grid max-h-[60vh] grid-cols-1 gap-3 overflow-y-auto sm:grid-cols-2">
            <pre className="rounded-lg border border-border/80 bg-surface/60 p-3 font-mono text-[11.5px] whitespace-pre-wrap">
              {diffDialog?.before}
            </pre>
            <pre className="rounded-lg border border-border/80 bg-surface/60 p-3 font-mono text-[11.5px] whitespace-pre-wrap">
              {diffDialog?.after}
            </pre>
          </div>
          <DialogFooter>
            <Button type="button" variant="primary" onClick={() => setDiffDialog(null)}>
              Done
            </Button>
          </DialogFooter>
        </DialogContent>
      </Dialog>

      {/* Revision Detail Inspector */}
      <Dialog open={inspectRev !== null} onOpenChange={(o) => !o && setInspectRev(null)}>
        <DialogContent className="max-w-2xl">
          <DialogHeader>
            <DialogTitle>Revision {inspectRev}</DialogTitle>
            <DialogDescription>
              {revisionDetailQuery.data?.summary.summary ?? 'Loading revision…'}
            </DialogDescription>
          </DialogHeader>
          <pre className="max-h-[55vh] overflow-auto rounded-lg border border-border/80 bg-surface/60 p-3 font-mono text-[12px]">
            {revisionDetailQuery.data?.source_text ??
              JSON.stringify(revisionDetailQuery.data?.spec, null, 2)}
          </pre>
          <DialogFooter>
            <Button type="button" variant="primary" onClick={() => setInspectRev(null)}>
              Close
            </Button>
          </DialogFooter>
        </DialogContent>
      </Dialog>

      {/* 3-Column Conflict Resolver */}
      <ConflictResolverModal
        open={Boolean(conflictState)}
        serverId={serverId}
        projectId={selectedProjectId}
        conflict={conflictState?.conflict ?? null}
        oursSpec={conflictState?.ours ?? null}
        onClose={() => setConflictState(null)}
        onResolved={(merged) => void handleResolvedMerge(merged)}
      />

      <ConfirmDialog
        open={confirmRevertRev !== null}
        onOpenChange={(open) => !open && setConfirmRevertRev(null)}
        title={`Revert to revision ${confirmRevertRev ?? ''}?`}
        description="Creates a new revision restoring this project's configuration to that snapshot. Services may update to match."
        confirmLabel={`Revert to rev ${confirmRevertRev ?? ''}`}
        tone="warning"
        onConfirm={async () => {
          if (confirmRevertRev === null || !head) return
          const targetRev = confirmRevertRev
          setBusyKey(`revert:${targetRev}`)
          try {
            const detail = await desktopApi.getSpecRevision(serverId, selectedProjectId, targetRev)
            const plan = await desktopApi.planProjectSpec(serverId, selectedProjectId, {
              spec: detail.spec,
              toml: detail.source_text ?? null,
              base_revision: head.revision,
              origin: 'desktop',
            })
            const outcome = await desktopApi.applyProjectSpec(serverId, selectedProjectId, {
              plan_id: plan.id,
              expected_head: plan.head_revision,
              acknowledge_warnings: true,
            })
            if (outcome.outcome === 'applied') {
              toast.success(
                `Reverted to rev ${targetRev} (now rev ${outcome.result.revision ?? plan.target_revision})`,
              )
              await refreshAll()
            } else {
              setConflictState({ conflict: outcome.conflict, ours: detail.spec })
            }
          } catch (e) {
            toast.error(String(e))
          } finally {
            setBusyKey(null)
          }
        }}
      />
    </Page>
  )
}
