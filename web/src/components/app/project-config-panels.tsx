import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import {
  Activity,
  Check,
  Copy,
  Download,
  Eye,
  EyeOff,
  FileCode2,
  GitBranch,
  History,
  KeyRound,
  Lock,
  Plus,
  RotateCcw,
  ShieldAlert,
  ShieldCheck,
  Trash2,
  X,
} from 'lucide-react'
import { useState, type FormEvent } from 'react'
import { toast } from 'sonner'
import { api, unwrap, type Schemas } from '@/api/client'
import {
  projectDriftQuery,
  projectPlansQuery,
  projectRevisionsQuery,
  projectSecretsQuery,
  projectSpecQuery,
} from '@/api/queries'
import { Panel } from '@rig/ui/app/page'
import { EmptyState, ErrorState } from '@/components/app/state'
import { Badge } from '@rig/ui/badge'
import { Banner, BannerDescription, BannerTitle } from '@rig/ui/banner'
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from '@rig/ui/dialog'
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
import { cn } from '@rig/ui/lib/utils'

export function ProjectTomlTab({ projectId, projectSlug }: { projectId: string; projectSlug: string }) {
  const head = useQuery(projectSpecQuery(projectId))
  if (head.isPending) return <Skeleton className="h-64 w-full" />
  if (head.isError) return <ErrorState error={head.error} onRetry={() => void head.refetch()} />

  const text = head.data.source_text ?? '# No rig.toml rendered yet\n'
  function downloadToml() {
    const blob = new Blob([text], { type: 'text/plain;charset=utf-8' })
    const url = URL.createObjectURL(blob)
    const a = document.createElement('a')
    a.href = url
    a.download = `${projectSlug}-rig.toml`
    a.click()
    URL.revokeObjectURL(url)
  }

  return (
    <Panel
      title={`rig.toml · rev ${head.data.revision}`}
      description="Live project configuration rendered as rig.toml."
      actions={
        <div className="flex items-center gap-2">
          <Button
            type="button"
            variant="outline"
            size="sm"
            onClick={() => {
              void navigator.clipboard.writeText(text)
              toast.success('Copied rig.toml')
            }}
          >
            <Copy data-icon="inline-start" />
            Copy
          </Button>
          <Button type="button" variant="outline" size="sm" onClick={downloadToml}>
            <Download data-icon="inline-start" />
            Download
          </Button>
        </div>
      }
    >
      <pre className="max-h-[65vh] overflow-auto rounded-lg border border-border/80 bg-surface/60 p-4 font-mono text-[12.5px] leading-relaxed">
        {text}
      </pre>
    </Panel>
  )
}

export function ProjectRevisionsTab({ projectId, canEdit }: { projectId: string; canEdit: boolean }) {
  const queryClient = useQueryClient()
  const head = useQuery(projectSpecQuery(projectId))
  const revisions = useQuery(projectRevisionsQuery(projectId))
  const [inspectRev, setInspectRev] = useState<number | null>(null)
  const [revertRev, setRevertRev] = useState<number | null>(null)

  const detail = useQuery({
    queryKey: ['projects', projectId, 'spec', 'revisions', inspectRev],
    queryFn: () =>
      unwrap(
        api.GET('/api/v1/projects/{id}/spec/revisions/{rev}', {
          params: { path: { id: projectId, rev: inspectRev! } },
        }),
      ),
    enabled: inspectRev !== null,
  })

  const revert = useMutation({
    mutationFn: async (rev: number) => {
      const target = await unwrap(
        api.GET('/api/v1/projects/{id}/spec/revisions/{rev}', {
          params: { path: { id: projectId, rev } },
        }),
      )
      const headRev = head.data?.revision ?? 0
      const plan = await unwrap(
        api.POST('/api/v1/projects/{id}/spec/plan', {
          params: { path: { id: projectId } },
          body: {
            spec: target.spec,
            toml: target.source_text ?? null,
            base_revision: headRev,
            origin: 'web',
          },
        }),
      )
      return unwrap(
        api.POST('/api/v1/projects/{id}/spec/apply', {
          params: { path: { id: projectId } },
          body: {
            plan_id: plan.id,
            expected_head: headRev,
            acknowledge_warnings: true,
          },
        }),
      )
    },
    meta: { success: 'Reverted project spec' },
    onSuccess: () => {
      setRevertRev(null)
      void queryClient.invalidateQueries({ queryKey: ['projects', projectId, 'spec'] })
      void queryClient.invalidateQueries({ queryKey: ['apps'] })
    },
  })

  if (revisions.isPending) return <Skeleton className="h-48 w-full" />
  if (revisions.isError) return <ErrorState error={revisions.error} onRetry={() => void revisions.refetch()} />

  const items = revisions.data ?? []
  return (
    <>
      <Panel title="Revision history" description="Every change from Web, Desktop, CLI, or MCP creates an immutable revision." flush>
        {items.length === 0 ? (
          <div className="p-6">
            <EmptyState icon={History} title="No revisions recorded yet">
              Edits to services, databases, or rig.toml appear here with full attribution.
            </EmptyState>
          </div>
        ) : (
          <ul className="divide-y divide-border/80">
            {items.map((rev) => (
              <li key={rev.revision} className="flex flex-wrap items-center justify-between gap-3 px-4 py-3">
                <div className="min-w-0 space-y-0.5">
                  <div className="flex flex-wrap items-center gap-2">
                    <span className="font-mono text-[13px] font-semibold">rev {rev.revision}</span>
                    <Badge variant="solid" color="gray" size="compact">
                      {rev.origin}
                    </Badge>
                    <span className="text-[13px] text-foreground">{rev.summary}</span>
                  </div>
                  <div className="text-[12px] text-muted-foreground">
                    {rev.author_id ?? 'system'} · {timeAgo(rev.created_at)} ·{' '}
                    <code className="font-mono">{rev.hash.slice(0, 12)}</code>
                  </div>
                </div>
                <div className="flex items-center gap-2">
                  <Button type="button" variant="outline" size="sm" onClick={() => setInspectRev(rev.revision)}>
                    Inspect
                  </Button>
                  {canEdit && head.data && rev.revision !== head.data.revision ? (
                    <Button
                      type="button"
                      variant="outline"
                      size="sm"
                      disabled={revert.isPending}
                      onClick={() => setRevertRev(rev.revision)}
                    >
                      <RotateCcw data-icon="inline-start" />
                      Revert
                    </Button>
                  ) : null}
                </div>
              </li>
            ))}
          </ul>
        )}
      </Panel>

      <Dialog open={inspectRev !== null} onOpenChange={(open) => !open && setInspectRev(null)}>
        <DialogContent size="lg">
          <DialogHeader>
            <DialogTitle>Revision {inspectRev}</DialogTitle>
            <DialogDescription>{detail.data?.summary.summary ?? 'Loading revision…'}</DialogDescription>
          </DialogHeader>
          <pre className="max-h-[55vh] overflow-auto rounded-lg border border-border/80 bg-surface/60 p-3 font-mono text-[12px]">
            {detail.data?.source_text ?? JSON.stringify(detail.data?.spec, null, 2)}
          </pre>
          <DialogFooter>
            <Button type="button" onClick={() => setInspectRev(null)}>
              Close
            </Button>
          </DialogFooter>
        </DialogContent>
      </Dialog>

      <AlertDialog open={revertRev !== null} onOpenChange={(open) => !open && setRevertRev(null)}>
        <AlertDialogContent>
          <AlertDialogHeader>
            <AlertDialogTitle>Revert to revision {revertRev}?</AlertDialogTitle>
            <AlertDialogDescription>
              Creates a new revision restoring this project&apos;s configuration to rev {revertRev}. Services may be updated to match.
            </AlertDialogDescription>
          </AlertDialogHeader>
          <AlertDialogFooter>
            <AlertDialogCancel>Cancel</AlertDialogCancel>
            <AlertDialogAction
              disabled={revert.isPending}
              onClick={() => revertRev !== null && revert.mutate(revertRev)}
            >
              Revert to rev {revertRev}
            </AlertDialogAction>
          </AlertDialogFooter>
        </AlertDialogContent>
      </AlertDialog>
    </>
  )
}

export function ProjectSecretsTab({
  projectId,
  canEdit,
  canReveal,
}: {
  projectId: string
  canEdit: boolean
  canReveal: boolean
}) {
  const queryClient = useQueryClient()
  const secrets = useQuery(projectSecretsQuery(projectId))
  const [name, setName] = useState('')
  const [value, setValue] = useState('')
  const [revealed, setRevealed] = useState<Record<string, string>>({})
  const [deleteTarget, setDeleteTarget] = useState<string | null>(null)

  const put = useMutation({
    mutationFn: () =>
      unwrap(
        api.PUT('/api/v1/projects/{id}/secrets/{*path}', {
          params: { path: { id: projectId, path: name.trim() } },
          body: { value },
        }),
      ),
    meta: { success: 'Vault secret saved' },
    onSuccess: () => {
      const saved = name.trim()
      setName('')
      setValue('')
      setRevealed((prev) => {
        const next = { ...prev }
        delete next[saved]
        return next
      })
      void queryClient.invalidateQueries({ queryKey: ['projects', projectId, 'secrets'] })
    },
  })

  const remove = useMutation({
    mutationFn: (secretPath: string) =>
      unwrap(
        api.DELETE('/api/v1/projects/{id}/secrets/{*path}', {
          params: { path: { id: projectId, path: secretPath } },
        }),
      ),
    meta: { success: 'Vault secret deleted' },
    onSuccess: () => {
      setDeleteTarget(null)
      void queryClient.invalidateQueries({ queryKey: ['projects', projectId, 'secrets'] })
    },
  })

  async function toggleReveal(secretPath: string) {
    if (revealed[secretPath] !== undefined) {
      setRevealed((prev) => {
        const next = { ...prev }
        delete next[secretPath]
        return next
      })
      return
    }
    try {
      const res = await unwrap(
        api.POST('/api/v1/projects/{id}/secrets/reveal/{*path}', {
          params: { path: { id: projectId, path: secretPath } },
        }),
      )
      setRevealed((prev) => ({ ...prev, [secretPath]: res.value }))
    } catch (e) {
      toast.error(e instanceof Error ? e.message : String(e))
    }
  }

  function onSubmit(e: FormEvent) {
    e.preventDefault()
    if (!name.trim() || !value) return
    put.mutate()
  }

  return (
    <div className="grid gap-6">
      {canEdit ? (
        <Panel
          title="Set or rotate vault secret"
          description='Reference vault secrets in rig.toml as "vault:SECRET_NAME" without ever committing plaintext.'
        >
          <form onSubmit={onSubmit} className="grid gap-3 sm:grid-cols-[1fr_1.4fr_auto] sm:items-end">
            <Field>
              <FieldLabel htmlFor="web-vault-name">Secret path</FieldLabel>
              <Input
                id="web-vault-name"
                value={name}
                onChange={(e) => setName(e.target.value)}
                placeholder="STRIPE_SECRET_KEY"
                className="font-mono"
                required
              />
            </Field>
            <Field>
              <FieldLabel htmlFor="web-vault-val">Value</FieldLabel>
              <Input
                id="web-vault-val"
                type="password"
                value={value}
                onChange={(e) => setValue(e.target.value)}
                placeholder="sk_live_..."
                className="font-mono"
                required
              />
            </Field>
            <Button type="submit" disabled={put.isPending || !name.trim() || !value}>
              {put.isPending ? <Spinner data-icon="inline-start" /> : <Plus data-icon="inline-start" />}
              Save secret
            </Button>
          </form>
        </Panel>
      ) : null}

      <Panel title="Project vault secrets" flush>
        {secrets.isPending ? (
          <div className="p-4 space-y-2">
            <Skeleton className="h-6 w-full" />
            <Skeleton className="h-6 w-2/3" />
          </div>
        ) : secrets.isError ? (
          <div className="p-4">
            <ErrorState error={secrets.error} onRetry={() => void secrets.refetch()} />
          </div>
        ) : (secrets.data ?? []).length === 0 ? (
          <div className="p-6">
            <EmptyState icon={KeyRound} title="No project vault secrets yet">
              Add secrets above and reference them in rig.toml via <code className="font-mono">vault:KEY</code>.
            </EmptyState>
          </div>
        ) : (
          <ul className="divide-y divide-border/80">
            {(secrets.data ?? []).map((sec) => {
              const plain = revealed[sec.path]
              return (
                <li key={sec.path} className="flex flex-wrap items-center justify-between gap-3 px-4 py-3">
                  <div className="min-w-0 flex-1 space-y-1">
                    <div className="flex flex-wrap items-center gap-2">
                      <Lock className="size-3.5 text-muted-foreground" />
                      <code className="font-mono text-[13px] font-medium">vault:{sec.path}</code>
                      <Badge variant="solid" color="gray" size="compact">
                        v{sec.version}
                      </Badge>
                      {sec.needs_restart ? (
                        <Badge variant="solid" color="amber" size="compact">
                          Restart needed
                        </Badge>
                      ) : null}
                      {(sec.referenced_by ?? []).map((svc) => (
                        <Badge key={svc} variant="solid" color="gray" size="compact">
                          {svc}
                        </Badge>
                      ))}
                    </div>
                    <div className="text-[12px] text-muted-foreground">
                      Updated {timeAgo(sec.updated_at)}
                      {sec.created_by ? ` by ${sec.created_by}` : ''}
                    </div>
                    {plain !== undefined ? (
                      <div className="mt-1 flex items-center gap-2 rounded-md border border-border/80 bg-surface px-2.5 py-1.5 font-mono text-[12px]">
                        <span className="min-w-0 flex-1 break-all">{plain}</span>
                        <Button
                          type="button"
                          variant="ghost"
                          size="icon-sm"
                          onClick={() => {
                            void navigator.clipboard.writeText(plain)
                            toast.success(`Copied ${sec.path}`)
                          }}
                        >
                          <Copy className="size-3.5" />
                        </Button>
                      </div>
                    ) : null}
                  </div>
                  <div className="flex items-center gap-1.5">
                    {canReveal ? (
                      <Button
                        type="button"
                        variant="ghost"
                        size="icon-sm"
                        onClick={() => void toggleReveal(sec.path)}
                        aria-label={plain !== undefined ? 'Hide secret' : 'Reveal secret'}
                      >
                        {plain !== undefined ? <EyeOff className="size-4" /> : <Eye className="size-4" />}
                      </Button>
                    ) : null}
                    {canEdit ? (
                      <Button
                        type="button"
                        variant="ghost"
                        size="icon-sm"
                        disabled={remove.isPending}
                        onClick={() => setDeleteTarget(sec.path)}
                        aria-label={`Delete secret ${sec.path}`}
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

      <AlertDialog open={deleteTarget !== null} onOpenChange={(open) => !open && setDeleteTarget(null)}>
        <AlertDialogContent>
          <AlertDialogHeader>
            <AlertDialogTitle>Delete secret &ldquo;{deleteTarget}&rdquo;?</AlertDialogTitle>
            <AlertDialogDescription>
              Services referencing <code className="font-mono">vault:{deleteTarget}</code> will fail on next deploy until a new value is set.
            </AlertDialogDescription>
          </AlertDialogHeader>
          <AlertDialogFooter>
            <AlertDialogCancel>Keep secret</AlertDialogCancel>
            <AlertDialogAction
              variant="destructive"
              disabled={remove.isPending}
              onClick={() => deleteTarget && remove.mutate(deleteTarget)}
            >
              Delete secret
            </AlertDialogAction>
          </AlertDialogFooter>
        </AlertDialogContent>
      </AlertDialog>
    </div>
  )
}

export function ProjectApprovalsTab({ projectId, canApprove }: { projectId: string; canApprove: boolean }) {
  const queryClient = useQueryClient()
  const plans = useQuery(projectPlansQuery(projectId))

  const approve = useMutation({
    mutationFn: async (plan: Schemas['SpecPlan']) => {
      await unwrap(
        api.POST('/api/v1/projects/{id}/spec/plans/{pid}/approve', {
          params: { path: { id: projectId, pid: plan.id } },
        }),
      )
      return unwrap(
        api.POST('/api/v1/projects/{id}/spec/apply', {
          params: { path: { id: projectId } },
          body: { plan_id: plan.id, expected_head: plan.head_revision, acknowledge_warnings: true },
        }),
      )
    },
    meta: { success: 'Plan approved and applied' },
    onSuccess: () => {
      void queryClient.invalidateQueries({ queryKey: ['projects', projectId, 'spec'] })
      void queryClient.invalidateQueries({ queryKey: ['apps'] })
    },
  })

  const reject = useMutation({
    mutationFn: (planId: string) =>
      unwrap(
        api.POST('/api/v1/projects/{id}/spec/plans/{pid}/reject', {
          params: { path: { id: projectId, pid: planId } },
        }),
      ),
    meta: { success: 'Plan rejected' },
    onSuccess: () => void queryClient.invalidateQueries({ queryKey: ['projects', projectId, 'spec', 'plans'] }),
  })

  if (plans.isPending) return <Skeleton className="h-48 w-full" />
  if (plans.isError) return <ErrorState error={plans.error} onRetry={() => void plans.refetch()} />

  const items = plans.data ?? []
  if (items.length === 0) {
    return (
      <EmptyState icon={ShieldCheck} title="No pending approvals">
        Plans queued by MCP agents or destructive rig.toml updates appear here for review.
      </EmptyState>
    )
  }

  return (
    <div className="space-y-3">
      {items.map((plan) => {
        const pending = plan.approval_status === 'pending'
        const destructive = (plan.destructive_ops ?? []).length > 0
        return (
          <Panel
            key={plan.id}
            title={
              <span className="inline-flex flex-wrap items-center gap-2">
                <ShieldAlert className={cn('size-4', pending ? 'text-warn' : 'text-muted-foreground')} />
                <span>Plan {plan.id.slice(-8)} (rev {plan.base_revision} → {plan.target_revision})</span>
                <Badge
                  variant="solid"
                  color={pending ? 'amber' : plan.approval_status === 'approved' ? 'emerald' : 'gray'}
                  size="compact"
                >
                  {plan.approval_status}
                </Badge>
                <Badge variant="solid" color="gray" size="compact">
                  {plan.origin}
                </Badge>
                {destructive ? (
                  <Badge variant="solid" color="red" size="compact">
                    Destructive
                  </Badge>
                ) : null}
              </span>
            }
            description={timeAgo(plan.created_at)}
          >
            <div className="space-y-3">
              <div className="rounded-lg border border-border/70 bg-surface/60 p-3 font-mono text-[12px] space-y-1">
                {(plan.changes ?? []).map((c, idx) => (
                  <div
                    key={`${c.path}-${idx}`}
                    className={cn(
                      c.op === 'add' ? 'text-ok' : c.op === 'remove' ? 'text-fail' : 'text-foreground',
                    )}
                  >
                    {c.op === 'add' ? '+' : c.op === 'remove' ? '-' : '~'} {c.path}{' '}
                    {c.new !== undefined ? `→ ${JSON.stringify(c.new)}` : ''}
                  </div>
                ))}
              </div>
              {pending && canApprove ? (
                <div className="flex items-center justify-end gap-2">
                  <Button
                    type="button"
                    variant="outline"
                    size="sm"
                    disabled={reject.isPending || approve.isPending}
                    onClick={() => reject.mutate(plan.id)}
                  >
                    <X data-icon="inline-start" />
                    Reject
                  </Button>
                  <Button
                    type="button"
                    size="sm"
                    disabled={approve.isPending || reject.isPending}
                    onClick={() => approve.mutate(plan)}
                  >
                    <Check data-icon="inline-start" />
                    Approve & Apply
                  </Button>
                </div>
              ) : null}
            </div>
          </Panel>
        )
      })}
    </div>
  )
}

export function ProjectDriftTab({ projectId }: { projectId: string }) {
  const drift = useQuery(projectDriftQuery(projectId))
  if (drift.isPending) return <Skeleton className="h-32 w-full" />
  if (drift.isError) return <ErrorState error={drift.error} onRetry={() => void drift.refetch()} />

  if (drift.data.in_sync) {
    return (
      <Banner status="success">
        <BannerTitle className="flex items-center gap-1.5">
          <Check className="size-4" />
          Runtime matches rev {drift.data.head_revision}
        </BannerTitle>
        <BannerDescription>
          No configuration drift detected between rig.toml spec and live containers.
        </BannerDescription>
      </Banner>
    )
  }

  return (
    <Panel title="Runtime drift" description={`Head rev ${drift.data.head_revision}`} flush>
      <ul className="divide-y divide-border/80">
        {(drift.data.runtime_drift ?? []).map((item, idx) => (
          <li key={`${item.service}-${item.kind}-${idx}`} className="px-4 py-3 text-[13px]">
            <div className="flex items-center gap-2 font-mono">
              <GitBranch className="size-3.5 text-warn" />
              <span className="font-semibold">{item.service}</span>
              <span className="text-muted-foreground">{item.kind}</span>
            </div>
            <div className="mt-1 font-mono text-[12px] text-muted-foreground">
              expected <span className="text-ok">{item.expected}</span> · actual{' '}
              <span className="text-fail">{item.actual}</span>
            </div>
          </li>
        ))}
      </ul>
    </Panel>
  )
}

export const PROJECT_TAB_ICONS = {
  toml: FileCode2,
  revisions: History,
  secrets: KeyRound,
  approvals: ShieldAlert,
  drift: Activity,
}
