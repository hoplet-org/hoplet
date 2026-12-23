import { referencedDatabases } from '@/lib/topology'
import { useQuery, useQueryClient } from '@tanstack/react-query'
import { open as openDialog } from '@tauri-apps/plugin-dialog'
import {
  Activity,
  AlertTriangle,
  ArrowDownToLine,
  ArrowUpFromLine,
  ChevronRight,
  Copy,
  FileCode2,
  FolderOpen,
  GitBranch,
  Globe,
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
import { normalizeSleepValue, sleepOptionsFor } from '@hoplet/ui/app/domain'
import { Page, Panel } from '@hoplet/ui/app/page'
import { EmptyState, Status, statusTone } from '@hoplet/ui/app/state'
import { Badge } from '@hoplet/ui/badge'
import { Banner, BannerDescription, BannerTitle } from '@hoplet/ui/banner'
import { Button } from '@hoplet/ui/button'
import { Checkbox } from '@hoplet/ui/checkbox'
import { ConfirmDialog } from '@hoplet/ui/confirm-dialog'
import { copyText } from '@hoplet/ui/lib/clipboard'
import { toast } from '@hoplet/ui/toast'
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from '@hoplet/ui/dialog'
import { EngineMark } from '@hoplet/ui/marks'
import { Select, SelectContent, SelectItem, SelectTrigger } from '@hoplet/ui/select'
import { Tabs, TabsItem } from '@hoplet/ui/tabs'
import { ApprovalInbox } from '../panels/ApprovalInbox'
import { ConflictResolverModal } from '../modals/ConflictResolverModal'
import { SecretsPanel } from '../panels/SecretsPanel'
import { SegmentedControl } from '../components/SegmentedControl'
import { SkeletonRows } from '../components/SkeletonRows'
import { formatBytes, relativeTime } from '@/lib/format'
import { desktopApi } from '@/lib/ipc'
import { summarizeIncidents } from '@/lib/ux'
import type {
  App,
  Database as DbType,
  Project,
  ProjectSpec,
  SpecConflict,
  SpecMergeResponse,
  SpecPlan,
} from '@/lib/types'
import { cn } from '@hoplet/ui/lib/utils'

export type TopologyTab = 'services' | 'toml' | 'revisions' | 'secrets' | 'approvals' | 'drift'

interface TopologyViewProps {
  serverId: string
  serverUrl: string
  role?: 'owner' | 'admin' | 'developer' | 'viewer' | string
  projects: Project[]
  apps: App[]
  databases?: DbType[]
  initialTab?: TopologyTab
  focusProjectId?: string | null
  onConsumeFocusProject?: () => void
  onOpenApp: (appId: string) => void
  onOpenDatabase?: (dbId: string) => void
  onRefreshServer: () => void
}

function linkedFolderKey(serverId: string, projectId: string) {
  return `hoplet.desktop.linkedDir.${serverId}.${projectId}`
}

function formatDriftKind(kind: string): string {
  switch (kind) {
    case 'container_missing':
      return 'Container missing'
    case 'container_stopped':
      return 'Container stopped'
    case 'port_mismatch':
      return 'Port mismatch'
    case 'static_missing':
      return 'Static release missing'
    case 'secrets_rotated':
      return 'Secrets rotated (restart needed)'
    case 'config_restart_needed':
      return 'Config changed (restart needed)'
    case 'runtime_unavailable':
      return 'Container engine unreachable'
    default:
      return kind.replace(/_/g, ' ')
  }
}

export function TopologyView({
  serverId,
  serverUrl,
  role,
  projects,
  apps,
  databases = [],
  initialTab = 'services',
  focusProjectId,
  onConsumeFocusProject,
  onOpenApp,
  onOpenDatabase,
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
  const [ackPlanWarnings, setAckPlanWarnings] = useState(false)
  const [confirmApplyPlan, setConfirmApplyPlan] = useState<SpecPlan | null>(null)

  const canEdit = role === 'developer' || role === 'admin' || role === 'owner'

  useEffect(() => {
    setTab(initialTab)
  }, [initialTab])

  useEffect(() => {
    if (!focusProjectId) return
    if (projects.some((p) => p.id === focusProjectId)) {
      setSelectedProjectId(focusProjectId)
    }
    onConsumeFocusProject?.()
  }, [focusProjectId, onConsumeFocusProject, projects])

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

  // Watch linked local hoplet.toml for external edits from editor / CLI / MCP.
  useEffect(() => {
    if (!linkedDir) return
    let unlisten: (() => void) | undefined
    void desktopApi.startHopletTomlWatch(linkedDir).catch(() => {})
    void desktopApi
      .onHopletTomlChanged((payload) => {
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
    queryFn: () => desktopApi.readLocalHopletToml(linkedDir),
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
    queryKey: [
      'desktop',
      serverId,
      'project-drift',
      selectedProjectId,
      localTomlQuery.data?.sync_state?.base_revision ?? null,
      linkedDir || null,
    ],
    queryFn: () =>
      desktopApi.getProjectDrift(
        serverId,
        selectedProjectId,
        localTomlQuery.data?.sync_state?.base_revision ?? null,
        linkedDir || null,
      ),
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

  const projectDbsByName = useMemo(() => {
    const map = new Map<string, DbType>()
    for (const d of databases) {
      if (d.project_id === selectedProjectId) {
        map.set(d.name, d)
      }
    }
    return map
  }, [databases, selectedProjectId])

  // Compute bidirectional sync status pill (status only — action lives on the button beside it)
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
      return { state: 'error' as const, label: 'hoplet.toml parse error' }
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
      return { state: 'conflict' as const, label: 'Conflict' }
    }
    if (serverAhead && !localDirty) {
      return {
        state: 'pull' as const,
        label: `Server: ${head.revision - baseRev} newer`,
      }
    }
    return { state: 'push' as const, label: 'Local changes' }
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

  async function resolveLocalBaseRevision(): Promise<number> {
    if (localToml?.sync_state?.base_revision && localToml.sync_state.base_revision > 0) {
      return localToml.sync_state.base_revision
    }
    if (localToml?.spec_hash && selectedProjectId) {
      try {
        const matched = await desktopApi.listSpecRevisions(
          serverId,
          selectedProjectId,
          localToml.spec_hash,
        )
        if (matched.length > 0) {
          return matched[0].revision
        }
      } catch {
        // Fall through to 0 (fresh clone) so server performs 3-way conflict check.
      }
    }
    return 0
  }

  function notifyPendingApproval() {
    toast.info('Plan submitted for admin approval', {
      action: {
        label: 'Open Approvals',
        onClick: () => setTab('approvals'),
      },
    })
  }

  async function handlePlanFromLocal() {
    if (!selectedProjectId || !localToml?.spec || !canEdit) return
    setBusyKey('plan')
    try {
      const baseRevision = await resolveLocalBaseRevision()
      const planOutcome = await desktopApi.planProjectSpec(serverId, selectedProjectId, {
        spec: localToml.spec,
        toml: localToml.raw_text ?? null,
        base_revision: baseRevision,
        origin: 'desktop',
      })
      if (planOutcome.outcome === 'conflict') {
        setConflictState({ conflict: planOutcome.conflict, ours: localToml.spec })
        return
      }
      setAckPlanWarnings(false)
      setPlanPreview(planOutcome.plan)
    } catch (e) {
      toast.error(String(e))
    } finally {
      setBusyKey(null)
    }
  }

  async function handleApplyPlan(plan: SpecPlan) {
    if (!canEdit) return
    setBusyKey('apply-plan')
    try {
      const hasWarnings = plan.warnings.length > 0 || plan.budget.status === 'warning'
      const outcome = await desktopApi.applyProjectSpec(serverId, selectedProjectId, {
        plan_id: plan.id,
        expected_head: plan.head_revision,
        acknowledge_warnings: hasWarnings ? ackPlanWarnings : false,
      })
      setPlanPreview(null)
      if (outcome.outcome === 'conflict') {
        if (localToml?.spec) {
          setConflictState({ conflict: outcome.conflict, ours: localToml.spec })
        }
        return
      }
      if (outcome.outcome === 'pending_approval') {
        notifyPendingApproval()
        await qc.invalidateQueries({ queryKey: ['desktop', serverId, 'spec-plans', selectedProjectId] })
        return
      }
      if (linkedDir && localToml?.raw_text && outcome.result.revision != null) {
        await desktopApi.writeLocalHopletToml({
          dir: linkedDir,
          content: localToml.raw_text,
          baseRevision: outcome.result.revision,
          baseHash: outcome.result.spec_hash ?? plan.spec_hash,
          projectId: selectedProjectId,
          serverUrl,
          expectedRawSha256: localToml.raw_sha256 ?? null,
        })
      }
      toast.success(
        `Applied rev ${outcome.result.revision ?? plan.target_revision} (${plan.changes.length} change(s))`,
        outcome.result.message ? { description: outcome.result.message } : undefined,
      )
      await refreshAll()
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
        toast.error('Server spec has no rendered hoplet.toml text')
        return
      }
      const prev = localToml?.raw_text ?? ''
      await desktopApi.writeLocalHopletToml({
        dir: linkedDir,
        content: text,
        baseRevision: head.revision,
        baseHash: head.hash,
        projectId: selectedProjectId,
        serverUrl,
        expectedRawSha256: localToml?.raw_sha256 ?? null,
      })
      toast.success(`Pulled rev ${head.revision} into hoplet.toml`, {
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
    if (!selectedProjectId || !localToml?.spec || !head || !canEdit) return
    setBusyKey('conflict')
    try {
      const baseRevision = await resolveLocalBaseRevision()
      const res = await desktopApi.mergeProjectSpec(serverId, selectedProjectId, {
        base_revision: baseRevision,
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
    if (!merged.merged_spec || !canEdit) return
    try {
      const planOutcome = await desktopApi.planProjectSpec(serverId, selectedProjectId, {
        spec: merged.merged_spec,
        base_revision: merged.head_revision,
        origin: 'desktop',
      })
      if (planOutcome.outcome === 'conflict') {
        setConflictState({ conflict: planOutcome.conflict, ours: merged.merged_spec })
        return
      }
      const plan = planOutcome.plan
      if (plan.errors.length > 0 || plan.warnings.length > 0 || plan.budget.status !== 'ok') {
        setAckPlanWarnings(false)
        setPlanPreview(plan)
        return
      }
      const outcome = await desktopApi.applyProjectSpec(serverId, selectedProjectId, {
        plan_id: plan.id,
        expected_head: plan.head_revision,
        acknowledge_warnings: false,
      })
      if (outcome.outcome === 'pending_approval') {
        notifyPendingApproval()
        await qc.invalidateQueries({ queryKey: ['desktop', serverId, 'spec-plans', selectedProjectId] })
        return
      }
      if (outcome.outcome === 'applied') {
        const fresh = await desktopApi.getProjectSpec(serverId, selectedProjectId)
        if (linkedDir && fresh.source_text) {
          await desktopApi.writeLocalHopletToml({
            dir: linkedDir,
            content: fresh.source_text,
            baseRevision: fresh.revision,
            baseHash: fresh.hash,
            projectId: selectedProjectId,
            serverUrl,
            expectedRawSha256: localToml?.raw_sha256 ?? null,
          })
        }
        toast.success(
          `Resolved & applied rev ${fresh.revision}`,
          outcome.result.message ? { description: outcome.result.message } : undefined,
        )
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
    if (!head || !selectedProjectId || !canEdit) return
    setBusyKey(`svc:${serviceName}`)
    try {
      const nextSpec: ProjectSpec = JSON.parse(JSON.stringify(head.spec))
      mutate(nextSpec)
      const planOutcome = await desktopApi.planProjectSpec(serverId, selectedProjectId, {
        spec: nextSpec,
        base_revision: head.revision,
        origin: 'desktop',
      })
      if (planOutcome.outcome === 'conflict') {
        setConflictState({ conflict: planOutcome.conflict, ours: nextSpec })
        return
      }
      const plan = planOutcome.plan
      if (plan.changes.length === 0) return
      if (plan.errors.length > 0 || plan.warnings.length > 0 || plan.budget.status !== 'ok') {
        setAckPlanWarnings(false)
        setPlanPreview(plan)
        return
      }
      const outcome = await desktopApi.applyProjectSpec(serverId, selectedProjectId, {
        plan_id: plan.id,
        expected_head: plan.head_revision,
        acknowledge_warnings: false,
      })
      if (outcome.outcome === 'conflict') {
        setConflictState({ conflict: outcome.conflict, ours: nextSpec })
        return
      }
      if (outcome.outcome === 'pending_approval') {
        notifyPendingApproval()
        await qc.invalidateQueries({ queryKey: ['desktop', serverId, 'spec-plans', selectedProjectId] })
        return
      }
      // Auto-patch linked local hoplet.toml preserving comments & style!
      if (linkedDir && localToml?.exists && outcome.result.revision != null) {
        try {
          const patched = await desktopApi.patchLocalHopletToml({
            dir: linkedDir,
            changes: plan.changes,
            baseRevision: outcome.result.revision,
            baseHash: outcome.result.spec_hash ?? plan.spec_hash,
            projectId: selectedProjectId,
            serverUrl,
            expectedRawSha256: localToml.raw_sha256 ?? null,
          })
          toast.success(`${summary} · Patched hoplet.toml`, {
            description: outcome.result.message ?? undefined,
            action: patched.changed
              ? {
                  label: 'View diff',
                  onClick: () =>
                    setDiffDialog({ before: patched.previous_text, after: patched.next_text }),
                }
              : undefined,
          })
        } catch {
          toast.success(
            `${summary} (rev ${outcome.result.revision})`,
            outcome.result.message ? { description: outcome.result.message } : undefined,
          )
        }
      } else {
        toast.success(
          `${summary} (rev ${outcome.result.revision ?? plan.target_revision})`,
          outcome.result.message ? { description: outcome.result.message } : undefined,
        )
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
  const databaseEntries = Object.entries(head?.spec?.databases ?? {})

  return (
    <Page
      title="Topology"
      description={
        selectedProjectName ? (
          <span className="inline-flex flex-wrap items-center gap-2 text-caption tabular-nums">
            <span className="font-medium text-foreground">{selectedProjectName}</span>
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
          Create a project or deploy an app to manage its topology and hoplet.toml configuration.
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
              {(() => {
                const projectApps = apps.filter(
                  (a) => !a.parent_app_id && a.project_id === selectedProjectId,
                )
                const summary = summarizeIncidents(projectApps, [])
                if (projectApps.length === 0) return null
                return (
                  <span className="inline-flex flex-wrap items-center gap-x-2 gap-y-0.5 text-micro tabular-nums">
                    {summary.counts.failed > 0 && (
                      <span className="font-medium text-fail">{summary.counts.failed} failed</span>
                    )}
                    {summary.counts.deploying > 0 && (
                      <span className="font-medium text-busy">
                        {summary.counts.deploying} deploying
                      </span>
                    )}
                    {summary.counts.stopped > 0 && (
                      <span className="text-muted-foreground">
                        {summary.counts.stopped} stopped
                      </span>
                    )}
                    {summary.counts.sleeping > 0 && (
                      <span className="text-muted-foreground">
                        {summary.counts.sleeping} sleeping
                      </span>
                    )}
                    {summary.counts.running > 0 && (
                      <span className="text-ok-text">{summary.counts.running} running</span>
                    )}
                  </span>
                )
              })()}
              {linkedDir && (
                <span className="truncate font-mono text-caption text-muted-foreground">
                  {linkedDir}/hoplet.toml
                </span>
              )}
              {budget && tab !== 'services' && (
                <Badge
                  variant="solid"
                  color={
                    budget.status === 'ok'
                      ? 'gray'
                      : budget.status === 'warning'
                        ? 'amber'
                        : 'red'
                  }
                  size="compact"
                  className="tabular-nums"
                >
                  RAM {formatBytes(budget.guaranteed_high_bytes)} / {formatBytes(budget.available_bytes)}
                </Badge>
              )}
            </div>

            <div className="flex items-center gap-2">
              {syncStatus.state === 'push' && canEdit && (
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
                  Pull to hoplet.toml
                </Button>
              )}
              {syncStatus.state === 'conflict' && canEdit && (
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
                  Write hoplet.toml
                </Button>
              )}
            </div>
          </div>

          {/* Local hoplet.toml parse / validation errors */}
          {localToml?.parse_error && (
            <Banner role="alert" status="error" contrast="high" size="compact">
              <BannerTitle>Local hoplet.toml parse error</BannerTitle>
              <BannerDescription className="font-mono text-caption whitespace-pre-wrap">
                {localToml.parse_error}
              </BannerDescription>
            </Banner>
          )}

          {localToml && !localToml.parse_error && localToml.validation_errors.length > 0 && (
            <Banner role="alert" status="warning" contrast="high" size="compact">
              <BannerTitle>
                Local hoplet.toml has {localToml.validation_errors.length} validation{' '}
                {localToml.validation_errors.length === 1 ? 'issue' : 'issues'}
              </BannerTitle>
              <BannerDescription>
                <ul className="mt-1 list-disc space-y-0.5 pl-4 font-mono text-caption">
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
                {String(headQuery.error)} — make sure this Hoplet server is upgraded to a version that
                supports the hoplet.toml v2 spec API.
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
              { id: 'toml', label: 'hoplet.toml', icon: FileCode2 },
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
              <div className="scroll-fade-x overflow-x-auto scrollbar-hide">
                <Tabs
                  variant="underline"
                  aria-label="Topology sections"
                  selectedIndex={activeIdx}
                  onSelect={(idx) => {
                    const next = topoTabs[idx]
                    if (next) setTab(next.id)
                  }}
                >
                  {topoTabs.map((t, idx) => (
                    <TabsItem key={t.id} index={idx} label={t.label} />
                  ))}
                </Tabs>
              </div>
            )
          })()}

          {tab === 'services' && serviceEntries.length > 0 && (
            <Panel title="Service connections" flush>
              <div className="divide-y divide-border/70">
                {serviceEntries.map(([name, service]) => {
                  const app = projectAppsBySlug.get(name)
                  const databases = referencedDatabases(service, databaseEntries.map(([key]) => key))
                  const linkClass = 'rounded-sm text-left font-medium underline-offset-4 hover:underline focus-visible:ring-2 focus-visible:ring-ring'
                  return (
                    <div key={name} className="grid grid-cols-[1fr_auto_1fr_auto_1fr] items-center gap-2 px-4 py-3 text-body [overflow-wrap:anywhere]">
                      <div className="min-w-0 space-y-1 text-caption">
                        {service.domains?.length ? service.domains.map(domain => (
                          <div key={domain} className="flex items-center gap-1.5">
                            <Globe aria-hidden className="size-3.5 shrink-0" />
                            {domain}
                          </div>
                        )) : <span className="text-muted-foreground">No domain</span>}
                      </div>
                      <ChevronRight aria-hidden className={cn('size-4 text-muted-foreground', !service.domains?.length && 'invisible')} />
                      <div className="min-w-0">
                        {app ? (
                          <button type="button" className={linkClass} onClick={() => onOpenApp(app.id)}>{name}</button>
                        ) : name}
                        {service.port && !service.static_site && service.kind !== 'static' ? (
                          <span className="ml-1 text-caption text-muted-foreground tabular-nums">:{service.port}</span>
                        ) : null}
                      </div>
                      <ChevronRight aria-hidden className={cn('size-4 text-muted-foreground', !databases.length && 'invisible')} />
                      <div className="flex min-w-0 flex-col items-start gap-1 text-caption">
                        {databases.length ? databases.map(dbName => {
                          const db = projectDbsByName.get(dbName)
                          return db && onOpenDatabase ? (
                            <button key={dbName} type="button" className={linkClass} onClick={() => onOpenDatabase(db.id)}>
                              {dbName}
                            </button>
                          ) : <span key={dbName}>{dbName}</span>
                        }) : <span className="text-muted-foreground">No database reference</span>}
                      </div>
                    </div>
                  )
                })}
              </div>
            </Panel>
          )}

          {/* Host RAM Budget Card — shown on Services tab where memory sliders live */}
          {tab === 'services' && budget && (() => {
            const guaranteedPct =
              budget.available_bytes > 0
                ? (budget.guaranteed_high_bytes / budget.available_bytes) * 100
                : 0
            const burstExtraBytes = Math.max(
              0,
              budget.worst_case_max_bytes - budget.guaranteed_high_bytes,
            )
            const burstPct =
              budget.available_bytes > 0
                ? (burstExtraBytes / budget.available_bytes) * 100
                : 0
            const totalPct = guaranteedPct + burstPct
            const guaranteedBarClass =
              guaranteedPct >= 95
                ? 'bg-fail'
                : guaranteedPct >= 85
                  ? 'bg-warn'
                  : 'bg-foreground/85'
            const burstBarClass =
              totalPct >= 95 || budget.status === 'error'
                ? 'bg-fail'
                : totalPct >= 85 || budget.status === 'warning'
                  ? 'bg-warn'
                  : 'bg-chart-2'
            return (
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
                      ? 'gray'
                      : budget.status === 'warning'
                        ? 'amber'
                        : 'red'
                  }
                  className="tabular-nums"
                >
                  {(budget.overcommit_ratio ?? 0).toFixed(2)}x overcommit
                </Badge>
              }
            >
              <div className="space-y-3">
                <div className="grid grid-cols-2 gap-3 text-caption sm:grid-cols-4">
                  <div>
                    <div className="text-muted-foreground">Host RAM</div>
                    <div className="font-medium text-foreground tabular-nums">
                      {formatBytes(budget.host_total_bytes)}
                    </div>
                  </div>
                  <div>
                    <div className="text-muted-foreground">Available (after OS)</div>
                    <div className="font-medium text-foreground tabular-nums">
                      {formatBytes(budget.available_bytes)}
                    </div>
                  </div>
                  <div>
                    <div className="text-muted-foreground">Guaranteed RAM</div>
                    <div className="font-medium text-foreground tabular-nums">
                      {formatBytes(budget.guaranteed_high_bytes)}
                    </div>
                  </div>
                  <div>
                    <div className="text-muted-foreground">Max burst RAM</div>
                    <div className="font-medium text-foreground tabular-nums">
                      {formatBytes(budget.worst_case_max_bytes)}
                    </div>
                  </div>
                </div>
                <div className="h-2.5 w-full overflow-hidden rounded-full bg-surface">
                  <div className="flex h-full w-full">
                    <div
                      className={cn('h-full transition-[width] duration-200', guaranteedBarClass)}
                      style={{ width: `${Math.min(100, guaranteedPct)}%` }}
                    />
                    <div
                      className={cn('h-full transition-[width] duration-200', burstBarClass)}
                      style={{ width: `${Math.min(100, burstPct)}%` }}
                    />
                  </div>
                </div>
                <div className="flex flex-wrap items-center justify-between gap-2 text-caption text-muted-foreground tabular-nums">
                  <div className="flex flex-wrap items-center gap-4">
                    <span className="inline-flex items-center gap-1.5">
                      <span className={cn('size-2 rounded-sm', guaranteedBarClass)} />
                      Guaranteed ({formatBytes(budget.guaranteed_high_bytes)})
                    </span>
                    <span className="inline-flex items-center gap-1.5">
                      <span className={cn('size-2 rounded-sm', burstBarClass)} />
                      Burst (+{formatBytes(burstExtraBytes)})
                    </span>
                  </div>
                  <span>
                    Soft limits: {budget.memory_high_supported ? 'active' : 'best-effort'} · OS reserve {formatBytes(budget.system_reserve_bytes)}
                  </span>
                </div>
              </div>
            </Panel>
            )
          })()}

          {/* Services & Databases Lists */}
          {tab === 'services' && head && (
            <div className="space-y-4">
              {serviceEntries.length === 0 && databaseEntries.length === 0 ? (
                <EmptyState icon={Layers} title="No services or databases declared">
                  Deploy an app into this project or push a hoplet.toml spec.
                </EmptyState>
              ) : (
                <>
                  {serviceEntries.length > 0 && (
                    <Panel flush>
                      <div className="divide-y divide-border/80">
                        {serviceEntries.map(([svcName, svc]) => {
                          const liveApp = projectAppsBySlug.get(svcName)
                          const isStatic = svc.kind === 'static' || Boolean(svc.static_site)
                          const isCompose =
                            liveApp?.build_type === 'compose' ||
                            svc.build_type === 'compose' ||
                            Boolean(svc.compose_path)
                          const currentMaxMb = Math.round(
                            (svc.memory?.max_bytes ?? 512 * 1024 * 1024) / (1024 * 1024),
                          )
                          const draftMb = memoryDraft[svcName] ?? currentMaxMb
                          const sleepVal = normalizeSleepValue(svc.sleep_after_secs)
                          const sleepChoices = sleepOptionsFor(sleepVal)
                          return (
                            <div key={svcName} className="space-y-3 px-5 py-4">
                              <div className="flex flex-wrap items-start justify-between gap-3">
                                <div className="min-w-0 space-y-1">
                                  <div className="flex flex-wrap items-center gap-2">
                                    {liveApp ? (
                                      <button
                                        type="button"
                                        className="text-subtitle font-medium text-foreground transition-colors hover:text-primary"
                                        onClick={() => onOpenApp(liveApp.id)}
                                      >
                                        {svcName}
                                      </button>
                                    ) : (
                                      <span className="text-subtitle font-medium text-foreground">
                                        {svcName}
                                      </span>
                                    )}
                                    <Badge variant="solid" color={isStatic ? 'blue' : 'gray'} size="compact">
                                      {isStatic ? 'static · 0 MB' : svc.kind ?? 'server'}
                                    </Badge>
                                    {svc.framework && (
                                      <Badge variant="solid" color="gray" size="compact">
                                        {svc.framework}
                                      </Badge>
                                    )}
                                  </div>
                                  <div className="flex flex-wrap items-center gap-2 font-mono text-caption text-muted-foreground tabular-nums">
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
                                      size="compact"
                                    >
                                      {liveApp.sleeping ? 'sleeping' : liveApp.status}
                                    </Status>
                                  )}
                                  {liveApp?.sleeping && canEdit && (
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
                                          toast.success(`Woke ${svcName}`)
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
                                <div className="divide-y divide-border/50 border-t border-border/60">
                                  <div className="space-y-2 py-3">
                                    <div className="flex flex-wrap items-center justify-between gap-2 text-caption">
                                      <span className="font-medium text-foreground">
                                        Memory limit
                                        {draftMb !== currentMaxMb && (
                                          <span className="ml-2 font-normal text-muted-foreground">
                                            Unsaved change
                                          </span>
                                        )}
                                      </span>
                                      <span className="font-medium text-foreground tabular-nums">
                                        {draftMb} MB
                                      </span>
                                    </div>
                                    <div className="flex flex-wrap items-center gap-2.5">
                                      <input
                                        type="range"
                                        aria-label={`Memory limit for ${svcName} in MB`}
                                        min={128}
                                        max={maxSliderMb}
                                        step={64}
                                        disabled={!canEdit}
                                        value={Math.min(maxSliderMb, Math.max(128, draftMb))}
                                        onChange={(e) =>
                                          setMemoryDraft((prev) => ({
                                            ...prev,
                                            [svcName]: Number(e.target.value),
                                          }))
                                        }
                                        className="h-1.5 min-w-36 flex-1 accent-primary disabled:opacity-50"
                                      />
                                      <div className="flex items-center gap-1">
                                        {[256, 512, 1024, 2048]
                                          .filter((mb) => mb <= maxSliderMb)
                                          .map((mb) => (
                                            <Button
                                              key={mb}
                                              type="button"
                                              variant={draftMb === mb ? 'secondary' : 'ghost'}
                                              size="compact"
                                              disabled={!canEdit}
                                              onClick={() =>
                                                setMemoryDraft((prev) => ({
                                                  ...prev,
                                                  [svcName]: mb,
                                                }))
                                              }
                                              className="tabular-nums"
                                            >
                                              {mb >= 1024 ? `${mb / 1024}G` : `${mb}M`}
                                            </Button>
                                          ))}
                                      </div>
                                      {canEdit && draftMb !== currentMaxMb && (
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

                                  {!isCompose && (
                                    <div className="flex flex-wrap items-center justify-between gap-3 pt-3">
                                      <div>
                                        <div className="text-caption font-medium text-foreground">
                                          Idle sleep
                                        </div>
                                        {canEdit && (
                                          <div className="text-caption text-muted-foreground">
                                            Applies immediately
                                          </div>
                                        )}
                                      </div>
                                      <Select
                                        value={sleepVal}
                                        disabled={!canEdit}
                                        onValueChange={(v) => {
                                          if (!canEdit) return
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
                                          {sleepChoices.map((o, idx) => (
                                            <SelectItem key={o.value} value={o.value} index={idx}>
                                              {o.label}
                                            </SelectItem>
                                          ))}
                                        </SelectContent>
                                      </Select>
                                    </div>
                                  )}
                                </div>
                              )}
                            </div>
                          )
                        })}
                      </div>
                    </Panel>
                  )}

                  {databaseEntries.length > 0 && (
                    <Panel title={`Databases (${databaseEntries.length})`} flush>
                      <div className="divide-y divide-border/80">
                        {databaseEntries.map(([dbName, db]) => {
                          const liveDb = projectDbsByName.get(dbName)
                          const rowBody = (
                            <>
                              <div className="flex min-w-0 flex-wrap items-center gap-2.5">
                                <EngineMark
                                  engine={db.engine}
                                  className="size-4 shrink-0 text-muted-foreground"
                                />
                                <span className="text-body font-medium text-foreground">
                                  {dbName}
                                </span>
                                <span className="text-caption text-muted-foreground">
                                  {db.engine}
                                  {db.version ? ` ${db.version}` : ''}
                                </span>
                                {db.backups && (
                                  <Badge variant="solid" color="gray" size="compact">
                                    backups: {db.backups.schedule} (keep {db.backups.keep})
                                  </Badge>
                                )}
                              </div>
                              <div className="flex shrink-0 items-center gap-3">
                                {liveDb && (
                                  <Status tone={statusTone(liveDb.status)} size="compact">
                                    {liveDb.status}
                                  </Status>
                                )}
                                <span className="text-caption text-muted-foreground tabular-nums">
                                  {formatBytes(db.memory?.max_bytes ?? 1024 * 1024 * 1024)} limit
                                </span>
                                {liveDb && onOpenDatabase && (
                                  <ChevronRight className="size-4 text-muted-foreground/60" />
                                )}
                              </div>
                            </>
                          )
                          return liveDb && onOpenDatabase ? (
                            <button
                              key={dbName}
                              type="button"
                              onClick={() => onOpenDatabase(liveDb.id)}
                              className="flex w-full flex-wrap items-center justify-between gap-3 px-5 py-3.5 text-left transition-colors hover:bg-hover focus-visible:bg-hover focus-visible:outline-none"
                            >
                              {rowBody}
                            </button>
                          ) : (
                            <div
                              key={dbName}
                              className="flex flex-wrap items-center justify-between gap-3 px-5 py-3.5"
                            >
                              {rowBody}
                            </div>
                          )
                        })}
                      </div>
                    </Panel>
                  )}
                </>
              )}
            </div>
          )}

          {/* Rendered Server / Local hoplet.toml */}
          {tab === 'toml' && head && (() => {
            const showLocal = tomlViewSource === 'local' && Boolean(localToml?.exists)
            const displayedText = showLocal
              ? (localToml?.raw_text ?? '')
              : (head.source_text ?? '# No rendered hoplet.toml available')
            return (
              <Panel
                title={showLocal ? 'Local hoplet.toml' : `Server hoplet.toml · rev ${head.revision}`}
                description={
                  showLocal
                    ? localToml?.path
                    : `Hash ${head.hash.slice(0, 12)}`
                }
                actions={
                  <div className="flex items-center gap-2">
                    {localToml?.exists && (
                      <SegmentedControl<'server' | 'local'>
                        aria-label="hoplet.toml source"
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
                        void copyText(displayedText).then((ok) =>
                          ok ? toast.success('Copied hoplet.toml') : toast.error('Copy blocked'),
                        )
                      }}
                    >
                      Copy
                    </Button>
                  </div>
                }
              >
                <pre className="max-h-[65vh] overflow-auto rounded-lg bg-terminal p-4 font-mono text-caption leading-relaxed text-terminal-foreground">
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
              ) : revisionsQuery.isError ? (
                <div className="p-4">
                  <EmptyState
                    icon={AlertTriangle}
                    title="Could not load revision history"
                    action={
                      <Button
                        type="button"
                        variant="tertiary"
                        size="compact"
                        leadingIcon={RefreshCw}
                        onClick={() => void revisionsQuery.refetch()}
                      >
                        Try again
                      </Button>
                    }
                  >
                    {String(revisionsQuery.error)}
                  </EmptyState>
                </div>
              ) : (revisionsQuery.data ?? []).length === 0 ? (
                <EmptyState icon={RotateCcw} title="No revisions recorded yet" />
              ) : (
                <div className="divide-y divide-border/80">
                  {(revisionsQuery.data ?? []).map((rev) => (
                    <div
                      key={rev.revision}
                      className="flex flex-wrap items-center justify-between gap-3 px-5 py-3.5"
                    >
                      <div className="min-w-0 space-y-0.5">
                        <div className="flex flex-wrap items-center gap-2">
                          <span className="font-mono text-body font-semibold tabular-nums">
                            rev {rev.revision}
                          </span>
                          <Badge variant="solid" color="gray" size="compact">
                            {rev.origin}
                          </Badge>
                          <span className="truncate text-body text-foreground">{rev.summary}</span>
                        </div>
                        <div className="text-caption text-muted-foreground tabular-nums">
                          {rev.author_name ?? rev.author_id ?? 'system'} · {relativeTime(rev.created_at)} ·{' '}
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
                        {canEdit && head && rev.revision !== head.revision && (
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
            <SecretsPanel
              key={`${serverId}:${selectedProjectId}`}
              serverId={serverId}
              projectId={selectedProjectId}
              canEdit={canEdit}
              canReveal={role === 'admin' || role === 'owner'}
            />
          )}

          {/* Pending MCP Approvals */}
          {tab === 'approvals' && (
            <ApprovalInbox
              serverId={serverId}
              projectId={selectedProjectId}
              role={role}
              onApplied={() => void refreshAll()}
            />
          )}

          {/* Runtime, Local & Remote Drift */}
          {tab === 'drift' && (
            <div className="space-y-3">
              {driftQuery.isLoading ? (
                <Panel flush>
                  <SkeletonRows rows={3} />
                </Panel>
              ) : driftQuery.isError ? (
                <EmptyState
                  icon={AlertTriangle}
                  title="Could not check drift"
                  action={
                    <Button
                      type="button"
                      variant="tertiary"
                      size="compact"
                      leadingIcon={RefreshCw}
                      onClick={() => void driftQuery.refetch()}
                    >
                      Try again
                    </Button>
                  }
                >
                  {String(driftQuery.error)}
                </EmptyState>
              ) : driftQuery.data?.in_sync ? (
                <Banner status="success">
                  <BannerTitle>Runtime matches rev {driftQuery.data.head_revision}</BannerTitle>
                  <BannerDescription>
                    No local, remote, or runtime drift detected against the active project spec.
                  </BannerDescription>
                </Banner>
              ) : (
                <>
                  {(driftQuery.data?.local_drift.length ?? 0) > 0 && (
                    <Panel
                      title={`Local hoplet.toml drift (${driftQuery.data?.local_drift.length ?? 0})`}
                      actions={
                        canEdit ? (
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
                        ) : undefined
                      }
                      flush
                    >
                      <div className="divide-y divide-border/70 px-4 py-2 font-mono text-caption">
                        {(driftQuery.data?.local_drift ?? []).map((c, idx) => (
                          <div key={`local-${c.path}-${idx}`} className="py-1.5">
                            <span className="font-semibold">
                              {c.op === 'add' ? '+' : c.op === 'remove' ? '-' : '~'} {c.path}
                            </span>
                            {c.old !== undefined && c.old !== null && (
                              <span className="ml-2 text-muted-foreground line-through">
                                {JSON.stringify(c.old)}
                              </span>
                            )}
                            {c.new !== undefined && c.new !== null && (
                              <span className="ml-2">→ {JSON.stringify(c.new)}</span>
                            )}
                          </div>
                        ))}
                      </div>
                    </Panel>
                  )}

                  {(driftQuery.data?.remote_drift.length ?? 0) > 0 && (
                    <Panel
                      title={`Server changes since rev ${driftQuery.data?.base_revision ?? 0} (${driftQuery.data?.remote_drift.length ?? 0})`}
                      actions={
                        linkedDir ? (
                          <Button
                            type="button"
                            variant="tertiary"
                            size="compact"
                            leadingIcon={ArrowDownToLine}
                            loading={busyKey === 'pull'}
                            onClick={() => void handlePullToLocal()}
                          >
                            Pull to hoplet.toml
                          </Button>
                        ) : undefined
                      }
                      flush
                    >
                      <div className="divide-y divide-border/70 px-4 py-2 font-mono text-caption">
                        {(driftQuery.data?.remote_drift ?? []).map((c, idx) => (
                          <div key={`remote-${c.path}-${idx}`} className="py-1.5">
                            <span className="font-semibold">
                              {c.op === 'add' ? '+' : c.op === 'remove' ? '-' : '~'} {c.path}
                            </span>
                            {c.old !== undefined && c.old !== null && (
                              <span className="ml-2 text-muted-foreground line-through">
                                {JSON.stringify(c.old)}
                              </span>
                            )}
                            {c.new !== undefined && c.new !== null && (
                              <span className="ml-2">→ {JSON.stringify(c.new)}</span>
                            )}
                          </div>
                        ))}
                      </div>
                    </Panel>
                  )}

                  {(driftQuery.data?.runtime_drift.length ?? 0) > 0 && (
                    <div className="divide-y divide-border/70 overflow-hidden rounded-xl border border-border/80 bg-card">
                      {(driftQuery.data?.runtime_drift ?? []).map((item, idx) => {
                        const liveApp = projectAppsBySlug.get(item.service)
                        const canRestart =
                          canEdit &&
                          Boolean(liveApp) &&
                          item.kind !== 'static_missing' &&
                          item.kind !== 'runtime_unavailable'
                        return (
                          <div
                            key={`${item.service}-${item.kind}-${idx}`}
                            className="flex flex-wrap items-center justify-between gap-3 px-4 py-3 text-body"
                          >
                            <div className="min-w-0">
                              <div className="flex flex-wrap items-center gap-2">
                                <GitBranch className="size-3.5 text-warn-text" />
                                <span className="font-mono font-semibold">{item.service}</span>
                                <Badge variant="solid" color="amber" size="compact">
                                  {formatDriftKind(item.kind)}
                                </Badge>
                              </div>
                              <div className="mt-1 font-mono text-caption text-muted-foreground">
                                expected <span className="rounded bg-ok/10 px-1 text-foreground">{item.expected}</span> · actual{' '}
                                <span className="rounded bg-warn/10 px-1 text-foreground">{item.actual}</span>
                              </div>
                            </div>
                            <div className="flex items-center gap-1.5">
                              {canRestart && liveApp && (
                                <Button
                                  type="button"
                                  variant="tertiary"
                                  size="compact"
                                  leadingIcon={RotateCcw}
                                  loading={busyKey === `restart:${liveApp.id}`}
                                  onClick={async () => {
                                    setBusyKey(`restart:${liveApp.id}`)
                                    try {
                                      await desktopApi.appAction(serverId, liveApp.id, 'restart')
                                      toast.success(`Restarted ${item.service}`)
                                      await refreshAll()
                                    } catch (e) {
                                      toast.error(String(e))
                                    } finally {
                                      setBusyKey(null)
                                    }
                                  }}
                                >
                                  Restart
                                </Button>
                              )}
                              {liveApp && (
                                <Button
                                  type="button"
                                  variant="ghost"
                                  size="compact"
                                  onClick={() => onOpenApp(liveApp.id)}
                                >
                                  Open app
                                </Button>
                              )}
                            </div>
                          </div>
                        )
                      })}
                    </div>
                  )}
                </>
              )}
            </div>
          )}
        </>
      )}

      {/* Plan Preview Dialog */}
      <Dialog open={Boolean(planPreview) && !confirmApplyPlan} onOpenChange={(o) => !o && setPlanPreview(null)}>
        <DialogContent className="max-w-2xl">
          <DialogHeader>
            <DialogTitle>Review hoplet.toml plan</DialogTitle>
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
                  <ul className="mt-1 list-disc space-y-0.5 pl-4 text-caption">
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
                  <ul className="mt-1 list-disc space-y-0.5 pl-4 font-mono text-caption">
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
                  <ul className="mt-1 list-disc space-y-0.5 pl-4 text-caption">
                    {planPreview.warnings.map((w, i) => (
                      <li key={i}>{w}</li>
                    ))}
                  </ul>
                </BannerDescription>
              </Banner>
            )}
            {planPreview && planPreview.validation_issues.length > 0 && (
              <div className="space-y-1.5 rounded-lg border border-border/80 bg-surface/60 p-3 text-caption">
                <div className="font-medium text-foreground">Validation notes</div>
                {planPreview.validation_issues.map((issue, idx) => (
                  <div key={idx} className="font-mono">
                    <span className={issue.severity === 'error' ? 'text-fail' : 'text-warn-text'}>
                      [{issue.severity}]
                    </span>{' '}
                    <span className="text-foreground">{issue.path}:</span>{' '}
                    <span className="text-muted-foreground">{issue.message}</span>
                    {issue.fix_hint && (
                      <div className="pl-4 text-micro text-primary">Hint: {issue.fix_hint}</div>
                    )}
                  </div>
                ))}
              </div>
            )}
            <div className="space-y-1.5 rounded-lg border border-border/80 bg-surface/60 p-3 font-mono text-caption">
              {(planPreview?.changes ?? []).length === 0 ? (
                <div className="text-muted-foreground">No spec field changes.</div>
              ) : (
                (planPreview?.changes ?? []).map((c, idx) => (
                  <div
                    key={`${c.path}-${idx}`}
                    className={cn(
                      c.op === 'add'
                        ? 'text-foreground'
                        : c.op === 'remove'
                          ? 'text-muted-foreground line-through'
                          : 'text-foreground',
                    )}
                  >
                    <span className={c.op === 'add' ? 'text-ok-text' : c.op === 'remove' ? 'text-fail' : 'text-warn-text'}>
                      {c.op === 'add' ? '+' : c.op === 'remove' ? '-' : '~'}
                    </span>{' '}
                    {c.path} {c.new !== undefined ? `→ ${JSON.stringify(c.new)}` : ''}
                  </div>
                ))
              )}
            </div>
          </div>
          <DialogFooter className="flex-wrap items-center justify-between gap-2">
            {planPreview &&
            (planPreview.warnings.length > 0 || planPreview.budget.status === 'warning') ? (
              <label className="inline-flex cursor-pointer items-center gap-2 text-caption text-muted-foreground">
                <Checkbox
                  checked={ackPlanWarnings}
                  onCheckedChange={(checked) => setAckPlanWarnings(Boolean(checked))}
                />
                Acknowledge warnings
              </label>
            ) : (
              <span />
            )}
            <div className="flex items-center gap-2">
              <Button type="button" variant="tertiary" onClick={() => setPlanPreview(null)}>
                Cancel
              </Button>
              <Button
                type="button"
                variant={planPreview?.destructive_ops.length ? 'destructive' : 'primary'}
                loading={busyKey === 'apply-plan'}
                disabled={Boolean(
                  planPreview &&
                    (planPreview.errors.length > 0 ||
                      planPreview.budget.status === 'error' ||
                      ((planPreview.warnings.length > 0 || planPreview.budget.status === 'warning') &&
                        !ackPlanWarnings)),
                )}
                onClick={() => {
                  if (!planPreview) return
                  if (planPreview.destructive_ops.length > 0 && !planPreview.requires_approval) {
                    setConfirmApplyPlan(planPreview)
                    return
                  }
                  void handleApplyPlan(planPreview).catch((e) => toast.error(String(e)))
                }}
              >
                {planPreview?.requires_approval ? 'Submit for approval' : 'Apply plan'}
              </Button>
            </div>
          </DialogFooter>
        </DialogContent>
      </Dialog>

      {/* Diff Dialog (after auto-patching hoplet.toml) */}
      <Dialog open={Boolean(diffDialog)} onOpenChange={(o) => !o && setDiffDialog(null)}>
        <DialogContent className="max-w-3xl">
          <DialogHeader>
            <DialogTitle>hoplet.toml patch diff</DialogTitle>
            <DialogDescription>
              Comments, formatting, and untouched keys were preserved.
            </DialogDescription>
          </DialogHeader>
          <div className="grid max-h-[60vh] grid-cols-1 gap-3 overflow-y-auto sm:grid-cols-2">
            <pre className="rounded-lg border border-border/80 bg-surface/60 p-3 font-mono text-micro whitespace-pre-wrap">
              {diffDialog?.before}
            </pre>
            <pre className="rounded-lg border border-border/80 bg-surface/60 p-3 font-mono text-micro whitespace-pre-wrap">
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
          <pre className="max-h-[55vh] overflow-auto rounded-lg border border-border/80 bg-surface/60 p-3 font-mono text-caption">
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
          if (confirmRevertRev === null || !head || !canEdit) return
          const targetRev = confirmRevertRev
          setBusyKey(`revert:${targetRev}`)
          try {
            const detail = await desktopApi.getSpecRevision(serverId, selectedProjectId, targetRev)
            const planOutcome = await desktopApi.planProjectSpec(serverId, selectedProjectId, {
              spec: detail.spec,
              toml: detail.source_text ?? null,
              base_revision: head.revision,
              origin: 'desktop',
            })
            if (planOutcome.outcome === 'conflict') {
              setConflictState({ conflict: planOutcome.conflict, ours: detail.spec })
              return
            }
            const plan = planOutcome.plan
            if (plan.errors.length > 0 || plan.warnings.length > 0 || plan.budget.status !== 'ok') {
              setAckPlanWarnings(false)
              setPlanPreview(plan)
              return
            }
            const outcome = await desktopApi.applyProjectSpec(serverId, selectedProjectId, {
              plan_id: plan.id,
              expected_head: plan.head_revision,
              acknowledge_warnings: false,
            })
            if (outcome.outcome === 'pending_approval') {
              notifyPendingApproval()
              await qc.invalidateQueries({
                queryKey: ['desktop', serverId, 'spec-plans', selectedProjectId],
              })
            } else if (outcome.outcome === 'applied') {
              toast.success(
                `Reverted to rev ${targetRev} (now rev ${outcome.result.revision ?? plan.target_revision})`,
                outcome.result.message ? { description: outcome.result.message } : undefined,
              )
              await refreshAll()
            } else {
              setConflictState({ conflict: outcome.conflict, ours: detail.spec })
            }
          } finally {
            setBusyKey(null)
          }
        }}
      />
      <ConfirmDialog
        open={confirmApplyPlan !== null}
        onOpenChange={(open) => !open && setConfirmApplyPlan(null)}
        title="Apply destructive plan?"
        description={`This will permanently apply: ${confirmApplyPlan?.destructive_ops.join(', ') ?? ''}.`}
        confirmLabel="Apply plan"
        onConfirm={async () => {
          if (confirmApplyPlan) await handleApplyPlan(confirmApplyPlan)
        }}
      />
    </Page>
  )
}
