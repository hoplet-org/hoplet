import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import { createFileRoute } from '@tanstack/react-router'
import { KeyRound, Plus, Trash2 } from 'lucide-react'
import { useState, type FormEvent } from 'react'
import { api, unwrap, type Schemas } from '@/api/client'
import { meQuery, tokensQuery } from '@/api/queries'
import { Page, Panel } from '@rig/ui/app/page'
import { EmptyState, ErrorState } from '@/components/app/state'
import { Badge } from '@rig/ui/badge'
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
import { InputCopy } from '@rig/ui/input-copy'
import { Select, SelectContent, SelectItem, SelectTrigger } from '@rig/ui/select'
import { Table, TableBody, TableCell, TableHead, TableHeader, TableRow } from '@rig/ui/table'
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
import { isTokenExpired } from '@/lib/account-helpers'
import { timeAgo } from '@/lib/format'
import { hasRole, ROLES } from '@/lib/nav'

type Role = Schemas['Role']
type Token = Schemas['ApiToken']

const EXPIRY = [
  { value: '30', label: '30 days' },
  { value: '90', label: '90 days' },
  { value: '365', label: '1 year' },
  { value: 'never', label: 'No expiry' },
]

export const Route = createFileRoute('/_app/settings/tokens')({
  staticData: { crumb: 'Access tokens' },
  loader: ({ context }) => void context.queryClient.prefetchQuery(tokensQuery),
  component: TokensPage,
})

function TokensPage() {
  const tokens = useQuery(tokensQuery)
  const [creating, setCreating] = useState(false)
  const [created, setCreated] = useState<Schemas['CreatedApiToken'] | null>(null)
  const [revoking, setRevoking] = useState<Token | null>(null)

  const newButton = (
    <Button onClick={() => setCreating(true)}>
      <Plus data-icon="inline-start" />
      New token
    </Button>
  )

  return (
    <Page
      title="Access tokens"
      actions={tokens.data?.length ? newButton : undefined}
    >
      {tokens.isPending ? (
        <Panel>
          <div className="space-y-2">
            {Array.from({ length: 3 }, (_, i) => (
              <Skeleton key={i} className="h-9" />
            ))}
          </div>
        </Panel>
      ) : tokens.isError ? (
        <ErrorState error={tokens.error} onRetry={() => void tokens.refetch()} />
      ) : tokens.data.length === 0 ? (
        <EmptyState icon={KeyRound} title="No access tokens" action={newButton}>
          Create a token to authenticate the Rig CLI or an MCP client.
        </EmptyState>
      ) : (
        <Panel flush>
          {/* Narrow viewport: keep status, prefix, role, and expiry legible without horizontal overflow */}
          <ul className="divide-y divide-border/80 sm:hidden">
            {tokens.data.map((t) => {
              const expired = isTokenExpired(t.expires_at)
              const revokeLabel = `Revoke token ${t.name} (${t.prefix}…)`
              return (
                <li key={t.id} className="px-4 py-3">
                  <div className="flex items-start justify-between gap-2">
                    <div className="min-w-0 flex-1 space-y-1">
                      <div className="flex flex-wrap items-center gap-2">
                        <span className="truncate font-medium text-foreground">{t.name}</span>
                        {expired ? (
                          <Badge variant="solid" color="amber" size="compact">
                            Expired
                          </Badge>
                        ) : (
                          <Badge variant="solid" color="emerald" size="compact">
                            Active
                          </Badge>
                        )}
                      </div>
                      <div className="flex flex-wrap items-center gap-x-2 gap-y-1 text-[12px] text-muted-foreground tabular-nums">
                        <code className="font-mono text-[12px] text-muted-foreground">{t.prefix}…</code>
                        <span>·</span>
                        <span className="capitalize">{t.role}</span>
                      </div>
                    </div>
                    <Button
                      variant="ghost"
                      size="icon-sm"
                      aria-label={revokeLabel}
                      onClick={() => setRevoking(t)}
                    >
                      <Trash2 />
                    </Button>
                  </div>
                  <div className="mt-1.5 flex flex-wrap items-center gap-x-3 gap-y-0.5 text-[12px] text-muted-foreground tabular-nums">
                    <span>Last used: {t.last_used_at ? timeAgo(t.last_used_at) : 'Never'}</span>
                    <span>
                      {expired
                        ? `Expired ${t.expires_at ? timeAgo(t.expires_at) : ''}`.trim()
                        : t.expires_at
                          ? `Expires ${timeAgo(t.expires_at)}`
                          : 'No expiry'}
                    </span>
                  </div>
                </li>
              )
            })}
          </ul>

          {/* Wide viewport: table layout */}
          <div className="hidden sm:block">
            <Table>
              <TableHeader>
                <TableRow>
                  <TableHead className="pl-4">Name</TableHead>
                  <TableHead>Token</TableHead>
                  <TableHead>Role</TableHead>
                  <TableHead className="hidden sm:table-cell">Last used</TableHead>
                  <TableHead className="hidden md:table-cell">Expires</TableHead>
                  <TableHead className="w-10 pr-4" />
                </TableRow>
              </TableHeader>
              <TableBody>
                {tokens.data.map((t, index) => {
                  const expired = isTokenExpired(t.expires_at)
                  const revokeLabel = `Revoke token ${t.name} (${t.prefix}…)`
                  return (
                    <TableRow key={t.id} index={index}>
                      <TableCell className="max-w-56 pl-4">
                        <div className="flex min-w-0 items-center gap-2">
                          <span className="truncate font-medium text-foreground">{t.name}</span>
                          {expired ? (
                            <Badge variant="solid" color="amber" size="compact" className="shrink-0">
                              Expired
                            </Badge>
                          ) : null}
                        </div>
                      </TableCell>
                      <TableCell>
                        <code className="text-[12.5px] text-muted-foreground">{t.prefix}…</code>
                      </TableCell>
                      <TableCell>
                        <Badge variant="solid" color="gray" size="compact" className="capitalize">
                          {t.role}
                        </Badge>
                      </TableCell>
                      <TableCell className="hidden text-muted-foreground tabular-nums sm:table-cell">
                        {t.last_used_at ? timeAgo(t.last_used_at) : 'Never'}
                      </TableCell>
                      <TableCell className="hidden text-muted-foreground tabular-nums md:table-cell">
                        {t.expires_at ? timeAgo(t.expires_at) : 'Never'}
                      </TableCell>
                      <TableCell className="pr-4 text-right">
                        <Button variant="ghost" size="icon-sm" aria-label={revokeLabel} onClick={() => setRevoking(t)}>
                          <Trash2 />
                        </Button>
                      </TableCell>
                    </TableRow>
                  )
                })}
              </TableBody>
            </Table>
          </div>
        </Panel>
      )}

      <CreateTokenDialog open={creating} onOpenChange={setCreating} onCreated={setCreated} />
      <SecretDialog created={created} onClose={() => setCreated(null)} />
      <RevokeDialog token={revoking} onClose={() => setRevoking(null)} />
    </Page>
  )
}

function CreateTokenDialog({
  open,
  onOpenChange,
  onCreated,
}: {
  open: boolean
  onOpenChange: (open: boolean) => void
  onCreated: (t: Schemas['CreatedApiToken']) => void
}) {
  const queryClient = useQueryClient()
  const me = useQuery(meQuery).data
  const allowed = ROLES.filter((r) => me && hasRole(me.role, r.value))
  const [role, setRole] = useState<Role>('developer')
  const [expiry, setExpiry] = useState('90')
  const effectiveRole = allowed.some((r) => r.value === role) ? role : (allowed.at(-1)?.value ?? 'viewer')

  const create = useMutation({
    mutationFn: (body: Schemas['CreateApiTokenRequest']) => unwrap(api.POST('/api/v1/tokens', { body })),
    onSuccess: async (result) => {
      onOpenChange(false)
      onCreated(result)
      await queryClient.invalidateQueries({ queryKey: tokensQuery.queryKey })
    },
  })

  function submit(e: FormEvent<HTMLFormElement>) {
    e.preventDefault()
    const name = String(new FormData(e.currentTarget).get('name') ?? '')
    create.mutate({ name, role: effectiveRole, expires_in_days: expiry === 'never' ? null : Number(expiry) })
  }

  return (
    <Dialog open={open} onOpenChange={onOpenChange}>
      <DialogContent size="sm">
        <form onSubmit={submit} className="contents">
          <DialogHeader>
            <DialogTitle>New access token</DialogTitle>
            <DialogDescription>The secret is displayed once right after creation.</DialogDescription>
          </DialogHeader>
          <FieldGroup>
            <Field>
              <FieldLabel htmlFor="token-name">Name</FieldLabel>
              <Input id="token-name" name="name" required maxLength={60} placeholder="Laptop CLI" autoFocus autoComplete="off" />
            </Field>
            <div className="grid gap-4 sm:grid-cols-2">
              <Field>
                <FieldLabel htmlFor="token-role">Role</FieldLabel>
                <Select value={effectiveRole} onValueChange={(v) => setRole(v as Role)}>
                  <SelectTrigger id="token-role" className="w-full" />
                  <SelectContent>
                    {allowed.map((r, i) => (
                      <SelectItem key={r.value} index={i} value={r.value}>
                        {r.label}
                      </SelectItem>
                    ))}
                  </SelectContent>
                </Select>
              </Field>
              <Field>
                <FieldLabel htmlFor="token-expiry">Expires after</FieldLabel>
                <Select value={expiry} onValueChange={(v) => setExpiry(v)}>
                  <SelectTrigger id="token-expiry" className="w-full" />
                  <SelectContent>
                    {EXPIRY.map((x, i) => (
                      <SelectItem key={x.value} index={i} value={x.value}>
                        {x.label}
                      </SelectItem>
                    ))}
                  </SelectContent>
                </Select>
              </Field>
            </div>
            <FieldDescription>{ROLES.find((r) => r.value === effectiveRole)?.hint}.</FieldDescription>
          </FieldGroup>
          <DialogFooter>
            <Button type="button" variant="outline" onClick={() => onOpenChange(false)}>
              Cancel
            </Button>
            <Button type="submit" disabled={create.isPending}>
              {create.isPending ? <Spinner data-icon="inline-start" /> : null}
              Create token
            </Button>
          </DialogFooter>
        </form>
      </DialogContent>
    </Dialog>
  )
}

function SecretDialog({ created, onClose }: { created: Schemas['CreatedApiToken'] | null; onClose: () => void }) {
  const secret = created?.secret ?? ''
  const cliCmd = `rig login ${window.location.origin}`
  const envCmd = `export RIG_URL=${window.location.origin} RIG_TOKEN=${secret || '<token>'}`
  return (
    <Dialog open={created !== null} onOpenChange={(open) => (open ? undefined : onClose())}>
      <DialogContent size="lg">
        <DialogHeader>
          <DialogTitle>Copy your token now</DialogTitle>
          <DialogDescription>
            Shown once for “{created?.token.name}”. Rig stores only its hash.
          </DialogDescription>
        </DialogHeader>
        <div className="min-w-0 space-y-4">
          <InputCopy label="Token secret" value={secret} variant="button" />
          <InputCopy label="CLI sign-in (prompts without echoing secret)" value={cliCmd} variant="button" />
          <InputCopy label="Environment variables (CI / scripts)" value={envCmd} variant="button" />
          <p className="text-[12px] text-muted-foreground">
            Avoid passing <code className="font-mono">--token</code> on the command line so the secret stays out of shell history.
          </p>
        </div>
        <DialogFooter>
          <Button onClick={onClose}>I have copied it</Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  )
}

function RevokeDialog({ token, onClose }: { token: Token | null; onClose: () => void }) {
  const queryClient = useQueryClient()
  const revoke = useMutation({
    mutationFn: (id: string) => unwrap(api.DELETE('/api/v1/tokens/{id}', { params: { path: { id } } })),
    meta: { success: 'Token revoked' },
    onSuccess: async () => {
      onClose()
      await queryClient.invalidateQueries({ queryKey: tokensQuery.queryKey })
    },
  })

  return (
    <AlertDialog open={token !== null} onOpenChange={(open) => (open ? undefined : onClose())}>
      <AlertDialogContent>
        <AlertDialogHeader>
          <AlertDialogTitle>Revoke “{token?.name}”?</AlertDialogTitle>
          <AlertDialogDescription>
            Anything using this token stops authenticating immediately. This cannot be undone.
          </AlertDialogDescription>
        </AlertDialogHeader>
        <AlertDialogFooter>
          <AlertDialogCancel>Keep token</AlertDialogCancel>
          <AlertDialogAction
            variant="destructive"
            disabled={revoke.isPending}
            onClick={() => token && revoke.mutate(token.id)}
          >
            Revoke token
          </AlertDialogAction>
        </AlertDialogFooter>
      </AlertDialogContent>
    </AlertDialog>
  )
}
