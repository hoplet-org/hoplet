export type ServiceTone = 'ok' | 'busy' | 'fail' | 'warn' | 'idle'

export interface ProjectServiceCounts {
  apps: number
  databases: number
  running: number
  deploying: number
  failed: number
  stopped: number
  idle: number
  lastChange: string | null
}

export interface ProjectHealthChip {
  tone: ServiceTone
  label: string
}

export function createEmptyProjectCounts(): ProjectServiceCounts {
  return {
    apps: 0,
    databases: 0,
    running: 0,
    deploying: 0,
    failed: 0,
    stopped: 0,
    idle: 0,
    lastChange: null,
  }
}

export function recordProjectService(
  counts: ProjectServiceCounts,
  kind: 'app' | 'database',
  status: string,
  at: string | null | undefined,
): void {
  if (kind === 'app') counts.apps += 1
  else counts.databases += 1

  if (status === 'failed') counts.failed += 1
  else if (status === 'deploying' || status === 'creating') counts.deploying += 1
  else if (status === 'running') counts.running += 1
  else if (status === 'stopped') counts.stopped += 1
  else counts.idle += 1

  if (at && (!counts.lastChange || at > counts.lastChange)) {
    counts.lastChange = at
  }
}

/**
 * Returns independent status chips for a project so failures never mask active
 * deployments and intentional stops/idle services never masquerade as Healthy.
 */
export function summarizeProjectHealth(counts: ProjectServiceCounts | undefined): ProjectHealthChip[] {
  const total = (counts?.apps ?? 0) + (counts?.databases ?? 0)
  if (!counts || total === 0) return [{ tone: 'idle', label: 'Empty' }]

  const chips: ProjectHealthChip[] = []
  if (counts.failed > 0) chips.push({ tone: 'fail', label: `${counts.failed} failed` })
  if (counts.deploying > 0) chips.push({ tone: 'busy', label: `${counts.deploying} deploying` })
  if (counts.stopped > 0) chips.push({ tone: 'warn', label: `${counts.stopped} stopped` })
  if (counts.idle > 0) chips.push({ tone: 'idle', label: `${counts.idle} idle` })

  if (chips.length === 0 && counts.running === total) {
    return [{ tone: 'ok', label: 'Healthy' }]
  }
  return chips
}
