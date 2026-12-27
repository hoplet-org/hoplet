import { useQuery, useQueryClient } from '@tanstack/react-query'
import {
  Clock,
  ExternalLink,
  FolderGit2,
  GitBranch,
  Play,
  Plus,
  RefreshCw,
  ScrollText,
  Trash2,
} from 'lucide-react'
import { useState, type FormEvent } from 'react'
import { toast } from '@hoplet/ui/toast'
import { Panel } from '@hoplet/ui/app/page'
import { EmptyState, Status, statusTone } from '@hoplet/ui/app/state'
import { Badge } from '@hoplet/ui/badge'
import { Banner, BannerDescription, BannerTitle } from '@hoplet/ui/banner'
import { Button } from '@hoplet/ui/button'
import { ConfirmDialog } from '@hoplet/ui/confirm-dialog'
import { Field, FieldLabel } from '@hoplet/ui/field'
import { Input } from '@hoplet/ui/input'
import { SkeletonRows } from '../components/SkeletonRows'
import { relativeTime } from '@/lib/format'
import { desktopApi } from '@/lib/ipc'
import type { SourceKind } from '@/lib/types'

interface PreviewsPanelProps {
  serverId: string
  appId: string
  projectId?: string
  sourceKind: SourceKind
  canDeploy: boolean
  onOpenLocalPreview?: () => void
  onInspectPreview?: (previewAppId: string) => void
}

export function PreviewsPanel({
  serverId,
  appId,
  projectId,
  sourceKind,
  canDeploy,
  onOpenLocalPreview,
  onInspectPreview,
}: PreviewsPanelProps) {
  const qc = useQueryClient()
  const [name, setName] = useState('')
  const [branch, setBranch] = useState('')
  const [creating, setCreating] = useState(false)
  const [busyAction, setBusyAction] = useState<string | null>(null)
  // Kept after close so the dialog title does not flash empty.
  const [confirmDelete, setConfirmDelete] = useState<{ id: string; name: string } | null>(null)
  const [confirmOpen, setConfirmOpen] = useState(false)

  const previewsQuery = useQuery({
    queryKey: ['desktop', serverId, 'app-previews', appId],
    queryFn: () => desktopApi.listAppPreviews(serverId, appId),
    refetchInterval: (query) => {
      const list = query.state.data ?? []
      const anyActive = list.some(
        (p) => p.status === 'deploying' || p.status === 'queued' || p.status === 'building',
      )
      return anyActive ? 3_000 : false
    },
  })

  const specQuery = useQuery({
    queryKey: ['desktop', serverId, 'project-spec', projectId],
    queryFn: () => desktopApi.getProjectSpec(serverId, projectId!),
    enabled: Boolean(projectId),
    retry: false,
  })

  const ghStatusQuery = useQuery({
    queryKey: ['desktop', serverId, 'github-status'],
    queryFn: () => desktopApi.getGithubStatus(serverId),
    enabled: sourceKind === 'git',
    retry: false,
  })

  const previews = previewsQuery.data ?? []
  const previewsSpec = specQuery.data?.spec.previews ?? null
  const missingPreviewDomain = Boolean(specQuery.data && !previewsSpec?.domain?.trim())
  const autoPrPreviews = sourceKind === 'git' && Boolean(previewsSpec?.auto)
  const ghApp = ghStatusQuery.data?.app ?? null
  const missingPullRequestEvent =
    autoPrPreviews && Boolean(ghApp) && !(ghApp?.events ?? []).includes('pull_request')

  async function handleCreate(e: FormEvent) {
    e.preventDefault()
    if (!canDeploy) return
    const clean = name.trim().toLowerCase()
    if (!clean) {
      toast.error('Preview name is required (e.g. pr-42)')
      return
    }
    setCreating(true)
    try {
      const created = await desktopApi.createAppPreview(serverId, appId, {
        preview_name: clean,
        git_branch: branch.trim() || null,
      })
      toast.success(`Created preview ${created.preview_name}`)
      setName('')
      setBranch('')
      await qc.invalidateQueries({ queryKey: ['desktop', serverId, 'app-previews', appId] })
    } catch (err) {
      toast.error(String(err))
    } finally {
      setCreating(false)
    }
  }

  return (
    <div className="space-y-4">
      {missingPreviewDomain && (
        <Banner status="info" contrast="low" size="compact">
          <BannerDescription>
            Configure{' '}
            <code className="font-mono text-foreground">
              [previews] domain = &quot;preview.example.com&quot;
            </code>{' '}
            in <code className="font-mono text-foreground">hoplet.toml</code> for automatic HTTPS
            preview URLs.
          </BannerDescription>
        </Banner>
      )}

      {missingPullRequestEvent && (
        <Banner status="warning" contrast="high" size="compact">
          <BannerTitle>Missing pull_request webhook event</BannerTitle>
          <BannerDescription>
            The connected GitHub App is missing the <code className="font-mono">pull_request</code>{' '}
            webhook event. Enable <span className="font-medium">Pull requests</span> in GitHub App
            settings or reconnect the App.
          </BannerDescription>
        </Banner>
      )}

      {canDeploy &&
        (sourceKind === 'local' ? (
          <div className="flex flex-wrap items-center justify-between gap-3 rounded-xl border border-border/80 bg-card p-4">
            <div className="min-w-0 space-y-0.5">
              <div className="text-body font-medium text-foreground">Local folder preview</div>
              <div className="text-caption text-muted-foreground">
                Isolated preview with auto-sleep and automatic TTL cleanup.
              </div>
            </div>
            {onOpenLocalPreview && (
              <Button
                type="button"
                variant="primary"
                leadingIcon={FolderGit2}
                onClick={onOpenLocalPreview}
              >
                Deploy Local Preview…
              </Button>
            )}
          </div>
        ) : (
          <form
            onSubmit={(e) => void handleCreate(e)}
            className="space-y-3 rounded-xl border border-border/80 bg-card p-4"
          >
            <div className="grid gap-3 sm:grid-cols-[1fr_1fr_auto] sm:items-end">
              <Field>
                <FieldLabel htmlFor="preview-name">Preview name</FieldLabel>
                <Input
                  id="preview-name"
                  placeholder="pr-42"
                  value={name}
                  onChange={(e) => setName(e.target.value)}
                  className="font-mono"
                />
              </Field>
              <Field>
                <FieldLabel htmlFor="preview-branch">Git branch (optional)</FieldLabel>
                <Input
                  id="preview-branch"
                  placeholder="feat/checkout"
                  value={branch}
                  onChange={(e) => setBranch(e.target.value)}
                  className="font-mono"
                />
              </Field>
              <Button type="submit" variant="primary" leadingIcon={Plus} loading={creating}>
                Create preview
              </Button>
            </div>
            {onOpenLocalPreview && (
              <div className="flex items-center justify-between gap-2 border-t border-border/60 pt-2.5 text-caption text-muted-foreground">
                <span>Test uncommitted local changes without pushing a branch.</span>
                <Button
                  type="button"
                  variant="tertiary"
                  size="compact"
                  leadingIcon={FolderGit2}
                  onClick={onOpenLocalPreview}
                >
                  Deploy from Local Folder…
                </Button>
              </div>
            )}
          </form>
        ))}

      <Panel
        title={
          <span className="inline-flex items-center gap-2">
            <span className="tabular-nums">Previews ({previews.length})</span>
            {autoPrPreviews && (
              <Badge variant="solid" color="emerald" size="compact">
                Auto PR previews
              </Badge>
            )}
          </span>
        }
        flush
      >
        {previewsQuery.isLoading ? (
          <SkeletonRows rows={3} />
        ) : previews.length === 0 ? (
          <EmptyState icon={GitBranch} title="No active previews">
            {!canDeploy
              ? 'No preview environments are running for this app.'
              : sourceKind === 'local'
                ? 'Deploy a local folder preview to test changes before pushing.'
                : 'Create a preview from a branch or local folder.'}
          </EmptyState>
        ) : (
          <div className="divide-y divide-border/70">
            {previews.map((p) => {
              const rowBusy = busyAction?.startsWith(`${p.id}:`) ?? false
              return (
                <div
                  key={p.id}
                  className="flex items-center justify-between gap-3 px-4 py-3"
                >
                  <div className="min-w-0 flex-1 space-y-1">
                    <div className="flex flex-wrap items-center gap-2">
                      <span className="truncate font-mono text-body font-medium text-foreground">
                        {p.preview_name}
                      </span>
                      <Status tone={p.sleeping ? 'idle' : statusTone(p.status)}>
                        {p.sleeping ? 'Sleeping' : p.status}
                      </Status>
                      {p.git_branch && (
                        <Badge
                          variant="solid"
                          color="gray"
                          size="compact"
                          className="max-w-48 truncate font-mono"
                          title={p.git_branch}
                        >
                          {p.git_branch}
                        </Badge>
                      )}
                      {p.created_by_client && (
                        <Badge
                          variant="solid"
                          color="blue"
                          size="compact"
                          className="max-w-48 truncate"
                          title={p.created_by_client}
                        >
                          {p.created_by_client}
                        </Badge>
                      )}
                      {p.database_engine && (
                        <Badge variant="solid" color="gray" size="compact" className="font-mono">
                          {p.database_engine}
                          {p.database_status && p.database_status !== 'running'
                            ? ` · ${p.database_status}`
                            : ''}
                        </Badge>
                      )}
                      {p.pr_number != null && (
                        <Badge
                          variant="solid"
                          color="blue"
                          size="compact"
                          className="font-mono tabular-nums"
                        >
                          PR #{p.pr_number}
                        </Badge>
                      )}
                    </div>
                    <div className="flex min-w-0 flex-wrap items-center gap-3 text-caption text-muted-foreground">
                      {p.url && (
                        <button
                          type="button"
                          title={p.url}
                          className="inline-flex max-w-full min-w-0 items-center gap-1 font-mono text-primary hover:underline"
                          onClick={() => void desktopApi.openExternalUrl(p.url!)}
                        >
                          <span className="min-w-0 truncate">{p.url}</span>
                          <ExternalLink className="size-3 shrink-0" />
                        </button>
                      )}
                      {p.expires_at && (
                        <span className="shrink-0 tabular-nums">
                          Expires {relativeTime(p.expires_at)}
                        </span>
                      )}
                    </div>
                  </div>

                  <div className="flex shrink-0 flex-wrap items-center justify-end gap-1.5">
                    {onInspectPreview && (
                      <Button
                        type="button"
                        variant="tertiary"
                        size="compact"
                        leadingIcon={ScrollText}
                        onClick={() => onInspectPreview(p.id)}
                      >
                        Logs
                      </Button>
                    )}
                    {canDeploy && p.sleeping && (
                      <Button
                        type="button"
                        variant="tertiary"
                        size="compact"
                        leadingIcon={Play}
                        loading={busyAction === `${p.id}:wake`}
                        disabled={rowBusy}
                        onClick={async () => {
                          setBusyAction(`${p.id}:wake`)
                          try {
                            await desktopApi.wakeApp(serverId, p.id)
                            toast.success(`Waking ${p.preview_name}`)
                            await qc.invalidateQueries({
                              queryKey: ['desktop', serverId, 'app-previews', appId],
                            })
                          } catch (err) {
                            toast.error(String(err))
                          } finally {
                            setBusyAction(null)
                          }
                        }}
                      >
                        Wake
                      </Button>
                    )}
                    {canDeploy && sourceKind !== 'local' && (
                      <Button
                        type="button"
                        variant="tertiary"
                        size="compact"
                        leadingIcon={RefreshCw}
                        loading={busyAction === `${p.id}:deploy`}
                        disabled={rowBusy}
                        onClick={async () => {
                          setBusyAction(`${p.id}:deploy`)
                          try {
                            await desktopApi.appAction(serverId, p.id, 'deploy')
                            toast.success(`Redeploying ${p.preview_name}`)
                            await qc.invalidateQueries({
                              queryKey: ['desktop', serverId, 'app-previews', appId],
                            })
                          } catch (err) {
                            toast.error(String(err))
                          } finally {
                            setBusyAction(null)
                          }
                        }}
                      >
                        Redeploy
                      </Button>
                    )}
                    {canDeploy && p.expires_at && (
                      <Button
                        type="button"
                        variant="tertiary"
                        size="compact"
                        leadingIcon={Clock}
                        loading={busyAction === `${p.id}:extend`}
                        disabled={rowBusy}
                        onClick={async () => {
                          setBusyAction(`${p.id}:extend`)
                          try {
                            // One day longer than it has left, within the 30 day maximum.
                            const left = Math.max(0, (Date.parse(p.expires_at!) - Date.now()) / 1000)
                            const ttl = Math.min(30 * 86_400, Math.round(left) + 86_400)
                            await desktopApi.extendPreview(serverId, p.id, ttl)
                            toast.success(`Extended ${p.preview_name} by 1 day`)
                            await qc.invalidateQueries({
                              queryKey: ['desktop', serverId, 'app-previews', appId],
                            })
                          } catch (err) {
                            toast.error(String(err))
                          } finally {
                            setBusyAction(null)
                          }
                        }}
                      >
                        Extend 1 day
                      </Button>
                    )}
                    {canDeploy && (
                      <Button
                        type="button"
                        variant="ghost"
                        size="icon-compact"
                        loading={busyAction === `${p.id}:delete`}
                        disabled={rowBusy}
                        aria-label={`Destroy preview ${p.preview_name} now`}
                        className="text-muted-foreground hover:text-fail"
                        onClick={() => {
                          setConfirmDelete({ id: p.id, name: p.preview_name })
                          setConfirmOpen(true)
                        }}
                      >
                        <Trash2 className="size-3.5" />
                      </Button>
                    )}
                  </div>
                </div>
              )
            })}
          </div>
        )}
      </Panel>

      <ConfirmDialog
        open={confirmOpen}
        onOpenChange={setConfirmOpen}
        title={`Destroy preview "${confirmDelete?.name ?? ''}"?`}
        description="Removes this preview, its route and its throwaway database. Production is unaffected."
        confirmLabel="Destroy now"
        tone="danger"
        onConfirm={async () => {
          if (!confirmDelete) return
          setBusyAction(`${confirmDelete.id}:delete`)
          try {
            await desktopApi.deleteAppPreview(serverId, appId, confirmDelete.name)
            toast.success(`Destroyed preview ${confirmDelete.name}`)
            await qc.invalidateQueries({
              queryKey: ['desktop', serverId, 'app-previews', appId],
            })
          } finally {
            setBusyAction(null)
          }
        }}
      />
    </div>
  )
}
