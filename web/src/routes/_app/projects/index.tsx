import { useQuery } from '@tanstack/react-query'
import { createFileRoute, Link } from '@tanstack/react-router'
import { Boxes, ChevronRight, Pin, PinOff, Plus } from 'lucide-react'
import { useMemo, useState } from 'react'
import type { Schemas } from '@/api/client'
import { appsQuery, databasesQuery, meQuery, projectsQuery } from '@/api/queries'
import { Page, Panel } from '@rig/ui/app/page'
import { NewProjectDialog } from '@/components/app/project-dialogs'
import { EmptyState, ErrorState, Status, type Tone } from '@/components/app/state'
import { Tooltip } from '@rig/ui/tooltip'
import { Button } from '@/components/ui/button'
import { Skeleton } from '@/components/ui/skeleton'
import { timeAgo } from '@/lib/format'
import { hasRole } from '@/lib/nav'
import { usePreferences } from '@/lib/preferences'
import { APP_STATUS, DATABASE_STATUS } from '@/lib/status'
import { cn } from '@rig/ui/lib/utils'

type Project = Schemas['Project']

export const Route = createFileRoute('/_app/projects/')({
  staticData: { crumb: 'Projects' },
  loader: ({ context }) => {
    void context.queryClient.prefetchQuery(projectsQuery)
    void context.queryClient.prefetchQuery(appsQuery)
    void context.queryClient.prefetchQuery(databasesQuery)
  },
  component: ProjectsPage,
})

interface Summary {
  apps: number
  databases: number
  /** Worst tone among the project's services. */
  tone: Tone | null
  issues: number
  lastChange: string | null
}

const TONE_RANK: Record<Tone, number> = { fail: 4, warn: 3, busy: 2, ok: 1, idle: 0 }

function normalizedSlug(name: string) {
  return name
    .toLowerCase()
    .replace(/[^a-z0-9]+/g, '-')
    .replace(/^-+|-+$/g, '')
}

function ProjectsPage() {
  const projects = useQuery(projectsQuery)
  const apps = useQuery(appsQuery)
  const databases = useQuery(databasesQuery)
  const { data: me } = useQuery(meQuery)
  const canEdit = me ? hasRole(me.role, 'developer') : false
  const [creating, setCreating] = useState(false)

  const summaries = useMemo(() => {
    const map = new Map<string, Summary>()
    const get = (id: string) => {
      let s = map.get(id)
      if (!s) map.set(id, (s = { apps: 0, databases: 0, tone: null, issues: 0, lastChange: null }))
      return s
    }
    const note = (s: Summary, tone: Tone, at: string | null | undefined) => {
      if (s.tone === null || TONE_RANK[tone] > TONE_RANK[s.tone]) s.tone = tone
      if (tone === 'fail' || tone === 'warn') s.issues += 1
      if (at && (!s.lastChange || at > s.lastChange)) s.lastChange = at
    }
    for (const app of apps.data ?? []) {
      if (app.parent_app_id) continue
      const s = get(app.project_id)
      s.apps += 1
      note(s, APP_STATUS[app.status].tone, app.updated_at)
    }
    for (const db of databases.data ?? []) {
      const s = get(db.project_id)
      s.databases += 1
      note(s, DATABASE_STATUS[db.status].tone, db.created_at)
    }
    return map
  }, [apps.data, databases.data])

  const newProject = canEdit ? (
    <Button onClick={() => setCreating(true)}>
      <Plus data-icon="inline-start" />
      New project
    </Button>
  ) : undefined

  const pending = projects.isPending
  const error = projects.error

  return (
    <Page title="Projects" actions={projects.data?.length ? newProject : undefined}>
      {pending ? (
        <Panel flush>
          <div className="divide-y divide-border/80">
            {Array.from({ length: 3 }, (_, i) => (
              <div key={i} className="flex items-center gap-4 px-4 py-3.5">
                <Skeleton className="h-5 w-48" />
                <Skeleton className="ml-auto h-4 w-28" />
              </div>
            ))}
          </div>
        </Panel>
      ) : error ? (
        <ErrorState error={error} onRetry={() => void projects.refetch()} />
      ) : projects.data!.length === 0 ? (
        <EmptyState icon={Boxes} title="No projects yet" action={newProject}>
          {canEdit
            ? 'Create a project to group the apps and databases of a service on a shared private network.'
            : 'Ask an admin or developer to create a project.'}
        </EmptyState>
      ) : (
        <Panel flush>
          <ul className="divide-y divide-border/80">
            {projects.data!.map((project) => (
              <ProjectRow
                key={project.id}
                project={project}
                summary={summaries.get(project.id)}
                loading={apps.isPending || databases.isPending}
              />
            ))}
          </ul>
        </Panel>
      )}

      <NewProjectDialog open={creating} onOpenChange={setCreating} />
    </Page>
  )
}

function statusLabel(summary: Summary | undefined, empty: boolean): { tone: Tone; label: string } | null {
  if (empty) return { tone: 'idle', label: 'Empty' }
  if (!summary?.tone) return null
  if (summary.issues > 0) return { tone: summary.tone, label: `${summary.issues} issue${summary.issues === 1 ? '' : 's'}` }
  if (summary.tone === 'busy') return { tone: 'busy', label: 'Deploying' }
  if (summary.tone === 'ok') return { tone: 'ok', label: 'Healthy' }
  return { tone: 'idle', label: 'Idle' }
}

function ProjectRow({
  project,
  summary,
  loading,
}: {
  project: Project
  summary?: Summary
  loading: boolean
}) {
  const { isProjectPinned, togglePinnedProject } = usePreferences()
  const pinned = isProjectPinned(project.id)
  const apps = summary?.apps ?? project.app_count
  const dbs = summary?.databases ?? 0
  const empty = !loading && apps === 0 && dbs === 0
  const counts = [
    `${apps} app${apps === 1 ? '' : 's'}`,
    loading ? null : `${dbs} database${dbs === 1 ? '' : 's'}`,
  ].filter(Boolean)
  const showSlug = !project.description && project.slug !== normalizedSlug(project.name)
  const state = statusLabel(summary, empty)

  return (
    <li className="group/project flex items-center gap-2 pr-3 transition-colors hover:bg-hover">
      <Link
        to="/projects/$projectId"
        params={{ projectId: project.id }}
        className="flex min-w-0 flex-1 items-center gap-4 py-3.5 pr-1 pl-4 outline-none focus-visible:bg-hover"
      >
        <div className="min-w-0 flex-1">
          <div className="flex flex-wrap items-center gap-2">
            <span className="truncate text-[14.5px] font-medium text-foreground">{project.name}</span>
            {showSlug ? (
              <span className="truncate font-mono text-[12px] text-muted-foreground">{project.slug}</span>
            ) : null}
          </div>
          {project.description ? (
            <div className="mt-0.5 truncate text-[12.5px] text-muted-foreground">{project.description}</div>
          ) : null}
        </div>

        <span className="hidden shrink-0 text-[12.5px] text-muted-foreground tabular-nums sm:inline">
          {empty ? 'No services' : counts.join(' · ')}
        </span>

        {state ? (
          <Status tone={state.tone} variant="ghost" className="w-24 shrink-0 justify-end text-[12.5px] text-muted-foreground">
            {state.label}
          </Status>
        ) : null}

        <time
          dateTime={summary?.lastChange ?? project.created_at}
          className="hidden w-24 shrink-0 text-right text-[12px] text-muted-foreground tabular-nums md:block"
        >
          {timeAgo(summary?.lastChange ?? project.created_at)}
        </time>
      </Link>

      <Tooltip content={pinned ? 'Unpin from sidebar' : 'Pin to sidebar'}>
        <button
          type="button"
          aria-label={pinned ? `Unpin ${project.name}` : `Pin ${project.name}`}
          aria-pressed={pinned}
          onClick={() => togglePinnedProject(project.id)}
          className={cn(
            'grid size-7 shrink-0 place-items-center rounded-md text-muted-foreground transition-opacity hover:bg-surface hover:text-foreground',
            pinned ? 'text-primary opacity-100' : 'opacity-0 group-hover/project:opacity-100 focus-visible:opacity-100',
          )}
        >
          {pinned ? <PinOff className="size-3.5" /> : <Pin className="size-3.5" />}
        </button>
      </Tooltip>

      <Link
        to="/projects/$projectId"
        params={{ projectId: project.id }}
        tabIndex={-1}
        aria-hidden="true"
        className="shrink-0 p-1 text-muted-foreground/60 transition-transform group-hover/project:translate-x-0.5"
      >
        <ChevronRight className="size-4" />
      </Link>
    </li>
  )
}
