import { ChevronRight, Plus, Server as ServerIcon } from 'lucide-react'
import { Logo } from '@hoplet/ui/app/logo'
import { EmptyState } from '@hoplet/ui/app/state'
import { Button } from '@hoplet/ui/button'
import { Screen } from '../components/Screen'
import { readCache } from '../lib/cache'
import { formatTime, hostOf } from '../lib/format'
import type { Server } from '../lib/ipc'

export function ServersView({
  servers,
  error,
  onRetry,
  onPair,
  onOpen,
}: {
  servers: Server[] | null
  error: string | null
  onRetry: () => void
  onPair: () => void
  onOpen: (id: string) => void
}) {
  return (
    <Screen
      title="Hoplet"
      leading={<Logo className="ml-1 size-7 shrink-0" />}
      actions={
        servers?.length ? (
          <Button variant="ghost" className="size-11 shrink-0 px-0" aria-label="Pair server" onClick={onPair}>
            <Plus className="size-5" aria-hidden />
          </Button>
        ) : null
      }
    >
      {error ? (
        <div
          role="alert"
          className="flex items-center justify-between gap-3 rounded-xl border border-fail/30 bg-destructive-light px-4 py-3"
        >
          <span className="min-w-0 break-words text-fail-text">{error}</span>
          <Button variant="secondary" className="h-11 shrink-0" onClick={onRetry}>
            Retry
          </Button>
        </div>
      ) : null}

      {servers === null ? (
        error ? null : (
          <div className="h-20 animate-pulse rounded-xl bg-card" aria-label="Loading servers" />
        )
      ) : servers.length === 0 ? (
        <EmptyState
          icon={ServerIcon}
          title="No servers"
          action={
            <Button className="h-11 px-5" onClick={onPair}>
              Pair server
            </Button>
          }
        />
      ) : (
        <>
          <div className="flex items-baseline justify-between">
            <h2 className="text-3xl font-semibold tracking-tight">Servers</h2>
            <span className="font-mono text-caption text-muted-foreground">{servers.length} paired</span>
          </div>
          <ul className="divide-y divide-border/80 overflow-hidden rounded-xl bg-card shadow-[var(--shadow-2)]">
            {servers.map((server) => {
              const cached = readCache(server.id)
              const system = cached?.data.system
              return (
                <li key={server.id}>
                  <button
                    type="button"
                    onClick={() => onOpen(server.id)}
                    className="flex min-h-18 w-full items-center gap-3 px-4 py-3 text-left outline-none active:bg-active focus-visible:ring-2 focus-visible:ring-inset focus-visible:ring-[color:var(--focus-ring)]"
                  >
                    <ServerIcon className="resource-icon" aria-hidden />
                    <div className="min-w-0 flex-1">
                      <div className="truncate text-subtitle font-medium">{server.name}</div>
                      <div className="truncate font-mono text-caption text-muted-foreground">{hostOf(server.url)}</div>
                      {cached ? (
                        <div className="mt-0.5 truncate text-caption tabular-nums text-muted-foreground">
                          {system ? `${system.apps_running}/${system.apps_total} apps running · ` : ''}
                          Seen {formatTime(cached.at)}
                        </div>
                      ) : null}
                    </div>
                    <ChevronRight className="size-4 shrink-0 text-muted-foreground" aria-hidden />
                  </button>
                </li>
              )
            })}
          </ul>
        </>
      )}
    </Screen>
  )
}
