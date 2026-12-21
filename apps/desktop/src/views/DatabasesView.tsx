import { useQuery } from '@tanstack/react-query'
import { save as saveDialog } from '@tauri-apps/plugin-dialog'
import {
  Activity,
  Archive,
  ChevronDown,
  ChevronUp,
  Copy,
  Database as DbIcon,
  Download,
  KeyRound,
  Loader2,
  Play,
  Plus,
  RefreshCw,
  RotateCcw,
  Search,
  Square,
  Terminal,
  Trash2,
} from 'lucide-react'
import { useCallback, useEffect, useEffectEvent, useMemo, useRef, useState, type FormEvent } from 'react'
import { toast } from 'sonner'
import { Page, Panel } from '@rig/ui/app/page'
import { EmptyState, Status, statusTone } from '@rig/ui/app/state'
import { Badge } from '@rig/ui/badge'
import { Banner, BannerDescription } from '@rig/ui/banner'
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
import { Field, FieldLabel } from '@rig/ui/field'
import { Input } from '@rig/ui/input'
import { Select, SelectContent, SelectItem, SelectTrigger } from '@rig/ui/select'
import { SearchInput } from '../components/SearchInput'
import { UsagePanel } from '../panels/UsagePanel'
import { formatBytes, relativeTime, WORKLOAD_STATUS_ORDER } from '@/lib/format'
import {
  backupDownloadExtension,
  backupRowActions,
  databaseActionState,
  databaseActionToast,
  deleteDatabaseConfirmConfig,
  detectDatabaseTransitions,
  isBackupInProgress,
  restoreConfirmDescription,
} from '@/lib/databaseBackups'
import { desktopApi } from '@/lib/ipc'
import { canAdminDatabase, canManageDatabaseLifecycle } from '@/lib/team'
import type {
  Backup,
  Database,
  DatabaseCredentials,
  DatabaseEngine,
  DatabaseEngineInfo,
  Project,
  Role,
} from '@/lib/types'

interface DatabasesViewProps {
  serverId: string
  role?: Role
  projects: Project[]
  databases: Database[]
  focusDbId?: string | null
  onConsumeFocusDb?: () => void
  autoOpenCreate?: boolean
  onConsumeAutoCreate?: () => void
  onOpenProject?: (projectId: string) => void
  onRefresh: () => void
}

function quickConnectCommand(db: Database, creds: DatabaseCredentials): string {
  switch (db.engine) {
    case 'postgres':
      return `psql '${creds.url}'`
    case 'redis':
      return `redis-cli -u '${creds.url}'`
    case 'mongodb':
      return `mongosh '${creds.url}'`
    case 'mysql':
    case 'mariadb':
      return `mysql -h ${db.host} -P ${db.port} -u ${db.username} -p'${creds.password}' ${db.db_name}`
    default:
      return creds.url
  }
}

function dbStatusTone(status: string) {
  if (status.toLowerCase() === 'creating') return 'busy' as const
  return statusTone(status)
}

function backupStatusTone(status: string) {
  const s = status.toLowerCase()
  if (s === 'ok') return 'ok' as const
  if (s === 'running') return 'busy' as const
  return statusTone(status)
}

const FALLBACK_ENGINES: DatabaseEngineInfo[] = [
  { engine: 'postgres', label: 'PostgreSQL', versions: ['17', '16', '15'], port: 5432 },
  { engine: 'mysql', label: 'MySQL', versions: ['8.4', '8.0'], port: 3306 },
  { engine: 'mariadb', label: 'MariaDB', versions: ['11.4', '10.11'], port: 3306 },
  { engine: 'redis', label: 'Redis', versions: ['7', '6'], port: 6379 },
  { engine: 'mongodb', label: 'MongoDB', versions: ['7', '6'], port: 27017 },
]

export function DatabasesView({
  serverId,
  role,
  projects,
  databases,
  focusDbId,
  onConsumeFocusDb,
  autoOpenCreate,
  onConsumeAutoCreate,
  onOpenProject,
  onRefresh,
}: DatabasesViewProps) {
  const canLifecycle = canManageDatabaseLifecycle(role)
  const canAdminDb = canAdminDatabase(role)
  const [search, setSearch] = useState('')
  const [highlightedDbId, setHighlightedDbId] = useState<string | null>(null)
  const [revealed, setRevealed] = useState<Record<string, DatabaseCredentials>>({})
  const [expandedBackups, setExpandedBackups] = useState<Record<string, Backup[]>>({})
  const [expandedMetrics, setExpandedMetrics] = useState<Record<string, boolean>>({})
  const [downloadingBackupId, setDownloadingBackupId] = useState<string | null>(null)
  const [loadingBackupDb, setLoadingBackupDb] = useState<string | null>(null)
  const [busyId, setBusyId] = useState<string | null>(null)
  const [createOpen, setCreateOpen] = useState(false)
  const [confirmState, setConfirmState] = useState<{
    title: string
    description: string
    target?: string
    requireTypedTarget?: boolean
    confirmLabel: string
    tone: 'danger' | 'warning'
    action: () => Promise<void>
  } | null>(null)
  const prevStatusRef = useRef<Map<string, string>>(new Map())
  const prevServerRef = useRef<string>(serverId)

  // Create Database form state
  const [projectId, setProjectId] = useState<string>(projects[0]?.id ?? '__new__')
  const [newProjectName, setNewProjectName] = useState('Default')
  const [dbName, setDbName] = useState('')
  const [engine, setEngine] = useState<DatabaseEngine>('postgres')
  const [version, setVersion] = useState('17')
  const [creating, setCreating] = useState(false)
  const defaultProjectIdRef = useRef<string>(projects[0]?.id ?? '__new__')
  defaultProjectIdRef.current = projects[0]?.id ?? '__new__'

  const enginesQuery = useQuery({
    queryKey: ['desktop', serverId, 'db-engines'],
    queryFn: () => desktopApi.listDatabaseEngines(serverId),
    enabled: createOpen,
  })

  const engines =
    enginesQuery.data && enginesQuery.data.length > 0 ? enginesQuery.data : FALLBACK_ENGINES
  const activeEngine = engines.find((e) => e.engine === engine) ?? engines[0]

  useEffect(() => {
    if (autoOpenCreate) {
      if (canLifecycle) setCreateOpen(true)
      onConsumeAutoCreate?.()
    }
  }, [autoOpenCreate, canLifecycle, onConsumeAutoCreate])

  useEffect(() => {
    if (!focusDbId) return
    setHighlightedDbId(focusDbId)
    setSearch('')
    const el = document.getElementById(`db-card-${focusDbId}`)
    if (el) el.scrollIntoView({ behavior: 'smooth', block: 'center' })
    onConsumeFocusDb?.()
    const timer = setTimeout(() => setHighlightedDbId((cur) => (cur === focusDbId ? null : cur)), 2400)
    return () => clearTimeout(timer)
  }, [focusDbId, onConsumeFocusDb])

  useEffect(() => {
    if (createOpen) {
      setProjectId(defaultProjectIdRef.current)
    }
  }, [createOpen])

  useEffect(() => {
    if (activeEngine && !activeEngine.versions.includes(version)) {
      setVersion(activeEngine.versions[0] ?? '')
    }
  }, [activeEngine, version])

  const reloadBackups = useCallback(
    async (dbId: string, silent = false) => {
      if (!silent) setLoadingBackupDb(dbId)
      try {
        const list = await desktopApi.listBackups(serverId, dbId)
        setExpandedBackups((prev) => ({ ...prev, [dbId]: list }))
      } catch (e) {
        if (!silent) toast.error(String(e))
      } finally {
        if (!silent) setLoadingBackupDb(null)
      }
    },
    [serverId],
  )

  // Automatically poll any expanded database that has an in-progress backup so
  // users see it finish and become downloadable without manual re-toggling.
  const activeBackupDbIds = useMemo(
    () =>
      Object.entries(expandedBackups)
        .filter(([, list]) => list.some((b) => isBackupInProgress(b.status)))
        .map(([id]) => id),
    [expandedBackups],
  )

  useEffect(() => {
    if (activeBackupDbIds.length === 0) return
    const timer = setInterval(() => {
      for (const dbId of activeBackupDbIds) {
        void reloadBackups(dbId, true)
      }
    }, 3000)
    return () => clearInterval(timer)
  }, [activeBackupDbIds, reloadBackups])

  const hasCreatingDatabases = useMemo(
    () => databases.some((d) => databaseActionState(d.status) === 'starting'),
    [databases],
  )

  const refreshStartingDatabases = useEffectEvent(onRefresh)
  useEffect(() => {
    if (!hasCreatingDatabases) return
    const timer = setInterval(() => refreshStartingDatabases(), 2500)
    return () => clearInterval(timer)
  }, [hasCreatingDatabases])

  useEffect(() => {
    if (prevServerRef.current !== serverId) {
      prevServerRef.current = serverId
      prevStatusRef.current = new Map(databases.map((d) => [d.id, d.status]))
      return
    }
    const events = detectDatabaseTransitions(prevStatusRef.current, databases)
    for (const ev of events) {
      if (ev.kind === 'ready') {
        toast.success(`${ev.name} is ready`)
      } else {
        toast.error(`${ev.name} failed to start`, {
          description: ev.error ?? undefined,
        })
      }
    }
    prevStatusRef.current = new Map(databases.map((d) => [d.id, d.status]))
  }, [databases, serverId])

  const filteredDatabases = useMemo(() => {
    const q = search.trim().toLowerCase()
    const list = !q
      ? databases
      : databases.filter(
          (d) =>
            d.name.toLowerCase().includes(q) ||
            d.engine.toLowerCase().includes(q) ||
            d.project_name.toLowerCase().includes(q) ||
            d.db_name.toLowerCase().includes(q),
        )
    const statusRank = (status: string) =>
      status.toLowerCase() === 'creating' ? 2 : (WORKLOAD_STATUS_ORDER[status] ?? 5)
    return [...list].sort(
      (a, b) => statusRank(a.status) - statusRank(b.status) || a.name.localeCompare(b.name),
    )
  }, [databases, search])
  const runningCount = databases.filter((d) => d.status === 'running').length

  async function toggleDb(db: Database, action: 'start' | 'stop') {
    setBusyId(db.id)
    try {
      await desktopApi.databaseAction(serverId, db.id, action)
      if (action === 'start') {
        prevStatusRef.current.set(db.id, 'creating')
      }
      toast.success(databaseActionToast(db.name, action))
      onRefresh()
    } catch (e) {
      toast.error(String(e))
    } finally {
      setBusyId(null)
    }
  }

  async function reveal(db: Database) {
    if (revealed[db.id]) {
      setRevealed((prev) => {
        const next = { ...prev }
        delete next[db.id]
        return next
      })
      return
    }
    try {
      const creds = await desktopApi.revealDatabase(serverId, db.id)
      setRevealed((prev) => ({ ...prev, [db.id]: creds }))
    } catch (e) {
      toast.error(String(e))
    }
  }

  async function toggleBackups(db: Database) {
    if (expandedBackups[db.id]) {
      setExpandedBackups((prev) => {
        const next = { ...prev }
        delete next[db.id]
        return next
      })
      return
    }
    await reloadBackups(db.id)
  }

  async function triggerBackup(db: Database) {
    setLoadingBackupDb(db.id)
    try {
      await desktopApi.createBackup(serverId, db.id)
      toast.success(`Backup started for ${db.name}`)
      await reloadBackups(db.id)
    } catch (e) {
      toast.error(String(e))
    } finally {
      setLoadingBackupDb(null)
    }
  }

  async function handleDownloadBackup(db: Database, backup: Backup) {
    const ext = backupDownloadExtension(db.engine)
    const slug = db.name.toLowerCase().replace(/[^a-z0-9]+/g, '-').replace(/^-|-$/g, '') || 'db'
    const dest = await saveDialog({
      title: `Save Backup of ${db.name}`,
      defaultPath: `${slug}-${backup.id.slice(-8)}.${ext}`,
    })
    if (!dest) return
    setDownloadingBackupId(backup.id)
    try {
      const saved = await desktopApi.downloadBackup(serverId, backup.id, dest)
      toast.success(`Saved backup (${formatBytes(saved.bytes)})`, {
        description: saved.path,
      })
    } catch (err) {
      toast.error(String(err))
    } finally {
      setDownloadingBackupId(null)
    }
  }

  async function handleDeleteDb(db: Database) {
    setBusyId(db.id)
    try {
      await desktopApi.deleteDatabase(serverId, db.id)
      toast.success(`Deleted database ${db.name}`)
      onRefresh()
    } catch (e) {
      toast.error(String(e))
    } finally {
      setBusyId(null)
    }
  }

  async function handleCreate(e: FormEvent) {
    e.preventDefault()
    if (!dbName.trim()) return
    setCreating(true)
    try {
      let targetProjectId = projectId
      if (targetProjectId === '__new__') {
        const proj = await desktopApi.createProject(
          serverId,
          newProjectName.trim() || 'Default',
          '',
        )
        targetProjectId = proj.id
      }
      const created = await desktopApi.createDatabase(serverId, {
        project_id: targetProjectId,
        name: dbName.trim(),
        engine,
        version: version || null,
      })
      if (databaseActionState(created.status) === 'starting') {
        prevStatusRef.current.set(created.id, 'creating')
      }
      toast.success(`Starting ${created.engine} database "${created.name}"`)
      setDbName('')
      setCreateOpen(false)
      onRefresh()
    } catch (err) {
      toast.error(String(err))
    } finally {
      setCreating(false)
    }
  }

  return (
    <Page
      title="Databases"
      description={
        databases.length > 0 ? (
          <span className="tabular-nums">
            {runningCount}/{databases.length} running
          </span>
        ) : undefined
      }
      actions={
        canLifecycle ? (
          <Button type="button" variant="primary" leadingIcon={Plus} onClick={() => setCreateOpen(true)}>
            Create Database
          </Button>
        ) : undefined
      }
    >
      {databases.length === 0 ? (
        <EmptyState
          icon={DbIcon}
          title="No managed databases"
          action={
            canLifecycle ? (
              <Button
                type="button"
                variant="primary"
                leadingIcon={Plus}
                onClick={() => setCreateOpen(true)}
              >
                Create Database
              </Button>
            ) : undefined
          }
        >
          {canLifecycle
            ? 'PostgreSQL, MySQL, MariaDB, Redis, or MongoDB with automatic credentials and backups.'
            : 'Ask a developer or admin to provision a managed database.'}
        </EmptyState>
      ) : (
        <div className="space-y-4">
          {databases.length > 3 && (
            <SearchInput
              value={search}
              onChange={setSearch}
              placeholder="Filter databases by name, engine, or project…"
              className="max-w-sm"
            />
          )}

          {filteredDatabases.length === 0 ? (
            <EmptyState
              icon={Search}
              title="No matching databases"
              action={
                <Button type="button" variant="tertiary" onClick={() => setSearch('')}>
                  Clear filter
                </Button>
              }
            >
              Try a different database name, engine, or project.
            </EmptyState>
          ) : (
            filteredDatabases.map((db) => {
            const creds = revealed[db.id]
            const backups = expandedBackups[db.id]
            const cliCmd = creds ? quickConnectCommand(db, creds) : null
            const actionState = databaseActionState(db.status)
            const hasRunningBackup = backups?.some((b) => isBackupInProgress(b.status)) ?? false
            return (
              <div
                key={db.id}
                id={`db-card-${db.id}`}
                className={highlightedDbId === db.id ? 'rounded-xl ring-2 ring-primary/70 transition-shadow' : undefined}
              >
              <Panel flush>
                <div className="flex flex-wrap items-center justify-between gap-4 px-5 py-4">
                  <div className="flex min-w-0 items-center gap-3.5">
                    <div className="flex size-9 shrink-0 items-center justify-center rounded-lg bg-hover text-busy">
                      <DbIcon className="size-4.5" strokeWidth={1.7} />
                    </div>
                    <div className="min-w-0">
                      <div className="flex flex-wrap items-center gap-2">
                        <span className="truncate text-[14.5px] font-semibold text-foreground">{db.name}</span>
                        <Status tone={dbStatusTone(db.status)} size="compact" variant="dot">
                          {actionState === 'starting' ? 'Starting' : db.status}
                        </Status>
                        {onOpenProject ? (
                          <button
                            type="button"
                            onClick={() => onOpenProject(db.project_id)}
                            className="inline-flex items-center rounded-md border border-border/80 bg-surface px-1.5 py-0.5 text-[11.5px] font-medium text-muted-foreground transition-colors hover:border-primary/50 hover:text-foreground focus-visible:outline-none focus-visible:ring-1 focus-visible:ring-[color:var(--focus-ring)]"
                            title={`Open project ${db.project_name} in Topology`}
                          >
                            {db.project_name}
                          </button>
                        ) : (
                          <Badge variant="solid" color="gray" size="compact">
                            {db.project_name}
                          </Badge>
                        )}
                      </div>
                      <div className="mt-0.5 truncate font-mono text-[12px] text-muted-foreground tabular-nums">
                        {db.engine} {db.version} · {db.host}:{db.port}
                        {db.db_name ? ` / ${db.db_name}` : ''}
                        {db.host_port ? ` · host:${db.host_port}` : ''}
                      </div>
                    </div>
                  </div>

                  <div className="flex flex-wrap items-center gap-1.5">
                    <Button
                      type="button"
                      variant="ghost"
                      size="compact"
                      leadingIcon={Activity}
                      active={Boolean(expandedMetrics[db.id])}
                      onClick={() =>
                        setExpandedMetrics((prev) => ({ ...prev, [db.id]: !prev[db.id] }))
                      }
                    >
                      Metrics
                    </Button>
                    {canLifecycle && (
                      <Button
                        type="button"
                        variant="ghost"
                        size="compact"
                        leadingIcon={KeyRound}
                        active={Boolean(creds)}
                        onClick={() => void reveal(db)}
                      >
                        {creds ? 'Hide Creds' : 'Credentials'}
                      </Button>
                    )}
                    <Button
                      type="button"
                      variant="ghost"
                      size="compact"
                      leadingIcon={Archive}
                      trailingIcon={backups ? ChevronUp : ChevronDown}
                      active={Boolean(backups)}
                      onClick={() => void toggleBackups(db)}
                    >
                      Backups
                    </Button>
                    {canLifecycle && (
                      <>
                        <span className="mx-1 h-4 w-px bg-border/80" aria-hidden="true" />
                        {actionState === 'stop' ? (
                          <Button
                            type="button"
                            variant="tertiary"
                            size="compact"
                            leadingIcon={Square}
                            loading={busyId === db.id}
                            disabled={busyId !== null}
                            onClick={() =>
                              setConfirmState({
                                title: 'Stop Database',
                                description:
                                  'Stops the database container immediately. Connected applications will lose database access until it is started again.',
                                target: `${db.name} (${db.engine} ${db.version})`,
                                confirmLabel: 'Stop Database',
                                tone: 'warning',
                                action: () => toggleDb(db, 'stop'),
                              })
                            }
                          >
                            Stop
                          </Button>
                        ) : actionState === 'starting' ? (
                          <Button
                            type="button"
                            variant="secondary"
                            size="compact"
                            disabled
                            aria-busy="true"
                          >
                            <Loader2 className="size-3.5 animate-spin" aria-hidden="true" />
                            Starting…
                          </Button>
                        ) : (
                          <Button
                            type="button"
                            variant="secondary"
                            size="compact"
                            leadingIcon={Play}
                            loading={busyId === db.id}
                            disabled={busyId !== null}
                            onClick={() => void toggleDb(db, 'start')}
                          >
                            Start
                          </Button>
                        )}
                      </>
                    )}
                  </div>
                </div>

                {db.error && (
                  <div className="border-t border-border/80 px-5 py-3">
                    <Banner status="error" contrast="high" size="compact">
                      <BannerDescription>{db.error}</BannerDescription>
                    </Banner>
                  </div>
                )}

                {creds && (
                  <div className="space-y-2 border-t border-border/80 bg-surface/55 px-5 py-3.5 font-mono text-[12.5px]">
                    <div className="flex items-center gap-3">
                      <span className="w-20 shrink-0 text-muted-foreground">URL</span>
                      <span className="min-w-0 flex-1 truncate text-ok">{creds.url}</span>
                      <Button
                        type="button"
                        variant="ghost"
                        size="icon-compact"
                        aria-label="Copy connection URL"
                        onClick={() => {
                          void navigator.clipboard.writeText(creds.url)
                          toast.success('Copied connection URL')
                        }}
                      >
                        <Copy />
                      </Button>
                    </div>
                    <div className="flex items-center gap-3">
                      <span className="w-20 shrink-0 text-muted-foreground">Password</span>
                      <span className="min-w-0 flex-1 truncate text-foreground">
                        {creds.password}
                      </span>
                      <Button
                        type="button"
                        variant="ghost"
                        size="icon-compact"
                        aria-label="Copy password"
                        onClick={() => {
                          void navigator.clipboard.writeText(creds.password)
                          toast.success('Copied password')
                        }}
                      >
                        <Copy />
                      </Button>
                    </div>
                    {cliCmd && (
                      <div className="flex items-center gap-3">
                        <span className="inline-flex w-20 shrink-0 items-center gap-1 text-muted-foreground">
                          <Terminal className="size-3" />
                          CLI
                        </span>
                        <span className="min-w-0 flex-1 truncate text-foreground/90">
                          {cliCmd}
                        </span>
                        <Button
                          type="button"
                          variant="ghost"
                          size="icon-compact"
                          aria-label="Copy CLI command"
                          title="Copy CLI connect command"
                          onClick={() => {
                            void navigator.clipboard.writeText(cliCmd)
                            toast.success('Copied CLI connect command')
                          }}
                        >
                          <Copy />
                        </Button>
                      </div>
                    )}
                    <div className="flex flex-wrap items-center gap-4 border-t border-border/60 pt-2 text-[11.5px] text-muted-foreground tabular-nums">
                      <span>user: {db.username}</span>
                      <span>host: {db.host}</span>
                      <span>port: {db.port}</span>
                      {db.db_name && <span>db: {db.db_name}</span>}
                    </div>
                  </div>
                )}

                {expandedMetrics[db.id] && (
                  <div className="border-t border-border/80 bg-surface/35 p-4">
                    <UsagePanel
                      serverId={serverId}
                      target={{ kind: 'database', id: db.id }}
                      title={`${db.name} · Usage`}
                    />
                  </div>
                )}

                {backups && (
                  <div className="border-t border-border/80 bg-surface/55">
                    <div className="flex flex-wrap items-center justify-between gap-2 border-b border-border/80 px-5 py-2.5">
                      <div className="flex flex-wrap items-center gap-2">
                        <span className="text-[13px] font-medium text-foreground tabular-nums">
                          Backups ({backups.length})
                        </span>
                        {db.engine === 'redis' && (
                          <span className="text-[12px] text-muted-foreground">
                            Redis backups are download-only.
                          </span>
                        )}
                      </div>
                      <div className="flex items-center gap-1.5">
                        <Button
                          type="button"
                          variant="ghost"
                          size="icon-compact"
                          loading={loadingBackupDb === db.id}
                          aria-label="Refresh backups"
                          title="Refresh backups"
                          onClick={() => void reloadBackups(db.id)}
                        >
                          <RefreshCw />
                        </Button>
                        {canLifecycle && (
                          <Button
                            type="button"
                            variant="secondary"
                            size="compact"
                            leadingIcon={Plus}
                            loading={loadingBackupDb === db.id}
                            disabled={db.status !== 'running' || hasRunningBackup}
                            title={
                              db.status !== 'running'
                                ? 'Start the database first'
                                : hasRunningBackup
                                  ? 'A backup is already running'
                                  : undefined
                            }
                            onClick={() => void triggerBackup(db)}
                          >
                            {hasRunningBackup ? 'Backing up…' : 'Create Backup'}
                          </Button>
                        )}
                      </div>
                    </div>
                    {backups.length === 0 ? (
                      <div className="px-5 py-5 text-center text-[13px] text-muted-foreground">
                        No backups yet.
                      </div>
                    ) : (
                      <div className="divide-y divide-border/80">
                        {backups.map((b) => {
                          const actions = backupRowActions(b)
                          return (
                          <div
                            key={b.id}
                            className="space-y-1.5 px-5 py-2.5 text-[13px]"
                          >
                            <div className="flex flex-wrap items-center justify-between gap-2">
                              <div className="flex flex-wrap items-center gap-2.5 font-mono">
                                <span className="text-foreground">{b.id.slice(-8)}</span>
                                <Status tone={backupStatusTone(b.status)} size="compact">
                                  {b.status}
                                </Status>
                                {b.size_bytes != null && (
                                  <span className="text-[12px] text-muted-foreground tabular-nums">
                                    {formatBytes(b.size_bytes)}
                                  </span>
                                )}
                                <span className="text-[12px] text-muted-foreground tabular-nums">
                                  {relativeTime(b.created_at)}
                                </span>
                              </div>
                              <div className="flex items-center gap-1.5">
                                {canAdminDb && actions.canDownload && (
                                  <Button
                                    type="button"
                                    variant="tertiary"
                                    size="compact"
                                    leadingIcon={Download}
                                    loading={downloadingBackupId === b.id}
                                    disabled={downloadingBackupId !== null}
                                    onClick={() => void handleDownloadBackup(db, b)}
                                  >
                                    Download
                                  </Button>
                                )}
                                {canAdminDb && actions.canRestore && (
                                  <Button
                                    type="button"
                                    variant="tertiary"
                                    size="compact"
                                    leadingIcon={RotateCcw}
                                    onClick={() =>
                                      setConfirmState({
                                        title: 'Restore Database Backup',
                                        description: restoreConfirmDescription(
                                          db.name,
                                          db.engine,
                                          relativeTime(b.created_at),
                                        ),
                                        target: `${db.name} ← backup ${b.id.slice(-8)}`,
                                        confirmLabel: 'Restore Backup',
                                        tone: 'warning',
                                        action: async () => {
                                          try {
                                            await desktopApi.restoreBackup(serverId, b.id)
                                            toast.success('Backup restored')
                                          } catch (err) {
                                            toast.error(String(err))
                                          }
                                        },
                                      })
                                    }
                                  >
                                    Restore
                                  </Button>
                                )}
                                {canAdminDb && actions.canDelete && (
                                  <Button
                                    type="button"
                                    variant="ghost"
                                    size="icon-compact"
                                    aria-label={`Delete backup ${b.id.slice(-8)} for ${db.name}`}
                                    onClick={() =>
                                      setConfirmState({
                                        title: 'Delete Backup',
                                        description:
                                          'Permanently deletes this backup snapshot from the server. This cannot be undone.',
                                        target: `Backup ${b.id.slice(-8)} (${db.name})`,
                                        confirmLabel: 'Delete Backup',
                                        tone: 'danger',
                                        action: async () => {
                                          try {
                                            await desktopApi.deleteBackup(serverId, b.id)
                                            toast.success('Backup deleted')
                                            await reloadBackups(db.id)
                                          } catch (err) {
                                            toast.error(String(err))
                                          }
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
                            {b.error && (
                              <div className="text-[12px] text-fail">{b.error}</div>
                            )}
                          </div>
                          )
                        })}
                      </div>
                    )}
                  </div>
                )}
                {canAdminDb && (
                  <div className="flex items-center justify-between gap-3 border-t border-border/60 bg-surface/25 px-5 py-2">
                    <span className="text-[11.5px] text-muted-foreground">
                      Danger zone · removes container, volume, and backups
                    </span>
                    <Button
                      type="button"
                      variant="ghost"
                      size="compact"
                      leadingIcon={Trash2}
                      disabled={busyId !== null || actionState === 'starting'}
                      onClick={() =>
                        setConfirmState({
                          ...deleteDatabaseConfirmConfig(db),
                          action: () => handleDeleteDb(db),
                        })
                      }
                      aria-label={`Delete ${db.name}`}
                      title={
                        actionState === 'starting'
                          ? 'Wait for database to finish starting'
                          : 'Delete database'
                      }
                      className="text-muted-foreground hover:text-fail"
                    >
                      Delete database
                    </Button>
                  </div>
                )}
              </Panel>
              </div>
            )
          })
          )}
        </div>
      )}

      {/* Fluid Create Database Dialog */}
      <Dialog open={createOpen} onOpenChange={setCreateOpen}>
        <DialogContent size="lg">
          <DialogHeader>
            <DialogTitle className="flex items-center gap-2.5">
              <DbIcon className="size-4.5 text-busy" />
              Create Managed Database
            </DialogTitle>
            <DialogDescription>
              Runs isolated in a managed container on your server with generated credentials.
            </DialogDescription>
          </DialogHeader>

          <form onSubmit={handleCreate} className="space-y-4">
            <div className="grid grid-cols-1 gap-3.5 sm:grid-cols-2">
              <Field>
                <FieldLabel>Engine</FieldLabel>
                <Select
                  value={engine}
                  onValueChange={(v) => {
                    const nextEngine = v as DatabaseEngine
                    setEngine(nextEngine)
                    const info = engines.find((e) => e.engine === nextEngine)
                    if (info?.versions[0]) setVersion(info.versions[0])
                  }}
                >
                  <SelectTrigger className="w-full" placeholder="Select engine" />
                  <SelectContent>
                    {engines.map((eng, idx) => (
                      <SelectItem key={eng.engine} index={idx} value={eng.engine}>
                        {`${eng.label} (:${eng.port})`}
                      </SelectItem>
                    ))}
                  </SelectContent>
                </Select>
              </Field>

              <Field>
                <FieldLabel>Version</FieldLabel>
                <Select value={version} onValueChange={setVersion}>
                  <SelectTrigger className="w-full font-mono" placeholder="Select version" />
                  <SelectContent>
                    {(activeEngine?.versions ?? []).map((v, idx) => (
                      <SelectItem key={v} index={idx} value={v} className="font-mono">
                        {v}
                      </SelectItem>
                    ))}
                  </SelectContent>
                </Select>
              </Field>
            </div>

            <Field>
              <FieldLabel htmlFor="db-create-name">Database Name</FieldLabel>
              <Input
                id="db-create-name"
                type="text"
                required
                autoFocus
                value={dbName}
                onChange={(e) => setDbName(e.target.value)}
                placeholder={`${engine}-main`}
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

            {projectId === '__new__' && (
              <Field>
                <FieldLabel htmlFor="db-new-proj">New Project Name</FieldLabel>
                <Input
                  id="db-new-proj"
                  type="text"
                  required
                  value={newProjectName}
                  onChange={(e) => setNewProjectName(e.target.value)}
                  placeholder="Production"
                />
              </Field>
            )}

            <DialogFooter>
              <Button type="button" variant="ghost" onClick={() => setCreateOpen(false)}>
                Cancel
              </Button>
              <Button
                type="submit"
                variant="primary"
                leadingIcon={Plus}
                loading={creating}
                disabled={!dbName.trim()}
              >
                Create Database
              </Button>
            </DialogFooter>
          </form>
        </DialogContent>
      </Dialog>

      <ConfirmDialog
        open={Boolean(confirmState)}
        onOpenChange={(open) => {
          if (!open) setConfirmState(null)
        }}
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
    </Page>
  )
}
