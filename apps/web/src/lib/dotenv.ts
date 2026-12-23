/**
 * Quote-aware `.env` parser, diff engine, and formatter matching `hoplet-config/src/dotenv.rs`.
 */

export interface ParsedDotenvEntry {
  key: string
  value: string
  isSecret: boolean
}

export type DotenvDiffKind = 'added' | 'changed' | 'secret_overwrite' | 'unchanged' | 'server_only'

export interface DotenvDiffItem {
  key: string
  kind: DotenvDiffKind
  currentValue?: string | null
  currentIsSecret: boolean
  incomingPreview: string
  incomingIsSecret: boolean
  incomingValue: string
}

export interface DotenvDiffPreview {
  items: DotenvDiffItem[]
  added: number
  changed: number
  secretOverwrites: number
  unchanged: number
  serverOnly: number
  skippedLines: number
}

const ENV_KEY_RE = /^[A-Za-z_][A-Za-z0-9_]{0,127}$/

const SECRET_KEYWORDS = [
  'SECRET',
  'PASSWORD',
  'PASSWD',
  'TOKEN',
  'API_KEY',
  'APIKEY',
  'PRIVATE_KEY',
  'PRIV_KEY',
  'ACCESS_KEY',
  'DATABASE_URL',
  'REDIS_URL',
  'MONGO_URL',
  'DSN',
  'AUTH',
  'SIGNING',
  'CREDENTIAL',
  'CERT',
  'JWT',
  'WEBHOOK',
  'STRIPE',
  'OPENAI',
  'ANTHROPIC',
  'AWS_',
]

export function isValidEnvKey(key: string): boolean {
  return ENV_KEY_RE.test(key)
}

export function looksLikeSecret(key: string, value = ''): boolean {
  const upper = key.toUpperCase()
  if (
    SECRET_KEYWORDS.some((kw) => upper.includes(kw)) ||
    upper.endsWith('_KEY') ||
    upper.endsWith('_PASS') ||
    upper.endsWith('_PWD')
  ) {
    return true
  }
  if (
    value.includes('-----BEGIN ') ||
    value.startsWith('sk-') ||
    value.startsWith('sk_live_') ||
    value.startsWith('sk_test_') ||
    value.startsWith('ghp_') ||
    value.startsWith('gho_') ||
    value.startsWith('glpat-') ||
    value.startsWith('xoxb-') ||
    value.startsWith('hoplet_')
  ) {
    return true
  }
  return false
}

export function maskEnvPreview(value: string): string {
  return value.length === 0 ? '(empty)' : '••••••••'
}

export function parseDotenv(raw: string): { entries: ParsedDotenvEntry[]; skippedLines: number } {
  const src = raw.startsWith('\uFEFF') ? raw.slice(1) : raw
  const len = src.length
  let pos = 0
  let skippedLines = 0
  const map = new Map<string, string>()

  const skipHws = () => {
    while (pos < len && (src[pos] === ' ' || src[pos] === '\t')) pos++
  }

  const skipToNextLine = () => {
    while (pos < len) {
      const ch = src[pos++]
      if (ch === '\n') break
    }
  }

  const skipBlankAndComments = () => {
    while (pos < len) {
      skipHws()
      if (pos >= len) break
      const ch = src[pos]
      if (ch === '\r') {
        pos++
        if (pos < len && src[pos] === '\n') pos++
      } else if (ch === '\n') {
        pos++
      } else if (ch === '#') {
        skipToNextLine()
      } else {
        break
      }
    }
  }

  while (pos < len) {
    skipBlankAndComments()
    if (pos >= len) break

    skipHws()
    if (
      src.startsWith('export', pos) &&
      (src[pos + 6] === ' ' || src[pos + 6] === '\t')
    ) {
      pos += 6
      skipHws()
    }

    const keyStart = pos
    let eqPos = -1
    while (pos < len) {
      const ch = src[pos]
      if (ch === '=') {
        eqPos = pos
        break
      }
      if (ch === '\n' || ch === '\r') break
      pos++
    }

    if (eqPos === -1) {
      skippedLines++
      skipToNextLine()
      continue
    }

    const key = src.slice(keyStart, eqPos).trim()
    pos = eqPos + 1
    skipHws()

    let value = ''
    let ok = true

    if (pos < len && src[pos] === '"') {
      pos++
      let closed = false
      while (pos < len) {
        const ch = src[pos++]
        if (ch === '\\' && pos < len) {
          const next = src[pos++]
          if (next === 'n') value += '\n'
          else if (next === 'r') value += '\r'
          else if (next === 't') value += '\t'
          else if (next === '"') value += '"'
          else if (next === '\\') value += '\\'
          else value += `\\${next}`
        } else if (ch === '"') {
          closed = true
          break
        } else if (ch === '\r' && src[pos] === '\n') {
          // normalize CRLF
        } else {
          value += ch
        }
      }
      if (!closed) {
        ok = false
      } else {
        skipHws()
        if (pos < len && src[pos] === '#') {
          skipToNextLine()
        } else if (pos < len && (src[pos] === '\n' || src[pos] === '\r')) {
          if (src[pos] === '\r') pos++
          if (pos < len && src[pos] === '\n') pos++
        } else if (pos < len) {
          ok = false
          skipToNextLine()
        }
      }
    } else if (pos < len && src[pos] === "'") {
      pos++
      let closed = false
      while (pos < len) {
        const ch = src[pos++]
        if (ch === "'") {
          closed = true
          break
        } else if (ch === '\r' && src[pos] === '\n') {
          // normalize CRLF
        } else {
          value += ch
        }
      }
      if (!closed) {
        ok = false
      } else {
        skipHws()
        if (pos < len && src[pos] === '#') {
          skipToNextLine()
        } else if (pos < len && (src[pos] === '\n' || src[pos] === '\r')) {
          if (src[pos] === '\r') pos++
          if (pos < len && src[pos] === '\n') pos++
        } else if (pos < len) {
          ok = false
          skipToNextLine()
        }
      }
    } else {
      const valStart = pos
      while (pos < len && src[pos] !== '\n' && src[pos] !== '\r') pos++
      let rawVal = src.slice(valStart, pos)
      if (pos < len && src[pos] === '\r') pos++
      if (pos < len && src[pos] === '\n') pos++
      for (let i = 0; i < rawVal.length; i++) {
        if (rawVal[i] === '#' && (i === 0 || rawVal[i - 1] === ' ' || rawVal[i - 1] === '\t')) {
          rawVal = rawVal.slice(0, i)
          break
        }
      }
      value = rawVal.trim()
    }

    if (!ok || !isValidEnvKey(key)) {
      skippedLines++
      continue
    }
    map.set(key, value)
  }

  const entries: ParsedDotenvEntry[] = Array.from(map.entries())
    .sort(([a], [b]) => a.localeCompare(b))
    .map(([key, value]) => ({
      key,
      value,
      isSecret: looksLikeSecret(key, value),
    }))

  return { entries, skippedLines }
}

export function diffDotenv(
  content: string,
  current: Array<{ key: string; value?: string | null; is_secret: boolean }>,
): DotenvDiffPreview {
  const { entries, skippedLines } = parseDotenv(content)
  const existing = new Map(current.map((v) => [v.key, v]))
  const incomingKeys = new Set(entries.map((e) => e.key))

  const items: DotenvDiffItem[] = []
  let added = 0
  let changed = 0
  let secretOverwrites = 0
  let unchanged = 0
  let serverOnly = 0

  for (const entry of entries) {
    const cur = existing.get(entry.key)
    if (!cur) {
      added++
      items.push({
        key: entry.key,
        kind: 'added',
        currentValue: null,
        currentIsSecret: false,
        incomingPreview: entry.isSecret ? maskEnvPreview(entry.value) : entry.value,
        incomingIsSecret: entry.isSecret,
        incomingValue: entry.value,
      })
    } else if (cur.is_secret) {
      secretOverwrites++
      items.push({
        key: entry.key,
        kind: 'secret_overwrite',
        currentValue: null,
        currentIsSecret: true,
        incomingPreview: maskEnvPreview(entry.value),
        incomingIsSecret: true,
        incomingValue: entry.value,
      })
    } else if ((cur.value ?? '') === entry.value) {
      unchanged++
      items.push({
        key: entry.key,
        kind: 'unchanged',
        currentValue: cur.value ?? '',
        currentIsSecret: false,
        incomingPreview: entry.value,
        incomingIsSecret: false,
        incomingValue: entry.value,
      })
    } else {
      changed++
      items.push({
        key: entry.key,
        kind: 'changed',
        currentValue: cur.value ?? '',
        currentIsSecret: false,
        incomingPreview: entry.isSecret ? maskEnvPreview(entry.value) : entry.value,
        incomingIsSecret: entry.isSecret,
        incomingValue: entry.value,
      })
    }
  }

  for (const cur of current) {
    if (!incomingKeys.has(cur.key)) {
      serverOnly++
      items.push({
        key: cur.key,
        kind: 'server_only',
        currentValue: cur.is_secret ? null : (cur.value ?? ''),
        currentIsSecret: cur.is_secret,
        incomingPreview: cur.is_secret ? '•••••••• (server only)' : (cur.value ?? ''),
        incomingIsSecret: cur.is_secret,
        incomingValue: '',
      })
    }
  }

  return {
    items,
    added,
    changed,
    secretOverwrites,
    unchanged,
    serverOnly,
    skippedLines,
  }
}

export function quoteDotenvValue(val: string): string {
  const needsQuotes = val.length === 0 || /[\s\r\n#"'$\\]/.test(val)
  if (!needsQuotes) return val
  const escaped = val
    .replace(/\\/g, '\\\\')
    .replace(/"/g, '\\"')
    .replace(/\n/g, '\\n')
    .replace(/\r/g, '\\r')
  return `"${escaped}"`
}

export function formatDotenv(
  vars: Array<{ key: string; value?: string | null; is_secret: boolean }>,
  revealed: Record<string, string> = {},
): string {
  return vars
    .map((v) => {
      const val = v.is_secret ? revealed[v.key] : (v.value ?? '')
      if (val === undefined) {
        return `# ${v.key}=<secret> (reveal before export to include)`
      }
      return `${v.key}=${quoteDotenvValue(val)}`
    })
    .join('\n')
    .concat(vars.length ? '\n' : '')
}
