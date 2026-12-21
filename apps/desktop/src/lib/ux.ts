import type { App, Database, Role } from './types'

/**
 * Normalizes a deployment trigger string into a readable label.
 */
export function formatDeploymentTrigger(trigger?: string | null): string {
  const raw = (trigger ?? '').trim().toLowerCase()
  switch (raw) {
    case 'manual':
      return 'Manual'
    case 'push':
    case 'git_push':
    case 'git-push':
      return 'Git push'
    case 'webhook':
      return 'Webhook'
    case 'rollback':
      return 'Rollback'
    case 'local':
    case 'local_upload':
      return 'Local deploy'
    case 'preview':
      return 'Preview'
    case 'api':
      return 'API'
    case 'schedule':
    case 'scheduled':
      return 'Scheduled'
    case 'snapshot':
    case 'snapshot_restore':
      return 'Snapshot restore'
    case '':
      return 'Deployment'
    default: {
      const cleaned = raw.replace(/[_-]+/g, ' ')
      return cleaned.charAt(0).toUpperCase() + cleaned.slice(1)
    }
  }
}

/**
 * Extracts a friendly browser and OS label from a User-Agent string.
 * Checks mobile identifiers (iPhone, iPad, Android) before desktop macOS
 * because iOS user agents commonly include "like Mac OS X".
 */
export function formatSessionAgent(ua?: string | null): string {
  if (!ua) return 'Browser session'
  const browser = ua.includes('Edg/')
    ? 'Edge'
    : ua.includes('Firefox/')
      ? 'Firefox'
      : ua.includes('Chrome/') || ua.includes('CriOS/')
        ? 'Chrome'
        : ua.includes('Safari/')
          ? 'Safari'
          : 'Browser'
  const os =
    ua.includes('iPhone') || ua.includes('iPad') || ua.includes('iPod')
      ? 'iOS'
      : ua.includes('Android')
        ? 'Android'
        : ua.includes('Windows')
          ? 'Windows'
          : ua.includes('Macintosh') || ua.includes('Mac OS')
            ? 'macOS'
            : ua.includes('Linux')
              ? 'Linux'
              : ''
  return os ? `${browser} on ${os}` : browser
}

export interface WorkloadCounts {
  failed: number
  deploying: number
  stopped: number
  sleeping: number
  running: number
}

export interface IncidentSummary {
  counts: WorkloadCounts
  failedApps: Pick<App, 'id' | 'name' | 'project_name' | 'status' | 'last_crash'>[]
  deployingApps: Pick<App, 'id' | 'name' | 'project_name' | 'status'>[]
  failedDatabases: Pick<Database, 'id' | 'name' | 'project_name' | 'status' | 'error'>[]
  hasIncidents: boolean
}

function classifyStatus(status: string, sleeping = false): keyof WorkloadCounts {
  const s = status.toLowerCase()
  if (s === 'failed' || s === 'crashed' || s === 'error' || s === 'degraded') return 'failed'
  if (s === 'deploying' || s === 'building' || s === 'queued' || s === 'creating') {
    return 'deploying'
  }
  if (sleeping) return 'sleeping'
  if (s === 'running') return 'running'
  return 'stopped'
}

/**
 * Counts failed, deploying, stopped, sleeping, and running resources independently
 * so failures never mask active deployments and intentional stops stay distinct.
 */
export function summarizeIncidents(
  apps: readonly Pick<App, 'id' | 'name' | 'project_name' | 'status' | 'sleeping' | 'last_crash'>[],
  databases: readonly Pick<Database, 'id' | 'name' | 'project_name' | 'status' | 'error'>[],
): IncidentSummary {
  const counts: WorkloadCounts = { failed: 0, deploying: 0, stopped: 0, sleeping: 0, running: 0 }
  const failedApps: IncidentSummary['failedApps'] = []
  const deployingApps: IncidentSummary['deployingApps'] = []
  const failedDatabases: IncidentSummary['failedDatabases'] = []

  for (const app of apps) {
    const bucket = classifyStatus(app.status, Boolean(app.sleeping))
    counts[bucket] += 1
    if (bucket === 'failed') failedApps.push(app)
    else if (bucket === 'deploying') deployingApps.push(app)
  }

  for (const db of databases) {
    const bucket = classifyStatus(db.status, false)
    counts[bucket] += 1
    if (bucket === 'failed') failedDatabases.push(db)
  }

  return {
    counts,
    failedApps,
    deployingApps,
    failedDatabases,
    hasIncidents: failedApps.length > 0 || failedDatabases.length > 0 || deployingApps.length > 0,
  }
}

/**
 * Parses and validates a backup reminder interval in whole days (1..=365).
 */
export function parseReminderDays(raw: string): { valid: true; days: number } | { valid: false; error: string } {
  const trimmed = raw.trim()
  if (!/^\d+$/.test(trimmed)) {
    return { valid: false, error: 'Enter a whole number between 1 and 365 days.' }
  }
  const value = Number.parseInt(trimmed, 10)
  if (!Number.isFinite(value) || value < 1 || value > 365) {
    return { valid: false, error: 'Interval must be between 1 and 365 days.' }
  }
  return { valid: true, days: value }
}

export function roleSettingsTabsSummary(role: Role | undefined): string {
  const isAdmin = role === 'admin' || role === 'owner'
  return isAdmin
    ? 'General, GitHub, Team, Devices, Alerts, Backup, Audit'
    : 'General, GitHub, Devices, Backup'
}
