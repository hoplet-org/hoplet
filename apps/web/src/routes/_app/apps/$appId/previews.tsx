import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import { createFileRoute, Link } from '@tanstack/react-router'
import { Clock, ExternalLink, GitBranch, Play, Plus, RotateCw, Trash2 } from 'lucide-react'
import { useState, type FormEvent } from 'react'
import { api, unwrap } from '@/api/client'
import { appPreviewsQuery, appQuery, githubQuery, meQuery, projectSpecQuery } from '@/api/queries'
import { DeploymentsSubNav } from '@/components/app/deployments-sub-nav'
import { Panel } from '@hoplet/ui/app/page'
import { EmptyState, ErrorState, Status } from '@/components/app/state'
import { Badge } from '@hoplet/ui/badge'
import { Banner, BannerActions, BannerDescription, BannerTitle } from '@hoplet/ui/banner'
import { Field, FieldLabel } from '@hoplet/ui/field'
import { Input } from '@hoplet/ui/input'
import { InputCopy } from '@hoplet/ui/input-copy'
import { ConfirmDialog } from '@hoplet/ui/confirm-dialog'
import { Button } from '@/components/ui/button'
import { Skeleton } from '@/components/ui/skeleton'
import { timeAgo } from '@/lib/format'
import { hasRole } from '@/lib/nav'
import { APP_STATUS } from '@/lib/status'

export const Route = createFileRoute('/_app/apps/$appId/previews')({
  staticData: { crumb: 'Previews' },
  loader: ({ context, params }) => {
    void context.queryClient.prefetchQuery(appQuery(params.appId))
    void context.queryClient.prefetchQuery(appPreviewsQuery(params.appId))
  },
  component: PreviewsPage,
})

function PreviewsPage() {
  const { appId } = Route.useParams()
  const queryClient = useQueryClient()
  const { data: me } = useQuery(meQuery)
  const canEdit = me ? hasRole(me.role, 'developer') : false
  const appResult = useQuery(appQuery(appId))
  const app = appResult.data
  const projectSpec = useQuery({
    ...projectSpecQuery(app?.project_id ?? ''),
    enabled: Boolean(app?.project_id),
  })
  const github = useQuery({
    ...githubQuery,
    enabled: app?.source_kind === 'git',
  })
  const previews = useQuery(appPreviewsQuery(appId))

  const [name, setName] = useState('')
  const [branch, setBranch] = useState('')
  const [deletingName, setDeletingName] = useState<string | null>(null)

  const invalidatePreviews = () => {
    void queryClient.invalidateQueries({ queryKey: ['apps', appId, 'previews'] })
    void queryClient.invalidateQueries({ queryKey: ['apps'] })
  }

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
      invalidatePreviews()
    },
  })

  const remove = useMutation({
    mutationFn: (previewName: string) =>
      unwrap(
        api.DELETE('/api/v1/apps/{id}/previews/{name}', {
          params: { path: { id: appId, name: previewName } },
        }),
      ),
    meta: { success: 'Preview destroyed', quietError: true },
    onSuccess: () => invalidatePreviews(),
  })

  const extend = useMutation({
    // One day longer than it has left, within the 30 day maximum.
    mutationFn: (preview: { id: string; expires_at?: string | null }) => {
      const left = preview.expires_at ? Math.max(0, (Date.parse(preview.expires_at) - Date.now()) / 1000) : 0
      return unwrap(
        api.POST('/api/v1/previews/{id}/extend', {
          params: { path: { id: preview.id } },
          body: { ttl_seconds: Math.min(30 * 86_400, Math.round(left) + 86_400) },
        }),
      )
    },
    meta: { success: 'Preview extended by 1 day' },
    onSuccess: () => invalidatePreviews(),
  })

  const wake = useMutation({
    mutationFn: (previewId: string) =>
      unwrap(api.POST('/api/v1/apps/{id}/wake', { params: { path: { id: previewId } } })),
    meta: { success: 'Waking preview' },
    onSuccess: () => invalidatePreviews(),
  })

  const redeploy = useMutation({
    mutationFn: (previewId: string) =>
      unwrap(api.POST('/api/v1/apps/{id}/deploy', { params: { path: { id: previewId } } })),
    meta: { success: 'Preview deploy started' },
    onSuccess: () => invalidatePreviews(),
  })

  function onSubmit(e: FormEvent) {
    e.preventDefault()
    if (!name.trim()) return
    create.mutate()
  }

  const isImage = app?.source_kind === 'image'
  const isLocal = app?.source_kind === 'local'
  const isChildPreview = Boolean(app?.parent_app_id)
  const autoPrPreviews = app?.source_kind === 'git' && Boolean(projectSpec.data?.spec.previews?.auto)
  const missingPullRequestEvent =
    autoPrPreviews &&
    Boolean(github.data?.app) &&
    !(github.data?.app?.events ?? []).includes('pull_request')
  const missingPreviewDomain =
    Boolean(projectSpec.data) && !projectSpec.data?.spec.previews?.domain?.trim()

  return (
    <div className="grid gap-4">
      <DeploymentsSubNav appId={appId} active="previews" />

      {isChildPreview && app?.parent_app_id ? (
        <Banner status="info" contrast="low">
          <BannerTitle>This is a preview environment.</BannerTitle>
          <BannerActions>
            <Button
              variant="outline"
              size="sm"
              nativeButton={false}
              render={<Link to="/apps/$appId" params={{ appId: app.parent_app_id }} />}
            >
              Open parent app
            </Button>
          </BannerActions>
        </Banner>
      ) : isImage ? (
        <Banner status="info" contrast="low">
          <BannerTitle>Previews are not available for image apps.</BannerTitle>
          <BannerActions>
            <Button
              variant="outline"
              size="sm"
              nativeButton={false}
              render={<Link to="/apps/$appId/deployments" params={{ appId }} />}
            >
              Back to deployments
            </Button>
          </BannerActions>
        </Banner>
      ) : (
        <>
          {missingPreviewDomain ? (
            <Banner status="info" contrast="low">
              <BannerDescription>
                Configure <code className="font-mono">[previews] domain = &quot;preview.example.com&quot;</code> in{' '}
                <code className="font-mono">hoplet.toml</code> to assign automatic HTTPS URLs.
              </BannerDescription>
            </Banner>
          ) : null}

          {missingPullRequestEvent ? (
            <Banner status="warning" contrast="low">
              <BannerTitle>Missing pull_request webhook event</BannerTitle>
              <BannerDescription>
                The connected GitHub App is missing the <code className="font-mono">pull_request</code> webhook event.
                Enable <span className="font-medium text-foreground">Pull requests</span> in GitHub App settings or reconnect under{' '}
                <Link to="/settings/github" className="font-medium text-foreground underline underline-offset-4">
                  Settings → GitHub
                </Link>
                .
              </BannerDescription>
            </Banner>
          ) : null}

          {canEdit ? (
            isLocal ? (
              <Panel title="Create preview from CLI">
                <div className="max-w-lg space-y-2">
                  <p className="text-body text-muted-foreground">
                    Local-source apps build from your workstation. Run from the project directory:
                  </p>
                  <InputCopy value="hoplet up --preview pr-42" size="compact" />
                </div>
              </Panel>
            ) : (
              <Panel title="New preview environment">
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
                  <Button type="submit" loading={create.isPending} disabled={create.isPending || !name.trim()}>
                    <Plus data-icon="inline-start" />
                    Create preview
                  </Button>
                </form>
              </Panel>
            )
          ) : null}

          <Panel
            title={
              <>
                Active previews
                {previews.isSuccess ? (
                  <Badge color="gray" size="compact" className="font-mono tabular-nums">
                    {previews.data.length}
                  </Badge>
                ) : null}
              </>
            }
            actions={
              autoPrPreviews ? (
                <Badge color="green" variant="dot" size="compact">
                  Auto PR previews
                </Badge>
              ) : undefined
            }
            flush
          >
            {previews.isPending ? (
              <div className="space-y-2 p-4">
                <Skeleton className="h-6 w-full" />
                <Skeleton className="h-6 w-2/3" />
              </div>
            ) : previews.isError ? (
              <div className="p-4">
                <ErrorState error={previews.error} onRetry={() => void previews.refetch()} />
              </div>
            ) : (previews.data ?? []).length === 0 ? (
              <EmptyState icon={GitBranch} title="No active previews">
                {isLocal ? (
                  <>
                    Run <code className="font-mono text-foreground">hoplet up --preview pr-42</code> from your project directory.
                  </>
                ) : (
                  'Create a preview above or push a pull request branch.'
                )}
              </EmptyState>
            ) : (
              <ul className="divide-y divide-border/80">
                {(previews.data ?? []).map((p) => {
                  const look = APP_STATUS[p.status] ?? { tone: 'idle' as const, label: p.status }
                  const isRedeploying = redeploy.isPending && redeploy.variables === p.id
                  const isWaking = wake.isPending && wake.variables === p.id
                  const isExtending = extend.isPending && extend.variables?.id === p.id
                  return (
                    <li key={p.id} className="relative flex flex-col gap-3 px-4 py-3 sm:flex-row sm:items-center sm:justify-between">
                      <div className="min-w-0 flex-1 space-y-1 pr-9 sm:pr-0">
                        <div className="flex flex-wrap items-center gap-2">
                          <span className="truncate font-mono text-body font-medium">{p.preview_name}</span>
                          <Status tone={p.sleeping ? 'idle' : look.tone}>
                            {p.sleeping ? 'Sleeping' : look.label}
                          </Status>
                          {p.git_branch ? (
                            <Badge color="gray" size="compact" className="font-mono">
                              {p.git_branch}
                            </Badge>
                          ) : null}
                          {p.pr_number != null ? (
                            <Badge color="accent" size="compact" className="font-mono tabular-nums">
                              PR #{p.pr_number}
                            </Badge>
                          ) : null}
                          {p.created_by_client ? (
                            <Badge color="accent" size="compact" className="max-w-48 truncate" title={p.created_by_client}>
                              {p.created_by_client}
                            </Badge>
                          ) : null}
                          {p.database_engine ? (
                            <Badge color="gray" size="compact" className="font-mono">
                              {p.database_engine}
                              {p.database_status && p.database_status !== 'running' ? ` · ${p.database_status}` : ''}
                            </Badge>
                          ) : null}
                        </div>
                        <div className="flex min-w-0 flex-wrap items-center gap-x-3 gap-y-1 text-caption text-muted-foreground">
                          {p.url ? (
                            <a
                              href={p.url}
                              target="_blank"
                              rel="noreferrer"
                              className="inline-flex min-w-0 max-w-full items-center gap-1 truncate font-mono text-foreground hover:underline"
                            >
                              <span className="min-w-0 truncate">{p.url}</span>
                              <ExternalLink className="size-3 shrink-0" aria-hidden="true" />
                            </a>
                          ) : null}
                          {p.expires_at ? <span className="shrink-0 tabular-nums">Expires {timeAgo(p.expires_at)}</span> : null}
                        </div>
                      </div>
                      <div className="flex shrink-0 flex-wrap items-center gap-1.5">
                        <Button
                          variant="ghost"
                          size="sm"
                          nativeButton={false}
                          render={<Link to="/apps/$appId/deployments" params={{ appId: p.id }} />}
                        >
                          Deployments
                        </Button>
                        {canEdit && !isLocal ? (
                          <Button
                            type="button"
                            variant="outline"
                            size="sm"
                            loading={isRedeploying}
                            disabled={isRedeploying}
                            onClick={() => redeploy.mutate(p.id)}
                          >
                            <RotateCw data-icon="inline-start" />
                            Redeploy
                          </Button>
                        ) : null}
                        {p.sleeping && canEdit ? (
                          <Button
                            type="button"
                            variant="outline"
                            size="sm"
                            loading={isWaking}
                            disabled={isWaking}
                            onClick={() => wake.mutate(p.id)}
                          >
                            <Play data-icon="inline-start" />
                            Wake
                          </Button>
                        ) : null}
                        {canEdit && p.expires_at ? (
                          <Button
                            type="button"
                            variant="outline"
                            size="sm"
                            loading={isExtending}
                            disabled={isExtending}
                            onClick={() => extend.mutate(p)}
                          >
                            <Clock data-icon="inline-start" />
                            Extend 1 day
                          </Button>
                        ) : null}
                        {canEdit ? (
                          <Button
                            type="button"
                            variant="ghost"
                            size="icon-sm"
                            disabled={remove.isPending}
                            onClick={() => setDeletingName(p.preview_name)}
                            aria-label={`Destroy preview ${p.preview_name} now`}
                            className="absolute top-2.5 right-3 hover:text-fail sm:static"
                          >
                            <Trash2 />
                          </Button>
                        ) : null}
                      </div>
                    </li>
                  )
                })}
              </ul>
            )}
          </Panel>
        </>
      )}

      <ConfirmDialog
        open={deletingName !== null}
        onOpenChange={(open) => !open && setDeletingName(null)}
        title={`Destroy preview “${deletingName ?? ''}”?`}
        description="Removes this preview, its route and its throwaway database. Production is unaffected."
        confirmLabel="Destroy now"
        cancelLabel="Keep preview"
        onConfirm={async () => {
          if (deletingName) await remove.mutateAsync(deletingName)
        }}
      />
    </div>
  )
}
