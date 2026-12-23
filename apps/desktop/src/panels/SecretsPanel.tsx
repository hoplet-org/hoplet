import { useQuery, useQueryClient } from '@tanstack/react-query'
import { KeyRound, Lock, Plus, RefreshCw, Trash2 } from 'lucide-react'
import { useEffect, useState, type FormEvent } from 'react'
import { toast } from '@hoplet/ui/toast'
import { Panel } from '@hoplet/ui/app/page'
import { EmptyState } from '@hoplet/ui/app/state'
import { Badge } from '@hoplet/ui/badge'
import { Banner, BannerAction, BannerActions, BannerDescription, BannerTitle } from '@hoplet/ui/banner'
import { Button } from '@hoplet/ui/button'
import { ConfirmDialog } from '@hoplet/ui/confirm-dialog'
import { Field, FieldLabel } from '@hoplet/ui/field'
import { Input } from '@hoplet/ui/input'
import { KeyReveal } from '@hoplet/ui/key-reveal'
import { PasswordInput } from '@hoplet/ui/password-input'
import { SkeletonRows } from '../components/SkeletonRows'
import { relativeTime } from '@/lib/format'
import { desktopApi } from '@/lib/ipc'
import type { ProjectSecretMeta } from '@/lib/types'

const UUID_RE = /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/i

interface SecretsPanelProps {
  serverId: string
  projectId: string
  canEdit?: boolean
  canReveal?: boolean
}

export function SecretsPanel({
  serverId,
  projectId,
  canEdit = false,
  canReveal = false,
}: SecretsPanelProps) {
  const qc = useQueryClient()
  const [name, setName] = useState('')
  const [value, setValue] = useState('')
  const [saving, setSaving] = useState(false)
  // Bumping remounts every KeyReveal, which drops the values they fetched.
  const [revealEpoch, setRevealEpoch] = useState(0)
  // Kept after close so the dialog title does not flash empty.
  const [deleteTarget, setDeleteTarget] = useState<ProjectSecretMeta | null>(null)
  const [deleteOpen, setDeleteOpen] = useState(false)

  useEffect(() => {
    setName('')
    setValue('')
    setDeleteOpen(false)
  }, [serverId, projectId])

  useEffect(() => {
    const onSecretUpdated = (ev: Event) => {
      const detail = (ev as CustomEvent<{ serverId?: string; projectId?: string | null }>).detail
      if (
        !detail ||
        (detail.serverId === serverId && (!detail.projectId || detail.projectId === projectId))
      ) {
        setRevealEpoch((n) => n + 1)
      }
    }
    window.addEventListener('hoplet:secret-updated', onSecretUpdated)
    return () => window.removeEventListener('hoplet:secret-updated', onSecretUpdated)
  }, [serverId, projectId])

  const secretsQuery = useQuery({
    queryKey: ['desktop', serverId, 'project-secrets', projectId],
    queryFn: () => desktopApi.listProjectSecrets(serverId, projectId),
  })

  const secrets = secretsQuery.data ?? []

  async function handleSave(e: FormEvent) {
    e.preventDefault()
    if (!canEdit) return
    const cleanName = name.trim()
    if (!cleanName || !value) {
      toast.error('Secret path and value are required')
      return
    }
    setSaving(true)
    try {
      const saved = await desktopApi.putProjectSecret(serverId, projectId, cleanName, value)
      toast.success(
        saved.sealed
          ? `Stored vault:${saved.path} (sealed end-to-end)`
          : `Stored vault:${saved.path}`,
      )
      setName('')
      setValue('')
      setRevealEpoch((n) => n + 1)
      await qc.invalidateQueries({ queryKey: ['desktop', serverId, 'project-secrets', projectId] })
    } catch (err) {
      toast.error(String(err))
    } finally {
      setSaving(false)
    }
  }

  async function revealSecret(secretName: string) {
    try {
      const res = await desktopApi.revealProjectSecret(serverId, projectId, secretName)
      return res.value
    } catch (err) {
      toast.error(String(err))
      throw err
    }
  }

  return (
    <div className="space-y-4">
      {canEdit && (
        <form
          onSubmit={(e) => void handleSave(e)}
          className="grid gap-3 rounded-xl border border-border/80 bg-card p-4 sm:grid-cols-[1fr_1.4fr_auto] sm:items-end"
        >
          <Field>
            <FieldLabel htmlFor="vault-secret-name">Secret path (case-sensitive)</FieldLabel>
            <Input
              id="vault-secret-name"
              placeholder="prod/stripe_key"
              value={name}
              onChange={(e) => setName(e.target.value)}
              autoCapitalize="none"
              autoComplete="off"
              spellCheck={false}
              className="font-mono"
            />
          </Field>
          <Field>
            <FieldLabel htmlFor="vault-secret-value">Value</FieldLabel>
            <PasswordInput
              id="vault-secret-value"
              placeholder="sk_live_…"
              value={value}
              onChange={(e) => setValue(e.target.value)}
              autoCapitalize="none"
              autoComplete="off"
              spellCheck={false}
              className="font-mono"
            />
          </Field>
          <Button type="submit" variant="primary" leadingIcon={Plus} loading={saving}>
            Set secret
          </Button>
        </form>
      )}

      {secretsQuery.isLoading ? (
        <Panel flush>
          <SkeletonRows rows={3} />
        </Panel>
      ) : secretsQuery.isError ? (
        <Banner status="error" contrast="high" size="compact">
          <BannerTitle>Could not load project vault secrets</BannerTitle>
          <BannerDescription>
            {secretsQuery.error instanceof Error
              ? secretsQuery.error.message
              : String(secretsQuery.error)}
          </BannerDescription>
          <BannerActions>
            <BannerAction onClick={() => void secretsQuery.refetch()}>Retry</BannerAction>
          </BannerActions>
        </Banner>
      ) : secrets.length === 0 ? (
        <EmptyState icon={KeyRound} title="No project vault secrets yet">
          Store encrypted secrets here and reference them via{' '}
          <code className="font-mono">vault:prod/stripe_key</code>.
        </EmptyState>
      ) : (
        <Panel flush>
          <div className="divide-y divide-border/70">
            {secrets.map((sec) => {
              return (
                <div
                  key={sec.path}
                  className="flex flex-wrap items-center justify-between gap-3 px-4 py-3"
                >
                  <div className="min-w-0 flex-1 space-y-1">
                    <div className="flex flex-wrap items-center gap-2">
                      <Lock className="size-3.5 text-muted-foreground" />
                      <code className="font-mono text-body font-medium text-foreground">
                        vault:{sec.path}
                      </code>
                      <Badge variant="solid" color="gray" size="compact" className="font-mono tabular-nums">
                        v{sec.version}
                      </Badge>
                      {sec.needs_restart && (
                        <Badge variant="solid" color="amber" size="compact">
                          Restart needed
                        </Badge>
                      )}
                      {sec.referenced_by.map((svc) => (
                        <Badge key={svc} variant="solid" color="gray" size="compact">
                          {svc}
                        </Badge>
                      ))}
                    </div>
                    <div
                      className="text-caption text-muted-foreground tabular-nums"
                      title={
                        sec.created_by && UUID_RE.test(sec.created_by)
                          ? `Updated by ${sec.created_by}`
                          : undefined
                      }
                    >
                      Updated {relativeTime(sec.updated_at)}
                      {sec.created_by && !UUID_RE.test(sec.created_by)
                        ? ` by ${sec.created_by}`
                        : ''}
                    </div>
                    {canReveal && (
                      <KeyReveal
                        key={`${serverId}:${projectId}:${sec.path}:${sec.version}:${revealEpoch}`}
                        aria-label={sec.path}
                        onReveal={() => revealSecret(sec.path)}
                        onCopy={() => toast.success(`Copied ${sec.path}`)}
                        size="compact"
                        wrap
                        className="mt-1.5 max-w-xl"
                      />
                    )}
                  </div>

                  {canEdit && (
                    <div className="flex items-center gap-1.5">
                      {canEdit && (
                        <Button
                          type="button"
                          variant="tertiary"
                          size="compact"
                          leadingIcon={RefreshCw}
                          onClick={() => {
                            setName(sec.path)
                            setValue('')
                          }}
                        >
                          Rotate
                        </Button>
                      )}
                      {canEdit && (
                        <Button
                          type="button"
                          variant="ghost"
                          size="icon-compact"
                          onClick={() => {
                            setDeleteTarget(sec)
                            setDeleteOpen(true)
                          }}
                          aria-label={`Delete ${sec.path}`}
                          title="Delete secret"
                          className="text-muted-foreground hover:text-fail"
                        >
                          <Trash2 className="size-3.5" />
                        </Button>
                      )}
                    </div>
                  )}
                </div>
              )
            })}
          </div>
        </Panel>
      )}

      <ConfirmDialog
        open={deleteOpen}
        onOpenChange={setDeleteOpen}
        title={`Delete secret ${deleteTarget?.path ?? ''}?`}
        description="Services referencing this vault secret will fail on next deploy until a new value is set."
        confirmLabel="Delete secret"
        tone="danger"
        onConfirm={async () => {
          if (!deleteTarget) return
          await desktopApi.deleteProjectSecret(serverId, projectId, deleteTarget.path)
          toast.success(`Deleted ${deleteTarget.path}`)
          await qc.invalidateQueries({
            queryKey: ['desktop', serverId, 'project-secrets', projectId],
          })
        }}
      />
    </div>
  )
}
