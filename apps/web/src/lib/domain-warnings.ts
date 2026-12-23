export interface SavedDomainWarning {
  domainId: string
  host: string
  warning: string
  recordedAt: string
}

export type DomainWarningMap = Record<string, SavedDomainWarning>

interface StorageLike {
  getItem(key: string): string | null
  setItem(key: string, value: string): void
  removeItem(key: string): void
}

const STORAGE_PREFIX = 'hoplet-domain-warnings:'

function defaultStorage(): StorageLike | null {
  try {
    return typeof localStorage !== 'undefined' ? localStorage : null
  } catch {
    return null
  }
}

export function domainWarningsStorageKey(appId: string): string {
  return `${STORAGE_PREFIX}${appId}`
}

function isSavedWarning(value: unknown): value is SavedDomainWarning {
  if (!value || typeof value !== 'object') return false
  const rec = value as Record<string, unknown>
  return (
    typeof rec.domainId === 'string' &&
    rec.domainId.length > 0 &&
    typeof rec.host === 'string' &&
    typeof rec.warning === 'string' &&
    rec.warning.trim().length > 0 &&
    typeof rec.recordedAt === 'string'
  )
}

export function readDomainWarnings(appId: string, storage: StorageLike | null = defaultStorage()): DomainWarningMap {
  if (!storage || !appId) return {}
  try {
    const raw = storage.getItem(domainWarningsStorageKey(appId))
    if (!raw) return {}
    const parsed = JSON.parse(raw) as unknown
    if (!parsed || typeof parsed !== 'object' || Array.isArray(parsed)) return {}
    const clean: DomainWarningMap = {}
    for (const [key, value] of Object.entries(parsed)) {
      if (isSavedWarning(value) && value.domainId === key) {
        clean[key] = value
      }
    }
    return clean
  } catch {
    return {}
  }
}

export function writeDomainWarnings(
  appId: string,
  warnings: DomainWarningMap,
  storage: StorageLike | null = defaultStorage(),
): void {
  if (!storage || !appId) return
  const key = domainWarningsStorageKey(appId)
  try {
    if (Object.keys(warnings).length === 0) {
      storage.removeItem(key)
    } else {
      storage.setItem(key, JSON.stringify(warnings))
    }
  } catch {
    // Ignore storage quota or private-browsing errors safely.
  }
}

export function saveDomainWarning(
  appId: string,
  entry: { domainId: string; host: string; warning: string; recordedAt?: string },
  storage: StorageLike | null = defaultStorage(),
): DomainWarningMap {
  const existing = readDomainWarnings(appId, storage)
  const trimmed = entry.warning.trim()
  if (!trimmed) return existing
  const next: DomainWarningMap = {
    ...existing,
    [entry.domainId]: {
      domainId: entry.domainId,
      host: entry.host,
      warning: trimmed,
      recordedAt: entry.recordedAt ?? new Date().toISOString(),
    },
  }
  writeDomainWarnings(appId, next, storage)
  return next
}

export function dismissDomainWarning(
  appId: string,
  domainId: string,
  storage: StorageLike | null = defaultStorage(),
): DomainWarningMap {
  const existing = readDomainWarnings(appId, storage)
  if (!(domainId in existing)) return existing
  const { [domainId]: _removed, ...rest } = existing
  writeDomainWarnings(appId, rest, storage)
  return rest
}

/**
 * Drops saved warnings whose domains no longer appear in the server's list.
 * Never invents warnings because the server list endpoint omits `proxy_warning`.
 */
export function pruneDomainWarnings(
  appId: string,
  existingDomainIds: Iterable<string>,
  storage: StorageLike | null = defaultStorage(),
): DomainWarningMap {
  const current = readDomainWarnings(appId, storage)
  const allowed = new Set(existingDomainIds)
  let changed = false
  const next: DomainWarningMap = {}
  for (const [id, warning] of Object.entries(current)) {
    if (allowed.has(id)) {
      next[id] = warning
    } else {
      changed = true
    }
  }
  if (changed) writeDomainWarnings(appId, next, storage)
  return next
}

export const DOMAIN_RECHECK_NOTE =
  'Hoplet does not return per-domain warnings when listing domains. Recheck refreshes live Caddy proxy status; clear a saved warning once routing is healthy.'
