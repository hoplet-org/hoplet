import { useQuery } from '@tanstack/react-query'
import { createFileRoute, Link } from '@tanstack/react-router'
import { Boxes, ChevronRight, Pin, PinOff, Plus } from 'lucide-react'
import { useMemo, useState } from 'react'
import type { Schemas } from '@/api/client'
import { appsQuery, databasesQuery, meQuery, projectsQuery } from '@/api/queries'
import { Page, Panel } from '@hoplet/ui/app/page'
import { NewProjectDialog } from '@/components/app/project-dialogs'
import { EmptyState, ErrorState, Status } from '@/components/app/state'
import { Tooltip } from '@hoplet/ui/tooltip'
import { Button } from '@/components/ui/button'
import { Skeleton } from '@/components/ui/skeleton'
import { timeAgo } from '@/lib/format'
import { hasRole } from '@/lib/nav'
import { usePreferences } from '@/lib/preferences'
import {
  createEmptyProjectCounts,
  recordProjectService,
  summarizeProjectHealth,
  type ProjectServiceCounts,
} from '@/lib/project-health'
import { cn } from '@hoplet/ui/lib/utils'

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
    const map = new Map<string, ProjectServiceCounts>()
    const get = (id: string) => {
      let s = map.get(id)
      if (!s) map.set(id, (s = createEmptyProjectCounts()))
      return s
    }
    for (const app of apps.data ?? []) {
      if (app.parent_app_id) continue
      recordProjectService(get(app.project_id), 'app', app.status, app.updated_at)
    }
    for (const db of databases.data ?? []) {
      recordProjectService(get(db.project_id), 'database', db.status, db.created_at)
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
        <EmptyState bordered icon={Boxes} title="No projects yet" action={newProject}>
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

function ProjectRow({
  project,
  summary,
  loading,
}: {
  project: Project
  summary?: ProjectServiceCounts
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
  const chips = loading ? [] : summarizeProjectHealth(empty ? undefined : summary)
  const primaryChip = chips[0]
  const extraChips = chips.slice(1)
  const extraChipSummary = extraChips.map((c) => c.label).join(', ')

  return (
    <li className="group/project flex items-center gap-2 pr-3 transition-colors hover:bg-hover">
      <Link
        to="/projects/$projectId"
        params={{ projectId: project.id }}
        className="grid min-w-0 flex-1 grid-cols-[minmax(0,1fr)] items-center gap-x-4 gap-y-1 py-3.5 pr-1 pl-4 outline-none focus-visible:bg-hover sm:grid-cols-[minmax(0,1fr)_8rem_9.5rem] md:grid-cols-[minmax(0,1fr)_8rem_9.5rem_8.5rem]"
      >
        <div className="min-w-0">
          <div className="flex flex-wrap items-center gap-2">
            <span className="truncate text-subtitle font-medium text-foreground">{project.name}</span>
            {showSlug ? (
              <span className="truncate font-mono text-caption text-muted-foreground">{project.slug}</span>
            ) : null}
          </div>
          {project.description ? (
            <div className="mt-0.5 truncate text-caption text-muted-foreground">{project.description}</div>
          ) : null}
          {primaryChip ? (
            <div className="mt-1 flex flex-wrap items-center gap-x-2 gap-y-0.5 sm:hidden">
              <Status tone={primaryChip.tone} size="compact" variant="ghost" className="text-caption text-muted-foreground tabular-nums">
                {primaryChip.label}
              </Status>
              {extraChips.length > 0 ? (
                <span className="text-caption text-muted-foreground tabular-nums" title={extraChipSummary}>
                  +{extraChips.length}
                </span>
              ) : null}
            </div>
          ) : null}
        </div>

        <span className="hidden shrink-0 text-right text-caption whitespace-nowrap text-muted-foreground tabular-nums sm:inline">
          {empty ? 'No services' : counts.join(' · ')}
        </span>

        <span className="hidden shrink-0 items-center justify-start gap-2 sm:flex">
          {primaryChip ? (
            <>
              <Status tone={primaryChip.tone} size="compact" variant="ghost" className="justify-start text-caption text-muted-foreground tabular-nums">
                {primaryChip.label}
              </Status>
              {extraChips.length > 0 ? (
                <Tooltip content={extraChipSummary}>
                  <span className="text-caption text-muted-foreground tabular-nums">+{extraChips.length}</span>
                </Tooltip>
              ) : null}
            </>
          ) : null}
        </span>

        <time
          dateTime={summary?.lastChange ?? project.created_at}
          className="hidden shrink-0 text-right text-caption whitespace-nowrap text-muted-foreground tabular-nums md:block"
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
            'grid size-7 shrink-0 place-items-center rounded-md text-muted-foreground transition-opacity hover:bg-surface hover:text-foreground pointer-coarse:opacity-100',
            pinned ? 'text-primary opacity-100' : 'opacity-35 hover:opacity-100 group-hover/project:opacity-100 focus-visible:opacity-100',
          )}
        >
          {pinned ? <PinOff className="size-3.5" strokeWidth={1.75} /> : <Pin className="size-3.5" strokeWidth={1.75} />}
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
