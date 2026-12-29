import { open as openDialog, save as saveDialog } from '@tauri-apps/plugin-dialog'
import {
  AlertTriangle,
  Archive,
  BellRing,
  CheckCircle2,
  Clock,
  Download,
  FileArchive,
  HardDriveDownload,
  Lock,
  Play,
  RotateCcw,
  Server,
  ShieldCheck,
  Upload,
} from 'lucide-react'
import { useEffect, useMemo, useState, type FormEvent } from 'react'
import { Panel } from '@hoplet/ui/app/page'
import { Badge } from '@hoplet/ui/badge'
import { Banner, BannerDescription, BannerTitle } from '@hoplet/ui/banner'
import { Button } from '@hoplet/ui/button'
import { Checkbox } from '@hoplet/ui/checkbox'
import { ConfirmDialog } from '@hoplet/ui/confirm-dialog'
import { Field, FieldDescription, FieldLabel } from '@hoplet/ui/field'
import { FileUpload } from '@hoplet/ui/file-upload'
import { Input } from '@hoplet/ui/input'
import { JobChip, type JobStatus } from '@hoplet/ui/job-chip'
import { PasswordInput } from '@hoplet/ui/password-input'
import { RadioGroup, RadioItem } from '@hoplet/ui/radio-group'
import { Select, SelectContent, SelectItem, SelectTrigger } from '@hoplet/ui/select'
import { Switch } from '@hoplet/ui/switch'
import { toast } from '@hoplet/ui/toast'
import { SegmentedControl } from '../components/SegmentedControl'
import { formatBytes, relativeTime } from '@/lib/format'
import { desktopApi } from '@/lib/ipc'
import { canInspectServerSnapshots, canManageServerSnapshots } from '@/lib/team'
import { parseReminderDays } from '@/lib/ux'
import type {
  BackupReminder,
  Role,
  ServerView,
  SnapshotDatabaseDumpState,
  SnapshotDatabaseRestoreOutcome,
  SnapshotExportProgress,
  SnapshotInspectResult,
  SnapshotRestoreMode,
  SnapshotRestoreReport,
} from '@/lib/types'
import { cn } from '@hoplet/ui/lib/utils'

interface ServerSnapshotPanelProps {
  server: ServerView
  servers: ServerView[]
  role?: Role
  onServersChanged: () => void
  onRefreshServer: () => void
}

const REMINDER_PRESETS = [
  { days: 1, label: 'Daily' },
  { days: 7, label: 'Weekly' },
  { days: 14, label: 'Every 2 weeks' },
  { days: 30, label: 'Monthly' },
]

export function isBackupReminderDue(rem?: BackupReminder | null, nowMs = Date.now()): boolean {
  if (!rem || !rem.enabled) return false
  if (rem.snoozed_until) {
    const snoozedMs = Date.parse(rem.snoozed_until)
    if (!Number.isNaN(snoozedMs) && snoozedMs > nowMs) return false
  }
  if (!rem.last_snapshot_at) return true
  const lastMs = Date.parse(rem.last_snapshot_at)
  if (Number.isNaN(lastMs)) return true
  const days = Math.min(365, Math.max(1, rem.interval_days || 7))
  return nowMs >= lastMs + days * 24 * 60 * 60 * 1000
}

export function formatNextReminderLabel(
  rem?: BackupReminder | null,
  nowMs = Date.now(),
): { label: string; isSnoozed: boolean; isDue: boolean } {
  if (!rem?.enabled) return { label: 'Off', isSnoozed: false, isDue: false }
  const due = isBackupReminderDue(rem, nowMs)
  const days = Math.min(365, Math.max(1, rem.interval_days || 7))
  const lastMs = rem.last_snapshot_at ? Date.parse(rem.last_snapshot_at) : Number.NaN
  const scheduledMs = Number.isNaN(lastMs) ? nowMs : lastMs + days * 24 * 60 * 60 * 1000

  if (rem.snoozed_until) {
    const snoozedMs = Date.parse(rem.snoozed_until)
    if (!Number.isNaN(snoozedMs) && snoozedMs > nowMs) {
      const effectiveMs = Math.max(snoozedMs, scheduledMs)
      const formatted = new Date(effectiveMs).toLocaleString(undefined, {
        month: 'short',
        day: 'numeric',
        hour: 'numeric',
        minute: '2-digit',
      })
      return { label: `Snoozed until ${formatted}`, isSnoozed: true, isDue: false }
    }
  }

  if (due) {
    return {
      label: rem.last_snapshot_at ? 'Overdue now' : 'Due now',
      isSnoozed: false,
      isDue: true,
    }
  }
  if (Number.isNaN(lastMs)) return { label: 'Scheduled', isSnoozed: false, isDue: false }
  const formatted = new Date(scheduledMs).toLocaleDateString(undefined, {
    month: 'short',
    day: 'numeric',
    year: 'numeric',
  })
  return { label: formatted, isSnoozed: false, isDue: false }
}

function dumpStateJob(state: SnapshotDatabaseDumpState): { label: string; status: JobStatus } {
  switch (state) {
    case 'imported':
      return { label: 'Imported', status: 'success' }
    case 'scheduled':
      return { label: 'Queued', status: 'queued' }
    case 'importing':
      return { label: 'Importing…', status: 'running' }
    case 'failed':
      return { label: 'Failed', status: 'error' }
    case 'staged_unscheduled':
      return { label: 'Dump staged (not imported)', status: 'queued' }
    case 'unsupported_engine':
      return { label: 'Not supported (Redis)', status: 'cancelled' }
    case 'skipped_existing':
      return { label: 'Skipped (exists)', status: 'cancelled' }
    case 'no_dump':
    default:
      return { label: 'Schema only', status: 'cancelled' }
  }
}

function deployJobStatus(status: string): JobStatus {
  switch (status) {
    case 'running':
      return 'success'
    case 'failed':
      return 'error'
    case 'queued':
      return 'queued'
    case 'building':
    case 'deploying':
      return 'running'
    default:
      return 'cancelled'
  }
}

interface JobTiming {
  status: JobStatus
  startedAt: number
  finishedAt?: number
}

export function ServerSnapshotPanel({
  server,
  servers,
  role,
  onServersChanged,
  onRefreshServer,
}: ServerSnapshotPanelProps) {
  const canManageSnapshot = canManageServerSnapshots(role)
  const canInspectSnapshot = canInspectServerSnapshots(role)
  const reminder = server.backup_reminder
  const nextReminder = useMemo(() => formatNextReminderLabel(reminder), [reminder])
  const due = nextReminder.isDue
  const [sectionTab, setSectionTab] = useState<'export' | 'restore'>('export')

  // Reminder state
  const savedRemDays = Math.min(365, Math.max(1, reminder?.interval_days ?? 7))
  const [remEnabled, setRemEnabled] = useState(reminder?.enabled ?? false)
  const [remDays, setRemDays] = useState(String(savedRemDays))
  const [savingRem, setSavingRem] = useState(false)
  const parsedRemDays = parseReminderDays(remDays)
  const remDirty = parsedRemDays.valid
    ? parsedRemDays.days !== savedRemDays
    : remDays.trim() !== String(savedRemDays)

  // Export snapshot state
  const [includeDbs, setIncludeDbs] = useState(true)
  const [includeAlerts, setIncludeAlerts] = useState(true)
  const [includeGithub, setIncludeGithub] = useState(false)
  const [encrypt, setEncrypt] = useState(true)
  const [exportPass, setExportPass] = useState('')
  const [exportPassConfirm, setExportPassConfirm] = useState('')
  const [exporting, setExporting] = useState(false)
  const [exportJob, setExportJob] = useState<JobTiming | null>(null)
  const [exportProgress, setExportProgress] = useState<SnapshotExportProgress | null>(null)

  // Restore snapshot state
  const [restorePath, setRestorePath] = useState('')
  const [targetServerId, setTargetServerId] = useState(server.id)
  const [restorePass, setRestorePass] = useState('')
  const [inspecting, setInspecting] = useState(false)
  const [inspectError, setInspectError] = useState<string | null>(null)
  const [preview, setPreview] = useState<SnapshotInspectResult | null>(null)
  const [restoreMode, setRestoreMode] = useState<SnapshotRestoreMode>('merge')
  const [restoreBranding, setRestoreBranding] = useState(true)
  const [restoreAlerts, setRestoreAlerts] = useState(true)
  const [restoreGithub, setRestoreGithub] = useState(false)
  const [startDatabases, setStartDatabases] = useState(true)
  const [deployRunningApps, setDeployRunningApps] = useState(true)
  const [confirmOpen, setConfirmOpen] = useState(false)
  const [restoreJob, setRestoreJob] = useState<JobTiming | null>(null)
  const [report, setReport] = useState<SnapshotRestoreReport | null>(null)
  const [importingDbKey, setImportingDbKey] = useState<string | null>(null)
  const [importConfirm, setImportConfirm] = useState<SnapshotDatabaseRestoreOutcome | null>(null)

  useEffect(() => {
    setRemEnabled(reminder?.enabled ?? false)
    setRemDays(String(reminder?.interval_days ?? 7))
  }, [reminder?.enabled, reminder?.interval_days, server.id])

  useEffect(() => {
    setTargetServerId(server.id)
    setPreview(null)
    setInspectError(null)
    setReport(null)
    setRestoreJob(null)
    setExportJob(null)
  }, [server.id])

  useEffect(() => {
    if (!canManageSnapshot && !canInspectSnapshot && sectionTab !== 'export') {
      setSectionTab('export')
    }
  }, [canInspectSnapshot, canManageSnapshot, sectionTab])

  const targetServer = useMemo(
    () => servers.find((s) => s.id === targetServerId) ?? server,
    [servers, targetServerId, server],
  )

  const hasPendingAsyncWork = useMemo(() => {
    if (!report?.restore_id) return false
    const pendingDbs = (report.database_outcomes ?? []).some(
      (d) => d.dump_state === 'scheduled' || d.dump_state === 'importing',
    )
    const pendingDeploys = (report.app_deployments ?? []).some((a) =>
      ['queued', 'building', 'deploying'].includes(a.status),
    )
    return pendingDbs || pendingDeploys
  }, [report])

  useEffect(() => {
    if (!hasPendingAsyncWork || !report?.restore_id) return
    const restoreId = report.restore_id
    let cancelled = false
    const timer = window.setInterval(() => {
      void desktopApi
        .getSnapshotRestoreStatus(targetServerId, restoreId)
        .then((next) => {
          if (!cancelled) {
            setReport(next)
          }
        })
        .catch(() => {
          // Keep last known report if transient poll error occurs.
        })
    }, 2000)
    return () => {
      cancelled = true
      window.clearInterval(timer)
    }
  }, [hasPendingAsyncWork, report?.restore_id, targetServerId])

  const conflictSummary = useMemo(() => {
    if (!preview) {
      return { total: 0, projects: 0, apps: 0, databases: 0, secrets: 0, alerts: 0 }
    }
    const projects = preview.projects.filter((p) => p.exists_on_target).length
    const apps = preview.apps.filter((a) => a.exists_on_target).length
    const databases = preview.databases.filter((d) => d.exists_on_target).length
    const secrets = preview.project_secret_conflicts ?? 0
    const alerts = (preview.alert_channels ?? []).filter((c) => c.exists_on_target).length
    return {
      total: projects + apps + databases + secrets + alerts,
      projects,
      apps,
      databases,
      secrets,
      alerts,
    }
  }, [preview])

  const targetOnlyCount = useMemo(() => {
    if (!preview) return 0
    return (
      (preview.target_only_projects?.length ?? 0) +
      (preview.target_only_apps?.length ?? 0) +
      (preview.target_only_databases?.length ?? 0)
    )
  }, [preview])

  async function saveReminder(nextEnabled: boolean, nextDaysRaw: string) {
    const parsed = parseReminderDays(nextDaysRaw)
    if (!parsed.valid) {
      toast.error(parsed.error)
      return
    }
    setSavingRem(true)
    try {
      await desktopApi.setBackupReminder(server.id, nextEnabled, parsed.days)
      setRemEnabled(nextEnabled)
      setRemDays(String(parsed.days))
      toast.success(
        nextEnabled
          ? `Backup reminder set for every ${parsed.days} ${parsed.days === 1 ? 'day' : 'days'}`
          : 'Backup reminder turned off',
      )
      onServersChanged()
    } catch (e) {
      toast.error(String(e))
    } finally {
      setSavingRem(false)
    }
  }

  async function handleSnooze() {
    setSavingRem(true)
    try {
      await desktopApi.snoozeBackupReminder(server.id, 24)
      toast.success('Snoozed backup reminder for 24 hours')
      onServersChanged()
    } catch (e) {
      toast.error(String(e))
    } finally {
      setSavingRem(false)
    }
  }

  async function handleExport(e: FormEvent) {
    e.preventDefault()
    if (encrypt) {
      if (exportPass.length < 8) {
        toast.error('Use a passphrase of at least 8 characters, or disable encryption.')
        return
      }
      if (exportPass !== exportPassConfirm) {
        toast.error('Passphrases do not match.')
        return
      }
    }

    const slug =
      server.name
        .toLowerCase()
        .replace(/[^a-z0-9]+/g, '-')
        .replace(/^-|-$/g, '') || 'hoplet-server'
    const stamp = new Date().toISOString().slice(0, 10)
    const ext = encrypt ? 'hoplet-snapshot.tar.zst.enc' : 'hoplet-snapshot.tar.zst'
    const dest = await saveDialog({
      title: `Save Full Snapshot of ${server.name}`,
      defaultPath: `${slug}-${stamp}.${ext}`,
      filters: [
        {
          name: encrypt ? 'Encrypted Hoplet Snapshot' : 'Hoplet Snapshot Archive',
          extensions: encrypt ? ['enc'] : ['zst'],
        },
      ],
    })
    if (!dest) return

    const startedAt = Date.now()
    setExporting(true)
    setExportJob({ status: 'running', startedAt })
    setExportProgress({ phase: 'preparing' })
    try {
      const res = await desktopApi.exportServerSnapshot(
        server.id,
        {
          include_database_dumps: includeDbs,
          include_alerts: includeAlerts,
          include_github: includeGithub,
          passphrase: encrypt ? exportPass : null,
        },
        dest,
        (progress) => setExportProgress(progress),
      )
      setExportJob({ status: 'success', startedAt, finishedAt: Date.now() })
      toast.success(`Saved server snapshot (${formatBytes(res.bytes)})`, {
        description: res.path,
      })
      setExportPass('')
      setExportPassConfirm('')
      onServersChanged()
    } catch (err) {
      setExportJob({ status: 'error', startedAt, finishedAt: Date.now() })
      toast.error(String(err))
    } finally {
      setExporting(false)
      setExportProgress(null)
    }
  }

  async function runInspect(path: string, srvId: string, pass: string) {
    if (!path.trim()) return
    setInspecting(true)
    setInspectError(null)
    setReport(null)
    setRestoreJob(null)
    try {
      const res = await desktopApi.inspectServerSnapshot(srvId, path, pass || null)
      setPreview(res)
      // Keep GitHub App restore explicitly opt-in across all surfaces.
      setRestoreGithub(false)
    } catch (err) {
      setPreview(null)
      setInspectError(String(err))
    } finally {
      setInspecting(false)
    }
  }

  async function pickSnapshotFile() {
    const picked = await openDialog({
      multiple: false,
      title: 'Select Hoplet Server Snapshot Archive',
      filters: [
        { name: 'Hoplet Snapshots', extensions: ['enc', 'zst'] },
        { name: 'All Files', extensions: ['*'] },
      ],
    })
    if (typeof picked !== 'string') return
    setRestorePath(picked)
    setPreview(null)
    setInspectError(null)
    // Automatically dry-run inspect if unencrypted or if user already typed passphrase.
    if (!picked.endsWith('.enc') || restorePass.trim()) {
      await runInspect(picked, targetServerId, restorePass)
    }
  }

  function clearSnapshotFile() {
    setRestorePath('')
    setPreview(null)
    setInspectError(null)
    setReport(null)
    setRestoreJob(null)
  }

  async function executeRestore() {
    if (!restorePath || !preview) return
    const startedAt = Date.now()
    setRestoreJob({ status: 'running', startedAt })
    let res: SnapshotRestoreReport
    try {
      res = await desktopApi.restoreServerSnapshot(
        targetServerId,
        restorePath,
        {
          mode: restoreMode,
          restore_branding: restoreBranding,
          restore_alerts: restoreAlerts,
          restore_github: restoreGithub,
          start_databases: startDatabases,
          deploy_running_apps: deployRunningApps,
        },
        restorePass || null,
      )
    } catch (err) {
      setRestoreJob({ status: 'error', startedAt, finishedAt: Date.now() })
      throw new Error(String(err))
    }
    setReport(res)
    const hasFailures = (res.database_dumps_failed ?? 0) > 0
    if (hasFailures) {
      toast.warning(`Restored snapshot onto ${targetServer.name} with database import warnings`)
    } else {
      toast.success(`Restored snapshot onto ${targetServer.name}`)
    }
    onRefreshServer()
  }

  async function importStagedDump(db: SnapshotDatabaseRestoreOutcome) {
    if (!db.staged_backup_id || !db.database_id) return
    const key = `${db.project_slug}/${db.slug}`
    setImportingDbKey(key)
    try {
      // A previous attempt may already have started the database.
      const snapshot = await desktopApi.getServerSnapshot(targetServerId)
      const current = snapshot.databases.find((item) => item.id === db.database_id)
      if (!current) throw new Error('This database is no longer available')
      if (current.status !== 'running') {
        const started = current.status === 'creating'
          ? current
          : await desktopApi.databaseAction(targetServerId, db.database_id, 'start')
        if (started.status !== 'running') {
          let running = false
          for (let i = 0; i < 30; i += 1) {
            await new Promise((r) => setTimeout(r, 1500))
            const snap = await desktopApi.getServerSnapshot(targetServerId)
            const cur = snap.databases.find((d) => d.id === db.database_id)
            if (cur?.status === 'running') {
              running = true
              break
            }
            if (cur?.status === 'failed') {
              throw new Error(cur.error || `${db.name} failed to start`)
            }
          }
          if (!running) {
            throw new Error(
              `${db.name} is still starting; once it is running, restore backup ${db.staged_backup_id} from Databases → Backups.`,
            )
          }
        }
      }
      await desktopApi.restoreBackup(targetServerId, db.staged_backup_id)
      setReport((prev) => {
        if (!prev) return prev
        const outcomes = (prev.database_outcomes ?? []).map((item) =>
          item.database_id === db.database_id
            ? { ...item, dump_state: 'imported' as const, error: null }
            : item,
        )
        return {
          ...prev,
          database_outcomes: outcomes,
          database_dumps_succeeded: outcomes.filter((o) => o.dump_state === 'imported').length,
          database_dumps_failed: outcomes.filter((o) => o.dump_state === 'failed').length,
          database_dumps_unscheduled: outcomes.filter(
            (o) => o.dump_state === 'staged_unscheduled' || o.dump_state === 'unsupported_engine',
          ).length,
        }
      })
      toast.success(`Imported archived dump into ${db.name}`)
      onRefreshServer()
    } catch (err) {
      const msg = String(err)
      setReport((prev) => {
        if (!prev) return prev
        const outcomes = (prev.database_outcomes ?? []).map((item) =>
          item.database_id === db.database_id
            ? { ...item, dump_state: 'failed' as const, error: msg }
            : item,
        )
        return {
          ...prev,
          database_outcomes: outcomes,
          database_dumps_failed: outcomes.filter((o) => o.dump_state === 'failed').length,
        }
      })
      throw new Error(msg)
    } finally {
      setImportingDbKey(null)
    }
  }

  const replaceAlertClause = restoreAlerts
    ? `and all ${preview?.target_alert_channel_count ?? 0} existing alert channels`
    : '(existing alert channels will be kept)'

  const alertMergeStats = useMemo(() => {
    const channels = preview?.alert_channels ?? []
    const added = channels.filter((c) => !c.exists_on_target).length
    const skipped = channels.length - added
    return { total: channels.length, added, skipped }
  }, [preview])

  const exportButtonLabel = useMemo(() => {
    if (!exporting) return 'Download Snapshot…'
    if (exportProgress?.phase === 'downloading') return 'Downloading…'
    if (exportProgress?.phase === 'complete') return 'Finalizing…'
    return 'Preparing…'
  }, [exporting, exportProgress])

  const reportBannerMeta = useMemo(() => {
    if (!report) return null
    const dbFailed = (report.database_outcomes ?? []).some((d) => d.dump_state === 'failed')
    const deployFailed = (report.app_deployments ?? []).some((a) => a.status === 'failed')
    if (dbFailed || deployFailed) {
      return {
        status: 'error' as const,
        title: `Snapshot Restored with Issues on ${targetServer.name}`,
      }
    }
    if (hasPendingAsyncWork) {
      return {
        status: 'info' as const,
        title: `Snapshot Restored on ${targetServer.name} — Background Tasks Running`,
      }
    }
    return {
      status: 'success' as const,
      title: `Snapshot Restored onto ${targetServer.name}`,
    }
  }, [report, hasPendingAsyncWork, targetServer.name])

  const restoreStatus: JobStatus | null =
    !report || !reportBannerMeta
      ? (restoreJob?.status ?? null)
      : reportBannerMeta.status === 'error'
        ? 'error'
        : hasPendingAsyncWork
          ? 'running'
          : 'success'

  // The restore is over once its queued imports and deploys settle.
  useEffect(() => {
    if (!report || hasPendingAsyncWork) return
    setRestoreJob((job) => (job && !job.finishedAt ? { ...job, finishedAt: Date.now() } : job))
  }, [report, hasPendingAsyncWork])

  return (
    <div className="space-y-4">
      {canManageSnapshot || canInspectSnapshot ? (
        <SegmentedControl<'export' | 'restore'>
          aria-label="Snapshot action"
          value={sectionTab}
          onChange={setSectionTab}
          options={[
            { value: 'export', label: 'Export & Reminders', icon: Download },
            { value: 'restore', label: 'Restore & Migrate', icon: Upload },
          ]}
        />
      ) : null}

      {sectionTab === 'export' && (
        <>
          {due && (
            <Banner status="warning" contrast="high" size="compact">
              <BannerTitle>Snapshot backup is due for {server.name}</BannerTitle>
              <BannerDescription>
                {reminder?.last_snapshot_at
                  ? `Last downloaded ${relativeTime(reminder.last_snapshot_at)}.`
                  : 'No local snapshot downloaded from Hoplet Desktop yet.'}
              </BannerDescription>
            </Banner>
          )}

          <Banner status="warning" contrast="high" size="compact">
            <BannerTitle>App volume contents are excluded</BannerTitle>
            <BannerDescription>
              Back up uploads and SQLite files separately. Snapshots with app mounts cannot be restored.
            </BannerDescription>
          </Banner>

          {canManageSnapshot ? (
          <Panel
            title={
              <>
                <HardDriveDownload className="size-4 text-muted-foreground" />
                Download Server Snapshot
              </>
            }
            flush
          >
            <form onSubmit={handleExport} className="divide-y divide-border/80">
              <div className="grid grid-cols-1 gap-2.5 p-4 sm:grid-cols-3">
                <label className="flex cursor-pointer items-start gap-2.5 rounded-lg border border-border/80 bg-surface/50 px-3 py-2.5 text-body">
                  <Checkbox checked={includeDbs} onCheckedChange={(v) => setIncludeDbs(Boolean(v))} />
                  <div className="min-w-0">
                    <div className="font-medium text-foreground">Database dumps</div>
                    <div className="text-caption text-muted-foreground">Managed DB dumps</div>
                  </div>
                </label>
                <label className="flex cursor-pointer items-start gap-2.5 rounded-lg border border-border/80 bg-surface/50 px-3 py-2.5 text-body">
                  <Checkbox
                    checked={includeAlerts}
                    onCheckedChange={(v) => setIncludeAlerts(Boolean(v))}
                  />
                  <div className="min-w-0">
                    <div className="font-medium text-foreground">Alert channels</div>
                    <div className="text-caption text-muted-foreground">Webhooks &amp; secrets</div>
                  </div>
                </label>
                <label className="flex cursor-pointer items-start gap-2.5 rounded-lg border border-border/80 bg-surface/50 px-3 py-2.5 text-body">
                  <Checkbox
                    checked={includeGithub}
                    onCheckedChange={(v) => setIncludeGithub(Boolean(v))}
                  />
                  <div className="min-w-0">
                    <div className="font-medium text-foreground">GitHub App</div>
                    <div className="text-caption text-muted-foreground">Private key &amp; install</div>
                  </div>
                </label>
              </div>

              <div className="space-y-3 p-4">
                <label className="flex cursor-pointer items-start gap-2.5 select-none">
                  <Checkbox checked={encrypt} onCheckedChange={(v) => setEncrypt(Boolean(v))} />
                  <div className="min-w-0">
                    <div className="flex items-center gap-1.5 text-body font-medium text-foreground">
                      <Lock className="size-3.5 text-primary" />
                      Encrypt archive with passphrase (recommended)
                    </div>
                    <div className="mt-0.5 text-caption text-muted-foreground">
                      Protects app secrets and database dumps inside the exported archive.
                    </div>
                  </div>
                </label>

                {encrypt ? (
                  <div className="grid grid-cols-1 gap-3 pt-1 sm:grid-cols-2">
                    <Field>
                      <FieldLabel htmlFor="snap-exp-pw">Passphrase</FieldLabel>
                      <PasswordInput
                        id="snap-exp-pw"
                        required
                        minLength={8}
                        value={exportPass}
                        onChange={(e) => setExportPass(e.target.value)}
                        placeholder="At least 8 characters"
                      />
                    </Field>
                    <Field>
                      <FieldLabel htmlFor="snap-exp-pw2">Confirm Passphrase</FieldLabel>
                      <PasswordInput
                        id="snap-exp-pw2"
                        required
                        minLength={8}
                        value={exportPassConfirm}
                        onChange={(e) => setExportPassConfirm(e.target.value)}
                        placeholder="Repeat passphrase"
                      />
                    </Field>
                  </div>
                ) : (
                  <Banner status="warning" contrast="low" size="compact">
                    <BannerDescription>
                      Unencrypted snapshots contain plaintext app secrets and database dumps so they
                      can be restored onto any Hoplet server. Store the file securely.
                    </BannerDescription>
                  </Banner>
                )}
              </div>

              {exportJob && !exporting && (
                <div className="px-4 py-3">
                  <JobChip
                    status={exportJob.status}
                    label={exportJob.status === 'success' ? 'Snapshot saved' : 'Export failed'}
                    startedAt={exportJob.startedAt}
                    finishedAt={exportJob.finishedAt}
                  />
                </div>
              )}

              {exporting && exportProgress && (
                <div className="space-y-1.5 px-4 py-3 text-caption">
                  {exportJob && <JobChip status={exportJob.status} startedAt={exportJob.startedAt} />}
                  <div className="flex items-center justify-between gap-2 tabular-nums">
                    <span className="font-medium text-foreground">
                      {exportProgress.phase === 'preparing'
                        ? `Preparing snapshot archive on ${server.name}…`
                        : exportProgress.phase === 'downloading'
                          ? 'Downloading archive…'
                          : 'Finalizing archive on disk…'}
                    </span>
                    <span className="font-mono text-muted-foreground">
                      {exportProgress.phase === 'downloading'
                        ? exportProgress.total_bytes
                          ? `${formatBytes(exportProgress.bytes)} / ${formatBytes(exportProgress.total_bytes)} (${Math.min(100, Math.round((exportProgress.bytes / exportProgress.total_bytes) * 100))}%)`
                          : formatBytes(exportProgress.bytes)
                        : exportProgress.phase === 'complete'
                          ? formatBytes(exportProgress.bytes)
                          : 'Packaging on server'}
                    </span>
                  </div>
                  <div className="h-1.5 w-full overflow-hidden rounded-full bg-surface">
                    {exportProgress.phase === 'downloading' && exportProgress.total_bytes ? (
                      <div
                        className="h-full rounded-full bg-primary transition-[width] duration-150"
                        style={{
                          width: `${Math.min(100, (exportProgress.bytes / exportProgress.total_bytes) * 100)}%`,
                        }}
                      />
                    ) : (
                      <div className="h-full w-1/3 animate-pulse rounded-full bg-primary/70" />
                    )}
                  </div>
                </div>
              )}

              <div className="flex flex-wrap items-center justify-between gap-3 px-4 py-3">
                <span className="text-caption text-muted-foreground">
                  Stages beside the destination and saves atomically on completion.
                </span>
                <Button
                  type="submit"
                  variant="primary"
                  size="compact"
                  leadingIcon={Download}
                  loading={exporting}
                >
                  {exportButtonLabel}
                </Button>
              </div>
            </form>
          </Panel>
          ) : (
            <Banner status="info" contrast="low" size="compact">
              <BannerTitle>Server snapshot export is owner only</BannerTitle>
              <BannerDescription>
                Only server owners can export or restore server snapshots. Local reminder
                preferences below stay available on this device.
              </BannerDescription>
            </Banner>
          )}

          {/* 2. Local Backup Reminders */}
          <Panel
            title={
              <>
                <BellRing className="size-4 text-muted-foreground" />
                Backup Reminders
              </>
            }
            flush
          >
            <div className="divide-y divide-border/80">
              <div className="flex items-center justify-between gap-4 px-4 py-3">
                <div className="min-w-0">
                  <div className="text-body font-medium text-foreground">
                    Remind me to download snapshots
                  </div>
                  <div className="mt-0.5 text-caption text-muted-foreground">
                    Applies immediately on this device.
                  </div>
                </div>
                <Switch
                  size="compact"
                  checked={remEnabled}
                  disabled={savingRem}
                  onToggle={() =>
                    void saveReminder(!remEnabled, parsedRemDays.valid ? String(parsedRemDays.days) : String(savedRemDays))
                  }
                  aria-label="Enable periodic snapshot reminder"
                />
              </div>

              <form
                onSubmit={(e) => {
                  e.preventDefault()
                  void saveReminder(true, remDays)
                }}
                className="flex flex-wrap items-center gap-2.5 px-4 py-3"
              >
                <SegmentedControl<number>
                  aria-label="Reminder preset interval"
                  value={
                    parsedRemDays.valid && REMINDER_PRESETS.some((p) => p.days === parsedRemDays.days)
                      ? parsedRemDays.days
                      : -1
                  }
                  disabled={savingRem}
                  onChange={(days) => {
                    if (days > 0) setRemDays(String(days))
                  }}
                  options={REMINDER_PRESETS.map((p) => ({ value: p.days, label: p.label }))}
                />
                <div className="ml-auto flex flex-wrap items-center gap-1.5">
                  <label htmlFor="snap-rem-days" className="text-caption text-muted-foreground">
                    Every
                  </label>
                  <Input
                    id="snap-rem-days"
                    size="compact"
                    type="number"
                    min={1}
                    max={365}
                    step={1}
                    value={remDays}
                    aria-invalid={!parsedRemDays.valid}
                    onChange={(e) => setRemDays(e.target.value)}
                    className="w-[104px] font-mono tabular-nums"
                  />
                  <span className="text-caption text-muted-foreground">days</span>
                  {remDirty && (
                    <Badge variant="solid" color="amber" size="compact">
                      Unsaved
                    </Badge>
                  )}
                  <Button
                    type="submit"
                    variant="secondary"
                    size="compact"
                    loading={savingRem}
                    disabled={!parsedRemDays.valid || (!remDirty && remEnabled)}
                  >
                    {remEnabled ? 'Save' : 'Enable & Save'}
                  </Button>
                </div>
                {!parsedRemDays.valid && (
                  <p role="alert" className="w-full text-caption text-fail">
                    {parsedRemDays.error}
                  </p>
                )}
              </form>

              <div className="flex flex-wrap items-center justify-between gap-3 px-4 py-2.5 text-caption">
                <div className="flex flex-wrap items-center gap-x-4 gap-y-1 text-muted-foreground tabular-nums">
                  <span className="inline-flex items-center gap-1.5">
                    <Clock className="size-3.5" />
                    Last backup:{' '}
                    <strong className="font-medium text-foreground">
                      {reminder?.last_snapshot_at
                        ? `${relativeTime(reminder.last_snapshot_at)}${reminder.last_snapshot_bytes ? ` (${formatBytes(reminder.last_snapshot_bytes)})` : ''}`
                        : 'Never'}
                    </strong>
                  </span>
                  <span>
                    Next reminder:{' '}
                    <strong
                      className={cn(
                        'font-medium',
                        due ? 'text-warn-text' : 'text-foreground',
                      )}
                    >
                      {nextReminder.label}
                    </strong>
                  </span>
                </div>
                {due && (
                  <Button
                    type="button"
                    variant="ghost"
                    size="compact"
                    disabled={savingRem}
                    onClick={() => void handleSnooze()}
                  >
                    Snooze 24h
                  </Button>
                )}
              </div>
            </div>
          </Panel>
        </>
      )}

      {/* 3. Restore Snapshot to Any Server */}
      {sectionTab === 'restore' && (
        <Panel
          title={
            <>
              <Upload className="size-4 text-muted-foreground" />
              Restore Snapshot to Any Server
            </>
          }
          description="Secrets re-encrypt for the target server; target users and paired devices are preserved."
          flush
        >
          <div className="divide-y divide-border/80">
            <div className="space-y-4 p-4">
              <div className="grid grid-cols-1 gap-3.5 sm:grid-cols-2">
              <Field>
                <FieldLabel>Target Hoplet Server</FieldLabel>
                <Select
                  value={targetServerId}
                  onValueChange={(val) => {
                    setTargetServerId(val)
                    if (restorePath && (!restorePath.endsWith('.enc') || restorePass.trim())) {
                      void runInspect(restorePath, val, restorePass)
                    }
                  }}
                >
                  <SelectTrigger className="w-full" placeholder="Choose target server" />
                  <SelectContent>
                    {servers.map((s, idx) => (
                      <SelectItem key={s.id} index={idx} value={s.id}>
                        {`${s.name} (${s.url})${s.id === server.id ? ' · current' : ''}`}
                      </SelectItem>
                    ))}
                  </SelectContent>
                </Select>
                <FieldDescription>
                  Pick any paired server — great for server migrations or staging clones.
                </FieldDescription>
              </Field>

              <Field>
                <FieldLabel>Snapshot Archive File</FieldLabel>
                <FileUpload
                  label="Choose a .hoplet-snapshot.tar.zst or .enc file"
                  onBrowse={() => void pickSnapshotFile()}
                  fileName={restorePath || null}
                  onClear={clearSnapshotFile}
                  busy={inspecting}
                />
              </Field>
            </div>

            {restorePath && (
              <div className="flex flex-wrap items-end gap-3">
                <Field className="min-w-[240px] flex-1">
                  <FieldLabel htmlFor="snap-res-pw">
                    Archive Passphrase{' '}
                    <span className="font-normal text-muted-foreground">
                      ({restorePath.endsWith('.enc') ? 'required for .enc' : 'if encrypted'})
                    </span>
                  </FieldLabel>
                  <PasswordInput
                    id="snap-res-pw"
                    value={restorePass}
                    onChange={(e) => setRestorePass(e.target.value)}
                    placeholder="Enter snapshot passphrase…"
                  />
                </Field>
                <Button
                  type="button"
                  variant="secondary"
                  leadingIcon={FileArchive}
                  loading={inspecting}
                  onClick={() => void runInspect(restorePath, targetServerId, restorePass)}
                >
                  {preview ? 'Re-Inspect Archive' : 'Inspect Snapshot'}
                </Button>
              </div>
            )}

            {inspectError && (
              <Banner role="alert" status="error" contrast="high" size="compact">
                <BannerDescription>{inspectError}</BannerDescription>
              </Banner>
            )}
            </div>

            {preview && (
              <div className="divide-y divide-border/70">
                <div className="flex flex-wrap items-center justify-between gap-2 px-4 py-3.5">
                  <div className="min-w-0">
                    <div className="flex flex-wrap items-center gap-2 text-subtitle font-semibold text-foreground">
                      <Archive className="size-4 text-muted-foreground" />
                      <span className="break-all">{preview.source_org_name}{preview.source_url && ` (${preview.source_url})`}</span>
                      <Badge variant="solid" color="gray" size="compact" className="font-mono">
                        v{preview.hoplet_version}
                      </Badge>
                      {preview.encrypted && (
                        <Badge variant="solid" color="emerald" size="compact" icon={ShieldCheck}>
                          Encrypted
                        </Badge>
                      )}
                    </div>
                    <div className="mt-0.5 text-caption text-muted-foreground">
                      Taken {relativeTime(preview.created_at)} · Target:{' '}
                      <span className="font-medium text-foreground">{targetServer.name}</span>{' '}
                      <span className="font-mono text-caption">({targetServer.url})</span>
                    </div>
                  </div>
                  {conflictSummary.total > 0 && (
                    <Badge variant="solid" color="amber" size="compact" className="tabular-nums">
                      {conflictSummary.total} existing{' '}
                      {conflictSummary.total === 1 ? 'conflict' : 'conflicts'} on{' '}
                      {targetServer.name}
                    </Badge>
                  )}
                </div>

                <dl className="grid grid-cols-3 divide-x divide-y divide-border/70 bg-surface/40 text-center text-body sm:grid-cols-6 sm:divide-y-0">
                  {[
                    { label: 'Projects', count: preview.projects.length },
                    { label: 'Vault', count: preview.project_secret_count ?? 0 },
                    { label: 'Apps', count: preview.apps.length },
                    { label: 'Databases', count: preview.databases.length },
                    { label: 'Alerts', count: preview.alert_channel_count },
                    { label: 'Media', count: preview.media_count },
                  ].map((stat) => (
                    <div key={stat.label} className="px-2.5 py-2.5">
                      <dt className="truncate text-caption text-muted-foreground">{stat.label}</dt>
                      <dd className="mt-0.5 font-mono text-subtitle font-semibold text-foreground tabular-nums">
                        {stat.count}
                      </dd>
                    </div>
                  ))}
                </dl>

                {/* Archive resources & conflicts table (flat hairline rows instead of badge clouds) */}
                {(preview.projects.length > 0 ||
                  preview.apps.length > 0 ||
                  preview.databases.length > 0 ||
                  (preview.project_secret_conflict_paths?.length ?? 0) > 0 ||
                  targetOnlyCount > 0) && (
                  <div className="max-h-72 overflow-auto">
                    <table className="w-full border-collapse text-left text-caption">
                      <thead className="sticky top-0 bg-card text-muted-foreground">
                        <tr className="border-b border-border/70">
                          <th className="px-4 py-2 font-medium">Resource</th>
                          <th className="px-3 py-2 font-medium">Kind</th>
                          <th className="px-3 py-2 font-medium">Detail</th>
                          <th className="px-4 py-2 text-right font-medium">Target</th>
                        </tr>
                      </thead>
                      <tbody className="divide-y divide-border/60">
                        {preview.projects.map((p) => (
                          <tr key={`p-${p.slug}`} className="hover:bg-hover/60">
                            <td className="px-4 py-2 font-mono text-foreground">{p.name}</td>
                            <td className="px-3 py-2 text-muted-foreground">Project</td>
                            <td className="px-3 py-2 font-mono text-muted-foreground">{p.slug}</td>
                            <td className="px-4 py-2 text-right">
                              {p.exists_on_target ? (
                                <span className="inline-flex items-center gap-1.5 text-warn-text">
                                  <span className="size-1.5 rounded-full bg-warn" />
                                  Exists
                                </span>
                              ) : (
                                <span className="text-muted-foreground">New</span>
                              )}
                            </td>
                          </tr>
                        ))}
                        {preview.apps.map((a) => (
                          <tr key={`a-${a.project_slug}/${a.slug}`} className="hover:bg-hover/60">
                            <td className="px-4 py-2 font-mono text-foreground">
                              {a.project_slug}/{a.name}
                            </td>
                            <td className="px-3 py-2 text-muted-foreground">App</td>
                            <td className="px-3 py-2 text-muted-foreground">{a.source_kind}</td>
                            <td className="px-4 py-2 text-right">
                              {a.exists_on_target ? (
                                <span className="inline-flex items-center gap-1.5 text-warn-text">
                                  <span className="size-1.5 rounded-full bg-warn" />
                                  Exists
                                </span>
                              ) : (
                                <span className="text-muted-foreground">New</span>
                              )}
                            </td>
                          </tr>
                        ))}
                        {preview.databases.map((db) => (
                          <tr key={`d-${db.project_slug}/${db.slug}`} className="hover:bg-hover/60">
                            <td className="px-4 py-2 font-mono text-foreground">
                              {db.project_slug}/{db.name}
                            </td>
                            <td className="px-3 py-2 text-muted-foreground">Database</td>
                            <td className="px-3 py-2 font-mono text-muted-foreground tabular-nums">
                              {db.engine} {db.version}
                              {db.has_dump && db.dump_size_bytes != null
                                ? ` · ${formatBytes(db.dump_size_bytes)}${!db.was_running ? ' · stopped' : ''}`
                                : ' · schema only'}
                            </td>
                            <td className="px-4 py-2 text-right">
                              {db.exists_on_target ? (
                                <span className="inline-flex items-center gap-1.5 text-warn-text">
                                  <span className="size-1.5 rounded-full bg-warn" />
                                  Exists
                                </span>
                              ) : (
                                <span className="text-muted-foreground">New</span>
                              )}
                            </td>
                          </tr>
                        ))}
                        {(preview.project_secret_conflict_paths ?? []).map((path) => (
                          <tr key={`s-${path}`} className="hover:bg-hover/60">
                            <td className="px-4 py-2 font-mono text-foreground">{path}</td>
                            <td className="px-3 py-2 text-muted-foreground">Vault secret</td>
                            <td className="px-3 py-2 text-muted-foreground">Path collision</td>
                            <td className="px-4 py-2 text-right">
                              <span className="inline-flex items-center gap-1.5 text-warn-text">
                                <span className="size-1.5 rounded-full bg-warn" />
                                Conflict
                              </span>
                            </td>
                          </tr>
                        ))}
                        {(preview.target_only_projects ?? []).map((p) => (
                          <tr
                            key={`tp-${p.slug}`}
                            className={restoreMode === 'replace' ? 'bg-fail/[0.04]' : 'hover:bg-hover/60'}
                          >
                            <td className="px-4 py-2 font-mono text-foreground">{p.slug}</td>
                            <td className="px-3 py-2 text-muted-foreground">Project</td>
                            <td className="px-3 py-2 text-muted-foreground">Target only</td>
                            <td className="px-4 py-2 text-right">
                              {restoreMode === 'replace' ? (
                                <span className="text-fail">Deleted</span>
                              ) : (
                                <span className="text-muted-foreground">Kept</span>
                              )}
                            </td>
                          </tr>
                        ))}
                        {(preview.target_only_apps ?? []).map((a) => (
                          <tr
                            key={`ta-${a.project_slug ?? ''}/${a.slug}`}
                            className={restoreMode === 'replace' ? 'bg-fail/[0.04]' : 'hover:bg-hover/60'}
                          >
                            <td className="px-4 py-2 font-mono text-foreground">
                              {a.project_slug ? `${a.project_slug}/` : ''}
                              {a.name}
                            </td>
                            <td className="px-3 py-2 text-muted-foreground">App</td>
                            <td className="px-3 py-2 text-muted-foreground">Target only</td>
                            <td className="px-4 py-2 text-right">
                              {restoreMode === 'replace' ? (
                                <span className="text-fail">Deleted</span>
                              ) : (
                                <span className="text-muted-foreground">Kept</span>
                              )}
                            </td>
                          </tr>
                        ))}
                        {(preview.target_only_databases ?? []).map((d) => (
                          <tr
                            key={`td-${d.project_slug ?? ''}/${d.slug}`}
                            className={restoreMode === 'replace' ? 'bg-fail/[0.04]' : 'hover:bg-hover/60'}
                          >
                            <td className="px-4 py-2 font-mono text-foreground">
                              {d.project_slug ? `${d.project_slug}/` : ''}
                              {d.name}
                            </td>
                            <td className="px-3 py-2 text-muted-foreground">Database</td>
                            <td className="px-3 py-2 text-muted-foreground">Target only</td>
                            <td className="px-4 py-2 text-right">
                              {restoreMode === 'replace' ? (
                                <span className="text-fail">Deleted</span>
                              ) : (
                                <span className="text-muted-foreground">Kept</span>
                              )}
                            </td>
                          </tr>
                        ))}
                      </tbody>
                    </table>
                  </div>
                )}

                {preview.warnings.length > 0 && (
                  <div className="px-4 py-3">
                    <Banner status="warning" contrast="low" size="compact">
                      <BannerTitle>Inspection Notes</BannerTitle>
                      <BannerDescription>
                        <ul className="mt-1 list-disc space-y-0.5 pl-4">
                          {preview.warnings.map((w, i) => (
                            <li key={i}>{w}</li>
                          ))}
                        </ul>
                      </BannerDescription>
                    </Banner>
                  </div>
                )}

                {/* Restore Strategy */}
                <div className="space-y-2.5 px-4 py-3.5">
                  <div className="text-caption font-medium text-muted-foreground">Restore mode</div>
                  <RadioGroup
                    value={restoreMode}
                    onValueChange={(v) => setRestoreMode(v as SnapshotRestoreMode)}
                    className="w-full"
                    aria-label="Restore mode"
                  >
                    <RadioItem
                      index={0}
                      value="merge"
                      label="Merge safely (recommended)"
                    />
                    <RadioItem
                      index={1}
                      value="replace"
                      label="Replace all target workloads"
                    />
                  </RadioGroup>
                  <p className={cn('text-caption', restoreMode === 'replace' ? 'text-fail' : 'text-muted-foreground')}>
                    {restoreMode === 'merge'
                      ? 'Matches projects by slug, adds missing apps, databases, and vault secrets inside existing projects, and skips name/slug conflicts.'
                      : `Deletes all existing projects, apps, and databases ${replaceAlertClause} on ${targetServer.name} before restoring. Target users & devices are kept.`}
                  </p>
                </div>

                <div className="space-y-3 px-4 py-3.5">
                  <div className="flex flex-wrap gap-x-5 gap-y-2 text-body">
                    <label className="inline-flex cursor-pointer items-center gap-2">
                      <Checkbox
                        checked={restoreBranding}
                        onCheckedChange={(v) => setRestoreBranding(Boolean(v))}
                      />
                      <span>Org branding &amp; logo</span>
                    </label>
                    <label className="inline-flex cursor-pointer items-center gap-2">
                      <Checkbox
                        checked={startDatabases}
                        onCheckedChange={(v) => setStartDatabases(Boolean(v))}
                      />
                      <span>Provision DBs &amp; import dumps</span>
                    </label>
                    <label className="inline-flex cursor-pointer items-center gap-2">
                      <Checkbox
                        checked={deployRunningApps}
                        onCheckedChange={(v) => setDeployRunningApps(Boolean(v))}
                      />
                      <span>Auto-deploy running apps</span>
                    </label>
                    <label className="inline-flex cursor-pointer items-center gap-2">
                      <Checkbox
                        checked={restoreAlerts}
                        onCheckedChange={(v) => setRestoreAlerts(Boolean(v))}
                      />
                      <span>Alert channels</span>
                    </label>
                    {preview.has_github_app && (
                      <label className="inline-flex cursor-pointer items-center gap-2">
                        <Checkbox
                          checked={restoreGithub}
                          onCheckedChange={(v) => setRestoreGithub(Boolean(v))}
                        />
                        <span>GitHub App (replaces target integration)</span>
                      </label>
                    )}
                  </div>

                  {/* Live summary of independent option effects */}
                  <div className="space-y-1 border-t border-border/60 pt-2.5 text-caption text-muted-foreground">
                    <div className="font-medium text-foreground">Settings applied with current options</div>
                    <div>
                      <strong className="font-medium text-foreground">Branding:</strong>{' '}
                      {!restoreBranding
                        ? 'Unchanged'
                        : (preview.branding_changes?.length ?? 0) > 0
                          ? preview.branding_changes!.join(' · ')
                          : 'Matches target organization'}
                    </div>
                    <div>
                      <strong className="font-medium text-foreground">Alert channels:</strong>{' '}
                      {!restoreAlerts
                        ? 'Unchanged (existing target channels kept)'
                        : restoreMode === 'replace'
                          ? `Replaces ${preview.target_alert_channel_count ?? 0} existing target channel(s) with ${preview.alert_channel_count} from archive`
                          : `Adds ${alertMergeStats.added} new, skips ${alertMergeStats.skipped} existing`}
                    </div>
                    {preview.has_github_app && (
                      <div>
                        <strong className="font-medium text-foreground">GitHub App:</strong>{' '}
                        {restoreGithub
                          ? `Replaces target GitHub App${preview.target_github_app_name ? ` (${preview.target_github_app_name})` : ''} with ${preview.archive_github_app_name ?? 'snapshot integration'} even in Merge mode`
                          : 'Skipped (opt-in off)'}
                      </div>
                    )}
                  </div>
                </div>

                <div className="flex flex-wrap items-center justify-end gap-2 px-4 py-3">
                  {canManageSnapshot ? (
                    <Button
                      type="button"
                      variant={restoreMode === 'replace' ? 'destructive' : 'primary'}
                      leadingIcon={RotateCcw}
                      disabled={preview.blocked_modes?.includes(restoreMode)}
                      onClick={() => setConfirmOpen(true)}
                    >
                      Restore onto {targetServer.name}…
                    </Button>
                  ) : (
                    <span className="text-caption text-muted-foreground">
                      Owner role required to execute snapshot restore.
                    </span>
                  )}
                </div>
              </div>
            )}

            {restoreStatus && restoreJob && (
              <div className="px-4 py-3">
                <JobChip
                  status={restoreStatus}
                  label={
                    restoreStatus === 'running'
                      ? 'Restoring'
                      : restoreStatus === 'success'
                        ? 'Restored'
                        : report
                          ? 'Restored with issues'
                          : 'Restore failed'
                  }
                  startedAt={restoreJob.startedAt}
                  finishedAt={restoreStatus === 'running' ? null : restoreJob.finishedAt}
                />
              </div>
            )}

            {report && reportBannerMeta && (
              <div className="p-4">
              <Banner status={reportBannerMeta.status} contrast="high">
                <BannerTitle className="flex items-center gap-2">
                  {reportBannerMeta.status === 'error' ? (
                    <AlertTriangle className="size-4" />
                  ) : (
                    <CheckCircle2 className="size-4" />
                  )}
                  {reportBannerMeta.title}
                </BannerTitle>
                <BannerDescription>
                  <div className="mt-1 space-y-3">
                    <div className="tabular-nums">
                      Created {report.projects_created} projects ({report.projects_skipped}{' '}
                      skipped), {report.apps_created} apps ({report.apps_skipped} skipped,{' '}
                      {report.apps_deployments_queued} deploys queued), {report.databases_created}{' '}
                      databases ({report.database_dumps_scheduled} dumps scheduled,{' '}
                      {report.database_dumps_unscheduled ?? 0} unscheduled,{' '}
                      {report.database_dumps_succeeded ?? 0} imported,{' '}
                      {report.database_dumps_failed ?? 0} failed), {report.env_vars_restored} env
                      vars re-encrypted, {report.project_secrets_restored ?? 0} vault secrets
                      re-encrypted, {report.domains_restored} domains, and {report.alerts_created}{' '}
                      alerts.
                    </div>

                    {(report.database_outcomes?.length ?? 0) > 0 && (
                      <div className="space-y-1.5 rounded-lg border border-border/70 bg-card/80 p-2.5 text-caption text-foreground">
                        <div className="font-medium">Database dump outcomes</div>
                        <div className="divide-y divide-border/60">
                          {(report.database_outcomes ?? []).map((db) => {
                            const key = `${db.project_slug}/${db.slug}`
                            const job = dumpStateJob(db.dump_state)
                            const busy = importingDbKey === key
                            return (
                              <div
                                key={key}
                                className="flex flex-wrap items-center justify-between gap-2 py-1.5 first:pt-0 last:pb-0"
                              >
                                <div className="min-w-0">
                                  <span className="font-mono font-medium">
                                    {db.project_slug}/{db.name}
                                  </span>{' '}
                                  <span className="text-muted-foreground">({db.engine})</span>
                                  {db.error && (
                                    <div className="text-caption text-fail">{db.error}</div>
                                  )}
                                </div>
                                <div className="flex items-center gap-2">
                                  <JobChip status={job.status} label={job.label} size="compact" />
                                  {db.staged_backup_id &&
                                    db.database_id &&
                                    (db.dump_state === 'staged_unscheduled' ||
                                      db.dump_state === 'failed') && (
                                      <Button
                                        type="button"
                                        size="compact"
                                        variant="secondary"
                                        leadingIcon={
                                          db.dump_state === 'staged_unscheduled' ? Play : RotateCcw
                                        }
                                        loading={busy}
                                        disabled={importingDbKey !== null && !busy}
                                        onClick={() => setImportConfirm(db)}
                                      >
                                        {db.dump_state === 'staged_unscheduled'
                                          ? 'Start & import'
                                          : 'Retry import'}
                                      </Button>
                                    )}
                                </div>
                              </div>
                            )
                          })}
                        </div>
                      </div>
                    )}

                    {(report.app_deployments?.length ?? 0) > 0 && (
                      <div className="space-y-1.5 rounded-lg border border-border/70 bg-card/80 p-2.5 text-caption text-foreground">
                        <div className="font-medium">Queued app deployment outcomes</div>
                        <div className="divide-y divide-border/60">
                          {(report.app_deployments ?? []).map((dep) => (
                            <div
                              key={dep.app_id}
                              className="flex flex-wrap items-center justify-between gap-2 py-1.5 first:pt-0 last:pb-0"
                            >
                              <div className="min-w-0">
                                <span className="font-mono font-medium">
                                  {dep.project_slug}/{dep.name}
                                </span>
                                {dep.error && (
                                  <div className="text-caption text-fail">{dep.error}</div>
                                )}
                              </div>
                              <JobChip
                                status={deployJobStatus(dep.status)}
                                label={dep.status}
                                size="compact"
                              />
                            </div>
                          ))}
                        </div>
                      </div>
                    )}

                    {report.warnings.length > 0 && (
                      <ul className="list-disc pl-4 text-caption">
                        {report.warnings.map((w, i) => (
                          <li key={i}>{w}</li>
                        ))}
                      </ul>
                    )}
                  </div>
                </BannerDescription>
              </Banner>
              </div>
            )}
          </div>
        </Panel>
      )}

      {/* Final Restore Confirmation Dialog */}
      <ConfirmDialog
        open={confirmOpen}
        onOpenChange={setConfirmOpen}
        title="Confirm Snapshot Restore"
        description={
          restoreMode === 'replace'
            ? `REPLACE mode will remove all existing projects, apps, and databases ${replaceAlertClause} on ${targetServer.name} (${targetServer.url}) before restoring from "${preview?.source_org_name}". Target users and paired devices are preserved.`
            : `MERGE mode will restore missing projects, apps, databases, and vault secrets from "${preview?.source_org_name}" onto ${targetServer.name} (${targetServer.url}).`
        }
        target={targetServer.name}
        requireTypedTarget={restoreMode === 'replace'}
        confirmLabel={`Restore to ${targetServer.name}`}
        tone={restoreMode === 'replace' ? 'danger' : 'warning'}
        icon={restoreMode === 'replace' ? AlertTriangle : Server}
        onConfirm={executeRestore}
      >
        <div className="space-y-1 rounded-lg border border-border/80 bg-surface/60 px-3 py-2.5 text-caption text-muted-foreground">
          <div>
            <strong className="font-medium text-foreground">Source:</strong>{' '}
            {preview?.source_org_name} {preview?.source_url && <span className="break-all font-mono">({preview.source_url})</span>}
          </div>
          <div>
            <strong className="font-medium text-foreground">Destination:</strong>{' '}
            {targetServer.name} <span className="font-mono">({targetServer.url})</span>
          </div>
          {restoreMode === 'replace' && targetOnlyCount > 0 && (
            <div className="text-fail">
              <strong className="font-medium">Target-only resources removed:</strong>{' '}
              {preview?.target_only_projects?.length ?? 0} project(s),{' '}
              {preview?.target_only_apps?.length ?? 0} app(s),{' '}
              {preview?.target_only_databases?.length ?? 0} database(s)
            </div>
          )}
          {restoreBranding && (preview?.branding_changes?.length ?? 0) > 0 && (
            <div>
              <strong className="font-medium text-foreground">Branding:</strong>{' '}
              {preview?.branding_changes?.join(' · ')}
            </div>
          )}
          {restoreAlerts && (
            <div>
              <strong className="font-medium text-foreground">Alert channels:</strong>{' '}
              {restoreMode === 'replace'
                ? `Clears ${preview?.target_alert_channel_count ?? 0} existing, imports ${preview?.alert_channel_count ?? 0}`
                : `Adds ${alertMergeStats.added} new, skips ${alertMergeStats.skipped} existing`}
            </div>
          )}
          {restoreGithub && preview?.has_github_app && (
            <div className="text-warn-text">
              <strong className="font-medium">GitHub App:</strong> Replaces target GitHub App
              even in Merge mode.
            </div>
          )}
        </div>
      </ConfirmDialog>

      <ConfirmDialog
        open={Boolean(importConfirm)}
        onOpenChange={(open) => {
          if (!open) setImportConfirm(null)
        }}
        title="Import Archived Dump"
        description={`Restores the archived dump into this database on ${targetServer.name}, overwriting its current data.`}
        target={importConfirm ? `${importConfirm.project_slug}/${importConfirm.name}` : undefined}
        confirmLabel="Import Dump"
        onConfirm={async () => {
          if (importConfirm) await importStagedDump(importConfirm)
        }}
      />
    </div>
  )
}
