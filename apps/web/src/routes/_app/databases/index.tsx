import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import { Link, createFileRoute } from '@tanstack/react-router'
import { Activity, Archive, ChevronDown, ChevronRight, Database as DatabaseIcon, Ellipsis, KeyRound, Play, Plus, Square, Trash2, X } from 'lucide-react'
import { Fragment, useRef, useState } from 'react'
import { api, unwrap, type Schemas } from '@/api/client'
import { databaseEnginesQuery, databasesQuery, meQuery, projectsQuery } from '@/api/queries'
import { BackupsSheet } from '@/components/app/backups-sheet'
import { CopyButton } from '@/components/app/copy-button'
import { NewDatabaseDialog } from '@/components/app/new-database-dialog'
import { UsagePanel } from '@/components/app/usage'
import { Page, Panel } from '@hoplet/ui/app/page'
import { EngineMark } from '@/components/app/service-icons'
import { EmptyState, ErrorState, Status } from '@/components/app/state'
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from '@hoplet/ui/dialog'
import {
  DropdownContent,
  DropdownMenu,
  DropdownSeparator,
  DropdownTrigger,
  MenuItem,
} from '@hoplet/ui/dropdown'
import { ConfirmDialog } from '@hoplet/ui/confirm-dialog'
import { KeyReveal } from '@hoplet/ui/key-reveal'
import { Tooltip } from '@hoplet/ui/tooltip'
import { Table, TableBody, TableCell, TableHead, TableHeader, TableRow } from '@hoplet/ui/table'
import { Button } from '@/components/ui/button'
import { Skeleton } from '@/components/ui/skeleton'
import { timeAgo } from '@/lib/format'
import { hasRole } from '@/lib/nav'
import { DATABASE_STATUS } from '@/lib/status'
import { cn } from '@hoplet/ui/lib/utils'

type Database = Schemas['Database']
type Engine = Schemas['DatabaseEngine']

export const Route = createFileRoute('/_app/databases/')({
  staticData: { crumb: 'Databases' },
  loader: ({ context }) => {
    void context.queryClient.prefetchQuery(databasesQuery)
    void context.queryClient.prefetchQuery(databaseEnginesQuery)
  },
  component: DatabasesPage,
})

function DatabasesPage() {
  const databases = useQuery(databasesQuery)
  const engines = useQuery(databaseEnginesQuery)
  const projects = useQuery(projectsQuery)
  const { data: me } = useQuery(meQuery)
  const canEdit = me ? hasRole(me.role, 'developer') : false
  const canDelete = me ? hasRole(me.role, 'admin') : false

  const [creating, setCreating] = useState(false)
  const [connecting, setConnecting] = useState<Database | null>(null)
  const [deleting, setDeleting] = useState<Database | null>(null)
  const [stopping, setStopping] = useState<Database | null>(null)
  const [backingUp, setBackingUp] = useState<Database | null>(null)
  const [inspectedUsageId, setInspectedUsageId] = useState<string | null>(null)
  const inspectedDb = databases.data?.find((d) => d.id === inspectedUsageId) ?? null

  const queryClient = useQueryClient()
  const refresh = () => queryClient.invalidateQueries({ queryKey: databasesQuery.queryKey })
  const start = useMutation({
    mutationFn: (id: string) => unwrap(api.POST('/api/v1/databases/{id}/start', { params: { path: { id } } })),
    meta: { success: 'Database starting' },
    onSettled: refresh,
  })
  const stop = useMutation({
    mutationFn: (id: string) => unwrap(api.POST('/api/v1/databases/{id}/stop', { params: { path: { id } } })),
    meta: { success: 'Database stopped', quietError: true },
    onSettled: refresh,
  })

  const engineLabel = (engine: Engine) => engines.data?.find((e) => e.engine === engine)?.label ?? engine
  const hasProjects = (projects.data?.length ?? 0) > 0
  const newButton = canEdit ? (
    <Button onClick={() => setCreating(true)} disabled={!hasProjects}>
      <Plus data-icon="inline-start" />
      New database
    </Button>
  ) : undefined

  return (
    <Page
      title="Databases"
      actions={databases.data?.length ? newButton : undefined}
    >
      {databases.isPending ? (
        <Panel>
          <div className="space-y-2">
            {Array.from({ length: 3 }, (_, i) => (
              <Skeleton key={i} className="h-9" />
            ))}
          </div>
        </Panel>
      ) : databases.isError ? (
        <ErrorState error={databases.error} onRetry={() => void databases.refetch()} />
      ) : databases.data.length === 0 ? (
        <EmptyState
          bordered
          icon={DatabaseIcon}
          title="No databases"
          action={
            hasProjects || !canEdit ? (
              newButton
            ) : (
              <Button nativeButton={false} render={<Link to="/projects" />}>
                Create a project first
              </Button>
            )
          }
        >
          Private PostgreSQL, MySQL, MariaDB, Redis, or MongoDB instances reachable only inside their project.
        </EmptyState>
      ) : (
        <Panel flush>
          <Table>
            <TableHeader>
              <TableRow>
                <TableHead className="pl-4">Name</TableHead>
                <TableHead>Status</TableHead>
                <TableHead className="hidden md:table-cell">Project</TableHead>
                <TableHead className="hidden sm:table-cell">Internal address</TableHead>
                <TableHead className="hidden lg:table-cell">Created</TableHead>
                <TableHead className="w-20 pr-4">
                  <span className="sr-only">Actions</span>
                </TableHead>
              </TableRow>
            </TableHeader>
            <TableBody>
              {databases.data.map((db, index) => {
                const look = DATABASE_STATUS[db.status]
                const usageOpen = inspectedDb?.id === db.id
                return (
                  <Fragment key={db.id}>
                    <TableRow index={index} className={cn(usageOpen && 'bg-active/60', db.error && 'border-b-0')}>
                      <TableCell className="pl-4">
                        <div className="flex items-center gap-2.5">
                          <span className="grid size-7 shrink-0 place-items-center rounded-md bg-muted text-muted-foreground">
                            <EngineMark engine={db.engine} className="size-[18px]" />
                          </span>
                          <div className="min-w-0">
                            <button
                              type="button"
                              onClick={() => setInspectedUsageId((prev) => (prev === db.id ? null : db.id))}
                              aria-expanded={usageOpen}
                              className="inline-flex max-w-52 items-center gap-1 text-left font-medium text-foreground underline-offset-2 hover:underline focus-visible:underline focus-visible:outline-none"
                            >
                              <span className="truncate">{db.name}</span>
                              {usageOpen ? (
                                <ChevronDown className="size-3.5 shrink-0 text-muted-foreground" strokeWidth={1.75} aria-hidden="true" />
                              ) : (
                                <ChevronRight className="size-3.5 shrink-0 text-muted-foreground/60" strokeWidth={1.75} aria-hidden="true" />
                              )}
                            </button>
                            <span className="block text-caption text-muted-foreground">
                              {engineLabel(db.engine)} {db.version}
                              <span className="md:hidden">
                                {' · '}
                                <Link
                                  to="/projects/$projectId"
                                  params={{ projectId: db.project_id }}
                                  className="underline-offset-2 hover:text-foreground hover:underline"
                                >
                                  {db.project_name}
                                </Link>
                              </span>
                            </span>
                          </div>
                        </div>
                      </TableCell>
                      <TableCell>
                        <Status tone={look.tone} size="compact">{look.label}</Status>
                      </TableCell>
                      <TableCell className="hidden text-muted-foreground md:table-cell">
                        <Link
                          to="/projects/$projectId"
                          params={{ projectId: db.project_id }}
                          className="underline-offset-4 hover:text-foreground hover:underline focus-visible:underline focus-visible:outline-none"
                        >
                          {db.project_name}
                        </Link>
                      </TableCell>
                      <TableCell className="hidden sm:table-cell">
                        <span className="inline-flex items-center gap-1">
                          <code className="font-mono text-caption text-foreground">
                            {db.host}:{db.port}
                          </code>
                          <CopyButton value={`${db.host}:${db.port}`} label="Copy address" />
                        </span>
                      </TableCell>
                      <TableCell className="hidden whitespace-nowrap text-caption text-muted-foreground tabular-nums lg:table-cell">
                        {timeAgo(db.created_at)}
                      </TableCell>
                      <TableCell className="pr-4 text-right">
                        <div className="inline-flex items-center justify-end gap-1">
                          <Tooltip content={usageOpen ? 'Hide usage history' : 'View usage history'}>
                            <Button
                              variant="ghost"
                              size="icon-sm"
                              aria-label={`${usageOpen ? 'Hide' : 'Show'} usage for ${db.name}`}
                              aria-expanded={usageOpen}
                              onClick={() => setInspectedUsageId((prev) => (prev === db.id ? null : db.id))}
                              className={usageOpen ? 'text-foreground' : 'text-muted-foreground'}
                            >
                              <Activity />
                            </Button>
                          </Tooltip>
                          {canEdit ? (
                            <DropdownMenu>
                              <DropdownTrigger
                                render={<Button variant="ghost" size="icon-sm" aria-label={`Actions for ${db.name}`} />}
                              >
                                <Ellipsis />
                              </DropdownTrigger>
                              <DropdownContent align="end" className="w-48">
                                <MenuItem
                                  index={0}
                                  icon={Activity}
                                  label={usageOpen ? 'Hide usage' : 'Usage'}
                                  onSelect={() => setInspectedUsageId((prev) => (prev === db.id ? null : db.id))}
                                />
                                <MenuItem
                                  index={1}
                                  icon={KeyRound}
                                  label="Connection details"
                                  onSelect={() => setConnecting(db)}
                                />
                                <MenuItem
                                  index={2}
                                  icon={Archive}
                                  label="Backups"
                                  onSelect={() => setBackingUp(db)}
                                />
                                {db.status === 'running' ? (
                                  <MenuItem
                                    index={3}
                                    icon={Square}
                                    label="Stop"
                                    disabled={stop.isPending}
                                    onSelect={() => setStopping(db)}
                                  />
                                ) : (
                                  <MenuItem
                                    index={3}
                                    icon={Play}
                                    label="Start"
                                    disabled={db.status === 'creating' || start.isPending}
                                    onSelect={() => start.mutate(db.id)}
                                  />
                                )}
                                {canDelete ? (
                                  <>
                                    <DropdownSeparator />
                                    <MenuItem
                                      index={4}
                                      icon={Trash2}
                                      label="Delete database"
                                      destructive
                                      disabled={db.status === 'creating'}
                                      onSelect={() => setDeleting(db)}
                                    />
                                  </>
                                ) : null}
                              </DropdownContent>
                            </DropdownMenu>
                          ) : null}
                        </div>
                      </TableCell>
                    </TableRow>
                    {db.error ? (
                      <TableRow className={cn('bg-fail/[0.03] hover:bg-fail/[0.05]', usageOpen && 'bg-active/60')}>
                        <TableCell colSpan={6} className="px-4 py-2 text-caption whitespace-normal text-fail-text">
                          {db.error}
                        </TableCell>
                      </TableRow>
                    ) : null}
                  </Fragment>
                )
              })}
            </TableBody>
          </Table>
        </Panel>
      )}

      {inspectedDb ? (
        <UsagePanel
          key={inspectedDb.id}
          target={{ kind: 'database', id: inspectedDb.id }}
          title={
            <span className="inline-flex items-center gap-2">
              <span>Usage · {inspectedDb.name}</span>
              <span className="text-caption font-normal text-muted-foreground">
                {engineLabel(inspectedDb.engine)} {inspectedDb.version}
              </span>
            </span>
          }
          extraAction={
            <Button
              variant="ghost"
              size="icon-sm"
              aria-label={`Close usage for ${inspectedDb.name}`}
              onClick={() => setInspectedUsageId(null)}
            >
              <X />
            </Button>
          }
        />
      ) : null}

      <NewDatabaseDialog open={creating} onOpenChange={setCreating} />
      <ConnectionDialog database={connecting} onClose={() => setConnecting(null)} />
      <DeleteDialog database={deleting} onClose={() => setDeleting(null)} />
      <ConfirmDialog
        open={stopping !== null}
        onOpenChange={(open) => (open ? undefined : setStopping(null))}
        tone="warning"
        icon={Square}
        title={`Stop ${stopping?.name ?? 'database'}?`}
        description="Apps using this database cannot reach it until it is started again."
        confirmLabel="Stop"
        onConfirm={async () => {
          if (stopping) await stop.mutateAsync(stopping.id)
        }}
      />
      <BackupsSheet
        database={backingUp && (databases.data?.find((d) => d.id === backingUp.id) ?? backingUp)}
        canBackup={canEdit}
        canManage={canDelete}
        onClose={() => setBackingUp(null)}
      />
    </Page>
  )
}

export function ConnectionDialog({ database, onClose }: { database: Database | null; onClose: () => void }) {
  return (
    <Dialog open={database !== null} onOpenChange={(open) => (open ? undefined : onClose())}>
      <DialogContent size="lg">
        {database ? <ConnectionDetails key={database.id} database={database} onClose={onClose} /> : null}
      </DialogContent>
    </Dialog>
  )
}

function ConnectionDetails({ database: db, onClose }: { database: Database; onClose: () => void }) {
  const [shown, setShown] = useState(false)
  const reveal = useMutation({
    mutationFn: () => unwrap(api.POST('/api/v1/databases/{id}/reveal', { params: { path: { id: db.id } } })),
    // The credentials must not outlive the dialog in the mutation cache.
    gcTime: 0,
  })
  const inFlight = useRef<Promise<unknown> | null>(null)
  // One request fills both secret rows.
  const fetchSecret = async () => {
    const request = (inFlight.current ??= reveal.mutateAsync())
    try {
      await request
    } finally {
      if (inFlight.current === request) inFlight.current = null
    }
  }
  const setRevealed = (next: boolean) => {
    setShown(next)
    if (!next) {
      inFlight.current = null
      reveal.reset()
    }
  }

  const rows: { label: string; value: string }[] = [
    { label: 'Host', value: db.host },
    { label: 'Port', value: String(db.port) },
    { label: 'User', value: db.username },
    { label: 'Database', value: db.db_name },
  ]
  const secretRows = [
    { label: 'Password', name: 'password', value: reveal.data?.password },
    { label: 'URL', name: 'url', value: reveal.data?.url },
  ]

  return (
    <>
      <DialogHeader>
        <DialogTitle>Connect to {db.name}</DialogTitle>
        <DialogDescription>
          Private to apps in {db.project_name}. Store the URL as a secret env var (e.g. <code className="font-mono">DATABASE_URL</code>).
        </DialogDescription>
      </DialogHeader>
      <dl className="divide-y divide-border/80 border-y border-border/80 text-body">
        {rows.map((row) => (
          <div key={row.label} className="flex min-h-10 items-center gap-3 py-1 pr-1 pl-0">
            <dt className="w-20 shrink-0 text-muted-foreground">{row.label}</dt>
            <dd className="min-w-0 flex-1 overflow-x-auto whitespace-nowrap">
              <code className="font-mono text-caption">{row.value}</code>
            </dd>
            <CopyButton value={row.value} label={`Copy ${row.label.toLowerCase()}`} />
          </div>
        ))}
        {secretRows.map((row) => (
          <div key={row.name} className="flex min-h-10 items-center gap-3 py-1 pr-1 pl-0">
            <dt className="w-20 shrink-0 text-muted-foreground">{row.label}</dt>
            <dd className="min-w-0 flex-1">
              <KeyReveal
                size="compact"
                aria-label={row.name}
                value={row.value}
                onReveal={fetchSecret}
                revealed={shown}
                onRevealedChange={setRevealed}
              />
            </dd>
          </div>
        ))}
      </dl>
      {db.host_port ? (
        <p className="text-caption text-muted-foreground">
          Localhost port <code className="font-mono">127.0.0.1:{db.host_port}</code> (use an SSH tunnel from your machine).
        </p>
      ) : null}
      <DialogFooter>
        <Button onClick={onClose}>Done</Button>
      </DialogFooter>
    </>
  )
}

function DeleteDialog({ database, onClose }: { database: Database | null; onClose: () => void }) {
  const queryClient = useQueryClient()
  const remove = useMutation({
    mutationFn: (id: string) => unwrap(api.DELETE('/api/v1/databases/{id}', { params: { path: { id } } })),
    meta: { success: 'Database deleted', quietError: true },
    onSuccess: () => queryClient.invalidateQueries({ queryKey: databasesQuery.queryKey }),
  })

  return (
    <ConfirmDialog
      open={database !== null}
      onOpenChange={(open) => (open ? undefined : onClose())}
      title={`Delete “${database?.name ?? ''}”?`}
      description="The database, its data, and all backups on this server will be permanently erased. Off-site copies stay in backup storage."
      target={database?.name}
      requireTypedTarget
      confirmLabel="Delete database"
      cancelLabel="Keep database"
      onConfirm={async () => {
        if (database) await remove.mutateAsync(database.id)
      }}
    />
  )
}
