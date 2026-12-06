import { useQuery, useQueryClient } from '@tanstack/react-query'
import { ExternalLink, FolderGit2, GitBranch, Play, Plus, ScrollText, Trash2 } from 'lucide-react'
import { useState, type FormEvent } from 'react'
import { toast } from 'sonner'
import { Panel } from '@rig/ui/app/page'
import { EmptyState, Status, statusTone } from '@rig/ui/app/state'
import { Button } from '@rig/ui/button'
import { ConfirmDialog } from '@rig/ui/confirm-dialog'
import { Field, FieldLabel } from '@rig/ui/field'
import { Input } from '@rig/ui/input'
import { SkeletonRows } from './SkeletonRows'
import { relativeTime } from '@/lib/format'
import { desktopApi } from '@/lib/ipc'
import type { SourceKind } from '@/lib/types'

interface PreviewsPanelProps {
  serverId: string
  appId: string
  sourceKind: SourceKind
  onOpenLocalPreview?: () => void
  onInspectPreview?: (previewAppId: string) => void
}

export function PreviewsPanel({
  serverId,
  appId,
  sourceKind,
  onOpenLocalPreview,
  onInspectPreview,
}: PreviewsPanelProps) {
  const qc = useQueryClient()
  const [name, setName] = useState('')
  const [branch, setBranch] = useState('')
  const [creating, setCreating] = useState(false)
  const [busyId, setBusyId] = useState<string | null>(null)
  const [confirmDelete, setConfirmDelete] = useState<{ id: string; name: string } | null>(null)

  const previewsQuery = useQuery({
    queryKey: ['desktop', serverId, 'app-previews', appId],
    queryFn: () => desktopApi.listAppPreviews(serverId, appId),
  })

  const previews = previewsQuery.data ?? []

  async function handleCreate(e: FormEvent) {
    e.preventDefault()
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
      {sourceKind === 'local' ? (
        <div className="flex flex-wrap items-center justify-between gap-3 rounded-xl border border-border/80 bg-card p-4">
          <div className="min-w-0 space-y-0.5">
            <div className="text-[13.5px] font-medium text-foreground">
              Deploy a preview from your local folder
            </div>
            <div className="text-[12.5px] text-muted-foreground">
              Build locally or upload working-tree changes into an isolated preview environment
              with auto-sleep and automatic TTL cleanup.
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
            <div className="flex items-center justify-between gap-2 border-t border-border/60 pt-2.5 text-[12px] text-muted-foreground">
              <span>Want to test uncommitted local edits without pushing a branch?</span>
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
      )}

      {previewsQuery.isLoading ? (
        <Panel flush>
          <SkeletonRows rows={3} />
        </Panel>
      ) : previews.length === 0 ? (
        <EmptyState icon={GitBranch} title="No active previews">
          {sourceKind === 'local'
            ? 'Deploy a local folder preview to test changes in an isolated environment before pushing to main.'
            : 'Create an ephemeral preview environment from a branch or your local folder.'}
        </EmptyState>
      ) : (
        <div className="divide-y divide-border/70 overflow-hidden rounded-xl border border-border/80 bg-card">
          {previews.map((p) => (
            <div key={p.id} className="flex flex-wrap items-center justify-between gap-3 px-4 py-3">
              <div className="min-w-0 flex-1 space-y-1">
                <div className="flex flex-wrap items-center gap-2">
                  <span className="font-mono text-[13.5px] font-medium text-foreground">
                    {p.preview_name}
                  </span>
                  <Status tone={p.sleeping ? 'idle' : statusTone(p.status)}>
                    {p.sleeping ? 'Sleeping' : p.status}
                  </Status>
                </div>
                <div className="flex flex-wrap items-center gap-3 text-[12px] text-muted-foreground">
                  {p.url && (
                    <button
                      type="button"
                      className="inline-flex items-center gap-1 font-mono text-primary hover:underline"
                      onClick={() => void desktopApi.openExternalUrl(p.url!)}
                    >
                      {p.url}
                      <ExternalLink className="size-3" />
                    </button>
                  )}
                  {p.expires_at && <span>Expires {relativeTime(p.expires_at)}</span>}
                </div>
              </div>

              <div className="flex items-center gap-1.5">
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
                {p.sleeping && (
                  <Button
                    type="button"
                    variant="tertiary"
                    size="compact"
                    leadingIcon={Play}
                    loading={busyId === p.id}
                    onClick={async () => {
                      setBusyId(p.id)
                      try {
                        await desktopApi.wakeApp(serverId, p.id)
                        toast.success(`Waking ${p.preview_name}`)
                        await qc.invalidateQueries({
                          queryKey: ['desktop', serverId, 'app-previews', appId],
                        })
                      } catch (err) {
                        toast.error(String(err))
                      } finally {
                        setBusyId(null)
                      }
                    }}
                  >
                    Wake
                  </Button>
                )}
                <Button
                  type="button"
                  variant="ghost"
                  size="icon-compact"
                  loading={busyId === p.id}
                  aria-label={`Delete preview ${p.preview_name}`}
                  onClick={() => setConfirmDelete({ id: p.id, name: p.preview_name })}
                >
                  <Trash2 className="size-3.5 text-fail" />
                </Button>
              </div>
            </div>
          ))}
        </div>
      )}

      <ConfirmDialog
        open={Boolean(confirmDelete)}
        onOpenChange={(open) => !open && setConfirmDelete(null)}
        title={`Delete preview "${confirmDelete?.name ?? ''}"?`}
        description="Stops and removes this preview environment and its temporary route. Production is unaffected."
        confirmLabel="Delete Preview"
        tone="danger"
        onConfirm={async () => {
          if (!confirmDelete) return
          setBusyId(confirmDelete.id)
          try {
            await desktopApi.deleteAppPreview(serverId, appId, confirmDelete.name)
            toast.success(`Deleted preview ${confirmDelete.name}`)
            await qc.invalidateQueries({
              queryKey: ['desktop', serverId, 'app-previews', appId],
            })
          } catch (err) {
            toast.error(String(err))
          } finally {
            setBusyId(null)
          }
        }}
      />
    </div>
  )
}
