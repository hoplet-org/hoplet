import { isCatalogStack } from '@hoplet/ui/lib/catalog'
import { useQuery } from '@tanstack/react-query'
import { Link, createFileRoute, notFound, useNavigate } from '@tanstack/react-router'
import {
  AppWindow,
  Archive,
  ChevronDown,
  ChevronRight,
  Database,
  Ellipsis,
  GitBranch,
  KeyRound,
  LayoutGrid,
  Package,
  Pencil,
  Pin,
  PinOff,
  Plus,
  Trash2,
} from 'lucide-react'
import { useMemo, useState } from 'react'
import type { Schemas } from '@/api/client'
import {
  appsQuery,
  databasesQuery,
  meQuery,
  projectPlansQuery,
  projectSpecQuery,
  projectsQuery,
} from '@/api/queries'
import { BackupsSheet } from '@/components/app/backups-sheet'
import { CopyButton } from '@/components/app/copy-button'
import { NewAppDialog } from '@/components/app/new-app-dialog'
import { NewDatabaseDialog } from '@/components/app/new-database-dialog'
import {
  ProjectApprovalsTab,
  ProjectDriftTab,
  ProjectRevisionsTab,
  ProjectSecretsTab,
  ProjectTomlTab,
} from '@/components/app/project-config-panels'
import { Page, Panel } from '@hoplet/ui/app/page'
import { DeleteProjectDialog, EditProjectDialog } from '@/components/app/project-dialogs'
import { EngineMark } from '@/components/app/service-icons'
import { EmptyState, ErrorState, Status } from '@/components/app/state'
import { Tabs, TabsItem } from '@hoplet/ui/tabs'
import {
  DropdownContent,
  DropdownMenu,
  DropdownSeparator,
  DropdownTrigger,
  MenuItem,
} from '@hoplet/ui/dropdown'
import { Tooltip } from '@hoplet/ui/tooltip'
import { Button } from '@/components/ui/button'
import { Skeleton } from '@/components/ui/skeleton'
import { timeAgo } from '@/lib/format'
import { appSortRank } from '@/lib/monitoring'
import { hasRole } from '@/lib/nav'
import { usePreferences } from '@/lib/preferences'
import { APP_STATUS, DATABASE_STATUS } from '@/lib/status'
import { cn } from '@hoplet/ui/lib/utils'
import { ConnectionDialog } from '@/routes/_app/databases/index'

type App = Schemas['App']
type Db = Schemas['Database']

type ProjectSectionTab = 'services' | 'toml' | 'revisions' | 'secrets' | 'approvals' | 'drift'

const VALID_PROJECT_TABS: readonly ProjectSectionTab[] = [
  'services',
  'toml',
  'revisions',
  'secrets',
  'approvals',
  'drift',
]

export const Route = createFileRoute('/_app/projects/$projectId')({
  validateSearch: (search: Record<string, unknown>): { tab?: ProjectSectionTab } => {
    const raw = typeof search.tab === 'string' ? search.tab : undefined
    return raw && (VALID_PROJECT_TABS as readonly string[]).includes(raw)
      ? { tab: raw as ProjectSectionTab }
      : {}
  },
  loader: async ({ context, params }) => {
    void context.queryClient.prefetchQuery(appsQuery)
    void context.queryClient.prefetchQuery(databasesQuery)
    const projects = await context.queryClient.ensureQueryData(projectsQuery)
    const project = projects.find((p) => p.id === params.projectId)
    if (!project) throw notFound()
    return { crumb: project.name, parents: [{ label: 'Projects', to: '/projects' }] }
  },
  notFoundComponent: () => (
    <Page title="Project not found">
      <EmptyState
        bordered
        icon={LayoutGrid}
        title="This project doesn’t exist"
        action={
          <Button nativeButton={false} render={<Link to="/projects" />} variant="outline">
            All projects
          </Button>
        }
      >
        It may have been deleted, or the link is wrong.
      </EmptyState>
    </Page>
  ),
  errorComponent: ({ error, reset }) => (
    <div className="mx-auto w-full max-w-6xl px-4 py-6 md:px-8 md:py-8">
      <ErrorState error={error} onRetry={reset} />
    </div>
  ),
  component: ProjectPage,
})

function ProjectPage() {
  const { projectId } = Route.useParams()
  const { tab: searchTab } = Route.useSearch()
  const navigate = useNavigate()
  const projects = useQuery(projectsQuery)
  const apps = useQuery(appsQuery)
  const databases = useQuery(databasesQuery)
  const { data: me } = useQuery(meQuery)
  const { isProjectPinned, togglePinnedProject } = usePreferences()
  const canEdit = me ? hasRole(me.role, 'developer') : false
  const canDelete = me ? hasRole(me.role, 'admin') : false

  const [addingApp, setAddingApp] = useState(false)
  const [addingDb, setAddingDb] = useState(false)
  const [deleting, setDeleting] = useState(false)
  const [editing, setEditing] = useState(false)
  const [connectingDb, setConnectingDb] = useState<Db | null>(null)
  const [backingUpDb, setBackingUpDb] = useState<Db | null>(null)
  const sectionTab: ProjectSectionTab = searchTab ?? 'services'
  const setSectionTab = (next: ProjectSectionTab) => {
    void navigate({
      to: '/projects/$projectId',
      params: { projectId },
      search: next === 'services' ? {} : { tab: next },
      replace: true,
    })
  }
  const specHead = useQuery(projectSpecQuery(projectId))
  const specPlans = useQuery(projectPlansQuery(projectId))
  const pendingPlansCount = (specPlans.data ?? []).filter((p) => p.approval_status === 'pending').length

  const project = projects.data?.find((p) => p.id === projectId) ?? null
  const projectApps = useMemo(
    () =>
      (apps.data ?? [])
        .filter((a) => a.project_id === projectId && !a.parent_app_id)
        .sort((a, b) => appSortRank(a) - appSortRank(b) || b.updated_at.localeCompare(a.updated_at)),
    [apps.data, projectId],
  )
  const projectDbs = useMemo(
    () => (databases.data ?? []).filter((d) => d.project_id === projectId),
    [databases.data, projectId],
  )

  if (!project) {
    if (projects.isPending) return <Skeleton className="m-8 h-40" />
    return (
      <Page title="Project not found">
        <EmptyState
          bordered
          icon={Package}
          title="This project is gone"
          action={
            <Button nativeButton={false} render={<Link to="/projects" />}>
              All projects
            </Button>
          }
        >
          It was deleted, or it belongs to another organization.
        </EmptyState>
      </Page>
    )
  }

  const create = canEdit ? (
    <DropdownMenu>
      <DropdownTrigger render={<Button />}>
        <Plus data-icon="inline-start" />
        Create service
        <ChevronDown data-icon="inline-end" className="opacity-70" />
      </DropdownTrigger>
      <DropdownContent align="end" className="w-56">
        <MenuItem index={0} icon={AppWindow} label="App" onSelect={() => setAddingApp(true)} />
        <MenuItem index={1} icon={Database} label="Database" onSelect={() => setAddingDb(true)} />
        <DropdownSeparator />
        <MenuItem
          index={2}
          icon={LayoutGrid}
          label="From template"
          onSelect={() => void navigate({ to: '/catalog', search: { project: project.id } })}
        />
      </DropdownContent>
    </DropdownMenu>
  ) : null

  const pending = apps.isPending || databases.isPending
  const error = apps.error ?? databases.error
  const empty = !pending && !error && projectApps.length === 0 && projectDbs.length === 0

  const projectTabs = [
    { id: 'services' as const, label: 'Services' },
    { id: 'toml' as const, label: 'hoplet.toml' },
    { id: 'revisions' as const, label: 'Revisions' },
    { id: 'secrets' as const, label: 'Secrets' },
    {
      id: 'approvals' as const,
      label: `Approvals${pendingPlansCount > 0 ? ` (${pendingPlansCount})` : ''}`,
    },
    { id: 'drift' as const, label: 'Drift' },
  ]
  const tabIdx = Math.max(
    0,
    projectTabs.findIndex((t) => t.id === sectionTab),
  )

  return (
    <Page
      title={project.name}
      description={
        project.description || specHead.data ? (
          <span className="inline-flex flex-wrap items-center gap-x-2.5 gap-y-1">
            {project.description ? <span>{project.description}</span> : null}
            {specHead.data ? (
              <Link
                to="/projects/$projectId"
                params={{ projectId }}
                search={{ tab: 'toml' }}
                className="font-mono text-caption text-muted-foreground tabular-nums underline-offset-4 hover:text-foreground hover:underline focus-visible:underline focus-visible:outline-none"
              >
                hoplet.toml · rev {specHead.data.revision}
              </Link>
            ) : null}
          </span>
        ) : undefined
      }
      actions={
        <div className="flex items-center gap-1.5">
          <Tooltip content={isProjectPinned(project.id) ? 'Unpin from sidebar' : 'Pin to sidebar'}>
            <Button
              variant="ghost"
              size="icon"
              aria-label={isProjectPinned(project.id) ? 'Unpin project from sidebar' : 'Pin project to sidebar'}
              aria-pressed={isProjectPinned(project.id)}
              onClick={() => togglePinnedProject(project.id)}
              className={isProjectPinned(project.id) ? 'text-primary' : undefined}
            >
              {isProjectPinned(project.id) ? <PinOff /> : <Pin />}
            </Button>
          </Tooltip>
          {canEdit ? (
            <DropdownMenu>
              <DropdownTrigger render={<Button variant="ghost" size="icon" aria-label="Project actions" />}>
                <Ellipsis />
              </DropdownTrigger>
              <DropdownContent align="end" className="w-48">
                <MenuItem index={0} icon={Pencil} label="Edit project" onSelect={() => setEditing(true)} />
                {canDelete ? (
                  <>
                    <DropdownSeparator />
                    <MenuItem
                      index={1}
                      icon={Trash2}
                      label="Delete project"
                      destructive
                      onSelect={() => setDeleting(true)}
                    />
                  </>
                ) : null}
              </DropdownContent>
            </DropdownMenu>
          ) : null}
          {empty ? null : create}
        </div>
      }
    >
      <div className="-mx-4 overflow-x-auto px-4 md:mx-0 md:px-0">
        <Tabs
          variant="underline"
          selectedIndex={tabIdx}
          onSelect={(i) => {
            const next = projectTabs[i]
            if (next) setSectionTab(next.id)
          }}
          aria-label="Project sections"
          className="w-full"
        >
          {projectTabs.map((t, i) => (
            <TabsItem
              key={t.id}
              index={i}
              label={t.label}
              className={t.id === 'approvals' && pendingPlansCount > 0 ? 'tabular-nums' : undefined}
            />
          ))}
        </Tabs>
      </div>

      {sectionTab === 'toml' ? (
        <ProjectTomlTab projectId={project.id} projectSlug={project.slug} />
      ) : sectionTab === 'revisions' ? (
        <ProjectRevisionsTab projectId={project.id} canEdit={canEdit} />
      ) : sectionTab === 'secrets' ? (
        <ProjectSecretsTab key={project.id} projectId={project.id} canEdit={canEdit} canReveal={canDelete} />
      ) : sectionTab === 'approvals' ? (
        <ProjectApprovalsTab projectId={project.id} canApprove={canDelete} />
      ) : sectionTab === 'drift' ? (
        <ProjectDriftTab projectId={project.id} canEdit={canEdit} apps={projectApps} />
      ) : pending ? (
        <Panel flush>
          {Array.from({ length: 3 }, (_, i) => (
            <div key={i} className="flex items-center gap-3 border-b border-border/80 px-4 py-3 last:border-0">
              <Skeleton className="size-8 rounded-md" />
              <Skeleton className="h-4 w-48" />
            </div>
          ))}
        </Panel>
      ) : error ? (
        <ErrorState
          error={error}
          onRetry={() => {
            void apps.refetch()
            void databases.refetch()
          }}
        />
      ) : empty ? (
        <FirstService
          canEdit={canEdit}
          onApp={() => setAddingApp(true)}
          onDb={() => setAddingDb(true)}
          projectId={project.id}
        />
      ) : (
        <div className="grid gap-6">
          <Panel flush title="Apps">
            {projectApps.length ? (
              <ul className="divide-y divide-border/80">
                {projectApps.map((app) => (
                  <AppRow key={app.id} app={app} />
                ))}
              </ul>
            ) : canEdit ? (
              <InlineAdd onClick={() => setAddingApp(true)}>Add an app</InlineAdd>
            ) : (
              <p className="px-4 py-3 text-body text-muted-foreground">No apps yet.</p>
            )}
          </Panel>
          <Panel flush title="Databases">
            {projectDbs.length ? (
              <ul className="divide-y divide-border/80">
                {projectDbs.map((db) => (
                  <DbRow
                    key={db.id}
                    db={db}
                    canEdit={canEdit}
                    onConnect={() => setConnectingDb(db)}
                    onBackups={() => setBackingUpDb(db)}
                  />
                ))}
              </ul>
            ) : canEdit ? (
              <InlineAdd onClick={() => setAddingDb(true)}>Add a database</InlineAdd>
            ) : (
              <p className="px-4 py-3 text-body text-muted-foreground">No databases yet.</p>
            )}
          </Panel>
        </div>
      )}

      <NewAppDialog project={addingApp ? project : null} onClose={() => setAddingApp(false)} />
      <NewDatabaseDialog open={addingDb} onOpenChange={setAddingDb} projectId={project.id} />
      <EditProjectDialog project={editing ? project : null} onClose={() => setEditing(false)} />
      <DeleteProjectDialog
        project={deleting ? project : null}
        databases={projectDbs}
        projects={projects.data ?? []}
        onClose={() => setDeleting(false)}
        onDeleted={() => void navigate({ to: '/projects' })}
      />
      <ConnectionDialog database={connectingDb} onClose={() => setConnectingDb(null)} />
      <BackupsSheet
        database={backingUpDb && (databases.data?.find((d) => d.id === backingUpDb.id) ?? backingUpDb)}
        canBackup={canEdit}
        canManage={canDelete}
        onClose={() => setBackingUpDb(null)}
      />
    </Page>
  )
}

function InlineAdd({ onClick, children }: { onClick: () => void; children: string }) {
  return (
    <button
      type="button"
      onClick={onClick}
      className="flex w-full items-center gap-2 px-4 py-3 text-left text-body text-muted-foreground transition-colors outline-none hover:bg-hover hover:text-foreground focus-visible:bg-hover"
    >
      <Plus className="size-3.5" aria-hidden="true" />
      {children}
    </button>
  )
}

/** The empty project: the three ways in, laid out as the next step. */
function FirstService({
  canEdit,
  onApp,
  onDb,
  projectId,
}: {
  canEdit: boolean
  onApp: () => void
  onDb: () => void
  projectId: string
}) {
  if (!canEdit) {
    return (
      <EmptyState bordered icon={LayoutGrid} title="Nothing in this project yet">
        A developer or admin can add apps and databases here.
      </EmptyState>
    )
  }
  const row =
    'group flex w-full items-center gap-3 px-4 py-3.5 text-left outline-none transition-colors hover:bg-hover focus-visible:bg-hover'
  return (
    <Panel
      flush
      title="Add your first service"
      description="Apps and databases in this project share a private network."
    >
      <ul className="divide-y divide-border/80">
        <li>
          <button type="button" onClick={onApp} className={row}>
            <ServiceIcon>
              <AppWindow className="size-4" strokeWidth={1.75} aria-hidden="true" />
            </ServiceIcon>
            <span className="min-w-0 flex-1">
              <span className="block text-body font-medium text-foreground">App</span>
              <span className="block text-caption text-muted-foreground">GitHub repo, Git URL, or Docker image.</span>
            </span>
            <ChevronRight className="size-4 shrink-0 text-muted-foreground/60 transition-transform group-hover:translate-x-0.5" aria-hidden="true" />
          </button>
        </li>
        <li>
          <button type="button" onClick={onDb} className={row}>
            <ServiceIcon>
              <Database className="size-4" strokeWidth={1.75} aria-hidden="true" />
            </ServiceIcon>
            <span className="min-w-0 flex-1">
              <span className="block text-body font-medium text-foreground">Database</span>
              <span className="block text-caption text-muted-foreground">Postgres, MySQL, MariaDB, Redis, or MongoDB.</span>
            </span>
            <ChevronRight className="size-4 shrink-0 text-muted-foreground/60 transition-transform group-hover:translate-x-0.5" aria-hidden="true" />
          </button>
        </li>
        <li>
          <Link to="/catalog" search={{ project: projectId }} className={row}>
            <ServiceIcon>
              <LayoutGrid className="size-4" strokeWidth={1.75} aria-hidden="true" />
            </ServiceIcon>
            <span className="min-w-0 flex-1">
              <span className="block text-body font-medium text-foreground">Template</span>
              <span className="block text-caption text-muted-foreground">One-click self-hosted apps from the catalog.</span>
            </span>
            <ChevronRight className="size-4 shrink-0 text-muted-foreground/60 transition-transform group-hover:translate-x-0.5" aria-hidden="true" />
          </Link>
        </li>
      </ul>
    </Panel>
  )
}

function ServiceIcon({ children, className }: { children: React.ReactNode; className?: string }) {
  return (
    <span className={cn('grid size-8 shrink-0 place-items-center rounded-lg bg-muted text-muted-foreground', className)}>
      {children}
    </span>
  )
}

function AppRow({ app }: { app: App }) {
  const look = app.sleeping
    ? { tone: 'idle' as const, label: 'Sleeping' }
    : APP_STATUS[app.status]
  const Source = app.source_kind === 'git' ? GitBranch : Package
  const rawSource =
    app.source_kind === 'git'
      ? app.git_url
        ? `${app.git_url.replace(/^https?:\/\/(www\.)?(github\.com\/)?/, '').replace(/\.git$/, '')}${app.git_branch ? ` · ${app.git_branch}` : ''}`
        : ''
      : app.source_kind === 'local'
        ? isCatalogStack(app) ? 'Catalog' : 'Local upload (hoplet up)'
        : (app.image ?? '')
  return (
    <li>
      <Link
        to="/apps/$appId"
        params={{ appId: app.id }}
        className="group grid grid-cols-[minmax(0,1fr)_auto_1rem] items-center gap-x-3 px-4 py-3 transition-colors outline-none hover:bg-hover focus-visible:bg-hover md:grid-cols-[minmax(0,1fr)_minmax(0,14rem)_8rem_4rem] lg:grid-cols-[minmax(0,1fr)_minmax(0,14rem)_8rem_8rem_4rem]"
      >
        <div className="flex min-w-0 items-center gap-3">
          <ServiceIcon>
            <AppWindow className="size-4" strokeWidth={1.75} aria-hidden="true" />
          </ServiceIcon>
          <div className="min-w-0 flex-1">
            <div className="truncate text-body font-medium text-foreground">{app.name}</div>
            {rawSource ? (
              <div className="flex items-center gap-1.5 text-caption text-muted-foreground">
                <Source className="size-3.5 shrink-0" strokeWidth={1.75} aria-hidden="true" />
                <span className="truncate font-mono">{rawSource}</span>
              </div>
            ) : app.source_kind !== 'local' ? (
              <div className="truncate text-caption text-muted-foreground">No image configured</div>
            ) : null}
          </div>
        </div>
        <span className="hidden truncate font-mono text-caption text-muted-foreground md:block">
          {app.domains[0] ?? ''}
          {app.domains.length > 1 ? ` +${app.domains.length - 1}` : ''}
        </span>
        <span className="hidden text-right text-caption whitespace-nowrap text-muted-foreground tabular-nums lg:block">
          {timeAgo(app.updated_at)}
        </span>
        <Status tone={look.tone} size="compact" className="shrink-0 justify-start">
          {look.label}
        </Status>
        <span className="flex shrink-0 justify-end">
          <ChevronRight className="size-4 text-muted-foreground/60 transition-transform group-hover:translate-x-0.5" aria-hidden="true" />
        </span>
      </Link>
    </li>
  )
}

function DbRow({
  db,
  canEdit,
  onConnect,
  onBackups,
}: {
  db: Db
  canEdit: boolean
  onConnect: () => void
  onBackups: () => void
}) {
  const look = DATABASE_STATUS[db.status]
  const address = `${db.host}:${db.port}`
  return (
    <li className="px-4 py-3">
      <div className="grid grid-cols-[minmax(0,1fr)_auto] items-center gap-x-3 gap-y-2 md:grid-cols-[minmax(0,1fr)_minmax(0,14rem)_8rem_4rem] lg:grid-cols-[minmax(0,1fr)_minmax(0,14rem)_8rem_8rem_4rem]">
        <div className="flex min-w-0 items-center gap-3">
          <ServiceIcon>
            <EngineMark engine={db.engine} className="size-[18px]" />
          </ServiceIcon>
          <div className="min-w-0 flex-1">
            <div className="truncate text-body font-medium text-foreground">{db.name}</div>
            <div className="hidden items-center gap-1 text-caption text-muted-foreground sm:flex">
              <span className="truncate font-mono">{address}</span>
              <CopyButton value={address} label="Copy address" />
            </div>
          </div>
        </div>
        <span className="hidden text-caption text-muted-foreground md:block">
          {db.engine} {db.version}
        </span>
        <span className="hidden lg:block" aria-hidden="true" />
        <Status tone={look.tone} size="compact" className="shrink-0 justify-start">
          {look.label}
        </Status>
        <div className="hidden shrink-0 items-center justify-end gap-1 md:flex">
          {canEdit ? (
            <>
              <Tooltip content="Connection details">
                <Button variant="ghost" size="icon-sm" aria-label={`Connection details for ${db.name}`} onClick={onConnect}>
                  <KeyRound />
                </Button>
              </Tooltip>
              <Tooltip content="Backups">
                <Button variant="ghost" size="icon-sm" aria-label={`Backups for ${db.name}`} onClick={onBackups}>
                  <Archive />
                </Button>
              </Tooltip>
            </>
          ) : (
            <Link
              to="/databases"
              className="text-caption text-muted-foreground underline-offset-4 hover:text-foreground hover:underline"
              aria-label={`Manage ${db.name}`}
            >
              Manage
            </Link>
          )}
        </div>
      </div>

      {/* Narrow viewports: keep host:port untruncated beside CopyButton and actions */}
      <div className="mt-2 flex flex-wrap items-center justify-between gap-2 pl-11 sm:hidden">
        <div className="flex min-w-0 items-center gap-1 text-caption text-muted-foreground">
          <span className="font-mono">{address}</span>
          <CopyButton value={address} label="Copy address" />
        </div>
        <span className="text-caption text-muted-foreground">
          {db.engine} {db.version}
        </span>
      </div>
      <div className="mt-1.5 flex items-center justify-end gap-1 md:hidden">
        {canEdit ? (
          <>
            <Tooltip content="Connection details">
              <Button variant="ghost" size="icon-sm" aria-label={`Connection details for ${db.name}`} onClick={onConnect}>
                <KeyRound />
              </Button>
            </Tooltip>
            <Tooltip content="Backups">
              <Button variant="ghost" size="icon-sm" aria-label={`Backups for ${db.name}`} onClick={onBackups}>
                <Archive />
              </Button>
            </Tooltip>
          </>
        ) : (
          <Link
            to="/databases"
            className="text-caption text-muted-foreground underline-offset-4 hover:text-foreground hover:underline"
            aria-label={`Manage ${db.name}`}
          >
            Manage
          </Link>
        )}
      </div>
    </li>
  )
}
