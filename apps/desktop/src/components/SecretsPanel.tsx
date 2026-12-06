import { useQuery, useQueryClient } from '@tanstack/react-query'
import { Copy, Eye, EyeOff, KeyRound, Lock, Plus, RefreshCw, Trash2 } from 'lucide-react'
import { useState, type FormEvent } from 'react'
import { toast } from 'sonner'
import { Panel } from '@rig/ui/app/page'
import { EmptyState } from '@rig/ui/app/state'
import { Badge } from '@rig/ui/badge'
import { Button } from '@rig/ui/button'
import { ConfirmDialog } from '@rig/ui/confirm-dialog'
import { Field, FieldLabel } from '@rig/ui/field'
import { Input } from '@rig/ui/input'
import { SkeletonRows } from './SkeletonRows'
import { relativeTime } from '@/lib/format'
import { desktopApi } from '@/lib/ipc'
import type { ProjectSecretMeta } from '@/lib/types'

interface SecretsPanelProps {
  serverId: string
  projectId: string
}

export function SecretsPanel({ serverId, projectId }: SecretsPanelProps) {
  const qc = useQueryClient()
  const [name, setName] = useState('')
  const [value, setValue] = useState('')
  const [saving, setSaving] = useState(false)
  const [revealed, setRevealed] = useState<Record<string, string>>({})
  const [revealingKey, setRevealingKey] = useState<string | null>(null)
  const [deleteTarget, setDeleteTarget] = useState<ProjectSecretMeta | null>(null)

  const secretsQuery = useQuery({
    queryKey: ['desktop', serverId, 'project-secrets', projectId],
    queryFn: () => desktopApi.listProjectSecrets(serverId, projectId),
  })

  const secrets = secretsQuery.data ?? []

  async function handleSave(e: FormEvent) {
    e.preventDefault()
    const cleanName = name.trim()
    if (!cleanName || !value) {
      toast.error('Secret name and value are required')
      return
    }
    setSaving(true)
    try {
      await desktopApi.putProjectSecret(serverId, projectId, cleanName, value)
      toast.success(`Stored vault:${cleanName} (sealed end-to-end)`)
      setName('')
      setValue('')
      setRevealed((prev) => {
        const next = { ...prev }
        delete next[cleanName]
        return next
      })
      await qc.invalidateQueries({ queryKey: ['desktop', serverId, 'project-secrets', projectId] })
    } catch (err) {
      toast.error(String(err))
    } finally {
      setSaving(false)
    }
  }

  async function handleReveal(secretName: string) {
    if (revealed[secretName] !== undefined) {
      setRevealed((prev) => {
        const next = { ...prev }
        delete next[secretName]
        return next
      })
      return
    }
    setRevealingKey(secretName)
    try {
      const res = await desktopApi.revealProjectSecret(serverId, projectId, secretName)
      setRevealed((prev) => ({ ...prev, [secretName]: res.value }))
    } catch (err) {
      toast.error(String(err))
    } finally {
      setRevealingKey(null)
    }
  }

  return (
    <div className="space-y-4">
      <form
        onSubmit={(e) => void handleSave(e)}
        className="grid gap-3 rounded-xl border border-border/80 bg-card p-4 sm:grid-cols-[1fr_1.4fr_auto] sm:items-end"
      >
        <Field>
          <FieldLabel htmlFor="vault-secret-name">Secret name</FieldLabel>
          <Input
            id="vault-secret-name"
            placeholder="STRIPE_SECRET_KEY"
            value={name}
            onChange={(e) => setName(e.target.value)}
            className="font-mono"
          />
        </Field>
        <Field>
          <FieldLabel htmlFor="vault-secret-value">Value (encrypted client-side)</FieldLabel>
          <Input
            id="vault-secret-value"
            type="password"
            placeholder="sk_live_…"
            value={value}
            onChange={(e) => setValue(e.target.value)}
            className="font-mono"
          />
        </Field>
        <Button type="submit" variant="primary" leadingIcon={Plus} loading={saving}>
          Set secret
        </Button>
      </form>

      {secretsQuery.isLoading ? (
        <Panel flush>
          <SkeletonRows rows={3} />
        </Panel>
      ) : secrets.length === 0 ? (
        <EmptyState icon={KeyRound} title="No project vault secrets yet">
          Store encrypted secrets here and reference them in rig.toml as &ldquo;vault:SECRET_NAME&rdquo;.
        </EmptyState>
      ) : (
        <Panel flush>
          <div className="divide-y divide-border/70">
          {secrets.map((sec) => {
            const plain = revealed[sec.path]
            return (
              <div
                key={sec.path}
                className="flex flex-wrap items-center justify-between gap-3 px-4 py-3"
              >
                <div className="min-w-0 flex-1 space-y-1">
                  <div className="flex flex-wrap items-center gap-2">
                    <Lock className="size-3.5 text-muted-foreground" />
                    <code className="font-mono text-[13px] font-medium text-foreground">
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
                  <div className="text-[12px] text-muted-foreground tabular-nums">
                    Updated {relativeTime(sec.updated_at)}
                    {sec.created_by ? ` by ${sec.created_by}` : ''}
                  </div>
                  {plain !== undefined && (
                    <div className="mt-1.5 flex items-center gap-2 rounded-md border border-border/70 bg-surface px-2.5 py-1.5 font-mono text-[12px]">
                      <span className="min-w-0 flex-1 break-all">{plain}</span>
                      <Button
                        type="button"
                        variant="ghost"
                        size="icon-compact"
                        aria-label={`Copy ${sec.path}`}
                        onClick={() => {
                          void navigator.clipboard.writeText(plain)
                          toast.success(`Copied ${sec.path}`)
                        }}
                      >
                        <Copy className="size-3.5" />
                      </Button>
                    </div>
                  )}
                </div>

                <div className="flex items-center gap-1.5">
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
                  <Button
                    type="button"
                    variant="ghost"
                    size="icon-compact"
                    loading={revealingKey === sec.path}
                    onClick={() => void handleReveal(sec.path)}
                    aria-label={plain !== undefined ? `Hide ${sec.path}` : `Reveal ${sec.path}`}
                    title={plain !== undefined ? 'Hide secret' : 'Reveal secret (audited)'}
                  >
                    {plain !== undefined ? <EyeOff className="size-3.5" /> : <Eye className="size-3.5" />}
                  </Button>
                  <Button
                    type="button"
                    variant="ghost"
                    size="icon-compact"
                    onClick={() => setDeleteTarget(sec)}
                    aria-label={`Delete ${sec.path}`}
                    title="Delete secret"
                    className="text-muted-foreground hover:text-fail"
                  >
                    <Trash2 className="size-3.5" />
                  </Button>
                </div>
              </div>
            )
          })}
          </div>
        </Panel>
      )}

      <ConfirmDialog
        open={Boolean(deleteTarget)}
        onOpenChange={(open) => !open && setDeleteTarget(null)}
        title={`Delete secret ${deleteTarget?.path ?? ''}?`}
        description="Services referencing this vault secret will fail on next deploy until a new value is set."
        confirmLabel="Delete secret"
        tone="danger"
        onConfirm={async () => {
          if (!deleteTarget) return
          await desktopApi.deleteProjectSecret(serverId, projectId, deleteTarget.path)
          toast.success(`Deleted ${deleteTarget.path}`)
          setDeleteTarget(null)
          await qc.invalidateQueries({
            queryKey: ['desktop', serverId, 'project-secrets', projectId],
          })
        }}
      />
    </div>
  )
}
