import { Box, ChevronRight, Database as DatabaseIcon, RefreshCw, TriangleAlert } from 'lucide-react'
import { useState } from 'react'
import { EmptyState, Status, statusTone, type Tone } from '@hoplet/ui/app/state'
import { SlidingNumber } from '@hoplet/ui/sliding-number'
import { Button } from '@hoplet/ui/button'
import { ConfirmDialog } from '@hoplet/ui/confirm-dialog'
import { Tabs, TabsItem } from '@hoplet/ui/tabs'
import { toast } from '@hoplet/ui/toast'
import { Screen } from '../components/Screen'
import { formatBytes, formatTime, hostOf, sentence } from '../lib/format'
import { errorText, type ResourceKind, type Server, type SystemInfo } from '../lib/ipc'
import { useSnapshot } from '../lib/useSnapshot'
import { ResourceView } from './ResourceView'

const URGENCY: Record<Tone, number> = { fail: 0, warn: 1, busy: 2, ok: 3, idle: 4 }

export function ServerView({
  server,
  resource,
  onBack,
  onOpen,
  onRepair,
  onForget,
}: {
  server: Server
  resource: { kind: ResourceKind; target: string } | null
  onBack: () => void
  onOpen: (kind: ResourceKind, target: string) => void
  onRepair: () => void
  onForget: () => Promise<void>
}) {
  const snapshot = useSnapshot(server.id)
  const [tab, setTab] = useState(0)
  const [removing, setRemoving] = useState(false)
  const [refreshing, setRefreshing] = useState(false)
  const { data, at, live, loading, error, block } = snapshot

  const status = block
    ? block === 'revoked'
      ? 'Access revoked'
      : 'Certificate changed'
    : live
      ? `Live · ${formatTime(at!)}`
      : loading
        ? 'Connecting'
        : at
          ? `Offline · ${formatTime(at)}`
          : 'Offline'

  async function refresh() {
    setRefreshing(true)
    await snapshot.refresh()
    setRefreshing(false)
  }

  if (resource) {
    return (
      <ResourceView
        server={server}
        kind={resource.kind}
        target={resource.target}
        snapshot={snapshot}
        status={status}
        onBack={onBack}
      />
    )
  }

  const rows = (
    tab === 0
      ? (data?.apps ?? []).map((a) => ({ ...a, detail: a.project_name }))
      : (data?.databases ?? []).map((d) => ({ ...d, detail: `${d.project_name} · ${sentence(d.engine)} ${d.version}` }))
  ).sort((a, b) => URGENCY[statusTone(a.status)] - URGENCY[statusTone(b.status)] || a.name.localeCompare(b.name))
  const kind: ResourceKind = tab === 0 ? 'app' : 'database'

  const ResourceIcon = tab === 0 ? Box : DatabaseIcon
  return (
    <Screen
      title={server.name}
      subtitle={<span aria-live="polite">{status}</span>}
      onBack={onBack}
      actions={
        block ? null : (
          <Button variant="ghost" className="size-11 shrink-0 px-0" aria-label="Refresh" onClick={() => void refresh()}>
            <RefreshCw
              className={`size-4.5 ${refreshing ? 'animate-spin motion-reduce:animate-none' : ''}`}
              aria-hidden
            />
          </Button>
        )
      }
    >
      {block ? (
        <div role="alert" className="rounded-xl border border-fail/30 bg-destructive-light p-4">
          <h2 className="flex items-center gap-2 text-subtitle font-medium text-fail-text">
            <TriangleAlert className="size-4 shrink-0" aria-hidden />
            {status}
          </h2>
          <p className="mt-1">
            {block === 'revoked'
              ? 'Saved data for this server was removed from this device.'
              : 'Nothing is sent until you confirm the new certificate by pairing again.'}
          </p>
          <Button className="mt-3 h-11 w-full" onClick={onRepair}>
            Pair again
          </Button>
        </div>
      ) : error ? (
        <p role="alert" className="break-words rounded-xl bg-card px-4 py-3 text-caption text-muted-foreground">
          {error}
        </p>
      ) : null}

      {data ? (
        <>
          {data.system ? <Stats system={data.system} /> : null}
          <Tabs selectedIndex={tab} onSelect={setTab}>
            <TabsItem index={0} label={`Apps ${data.apps.length}`} />
            <TabsItem index={1} label={`Databases ${data.databases.length}`} />
          </Tabs>
          {rows.length ? (
            <ul
              key={kind}
              className="screen-body divide-y divide-border/80 overflow-hidden rounded-xl bg-card shadow-[var(--shadow-2)]"
            >
              {rows.map((row) => (
                <li key={row.id}>
                  <button
                    type="button"
                    onClick={() => onOpen(kind, row.id)}
                    className="flex min-h-16 w-full items-center gap-3 px-4 py-2.5 text-left outline-none active:bg-active focus-visible:ring-2 focus-visible:ring-inset focus-visible:ring-[color:var(--focus-ring)]"
                  >
                    <ResourceIcon className="resource-icon" aria-hidden />
                    <div className="min-w-0 flex-1">
                      <div className="truncate font-medium">{row.name}</div>
                      <div className="truncate text-caption text-muted-foreground">{row.detail}</div>
                    </div>
                    <Status tone={statusTone(row.status)}>{sentence(row.status)}</Status>
                    <ChevronRight className="size-4 shrink-0 text-muted-foreground" aria-hidden />
                  </button>
                </li>
              ))}
            </ul>
          ) : (
            <EmptyState icon={tab === 0 ? Box : DatabaseIcon} title={tab === 0 ? 'No apps' : 'No databases'} />
          )}
        </>
      ) : loading ? (
        <div className="space-y-4" aria-label="Loading server">
          <div className="h-32 animate-pulse rounded-xl bg-card" />
          <div className="h-48 animate-pulse rounded-xl bg-card" />
        </div>
      ) : block ? null : (
        <EmptyState
          icon={TriangleAlert}
          title="No saved data"
          action={
            <Button className="h-11" onClick={() => void refresh()}>
              Retry
            </Button>
          }
        />
      )}

      <details className="rounded-xl border border-border px-4">
        <summary className="cursor-pointer py-3 font-medium">Server details</summary>
        <div className="truncate font-mono text-caption text-muted-foreground">{hostOf(server.url)}</div>
        {server.pin ? (
          <div className="mt-1 break-all font-mono text-caption text-muted-foreground">Pinned {server.pin}</div>
        ) : null}
        <Button variant="destructive" className="my-3 h-11 w-full" onClick={() => setRemoving(true)}>
          Forget server
        </Button>
      </details>

      <ConfirmDialog
        open={removing}
        onOpenChange={setRemoving}
        title="Forget server"
        description="This clears local access and cached data. Revoke this phone separately under Paired devices in the dashboard."
        target={server.name}
        confirmLabel="Hold to forget"
        onConfirm={async () => {
          try {
            await onForget()
          } catch (cause) {
            toast.error(errorText(cause))
            throw cause
          }
        }}
      />
    </Screen>
  )
}

function Stats({ system }: { system: SystemInfo }) {
  const items = [
    ['CPU', Math.round(system.cpu_percent), (n: number) => n + '%', 100],
    ['Memory', system.memory_used, formatBytes, system.memory_total],
    ['Disk', system.disk_used, formatBytes, system.disk_total],
    ['Apps running', system.apps_running, String, system.apps_total],
  ] as const
  return (
    <>
      {system.proxy_ready ? null : (
        <p role="alert" className="rounded-xl border border-warn/40 bg-warn/10 px-4 py-3">
          Proxy is not ready
        </p>
      )}
      <dl className="grid grid-cols-2 gap-px overflow-hidden rounded-xl bg-border/80 shadow-[var(--shadow-2)]">
        {items.map(([label, value, format, total]) => (
          <div key={label} className="min-w-0 bg-card px-4 py-3">
            <dt className="text-caption text-muted-foreground">{label}</dt>
            <dd className="flex min-h-17 flex-col items-start tabular-nums">
              <SlidingNumber className="text-title font-semibold" value={value} format={format} />
              {label !== 'CPU' && <span className="block text-caption text-muted-foreground">of {format(total)}</span>}
              <div className="mt-auto h-1 w-full overflow-hidden rounded-full bg-border">
                <div
                  className="h-full rounded-full bg-foreground motion-safe:transition-[width]"
                  style={{ width: total ? Math.min(100, (value / total) * 100) + '%' : 0 }}
                />
              </div>
            </dd>
          </div>
        ))}
      </dl>
    </>
  )
}
