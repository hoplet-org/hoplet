import { CloudUpload, Download, Pencil, RefreshCw, Trash2, Unplug } from 'lucide-react'
import { useCallback, useEffect, useRef, useState, type FormEvent, type ReactNode } from 'react'
import { Banner, BannerDescription, BannerTitle } from '../components/banner'
import { Button } from '../components/button'
import { ConfirmDialog } from '../components/confirm-dialog'
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from '../components/dialog'
import { Field, FieldDescription, FieldGroup, FieldLabel } from '../components/field'
import { Input } from '../components/input'
import { KeyReveal } from '../components/key-reveal'
import { PasswordInput } from '../components/password-input'
import { Select, SelectContent, SelectItem, SelectTrigger } from '../components/select'
import { toast } from '../components/toast'
import { Tooltip } from '../components/tooltip'
import { Panel } from './page'
import { EmptyState, Status } from './state'

export interface BackupStorageInfo {
  endpoint: string
  region: string
  bucket: string
  prefix: string
  access_key_hint: string
  can_delete: boolean
  stored: number
  pending: number
  failed: number
  last_error?: string | null
  failing_since?: string | null
  next_attempt_at?: string | null
  last_ok_at?: string | null
}

export interface OffsiteCopyInfo {
  key: string
  backup_id: string
  project: string
  database: string
  engine: string
  size_bytes: number
  created_at: string
  known: boolean
}

export interface ConnectStorageInput {
  endpoint: string
  bucket: string
  region: string | null
  prefix: string | null
  access_key_id: string
  secret_access_key: string
  recovery_key: string | null
}

export interface ImportTarget {
  id: string
  name: string
  project_name: string
  engine: string
  status: string
}

/** What the screen needs from the app around it. Every call rejects with a readable error. */
export interface BackupStorageActions {
  connect: (input: ConnectStorageInput) => Promise<{ recovery_key: string; recovery_key_is_new: boolean }>
  check: () => Promise<{ ok: boolean; error?: string | null }>
  revealKey: () => Promise<string>
  disconnect: () => Promise<unknown>
  listCopies: () => Promise<OffsiteCopyInfo[]>
  deleteCopy: (key: string) => Promise<unknown>
  importCopy: (databaseId: string, key: string) => Promise<unknown>
}

const PAGE = 25

export function offsiteLabel(status: string): string {
  switch (status) {
    case 'stored':
      return 'Off-site'
    case 'uploading':
      return 'Copying off-site'
    case 'failed':
      return 'Not copied off-site'
    default:
      return 'Waiting to copy off-site'
  }
}

function sentence(s: string): string {
  return s.charAt(0).toUpperCase() + s.slice(1)
}

function message(e: unknown): string {
  return e instanceof Error ? e.message : String(e)
}

/** Settings for the bucket backups are copied to, shared by the dashboard and Hoplet Desktop. */
export function BackupStorageSettings({
  storage,
  databases,
  actions,
  onChanged,
  timeAgo,
  formatBytes,
}: {
  /** `null` when nothing is connected. */
  storage: BackupStorageInfo | null
  databases: ImportTarget[]
  actions: BackupStorageActions
  /** Refetch the status. */
  onChanged: () => void
  timeAgo: (iso: string) => string
  formatBytes: (n: number) => string
}) {
  const [connecting, setConnecting] = useState(false)
  const [newKey, setNewKey] = useState<string | null>(null)
  const [disconnecting, setDisconnecting] = useState(false)
  const [checking, setChecking] = useState(false)

  async function check() {
    setChecking(true)
    try {
      const result = await actions.check()
      if (result.ok) toast.success('Storage works')
      else toast.error('Storage check failed', { description: result.error ? sentence(result.error) : undefined })
    } catch (e) {
      toast.error('Storage check failed', { description: message(e) })
    } finally {
      setChecking(false)
      onChanged()
    }
  }

  return (
    <>
      {storage === null ? (
        <EmptyState
          icon={CloudUpload}
          title="Backups only exist on this server"
          bordered
          action={<Button onClick={() => setConnecting(true)}>Connect a bucket</Button>}
        >
          Connect S3-compatible storage to keep an encrypted copy of every database backup somewhere else.
        </EmptyState>
      ) : (
        <>
          {storage.last_error ? (
            <Banner role="alert" status="error" contrast="high" size="compact">
              <BannerTitle>Backups are not being copied off-site</BannerTitle>
              <BannerDescription>
                {sentence(storage.last_error)}. Failing since {storage.failing_since ? timeAgo(storage.failing_since) : 'just now'}.
                New backups are still kept on this server.
              </BannerDescription>
            </Banner>
          ) : null}
          <Panel
            flush
            title={
              <>
                <span className="truncate">{storage.bucket}</span>
                <Status tone={storage.last_error ? 'fail' : storage.pending ? 'busy' : 'ok'} size="compact">
                  {storage.last_error ? 'Failing' : storage.pending ? 'Copying' : 'Up to date'}
                </Status>
              </>
            }
            actions={
              <>
                <Button leadingIcon={RefreshCw} variant="ghost" size="sm" loading={checking} disabled={checking} onClick={() => void check()}>
                  Check now
                </Button>
                <Button leadingIcon={Pencil} variant="tertiary" size="sm" onClick={() => setConnecting(true)}>
                  Change
                </Button>
              </>
            }
          >
            <dl className="divide-y divide-border/80">
              <Row label="Copies">
                <span className="tabular-nums">
                  {storage.stored} stored
                  {storage.pending ? ` · ${storage.pending} waiting` : ''}
                  {storage.failed ? ` · ${storage.failed} not copied` : ''}
                </span>
              </Row>
              <Row label="Endpoint">
                <span className="block truncate font-mono text-caption" title={storage.endpoint}>
                  {storage.endpoint}
                </span>
              </Row>
              {storage.prefix ? (
                <Row label="Folder">
                  <span className="block truncate font-mono text-caption">{storage.prefix}</span>
                </Row>
              ) : null}
              <Row label="Region">{storage.region}</Row>
              <Row label="Access key">
                <span className="font-mono text-caption">…{storage.access_key_hint}</span>
              </Row>
              {storage.last_ok_at ? <Row label="Last reached">{timeAgo(storage.last_ok_at)}</Row> : null}
              {!storage.can_delete ? (
                <Row label="Deletes">Refused by the bucket. Expire old copies with a lifecycle rule.</Row>
              ) : null}
              <Row label="Recovery key" note="Needed to read the copies if this server is lost">
                <KeyReveal aria-label="Recovery key" onReveal={actions.revealKey} copyValue={actions.revealKey} />
              </Row>
            </dl>
          </Panel>
          <OrphanCopies
            key={`${storage.endpoint}/${storage.bucket}/${storage.prefix}`}
            databases={databases}
            actions={actions}
            timeAgo={timeAgo}
            formatBytes={formatBytes}
          />
          <Panel title="Disconnect" tone="danger">
            <div className="flex flex-wrap items-center justify-between gap-3">
              <p className="min-w-0 text-body text-muted-foreground">
                New backups will only exist on this server. Copies stay in the bucket.
              </p>
              <Button leadingIcon={Unplug} variant="tertiary" size="sm" onClick={() => setDisconnecting(true)}>
                  Disconnect
              </Button>
            </div>
          </Panel>
        </>
      )}

      {connecting ? (
        <ConnectDialog
          storage={storage}
          onClose={() => setConnecting(false)}
          onConnect={async (input) => {
            const result = await actions.connect(input)
            setConnecting(false)
            if (result.recovery_key_is_new) setNewKey(result.recovery_key)
            else toast.success('Backup storage connected')
            onChanged()
          }}
        />
      ) : null}
      <NewKeyDialog value={newKey} onDone={() => setNewKey(null)} />
      <ConfirmDialog
        open={disconnecting}
        onOpenChange={setDisconnecting}
        title="Disconnect backup storage?"
        description="Save the recovery key first. Without it the copies in the bucket cannot be read."
        target={storage?.bucket}
        confirmLabel="Disconnect"
        onConfirm={async () => {
          await actions.disconnect()
          onChanged()
        }}
      />
    </>
  )
}

function Row({ label, note, children }: { label: string; note?: string; children: ReactNode }) {
  return (
    <div className="flex flex-wrap items-center justify-between gap-x-6 gap-y-1 px-4 py-2.5">
      <dt className="shrink-0 text-body text-muted-foreground">
        {label}
        {note ? <span className="block text-caption">{note}</span> : null}
      </dt>
      <dd className="min-w-0 max-w-full text-body text-foreground">{children}</dd>
    </div>
  )
}

function ConnectDialog({
  storage,
  onConnect,
  onClose,
}: {
  storage: BackupStorageInfo | null
  onConnect: (input: ConnectStorageInput) => Promise<void>
  onClose: () => void
}) {
  const [pending, setPending] = useState(false)
  const [error, setError] = useState<string | null>(null)

  async function submit(e: FormEvent<HTMLFormElement>) {
    e.preventDefault()
    const form = new FormData(e.currentTarget)
    const text = (name: string) => String(form.get(name) ?? '').trim()
    // The region filled in belongs to the old endpoint. Let the server work out the new one.
    const staleRegion = text('region') === storage?.region && text('endpoint') !== storage.endpoint
    setPending(true)
    setError(null)
    try {
      await onConnect({
        endpoint: text('endpoint'),
        bucket: text('bucket'),
        region: staleRegion ? null : text('region') || null,
        prefix: text('prefix') || null,
        access_key_id: text('access_key_id'),
        secret_access_key: text('secret_access_key'),
        recovery_key: text('recovery_key') || null,
      })
    } catch (err) {
      setError(message(err))
      setPending(false)
    }
  }

  return (
    <Dialog open onOpenChange={(open) => (open || pending ? undefined : onClose())}>
      <DialogContent size="lg">
        <form onSubmit={(e) => void submit(e)} className="contents">
          <DialogHeader>
            <DialogTitle>{storage ? 'Change backup storage' : 'Connect backup storage'}</DialogTitle>
            <DialogDescription>
              {storage
                ? 'A different bucket or folder gets a fresh copy of every backup on this server.'
                : 'Works with AWS S3, Cloudflare R2, Backblaze B2, MinIO and other S3-compatible storage.'}
            </DialogDescription>
          </DialogHeader>
          <FieldGroup>
            <Field>
              <FieldLabel htmlFor="storage-endpoint">Endpoint</FieldLabel>
              <Input
                id="storage-endpoint"
                name="endpoint"
                required
                autoFocus
                autoComplete="off"
                spellCheck={false}
                defaultValue={storage?.endpoint}
                placeholder="https://s3.eu-west-1.amazonaws.com"
              />
            </Field>
            <div className="grid gap-4 sm:grid-cols-2">
              <Field>
                <FieldLabel htmlFor="storage-bucket">Bucket</FieldLabel>
                <Input
                  id="storage-bucket"
                  name="bucket"
                  required
                  autoComplete="off"
                  spellCheck={false}
                  defaultValue={storage?.bucket}
                />
              </Field>
              <Field>
                <FieldLabel htmlFor="storage-prefix">Folder (optional)</FieldLabel>
                <Input
                  id="storage-prefix"
                  name="prefix"
                  autoComplete="off"
                  spellCheck={false}
                  defaultValue={storage?.prefix.replace(/\/$/, '')}
                />
              </Field>
              <Field>
                <FieldLabel htmlFor="storage-key-id">Access key ID</FieldLabel>
                <Input id="storage-key-id" name="access_key_id" required autoComplete="off" spellCheck={false} />
              </Field>
              <Field>
                <FieldLabel htmlFor="storage-secret">Secret access key</FieldLabel>
                <PasswordInput id="storage-secret" name="secret_access_key" required autoComplete="off" />
              </Field>
              <Field>
                <FieldLabel htmlFor="storage-region">Region (optional)</FieldLabel>
                <Input
                  id="storage-region"
                  name="region"
                  autoComplete="off"
                  spellCheck={false}
                  defaultValue={storage?.region}
                  placeholder="From the endpoint"
                />
              </Field>
              <Field>
                <FieldLabel htmlFor="storage-recovery">Recovery key (optional)</FieldLabel>
                <PasswordInput id="storage-recovery" name="recovery_key" autoComplete="off" />
              </Field>
            </div>
            <FieldDescription>
              Enter a recovery key only if the bucket already holds Hoplet backups from another server.
            </FieldDescription>
            {error ? (
              <p role="alert" className="text-body break-words text-fail-text">
                {error}
              </p>
            ) : null}
          </FieldGroup>
          <DialogFooter>
            <Button type="button" variant="tertiary" disabled={pending} onClick={onClose}>
              Cancel
            </Button>
            <Button type="submit" loading={pending} disabled={pending}>
              {pending ? 'Checking access' : storage ? 'Save' : 'Connect'}
            </Button>
          </DialogFooter>
        </form>
      </DialogContent>
    </Dialog>
  )
}

function NewKeyDialog({ value, onDone }: { value: string | null; onDone: () => void }) {
  // Keep showing the key while the dialog closes.
  const [shown, setShown] = useState(value)
  if (value && value !== shown) setShown(value)
  return (
    <Dialog open={value !== null} dismissible={false}>
      <DialogContent size="lg" showCloseButton={false}>
        <DialogHeader>
          <DialogTitle>Save your recovery key</DialogTitle>
          <DialogDescription>
            If this server is lost, this key is the only way to read the copies. Keep it in a password manager, not on
            this server.
          </DialogDescription>
        </DialogHeader>
        <KeyReveal key={shown} label="Recovery key" value={shown ?? ''} defaultRevealed wrap />
        <DialogFooter>
          <Button type="button" onClick={onDone}>
            I saved it
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  )
}

/** Copies this server no longer lists: deleted databases, and other servers. */
function OrphanCopies({
  databases,
  actions,
  timeAgo,
  formatBytes,
}: {
  databases: ImportTarget[]
  actions: BackupStorageActions
  timeAgo: (iso: string) => string
  formatBytes: (n: number) => string
}) {
  const [copies, setCopies] = useState<OffsiteCopyInfo[] | null>(null)
  const [error, setError] = useState<string | null>(null)
  const [limit, setLimit] = useState(PAGE)
  const [importing, setImporting] = useState<OffsiteCopyInfo | null>(null)
  const [deleting, setDeleting] = useState<OffsiteCopyInfo | null>(null)
  const latest = useRef(actions)
  const request = useRef(0)
  useEffect(() => {
    latest.current = actions
  })

  const load = useCallback(async () => {
    const id = ++request.current
    setError(null)
    try {
      const all = await latest.current.listCopies()
      if (id === request.current) setCopies(all.filter((c) => !c.known))
    } catch (e) {
      if (id === request.current) setError(message(e))
    }
  }, [])
  useEffect(() => {
    void load()
    return () => {
      request.current++
    }
  }, [load])

  const shownDelete = useLast(deleting)
  if (!error && !copies?.length) return null

  return (
    <Panel title="Not on this server" flush>
      {error ? (
        <div className="flex flex-wrap items-center justify-between gap-3 px-4 py-3">
          <p role="alert" className="min-w-0 text-body break-words text-fail-text">
            {error}
          </p>
          <Button variant="tertiary" size="sm" onClick={() => void load()}>
            Retry
          </Button>
        </div>
      ) : (
        <ul className="divide-y divide-border/80">
          {copies?.slice(0, limit).map((c) => (
            <li key={c.key} className="flex items-center gap-3 px-4 py-2.5">
              <div className="min-w-0 flex-1">
                <p className="truncate text-body font-medium text-foreground">
                  {c.project}/{c.database}
                </p>
                <p className="text-caption text-muted-foreground tabular-nums">
                  {c.engine} · {formatBytes(c.size_bytes)} · {timeAgo(c.created_at)}
                </p>
              </div>
              <Button leadingIcon={Download} variant="tertiary" size="sm" onClick={() => setImporting(c)}>
                  Import
              </Button>
              <Tooltip content="Delete from bucket">
                <Button
                  variant="ghost"
                  size="icon-sm"
                  aria-label={`Delete the copy of ${c.project}/${c.database} from ${timeAgo(c.created_at)}`}
                  onClick={() => setDeleting(c)}
                >
                  <Trash2 />
                </Button>
              </Tooltip>
            </li>
          ))}
          {copies && copies.length > limit ? (
            <li className="px-4 py-2 text-center">
              <Button variant="ghost" size="sm" onClick={() => setLimit((n) => n + PAGE)}>
                Show more ({copies.length - limit})
              </Button>
            </li>
          ) : null}
        </ul>
      )}
      {importing ? (
        <ImportDialog
          copy={importing}
          databases={databases}
          timeAgo={timeAgo}
          onClose={() => setImporting(null)}
          onImport={async (target) => {
            await actions.importCopy(target.id, importing.key)
            toast.success(`Importing into ${target.name}`, {
              description: 'Restore it from the database’s backups when it is ready.',
            })
            setImporting(null)
            void load()
          }}
        />
      ) : null}
      <ConfirmDialog
        open={deleting !== null}
        onOpenChange={(open) => (open ? undefined : setDeleting(null))}
        title="Delete this copy?"
        description={
          shownDelete
            ? `The backup from ${timeAgo(shownDelete.created_at)} is permanently deleted from the bucket. No other copy exists on this server.`
            : ''
        }
        target={shownDelete ? `${shownDelete.project}/${shownDelete.database}` : undefined}
        confirmLabel="Delete copy"
        onConfirm={async () => {
          if (!deleting) return
          await actions.deleteCopy(deleting.key)
          void load()
        }}
      />
    </Panel>
  )
}

/** The last value that was set, so a closing dialog keeps its text. */
function useLast<T>(value: T | null): T | null {
  const [last, setLast] = useState(value)
  if (value && value !== last) setLast(value)
  return value ?? last
}

function ImportDialog({
  copy,
  databases,
  timeAgo,
  onImport,
  onClose,
}: {
  copy: OffsiteCopyInfo
  databases: ImportTarget[]
  timeAgo: (iso: string) => string
  onImport: (target: ImportTarget) => Promise<void>
  onClose: () => void
}) {
  const targets = databases.filter((d) => d.engine === copy.engine && d.status === 'running')
  const [chosen, setChosen] = useState(
    () => (targets.find((d) => d.name === copy.database) ?? (targets.length === 1 ? targets[0] : undefined))?.id ?? '',
  )
  const [pending, setPending] = useState(false)
  const [error, setError] = useState<string | null>(null)
  const target = targets.find((d) => d.id === chosen)

  async function submit(e: FormEvent) {
    e.preventDefault()
    if (!target) return
    setPending(true)
    setError(null)
    try {
      await onImport(target)
    } catch (err) {
      setError(message(err))
      setPending(false)
    }
  }

  return (
    <Dialog open onOpenChange={(open) => (open || pending ? undefined : onClose())}>
      <DialogContent size="lg">
        <form onSubmit={(e) => void submit(e)} className="contents">
          <DialogHeader>
            <DialogTitle>
              Import {copy.project}/{copy.database}
            </DialogTitle>
            <DialogDescription>
              {targets.length
                ? `Adds the backup from ${timeAgo(copy.created_at)} to a database. Its data does not change until you restore.`
                : `Create and start a ${copy.engine} database first, then import into it.`}
            </DialogDescription>
          </DialogHeader>
          {targets.length ? (
            <FieldGroup>
              <Field>
                <FieldLabel>Database</FieldLabel>
                <Select value={chosen} onValueChange={setChosen}>
                  <SelectTrigger aria-label="Database" placeholder="Choose a database" className="w-full" />
                  <SelectContent>
                    {targets.map((d, index) => (
                      <SelectItem key={d.id} index={index} value={d.id}>
                        {`${d.project_name}/${d.name}`}
                      </SelectItem>
                    ))}
                  </SelectContent>
                </Select>
              </Field>
              {error ? (
                <p role="alert" className="text-body break-words text-fail-text">
                  {error}
                </p>
              ) : null}
            </FieldGroup>
          ) : null}
          <DialogFooter>
            <Button type="button" variant="tertiary" disabled={pending} onClick={onClose}>
              {targets.length ? 'Cancel' : 'Close'}
            </Button>
            {targets.length ? (
              <Button type="submit" loading={pending} disabled={pending || !target}>
                Import
              </Button>
            ) : null}
          </DialogFooter>
        </form>
      </DialogContent>
    </Dialog>
  )
}
