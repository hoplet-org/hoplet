import { ArrowDownToLine, History, Search, WrapText, X } from 'lucide-react'
import {
  memo,
  useCallback,
  useEffect,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  type CSSProperties,
  type ReactNode,
} from 'react'
import { CopyButton } from '@/components/app/copy-button'
import { Input } from '@hoplet/ui/input'
import { Tooltip } from '@hoplet/ui/tooltip'
import { Button } from '@/components/ui/button'
import { Spinner } from '@/components/ui/spinner'
import type { DisplayLogLine } from '@/hooks/use-log-stream'
import {
  ANSI_BG_CLASSES,
  ANSI_FG_CLASSES,
  clampAnsiForeground,
  parseAnsiLine,
  type ParsedAnsiLine,
} from '@/lib/ansi'
import { logTime } from '@/lib/format'
import { usePreferences, type HourCycleMode, type TimeZoneMode } from '@/lib/preferences'
import { useTheme } from '@/lib/theme'
import { cn } from '@hoplet/ui/lib/utils'

/** How close to the bottom still counts as "following". */
const STICKY_PX = 32
const OVERSCAN = 20

const ansiCache = new WeakMap<DisplayLogLine, ParsedAnsiLine>()

function getParsedAnsi(line: DisplayLogLine): ParsedAnsiLine {
  let cached = ansiCache.get(line)
  if (!cached) {
    cached = parseAnsiLine(line.line)
    ansiCache.set(line, cached)
  }
  return cached
}

function lineKey(line: DisplayLogLine, index: number): string {
  return line._key ?? `seq:${line.seq}:${index}`
}

function renderAnsiContent(parsed: ParsedAnsiLine, isDark: boolean) {
  if (parsed.spans.length === 0) return parsed.plain
  return parsed.spans.map((span, idx) => {
    const fgCss = span.fgCss ? clampAnsiForeground(span.fgCss, isDark) : undefined
    const style: CSSProperties | undefined =
      fgCss || span.bgCss
        ? {
            color: fgCss,
            backgroundColor: span.bgCss,
          }
        : undefined
    return (
      <span
        key={idx}
        style={style}
        className={cn(
          span.fgIdx !== undefined && ANSI_FG_CLASSES[span.fgIdx],
          span.bgIdx !== undefined && ANSI_BG_CLASSES[span.bgIdx],
          span.bold && 'font-semibold',
          span.dim && 'opacity-65',
          span.italic && 'italic',
          span.underline && 'underline',
        )}
      >
        {span.text}
      </span>
    )
  })
}

const LogRow = memo(function LogRow({
  line,
  parsed,
  isDark,
  wrap,
  timeZone,
  hourCycle,
  top,
  minHeight,
  onMeasure,
  rowId,
}: {
  line: DisplayLogLine
  parsed: ParsedAnsiLine
  isDark: boolean
  wrap: boolean
  timeZone: TimeZoneMode
  hourCycle: HourCycleMode
  top: number
  minHeight: number
  onMeasure?: (id: string, height: number) => void
  rowId: string
}) {
  const refCallback = useCallback(
    (node: HTMLDivElement | null) => {
      if (!node || !onMeasure) return
      const h = node.getBoundingClientRect().height
      if (h > 0) onMeasure(rowId, Math.ceil(h))
    },
    [onMeasure, rowId],
  )

  const isSystem = Boolean(line._synthetic || line.stream === 'system')

  return (
    <div
      ref={wrap ? refCallback : undefined}
      style={{
        position: 'absolute',
        top: 0,
        left: 0,
        transform: `translateY(${top}px)`,
        minHeight: `${minHeight}px`,
        minWidth: '100%',
      }}
      className={cn(
        'flex gap-3 border-l-2 border-transparent px-3 hover:bg-hover',
        wrap ? 'w-full' : 'w-max',
        line.stream === 'stderr' && 'border-l-fail/55 bg-fail/[0.035]',
        line.stream === 'deploy' && 'border-l-busy/55',
        isSystem && 'border-l-warn/70 bg-warn/[0.07] font-sans text-caption text-muted-foreground italic',
      )}
    >
      <time className="shrink-0 font-mono text-muted-foreground select-none">
        {logTime(line.ts, timeZone, hourCycle)}
      </time>
      <span
        className={cn(
          'min-w-0',
          wrap ? 'flex-1 break-words whitespace-pre-wrap' : 'pr-3 whitespace-pre',
          line.stream === 'stderr' && 'text-foreground/95',
          line.stream === 'deploy' && 'text-busy',
          isSystem && 'text-foreground/85 not-italic',
        )}
      >
        {isSystem ? parsed.plain : renderAnsiContent(parsed, isDark)}
      </span>
    </div>
  )
})

function findStartIndex(offsets: Float64Array, count: number, scrollTop: number): number {
  let lo = 0
  let hi = count - 1
  while (lo <= hi) {
    const mid = (lo + hi) >>> 1
    if (offsets[mid] <= scrollTop) {
      lo = mid + 1
    } else {
      hi = mid - 1
    }
  }
  return Math.max(0, lo - 1)
}

export interface ServerSearchState {
  query: string
  matchedTotal: number
  totalLines: number
  truncated: boolean
  onClear: () => void
}

/**
 * A virtualized, ANSI-aware terminal-style log pane. Follows new output while
 * the reader is at the bottom and stops the moment they scroll up.
 */
export function LogViewer({
  lines,
  status,
  empty,
  className,
  earlierCount = 0,
  totalLines,
  onLoadEarlier,
  loadingEarlier = false,
  onSearchAll,
  onFilterChange,
  searchingAll = false,
  serverSearch = null,
  notice,
}: {
  lines: DisplayLogLine[]
  /** Shown at the left of the toolbar, e.g. a live indicator. */
  status?: ReactNode
  /** Shown when there are no lines. */
  empty?: ReactNode
  className?: string
  /** Number of earlier lines trimmed or not yet fetched before `lines[0]`. */
  earlierCount?: number
  /** Known total persisted/received lines across the full log. */
  totalLines?: number
  /** Load an earlier page of persisted lines. */
  onLoadEarlier?: () => void
  loadingEarlier?: boolean
  /** Run a full-log server search when earlier lines are not retained in memory. */
  onFilterChange?: () => void
  onSearchAll?: (query: string) => void
  searchingAll?: boolean
  /** Active server search state when displaying full-log search results. */
  serverSearch?: ServerSearchState | null
  /** Optional status/error banner shown below the toolbar. */
  notice?: ReactNode
}) {
  const pane = useRef<HTMLDivElement>(null)
  const following = useRef(true)
  const { prefs, updatePrefs } = usePreferences()
  const { resolved } = useTheme()
  const isDark = resolved === 'dark'
  const [atBottom, setAtBottom] = useState(true)
  const [filter, setFilter] = useState('')
  const [scrollTop, setScrollTop] = useState(0)
  const [viewportHeight, setViewportHeight] = useState(480)
  const [measuredState, setMeasuredState] = useState<{
    scope: string
    heights: Map<string, number>
  }>(() => ({ scope: '', heights: new Map() }))

  const wrap = prefs.logWrap
  const fontSize = prefs.logFontSize
  const rowHeight = Math.round(fontSize * 1.45)
  const measureScope = `${fontSize}:${wrap}`

  const handleMeasure = useCallback(
    (id: string, height: number) => {
      setMeasuredState((prev) => {
        const base = prev.scope === measureScope ? prev.heights : new Map<string, number>()
        if (base.get(id) === height) return prev
        const next = new Map(base)
        // Bound measurements even when a wrapped runtime stream runs all day.
        if (next.size >= 10000) next.delete(next.keys().next().value!)
        next.set(id, height)
        return { scope: measureScope, heights: next }
      })
    },
    [measureScope],
  )

  const realLinesCount = useMemo(() => {
    let count = 0
    for (let i = 0; i < lines.length; i++) {
      if (!lines[i]._synthetic) count += 1
    }
    return count
  }, [lines])

  const firstRealSeq = useMemo(() => {
    for (let i = 0; i < lines.length; i++) {
      if (!lines[i]._synthetic && lines[i].seq > 0) return lines[i].seq
    }
    return null
  }, [lines])

  const lastRealSeq = useMemo(() => {
    for (let i = lines.length - 1; i >= 0; i--) {
      if (!lines[i]._synthetic && lines[i].seq > 0) return lines[i].seq
    }
    return null
  }, [lines])

  const hasEarlier = earlierCount > 0 || (totalLines !== undefined && totalLines > realLinesCount)
  const effectiveTotal = Math.max(totalLines ?? 0, realLinesCount + earlierCount)
  const effectiveEarlier = Math.max(earlierCount, effectiveTotal - realLinesCount)

  const visible = useMemo(() => {
    if (serverSearch) return lines
    const q = filter.trim().toLowerCase()
    if (!q) return lines
    return lines.filter((l) => getParsedAnsi(l).plain.toLowerCase().includes(q))
  }, [lines, filter, serverSearch])

  // Compute row offsets and total virtual height.
  const layout = useMemo(() => {
    const count = visible.length
    if (!wrap) {
      return {
        offsets: null as Float64Array | null,
        totalHeight: count * rowHeight,
      }
    }
    const offsets = new Float64Array(count)
    let y = 0
    const heights = measuredState.scope === measureScope ? measuredState.heights : null
    for (let i = 0; i < count; i++) {
      offsets[i] = y
      const key = lineKey(visible[i], i)
      y += heights?.get(key) ?? rowHeight
    }
    return {
      offsets,
      totalHeight: y,
    }
  }, [visible, wrap, rowHeight, measuredState, measureScope])

  // Track previous head key & totalHeight so prepending earlier lines preserves scroll position.
  const prevHeadRef = useRef<{ key: string | null; count: number; totalHeight: number }>({
    key: null,
    count: 0,
    totalHeight: 0,
  })

  useLayoutEffect(() => {
    const el = pane.current
    const headKey = visible.length > 0 ? lineKey(visible[0], 0) : null
    const prev = prevHeadRef.current

    if (el) {
      if (following.current) {
        el.scrollTop = el.scrollHeight
        setScrollTop(el.scrollTop)
      } else if (
        prev.key !== null &&
        headKey !== null &&
        headKey !== prev.key &&
        visible.length > prev.count &&
        layout.totalHeight > prev.totalHeight
      ) {
        // Earlier lines were prepended above the current viewport; shift scrollTop down to stay anchored.
        const delta = layout.totalHeight - prev.totalHeight
        el.scrollTop += delta
        setScrollTop(el.scrollTop)
      }
    }

    prevHeadRef.current = {
      key: headKey,
      count: visible.length,
      totalHeight: layout.totalHeight,
    }
  }, [visible, wrap, layout.totalHeight])

  useEffect(() => {
    const el = pane.current
    if (!el) return
    const updateSize = () => {
      if (el.clientHeight > 0) setViewportHeight(el.clientHeight)
    }
    updateSize()
    const observer = typeof ResizeObserver !== 'undefined' ? new ResizeObserver(updateSize) : null
    observer?.observe(el)

    const onScroll = () => {
      const nextTop = el.scrollTop
      setScrollTop(nextTop)
      const bottom = el.scrollHeight - nextTop - el.clientHeight <= STICKY_PX
      following.current = bottom
      setAtBottom(bottom)
    }
    el.addEventListener('scroll', onScroll, { passive: true })
    return () => {
      observer?.disconnect()
      el.removeEventListener('scroll', onScroll)
    }
  }, [])

  function jumpToEnd() {
    const el = pane.current
    if (!el) return
    following.current = true
    el.scrollTop = el.scrollHeight
    setScrollTop(el.scrollTop)
    setAtBottom(true)
  }

  const getCopyText = useCallback(
    () =>
      visible
        .filter((l) => !l._synthetic)
        .map((l) => getParsedAnsi(l).plain)
        .join('\n'),
    [visible],
  )

  const visibleRealCount = useMemo(() => {
    let count = 0
    for (let i = 0; i < visible.length; i++) {
      if (!visible[i]._synthetic) count += 1
    }
    return count
  }, [visible])

  // Compute virtualized slice bounds.
  const { startIdx, endIdx } = useMemo(() => {
    const count = visible.length
    if (count === 0) return { startIdx: 0, endIdx: -1 }
    const pad = 8 // py-2 top padding
    const effectiveTop = Math.max(0, scrollTop - pad)
    const effectiveBottom = effectiveTop + viewportHeight

    if (!layout.offsets) {
      const first = Math.max(0, Math.floor(effectiveTop / rowHeight) - OVERSCAN)
      const last = Math.min(count - 1, Math.ceil(effectiveBottom / rowHeight) + OVERSCAN)
      return { startIdx: first, endIdx: last }
    }

    const first = Math.max(0, findStartIndex(layout.offsets, count, effectiveTop) - OVERSCAN)
    let last = findStartIndex(layout.offsets, count, effectiveBottom) + OVERSCAN
    if (last >= count) last = count - 1
    return { startIdx: first, endIdx: last }
  }, [visible.length, scrollTop, viewportHeight, layout.offsets, rowHeight])

  const renderedSlice = useMemo(() => {
    if (endIdx < startIdx) return []
    const items: { index: number; line: DisplayLogLine; key: string; top: number }[] = []
    for (let i = startIdx; i <= endIdx; i++) {
      const line = visible[i]
      items.push({
        index: i,
        line,
        key: lineKey(line, i),
        top: layout.offsets ? layout.offsets[i] : i * rowHeight,
      })
    }
    return items
  }, [startIdx, endIdx, visible, layout.offsets, rowHeight])

  const trimmedQuery = filter.trim()
  const copyLabel = serverSearch
    ? `Copy ${visibleRealCount.toLocaleString()} search matches`
    : trimmedQuery
      ? `Copy ${visibleRealCount.toLocaleString()} matching lines`
      : hasEarlier
        ? `Copy ${visibleRealCount.toLocaleString()} retained lines`
        : 'Copy all lines'

  const rangeDetail =
    firstRealSeq !== null && lastRealSeq !== null
      ? `lines ${firstRealSeq.toLocaleString()}–${lastRealSeq.toLocaleString()}`
      : null

  return (
    <div
      className={cn(
        'relative flex min-h-0 flex-col overflow-hidden rounded-xl border border-border/80 bg-surface',
        className,
      )}
    >
      <div className="flex min-h-10 shrink-0 flex-wrap items-center gap-2 border-b border-border/80 bg-card px-3 py-1.5">
        <div className="mr-auto shrink-0 whitespace-nowrap text-body text-muted-foreground">{status}</div>
        <div className="relative order-last w-full sm:order-none sm:w-56">
          <Search className="pointer-events-none absolute top-1/2 left-2.5 size-3.5 -translate-y-1/2 text-muted-foreground" />
          <Input
            size="compact"
            value={filter}
            onChange={(e) => {
              onFilterChange?.()
              setFilter(e.target.value)
              if (serverSearch && e.target.value.trim() !== serverSearch.query) {
                serverSearch.onClear()
              }
            }}
            onKeyDown={(e) => {
              if (e.key === 'Enter' && trimmedQuery && onSearchAll && hasEarlier) {
                e.preventDefault()
                onSearchAll(trimmedQuery)
              }
            }}
            placeholder={hasEarlier && onSearchAll ? 'Filter logs (Enter: full log)' : 'Filter logs'}
            aria-label="Filter log output"
            className="pl-7 pr-7 text-caption"
          />
          {filter ? (
            <button
              type="button"
              onClick={() => {
                onFilterChange?.()
                setFilter('')
                if (serverSearch) serverSearch.onClear()
              }}
              aria-label="Clear log filter"
              className="absolute top-1/2 right-2 -translate-y-1/2 text-muted-foreground hover:text-foreground"
            >
              <X className="size-3.5" />
            </button>
          ) : null}
        </div>
        <span
          className="hidden shrink-0 whitespace-nowrap text-caption text-muted-foreground tabular-nums sm:inline"
          title={rangeDetail ? `Retained ${rangeDetail}` : undefined}
        >
          {serverSearch ? (
            <>
              {visibleRealCount.toLocaleString()} / {serverSearch.matchedTotal.toLocaleString()} matches
            </>
          ) : trimmedQuery ? (
            hasEarlier ? (
              <>
                {visibleRealCount.toLocaleString()} / {realLinesCount.toLocaleString()} retained (of{' '}
                {effectiveTotal.toLocaleString()})
              </>
            ) : (
              <>
                {visibleRealCount.toLocaleString()} / {realLinesCount.toLocaleString()}{' '}
                {realLinesCount === 1 ? 'line' : 'lines'}
              </>
            )
          ) : hasEarlier ? (
            <>
              Showing {realLinesCount.toLocaleString()} of {effectiveTotal.toLocaleString()} lines
            </>
          ) : (
            <>
              {realLinesCount.toLocaleString()} {realLinesCount === 1 ? 'line' : 'lines'}
            </>
          )}
        </span>
        <Tooltip content={wrap ? 'Disable line wrap' : 'Wrap long lines'}>
          <Button
            variant="ghost"
            size="icon-sm"
            aria-label={wrap ? 'Turn off line wrapping' : 'Wrap long lines'}
            aria-pressed={wrap}
            onClick={() => updatePrefs({ logWrap: !wrap })}
            className={wrap ? 'text-foreground' : 'text-muted-foreground'}
          >
            <WrapText />
          </Button>
        </Tooltip>
        <CopyButton getValue={getCopyText} label={copyLabel} />
      </div>

      {notice}

      {serverSearch ? (
        <div
          role="status"
          className="flex shrink-0 flex-wrap items-center justify-between gap-2 border-b border-primary/25 bg-primary/10 px-3 py-1 text-caption text-foreground"
        >
          <span className="tabular-nums">
            Full-log search for <code className="rounded bg-surface px-1 py-0.5 font-mono">{serverSearch.query}</code>:{' '}
            <strong>{serverSearch.matchedTotal.toLocaleString()}</strong>{' '}
            {serverSearch.matchedTotal === 1 ? 'match' : 'matches'} across{' '}
            {serverSearch.totalLines.toLocaleString()} lines
            {serverSearch.truncated ? ` (showing first ${visibleRealCount.toLocaleString()})` : ''}.
          </span>
          <Button type="button" size="xs" variant="ghost" onClick={serverSearch.onClear}>
            Back to stream
          </Button>
        </div>
      ) : hasEarlier ? (
        <div
          role="status"
          className="flex shrink-0 flex-wrap items-center justify-between gap-2 border-b border-border/80 bg-card/70 px-3 py-1 text-caption text-muted-foreground"
        >
          <span className="tabular-nums">
            {effectiveEarlier.toLocaleString()} earlier {effectiveEarlier === 1 ? 'line' : 'lines'} not loaded
            {rangeDetail ? ` (retained ${rangeDetail})` : ''}.
          </span>
          <div className="flex items-center gap-1.5">
            {onSearchAll && trimmedQuery ? (
              <Button
                type="button"
                size="xs"
                variant="outline"
                disabled={searchingAll}
                onClick={() => onSearchAll(trimmedQuery)}
              >
                {searchingAll ? <Spinner data-icon="inline-start" /> : <Search data-icon="inline-start" />}
                Search all {effectiveTotal.toLocaleString()} lines
              </Button>
            ) : null}
            {onLoadEarlier ? (
              <Button
                type="button"
                size="xs"
                variant="outline"
                disabled={loadingEarlier}
                onClick={onLoadEarlier}
              >
                {loadingEarlier ? <Spinner data-icon="inline-start" /> : <History data-icon="inline-start" />}
                Load earlier
              </Button>
            ) : null}
          </div>
        </div>
      ) : null}

      <div
        ref={pane}
        role="log"
        aria-label="Log output"
        tabIndex={0}
        style={{ fontSize: `${fontSize}px`, lineHeight: `${rowHeight}px` }}
        className="min-h-0 flex-1 overflow-auto py-2 font-mono outline-none focus-visible:ring-2 focus-visible:ring-ring/50 focus-visible:ring-inset"
      >
        {visible.length === 0 ? (
          <div className="flex flex-wrap items-center gap-3 px-3 font-sans text-body text-muted-foreground">
            <span>
              {serverSearch
                ? `No lines matched "${serverSearch.query}" across ${serverSearch.totalLines.toLocaleString()} lines.`
                : trimmedQuery
                  ? hasEarlier
                    ? `No matches in the ${realLinesCount.toLocaleString()} retained lines.`
                    : 'No log lines match that filter.'
                  : (empty ?? 'No output yet.')}
            </span>
          </div>
        ) : (
          <div
            style={{
              height: `${layout.totalHeight}px`,
              position: 'relative',
              minWidth: '100%',
            }}
            className={wrap ? 'w-full' : 'w-max'}
          >
            {renderedSlice.map(({ line, key, top }) => (
              <LogRow
                key={key}
                rowId={key}
                line={line}
                parsed={getParsedAnsi(line)}
                isDark={isDark}
                wrap={wrap}
                timeZone={prefs.timeZone}
                hourCycle={prefs.hourCycle}
                top={top}
                minHeight={rowHeight}
                onMeasure={wrap ? handleMeasure : undefined}
              />
            ))}
          </div>
        )}
      </div>

      {atBottom ? null : (
        <Button size="sm" variant="secondary" onClick={jumpToEnd} className="absolute right-4 bottom-3 shadow-sm">
          <ArrowDownToLine data-icon="inline-start" />
          Latest
        </Button>
      )}
    </div>
  )
}
