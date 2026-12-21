export interface AnsiSpan {
  text: string
  /** Standard/bright ANSI foreground palette index (0..15). */
  fgIdx?: number
  /** Standard/bright ANSI background palette index (0..15). */
  bgIdx?: number
  /** Extended 256-color or 24-bit RGB CSS color string. */
  fgCss?: string
  bgCss?: string
  bold?: boolean
  dim?: boolean
  italic?: boolean
  underline?: boolean
}

export interface ParsedAnsiLine {
  plain: string
  spans: AnsiSpan[]
}

/**
 * Theme-aware Tailwind foreground classes for ANSI 0..15 so logs stay readable
 * in both light and dark Web themes.
 */
export const ANSI_FG_CLASSES: Record<number, string> = {
  0: 'text-zinc-600 dark:text-zinc-400',
  1: 'text-red-600 dark:text-red-400',
  2: 'text-emerald-700 dark:text-emerald-400',
  3: 'text-amber-700 dark:text-amber-300',
  4: 'text-blue-600 dark:text-blue-400',
  5: 'text-purple-600 dark:text-purple-400',
  6: 'text-cyan-700 dark:text-cyan-400',
  7: 'text-zinc-800 dark:text-zinc-200',
  8: 'text-zinc-500 dark:text-zinc-400',
  9: 'text-red-500 dark:text-red-300',
  10: 'text-emerald-600 dark:text-emerald-300',
  11: 'text-amber-600 dark:text-amber-200',
  12: 'text-blue-500 dark:text-blue-300',
  13: 'text-purple-500 dark:text-purple-300',
  14: 'text-cyan-600 dark:text-cyan-300',
  15: 'text-zinc-950 dark:text-white',
}

export const ANSI_BG_CLASSES: Record<number, string> = {
  0: 'bg-zinc-900/15 dark:bg-zinc-700/40',
  1: 'bg-red-500/15 dark:bg-red-500/25',
  2: 'bg-emerald-500/15 dark:bg-emerald-500/25',
  3: 'bg-amber-500/20 dark:bg-amber-500/25',
  4: 'bg-blue-500/15 dark:bg-blue-500/25',
  5: 'bg-purple-500/15 dark:bg-purple-500/25',
  6: 'bg-cyan-500/15 dark:bg-cyan-500/25',
  7: 'bg-zinc-300/40 dark:bg-zinc-200/20',
  8: 'bg-zinc-500/20 dark:bg-zinc-600/35',
  9: 'bg-red-500/20 dark:bg-red-400/30',
  10: 'bg-emerald-500/20 dark:bg-emerald-400/30',
  11: 'bg-amber-400/25 dark:bg-amber-300/30',
  12: 'bg-blue-500/20 dark:bg-blue-400/30',
  13: 'bg-purple-500/20 dark:bg-purple-400/30',
  14: 'bg-cyan-500/20 dark:bg-cyan-400/30',
  15: 'bg-zinc-200/60 dark:bg-white/25',
}

function ansi256ToCss(code: number): string | undefined {
  if (code < 0 || code > 255) return undefined
  if (code < 16) return undefined
  if (code >= 232) {
    const gray = 8 + (code - 232) * 10
    return `rgb(${gray}, ${gray}, ${gray})`
  }
  const idx = code - 16
  const r = Math.floor(idx / 36)
  const g = Math.floor((idx % 36) / 6)
  const b = idx % 6
  const scale = (n: number) => (n === 0 ? 0 : 55 + n * 40)
  return `rgb(${scale(r)}, ${scale(g)}, ${scale(b)})`
}

function sanitizeControlChars(text: string): string {
  // Preserve printable text and tab; drop stray C0/DEL control bytes (including \r).
  let needsClean = false
  for (let i = 0; i < text.length; i++) {
    const ch = text.charCodeAt(i)
    if ((ch < 0x20 && ch !== 0x09) || ch === 0x7f) {
      needsClean = true
      break
    }
  }
  if (!needsClean) return text
  let out = ''
  for (let i = 0; i < text.length; i++) {
    const ch = text.charCodeAt(i)
    if ((ch < 0x20 && ch !== 0x09) || ch === 0x7f) continue
    out += text[i]
  }
  return out
}

interface SgrState {
  fgIdx?: number
  bgIdx?: number
  fgCss?: string
  bgCss?: string
  bold: boolean
  dim: boolean
  italic: boolean
  underline: boolean
}

function sameStyle(a: AnsiSpan, b: SgrState): boolean {
  return (
    a.fgIdx === b.fgIdx &&
    a.bgIdx === b.bgIdx &&
    a.fgCss === b.fgCss &&
    a.bgCss === b.bgCss &&
    Boolean(a.bold) === b.bold &&
    Boolean(a.dim) === b.dim &&
    Boolean(a.italic) === b.italic &&
    Boolean(a.underline) === b.underline
  )
}

function hasStyle(s: AnsiSpan): boolean {
  return (
    s.fgIdx !== undefined ||
    s.bgIdx !== undefined ||
    s.fgCss !== undefined ||
    s.bgCss !== undefined ||
    Boolean(s.bold || s.dim || s.italic || s.underline)
  )
}

function applySgr(params: string, state: SgrState) {
  if (params === '') {
    state.fgIdx = undefined
    state.bgIdx = undefined
    state.fgCss = undefined
    state.bgCss = undefined
    state.bold = false
    state.dim = false
    state.italic = false
    state.underline = false
    return
  }

  const parts = params.split(';')
  for (let p = 0; p < parts.length; p++) {
    const code = parts[p] === '' ? 0 : Number.parseInt(parts[p], 10)
    if (Number.isNaN(code)) continue

    if (code === 0) {
      state.fgIdx = undefined
      state.bgIdx = undefined
      state.fgCss = undefined
      state.bgCss = undefined
      state.bold = false
      state.dim = false
      state.italic = false
      state.underline = false
    } else if (code === 1) {
      state.bold = true
    } else if (code === 2) {
      state.dim = true
    } else if (code === 3) {
      state.italic = true
    } else if (code === 4) {
      state.underline = true
    } else if (code === 22) {
      state.bold = false
      state.dim = false
    } else if (code === 23) {
      state.italic = false
    } else if (code === 24) {
      state.underline = false
    } else if (code >= 30 && code <= 37) {
      state.fgIdx = code - 30
      state.fgCss = undefined
    } else if (code >= 90 && code <= 97) {
      state.fgIdx = code - 90 + 8
      state.fgCss = undefined
    } else if (code === 39) {
      state.fgIdx = undefined
      state.fgCss = undefined
    } else if (code >= 40 && code <= 47) {
      state.bgIdx = code - 40
      state.bgCss = undefined
    } else if (code >= 100 && code <= 107) {
      state.bgIdx = code - 100 + 8
      state.bgCss = undefined
    } else if (code === 49) {
      state.bgIdx = undefined
      state.bgCss = undefined
    } else if ((code === 38 || code === 48) && p + 1 < parts.length) {
      const isFg = code === 38
      const mode = Number.parseInt(parts[p + 1], 10)
      if (mode === 5 && p + 2 < parts.length) {
        const idx = Number.parseInt(parts[p + 2], 10)
        if (!Number.isNaN(idx) && idx >= 0 && idx <= 255) {
          if (idx < 16) {
            if (isFg) {
              state.fgIdx = idx
              state.fgCss = undefined
            } else {
              state.bgIdx = idx
              state.bgCss = undefined
            }
          } else {
            const css = ansi256ToCss(idx)
            if (isFg) {
              state.fgIdx = undefined
              state.fgCss = css
            } else {
              state.bgIdx = undefined
              state.bgCss = css
            }
          }
        }
        p += 2
      } else if (mode === 2 && p + 4 < parts.length) {
        const r = Number.parseInt(parts[p + 2], 10)
        const g = Number.parseInt(parts[p + 3], 10)
        const b = Number.parseInt(parts[p + 4], 10)
        if (
          !Number.isNaN(r) &&
          !Number.isNaN(g) &&
          !Number.isNaN(b) &&
          r >= 0 &&
          r <= 255 &&
          g >= 0 &&
          g <= 255 &&
          b >= 0 &&
          b <= 255
        ) {
          const css = `rgb(${r}, ${g}, ${b})`
          if (isFg) {
            state.fgIdx = undefined
            state.fgCss = css
          } else {
            state.bgIdx = undefined
            state.bgCss = css
          }
        }
        p += 4
      }
    }
  }
}

/**
 * Single-pass ANSI SGR parser for Web log lines.
 * Preserves plain searchable/copyable text and drops unsupported escape sequences
 * and raw control characters so they never appear literally in the DOM.
 */
export function parseAnsiLine(raw: string): ParsedAnsiLine {
  if (!raw.includes('\x1b')) {
    return { plain: sanitizeControlChars(raw), spans: [] }
  }

  const len = raw.length
  let i = 0
  let segStart = 0
  let plain = ''
  const spans: AnsiSpan[] = []
  const state: SgrState = {
    bold: false,
    dim: false,
    italic: false,
    underline: false,
  }

  const flush = (end: number) => {
    if (end <= segStart) return
    const cleaned = sanitizeControlChars(raw.slice(segStart, end))
    if (!cleaned) return
    plain += cleaned
    const last = spans[spans.length - 1]
    if (last && sameStyle(last, state)) {
      last.text += cleaned
      return
    }
    const span: AnsiSpan = { text: cleaned }
    if (state.fgIdx !== undefined) span.fgIdx = state.fgIdx
    if (state.bgIdx !== undefined) span.bgIdx = state.bgIdx
    if (state.fgCss !== undefined) span.fgCss = state.fgCss
    if (state.bgCss !== undefined) span.bgCss = state.bgCss
    if (state.bold) span.bold = true
    if (state.dim) span.dim = true
    if (state.italic) span.italic = true
    if (state.underline) span.underline = true
    spans.push(span)
  }

  while (i < len) {
    if (raw.charCodeAt(i) === 0x1b) {
      flush(i)
      i += 1
      if (i < len && raw[i] === '[') {
        // CSI sequence: ESC [ <params> <final byte 0x40..0x7e>
        i += 1
        const paramStart = i
        while (i < len) {
          const ch = raw.charCodeAt(i)
          if (ch >= 0x40 && ch <= 0x7e) break
          i += 1
        }
        if (i < len && raw[i] === 'm') {
          applySgr(raw.slice(paramStart, i), state)
        }
        if (i < len) i += 1
      } else if (i < len && raw[i] === ']') {
        // OSC sequence: ESC ] ... (BEL or ESC \)
        i += 1
        while (i < len) {
          const ch = raw.charCodeAt(i)
          if (ch === 0x07) {
            i += 1
            break
          }
          if (ch === 0x1b && i + 1 < len && raw[i + 1] === '\\') {
            i += 2
            break
          }
          i += 1
        }
      } else if (i < len) {
        // Other 2-byte ESC sequence (e.g. ESC c, ESC ( B)
        i += 1
      }
      segStart = i
    } else {
      i += 1
    }
  }

  flush(len)

  if (!spans.some(hasStyle)) {
    return { plain, spans: [] }
  }
  return { plain, spans }
}

export function stripAnsi(raw: string): string {
  return parseAnsiLine(raw).plain
}
