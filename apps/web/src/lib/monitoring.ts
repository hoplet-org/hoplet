/**
 * Pure helpers for Overview incident prioritization, workload counts,
 * and human-readable chart scale bounds.
 */

export interface AppCountInput {
  id: string
  name: string
  project_name: string
  status: string
  sleeping?: boolean
  parent_app_id?: string | null
  last_crash?: { at: string; reason: string; restarts: number } | null
}

export interface DatabaseCountInput {
  id: string
  name: string
  project_name: string
  status: string
  error?: string | null
}

export interface AppStatusCounts {
  total: number
  running: number
  sleeping: number
  deploying: number
  failed: number
  stopped: number
  idle: number
  restarted: number
}

export interface DatabaseStatusCounts {
  total: number
  running: number
  starting: number
  failed: number
  stopped: number
}

export interface OverviewIncident {
  key: string
  severity: 'fail' | 'warn'
  kind: 'app' | 'database'
  id: string
  name: string
  projectName: string
  stateLabel: string
  reason: string
  at?: string
}

/** Attention-first sort rank shared by Overview and Project app lists. */
const APP_SORT_ORDER: Record<string, number> = {
  failed: 0,
  deploying: 1,
  running: 2,
  stopped: 3,
  idle: 4,
}

export function appSortRank(app: { status: string; sleeping?: boolean; last_crash?: unknown }): number {
  if (app.status === 'running' && !app.sleeping && app.last_crash) return 1.5
  return APP_SORT_ORDER[app.status] ?? 5
}

/** Count primary apps with sleeping, deploying, stopped, failed, and idle kept distinct. */
export function summarizeApps(apps: readonly AppCountInput[]): AppStatusCounts {
  const counts: AppStatusCounts = {
    total: 0,
    running: 0,
    sleeping: 0,
    deploying: 0,
    failed: 0,
    stopped: 0,
    idle: 0,
    restarted: 0,
  }
  for (const app of apps) {
    counts.total++
    if (app.status === 'failed') {
      counts.failed++
    } else if (app.status === 'deploying') {
      counts.deploying++
    } else if (app.status === 'stopped') {
      counts.stopped++
    } else if (app.status === 'idle') {
      counts.idle++
    } else if (app.sleeping) {
      counts.sleeping++
    } else if (app.status === 'running') {
      counts.running++
      if (app.last_crash) counts.restarted++
    }
  }
  return counts
}

/** Count databases with running, starting, failed, and stopped kept distinct. */
export function summarizeDatabases(databases: readonly DatabaseCountInput[]): DatabaseStatusCounts {
  const counts: DatabaseStatusCounts = {
    total: 0,
    running: 0,
    starting: 0,
    failed: 0,
    stopped: 0,
  }
  for (const db of databases) {
    counts.total++
    if (db.status === 'failed') counts.failed++
    else if (db.status === 'creating') counts.starting++
    else if (db.status === 'stopped') counts.stopped++
    else if (db.status === 'running') counts.running++
  }
  return counts
}

/** Compact non-zero state summary text for Overview panel headers. */
export function formatAppsSummary(c: AppStatusCounts): string {
  const parts = [`${c.running}/${c.total} running`]
  if (c.failed > 0) parts.push(`${c.failed} failed`)
  if (c.deploying > 0) parts.push(`${c.deploying} deploying`)
  if (c.sleeping > 0) parts.push(`${c.sleeping} sleeping`)
  if (c.stopped > 0) parts.push(`${c.stopped} stopped`)
  if (c.idle > 0) parts.push(`${c.idle} not deployed`)
  return parts.join(' · ')
}

export function formatDatabasesSummary(c: DatabaseStatusCounts): string {
  const parts = [`${c.running}/${c.total} databases`]
  if (c.failed > 0) parts.push(`${c.failed} failed`)
  if (c.starting > 0) parts.push(`${c.starting} starting`)
  if (c.stopped > 0) parts.push(`${c.stopped} stopped`)
  return parts.join(' · ')
}

/** Collect failed apps, failed databases, and crashed-and-restarted apps, failures first. */
export function collectIncidents(
  apps: readonly AppCountInput[],
  databases: readonly DatabaseCountInput[],
): OverviewIncident[] {
  const out: OverviewIncident[] = []
  for (const app of apps) {
    if (app.status === 'failed') {
      out.push({
        key: `app-fail-${app.id}`,
        severity: 'fail',
        kind: 'app',
        id: app.id,
        name: app.name,
        projectName: app.project_name,
        stateLabel: 'Failed',
        reason: app.last_crash?.reason ?? 'Deployment or container failed',
        at: app.last_crash?.at,
      })
    }
  }
  for (const db of databases) {
    if (db.status === 'failed') {
      out.push({
        key: `db-fail-${db.id}`,
        severity: 'fail',
        kind: 'database',
        id: db.id,
        name: db.name,
        projectName: db.project_name,
        stateLabel: 'Failed',
        reason: db.error ?? 'Database failed to start',
      })
    }
  }
  for (const app of apps) {
    if (app.status === 'running' && !app.sleeping && app.last_crash) {
      const restarts = app.last_crash.restarts
      out.push({
        key: `app-restart-${app.id}`,
        severity: 'warn',
        kind: 'app',
        id: app.id,
        name: app.name,
        projectName: app.project_name,
        stateLabel: restarts > 1 ? `Restarted (${restarts})` : 'Restarted',
        reason: app.last_crash.reason,
        at: app.last_crash.at,
      })
    }
  }
  return out
}

const PERCENT_STEPS = [1, 2, 5, 10, 20, 25, 50, 100, 150, 200, 300, 400, 600, 800, 1600]

/**
 * Pick a clean, human-readable upper bound for an auto-scaled chart axis so
 * top and midpoint ticks remain easy to read.
 */
export function niceCeiling(peak: number, kind: 'percent' | 'bytes'): number {
  const safe = Number.isFinite(peak) && peak > 0 ? peak : 0
  const target = safe * 1.15
  if (kind === 'percent') {
    if (target <= 0) return 10
    for (const step of PERCENT_STEPS) {
      if (target <= step) return step
    }
    return Math.ceil(target / 100) * 100
  }
  // Binary byte steps: 1 KiB minimum so flatlines stay readable.
  if (target <= 1024) return 1024
  let unit = 1024
  while (unit * 1024 <= target && unit < 1024 ** 4) {
    unit *= 1024
  }
  const scaled = target / unit
  const multipliers = [1, 2, 4, 8, 16, 32, 64, 128, 256, 512, 1024]
  for (const m of multipliers) {
    if (scaled <= m) return m * unit
  }
  return Math.ceil(scaled / 256) * 256 * unit
}

/** Human-readable label for a metric bucket width in seconds. */
export function formatStepSeconds(stepSeconds: number): string {
  if (stepSeconds < 60) return `${stepSeconds}s`
  if (stepSeconds % 3600 === 0) return `${stepSeconds / 3600}h`
  if (stepSeconds % 60 === 0) return `${stepSeconds / 60}m`
  return `${stepSeconds}s`
}
