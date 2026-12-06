import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import { createFileRoute, Link } from '@tanstack/react-router'
import { ExternalLink, GitBranch, Play, Plus, Trash2 } from 'lucide-react'
import { useState, type FormEvent } from 'react'
import { api, unwrap } from '@/api/client'
import { appPreviewsQuery, meQuery } from '@/api/queries'
import { Panel } from '@rig/ui/app/page'
import { EmptyState, ErrorState, Status } from '@/components/app/state'
import { Field, FieldLabel } from '@rig/ui/field'
import { Input } from '@rig/ui/input'
import {
  AlertDialog,
  AlertDialogAction,
  AlertDialogCancel,
  AlertDialogContent,
  AlertDialogDescription,
  AlertDialogFooter,
  AlertDialogHeader,
  AlertDialogTitle,
} from '@/components/ui/alert-dialog'
import { Button } from '@/components/ui/button'
import { Skeleton } from '@/components/ui/skeleton'
import { Spinner } from '@/components/ui/spinner'
import { timeAgo } from '@/lib/format'
import { hasRole } from '@/lib/nav'
import { APP_STATUS } from '@/lib/status'

export const Route = createFileRoute('/_app/apps/$appId/previews')({
  staticData: { crumb: 'Previews' },
  loader: ({ context, params }) => void context.queryClient.prefetchQuery(appPreviewsQuery(params.appId)),
  component: PreviewsPage,
})

function PreviewsPage() {
  const { appId } = Route.useParams()
  const queryClient = useQueryClient()
  const { data: me } = useQuery(meQuery)
  const canEdit = me ? hasRole(me.role, 'developer') : false
  const previews = useQuery(appPreviewsQuery(appId))

  const [name, setName] = useState('')
  const [branch, setBranch] = useState('')
  const [deletingName, setDeletingName] = useState<string | null>(null)

  const create = useMutation({
    mutationFn: () =>
      unwrap(
        api.POST('/api/v1/apps/{id}/previews', {
          params: { path: { id: appId } },
          body: { preview_name: name.trim().toLowerCase(), git_branch: branch.trim() || null },
        }),
      ),
    meta: { success: 'Preview created' },
    onSuccess: () => {
      setName('')
      setBranch('')
      void queryClient.invalidateQueries({ queryKey: ['apps', appId, 'previews'] })
    },
  })

  const remove = useMutation({
    mutationFn: (previewName: string) =>
      unwrap(
        api.DELETE('/api/v1/apps/{id}/previews/{name}', {
          params: { path: { id: appId, name: previewName } },
        }),
      ),
    meta: { success: 'Preview deleted' },
    onSuccess: () => {
      setDeletingName(null)
      void queryClient.invalidateQueries({ queryKey: ['apps', appId, 'previews'] })
    },
  })

  const wake = useMutation({
    mutationFn: (previewId: string) =>
      unwrap(api.POST('/api/v1/apps/{id}/wake', { params: { path: { id: previewId } } })),
    meta: { success: 'Waking preview' },
    onSuccess: () => void queryClient.invalidateQueries({ queryKey: ['apps', appId, 'previews'] }),
  })

  function onSubmit(e: FormEvent) {
    e.preventDefault()
    if (!name.trim()) return
    create.mutate()
  }

  return (
    <div className="grid gap-4">
      <div className="flex w-fit items-center gap-1 rounded-lg border border-border/80 bg-card/70 p-1 text-[13px]">
        <Link
          to="/apps/$appId/deployments"
          params={{ appId }}
          className="rounded-md px-3 py-1 font-medium text-muted-foreground transition-colors hover:text-foreground"
        >
          History
        </Link>
        <Link
          to="/apps/$appId/previews"
          params={{ appId }}
          className="rounded-md bg-active px-3 py-1 font-medium text-foreground transition-colors"
        >
          Previews
        </Link>
      </div>
      {canEdit ? (
        <Panel title="New preview environment" description="Spins up an isolated preview with auto-sleep and TTL expiry.">
          <form onSubmit={onSubmit} className="grid gap-3 sm:grid-cols-[1fr_1fr_auto] sm:items-end">
            <Field>
              <FieldLabel htmlFor="web-preview-name">Preview name</FieldLabel>
              <Input
                id="web-preview-name"
                value={name}
                onChange={(e) => setName(e.target.value)}
                placeholder="pr-42"
                className="font-mono"
                required
              />
            </Field>
            <Field>
              <FieldLabel htmlFor="web-preview-branch">Git branch (optional)</FieldLabel>
              <Input
                id="web-preview-branch"
                value={branch}
                onChange={(e) => setBranch(e.target.value)}
                placeholder="feat/checkout"
                className="font-mono"
              />
            </Field>
            <Button type="submit" disabled={create.isPending || !name.trim()}>
              {create.isPending ? <Spinner data-icon="inline-start" /> : <Plus data-icon="inline-start" />}
              Create preview
            </Button>
          </form>
        </Panel>
      ) : null}

      <Panel title="Active previews" flush>
        {previews.isPending ? (
          <div className="p-4 space-y-2">
            <Skeleton className="h-6 w-full" />
            <Skeleton className="h-6 w-2/3" />
          </div>
        ) : previews.isError ? (
          <div className="p-4">
            <ErrorState error={previews.error} onRetry={() => void previews.refetch()} />
          </div>
        ) : (previews.data ?? []).length === 0 ? (
          <div className="p-6">
            <EmptyState icon={GitBranch} title="No active previews">
              Create a preview above or run <code className="font-mono">rig up --preview pr-42</code>.
            </EmptyState>
          </div>
        ) : (
          <ul className="divide-y divide-border/80">
            {(previews.data ?? []).map((p) => {
              const look = APP_STATUS[p.status] ?? { tone: 'idle' as const, label: p.status }
              return (
                <li key={p.id} className="flex flex-wrap items-center justify-between gap-3 px-4 py-3">
                  <div className="min-w-0 space-y-1">
                    <div className="flex flex-wrap items-center gap-2">
                      <span className="font-mono text-[13.5px] font-medium">{p.preview_name}</span>
                      <Status tone={p.sleeping ? 'idle' : look.tone}>
                        {p.sleeping ? 'Sleeping' : look.label}
                      </Status>
                    </div>
                    <div className="flex flex-wrap items-center gap-3 text-[12px] text-muted-foreground">
                      {p.url ? (
                        <a
                          href={p.url}
                          target="_blank"
                          rel="noreferrer"
                          className="inline-flex items-center gap-1 font-mono text-foreground hover:underline"
                        >
                          {p.url}
                          <ExternalLink className="size-3" />
                        </a>
                      ) : null}
                      {p.expires_at ? <span>Expires {timeAgo(p.expires_at)}</span> : null}
                    </div>
                  </div>
                  <div className="flex items-center gap-2">
                    {p.sleeping && canEdit ? (
                      <Button
                        type="button"
                        variant="outline"
                        size="sm"
                        disabled={wake.isPending}
                        onClick={() => wake.mutate(p.id)}
                      >
                        <Play data-icon="inline-start" />
                        Wake
                      </Button>
                    ) : null}
                    {canEdit ? (
                      <Button
                        type="button"
                        variant="ghost"
                        size="icon-sm"
                        disabled={remove.isPending}
                        onClick={() => setDeletingName(p.preview_name)}
                        aria-label={`Delete preview ${p.preview_name}`}
                      >
                        <Trash2 className="size-4 text-fail" />
                      </Button>
                    ) : null}
                  </div>
                </li>
              )
            })}
          </ul>
        )}
      </Panel>

      <AlertDialog open={deletingName !== null} onOpenChange={(open) => !open && setDeletingName(null)}>
        <AlertDialogContent>
          <AlertDialogHeader>
            <AlertDialogTitle>Delete preview &ldquo;{deletingName}&rdquo;?</AlertDialogTitle>
            <AlertDialogDescription>
              Stops and removes this preview environment and its temporary route. Production is unaffected.
            </AlertDialogDescription>
          </AlertDialogHeader>
          <AlertDialogFooter>
            <AlertDialogCancel>Keep preview</AlertDialogCancel>
            <AlertDialogAction
              variant="destructive"
              disabled={remove.isPending}
              onClick={() => deletingName && remove.mutate(deletingName)}
            >
              Delete preview
            </AlertDialogAction>
          </AlertDialogFooter>
        </AlertDialogContent>
      </AlertDialog>
    </div>
  )
}
