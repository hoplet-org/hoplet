import {
  AlertTriangle,
  Check,
  Copy,
  Download,
  Eye,
  EyeOff,
  FileUp,
  Lock,
  Pencil,
  Plus,
  ShieldAlert,
  Trash2,
  Upload,
  X,
} from 'lucide-react'
import { useEffect, useRef, useState, type DragEvent, type FormEvent } from 'react'
import { toast } from 'sonner'
import { Panel } from '@rig/ui/app/page'
import { Badge } from '@rig/ui/badge'
import { Button } from '@rig/ui/button'
import { Checkbox } from '@rig/ui/checkbox'
import { ConfirmDialog } from '@rig/ui/confirm-dialog'
import { Field, FieldLabel } from '@rig/ui/field'
import { Input } from '@rig/ui/input'
import { PasswordInput } from '@rig/ui/password-input'
import { Textarea } from '@rig/ui/textarea'
import { desktopApi } from '@/lib/ipc'
import type { EnvDiffPreview, EnvVar } from '@/lib/types'
import { cn } from '@rig/ui/lib/utils'

const ENV_KEY_RE = /^[A-Za-z_][A-Za-z0-9_]{0,127}$/

function quoteDotenvValue(val: string): string {
  const needsQuotes = val.length === 0 || /[\s\r\n#"'$\\]/.test(val)
  if (!needsQuotes) return val
  const escaped = val
    .replace(/\\/g, '\\\\')
    .replace(/"/g, '\\"')
    .replace(/\n/g, '\\n')
    .replace(/\r/g, '\\r')
  return `"${escaped}"`
}

function formatDotenvExport(vars: EnvVar[], revealed: Record<string, string>): string {
  return vars
    .map((v) => {
      const val = v.is_secret ? revealed[v.key] : (v.value ?? '')
      if (val === undefined) {
        return `# ${v.key}=<secret> (reveal before export to include)`
      }
      return `${v.key}=${quoteDotenvValue(val)}`
    })
    .join('\n')
    .concat(vars.length ? '\n' : '')
}

interface EnvDiffPanelProps {
  serverId: string
  appId: string
  appName?: string
  canEdit?: boolean
  env: EnvVar[]
  onApplied: () => void
}

export function EnvDiffPanel({
  serverId,
  appId,
  appName,
  canEdit = false,
  env,
  onApplied,
}: EnvDiffPanelProps) {
  const [newKey, setNewKey] = useState('')
  const [newValue, setNewValue] = useState('')
  const [newSecret, setNewSecret] = useState(true)
  const [savingVar, setSavingVar] = useState(false)

  const [editingKey, setEditingKey] = useState<string | null>(null)
  const [editingWasSecret, setEditingWasSecret] = useState(false)
  const [editValue, setEditValue] = useState('')
  const [editSecret, setEditSecret] = useState(true)

  const [revealed, setRevealed] = useState<Record<string, string>>({})
  const [revealingKey, setRevealingKey] = useState<string | null>(null)
  const [deletingKey, setDeletingKey] = useState<string | null>(null)
  const [confirmDeleteKey, setConfirmDeleteKey] = useState<string | null>(null)
  const fileInputRef = useRef<HTMLInputElement>(null)
  const scopeRef = useRef(`${serverId}:${appId}`)

  const [dragging, setDragging] = useState(false)
  const [preview, setPreview] = useState<EnvDiffPreview | null>(null)
  const [selectedKeys, setSelectedKeys] = useState<Set<string>>(new Set())
  const [secretOverrides, setSecretOverrides] = useState<Record<string, boolean>>({})
  const [busy, setBusy] = useState(false)
  const [pasteMode, setPasteMode] = useState(false)
  const [pasteText, setPasteText] = useState('')

  useEffect(() => {
    scopeRef.current = `${serverId}:${appId}`
    setRevealed({})
    setRevealingKey(null)
    setEditingKey(null)
    setEditingWasSecret(false)
    setEditValue('')
    setPreview(null)
    setSelectedKeys(new Set())
    setSecretOverrides({})
    setPasteMode(false)
    setPasteText('')
    setNewKey('')
    setNewValue('')
    setNewSecret(true)
    setConfirmDeleteKey(null)
  }, [serverId, appId])

  useEffect(() => {
    const onEnvUpdated = (ev: Event) => {
      const detail = (ev as CustomEvent<{ serverId?: string; appId?: string | null }>).detail
      if (
        !detail ||
        (detail.serverId === serverId && (!detail.appId || detail.appId === appId))
      ) {
        setRevealed({})
      }
    }
    window.addEventListener('rig:env-updated', onEnvUpdated)
    return () => window.removeEventListener('rig:env-updated', onEnvUpdated)
  }, [serverId, appId])

  async function handleAddVar(e: FormEvent) {
    e.preventDefault()
    if (!canEdit) return
    const key = newKey.trim()
    if (!key) return
    if (!ENV_KEY_RE.test(key)) {
      toast.error('Key must start with a letter or underscore and use letters, digits, or _')
      return
    }
    setSavingVar(true)
    try {
      await desktopApi.setEnvVar(serverId, appId, {
        key,
        value: newValue,
        is_secret: newSecret,
      })
      toast.success(`Saved ${key}`)
      setNewKey('')
      setNewValue('')
      setNewSecret(true)
      setRevealed((prev) => {
        const next = { ...prev }
        delete next[key]
        return next
      })
      onApplied()
    } catch (err) {
      toast.error(String(err))
    } finally {
      setSavingVar(false)
    }
  }

  function startEdit(v: EnvVar) {
    if (!canEdit) return
    setEditingKey(v.key)
    setEditingWasSecret(v.is_secret)
    setEditSecret(v.is_secret)
    // Replace-without-reveal for secrets: never auto-reveal plaintext into an input.
    setEditValue(v.is_secret ? '' : (v.value ?? ''))
  }

  async function saveEdit(key: string) {
    if (!canEdit) return
    if (editingWasSecret && editSecret && !editValue) {
      toast.error('Enter a new value to replace the stored secret')
      return
    }
    setSavingVar(true)
    try {
      await desktopApi.setEnvVar(serverId, appId, {
        key,
        value: editValue,
        is_secret: editSecret,
      })
      toast.success(`Updated ${key}`)
      setEditingKey(null)
      setEditingWasSecret(false)
      setEditValue('')
      setRevealed((prev) => {
        const next = { ...prev }
        delete next[key]
        return next
      })
      onApplied()
    } catch (err) {
      toast.error(String(err))
    } finally {
      setSavingVar(false)
    }
  }

  async function toggleReveal(key: string) {
    if (!canEdit) return
    if (revealed[key] !== undefined) {
      setRevealed((prev) => {
        const next = { ...prev }
        delete next[key]
        return next
      })
      return
    }
    const reqScope = `${serverId}:${appId}`
    setRevealingKey(key)
    try {
      const res = await desktopApi.revealEnvVar(serverId, appId, key)
      if (scopeRef.current !== reqScope) return
      setRevealed((prev) => ({ ...prev, [key]: res.value }))
    } catch (err) {
      if (scopeRef.current !== reqScope) return
      toast.error(String(err))
    } finally {
      if (scopeRef.current === reqScope) setRevealingKey(null)
    }
  }

  async function handleDelete(key: string) {
    if (!canEdit) return
    setDeletingKey(key)
    try {
      await desktopApi.deleteEnvVar(serverId, appId, key)
      toast.success(`Deleted ${key}`)
      setRevealed((prev) => {
        const next = { ...prev }
        delete next[key]
        return next
      })
      if (editingKey === key) setEditingKey(null)
      onApplied()
    } catch (err) {
      toast.error(String(err))
    } finally {
      setDeletingKey(null)
    }
  }

  function handleExportDotenv() {
    if (env.length === 0) return
    const content = formatDotenvExport(env, revealed)
    const blob = new Blob([content], { type: 'text/plain;charset=utf-8' })
    const url = URL.createObjectURL(blob)
    const a = document.createElement('a')
    a.href = url
    a.download = `${appName || 'app'}.env`
    document.body.appendChild(a)
    a.click()
    a.remove()
    URL.revokeObjectURL(url)
    toast.success('Exported .env (unrevealed secrets masked)')
  }

  async function runDiff(content: string) {
    if (!canEdit) return
    const reqScope = `${serverId}:${appId}`
    setBusy(true)
    try {
      const diff = await desktopApi.previewEnvDiff(serverId, appId, content)
      if (scopeRef.current !== reqScope) return
      setPreview(diff)
      // Preselect only added and changed plaintext rows; require explicit opt-in for secret overwrites.
      setSelectedKeys(
        new Set(
          diff.items
            .filter((i) => i.kind === 'added' || i.kind === 'changed')
            .map((i) => i.key),
        ),
      )
      setSecretOverrides({})
      setPasteMode(false)
    } catch (e) {
      if (scopeRef.current !== reqScope) return
      toast.error(String(e))
    } finally {
      if (scopeRef.current === reqScope) setBusy(false)
    }
  }

  function handleDrop(e: DragEvent<HTMLDivElement>) {
    e.preventDefault()
    setDragging(false)
    if (!canEdit) return
    const file = e.dataTransfer.files[0]
    if (!file) return
    void file.text().then(runDiff)
  }

  async function applyDiff() {
    if (!preview || !canEdit) return
    const chosen = preview.items
      .filter(
        (i) =>
          selectedKeys.has(i.key) &&
          i.kind !== 'unchanged' &&
          i.kind !== 'server_only',
      )
      .map((i) => ({
        ...i,
        incoming_is_secret:
          i.current_is_secret || (secretOverrides[i.key] ?? i.incoming_is_secret),
      }))
    if (chosen.length === 0) {
      toast.info('No changes selected to apply')
      return
    }
    setBusy(true)
    try {
      await desktopApi.applyEnvDiff(serverId, appId, chosen)
      toast.success(
        `Applied ${chosen.length} environment variable${chosen.length === 1 ? '' : 's'}`,
      )
      setPreview(null)
      setSecretOverrides({})
      setRevealed({})
      onApplied()
    } catch (e) {
      toast.error(String(e))
    } finally {
      setBusy(false)
    }
  }

  return (
    <div className="space-y-5">
      {/* Add Single Env Variable */}
      {canEdit && (
        <Panel>
          <form onSubmit={handleAddVar} className="grid gap-3 sm:grid-cols-[208px_minmax(0,1fr)_auto_auto] sm:items-end">
            <Field>
              <FieldLabel htmlFor="env-add-key">Key</FieldLabel>
              <Input
                id="env-add-key"
                type="text"
                required
                maxLength={128}
                pattern="[A-Za-z_][A-Za-z0-9_]*"
                title="Letters, digits, and underscores (cannot start with a digit)"
                value={newKey}
                onChange={(e) => setNewKey(e.target.value)}
                placeholder="DATABASE_URL"
                autoCapitalize="none"
                autoComplete="off"
                spellCheck={false}
                className="font-mono"
              />
            </Field>
            <Field>
              <FieldLabel htmlFor="env-add-value">Value</FieldLabel>
              {newSecret ? (
                <PasswordInput
                  id="env-add-value"
                  value={newValue}
                  onChange={(e) => setNewValue(e.target.value)}
                  placeholder="Enter value"
                  autoCapitalize="none"
                  autoComplete="off"
                  spellCheck={false}
                  className="font-mono"
                />
              ) : (
                <Input
                  id="env-add-value"
                  type="text"
                  value={newValue}
                  onChange={(e) => setNewValue(e.target.value)}
                  placeholder="Enter value"
                  autoCapitalize="none"
                  autoComplete="off"
                  spellCheck={false}
                  className="font-mono"
                />
              )}
            </Field>
            <label
              className="inline-flex h-9 cursor-pointer items-center gap-2 text-body text-foreground select-none"
              title="Hidden in UI; all variables are encrypted at rest"
            >
              <Checkbox
                checked={newSecret}
                onCheckedChange={(v) => setNewSecret(Boolean(v))}
              />
              Secret
            </label>
            <Button
              type="submit"
              variant="primary"
              leadingIcon={Plus}
              loading={savingVar}
              disabled={!newKey.trim()}
            >
              Add Variable
            </Button>
          </form>
        </Panel>
      )}

      {/* Current Env Vars */}
      <Panel
        title={`Environment Variables (${env.length})`}
        description="Applied on next deploy or restart."
        actions={
          env.length > 0 ? (
            <Button
              type="button"
              variant="tertiary"
              size="compact"
              leadingIcon={Download}
              onClick={handleExportDotenv}
            >
              Export .env
            </Button>
          ) : undefined
        }
        flush
      >
        {env.length === 0 ? (
          <div className="px-5 py-8 text-center text-body text-muted-foreground">
            No environment variables configured yet.
            {canEdit ? (
              <>
                {' '}
                Add one above or drop a{' '}
                <code className="rounded bg-surface px-1.5 py-0.5 font-mono text-foreground">.env</code>{' '}
                file below.
              </>
            ) : null}
          </div>
        ) : (
          <div className="divide-y divide-border/80 font-mono text-body">
            {env.map((v) => {
              const isEditing = canEdit && editingKey === v.key
              const revealedVal = revealed[v.key]
              const displayValue = v.is_secret
                ? revealedVal !== undefined
                  ? revealedVal
                  : null
                : (v.value ?? '')

              if (isEditing) {
                return (
                  <div
                    key={v.key}
                    className="flex flex-wrap items-center gap-2.5 bg-hover px-5 py-3"
                  >
                    <span className="w-52 shrink-0 truncate font-semibold text-foreground">
                      {v.key}
                    </span>
                    {editSecret ? (
                      <PasswordInput
                        size="compact"
                        value={editValue}
                        onChange={(e) => setEditValue(e.target.value)}
                        placeholder={
                          editingWasSecret ? 'Enter new value to replace' : 'value'
                        }
                        className="min-w-[200px] flex-1 font-mono"
                        autoFocus
                      />
                    ) : (
                      <Input
                        size="compact"
                        type="text"
                        value={editValue}
                        onChange={(e) => setEditValue(e.target.value)}
                        placeholder={
                          editingWasSecret ? 'Enter new value to replace' : 'value'
                        }
                        className="min-w-[200px] flex-1 font-mono"
                        autoFocus
                      />
                    )}
                    <label className="inline-flex cursor-pointer items-center gap-2 font-sans text-body text-foreground select-none">
                      <Checkbox
                        checked={editSecret}
                        onCheckedChange={(checked) => setEditSecret(Boolean(checked))}
                      />
                      Secret
                    </label>
                    <Button
                      type="button"
                      variant="primary"
                      size="compact"
                      leadingIcon={Check}
                      loading={savingVar}
                      disabled={editingWasSecret && editSecret && !editValue}
                      onClick={() => void saveEdit(v.key)}
                    >
                      Save
                    </Button>
                    <Button
                      type="button"
                      variant="ghost"
                      size="icon-compact"
                      onClick={() => {
                        setEditingKey(null)
                        setEditingWasSecret(false)
                        setEditValue('')
                      }}
                      aria-label="Cancel edit"
                    >
                      <X />
                    </Button>
                  </div>
                )
              }

              return (
                <div
                  key={v.key}
                  className="flex items-center gap-3 px-5 py-2.5 transition-colors hover:bg-hover"
                >
                  <span className="w-56 shrink-0 truncate font-semibold text-foreground">
                    {v.key}
                  </span>
                  <span className="min-w-0 flex-1 truncate text-muted-foreground">
                    {displayValue === null ? (
                      <span className="inline-flex items-center gap-1.5 text-muted-foreground">
                        <Lock className="size-3.5" />
                        •••••••• (secret)
                      </span>
                    ) : (
                      <span className="text-foreground/90">{displayValue}</span>
                    )}
                  </span>
                  <div className="flex shrink-0 items-center gap-1">
                    {v.is_secret && canEdit && (
                      <Button
                        type="button"
                        variant="ghost"
                        size="icon-compact"
                        disabled={revealingKey === v.key}
                        onClick={() => void toggleReveal(v.key)}
                        title={revealedVal !== undefined ? 'Hide secret' : 'Reveal secret'}
                        aria-label={revealedVal !== undefined ? 'Hide secret' : 'Reveal secret'}
                      >
                        {revealedVal !== undefined ? <EyeOff /> : <Eye />}
                      </Button>
                    )}
                    {(displayValue !== null || canEdit) && (
                      <Button
                        type="button"
                        variant="ghost"
                        size="icon-compact"
                        onClick={async () => {
                          let val = displayValue
                          if (val === null) {
                            if (!canEdit) return
                            try {
                              const res = await desktopApi.revealEnvVar(serverId, appId, v.key)
                              val = res.value
                            } catch (err) {
                              toast.error(String(err))
                              return
                            }
                          }
                          void navigator.clipboard.writeText(val)
                          toast.success(`Copied ${v.key}`)
                        }}
                        title="Copy value"
                        aria-label={`Copy ${v.key}`}
                      >
                        <Copy />
                      </Button>
                    )}
                    {canEdit && (
                      <>
                        <Button
                          type="button"
                          variant="ghost"
                          size="icon-compact"
                          onClick={() => startEdit(v)}
                          title="Edit variable"
                          aria-label={`Edit ${v.key}`}
                        >
                          <Pencil />
                        </Button>
                        <Button
                          type="button"
                          variant="ghost"
                          size="icon-compact"
                          disabled={deletingKey === v.key}
                          onClick={() => setConfirmDeleteKey(v.key)}
                          title="Delete variable"
                          aria-label={`Delete ${v.key}`}
                          className="text-muted-foreground hover:text-fail"
                        >
                          <Trash2 />
                        </Button>
                      </>
                    )}
                  </div>
                </div>
              )
            })}
          </div>
        )}
      </Panel>

      {/* Drag-and-drop .env bulk importer */}
      {canEdit && (
        <div
          onDragOver={(e) => {
            e.preventDefault()
            setDragging(true)
          }}
          onDragLeave={() => setDragging(false)}
          onDrop={handleDrop}
          className={cn(
            'flex flex-col items-center justify-center rounded-xl border border-dashed px-6 py-6 text-center transition-colors',
            dragging
              ? 'border-primary bg-primary/10'
              : 'border-border bg-card/60 hover:border-primary/40',
          )}
        >
          <FileUp className="mb-2 size-5 text-primary" />
          <div className="text-body font-medium text-foreground">
            Bulk import from a{' '}
            <code className="rounded bg-surface px-1.5 py-0.5 font-mono">.env</code> file
          </div>
          <p className="mt-1 text-caption text-muted-foreground">
            Drop a file or paste contents to preview changes — existing secrets stay masked and
            unchecked by default.
          </p>
          <div className="mt-4 flex flex-wrap items-center gap-2">
            <input
              ref={fileInputRef}
              type="file"
              accept=".env,.env.*,text/plain"
              className="hidden"
              onChange={(e) => {
                const f = e.target.files?.[0]
                if (f) void f.text().then(runDiff)
                e.target.value = ''
              }}
            />
            <Button
              type="button"
              variant="tertiary"
              size="compact"
              leadingIcon={Upload}
              onClick={() => fileInputRef.current?.click()}
            >
              Choose .env file
            </Button>
            <Button
              type="button"
              variant="ghost"
              size="compact"
              onClick={() => setPasteMode((v) => !v)}
            >
              {pasteMode ? 'Close paste box' : 'Or paste .env'}
            </Button>
          </div>
        </div>
      )}

      {canEdit && pasteMode && (
        <Panel>
          <div className="space-y-3">
            <Textarea
              rows={5}
              value={pasteText}
              onChange={(e) => setPasteText(e.target.value)}
              placeholder={'DATABASE_URL=postgres://…\nNODE_ENV=production'}
              className="font-mono"
            />
            <div className="flex justify-end">
              <Button
                type="button"
                variant="primary"
                loading={busy}
                disabled={!pasteText.trim()}
                onClick={() => void runDiff(pasteText)}
              >
                Preview Diff
              </Button>
            </div>
          </div>
        </Panel>
      )}

      {/* Diff preview */}
      {canEdit && preview && (
        <Panel
          title=".env Diff Preview"
          description={
            <span className="mt-1 inline-flex flex-wrap items-center gap-2 tabular-nums">
              <Badge variant="solid" color="emerald" size="compact" className="font-mono">
                +{preview.added} added
              </Badge>
              <Badge variant="solid" color="blue" size="compact" className="font-mono">
                ~{preview.changed} changed
              </Badge>
              {preview.secret_overwrites > 0 && (
                <Badge
                  variant="solid"
                  color="amber"
                  size="compact"
                  icon={ShieldAlert}
                  className="font-mono"
                >
                  {preview.secret_overwrites} secret overwrite
                  {preview.secret_overwrites === 1 ? '' : 's'}
                </Badge>
              )}
              {preview.server_only > 0 && (
                <Badge variant="solid" color="gray" size="compact" className="font-mono">
                  {preview.server_only} server-only
                </Badge>
              )}
              {preview.skipped_lines > 0 && (
                <Badge
                  variant="solid"
                  color="amber"
                  size="compact"
                  icon={AlertTriangle}
                  className="font-mono"
                >
                  {preview.skipped_lines} skipped line{preview.skipped_lines === 1 ? '' : 's'}
                </Badge>
              )}
              <span className="font-mono text-caption text-muted-foreground">
                {preview.unchanged} unchanged
              </span>
            </span>
          }
          actions={
            <>
              <Button
                type="button"
                variant="ghost"
                size="compact"
                onClick={() => setPreview(null)}
              >
                Discard
              </Button>
              <Button
                type="button"
                variant="primary"
                size="compact"
                leadingIcon={Check}
                loading={busy}
                disabled={selectedKeys.size === 0}
                onClick={applyDiff}
              >
                Apply {selectedKeys.size} change{selectedKeys.size === 1 ? '' : 's'}
              </Button>
            </>
          }
          flush
        >
          <div className="divide-y divide-border/80 font-mono text-body">
            {preview.items.map((item) => {
              const selectable = item.kind !== 'unchanged' && item.kind !== 'server_only'
              const checked = selectedKeys.has(item.key)
              const effectiveSecret =
                item.current_is_secret || (secretOverrides[item.key] ?? item.incoming_is_secret)
              return (
                <div
                  key={item.key}
                  className={cn(
                    'flex items-center gap-3 border-l-2 px-5 py-2.5',
                    item.kind === 'added'
                      ? 'border-l-ok bg-ok/[0.05]'
                      : item.kind === 'changed'
                        ? 'border-l-busy bg-busy/[0.05]'
                        : item.kind === 'secret_overwrite'
                          ? 'border-l-warn bg-warn/[0.05]'
                          : 'border-l-transparent',
                    selectable ? 'hover:bg-hover' : 'opacity-55',
                  )}
                >
                  <Checkbox
                    disabled={!selectable}
                    checked={checked}
                    aria-label={`Select ${item.key}`}
                    onCheckedChange={(isChecked) => {
                      const next = new Set(selectedKeys)
                      if (isChecked) next.add(item.key)
                      else next.delete(item.key)
                      setSelectedKeys(next)
                    }}
                  />
                  <Badge
                    variant="solid"
                    size="compact"
                    color={
                      item.kind === 'added'
                        ? 'emerald'
                        : item.kind === 'changed'
                          ? 'blue'
                          : item.kind === 'secret_overwrite'
                            ? 'amber'
                            : 'gray'
                    }
                    className="w-24 shrink-0 justify-center uppercase"
                  >
                    {item.kind === 'secret_overwrite'
                      ? 'secret'
                      : item.kind === 'server_only'
                        ? 'remote'
                        : item.kind}
                  </Badge>
                  <span className="w-52 shrink-0 truncate font-semibold text-foreground">
                    {item.key}
                  </span>
                  <span className="min-w-0 flex-1 truncate text-muted-foreground">
                    {item.kind === 'changed' && (
                      <>
                        <span className="text-muted-foreground line-through">{item.current_value}</span>
                        <span className="mx-2 text-muted-foreground">→</span>
                      </>
                    )}
                    <span className={item.kind === 'added' || item.kind === 'changed' ? 'text-ok-text' : 'text-foreground/90'}>
                      {item.kind === 'server_only'
                        ? item.incoming_preview
                        : effectiveSecret
                          ? item.incoming_value.length === 0
                            ? '(empty)'
                            : '••••••••'
                          : item.incoming_value}
                    </span>
                  </span>
                  {selectable && !item.current_is_secret && (
                    <Button
                      type="button"
                      variant={effectiveSecret ? 'secondary' : 'ghost'}
                      size="compact"
                      aria-label={`Toggle secret for ${item.key}`}
                      onClick={() =>
                        setSecretOverrides((prev) => ({
                          ...prev,
                          [item.key]: !effectiveSecret,
                        }))
                      }
                    >
                      <Lock className="size-3" />
                      {effectiveSecret ? 'Secret' : 'Plain'}
                    </Button>
                  )}
                </div>
              )
            })}
          </div>
        </Panel>
      )}

      <ConfirmDialog
        open={confirmDeleteKey !== null}
        onOpenChange={(open) => !open && setConfirmDeleteKey(null)}
        title={`Delete ${confirmDeleteKey ?? 'variable'}?`}
        description="Removed on the next deploy. The stored value cannot be recovered."
        confirmLabel="Delete variable"
        tone="danger"
        onConfirm={async () => {
          if (!confirmDeleteKey) return
          const key = confirmDeleteKey
          setConfirmDeleteKey(null)
          await handleDelete(key)
        }}
      />
    </div>
  )
}
