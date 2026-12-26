/**
 * Last-seen state for offline viewing. Only names, states and usage numbers are
 * kept: no URLs, errors, branches or anything else a server might treat as private.
 */
import type { Snapshot } from './ipc'

export interface Cached {
  at: number
  data: Snapshot
}

const PREFIX = 'hoplet.mobile.cache.v1.'
/** Servers purged this run, so a late response cannot write them back. */
const purged = new Set<string>()

function sanitize({ apps, databases, system }: Snapshot): Snapshot {
  return {
    apps: apps.map(({ id, name, project_name, status }) => ({ id, name, project_name, status })),
    databases: databases.map(({ id, name, project_name, engine, version, status }) => ({
      id,
      name,
      project_name,
      engine,
      version,
      status,
    })),
    system: system && {
      version: system.version,
      proxy_ready: system.proxy_ready,
      cpu_percent: system.cpu_percent,
      memory_used: system.memory_used,
      memory_total: system.memory_total,
      disk_used: system.disk_used,
      disk_total: system.disk_total,
      apps_running: system.apps_running,
      apps_total: system.apps_total,
    },
  }
}

export function readCache(id: string): Cached | null {
  try {
    const value = JSON.parse(localStorage.getItem(PREFIX + id) ?? 'null') as Cached | null
    return value && Array.isArray(value.data?.apps) && Array.isArray(value.data?.databases) ? value : null
  } catch {
    return null
  }
}

export function writeCache(id: string, data: Snapshot, at: number) {
  if (purged.has(id)) return
  try {
    localStorage.setItem(PREFIX + id, JSON.stringify({ at, data: sanitize(data) } satisfies Cached))
  } catch {
    // Storage full or unavailable: live data still works.
  }
}

export function purgeCache(id: string) {
  purged.add(id)
  localStorage.removeItem(PREFIX + id)
}

export function allowCache(id: string) {
  purged.delete(id)
}

/** Drops state for servers the core no longer knows. */
export function pruneCache(knownIds: string[]) {
  const keep = new Set(knownIds.map((id) => PREFIX + id))
  for (const key of Object.keys(localStorage)) {
    if (key.startsWith(PREFIX) && !keep.has(key)) localStorage.removeItem(key)
  }
}
