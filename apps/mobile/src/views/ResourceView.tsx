import { Box, Database, Play, RotateCw, Square } from 'lucide-react'
import { useState } from 'react'
import { Status, statusTone } from '@hoplet/ui/app/state'
import { Button } from '@hoplet/ui/button'
import { ConfirmDialog } from '@hoplet/ui/confirm-dialog'
import { toast } from '@hoplet/ui/toast'
import { Screen } from '../components/Screen'
import { formatTime, sentence } from '../lib/format'
import { blockFrom, errorText, ipc, type Operation, type ResourceKind, type Server } from '../lib/ipc'
import type { useSnapshot } from '../lib/useSnapshot'

export function ResourceView({
  server,
  kind,
  target,
  snapshot,
  status,
  onBack,
}: {
  server: Server
  kind: ResourceKind
  target: string
  snapshot: ReturnType<typeof useSnapshot>
  status: string
  onBack: () => void
}) {
  const [busy, setBusy] = useState<Operation | null>(null)
  const [confirming, setConfirming] = useState<'stop' | 'restart' | null>(null)
  const { data, live, block, error } = snapshot

  const app = kind === 'app' ? data?.apps.find((a) => a.id === target) : undefined
  const database = kind === 'database' ? data?.databases.find((d) => d.id === target) : undefined
  const resource = app ?? database

  if (!resource) {
    return (
      <Screen title={kind === 'app' ? 'App' : 'Database'} subtitle={status} onBack={onBack}>
        <p className="text-muted-foreground">
          {block ? status : snapshot.loading ? 'Loading' : `This ${kind} is no longer on the server.`}
        </p>
      </Screen>
    )
  }

  const state = resource.status.toLowerCase()
  const stopped = ['stopped', 'failed', 'crashed', 'created', 'idle'].includes(state)

  async function run(operation: Operation) {
    setBusy(operation)
    try {
      await ipc.action({ id: server.id, kind, target, operation })
      toast.success(`${sentence(operation)} requested for ${resource!.name}`)
      await snapshot.refresh()
    } catch (cause) {
      const reason = blockFrom(cause)
      if (reason) snapshot.setBlock(reason)
      else throw cause
    } finally {
      setBusy(null)
    }
  }

  const facts: [string, string | null | undefined][] = [
    ['Project', resource.project_name],
    ...(database
      ? ([
          ['Engine', `${sentence(database.engine)} ${database.version}`],
          ['Error', database.error],
        ] as [string, string | null | undefined][])
      : []),
    ['Address', app?.primary_url],
    ['Branch', app?.git_branch],
    ['Port', app?.port ? String(app.port) : null],
    ['Memory limit', app?.memory_mb ? `${app.memory_mb} MB` : null],
    ['Last crash', app?.last_crash ? `${formatTime(Date.parse(app.last_crash.at))} · ${app.last_crash.reason}` : null],
    ['Restarts', app?.last_crash ? String(app.last_crash.restarts) : null],
  ]

  const pending = state === 'creating' || state === 'deploying'
  const disabled = !live || busy !== null || pending

  const Icon = kind === 'app' ? Box : Database
  return (
    <Screen title={resource.name} subtitle={status} onBack={onBack}>
      <div className="flex min-h-18 items-center gap-3 rounded-xl bg-card px-4 shadow-[var(--shadow-2)]">
        <Icon className="resource-icon" aria-hidden />
        <span className="flex-1 font-medium">{kind === 'app' ? 'App' : 'Database'}</span>
        <Status tone={statusTone(resource.status)}>{sentence(resource.status)}</Status>
      </div>

      <dl className="divide-y divide-border/80 overflow-hidden rounded-xl bg-card shadow-[var(--shadow-2)]">
        {facts
          .filter(([, value]) => value)
          .map(([label, value]) => (
            <div key={label} className="flex items-start justify-between gap-4 px-4 py-3">
              <dt className="shrink-0 text-muted-foreground">{label}</dt>
              <dd className="min-w-0 select-text break-words text-right tabular-nums">{value}</dd>
            </div>
          ))}
      </dl>

      {!live ? (
        <p className="text-caption text-muted-foreground">{error ?? 'Actions need a live connection.'}</p>
      ) : null}

      <div className="flex flex-col gap-3">
        {server.role === 'viewer' ? (
          <p className="text-caption text-muted-foreground">This phone has read-only access.</p>
        ) : stopped ? (
          <Button
            className="h-12"
            leadingIcon={Play}
            loading={busy === 'start'}
            disabled={disabled}
            onClick={() => void run('start').catch((cause) => toast.error(errorText(cause)))}
          >
            Start
          </Button>
        ) : (
          <>
            {kind === 'app' ? (
              <Button
                variant="secondary"
                className="h-12"
                leadingIcon={RotateCw}
                loading={busy === 'restart'}
                disabled={disabled}
                onClick={() => setConfirming('restart')}
              >
                Restart
              </Button>
            ) : null}
            <Button
              variant="destructive"
              className="h-12"
              leadingIcon={Square}
              loading={busy === 'stop'}
              disabled={disabled}
              onClick={() => setConfirming('stop')}
            >
              Stop
            </Button>
          </>
        )}
      </div>

      <ConfirmDialog
        open={confirming !== null}
        onOpenChange={(open) => !open && setConfirming(null)}
        tone={confirming === 'restart' ? 'warning' : 'danger'}
        icon={confirming === 'restart' ? RotateCw : Square}
        title={`${confirming === 'restart' ? 'Restart' : 'Stop'} ${kind}`}
        description={
          confirming === 'restart'
            ? 'It may be unavailable while it restarts.'
            : `It stays unavailable until started again.`
        }
        target={resource.name}
        confirmLabel={confirming === 'restart' ? 'Hold to restart' : 'Hold to stop'}
        confirmDisabled={!live || pending}
        onConfirm={() => run(confirming!)}
      />
    </Screen>
  )
}
