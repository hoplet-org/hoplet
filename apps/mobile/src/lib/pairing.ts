export interface PairingQr {
  url?: string
  code: string
}

export const CODE_LENGTH = 8

export function cleanCode(raw: string): string {
  return raw.replace(/[^0-9a-z]/gi, '').toUpperCase().slice(0, CODE_LENGTH)
}

/** Returns the HTTPS origin, or null. Mirrors what the native core accepts. */
export function httpsUrl(raw: string): string | null {
  const text = raw.trim()
  if (!text) return null
  try {
    const url = new URL(text.includes('://') ? text : `https://${text}`)
    if (url.protocol !== 'https:' || url.username || url.password) return null
    if (url.pathname !== '/' || url.search || url.hash) return null
    return url.origin
  } catch {
    return null
  }
}

/**
 * Accepts `{"v":1,"url":"https://…","code":"…"}` and the older
 * `hoplet://pair?code=…`, which carries no address. A fingerprint inside a QR
 * code is ignored: trust is always confirmed against the probed certificate.
 */
export function parsePairingQr(content: string): PairingQr | null {
  try {
    if (content.startsWith('hoplet://pair?')) {
      const code = cleanCode(new URL(content).searchParams.get('code') ?? '')
      return code.length === CODE_LENGTH ? { code } : null
    }
    const value = JSON.parse(content) as { v?: unknown; url?: unknown; code?: unknown }
    if (value.v !== 1 || typeof value.url !== 'string' || typeof value.code !== 'string') return null
    const code = cleanCode(value.code)
    // The address is filled in as given: the form says why a non-HTTPS one is refused.
    return code.length === CODE_LENGTH ? { url: value.url, code } : null
  } catch {
    return null
  }
}
