import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import { Link } from '@tanstack/react-router'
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
import { useEffect, useRef, useState, type FormEvent } from 'react'
import { toast } from 'sonner'
import { api, unwrap, type Schemas } from '@/api/client'
import { SECRET_UPDATED_EVENT } from '@/hooks/use-server-events'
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
import { Checkbox } from '@rig/ui/checkbox'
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
import { bytes, timeAgo } from '@/lib/format'
import { cn } from '@rig/ui/lib/utils'

function formatDriftKind(kind: string): string {
  switch (kind) {
    case 'container_missing':
      return 'Container missing'
    case 'container_stopped':
      return 'Container stopped'
    case 'port_mismatch':
      return 'Port mismatch'
    case 'static_missing':
      return 'Static release missing'
    case 'secrets_rotated':
      return 'Secrets rotated (restart needed)'
    case 'config_restart_needed':
      return 'Config changed (restart needed)'
    case 'runtime_unavailable':
      return 'Container engine unreachable'
    default:
      return kind.replace(/_/g, ' ')
  }
}

export function ProjectTomlTab({ projectId, projectSlug }: { projectId: string; projectSlug: string }) {
  const head = useQuery(projectSpecQuery(projectId))
  if (head.isPending) return <Skeleton className="h-64 w-full" />
  if (head.isError) return <ErrorState error={head.error} onRetry={() => void head.refetch()} />

  const text = head.data.source_text ?? '# No hoplet.toml rendered yet\n'
  function downloadToml() {
    const blob = new Blob([text], { type: 'text/plain;charset=utf-8' })
    const url = URL.createObjectURL(blob)
    const a = document.createElement('a')
    a.href = url
    a.download = `${projectSlug}-hoplet.toml`
    a.click()
    URL.revokeObjectURL(url)
  }

  return (
    <Panel
      flush
      title={`hoplet.toml · rev ${head.data.revision}`}
      description={`Hash ${head.data.hash.slice(0, 12)}`}
      actions={
        <div className="flex items-center gap-2">
          <Button
            type="button"
            variant="outline"
            size="sm"
            onClick={() => {
              void navigator.clipboard.writeText(text)
              toast.success('Copied hoplet.toml')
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
      <pre className="max-h-[65vh] overflow-auto bg-surface/60 p-4 font-mono text-caption leading-relaxed">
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
      if ((plan.errors ?? []).length > 0 || plan.budget.status === 'error') {
        throw new Error((plan.errors ?? []).join('; ') || 'Revert plan has blocking budget errors')
      }
      return unwrap(
        api.POST('/api/v1/projects/{id}/spec/apply', {
          params: { path: { id: projectId } },
          body: {
            plan_id: plan.id,
            expected_head: headRev,
            acknowledge_warnings: false,
          },
        }),
      )
    },
    onSuccess: (res) => {
      setRevertRev(null)
      if (res.status === 'pending_approval') {
        toast.info('Revert plan submitted for admin approval')
      } else {
        toast.success(
          `Reverted project spec (rev ${res.revision ?? ''})`.trim(),
          res.message ? { description: res.message } : undefined,
        )
      }
      void queryClient.invalidateQueries({ queryKey: ['projects', projectId, 'spec'] })
      void queryClient.invalidateQueries({ queryKey: ['apps'] })
    },
  })

  if (revisions.isPending) return <Skeleton className="h-48 w-full" />
  if (revisions.isError) return <ErrorState error={revisions.error} onRetry={() => void revisions.refetch()} />

  const items = revisions.data ?? []
  return (
    <>
      <Panel title="Revision history" flush>
        {items.length === 0 ? (
          <EmptyState icon={History} title="No revisions recorded yet">
            Edits to services, databases, or hoplet.toml appear here with full attribution.
          </EmptyState>
        ) : (
          <ul className="divide-y divide-border/80">
            {items.map((rev) => (
              <li key={rev.revision} className="flex flex-wrap items-center justify-between gap-3 px-4 py-3">
                <div className="min-w-0 space-y-0.5">
                  <div className="flex flex-wrap items-center gap-2">
                    <span className="font-mono text-body font-semibold tabular-nums">rev {rev.revision}</span>
                    <Badge variant="solid" color="gray" size="compact">
                      {rev.origin}
                    </Badge>
                    <span className="text-body text-foreground">{rev.summary}</span>
                  </div>
                  <div className="text-caption text-muted-foreground tabular-nums">
                    {rev.author_name ?? rev.author_id ?? 'system'} · {timeAgo(rev.created_at)} ·{' '}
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
          <pre className="max-h-[55vh] overflow-auto rounded-lg bg-surface/60 p-3 font-mono text-caption">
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
  const scopeRef = useRef(projectId)

  useEffect(() => {
    scopeRef.current = projectId
    setRevealed({})
    setName('')
    setValue('')
    setDeleteTarget(null)
  }, [projectId])

  useEffect(() => {
    const onSecretUpdated = (ev: Event) => {
      const detail = (ev as CustomEvent<{ projectId: string | null }>).detail
      if (!detail?.projectId || detail.projectId === projectId) {
        setRevealed({})
      }
    }
    window.addEventListener(SECRET_UPDATED_EVENT, onSecretUpdated)
    return () => window.removeEventListener(SECRET_UPDATED_EVENT, onSecretUpdated)
  }, [projectId])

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
    const reqProjectId = projectId
    try {
      const res = await unwrap(
        api.POST('/api/v1/projects/{id}/secrets/reveal/{*path}', {
          params: { path: { id: reqProjectId, path: secretPath } },
        }),
      )
      if (scopeRef.current !== reqProjectId) return
      setRevealed((prev) => ({ ...prev, [secretPath]: res.value }))
    } catch (e) {
      if (scopeRef.current !== reqProjectId) return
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
          description='Reference as "vault:prod/stripe_key". Paths are case-sensitive.'
        >
          <form onSubmit={onSubmit} className="grid gap-3 sm:grid-cols-[1fr_1.4fr_auto] sm:items-end">
            <Field>
              <FieldLabel htmlFor="web-vault-name">Secret path</FieldLabel>
              <Input
                id="web-vault-name"
                value={name}
                onChange={(e) => setName(e.target.value)}
                placeholder="prod/stripe_key"
                className="font-mono"
                autoCapitalize="none"
                autoComplete="off"
                spellCheck={false}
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
          <EmptyState icon={KeyRound} title="No project vault secrets yet">
            Add secrets above and reference them via <code className="font-mono">vault:prod/stripe_key</code>.
          </EmptyState>
        ) : (
          <ul className="divide-y divide-border/80">
            {(secrets.data ?? []).map((sec) => {
              const plain = revealed[sec.path]
              const refs = sec.referenced_by ?? []
              const refsSummary =
                refs.length > 3 ? `${refs.length} services` : refs.join(', ')
              return (
                <li key={sec.path} className="flex flex-wrap items-center justify-between gap-3 px-4 py-3">
                  <div className="min-w-0 flex-1 space-y-1">
                    <div className="flex flex-wrap items-center gap-2">
                      <Lock className="size-3.5 text-muted-foreground" strokeWidth={1.75} aria-hidden="true" />
                      <code className="font-mono text-body font-medium">vault:{sec.path}</code>
                      <span className="text-caption text-muted-foreground tabular-nums">v{sec.version}</span>
                      {sec.needs_restart ? (
                        <Badge variant="solid" color="amber" size="compact">
                          Restart needed
                        </Badge>
                      ) : null}
                    </div>
                    <div className="text-caption text-muted-foreground">
                      Updated {timeAgo(sec.updated_at)}
                      {sec.created_by ? ` by ${sec.created_by}` : ''}
                      {refs.length > 0 ? (
                        <>
                          {' · '}
                          <span title={refs.join(', ')}>Used by {refsSummary}</span>
                        </>
                      ) : null}
                    </div>
                    {plain !== undefined ? (
                      <div className="mt-1.5 flex items-center gap-2 rounded-md bg-surface/80 px-2.5 py-1.5 font-mono text-caption">
                        <span className="min-w-0 flex-1 select-all break-all">{plain}</span>
                        <Button
                          type="button"
                          variant="outline"
                          size="xs"
                          aria-label={`Copy value of ${sec.path}`}
                          onClick={() => {
                            void navigator.clipboard.writeText(plain)
                            toast.success(`Copied ${sec.path}`)
                          }}
                        >
                          <Copy data-icon="inline-start" className="size-3.5" strokeWidth={1.75} />
                          Copy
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
  const [ackWarningsByPlan, setAckWarningsByPlan] = useState<Record<string, boolean>>({})
  const [confirmDestructive, setConfirmDestructive] = useState<Schemas['SpecPlan'] | null>(null)

  const approve = useMutation({
    mutationFn: async (plan: Schemas['SpecPlan']) => {
      const hasWarnings = (plan.warnings ?? []).length > 0 || plan.budget.status === 'warning'
      return unwrap(
        api.POST('/api/v1/projects/{id}/spec/plans/{pid}/approve-and-apply', {
          params: { path: { id: projectId, pid: plan.id } },
          body: { acknowledge_warnings: hasWarnings ? Boolean(ackWarningsByPlan[plan.id]) : false },
        }),
      )
    },
    onSuccess: (res) => {
      setConfirmDestructive(null)
      toast.success(
        `Plan approved and applied (rev ${res.revision ?? ''})`.trim(),
        res.message ? { description: res.message } : undefined,
      )
      void queryClient.invalidateQueries({ queryKey: ['projects', projectId, 'spec'] })
      void queryClient.invalidateQueries({ queryKey: ['apps'] })
      void queryClient.invalidateQueries({ queryKey: ['databases'] })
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
      <EmptyState bordered icon={ShieldCheck} title="No pending approvals">
        Plans queued by MCP agents or destructive hoplet.toml updates appear here for review.
      </EmptyState>
    )
  }

  return (
    <div className="space-y-3">
      {items.map((plan) => {
        const pending = plan.approval_status === 'pending'
        const destructiveOps = plan.destructive_ops ?? []
        const destructive = destructiveOps.length > 0
        const planErrors = plan.errors ?? []
        const planWarnings = plan.warnings ?? []
        const hasErrors = planErrors.length > 0 || plan.budget.status === 'error'
        const hasWarnings = planWarnings.length > 0 || plan.budget.status === 'warning'
        const warningsAcked = !hasWarnings || Boolean(ackWarningsByPlan[plan.id])
        const expired = Boolean(plan.expires_at && new Date(plan.expires_at).getTime() <= Date.now())
        const rawStatus = expired ? 'expired' : plan.approval_status
        const statusLabel = rawStatus.charAt(0).toUpperCase() + rawStatus.slice(1)
        const originLabel = plan.origin === 'mcp' ? 'MCP' : plan.origin === 'cli' ? 'CLI' : plan.origin === 'web' ? 'Web' : plan.origin

        return (
          <Panel
            key={plan.id}
            title={
              <span className="inline-flex flex-wrap items-center gap-2 tabular-nums">
                <ShieldAlert className={cn('size-4', pending ? 'text-warn-text' : 'text-muted-foreground')} strokeWidth={1.75} aria-hidden="true" />
                <span>Plan {plan.id.slice(-8)} (rev {plan.base_revision} → {plan.target_revision})</span>
                <Badge
                  variant="solid"
                  color={
                    expired
                      ? 'red'
                      : pending
                        ? 'amber'
                        : plan.approval_status === 'approved'
                          ? 'emerald'
                          : 'gray'
                  }
                  size="compact"
                >
                  {statusLabel}
                </Badge>
              </span>
            }
            description={`${originLabel} · ${timeAgo(plan.created_at)}${plan.expires_at ? ` · expires ${timeAgo(plan.expires_at)}` : ''}`}
          >
            <div className="space-y-3">
              {destructive ? (
                <Banner status="error" contrast="low" size="compact">
                  <BannerTitle>Destructive operations ({destructiveOps.length})</BannerTitle>
                  <BannerDescription>
                    <ul className="mt-1 list-disc space-y-0.5 pl-4 font-mono text-caption">
                      {destructiveOps.map((op, i) => (
                        <li key={i}>{op}</li>
                      ))}
                    </ul>
                  </BannerDescription>
                </Banner>
              ) : null}

              {hasErrors ? (
                <Banner role="alert" status="error" contrast="high" size="compact">
                  <BannerTitle>Blocking errors ({planErrors.length})</BannerTitle>
                  <BannerDescription>
                    <ul className="mt-1 list-disc space-y-0.5 pl-4 text-caption">
                      {planErrors.map((err, i) => (
                        <li key={i}>{err}</li>
                      ))}
                    </ul>
                  </BannerDescription>
                </Banner>
              ) : null}

              {hasWarnings ? (
                <Banner status="warning" contrast="low" size="compact">
                  <BannerTitle>Warnings ({planWarnings.length})</BannerTitle>
                  <BannerDescription>
                    <ul className="mt-1 list-disc space-y-0.5 pl-4 text-caption">
                      {planWarnings.map((w, i) => (
                        <li key={i}>{w}</li>
                      ))}
                    </ul>
                  </BannerDescription>
                </Banner>
              ) : null}

              <dl className="flex flex-wrap items-center gap-x-5 gap-y-1 border-t border-border/60 pt-3 text-caption text-muted-foreground tabular-nums">
                <div className="flex items-baseline gap-1.5">
                  <dt>RAM guaranteed</dt>
                  <dd className="font-medium text-foreground">
                    {bytes(plan.budget.guaranteed_high_bytes)}{' '}
                    <span className="font-normal text-muted-foreground">/ {bytes(plan.budget.available_bytes)}</span>
                  </dd>
                </div>
                <div className="flex items-baseline gap-1.5">
                  <dt>Burst</dt>
                  <dd className="font-medium text-foreground">{bytes(plan.budget.worst_case_max_bytes)}</dd>
                </div>
                <div className="flex items-baseline gap-1.5">
                  <dt>Overcommit</dt>
                  <dd className="font-medium text-foreground">{(plan.budget.overcommit_ratio ?? 0).toFixed(2)}x</dd>
                </div>
              </dl>

              <div className="space-y-1 rounded-lg bg-surface/60 p-3 font-mono text-caption">
                {(plan.changes ?? []).map((c, idx) => (
                  <div
                    key={`${c.path}-${idx}`}
                    className={cn(
                      'flex flex-wrap items-baseline gap-2',
                      c.op === 'add' ? 'text-ok-text' : 'text-foreground',
                    )}
                  >
                    <span
                      className={cn(
                        'w-3 shrink-0 font-bold',
                        c.op === 'add' ? 'text-ok-text' : c.op === 'remove' ? 'text-muted-foreground' : 'text-warn-text',
                      )}
                    >
                      {c.op === 'add' ? '+' : c.op === 'remove' ? '-' : '~'}
                    </span>
                    <span className="font-medium">{c.path}</span>
                    {c.old !== undefined && c.old !== null ? (
                      <span className="text-muted-foreground line-through">
                        {JSON.stringify(c.old)}
                      </span>
                    ) : null}
                    {c.new !== undefined && c.new !== null ? (
                      <span>→ {JSON.stringify(c.new)}</span>
                    ) : null}
                  </div>
                ))}
              </div>
              {pending ? (
                <div className="flex flex-wrap items-center justify-between gap-2 pt-1">
                  {canApprove && hasWarnings ? (
                    <label className="inline-flex cursor-pointer items-center gap-2 text-caption text-foreground">
                      <Checkbox
                        size="compact"
                        checked={Boolean(ackWarningsByPlan[plan.id])}
                        onCheckedChange={(checked) =>
                          setAckWarningsByPlan((prev) => ({
                            ...prev,
                            [plan.id]: checked,
                          }))
                        }
                      />
                      Acknowledge warnings
                    </label>
                  ) : (
                    <span className="text-caption text-muted-foreground">
                      {!canApprove ? 'Admin role required to approve or reject.' : ''}
                    </span>
                  )}
                  {canApprove ? (
                    <div className="flex items-center gap-2">
                      <Button
                        type="button"
                        variant="outline"
                        size="sm"
                        disabled={expired || reject.isPending || approve.isPending}
                        onClick={() => reject.mutate(plan.id)}
                      >
                        <X data-icon="inline-start" />
                        Reject
                      </Button>
                      <Button
                        type="button"
                        variant={destructive ? 'destructive' : 'default'}
                        size="sm"
                        disabled={expired || hasErrors || !warningsAcked || approve.isPending || reject.isPending}
                        onClick={() => (destructive ? setConfirmDestructive(plan) : approve.mutate(plan))}
                      >
                        <Check data-icon="inline-start" />
                        Approve & Apply
                      </Button>
                    </div>
                  ) : null}
                </div>
              ) : null}
            </div>
          </Panel>
        )
      })}

      <AlertDialog
        open={confirmDestructive !== null}
        onOpenChange={(open) => !open && setConfirmDestructive(null)}
      >
        <AlertDialogContent>
          <AlertDialogHeader>
            <AlertDialogTitle>Approve destructive plan?</AlertDialogTitle>
            <AlertDialogDescription>
              {confirmDestructive
                ? `This will permanently apply: ${(confirmDestructive.destructive_ops ?? []).join(', ')}.`
                : ''}
            </AlertDialogDescription>
          </AlertDialogHeader>
          <AlertDialogFooter>
            <AlertDialogCancel>Cancel</AlertDialogCancel>
            <AlertDialogAction
              variant="destructive"
              disabled={approve.isPending}
              onClick={() => confirmDestructive && approve.mutate(confirmDestructive)}
            >
              Approve & Apply
            </AlertDialogAction>
          </AlertDialogFooter>
        </AlertDialogContent>
      </AlertDialog>
    </div>
  )
}

export function ProjectDriftTab({
  projectId,
  canEdit = false,
  apps = [],
}: {
  projectId: string
  canEdit?: boolean
  apps?: Schemas['App'][]
}) {
  const queryClient = useQueryClient()
  const drift = useQuery(projectDriftQuery(projectId))
  const restartApp = useMutation({
    mutationFn: (appId: string) =>
      unwrap(api.POST('/api/v1/apps/{id}/restart', { params: { path: { id: appId } } })),
    meta: { success: 'Restart queued' },
    onSuccess: () => {
      void queryClient.invalidateQueries({ queryKey: ['projects', projectId, 'drift'] })
      void queryClient.invalidateQueries({ queryKey: ['apps'] })
    },
  })

  if (drift.isPending) return <Skeleton className="h-32 w-full" />
  if (drift.isError) return <ErrorState error={drift.error} onRetry={() => void drift.refetch()} />

  if (drift.data.in_sync) {
    return (
      <Banner status="success">
        <BannerTitle>Runtime matches rev {drift.data.head_revision}</BannerTitle>
        <BannerDescription>
          No configuration drift detected between hoplet.toml spec and live containers.
        </BannerDescription>
      </Banner>
    )
  }

  return (
    <Panel title="Runtime drift" description={`Head rev ${drift.data.head_revision}`} flush>
      <ul className="divide-y divide-border/80">
        {(drift.data.runtime_drift ?? []).map((item, idx) => {
          const liveApp = apps.find((a) => a.name === item.service || a.slug === item.service)
          const canRestart =
            canEdit &&
            Boolean(liveApp) &&
            item.kind !== 'static_missing' &&
            item.kind !== 'runtime_unavailable'
          return (
            <li
              key={`${item.service}-${item.kind}-${idx}`}
              className="flex flex-wrap items-center justify-between gap-3 px-4 py-3 text-body"
            >
              <div className="min-w-0">
                <div className="flex flex-wrap items-center gap-2">
                  <GitBranch className="size-3.5 text-warn-text" strokeWidth={1.75} aria-hidden="true" />
                  <span className="font-mono font-semibold">{item.service}</span>
                  <Badge variant="solid" color="amber" size="compact">
                    {formatDriftKind(item.kind)}
                  </Badge>
                </div>
                <div className="mt-1 font-mono text-caption text-muted-foreground">
                  expected <span className="text-foreground">{item.expected}</span> · actual{' '}
                  <span className="text-foreground">{item.actual}</span>
                </div>
              </div>
              <div className="flex items-center gap-2">
                {canRestart && liveApp ? (
                  <Button
                    type="button"
                    variant="outline"
                    size="sm"
                    disabled={restartApp.isPending}
                    onClick={() => restartApp.mutate(liveApp.id)}
                  >
                    <RotateCcw data-icon="inline-start" />
                    Restart
                  </Button>
                ) : null}
                {liveApp ? (
                  <Button
                    variant="ghost"
                    size="sm"
                    nativeButton={false}
                    render={<Link to="/apps/$appId" params={{ appId: liveApp.id }} />}
                  >
                    Open app
                  </Button>
                ) : null}
              </div>
            </li>
          )
        })}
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
