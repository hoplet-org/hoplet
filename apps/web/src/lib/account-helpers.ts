export type AccountSection = 'security' | 'preferences'

export function safeAccountSection(value: unknown): AccountSection {
  return value === 'preferences' ? 'preferences' : 'security'
}

export function isTokenExpired(expiresAt: string | null | undefined, now = Date.now()): boolean {
  if (!expiresAt) return false
  const ms = new Date(expiresAt).getTime()
  return Number.isFinite(ms) && ms <= now
}

/**
 * Human-readable browser + OS summary from a User-Agent string.
 * Checks mobile identifiers before desktop ones because iOS User-Agents
 * include "like Mac OS X" and Android User-Agents include "Linux".
 */
export function formatSessionAgent(ua: string | null | undefined): string {
  if (!ua) return 'Browser session'

  const browser =
    ua.includes('EdgiOS/') || ua.includes('Edg/')
      ? 'Edge'
      : ua.includes('FxiOS/') || ua.includes('Firefox/')
        ? 'Firefox'
        : ua.includes('CriOS/') || ua.includes('Chrome/')
          ? 'Chrome'
          : ua.includes('Safari/')
            ? 'Safari'
            : 'Browser'

  const os = ua.includes('iPhone')
    ? 'iPhone'
    : ua.includes('iPad')
      ? 'iPad'
      : ua.includes('iPod')
        ? 'iPod'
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
