import { useQuery } from '@tanstack/react-query'
import { Activity, LineChart, Table2 } from 'lucide-react'
import { useId, useMemo, useState, type KeyboardEvent, type PointerEvent } from 'react'
import { Panel } from '@rig/ui/app/page'
import { Button } from '@rig/ui/button'
import { Tabs, TabsItem } from '@rig/ui/tabs'
import { formatBytes } from '@/lib/format'
import { desktopApi } from '@/lib/ipc'
import { getTimePreferences } from '@/lib/preferences'
import type { MetricPoint, MetricRange } from '@/lib/types'

const RANGES: { value: MetricRange; label: string; name: string }[] = [
  { value: '1h', label: '1h', name: 'Last hour' },
  { value: '6h', label: '6h', name: 'Last 6 hours' },
  { value: '24h', label: '24h', name: 'Last 24 hours' },
]

const INTERVALS = 120
const W = 600
const H = 96

function formatMetricTime(tsSec: number, includeDate = false): string {
  const { timeZone } = getTimePreferences()
  const opts: Intl.DateTimeFormatOptions = includeDate
    ? {
        month: 'short',
        day: '2-digit',
        hour: '2-digit',
        minute: '2-digit',
        hour12: false,
        timeZone: timeZone === 'utc' ? 'UTC' : undefined,
      }
    : {
        hour: '2-digit',
        minute: '2-digit',
        hour12: false,
        timeZone: timeZone === 'utc' ? 'UTC' : undefined,
      }
  const formatted = new Intl.DateTimeFormat(undefined, opts).format(new Date(tsSec * 1000))
  return timeZone === 'utc' ? `${formatted} UTC` : formatted
}

function formatMetricTimestampWithSeconds(tsSec: number, includeDate = false): string {
  const { timeZone } = getTimePreferences()
  const opts: Intl.DateTimeFormatOptions = {
    ...(includeDate ? { month: 'short', day: '2-digit' } : {}),
    hour: '2-digit',
    minute: '2-digit',
    second: '2-digit',
    hour12: false,
    timeZone: timeZone === 'utc' ? 'UTC' : undefined,
  }
  const formatted = new Intl.DateTimeFormat(undefined, opts).format(new Date(tsSec * 1000))
  return timeZone === 'utc' ? `${formatted} UTC` : formatted
}

const formatCpu = (n: number) => `${n >= 10 ? n.toFixed(0) : n.toFixed(1)}%`
const formatRate = (n: number) => `${formatBytes(Math.round(n))}/s`

const cpuValue = (p: MetricPoint) => p.cpu_percent
const memoryValue = (p: MetricPoint) => p.memory_bytes
const rxValue = (p: MetricPoint) => p.net_rx_bps ?? 0
const txValue = (p: MetricPoint) => p.net_tx_bps ?? 0

function MetricChart({
  label,
  points,
  step,
  value,
  format,
  ceiling,
  color,
  includeDate = false,
}: {
  label: string
  points: MetricPoint[]
  step: number
  value: (p: MetricPoint) => number
  format: (n: number) => string
  ceiling?: number
  color: string
  includeDate?: boolean
}) {
  const gradientId = useId()
  const [hover, setHover] = useState<number | null>(null)
  const [focusedIndex, setFocusedIndex] = useState<number | null>(null)

  const shape = useMemo(() => {
    if (points.length === 0) return null
    const safeStep = Math.max(1, step || 30)
    const end = points[points.length - 1]!.ts + safeStep
    const start = end - INTERVALS * safeStep
    const peak = points.reduce((m, p) => Math.max(m, value(p)), 0)
    const top = ceiling ?? (peak > 0 ? peak * 1.25 : 1)
    const x = (ts: number) => ((ts - start) / (end - start)) * W
    const y = (v: number) => H - Math.min(1, Math.max(0, v) / top) * (H - 6) - 2

    let line = ''
    let area = ''
    points.forEach((p, i) => {
      const px = x(p.ts).toFixed(1)
      const py = y(value(p)).toFixed(1)
      const fresh = i === 0 || p.ts - points[i - 1]!.ts > safeStep * 1.5
      if (fresh) {
        if (i > 0) area += `L${x(points[i - 1]!.ts).toFixed(1)},${H}Z`
        line += `M${px},${py}`
        area += `M${px},${H}L${px},${py}`
      } else {
        line += `L${px},${py}`
        area += `L${px},${py}`
      }
      if (fresh && (i === points.length - 1 || points[i + 1]!.ts - p.ts > safeStep * 1.5)) {
        line += 'h0.01'
      }
    })
    area += `L${x(points[points.length - 1]!.ts).toFixed(1)},${H}Z`
    return { line, area, x, y, start, end, peak, top }
  }, [points, step, value, ceiling])

  const clampIdx = (idx: number | null) =>
    idx === null || points.length === 0 ? null : Math.max(0, Math.min(points.length - 1, idx))
  const activeIdx = clampIdx(hover) ?? clampIdx(focusedIndex)
  const latest = points[points.length - 1]
  const shown = activeIdx !== null ? points[activeIdx] : latest

  const onMove = (e: PointerEvent<SVGSVGElement>) => {
    if (!shape || points.length === 0) return
    const box = e.currentTarget.getBoundingClientRect()
    if (box.width <= 0) return
    const ts = shape.start + ((e.clientX - box.left) / box.width) * (shape.end - shape.start)
    let best = 0
    for (let i = 1; i < points.length; i++) {
      if (Math.abs(points[i]!.ts - ts) < Math.abs(points[best]!.ts - ts)) best = i
    }
    setHover(best)
  }

  const onKeyDown = (e: KeyboardEvent<SVGSVGElement>) => {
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

  const valueText =
    shown && shape
      ? `${formatMetricTimestampWithSeconds(shown.ts, includeDate)}: ${format(value(shown))}, peak ${format(shape.peak)}`
      : `${label}: no data`

  return (
    <figure className="flex min-w-0 flex-col gap-1.5">
      <figcaption className="flex items-baseline justify-between gap-3">
        <span className="text-[12.5px] font-medium text-muted-foreground">{label}</span>
        <span className="flex items-baseline gap-2 tabular-nums">
          {activeIdx !== null && shown ? (
            <time className="font-mono text-[11.5px] text-muted-foreground">
              {formatMetricTimestampWithSeconds(shown.ts, includeDate)}
            </time>
          ) : null}
          <span className="font-mono text-[13px] font-semibold text-foreground">
            {shown ? format(value(shown)) : '–'}
          </span>
        </span>
      </figcaption>
      <svg
        viewBox={`0 0 ${W} ${H}`}
        preserveAspectRatio="none"
        tabIndex={points.length > 0 ? 0 : undefined}
        role={points.length > 0 ? 'slider' : 'img'}
        aria-label={points.length > 0 ? `${label} history (use arrow keys to inspect samples)` : `${label}: no data`}
        aria-valuemin={points.length > 0 ? 0 : undefined}
        aria-valuemax={points.length > 0 ? points.length - 1 : undefined}
        aria-valuenow={points.length > 0 ? (activeIdx ?? points.length - 1) : undefined}
        aria-valuetext={points.length > 0 ? valueText : undefined}
        className="h-24 w-full touch-none overflow-visible rounded-sm border-b border-border/80 outline-none focus-visible:ring-2 focus-visible:ring-ring/60"
        style={{ color }}
        onPointerMove={onMove}
        onPointerLeave={() => setHover(null)}
        onFocus={() => {
          if (points.length > 0 && focusedIndex === null) setFocusedIndex(points.length - 1)
        }}
        onBlur={() => setFocusedIndex(null)}
        onKeyDown={onKeyDown}
      >
        <defs>
          <linearGradient id={gradientId} x1="0" y1="0" x2="0" y2="1">
            <stop offset="0" stopColor="currentColor" stopOpacity="0.22" />
            <stop offset="1" stopColor="currentColor" stopOpacity="0" />
          </linearGradient>
        </defs>
        <line
          x1="0"
          x2={W}
          y1={H * 0.5}
          y2={H * 0.5}
          stroke="var(--border)"
          strokeOpacity="0.55"
          strokeDasharray="3 3"
          strokeWidth="1"
          vectorEffect="non-scaling-stroke"
        />
        {shape ? (
          <>
            <path d={shape.area} fill={`url(#${gradientId})`} />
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
                y1="0"
                y2={H}
                stroke="currentColor"
                strokeOpacity="0.55"
                strokeWidth="1"
                vectorEffect="non-scaling-stroke"
              />
            ) : null}
          </>
        ) : null}
      </svg>
      {shape ? (
        <div className="flex items-center justify-between font-mono text-[11px] text-muted-foreground/80 tabular-nums">
          <span>{formatMetricTime(shape.start, includeDate)}</span>
          <span>
            peak {format(shape.peak)}
            {ceiling !== undefined ? ` / ${format(ceiling)}` : ''}
          </span>
          <span>{formatMetricTime(shape.end, includeDate)}</span>
        </div>
      ) : null}
    </figure>
  )
}

export type MetricTarget =
  | { kind: 'host' }
  | { kind: 'app'; id: string }
  | { kind: 'database'; id: string }

export function UsagePanel({
  serverId,
  target,
  title = 'Usage History',
  className,
}: {
  serverId: string
  target: MetricTarget
  title?: string
  className?: string
}) {
  const [range, setRange] = useState<MetricRange>('1h')
  const [showTable, setShowTable] = useState(false)
  const targetKey = target.kind === 'host' ? 'host' : `${target.kind}:${target.id}`

  const { data, isPending, isError } = useQuery({
    queryKey: ['desktop', serverId, 'metrics', targetKey, range],
    queryFn: () => desktopApi.getMetrics(serverId, target, range),
    refetchInterval: 30_000,
    staleTime: 15_000,
  })

  const host = target.kind === 'host'
  const empty = !data || data.points.length === 0
  const network = useMemo(
    () => (data?.points ?? []).filter((p) => p.net_rx_bps != null && p.net_tx_bps != null),
    [data],
  )
  const reversedPoints = useMemo(() => (data?.points ? [...data.points].reverse() : []), [data])
  const includeDate = range === '24h'
  const rangeIndex = Math.max(
    0,
    RANGES.findIndex((r) => r.value === range),
  )

  return (
    <Panel
      title={
        <>
          <Activity className="size-4 text-primary" />
          {title}
        </>
      }
      className={className}
      actions={
        <div className="flex items-center gap-2">
          {!empty && data && (
            <Button
              type="button"
              variant="ghost"
              size="icon-compact"
              active={showTable}
              aria-label={showTable ? 'Switch to usage charts' : 'View usage samples as table'}
              title={showTable ? 'Show charts' : 'Show sample table'}
              onClick={() => setShowTable((v) => !v)}
            >
              {showTable ? <LineChart /> : <Table2 />}
            </Button>
          )}
          <Tabs
            size="compact"
            selectedIndex={rangeIndex}
            onSelect={(i) => setRange(RANGES[i]?.value ?? '1h')}
            aria-label="Time range"
          >
            {RANGES.map((r, i) => (
              <TabsItem
                key={r.value}
                index={i}
                label={r.label}
                aria-label={r.name}
                className="tabular-nums"
              />
            ))}
          </Tabs>
        </div>
      }
    >
      {isPending ? (
        <div className="grid gap-6 sm:grid-cols-2">
          <div className="h-32 animate-pulse rounded-lg bg-muted/60" />
          <div className="h-32 animate-pulse rounded-lg bg-muted/60" />
        </div>
      ) : isError ? (
        <p className="text-[13px] text-muted-foreground">
          Metrics could not be loaded right now. Retrying automatically every 30s.
        </p>
      ) : empty ? (
        <p className="text-[13px] text-muted-foreground">
          {host
            ? 'No samples yet. The first host sample arrives within 30 seconds.'
            : 'No samples recorded in this time range yet.'}
        </p>
      ) : showTable ? (
        <div
          tabIndex={0}
          aria-label="Historical usage samples"
          className="max-h-72 overflow-auto rounded-lg border border-border/80 outline-none focus-visible:ring-2 focus-visible:ring-ring/50"
        >
          <table className="w-full border-collapse text-left text-[12.5px] tabular-nums">
            <thead className="sticky top-0 bg-card text-[11.5px] text-muted-foreground">
              <tr className="border-b border-border/80">
                <th className="px-3 py-2 font-medium">Time</th>
                <th className="px-3 py-2 text-right font-medium">CPU (%)</th>
                <th className="px-3 py-2 text-right font-medium">Memory used</th>
                <th className="px-3 py-2 text-right font-medium">Network in</th>
                <th className="px-3 py-2 text-right font-medium">Network out</th>
              </tr>
            </thead>
            <tbody className="divide-y divide-border/70 font-mono">
              {reversedPoints.map((p) => (
                <tr key={p.ts} className="hover:bg-hover">
                  <td className="px-3 py-1.5 text-muted-foreground">
                    {formatMetricTimestampWithSeconds(p.ts, includeDate)}
                  </td>
                  <td className="px-3 py-1.5 text-right">{formatCpu(p.cpu_percent)}</td>
                  <td className="px-3 py-1.5 text-right">{formatBytes(p.memory_bytes)}</td>
                  <td className="px-3 py-1.5 text-right">
                    {p.net_rx_bps != null ? formatRate(p.net_rx_bps) : '–'}
                  </td>
                  <td className="px-3 py-1.5 text-right">
                    {p.net_tx_bps != null ? formatRate(p.net_tx_bps) : '–'}
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      ) : (
        <div className="grid gap-x-8 gap-y-6 sm:grid-cols-2">
          <MetricChart
            label="CPU (%)"
            points={data.points}
            step={data.step_seconds}
            value={cpuValue}
            format={formatCpu}
            ceiling={host ? 100 : undefined}
            color="var(--chart-1)"
            includeDate={includeDate}
          />
          <MetricChart
            label={
              data.memory_total > 0
                ? `Memory used · ${formatBytes(data.memory_total)}${host ? ' host' : ' limit'}`
                : 'Memory used'
            }
            points={data.points}
            step={data.step_seconds}
            value={memoryValue}
            format={formatBytes}
            ceiling={host && data.memory_total > 0 ? data.memory_total : undefined}
            color="var(--chart-2)"
            includeDate={includeDate}
          />
          <MetricChart
            label="Network in (bytes/s)"
            points={network}
            step={data.step_seconds}
            value={rxValue}
            format={formatRate}
            color="var(--chart-3)"
            includeDate={includeDate}
          />
          <MetricChart
            label="Network out (bytes/s)"
            points={network}
            step={data.step_seconds}
            value={txValue}
            format={formatRate}
            color="var(--chart-4)"
            includeDate={includeDate}
          />
        </div>
      )}
    </Panel>
  )
}
