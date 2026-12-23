import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import { createFileRoute } from '@tanstack/react-router'
import {
  AlertTriangle,
  Download,
  Eye,
  EyeOff,
  FileUp,
  KeyRound,
  Lock,
  Pencil,
  Plus,
  ShieldAlert,
  Trash2,
  Upload,
} from 'lucide-react'
import { useEffect, useRef, useState, type FormEvent } from 'react'
import { toast } from 'sonner'

import { api, unwrap, type Schemas } from '@/api/client'
import { appQuery, envQuery, meQuery } from '@/api/queries'
import { CopyButton } from '@/components/app/copy-button'
import { EmptyState, ErrorState } from '@/components/app/state'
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
import { ENV_UPDATED_EVENT } from '@/hooks/use-server-events'
import { diffDotenv, formatDotenv, maskEnvPreview, type DotenvDiffPreview } from '@/lib/dotenv'
import { hasRole } from '@/lib/nav'
import { Panel } from '@rig/ui/app/page'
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
import { Field, FieldDescription, FieldGroup, FieldLabel } from '@rig/ui/field'
import { Input } from '@rig/ui/input'
import { PasswordInput } from '@rig/ui/password-input'
import { Table, TableBody, TableCell, TableHead, TableHeader, TableRow } from '@rig/ui/table'
import { Textarea } from '@rig/ui/textarea'
import { Tooltip } from '@rig/ui/tooltip'

type EnvVar = Schemas['EnvVar']
type DialogTarget = EnvVar | 'new' | null

const MASK = '••••••••••••'

export const Route = createFileRoute('/_app/apps/$appId/environment')({
  staticData: { crumb: 'Environment' },
  component: AppEnvironment,
})

function AppEnvironment() {
  const { appId } = Route.useParams()
  const { data: app } = useQuery(appQuery(appId))
  const vars = useQuery(envQuery(appId))
  const { data: me } = useQuery(meQuery)
  const canEdit = me ? hasRole(me.role, 'developer') : false
  const isCompose = app?.build_type === 'compose'

  const [target, setTarget] = useState<DialogTarget>(null)
  const [importOpen, setImportOpen] = useState(false)
  const [deleting, setDeleting] = useState<EnvVar | null>(null)
  const [revealed, setRevealed] = useState<Record<string, string>>({})
  const scopeRef = useRef(appId)

  useEffect(() => {
    scopeRef.current = appId
    setRevealed({})
    setTarget(null)
    setDeleting(null)
    setImportOpen(false)
  }, [appId])

  useEffect(() => {
    const onEnvUpdated = (ev: Event) => {
      const detail = (ev as CustomEvent<{ appId: string; key: string | null }>).detail
      if (!detail || detail.appId === appId) {
        setRevealed({})
      }
    }
    window.addEventListener(ENV_UPDATED_EVENT, onEnvUpdated)
    return () => window.removeEventListener(ENV_UPDATED_EVENT, onEnvUpdated)
  }, [appId])

  const forget = (key: string) =>
    setRevealed((prev) => {
      const { [key]: _removed, ...rest } = prev
      return rest
    })

  const reveal = useMutation({
    mutationFn: ({ reqAppId, key }: { reqAppId: string; key: string }) =>
      unwrap(api.POST('/api/v1/apps/{id}/env/{key}/reveal', { params: { path: { id: reqAppId, key } } })),
    onSuccess: (data, variables) => {
      if (scopeRef.current !== variables.reqAppId) return
      setRevealed((prev) => ({ ...prev, [data.key]: data.value }))
    },
  })
  const revealing = reveal.isPending ? reveal.variables?.key : undefined

  function handleExportDotenv() {
    if (!vars.data?.length) return
    const content = formatDotenv(vars.data, revealed)
    const blob = new Blob([content], { type: 'text/plain;charset=utf-8' })
    const url = URL.createObjectURL(blob)
    const a = document.createElement('a')
    a.href = url
    a.download = `${app?.slug ?? 'app'}.env`
    document.body.appendChild(a)
    a.click()
    a.remove()
    URL.revokeObjectURL(url)
    toast.success('Exported .env (unrevealed secrets masked)')
  }

  const actionsBar = (
    <div className="flex flex-wrap items-center gap-2">
      {vars.data?.length ? (
        <Button variant="outline" onClick={handleExportDotenv}>
          <Download data-icon="inline-start" />
          Export .env
        </Button>
      ) : null}
      {canEdit ? (
        <>
          <Button variant="outline" onClick={() => setImportOpen(true)}>
            <FileUp data-icon="inline-start" />
            Import .env
          </Button>
          <Button onClick={() => setTarget('new')}>
            <Plus data-icon="inline-start" />
            Add variable
          </Button>
        </>
      ) : null}
    </div>
  )

  return (
    <div className="flex flex-col gap-4">
      {isCompose ? (
        <Banner status="info" size="compact">
          <BannerTitle>Docker Compose environment (.env)</BannerTitle>
          <BannerDescription>
            Written to the stack&apos;s <code className="font-mono">.env</code> file for{' '}
            <code className="font-mono">{'${VAR}'}</code> substitution across{' '}
            <code className="font-mono">{app?.compose_path || 'docker-compose.yml'}</code> and injected into the primary
            service.
          </BannerDescription>
        </Banner>
      ) : null}

      {vars.data?.length ? (
        <div className="flex flex-wrap items-center justify-between gap-x-6 gap-y-3">
          <p className="text-body text-muted-foreground tabular-nums">
            {vars.data.length} variable{vars.data.length === 1 ? '' : 's'} · Applied on next deploy or restart.
          </p>
          {actionsBar}
        </div>
      ) : null}

      {vars.isPending ? (
        <Panel>
          <div className="space-y-2">
            {Array.from({ length: 3 }, (_, i) => (
              <Skeleton key={i} className="h-9" />
            ))}
          </div>
        </Panel>
      ) : vars.isError ? (
        <ErrorState error={vars.error} onRetry={() => void vars.refetch()} />
      ) : vars.data.length === 0 ? (
        <Panel>
          <EmptyState icon={KeyRound} title="No variables yet" action={canEdit ? actionsBar : undefined}>
            Add variables or import a <code className="font-mono">.env</code> file.
          </EmptyState>
        </Panel>
      ) : (
        <Panel flush>
          {/* Mobile stacked layout (< sm) so row actions stay visible without horizontal scroll */}
          <ul className="divide-y divide-border/80 sm:hidden">
            {vars.data.map((v) => {
              const shown: string | undefined = v.is_secret ? revealed[v.key] : (v.value ?? '')
              const isRevealed = v.is_secret && revealed[v.key] !== undefined
              return (
                <li key={v.key} className="flex flex-col gap-1.5 px-4 py-3">
                  <div className="flex items-center justify-between gap-2">
                    <div className="flex min-w-0 items-center gap-1.5">
                      <code className="truncate text-body font-medium text-foreground" title={v.key}>
                        {v.key}
                      </code>
                      {v.is_secret ? (
                        <Badge
                          variant="solid"
                          color="gray"
                          size="compact"
                          icon={Lock}
                          className="shrink-0 text-muted-foreground"
                        >
                          Secret
                        </Badge>
                      ) : null}
                    </div>
                    <div className="flex shrink-0 items-center gap-0.5">
                      {v.is_secret && canEdit ? (
                        <Button
                          variant="ghost"
                          size="icon-sm"
                          aria-label={isRevealed ? `Hide value of ${v.key}` : `Show value of ${v.key}`}
                          disabled={revealing === v.key}
                          onClick={() =>
                            isRevealed ? forget(v.key) : reveal.mutate({ reqAppId: appId, key: v.key })
                          }
                        >
                          {revealing === v.key ? <Spinner /> : isRevealed ? <EyeOff /> : <Eye />}
                        </Button>
                      ) : null}
                      {shown !== undefined ? <CopyButton value={shown} label={`Copy value of ${v.key}`} /> : null}
                      {canEdit ? (
                        <>
                          <Button
                            variant="ghost"
                            size="icon-sm"
                            aria-label={`Edit ${v.key}`}
                            onClick={() => setTarget(v)}
                          >
                            <Pencil />
                          </Button>
                          <Button
                            variant="ghost"
                            size="icon-sm"
                            aria-label={`Delete ${v.key}`}
                            onClick={() => setDeleting(v)}
                          >
                            <Trash2 />
                          </Button>
                        </>
                      ) : null}
                    </div>
                  </div>
                  <code className="block truncate text-caption text-muted-foreground" title={shown}>
                    {shown ?? MASK}
                  </code>
                </li>
              )
            })}
          </ul>

          {/* Desktop table (>= sm) */}
          <div className="hidden sm:block">
            <Table>
              <TableHeader>
                <TableRow>
                  <TableHead className="pl-4">Key</TableHead>
                  <TableHead className="w-20">Visibility</TableHead>
                  <TableHead>Value</TableHead>
                  <TableHead className="w-36 pr-4" />
                </TableRow>
              </TableHeader>
              <TableBody>
                {vars.data.map((v, index) => {
                  const shown: string | undefined = v.is_secret ? revealed[v.key] : (v.value ?? '')
                  const isRevealed = v.is_secret && revealed[v.key] !== undefined
                  return (
                    <TableRow key={v.key} index={index}>
                      <TableCell className="min-w-0 pl-4">
                        <code
                          className="block truncate text-body font-medium text-foreground"
                          title={v.key}
                        >
                          {v.key}
                        </code>
                      </TableCell>
                      <TableCell className="whitespace-nowrap">
                        {v.is_secret ? (
                          <Badge
                            variant="solid"
                            color="gray"
                            size="compact"
                            icon={Lock}
                            className="text-muted-foreground"
                          >
                            Secret
                          </Badge>
                        ) : (
                          <span className="text-caption text-muted-foreground">Plain</span>
                        )}
                      </TableCell>
                      <TableCell className="min-w-0">
                        <code
                          className="block truncate text-body text-muted-foreground"
                          title={shown}
                        >
                          {shown ?? MASK}
                        </code>
                      </TableCell>
                      <TableCell className="pr-4">
                        <div className="flex items-center justify-end gap-0.5">
                          {v.is_secret && canEdit ? (
                            <Tooltip content={isRevealed ? 'Hide value' : 'Reveal value'}>
                              <Button
                                variant="ghost"
                                size="icon-sm"
                                aria-label={isRevealed ? `Hide value of ${v.key}` : `Show value of ${v.key}`}
                                disabled={revealing === v.key}
                                onClick={() =>
                                  isRevealed ? forget(v.key) : reveal.mutate({ reqAppId: appId, key: v.key })
                                }
                              >
                                {revealing === v.key ? <Spinner /> : isRevealed ? <EyeOff /> : <Eye />}
                              </Button>
                            </Tooltip>
                          ) : null}
                          {shown !== undefined ? <CopyButton value={shown} label={`Copy value of ${v.key}`} /> : null}
                          {canEdit ? (
                            <>
                              <Tooltip content="Edit">
                                <Button
                                  variant="ghost"
                                  size="icon-sm"
                                  aria-label={`Edit ${v.key}`}
                                  onClick={() => setTarget(v)}
                                >
                                  <Pencil />
                                </Button>
                              </Tooltip>
                              <Tooltip content="Delete">
                                <Button
                                  variant="ghost"
                                  size="icon-sm"
                                  aria-label={`Delete ${v.key}`}
                                  className="hover:text-fail"
                                  onClick={() => setDeleting(v)}
                                >
                                  <Trash2 />
                                </Button>
                              </Tooltip>
                            </>
                          ) : null}
                        </div>
                      </TableCell>
                    </TableRow>
                  )
                })}
              </TableBody>
            </Table>
          </div>
        </Panel>
      )}

      <VariableDialog appId={appId} target={target} onClose={() => setTarget(null)} onSaved={forget} />
      <BulkImportDialog
        appId={appId}
        open={importOpen}
        currentVars={vars.data ?? []}
        onClose={() => setImportOpen(false)}
        onImported={() => setRevealed({})}
      />
      <DeleteVariableDialog appId={appId} variable={deleting} onClose={() => setDeleting(null)} onDeleted={forget} />
    </div>
  )
}

function VariableDialog({
  appId,
  target,
  onClose,
  onSaved,
}: {
  appId: string
  target: DialogTarget
  onClose: () => void
  onSaved: (key: string) => void
}) {
  return (
    <Dialog open={target !== null} onOpenChange={(open) => (open ? undefined : onClose())}>
      <DialogContent size="lg">
        {target ? (
          <VariableForm
            key={target === 'new' ? 'new' : target.key}
            appId={appId}
            existing={target === 'new' ? null : target}
            onClose={onClose}
            onSaved={onSaved}
          />
        ) : null}
      </DialogContent>
    </Dialog>
  )
}

function VariableForm({
  appId,
  existing,
  onClose,
  onSaved,
}: {
  appId: string
  existing: EnvVar | null
  onClose: () => void
  onSaved: (key: string) => void
}) {
  const queryClient = useQueryClient()
  const [secret, setSecret] = useState(existing?.is_secret ?? true)
  const [value, setValue] = useState(existing && !existing.is_secret ? (existing.value ?? '') : '')
  const [multiline, setMultiline] = useState(
    Boolean(existing && !existing.is_secret && (existing.value ?? '').includes('\n')),
  )
  const editing = existing !== null

  const save = useMutation({
    mutationFn: (body: Schemas['SetEnvVarRequest']) =>
      unwrap(api.PUT('/api/v1/apps/{id}/env', { params: { path: { id: appId } }, body })),
    meta: { success: 'Variable saved' },
    onSuccess: async (_data, body) => {
      onSaved(body.key)
      onClose()
      await queryClient.invalidateQueries({ queryKey: ['apps', appId] })
    },
  })

  function submit(e: FormEvent<HTMLFormElement>) {
    e.preventDefault()
    const form = new FormData(e.currentTarget)
    save.mutate({
      key: editing ? existing.key : String(form.get('key') ?? '').trim(),
      value,
      is_secret: secret,
    })
  }

  return (
    <form onSubmit={submit} className="contents">
      <DialogHeader>
        <DialogTitle>{editing ? `Edit ${existing.key}` : 'Add variable'}</DialogTitle>
        <DialogDescription>
          {editing && existing.is_secret
            ? 'Enter a new value to replace the stored secret.'
            : 'Applies on the next deploy or restart.'}
        </DialogDescription>
      </DialogHeader>
      <FieldGroup>
        <Field>
          <FieldLabel htmlFor="env-key">Key</FieldLabel>
          <Input
            id="env-key"
            name="key"
            className="font-mono"
            required
            maxLength={128}
            pattern="[A-Za-z_][A-Za-z0-9_]*"
            placeholder="DATABASE_URL"
            defaultValue={existing?.key}
            readOnly={editing}
            autoFocus={!editing}
            autoCapitalize="none"
            autoComplete="off"
            spellCheck={false}
          />
          {!editing ? (
            <FieldDescription>Letters, digits, and underscores (cannot start with a digit).</FieldDescription>
          ) : null}
        </Field>
        <Field>
          <div className="flex items-center justify-between gap-2">
            <FieldLabel htmlFor="env-value">Value</FieldLabel>
            <Button
              type="button"
              variant="ghost"
              size="xs"
              onClick={() => setMultiline((m) => !m)}
            >
              {multiline ? 'Single line' : 'Multiline'}
            </Button>
          </div>
          {multiline ? (
            <Textarea
              id="env-value"
              name="value"
              className="font-mono"
              rows={4}
              required={secret}
              value={value}
              onChange={(e) => setValue(e.target.value)}
              placeholder={editing && existing.is_secret ? 'Enter a new value to replace' : undefined}
              autoFocus={editing}
              autoCapitalize="none"
              autoComplete="off"
              spellCheck={false}
            />
          ) : secret ? (
            <PasswordInput
              id="env-value"
              name="value"
              className="font-mono"
              required
              value={value}
              onChange={(e) => setValue(e.target.value)}
              placeholder={editing && existing.is_secret ? 'Enter a new value to replace' : undefined}
              autoFocus={editing}
              autoCapitalize="none"
              autoComplete="off"
              spellCheck={false}
            />
          ) : (
            <Input
              id="env-value"
              name="value"
              className="font-mono"
              value={value}
              onChange={(e) => setValue(e.target.value)}
              autoFocus={editing}
              autoCapitalize="none"
              autoComplete="off"
              spellCheck={false}
            />
          )}
        </Field>
        <label
          htmlFor="env-secret"
          className="flex cursor-pointer items-start gap-3 rounded-lg border border-border/80 bg-surface/40 px-3 py-2.5 select-none"
        >
          <Checkbox
            id="env-secret"
            className="mt-0.5"
            checked={secret}
            onCheckedChange={(v) => setSecret(v === true)}
            aria-label="Secret"
          />
          <span className="min-w-0">
            <span className="block text-body font-medium">Secret</span>
            <span className="block text-caption text-muted-foreground">
              Hidden in UI; all variables are encrypted at rest
            </span>
          </span>
        </label>
      </FieldGroup>
      <DialogFooter>
        <Button type="button" variant="outline" onClick={onClose}>
          Cancel
        </Button>
        <Button type="submit" loading={save.isPending} disabled={save.isPending}>
          {editing ? 'Save variable' : 'Add variable'}
        </Button>
      </DialogFooter>
    </form>
  )
}

function BulkImportDialog({
  appId,
  open,
  currentVars,
  onClose,
  onImported,
}: {
  appId: string
  open: boolean
  currentVars: EnvVar[]
  onClose: () => void
  onImported: () => void
}) {
  const queryClient = useQueryClient()
  const fileRef = useRef<HTMLInputElement>(null)
  const [rawText, setRawText] = useState('')
  const [preview, setPreview] = useState<DotenvDiffPreview | null>(null)
  const [selectedKeys, setSelectedKeys] = useState<Set<string>>(new Set())
  const [secretOverrides, setSecretOverrides] = useState<Record<string, boolean>>({})

  useEffect(() => {
    if (!open) {
      setRawText('')
      setPreview(null)
      setSelectedKeys(new Set())
      setSecretOverrides({})
    }
  }, [open])

  function buildPreview(content: string) {
    const next = diffDotenv(content, currentVars)
    setPreview(next)
    // Pre-select only added and changed plaintext rows; require explicit opt-in for secret overwrites.
    setSelectedKeys(
      new Set(
        next.items
          .filter((i) => i.kind === 'added' || i.kind === 'changed')
          .map((i) => i.key),
      ),
    )
    setSecretOverrides({})
  }

  const bulkSave = useMutation({
    mutationFn: (vars: Schemas['SetEnvVarRequest'][]) =>
      unwrap(
        api.PUT('/api/v1/apps/{id}/env/bulk', {
          params: { path: { id: appId } },
          body: { vars, replace: false },
        }),
      ),
    meta: { success: 'Variables imported' },
    onSuccess: async () => {
      onImported()
      onClose()
      await queryClient.invalidateQueries({ queryKey: ['apps', appId] })
    },
  })

  function handleApply() {
    if (!preview) return
    const chosen = preview.items.filter(
      (i) =>
        selectedKeys.has(i.key) &&
        i.kind !== 'unchanged' &&
        i.kind !== 'server_only',
    )
    if (chosen.length === 0) return
    bulkSave.mutate(
      chosen.map((item) => ({
        key: item.key,
        value: item.incomingValue,
        is_secret:
          item.currentIsSecret ||
          (secretOverrides[item.key] ?? item.incomingIsSecret),
      })),
    )
  }

  return (
    <Dialog open={open} onOpenChange={(next) => (!next ? onClose() : undefined)}>
      <DialogContent size="lg" className="max-w-2xl">
        <DialogHeader>
          <DialogTitle>Import .env</DialogTitle>
          <DialogDescription>
            Existing secrets stay masked and require explicit opt-in before overwriting.
          </DialogDescription>
        </DialogHeader>

        {!preview ? (
          <div className="space-y-3">
            <div className="flex items-center justify-between gap-2">
              <span className="text-caption text-muted-foreground">
                Paste <code className="font-mono">.env</code> content or upload a file.
              </span>
              <input
                ref={fileRef}
                type="file"
                accept=".env,.env.*,text/plain"
                className="hidden"
                onChange={(e) => {
                  const file = e.target.files?.[0]
                  if (file) {
                    void file.text().then((text) => {
                      setRawText(text)
                      buildPreview(text)
                    })
                  }
                  e.target.value = ''
                }}
              />
              <Button
                type="button"
                variant="outline"
                size="sm"
                onClick={() => fileRef.current?.click()}
              >
                <Upload data-icon="inline-start" />
                Choose file
              </Button>
            </div>
            <Textarea
              rows={8}
              value={rawText}
              onChange={(e) => setRawText(e.target.value)}
              placeholder={'DATABASE_URL=postgres://...\nNODE_ENV=production'}
              className="font-mono text-caption"
              autoCapitalize="none"
              autoComplete="off"
              spellCheck={false}
            />
          </div>
        ) : (
          <div className="space-y-3">
            <div className="flex flex-wrap items-center gap-2 text-caption tabular-nums">
              <Badge variant="solid" color="emerald" size="compact" className="font-mono">
                +{preview.added} added
              </Badge>
              <Badge variant="solid" color="blue" size="compact" className="font-mono">
                ~{preview.changed} changed
              </Badge>
              {preview.secretOverwrites > 0 ? (
                <Badge variant="solid" color="amber" size="compact" icon={ShieldAlert} className="font-mono">
                  {preview.secretOverwrites} secret overwrite{preview.secretOverwrites === 1 ? '' : 's'}
                </Badge>
              ) : null}
              {preview.serverOnly > 0 ? (
                <Badge variant="solid" color="gray" size="compact" className="font-mono">
                  {preview.serverOnly} server-only
                </Badge>
              ) : null}
              {preview.skippedLines > 0 ? (
                <Badge variant="solid" color="amber" size="compact" icon={AlertTriangle} className="font-mono">
                  {preview.skippedLines} skipped line{preview.skippedLines === 1 ? '' : 's'}
                </Badge>
              ) : null}
              <span className="font-mono text-muted-foreground">{preview.unchanged} unchanged</span>
            </div>

            <div className="max-h-72 divide-y divide-border/80 overflow-y-auto rounded-lg border border-border/80 font-mono text-caption">
              {preview.items.map((item) => {
                const selectable = item.kind !== 'unchanged' && item.kind !== 'server_only'
                const checked = selectedKeys.has(item.key)
                const effectiveSecret =
                  item.currentIsSecret || (secretOverrides[item.key] ?? item.incomingIsSecret)
                return (
                  <div
                    key={item.key}
                    className={`flex flex-col gap-2 px-3 py-2.5 sm:flex-row sm:items-center sm:gap-2.5 sm:py-2 ${selectable ? '' : 'opacity-60'}`}
                  >
                    <div className="flex min-w-0 items-center gap-2.5 sm:shrink-0">
                      <Checkbox
                        disabled={!selectable}
                        checked={checked}
                        aria-label={`Select ${item.key}`}
                        onCheckedChange={(v) => {
                          const next = new Set(selectedKeys)
                          if (v) next.add(item.key)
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
                        className="w-20 shrink-0 justify-center"
                      >
                        {item.kind === 'secret_overwrite'
                          ? 'Secret'
                          : item.kind === 'server_only'
                            ? 'Remote'
                            : item.kind.charAt(0).toUpperCase() + item.kind.slice(1)}
                      </Badge>
                      <span className="min-w-0 flex-1 truncate font-medium text-foreground sm:w-36 sm:flex-none" title={item.key}>
                        {item.key}
                      </span>
                    </div>
                    <div className="flex min-w-0 flex-1 items-center justify-between gap-2 pl-6 sm:pl-0">
                      <span className="min-w-0 flex-1 truncate text-muted-foreground">
                        {item.kind === 'changed' && item.currentValue !== null && item.currentValue !== undefined ? (
                          <>
                            <span className="text-fail line-through">{item.currentValue}</span>
                            <span className="mx-1.5">→</span>
                          </>
                        ) : null}
                        <span>
                          {item.kind === 'server_only'
                            ? item.incomingPreview
                            : effectiveSecret
                              ? maskEnvPreview(item.incomingValue)
                              : item.incomingValue}
                        </span>
                      </span>
                      {selectable && !item.currentIsSecret ? (
                        <Button
                          type="button"
                          variant={effectiveSecret ? 'secondary' : 'ghost'}
                          size="xs"
                          className="shrink-0"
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
                      ) : null}
                    </div>
                  </div>
                )
              })}
            </div>
          </div>
        )}

        <DialogFooter>
          {preview ? (
            <>
              <Button type="button" variant="outline" onClick={() => setPreview(null)}>
                Back
              </Button>
              <Button
                type="button"
                loading={bulkSave.isPending}
                disabled={selectedKeys.size === 0 || bulkSave.isPending}
                onClick={handleApply}
              >
                Apply {selectedKeys.size} change{selectedKeys.size === 1 ? '' : 's'}
              </Button>
            </>
          ) : (
            <>
              <Button type="button" variant="outline" onClick={onClose}>
                Cancel
              </Button>
              <Button
                type="button"
                disabled={!rawText.trim()}
                onClick={() => buildPreview(rawText)}
              >
                Preview diff
              </Button>
            </>
          )}
        </DialogFooter>
      </DialogContent>
    </Dialog>
  )
}

function DeleteVariableDialog({
  appId,
  variable,
  onClose,
  onDeleted,
}: {
  appId: string
  variable: EnvVar | null
  onClose: () => void
  onDeleted: (key: string) => void
}) {
  const queryClient = useQueryClient()
  const remove = useMutation({
    mutationFn: (key: string) =>
      unwrap(api.DELETE('/api/v1/apps/{id}/env/{key}', { params: { path: { id: appId, key } } })),
    meta: { success: 'Variable deleted' },
    onSuccess: async (_data, key) => {
      onDeleted(key)
      onClose()
      await queryClient.invalidateQueries({ queryKey: ['apps', appId] })
    },
  })

  return (
    <AlertDialog open={variable !== null} onOpenChange={(open) => (open ? undefined : onClose())}>
      <AlertDialogContent>
        <AlertDialogHeader>
          <AlertDialogTitle>Delete {variable?.key}?</AlertDialogTitle>
          <AlertDialogDescription>
            Removed on the next deploy. The stored value cannot be recovered.
          </AlertDialogDescription>
        </AlertDialogHeader>
        <AlertDialogFooter>
          <AlertDialogCancel>Keep variable</AlertDialogCancel>
          <AlertDialogAction
            variant="destructive"
            disabled={remove.isPending}
            onClick={() => variable && remove.mutate(variable.key)}
          >
            Delete variable
          </AlertDialogAction>
        </AlertDialogFooter>
      </AlertDialogContent>
    </AlertDialog>
  )
}
