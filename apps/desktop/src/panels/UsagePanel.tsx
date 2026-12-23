import { useQuery } from '@tanstack/react-query'
import { Activity, LineChart, Table2 } from 'lucide-react'
import { useMemo, useState } from 'react'
import { Panel } from '@hoplet/ui/app/page'
import { Button } from '@hoplet/ui/button'
import { UsageChart } from '@hoplet/ui/usage-chart'
import { SegmentedControl } from '../components/SegmentedControl'
import { formatBytes } from '@/lib/format'
import { desktopApi } from '@/lib/ipc'
import { getTimePreferences } from '@/lib/preferences'
import type { MetricPoint, MetricRange } from '@/lib/types'

const RANGES: { value: MetricRange; label: string; name: string }[] = [
  { value: '1h', label: '1h', name: 'Last hour' },
  { value: '6h', label: '6h', name: 'Last 6 hours' },
  { value: '24h', label: '24h', name: 'Last 24 hours' },
]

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
const formatCpuTick = (n: number) => (n <= 0 ? '0%' : formatCpu(n))

const cpuValue = (p: MetricPoint) => p.cpu_percent
const memoryValue = (p: MetricPoint) => p.memory_bytes
const rxValue = (p: MetricPoint) => p.net_rx_bps
const txValue = (p: MetricPoint) => p.net_tx_bps
const formatBytesTick = (n: number) => (n <= 0 ? '0' : formatBytes(Math.round(n)).replace(/\.0 /, ' '))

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
  const reversedPoints = useMemo(() => (data?.points ? [...data.points].reverse() : []), [data])
  const includeDate = range === '24h'
  const formatTime = (ts: number) => formatMetricTimestampWithSeconds(ts, includeDate)
  const formatAxisTime = (ts: number) => formatMetricTime(ts, includeDate)

  return (
    <Panel
      title={
        <>
          <Activity className="size-4 text-muted-foreground" />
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
          <SegmentedControl<MetricRange>
            aria-label="Time range"
            value={range}
            onChange={setRange}
            options={RANGES.map((r) => ({ value: r.value, label: r.label }))}
          />
        </div>
      }
    >
      {isPending ? (
        <div className="grid gap-6 sm:grid-cols-2">
          <div className="h-32 animate-pulse rounded-lg bg-muted/60" />
          <div className="h-32 animate-pulse rounded-lg bg-muted/60" />
        </div>
      ) : isError ? (
        <p className="text-body text-muted-foreground">
          Metrics could not be loaded right now. Retrying automatically every 30s.
        </p>
      ) : empty ? (
        <p className="text-body text-muted-foreground">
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
          <table className="w-full border-collapse text-left text-caption tabular-nums">
            <thead className="sticky top-0 bg-card text-caption text-muted-foreground">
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
          <UsageChart
            label="CPU (%)"
            points={data.points}
            step={data.step_seconds}
            value={cpuValue}
            format={formatCpu}
            formatTick={formatCpuTick}
            ceiling={host ? 100 : undefined}
            scaleNote={host ? '0–100%' : undefined}
            color="var(--chart-1)"
            formatTime={formatTime}
            formatAxisTime={formatAxisTime}
          />
          <UsageChart
            label={
              data.memory_total > 0
                ? `Memory used · ${formatBytes(data.memory_total)}${host ? ' host' : ' limit'}`
                : 'Memory used'
            }
            points={data.points}
            step={data.step_seconds}
            value={memoryValue}
            format={formatBytes}
            formatTick={formatBytesTick}
            ceiling={host && data.memory_total > 0 ? data.memory_total : undefined}
            scaleNote={host && data.memory_total > 0 ? 'host scale' : undefined}
            color="var(--chart-2)"
            formatTime={formatTime}
            formatAxisTime={formatAxisTime}
          />
          <UsageChart
            label="Network in (bytes/s)"
            points={data.points}
            step={data.step_seconds}
            value={rxValue}
            format={formatRate}
            formatTick={formatBytesTick}
            emptyMessage="Needs 2 samples to calculate rate"
            color="var(--chart-3)"
            formatTime={formatTime}
            formatAxisTime={formatAxisTime}
          />
          <UsageChart
            label="Network out (bytes/s)"
            points={data.points}
            step={data.step_seconds}
            value={txValue}
            format={formatRate}
            formatTick={formatBytesTick}
            emptyMessage="Needs 2 samples to calculate rate"
            color="var(--chart-4)"
            formatTime={formatTime}
            formatAxisTime={formatAxisTime}
          />
        </div>
      )}
    </Panel>
  )
}
