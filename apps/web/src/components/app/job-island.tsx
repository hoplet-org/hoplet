import { useQueries, useQuery, useQueryClient } from '@tanstack/react-query'
import { useNavigate } from '@tanstack/react-router'
import { useEffect, useState, useSyncExternalStore } from 'react'
import type { Schemas } from '@/api/client'
import { appsQuery, backupsQuery, databasesQuery, deploymentsQuery } from '@/api/queries'
import { StatusIsland, type IslandTask } from '@hoplet/ui/status-island'
import { DEPLOYMENT_JOB, deploymentInProgress } from '@/lib/status'

const SUCCESS_LINGER_MS = 30_000

/** Databases whose cached backup list shows one running. There is no server-wide backup list. */
function useDatabasesBackingUp(): string[] {
  const cache = useQueryClient().getQueryCache()
  const ids = useSyncExternalStore(
    (notify) => cache.subscribe(notify),
    () =>
      cache
        .findAll({ queryKey: ['databases'] })
        .filter(
          ({ queryKey, state }) =>
            queryKey[2] === 'backups' &&
            (state.data as Schemas['Backup'][] | undefined)?.some((b) => b.status === 'running'),
        )
        .map((q) => String(q.queryKey[1]))
        .sort()
        .join(','),
  )
  return ids ? ids.split(',') : []
}

/** Adds ids to a set that only grows, so a job stays listed after it finishes. */
function useRemembered(ids: string[]): ReadonlySet<string> {
  const [seen, setSeen] = useState<ReadonlySet<string>>(new Set())
  if (ids.some((id) => !seen.has(id))) setSeen(new Set([...seen, ...ids]))
  return seen
}

/** Running and just-finished deployments and backups, shown in the app header. */
export function JobIsland() {
  const navigate = useNavigate()

  // No idle polling of its own: server events invalidate these keys.
  const apps = useQuery({
    ...appsQuery,
    refetchInterval: (q) => (q.state.data?.some((a) => a.status === 'deploying') ? 2_000 : false),
  })
  const activeApps = useRemembered((apps.data ?? []).filter((a) => a.status === 'deploying').map((a) => a.id))
  // A deleted app drops out, so its deployments are not asked for again.
  const appIds = [...activeApps].filter((id) => apps.data?.some((a) => a.id === id))
  const deployments = useQueries({ queries: appIds.map((id) => deploymentsQuery(id)) })
  const all = deployments.flatMap((q) => q.data ?? [])
  const jobIds = useRemembered(all.filter((d) => deploymentInProgress(d.status)).map((d) => d.id))

  const databaseIds = [...useRemembered(useDatabasesBackingUp())]
  const backups = useQueries({ queries: databaseIds.map((id) => backupsQuery(id)) })
  const allBackups = backups.flatMap((q) => q.data ?? [])
  const backupIds = useRemembered(allBackups.filter((b) => b.status === 'running').map((b) => b.id))
  const databases = useQuery({ ...databasesQuery, enabled: databaseIds.length > 0, refetchInterval: false })

  const [dismissed, setDismissed] = useState<ReadonlySet<string>>(new Set())
  const dismiss = (id: string) => setDismissed((old) => new Set([...old, id]))

  const tasks: IslandTask[] = [
    ...all
      .filter((d) => jobIds.has(d.id))
      .map((d): IslandTask => {
        const app = apps.data?.find((a) => a.id === d.app_id)
        return {
          id: d.id,
          label: `Deploy ${app?.name ?? 'app'}`,
          detail: (d.status === 'failed' && d.error) || d.commit_msg || app?.project_name,
          status: DEPLOYMENT_JOB[d.status],
          startedAt: d.started_at ?? d.created_at,
          finishedAt: d.finished_at,
          onOpen: () => void navigate({ to: '/apps/$appId/deployments', params: { appId: d.app_id } }),
        }
      }),
    ...allBackups
      .filter((b) => backupIds.has(b.id))
      .map((b): IslandTask => ({
        id: b.id,
        label: `Back up ${databases.data?.find((db) => db.id === b.database_id)?.name ?? 'database'}`,
        detail: b.error ?? undefined,
        status: b.status === 'running' ? 'running' : b.status === 'ok' ? 'success' : 'error',
        startedAt: b.created_at,
        finishedAt: b.finished_at,
        onOpen: () => void navigate({ to: '/databases' }),
      })),
  ].filter((t) => !dismissed.has(t.id))

  const succeeded = tasks
    .filter((t) => t.status === 'success')
    .map((t) => t.id)
    .join(',')

  // One timer per job, started when its success is first seen.
  const [timers] = useState(() => new Map<string, number>())
  useEffect(() => {
    for (const id of succeeded ? succeeded.split(',') : []) {
      if (!timers.has(id)) timers.set(id, window.setTimeout(() => dismiss(id), SUCCESS_LINGER_MS))
    }
  }, [succeeded, timers])
  useEffect(
    () => () => {
      timers.forEach((t) => window.clearTimeout(t))
      timers.clear()
    },
    [timers],
  )

  return <StatusIsland tasks={tasks} onDismiss={dismiss} />
}
