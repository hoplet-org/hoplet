import { useQuery } from '@tanstack/react-query'
import { LineChart, Table2 } from 'lucide-react'
import { useMemo, useState, type ReactNode } from 'react'

import { metricsQuery, type MetricRange, type MetricTarget } from '@/api/queries'
import type { Schemas } from '@/api/client'
import { Panel } from '@hoplet/ui/app/page'
import { Tabs, TabsItem } from '@hoplet/ui/tabs'
import { Tooltip } from '@hoplet/ui/tooltip'
import { UsageChart } from '@hoplet/ui/usage-chart'
import { Button } from '@/components/ui/button'
import { Skeleton } from '@/components/ui/skeleton'
import { bytes, fullDateWithSeconds, metricTime, spansMultipleDays } from '@/lib/format'
import { formatStepSeconds, niceCeiling } from '@/lib/monitoring'
import { usePreferences } from '@/lib/preferences'

type Point = Schemas['MetricPoint']

const RANGES: { value: MetricRange; label: string; name: string }[] = [
  { value: '1h', label: '1h', name: 'Last hour' },
  { value: '6h', label: '6h', name: 'Last 6 hours' },
  { value: '24h', label: '24h', name: 'Last 24 hours' },
]
const SAMPLE_BATCH = 30
const cpu = (n: number) => `${n >= 10 ? n.toFixed(0) : n.toFixed(1)}%`
const cpuTick = (n: number) => (n === 0 ? '0%' : `${Number.isInteger(n) ? n : n.toFixed(1)}%`.replace(/\.0%$/, '%'))
const bytesTick = (n: number) => (n <= 0 ? '0' : bytes(Math.round(n)).replace(/\.0 /, ' '))
const rate = (n: number) => `${bytes(Math.round(n))}/s`

const cpuValue = (p: Point) => p.cpu_percent
const memoryValue = (p: Point) => p.memory_bytes
const rxValue = (p: Point) => p.net_rx_bps
const txValue = (p: Point) => p.net_tx_bps
const percentTop = (peak: number) => niceCeiling(peak, 'percent')
const bytesTop = (peak: number) => niceCeiling(peak, 'bytes')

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
  const zoneSuffix = prefs.timeZone === 'utc' ? 'UTC' : undefined
  const timeOptions = { timeZone: prefs.timeZone, hourCycle: prefs.hourCycle, includeDate: multiDay }
  const formatTime = (ts: number) => metricTime(ts, { ...timeOptions, includeSeconds, showZoneSuffix: true })
  const formatAxisTime = (ts: number) => metricTime(ts, timeOptions)

  return (
    <Panel
      title={title}
      description={zoneSuffix}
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
        <p className="text-body text-muted-foreground">Usage could not be loaded. It will retry automatically.</p>
      ) : empty ? (
        <div className="flex flex-col gap-3">
          {memoryNotice}
          <p className="text-body text-muted-foreground">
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
            <table className="w-full border-collapse text-left text-caption tabular-nums">
              <caption className="sr-only">
                Usage samples for the last {range}, {formatStepSeconds(data.step_seconds)} intervals
                {prefs.timeZone === 'utc' ? ', UTC' : ', local time'}.
                {data.memory_total > 0
                  ? host
                    ? ` Host RAM capacity: ${bytes(data.memory_total)}.`
                    : ` Container memory limit: ${bytes(data.memory_total)}.`
                  : ''}
              </caption>
              <thead className="sticky top-0 z-10 bg-card text-caption text-muted-foreground">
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
              <tbody className="divide-y divide-border/70">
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
            <p className="text-caption text-muted-foreground">
              Container CPU is relative to one core and can exceed 100% on multi-core hosts.
              {data.memory_total > 0 ? ` Configured limit: ${bytes(data.memory_total)}.` : ''}
            </p>
          ) : null}
        </div>
      ) : (
        <div className="grid gap-x-8 gap-y-6 md:grid-cols-2">
          <UsageChart
            label="CPU"
            unit={cpuUnit}
            points={data.points}
            step={data.step_seconds}
            value={cpuValue}
            format={cpu}
            formatTick={cpuTick}
            autoTop={percentTop}
            ceiling={host ? 100 : undefined}
            scaleNote={host ? '0–100%' : undefined}
            color="var(--chart-1)"
            formatTime={formatTime}
            formatAxisTime={formatAxisTime}
          />
          <UsageChart
            label="Memory in use"
            unit={memoryUnit}
            points={data.points}
            step={data.step_seconds}
            value={memoryValue}
            format={bytes}
            formatTick={bytesTick}
            autoTop={bytesTop}
            ceiling={memoryCeiling}
            scaleNote={memoryScaleNote}
            color="var(--chart-2)"
            formatTime={formatTime}
            formatAxisTime={formatAxisTime}
            footer={memoryNotice ? <div className="mt-1">{memoryNotice}</div> : undefined}
          />
          <UsageChart
            label="Network in"
            unit="bytes/s"
            points={data.points}
            step={data.step_seconds}
            value={rxValue}
            format={rate}
            formatTick={bytesTick}
            autoTop={bytesTop}
            emptyMessage="Needs 2 samples to calculate rate"
            color="var(--chart-3)"
            formatTime={formatTime}
            formatAxisTime={formatAxisTime}
          />
          <UsageChart
            label="Network out"
            unit="bytes/s"
            points={data.points}
            step={data.step_seconds}
            value={txValue}
            format={rate}
            formatTick={bytesTick}
            autoTop={bytesTop}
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
