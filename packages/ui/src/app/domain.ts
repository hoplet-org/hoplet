export type DomainTlsMode = 'auto' | 'internal' | 'tailscale' | 'off'
export type DomainAccessMode = 'public' | 'lan' | 'tailscale' | 'local'

export const TLS_LABEL: Record<DomainTlsMode, string> = {
  auto: 'Automatic',
  internal: 'Private CA',
  tailscale: 'Tailscale',
  off: 'Off',
}

export const TLS_HINT: Record<DomainTlsMode, string> = {
  auto: 'Public certificate via Let’s Encrypt. Point DNS at this server first.',
  internal: 'Signed by Hoplet’s built-in CA for private networks.',
  tailscale: 'Trusted HTTPS certificate for this machine’s .ts.net name.',
  off: 'Plain HTTP without TLS.',
}

export const ACCESS_LABEL: Record<DomainAccessMode, string> = {
  public: 'Anyone',
  lan: 'Local network',
  tailscale: 'Tailnet',
  local: 'Loopback only',
}

export const TLS_KEYS: DomainTlsMode[] = ['auto', 'internal', 'tailscale', 'off']
export const ACCESS_KEYS: DomainAccessMode[] = ['public', 'lan', 'tailscale', 'local']

export interface SleepOption {
  value: string
  label: string
}

export const SLEEP_OPTIONS: SleepOption[] = [
  { value: '0', label: 'Never sleep' },
  { value: '300', label: 'After 5m idle' },
  { value: '600', label: 'After 10m idle' },
  { value: '900', label: 'After 15m idle' },
  { value: '1800', label: 'After 30m idle' },
  { value: '3600', label: 'After 1h idle' },
]

export function formatSleepDuration(secs: number): string {
  if (secs <= 0 || !Number.isFinite(secs)) return 'Never sleep'
  if (secs % 3600 === 0) return `After ${secs / 3600}h idle`
  if (secs % 60 === 0) return `After ${secs / 60}m idle`
  if (secs > 60) {
    const mins = Math.floor(secs / 60)
    const rem = secs % 60
    return `After ${mins}m ${rem}s idle`
  }
  return `After ${secs}s idle`
}

/**
 * Returns preset sleep options plus a formatted custom entry when `currentSecs`
 * is a non-zero duration outside the preset list (e.g. from `hoplet.toml`).
 */
export function sleepOptionsFor(currentSecs: string | number | null | undefined): SleepOption[] {
  const num = typeof currentSecs === 'string' ? Number(currentSecs) : (currentSecs ?? 0)
  if (!Number.isFinite(num) || num <= 0) return SLEEP_OPTIONS
  const key = String(Math.round(num))
  if (SLEEP_OPTIONS.some((o) => o.value === key)) return SLEEP_OPTIONS
  const custom: SleepOption = { value: key, label: formatSleepDuration(Math.round(num)) }
  const out = [...SLEEP_OPTIONS, custom]
  out.sort((a, b) => Number(a.value) - Number(b.value))
  return out
}

export function normalizeSleepValue(currentSecs: string | number | null | undefined): string {
  const num = typeof currentSecs === 'string' ? Number(currentSecs) : (currentSecs ?? 0)
  if (!Number.isFinite(num) || num <= 0) return '0'
  return String(Math.round(num))
}
