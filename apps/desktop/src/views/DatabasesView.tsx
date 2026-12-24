import { offsiteLabel } from '@hoplet/ui/app/backup-storage'
import { useQuery } from '@tanstack/react-query'
import { save as saveDialog } from '@tauri-apps/plugin-dialog'
import {
  Activity,
  Archive,
  ChevronDown,
  ChevronUp,
  Database as DbIcon,
  Download,
  Ellipsis,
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
import { Fragment, useCallback, useEffect, useEffectEvent, useMemo, useRef, useState, type FormEvent } from 'react'
import { Page, Panel } from '@hoplet/ui/app/page'
import { EmptyState, Status, statusTone } from '@hoplet/ui/app/state'
import { Banner, BannerDescription } from '@hoplet/ui/banner'
import { Button } from '@hoplet/ui/button'
import { ConfirmDialog } from '@hoplet/ui/confirm-dialog'
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from '@hoplet/ui/dialog'
import {
  DropdownContent,
  DropdownMenu,
  DropdownSeparator,
  DropdownTrigger,
  MenuItem,
} from '@hoplet/ui/dropdown'
import { Field, FieldLabel } from '@hoplet/ui/field'
import { Input } from '@hoplet/ui/input'
import { JobChip } from '@hoplet/ui/job-chip'
import { KeyReveal } from '@hoplet/ui/key-reveal'
import { EngineMark } from '@hoplet/ui/marks'
import { Select, SelectContent, SelectItem, SelectTrigger } from '@hoplet/ui/select'
import { Table, TableBody, TableCell, TableHead, TableHeader, TableRow } from '@hoplet/ui/table'
import { toast } from '@hoplet/ui/toast'
import { SearchInput } from '../components/SearchInput'
import { UsagePanel } from '../panels/UsagePanel'
import { formatBytes, relativeTime, WORKLOAD_STATUS_ORDER } from '@/lib/format'
import {
  backupDownloadExtension,
  backupJobStatus,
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
  const [credsOpen, setCredsOpen] = useState<Record<string, boolean>>({})
  const [revealed, setRevealed] = useState<Record<string, DatabaseCredentials>>({})
  /** Bumped on hide so a late credential response is dropped. */
  const revealRequest = useRef<Record<string, number>>({})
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
        .filter(([, list]) => list.some((b) => isBackupInProgress(b.status) || b.offsite?.status === 'uploading'))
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
    } finally {
      setBusyId(null)
    }
  }

  async function fetchCredentials(db: Database) {
    try {
      return await desktopApi.revealDatabase(serverId, db.id)
    } catch (e) {
      toast.error(String(e))
      throw e
    }
  }

  async function revealCredentials(db: Database) {
    const request = (revealRequest.current[db.id] ?? 0) + 1
    revealRequest.current[db.id] = request
    const creds = await fetchCredentials(db)
    if (revealRequest.current[db.id] !== request) return false
    setRevealed((prev) => ({ ...prev, [db.id]: creds }))
    return true
  }

  function hideCredentials(dbId: string) {
    revealRequest.current[dbId] = (revealRequest.current[dbId] ?? 0) + 1
    setRevealed((prev) => {
      const next = { ...prev }
      delete next[dbId]
      return next
    })
  }

  async function toggleCredentials(db: Database) {
    if (credsOpen[db.id]) {
      setCredsOpen((prev) => ({ ...prev, [db.id]: false }))
      hideCredentials(db.id)
      return
    }
    try {
      if (await revealCredentials(db)) setCredsOpen((prev) => ({ ...prev, [db.id]: true }))
    } catch {
      // fetchCredentials has already reported it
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
            <Panel flush>
              <Table>
                <TableHeader>
                  <TableRow>
                    <TableHead>Database</TableHead>
                    <TableHead>Status</TableHead>
                    <TableHead className="hidden md:table-cell">Project</TableHead>
                    <TableHead className="hidden sm:table-cell">Address</TableHead>
                    <TableHead className="pr-4 text-right">Actions</TableHead>
                  </TableRow>
                </TableHeader>
                <TableBody>
                  {filteredDatabases.map((db) => {
                    const creds = revealed[db.id]
                    const backups = expandedBackups[db.id]
                    const metricsOpen = Boolean(expandedMetrics[db.id])
                    const showCreds = Boolean(credsOpen[db.id])
                    const actionState = databaseActionState(db.status)
                    const hasRunningBackup = backups?.some((b) => isBackupInProgress(b.status)) ?? false
                    const hasDetailRow = Boolean(db.error || showCreds || metricsOpen || backups)
                    return (
                      <Fragment key={db.id}>
                        <TableRow
                          id={`db-card-${db.id}`}
                          className={highlightedDbId === db.id ? 'bg-primary/8' : undefined}
                        >
                          <TableCell className="min-w-0">
                            <div className="flex min-w-0 items-center gap-3">
                              <EngineMark
                                engine={db.engine}
                                className="size-4 shrink-0 text-muted-foreground"
                              />
                              <div className="min-w-0">
                                <span className="block truncate text-body font-medium text-foreground">
                                  {db.name}
                                </span>
                                <span className="block truncate text-caption text-muted-foreground tabular-nums">
                                  {db.engine} {db.version}
                                  {db.db_name ? ` · ${db.db_name}` : ''}
                                </span>
                              </div>
                            </div>
                          </TableCell>
                          <TableCell>
                            <Status tone={dbStatusTone(db.status)} size="compact" variant="dot">
                              {actionState === 'starting' ? 'Starting' : db.status}
                            </Status>
                          </TableCell>
                          <TableCell className="hidden text-muted-foreground md:table-cell">
                            {onOpenProject ? (
                              <button
                                type="button"
                                onClick={() => onOpenProject(db.project_id)}
                                className="text-caption text-muted-foreground underline-offset-4 transition-colors hover:text-foreground hover:underline focus-visible:underline focus-visible:outline-none"
                                title={`Open project ${db.project_name} in Topology`}
                              >
                                {db.project_name}
                              </button>
                            ) : (
                              <span className="text-caption text-muted-foreground">
                                {db.project_name}
                              </span>
                            )}
                          </TableCell>
                          <TableCell className="hidden sm:table-cell">
                            <span className="font-mono text-caption text-foreground tabular-nums">
                              {db.host}:{db.port}
                              {db.host_port ? ` (:${db.host_port})` : ''}
                            </span>
                          </TableCell>
                          <TableCell className="pr-4 text-right">
                            <div className="inline-flex items-center justify-end gap-1">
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
                              <DropdownMenu>
                                <DropdownTrigger
                                  render={
                                    <Button
                                      type="button"
                                      variant="ghost"
                                      size="icon-compact"
                                      aria-label={`Actions for ${db.name}`}
                                    />
                                  }
                                >
                                  <Ellipsis className="size-4" strokeWidth={1.75} />
                                </DropdownTrigger>
                                <DropdownContent align="end" className="w-48">
                                  <MenuItem
                                    index={0}
                                    icon={Activity}
                                    label={metricsOpen ? 'Hide metrics' : 'Metrics'}
                                    onSelect={() =>
                                      setExpandedMetrics((prev) => ({
                                        ...prev,
                                        [db.id]: !prev[db.id],
                                      }))
                                    }
                                  />
                                  {canLifecycle && (
                                    <MenuItem
                                      index={1}
                                      icon={KeyRound}
                                      label={showCreds ? 'Hide credentials' : 'Credentials'}
                                      onSelect={() => void toggleCredentials(db)}
                                    />
                                  )}
                                  {canLifecycle && (
                                    actionState === 'stop' ? (
                                      <MenuItem
                                        index={2}
                                        icon={Square}
                                        label="Stop database"
                                        disabled={busyId !== null}
                                        onSelect={() =>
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
                                      />
                                    ) : actionState === 'starting' ? (
                                      <MenuItem
                                        index={2}
                                        icon={Loader2}
                                        label="Starting…"
                                        disabled
                                      />
                                    ) : (
                                      <MenuItem
                                        index={2}
                                        icon={Play}
                                        label="Start database"
                                        disabled={busyId !== null}
                                        onSelect={() =>
                                          void toggleDb(db, 'start').catch((e) => toast.error(String(e)))
                                        }
                                      />
                                    )
                                  )}
                                  {canAdminDb && (
                                    <>
                                      <DropdownSeparator />
                                      <MenuItem
                                        index={3}
                                        icon={Trash2}
                                        label="Delete database"
                                        destructive
                                        disabled={busyId !== null || actionState === 'starting'}
                                        onSelect={() =>
                                          setConfirmState({
                                            ...deleteDatabaseConfirmConfig(db),
                                            action: () => handleDeleteDb(db),
                                          })
                                        }
                                      />
                                    </>
                                  )}
                                </DropdownContent>
                              </DropdownMenu>
                            </div>
                          </TableCell>
                        </TableRow>

                        {hasDetailRow && (
                          <tr className="bg-surface/40">
                            <td colSpan={5} className="p-0">
                              {db.error && (
                                <div className="border-t border-border/70 px-5 py-3">
                                  <Banner status="error" contrast="high" size="compact">
                                    <BannerDescription>{db.error}</BannerDescription>
                                  </Banner>
                                </div>
                              )}

                              {showCreds && (
                                <div className="space-y-2 border-t border-border/70 px-5 py-3.5 font-mono text-caption">
                                  <div className="flex items-center gap-3">
                                    <span className="w-20 shrink-0 font-sans text-muted-foreground">URL</span>
                                    <KeyReveal
                                      className="flex-1"
                                      size="compact"
                                      aria-label="connection URL"
                                      value={creds?.url}
                                      revealed={creds !== undefined}
                                      onReveal={async () => {
                                        await revealCredentials(db)
                                      }}
                                      onRevealedChange={(next) => {
                                        if (!next) hideCredentials(db.id)
                                      }}
                                      copyValue={async () => (creds ?? (await fetchCredentials(db))).url}
                                      onCopy={() => toast.success('Copied connection URL')}
                                    />
                                  </div>
                                  <div className="flex items-center gap-3">
                                    <span className="w-20 shrink-0 font-sans text-muted-foreground">Password</span>
                                    <KeyReveal
                                      className="flex-1"
                                      size="compact"
                                      aria-label="password"
                                      value={creds?.password}
                                      revealed={creds !== undefined}
                                      onReveal={async () => {
                                        await revealCredentials(db)
                                      }}
                                      onRevealedChange={(next) => {
                                        if (!next) hideCredentials(db.id)
                                      }}
                                      copyValue={async () => (creds ?? (await fetchCredentials(db))).password}
                                      onCopy={() => toast.success('Copied password')}
                                    />
                                  </div>
                                  <div className="flex items-center gap-3">
                                    <span className="inline-flex w-20 shrink-0 items-center gap-1 font-sans text-muted-foreground">
                                      <Terminal className="size-3" />
                                      CLI
                                    </span>
                                    <KeyReveal
                                      className="flex-1"
                                      size="compact"
                                      aria-label="CLI command"
                                      value={creds && quickConnectCommand(db, creds)}
                                      revealed={creds !== undefined}
                                      onReveal={async () => {
                                        await revealCredentials(db)
                                      }}
                                      onRevealedChange={(next) => {
                                        if (!next) hideCredentials(db.id)
                                      }}
                                      copyValue={async () => quickConnectCommand(db, creds ?? (await fetchCredentials(db)))}
                                      onCopy={() => toast.success('Copied CLI connect command')}
                                    />
                                  </div>
                                  <div className="flex flex-wrap items-center gap-4 border-t border-border/60 pt-2 text-micro text-muted-foreground tabular-nums">
                                    <span>user: {db.username}</span>
                                    <span>host: {db.host}</span>
                                    <span>port: {db.port}</span>
                                    {db.db_name && <span>db: {db.db_name}</span>}
                                  </div>
                                </div>
                              )}

                              {metricsOpen && (
                                <div className="border-t border-border/70 p-4">
                                  <UsagePanel
                                    serverId={serverId}
                                    target={{ kind: 'database', id: db.id }}
                                    title={`${db.name} · Usage`}
                                  />
                                </div>
                              )}

                              {backups && (
                                <div className="border-t border-border/70">
                                  <div className="flex flex-wrap items-center justify-between gap-2 border-b border-border/70 px-5 py-2.5">
                                    <div className="flex flex-wrap items-center gap-2">
                                      <span className="text-body font-medium text-foreground tabular-nums">
                                        Backups ({backups.length})
                                      </span>
                                      {db.engine === 'redis' && (
                                        <span className="text-caption text-muted-foreground">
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
                                    <EmptyState icon={Archive} title="No backups yet" className="py-5" />
                                  ) : (
                                    <div className="divide-y divide-border/70">
                                      {backups.map((b) => {
                                        const actions = backupRowActions(b)
                                        return (
                                          <div
                                            key={b.id}
                                            className="space-y-1.5 px-5 py-2.5 text-body"
                                          >
                                            <div className="flex flex-wrap items-center justify-between gap-2">
                                              <div className="flex flex-wrap items-center gap-2.5">
                                                <span className="font-mono text-foreground">{b.id.slice(-8)}</span>
                                                <JobChip
                                                  size="compact"
                                                  status={backupJobStatus(b.status)}
                                                  startedAt={b.created_at}
                                                  finishedAt={b.finished_at}
                                                />
                                                {b.size_bytes != null && (
                                                  <span className="text-caption text-muted-foreground tabular-nums">
                                                    {formatBytes(b.size_bytes)}
                                                  </span>
                                                )}
                                                <span className="text-caption text-muted-foreground tabular-nums">
                                                  {relativeTime(b.original_created_at ?? b.created_at)}
                                                </span>
                                                {b.offsite ? (
                                                  <span
                                                    className={`text-caption ${b.offsite.status === 'failed' ? 'text-fail-text' : 'text-muted-foreground'}`}
                                                    title={b.offsite.error ?? undefined}
                                                  >
                                                    {b.original_created_at ? 'Imported · ' : ''}
                                                    {offsiteLabel(b.offsite.status)}
                                                  </span>
                                                ) : null}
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
                                                          await desktopApi.restoreBackup(serverId, b.id)
                                                          toast.success('Backup restored')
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
                                                          b.offsite?.status === 'stored' && !b.original_created_at
                                                            ? 'Permanently deletes this backup from the server and its off-site copy. This cannot be undone.'
                                                            : 'Permanently deletes this backup from the server. This cannot be undone.',
                                                        target: `Backup ${b.id.slice(-8)} (${db.name})`,
                                                        confirmLabel: 'Delete Backup',
                                                        tone: 'danger',
                                                        action: async () => {
                                                          await desktopApi.deleteBackup(serverId, b.id)
                                                          toast.success('Backup deleted')
                                                          await reloadBackups(db.id)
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
                                              <div className="text-caption text-fail">{b.error}</div>
                                            )}
                                          </div>
                                        )
                                      })}
                                    </div>
                                  )}
                                </div>
                              )}
                            </td>
                          </tr>
                        )}
                      </Fragment>
                    )
                  })}
                </TableBody>
              </Table>
            </Panel>
          )}
        </div>
      )}

      {/* Fluid Create Database Dialog */}
      <Dialog open={createOpen} onOpenChange={setCreateOpen}>
        <DialogContent size="lg">
          <DialogHeader>
            <DialogTitle className="flex items-center gap-2.5">
              <EngineMark engine={engine} className="size-4 text-muted-foreground" />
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
