import { statusTone } from '@hoplet/ui/app/state'
import { getTimePreferences } from './preferences'
import type { ServerHealth } from './types'

export function formatBytes(bytes: number): string {
  if (!Number.isFinite(bytes) || bytes <= 0) return '0 B'
  const units = ['B', 'KB', 'MB', 'GB', 'TB']
  const i = Math.min(Math.floor(Math.log(bytes) / Math.log(1024)), units.length - 1)
  const val = bytes / 1024 ** i
  return `${val >= 100 || i === 0 ? Math.round(val) : val.toFixed(1)} ${units[i]}`
}

export function formatPercent(used: number, total: number): number {
  if (!total || total <= 0) return 0
  return Math.min(100, Math.max(0, Math.round((used / total) * 100)))
}

export function formatExactTime(iso: string): string {
  const t = Date.parse(iso)
  if (Number.isNaN(t)) return iso
  const { timeZone } = getTimePreferences()
  const d = new Date(t)
  return new Intl.DateTimeFormat(undefined, {
    month: 'short',
    day: '2-digit',
    hour: '2-digit',
    minute: '2-digit',
    hour12: false,
    timeZone: timeZone === 'utc' ? 'UTC' : undefined,
  }).format(d)
}

export function formatFullTimestamp(iso: string): string {
  const t = Date.parse(iso)
  if (Number.isNaN(t)) return iso
  const { timeZone } = getTimePreferences()
  const d = new Date(t)
  const formatted = new Intl.DateTimeFormat(undefined, {
    year: 'numeric',
    month: 'short',
    day: '2-digit',
    hour: '2-digit',
    minute: '2-digit',
    second: '2-digit',
    hour12: false,
    timeZone: timeZone === 'utc' ? 'UTC' : undefined,
  }).format(d)
  return timeZone === 'utc' ? `${formatted} UTC` : formatted
}

export function relativeTime(iso?: string | null): string {
  if (!iso) return 'never'
  const t = Date.parse(iso)
  if (Number.isNaN(t)) return iso
  const { timeStyle } = getTimePreferences()
  if (timeStyle === 'exact') {
    return formatExactTime(iso)
  }
  const deltaSec = Math.floor((Date.now() - t) / 1000)
  if (deltaSec < 0) {
    const ahead = -deltaSec
    if (ahead < 10) return 'in moments'
    if (ahead < 60) return `in ${ahead}s`
    const mins = Math.floor(ahead / 60)
    if (mins < 60) return `in ${mins}m`
    const hrs = Math.floor(mins / 60)
    if (hrs < 24) return `in ${hrs}h`
    return `in ${Math.floor(hrs / 24)}d`
  }
  if (deltaSec < 10) return 'just now'
  if (deltaSec < 60) return `${deltaSec}s ago`
  const mins = Math.floor(deltaSec / 60)
  if (mins < 60) return `${mins}m ago`
  const hrs = Math.floor(mins / 60)
  if (hrs < 24) return `${hrs}h ago`
  return `${Math.floor(hrs / 24)}d ago`
}

export function formatElapsed(startIso?: string | null, endIso?: string | null): string | null {
  if (!startIso) return null
  const start = Date.parse(startIso)
  if (Number.isNaN(start)) return null
  const end = endIso ? Date.parse(endIso) : Date.now()
  if (Number.isNaN(end) || end < start) return null
  return formatDurationMs(end - start)
}

export function domainToUrl(
  host: string,
  tlsMode?: string,
  port?: number | null,
  path?: string | null,
): string {
  const clean = host.trim()
  if (/^https?:\/\//i.test(clean)) return clean
  const scheme = tlsMode === 'off' ? 'http' : 'https'
  const portSuffix = port ? `:${port}` : ''
  const pathSuffix = path && path !== '/' ? (path.startsWith('/') ? path : `/${path}`) : ''
  return `${scheme}://${clean}${portSuffix}${pathSuffix}`
}

export function formatLogTime(iso: string): string {
  const t = Date.parse(iso)
  if (Number.isNaN(t)) return iso.slice(11, 19) || '--:--:--'
  const { timeZone } = getTimePreferences()
  const d = new Date(t)
  if (timeZone === 'utc') {
    return d.toISOString().slice(11, 19)
  }
  return d.toTimeString().slice(0, 8)
}

export function initials(name: string): string {
  const parts = name
    .trim()
    .split(/[\s._-]+/)
    .filter(Boolean)
  if (parts.length === 0) return 'R'
  if (parts.length === 1) return parts[0].slice(0, 2).toUpperCase()
  return (parts[0][0] + parts[1][0]).toUpperCase()
}

export const ACCENT_COLORS: Record<string, string> = {
  emerald: '#10b981',
  sky: '#0ea5e9',
  amber: '#f59e0b',
  rose: '#f43f5e',
  cyan: '#06b6d4',
  indigo: '#2563eb',
  teal: '#14b8a6',
  slate: '#475569',
  graphite: '#52525b',
}

export function accentHex(name?: string | null): string {
  if (!name) return '#10b981'
  if (name.startsWith('#')) return name
  if (name === 'violet') return ACCENT_COLORS.slate
  return ACCENT_COLORS[name] ?? '#10b981'
}

/** Returns high-contrast foreground ink (`#111113` or `#ffffff`) for any server accent hex. */
export function accentForeground(nameOrHex?: string | null): string {
  const hex = accentHex(nameOrHex).replace('#', '')
  const normalized =
    hex.length === 3 ? hex.split('').map((c) => c + c).join('') : hex
  if (!/^[a-f0-9]{6}$/i.test(normalized)) return '#111113'
  const toLinear = (offset: number) => {
    const c = parseInt(normalized.slice(offset, offset + 2), 16) / 255
    return c <= 0.03928 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4
  }
  const lum = 0.2126 * toLinear(0) + 0.7152 * toLinear(2) + 0.0722 * toLinear(4)
  const contrastWhite = (1.0 + 0.05) / (lum + 0.05)
  const contrastDark = (lum + 0.05) / (0.005 + 0.05)
  return contrastDark >= contrastWhite ? '#111113' : '#ffffff'
}

/** Suggests a valid Hoplet app name (lowercase, dash-separated) from a repo, path, or image string. */
export function suggestAppName(source: string): string {
  const base = source.split('/').filter(Boolean).pop()?.replace(/\.git$/, '').split(':')[0] ?? ''
  return base
    .toLowerCase()
    .replace(/[^a-z0-9-]+/g, '-')
    .replace(/^-+|-+$/g, '')
    .slice(0, 64)
}

/** Docker / container bridge subnets (172.16.0.0/12) often crowd LAN interface lists. */
export function isContainerBridge(ip: string): boolean {
  const m = /^172\.(\d+)\./.exec(ip)
  if (!m) return false
  const second = Number(m[1])
  return second >= 16 && second <= 31
}

export function formatDurationMs(ms: number): string {
  const secs = Math.max(0, Math.floor(ms / 1000))
  if (secs < 60) return `${secs}s`
  const mins = Math.floor(secs / 60)
  if (mins < 60) return `${mins}m ${secs % 60}s`
  const hrs = Math.floor(mins / 60)
  if (hrs < 24) return `${hrs}h ${mins % 60}m`
  const days = Math.floor(hrs / 24)
  return `${days}d ${hrs % 24}h`
}

/** Platform-native primary modifier label for keyboard shortcut caps. */
export const IS_MAC =
  typeof navigator !== 'undefined' && /Mac|iPhone|iPad|iPod/i.test(navigator.platform || navigator.userAgent)

export const MOD_KEY = IS_MAC ? '⌘' : 'Ctrl'

/** Operational sort priority: broken/action-needed items surface at the top. */
export const WORKLOAD_STATUS_ORDER: Record<string, number> = {
  failed: 0,
  crashed: 0,
  error: 0,
  degraded: 1,
  deploying: 2,
  building: 2,
  queued: 2,
  running: 3,
  stopped: 4,
}

/** Sentence-cases raw error messages returned over Tauri IPC. */
export function sentenceCaseError(err: unknown): string {
  const raw = err instanceof Error ? err.message : String(err)
  const trimmed = raw.trim()
  if (!trimmed) return 'Request failed.'
  const first = trimmed.charAt(0)
  if (first >= 'a' && first <= 'z') {
    return first.toUpperCase() + trimmed.slice(1)
  }
  return trimmed
}

/** Unified dot class derived from `statusTone` so rail, sidebar, and server list never disagree. */
export function healthDotClass(health: ServerHealth): string {
  switch (statusTone(health)) {
    case 'ok':
      return 'bg-ok'
    case 'busy':
      return 'bg-busy'
    case 'warn':
      return 'bg-warn'
    case 'fail':
      return 'bg-fail'
    default:
      return 'bg-idle'
  }
}

export function healthLabel(health: ServerHealth): string {
  switch (health) {
    case 'tls_mismatch':
      return 'TLS mismatch'
    case 'unauthorized':
      return 'Unauthorized'
    default:
      return health
  }
}

/** Splits a colon-separated 32-byte SHA-256 fingerprint into two clean 16-byte rows. */
export function formatFingerprintRows(fp?: string | null): string[] {
  if (!fp) return ['Unavailable']
  const raw = fp.trim()
  const bytes = /^[a-f0-9]{64}$/i.test(raw) ? raw.match(/../g)! : raw.split(':').filter(Boolean)
  if (bytes.length === 32) {
    return [bytes.slice(0, 16).join(':'), bytes.slice(16).join(':')]
  }
  return [fp.trim()]
}
