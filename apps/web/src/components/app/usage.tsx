import { useQuery } from '@tanstack/react-query'
import { LineChart, Table2 } from 'lucide-react'
import { useId, useMemo, useState, type KeyboardEvent, type PointerEvent, type ReactNode } from 'react'

import { metricsQuery, type MetricRange, type MetricTarget } from '@/api/queries'
import type { Schemas } from '@/api/client'
import { Panel } from '@rig/ui/app/page'
import { Tabs, TabsItem } from '@rig/ui/tabs'
import { Tooltip } from '@rig/ui/tooltip'
import { Button } from '@/components/ui/button'
import { Skeleton } from '@/components/ui/skeleton'
import { bytes, fullDateWithSeconds, metricTime, spansMultipleDays } from '@/lib/format'
import { formatStepSeconds, niceCeiling } from '@/lib/monitoring'
import { usePreferences, type HourCycleMode, type TimeZoneMode } from '@/lib/preferences'

type Point = Schemas['MetricPoint']

const RANGES: { value: MetricRange; label: string; name: string }[] = [
  { value: '1h', label: '1h', name: 'Last hour' },
  { value: '6h', label: '6h', name: 'Last 6 hours' },
  { value: '24h', label: '24h', name: 'Last 24 hours' },
]
/** Every range covers roughly this many intervals. */
const INTERVALS = 120
const W = 600
const H = 96

const SAMPLE_BATCH = 30
const cpu = (n: number) => `${n >= 10 ? n.toFixed(0) : n.toFixed(1)}%`
const cpuTick = (n: number) => (n === 0 ? '0%' : `${Number.isInteger(n) ? n : n.toFixed(1)}%`.replace(/\.0%$/, '%'))
const bytesTick = (n: number) => (n <= 0 ? '0' : bytes(Math.round(n)).replace(/\.0 /, ' '))
const rate = (n: number) => `${bytes(Math.round(n))}/s`
const rateTick = (n: number) => (n <= 0 ? '0' : `${bytesTick(n)}/s`)

/**
 * A lightweight area chart drawn as one SVG path: no chart library, no layout
 * work beyond the browser scaling the viewBox. HTML scale labels and hover dot
 * sit outside the stretched SVG so text and circles never distort.
 */
function Chart({
  label,
  unit,
  points,
  step,
  value,
  format,
  formatTick,
  scaleKind,
  ceiling,
  scaleNote,
  emptyMessage,
  color,
  timeZone,
  hourCycle,
  includeSeconds,
  includeDate,
  footer,
}: {
  label: string
  unit?: string
  points: Point[]
  step: number
  value: (p: Point) => number
  format: (n: number) => string
  formatTick: (n: number) => string
  scaleKind: 'percent' | 'bytes'
  /** Fixed top of the scale. Without it the chart uses a clean auto-scale. */
  ceiling?: number
  /** Concise note shown next to the scale peak (e.g., "fixed" or "auto"). */
  scaleNote?: string
  /** Shown when there are not yet enough samples to plot this metric. */
  emptyMessage?: string
  color: string
  timeZone: TimeZoneMode
  hourCycle: HourCycleMode
  includeSeconds: boolean
  includeDate: boolean
  footer?: ReactNode
}) {
  const gradient = useId()
  const [hover, setHover] = useState<number | null>(null)
  const [focusedIndex, setFocusedIndex] = useState<number | null>(null)

  const shape = useMemo(() => {
    if (points.length === 0) return null
    // The window ends at the newest sample, so a young series fills from the right.
    const end = points[points.length - 1].ts + step
    const start = end - INTERVALS * step
    let peak = 0
    let sum = 0
    for (const p of points) {
      const v = value(p)
      if (v > peak) peak = v
      sum += v
    }
    const avg = sum / points.length
    const autoScaled = ceiling === undefined
    const top = ceiling ?? niceCeiling(peak, scaleKind)
    const x = (ts: number) => ((ts - start) / (end - start)) * W
    const y = (v: number) => H - Math.max(0, Math.min(1, v / top)) * H

    // Break the line where samples are missing instead of drawing through the gap.
    let line = ''
    let area = ''
    points.forEach((p, i) => {
      const px = x(p.ts).toFixed(1)
      const py = y(value(p)).toFixed(1)
      const fresh = i === 0 || p.ts - points[i - 1].ts > step * 1.5
      if (fresh) {
        if (i > 0) area += `L${x(points[i - 1].ts).toFixed(1)},${H}Z`
        line += `M${px},${py}`
        area += `M${px},${H}L${px},${py}`
      } else {
        line += `L${px},${py}`
        area += `L${px},${py}`
      }
      // A lone sample has no width; give it a short dash so it is visible.
      if (fresh && (i === points.length - 1 || points[i + 1].ts - p.ts > step * 1.5)) line += `h0.01`
    })
    area += `L${x(points[points.length - 1].ts).toFixed(1)},${H}Z`
    return { line, area, x, y, start, end, peak, avg, top, autoScaled }
  }, [points, step, value, ceiling, scaleKind])

  const clampIdx = (idx: number | null) =>
    idx === null || points.length === 0 ? null : Math.max(0, Math.min(points.length - 1, idx))
  const activeIdx = clampIdx(hover) ?? clampIdx(focusedIndex)
  const latest = points.at(-1)
  const shown = activeIdx !== null ? points[activeIdx] : latest

  const onMove = (e: PointerEvent<HTMLDivElement>) => {
    if (!shape || points.length === 0) return
    const box = e.currentTarget.getBoundingClientRect()
    if (box.width <= 0) return
    const ts = shape.start + ((e.clientX - box.left) / box.width) * (shape.end - shape.start)
    let best = 0
    for (let i = 1; i < points.length; i++) {
      if (Math.abs(points[i].ts - ts) < Math.abs(points[best].ts - ts)) best = i
    }
    setHover(best)
  }

  const onKeyDown = (e: KeyboardEvent<HTMLDivElement>) => {
    if (points.length === 0) return
    const last = points.length - 1
    const current = clampIdx(focusedIndex) ?? last
    const delta = e.shiftKey ? 10 : 1
    if (e.key === 'ArrowLeft') {
      e.preventDefault()
      setHover(null)
      setFocusedIndex(Math.max(0, current - delta))
    } else if (e.key === 'ArrowRight') {
      e.preventDefault()
      setHover(null)
      setFocusedIndex(Math.min(last, current + delta))
    } else if (e.key === 'PageUp') {
      e.preventDefault()
      setHover(null)
      setFocusedIndex(Math.max(0, current - 10))
    } else if (e.key === 'PageDown') {
      e.preventDefault()
      setHover(null)
      setFocusedIndex(Math.min(last, current + 10))
    } else if (e.key === 'Home') {
      e.preventDefault()
      setHover(null)
      setFocusedIndex(0)
    } else if (e.key === 'End') {
      e.preventDefault()
      setHover(null)
      setFocusedIndex(last)
    } else if (e.key === 'Escape') {
      e.preventDefault()
      setHover(null)
      setFocusedIndex(null)
    }
  }

  const activeTimeLabel = shown
    ? metricTime(shown.ts, { timeZone, hourCycle, includeSeconds, includeDate, showZoneSuffix: true })
    : ''
  const valueText =
    shown && shape
      ? `${activeTimeLabel}: ${format(value(shown))}, peak ${format(shape.peak)}, scale 0 to ${formatTick(shape.top)}`
      : `${label}: no data`

  const dotLeftPct = shape && shown ? Math.max(0, Math.min(100, (shape.x(shown.ts) / W) * 100)) : 0
  const dotTopPct = shape && shown ? Math.max(0, Math.min(100, (shape.y(value(shown)) / H) * 100)) : 0

  return (
    <figure className="flex min-w-0 flex-col gap-1.5">
      <figcaption className="flex flex-wrap items-baseline justify-between gap-x-3 gap-y-0.5">
        <span className="min-w-0 truncate text-[12.5px]">
          <span className="font-medium text-foreground">{label}</span>
          {unit ? <span className="ml-1.5 text-[11.5px] text-muted-foreground">{unit}</span> : null}
        </span>
        <span className="flex shrink-0 items-baseline gap-2 tabular-nums">
          {activeIdx !== null && shown ? (
            <time dateTime={new Date(shown.ts * 1000).toISOString()} className="text-[11px] text-muted-foreground">
              {activeTimeLabel}
            </time>
          ) : null}
          <span className="text-[13px] font-semibold text-foreground">{shown ? format(value(shown)) : '–'}</span>
        </span>
      </figcaption>

      <div className="flex items-stretch gap-2">
        <div
          aria-hidden="true"
          className="flex w-16 shrink-0 flex-col justify-between py-0 text-right font-mono text-[10.5px] leading-none text-muted-foreground/80 tabular-nums"
        >
          {shape ? (
            <>
              <span className="truncate">{formatTick(shape.top)}</span>
              <span className="truncate">{formatTick(shape.top / 2)}</span>
              <span>{formatTick(0)}</span>
            </>
          ) : (
            <>
              <span>–</span>
              <span>–</span>
              <span>0</span>
            </>
          )}
        </div>

        <div
          tabIndex={points.length > 0 ? 0 : undefined}
          role={points.length > 0 ? 'slider' : 'img'}
          aria-label={
            points.length > 0
              ? `${label}${unit ? ` (${unit})` : ''} history (use arrow keys to inspect samples)`
              : `${label}: no data`
          }
          aria-valuemin={points.length > 0 ? 0 : undefined}
          aria-valuemax={points.length > 0 ? points.length - 1 : undefined}
          aria-valuenow={points.length > 0 ? (activeIdx ?? points.length - 1) : undefined}
          aria-valuetext={points.length > 0 ? valueText : undefined}
          className="relative h-24 min-w-0 flex-1 touch-none rounded-sm border-b border-border/80 outline-none focus-visible:ring-2 focus-visible:ring-ring/60"
          style={{ color }}
          onPointerMove={onMove}
          onPointerLeave={() => setHover(null)}
          onFocus={() => {
            if (points.length > 0 && focusedIndex === null) setFocusedIndex(points.length - 1)
          }}
          onBlur={() => setFocusedIndex(null)}
          onKeyDown={onKeyDown}
        >
          {shape ? (
            <>
              <svg
                viewBox={`0 0 ${W} ${H}`}
                preserveAspectRatio="none"
                aria-hidden="true"
                className="h-full w-full overflow-visible"
              >
                <defs>
                  <linearGradient id={gradient} x1="0" y1="0" x2="0" y2="1">
                    <stop offset="0" stopColor="currentColor" stopOpacity="0.18" />
                    <stop offset="1" stopColor="currentColor" stopOpacity="0" />
                  </linearGradient>
                </defs>
                {/* Top and midpoint reference lines match the HTML y-axis ticks. */}
                <line
                  x1="0"
                  x2={W}
                  y1={0}
                  y2={0}
                  stroke="var(--border)"
                  strokeOpacity="0.4"
                  strokeDasharray="2 3"
                  strokeWidth="1"
                  vectorEffect="non-scaling-stroke"
                />
                <line
                  x1="0"
                  x2={W}
                  y1={H * 0.5}
                  y2={H * 0.5}
                  stroke="var(--border)"
                  strokeOpacity="0.6"
                  strokeDasharray="3 3"
                  strokeWidth="1"
                  vectorEffect="non-scaling-stroke"
                />
                <path d={shape.area} fill={`url(#${gradient})`} />
                <path
                  d={shape.line}
                  fill="none"
                  stroke="currentColor"
                  strokeWidth="1.75"
                  strokeLinejoin="round"
                  strokeLinecap="round"
                  vectorEffect="non-scaling-stroke"
                />
                {activeIdx !== null && shown ? (
                  <line
                    x1={shape.x(shown.ts)}
                    x2={shape.x(shown.ts)}
                    y1={0}
                    y2={H}
                    stroke="currentColor"
                    strokeOpacity="0.5"
                    strokeWidth="1"
                    vectorEffect="non-scaling-stroke"
                  />
                ) : null}
              </svg>
              {activeIdx !== null && shown ? (
                <span
                  aria-hidden="true"
                  className="pointer-events-none absolute size-2 -translate-x-1/2 -translate-y-1/2 rounded-full border-[1.5px] border-card bg-current"
                  style={{ left: `${dotLeftPct}%`, top: `${dotTopPct}%` }}
                />
              ) : null}
            </>
          ) : (
            <div className="flex h-full items-center justify-center border-t border-dashed border-border/50 text-[11.5px] text-muted-foreground">
              {emptyMessage ?? 'No samples'}
            </div>
          )}
        </div>
      </div>

      {shape ? (
        <div className="flex flex-wrap items-center justify-between gap-x-2 gap-y-0.5 pl-[72px] text-[11px] text-muted-foreground/85 tabular-nums">
          <span>{metricTime(shape.start, { timeZone, hourCycle, includeDate })}</span>
          <span className="truncate">
            peak {format(shape.peak)}
            <span className="hidden sm:inline"> · avg {format(shape.avg)}</span>
            {scaleNote ? <span className="hidden sm:inline"> · {scaleNote}</span> : shape.autoScaled ? <span className="hidden sm:inline"> · auto</span> : null}
          </span>
          <span>{metricTime(shape.end, { timeZone, hourCycle, includeDate })}</span>
        </div>
      ) : null}
      {footer}
    </figure>
  )
}

const cpuValue = (p: Point) => p.cpu_percent
const memoryValue = (p: Point) => p.memory_bytes
const rxValue = (p: Point) => p.net_rx_bps ?? 0
const txValue = (p: Point) => p.net_tx_bps ?? 0

/** CPU, memory, and network over time for the host, an app, or a database. */
export function UsagePanel({
  target,
  title = 'Usage',
  memoryNotice,
  extraAction,
  className,
}: {
  target: MetricTarget
  title?: ReactNode
  /** Optional warning or context rendered directly beside the Memory metric. */
  memoryNotice?: ReactNode
  extraAction?: ReactNode
  className?: string
}) {
  const { prefs } = usePreferences()
  const [range, setRange] = useState<MetricRange>('1h')
  const [visibleSamples, setVisibleSamples] = useState(SAMPLE_BATCH)
  const [showTable, setShowTable] = useState(false)
  const { data, isPending, isError } = useQuery(metricsQuery(target, range))
  const host = target.kind === 'host'
  const empty = data?.points.length === 0
  // Throughput needs two samples to measure between; the rest are gaps.
  const network = useMemo(() => data?.points.filter((p) => p.net_rx_bps != null && p.net_tx_bps != null) ?? [], [data])
  const reversedPoints = useMemo(() => (data?.points ? [...data.points].reverse() : []), [data])
  const rangeIndex = RANGES.findIndex((r) => r.value === range)

  const multiDay = useMemo(
    () => range === '24h' || spansMultipleDays((data?.points ?? []).map((p) => p.ts), prefs.timeZone),
    [range, data?.points, prefs.timeZone],
  )
  const includeSeconds = (data?.step_seconds ?? 60) < 60

  const memPeak = useMemo(
    () => (data?.points ?? []).reduce((m, p) => Math.max(m, p.memory_bytes), 0),
    [data?.points],
  )
  // Host memory always uses host total capacity when available so headroom is clear.
  // Containers auto-scale unless usage approaches the limit, avoiding flatlines on small workloads.
  const memoryCeiling =
    data && data.memory_total > 0 && memPeak <= data.memory_total && (host || memPeak >= data.memory_total * 0.75)
      ? data.memory_total
      : undefined
  const memoryUnit =
    data && data.memory_total > 0
      ? host
        ? `actual · ${bytesTick(data.memory_total)} RAM`
        : `actual · ${bytesTick(data.memory_total)} limit`
      : 'actual'
  const memoryScaleNote = memoryCeiling !== undefined ? (host ? 'host scale' : 'limit scale') : 'auto'
  const cpuUnit = host ? '% of all cores' : '% of 1 core'
  const zoneSuffix = prefs.timeZone === 'utc' ? ' · UTC' : ''
  const description =
    data && !empty
      ? `${data.points.length} sample${data.points.length === 1 ? '' : 's'} · ${formatStepSeconds(data.step_seconds)} steps${zoneSuffix}`
      : undefined

  return (
    <Panel
      title={title}
      description={description}
      className={className}
      actions={
        <div className="flex flex-wrap items-center gap-2">
          {!empty && data ? (
            <Tooltip content={showTable ? 'Show charts' : 'Show sample table'}>
              <Button
                type="button"
                variant="ghost"
                size="icon-sm"
                aria-label={showTable ? 'Switch to usage charts' : 'View usage samples as table'}
                aria-pressed={showTable}
                onClick={() => setShowTable((v) => !v)}
                className={showTable ? 'text-foreground' : 'text-muted-foreground'}
              >
                {showTable ? <LineChart /> : <Table2 />}
              </Button>
            </Tooltip>
          ) : null}
          <Tabs
            size="compact"
            selectedIndex={rangeIndex}
            onSelect={(i) => {
              setRange(RANGES[i].value)
              setVisibleSamples(SAMPLE_BATCH)
            }}
            aria-label="Time range"
            className="border border-border/80 bg-surface/60"
          >
            {RANGES.map((r, i) => (
              <TabsItem key={r.value} index={i} label={r.label} aria-label={r.name} className="tabular-nums" />
            ))}
          </Tabs>
          {extraAction}
        </div>
      }
    >
      {isPending ? (
        <div className="grid gap-6 md:grid-cols-2">
          <Skeleton className="h-32" />
          <Skeleton className="h-32" />
        </div>
      ) : isError || !data ? (
        <p className="text-[13px] text-muted-foreground">Usage could not be loaded. It will retry automatically.</p>
      ) : empty ? (
        <div className="flex flex-col gap-3">
          {memoryNotice}
          <p className="text-[13px] text-muted-foreground">
            {host
              ? 'No samples yet. First sample arrives within 30 seconds.'
              : 'No samples in this range yet.'}
          </p>
        </div>
      ) : showTable ? (
        <div className="flex flex-col gap-3">
          {memoryNotice}
          <div
            tabIndex={0}
            aria-label="Historical usage samples"
            className="max-h-72 overflow-auto rounded-lg border border-border/80 outline-none focus-visible:ring-2 focus-visible:ring-ring/50"
          >
            <table className="w-full border-collapse text-left text-[12.5px] tabular-nums">
              <caption className="sr-only">
                Usage samples for the last {range}, {formatStepSeconds(data.step_seconds)} intervals
                {prefs.timeZone === 'utc' ? ', UTC' : ', local time'}.
                {data.memory_total > 0
                  ? host
                    ? ` Host RAM capacity: ${bytes(data.memory_total)}.`
                    : ` Container memory limit: ${bytes(data.memory_total)}.`
                  : ''}
              </caption>
              <thead className="sticky top-0 z-10 bg-card text-[11.5px] text-muted-foreground">
                <tr className="border-b border-border/80">
                  <th className="sticky left-0 top-0 z-20 whitespace-nowrap bg-card px-3 py-2 font-medium">
                    Time{prefs.timeZone === 'utc' ? ' (UTC)' : ''}
                  </th>
                  <th className="whitespace-nowrap px-3 py-2 text-right font-medium">
                    CPU ({host ? '% all cores' : '% 1 core'})
                  </th>
                  <th className="whitespace-nowrap px-3 py-2 text-right font-medium">
                    Memory in use
                  </th>
                  <th className="whitespace-nowrap px-3 py-2 text-right font-medium">Net in (rate)</th>
                  <th className="whitespace-nowrap px-3 py-2 text-right font-medium">Net out (rate)</th>
                </tr>
              </thead>
              <tbody className="divide-y divide-border/70 font-mono">
                {reversedPoints.slice(0, visibleSamples).map((p) => {
                  const iso = new Date(p.ts * 1000).toISOString()
                  return (
                    <tr key={p.ts} className="group hover:bg-hover">
                      <td className="sticky left-0 whitespace-nowrap bg-card px-3 py-1.5 text-muted-foreground group-hover:bg-hover">
                        <time dateTime={iso} title={fullDateWithSeconds(iso)}>
                          {metricTime(p.ts, {
                            timeZone: prefs.timeZone,
                            hourCycle: prefs.hourCycle,
                            includeSeconds,
                            includeDate: multiDay,
                          })}
                        </time>
                      </td>
                      <td className="whitespace-nowrap px-3 py-1.5 text-right">{cpu(p.cpu_percent)}</td>
                      <td className="whitespace-nowrap px-3 py-1.5 text-right">{bytes(p.memory_bytes)}</td>
                      <td className="whitespace-nowrap px-3 py-1.5 text-right">
                        {p.net_rx_bps != null ? rate(p.net_rx_bps) : '–'}
                      </td>
                      <td className="whitespace-nowrap px-3 py-1.5 text-right">
                        {p.net_tx_bps != null ? rate(p.net_tx_bps) : '–'}
                      </td>
                    </tr>
                  )
                })}
              </tbody>
            </table>
            {visibleSamples < reversedPoints.length ? (
              <Button
                type="button"
                variant="ghost"
                className="sticky left-0 w-full tabular-nums"
                onClick={() => setVisibleSamples((count) => count + SAMPLE_BATCH)}
              >
                Show older samples ({visibleSamples} of {reversedPoints.length})
              </Button>
            ) : null}
          </div>
          {!host ? (
            <p className="text-[11.5px] text-muted-foreground">
              Container CPU is relative to one core and can exceed 100% on multi-core hosts.
              {data.memory_total > 0 ? ` Configured limit: ${bytes(data.memory_total)}.` : ''}
            </p>
          ) : null}
        </div>
      ) : (
        <div className="grid gap-x-8 gap-y-6 md:grid-cols-2">
          <Chart
            label="CPU"
            unit={cpuUnit}
            points={data.points}
            step={data.step_seconds}
            value={cpuValue}
            format={cpu}
            formatTick={cpuTick}
            scaleKind="percent"
            ceiling={host ? 100 : undefined}
            scaleNote={host ? '0–100%' : undefined}
            color="var(--chart-1)"
            timeZone={prefs.timeZone}
            hourCycle={prefs.hourCycle}
            includeSeconds={includeSeconds}
            includeDate={multiDay}
          />
          <Chart
            label="Memory in use"
            unit={memoryUnit}
            points={data.points}
            step={data.step_seconds}
            value={memoryValue}
            format={bytes}
            formatTick={bytesTick}
            scaleKind="bytes"
            ceiling={memoryCeiling}
            scaleNote={memoryScaleNote}
            color="var(--chart-2)"
            timeZone={prefs.timeZone}
            hourCycle={prefs.hourCycle}
            includeSeconds={includeSeconds}
            includeDate={multiDay}
            footer={memoryNotice ? <div className="mt-1">{memoryNotice}</div> : undefined}
          />
          <Chart
            label="Network in"
            unit="bytes/s"
            points={network}
            step={data.step_seconds}
            value={rxValue}
            format={rate}
            formatTick={rateTick}
            scaleKind="bytes"
            emptyMessage="Needs 2 samples to calculate rate"
            color="var(--chart-3)"
            timeZone={prefs.timeZone}
            hourCycle={prefs.hourCycle}
            includeSeconds={includeSeconds}
            includeDate={multiDay}
          />
          <Chart
            label="Network out"
            unit="bytes/s"
            points={network}
            step={data.step_seconds}
            value={txValue}
            format={rate}
            formatTick={rateTick}
            scaleKind="bytes"
            emptyMessage="Needs 2 samples to calculate rate"
            color="var(--chart-4)"
            timeZone={prefs.timeZone}
            hourCycle={prefs.hourCycle}
            includeSeconds={includeSeconds}
            includeDate={multiDay}
          />
        </div>
      )}
    </Panel>
  )
}
