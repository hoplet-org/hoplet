import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import { createFileRoute } from '@tanstack/react-router'
import { ChevronDown, ExternalLink, Globe, House, Lock, Network } from 'lucide-react'
import { useEffect, useState, type FormEvent } from 'react'

import { api, unwrap, type Schemas } from '@/api/client'
import { meQuery, networkQuery } from '@/api/queries'
import { CommandPill } from '@/components/app/command-pill'
import { CopyButton } from '@/components/app/copy-button'
import { Page, Panel } from '@hoplet/ui/app/page'
import { ErrorState } from '@/components/app/state'
import { Badge } from '@hoplet/ui/badge'
import { ConfirmDialog } from '@hoplet/ui/confirm-dialog'
import { Field, FieldDescription, FieldError, FieldGroup, FieldLabel } from '@hoplet/ui/field'
import { Input } from '@hoplet/ui/input'
import { Select, SelectContent, SelectItem, SelectTrigger } from '@hoplet/ui/select'
import { Button } from '@/components/ui/button'
import { Skeleton } from '@/components/ui/skeleton'
import { Spinner } from '@/components/ui/spinner'
import { hasRole } from '@/lib/nav'
import { cn } from '@hoplet/ui/lib/utils'

type Access = Schemas['Access']
type TlsMode = Schemas['TlsMode']
type DashboardDomain = Schemas['DashboardDomain']

const RECOVERY_ACCESS_CMD = 'sudo -u hoplet hoplet-server --data-dir /var/lib/hoplet dashboard-access public'
const RECOVERY_DOMAIN_CMD = 'sudo -u hoplet hoplet-server --data-dir /var/lib/hoplet dashboard-domain --clear'

const TLS_ITEMS: { value: TlsMode; label: string }[] = [
  { value: 'auto', label: "Automatic (Let's Encrypt)" },
  { value: 'internal', label: 'Private CA' },
  { value: 'tailscale', label: 'Tailscale' },
  { value: 'off', label: 'Off (plain HTTP)' },
]

const MODES: { value: Access; title: string; hint: string; icon: typeof Globe }[] = [
  { value: 'public', title: 'Anywhere', hint: 'Any network that can reach this server.', icon: Globe },
  { value: 'lan', title: 'Local network', hint: 'Private LAN ranges (192.168.x.x, 10.x.x.x).', icon: House },
  { value: 'tailscale', title: 'Tailnet', hint: 'Devices authenticated on your Tailscale network.', icon: Network },
  { value: 'local', title: 'Local only', hint: 'Loopback 127.0.0.1 / ::1 only; Caddy drops the dashboard route.', icon: Lock },
]

/** Docker / container bridge subnets (172.16.0.0/12) often crowd the LAN list. */
function isContainerBridge(ip: string): boolean {
  const m = /^172\.(\d+)\./.exec(ip)
  if (!m) return false
  const second = Number(m[1])
  return second >= 16 && second <= 31
}

function isIpLiteral(value: string): boolean {
  const s = value.trim().replace(/^\[|\]$/g, '')
  if (!s) return false
  if (/^\d{1,3}(\.\d{1,3}){3}$/.test(s)) {
    return s.split('.').every((part) => Number(part) <= 255)
  }
  return s.includes(':')
}

export const Route = createFileRoute('/_app/settings/network')({
  staticData: { crumb: 'Network' },
  loader: ({ context }) => void context.queryClient.prefetchQuery(networkQuery),
  component: NetworkPage,
})

function NetworkPage() {
  const network = useQuery(networkQuery)
  const { data: me } = useQuery(meQuery)
  const [showBridges, setShowBridges] = useState(false)

  const lan = network.data?.lan_addresses ?? []
  const primaryLan = lan.filter((ip) => !isContainerBridge(ip))
  const bridgeLan = lan.filter((ip) => isContainerBridge(ip))
  const visibleLan = primaryLan.length > 0 ? (showBridges ? lan : primaryLan) : lan

  return (
    <Page title="Network" className="max-w-3xl">
      {network.isPending ? (
        <Panel>
          <div className="space-y-2">
            <Skeleton className="h-8" />
            <Skeleton className="h-8" />
          </div>
        </Panel>
      ) : network.isError ? (
        <ErrorState error={network.error} onRetry={() => void network.refetch()} />
      ) : (
        <>
          <Panel title="Addresses">
            <dl className="grid gap-x-6 gap-y-3 text-body sm:grid-cols-[11rem_1fr]">
              <dt className="pt-1 text-muted-foreground">Public IP</dt>
              <dd className="flex flex-wrap items-center gap-1.5">
                {network.data.public_ip ? (
                  <Address value={network.data.public_ip} />
                ) : (
                  <span className="pt-1 text-muted-foreground">Not detected</span>
                )}
              </dd>
              <dt className="pt-1 text-muted-foreground">Local network</dt>
              <dd className="flex flex-wrap items-center gap-1.5">
                {visibleLan.length ? (
                  visibleLan.map((ip) => <Address key={ip} value={ip} />)
                ) : (
                  <span className="pt-1 text-muted-foreground">None found</span>
                )}
                {primaryLan.length > 0 && bridgeLan.length > 0 ? (
                  <button
                    type="button"
                    onClick={() => setShowBridges((v) => !v)}
                    className="inline-flex items-center gap-1 rounded-md px-2 py-1 text-caption text-muted-foreground transition-colors hover:bg-hover hover:text-foreground focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring"
                  >
                    {showBridges ? 'Hide bridges' : `+${bridgeLan.length} bridge`}
                    <ChevronDown className={cn('size-3 transition-transform', showBridges && 'rotate-180')} />
                  </button>
                ) : null}
              </dd>
              <dt className="pt-1 text-muted-foreground">Tailscale</dt>
              <dd className="flex flex-wrap gap-1.5">
                {network.data.tailscale ? (
                  <>
                    {network.data.tailscale.dns_name ? <Address value={network.data.tailscale.dns_name} /> : null}
                    {network.data.tailscale.addresses.map((ip) => (
                      <Address key={ip} value={ip} />
                    ))}
                  </>
                ) : (
                  <span className="pt-1 text-muted-foreground">Not running on this machine</span>
                )}
              </dd>
              <dt className="text-muted-foreground">You are connecting from</dt>
              <dd className="font-mono text-caption text-foreground tabular-nums">{network.data.your_address ?? 'unknown'}</dd>
            </dl>
          </Panel>
          <DashboardDomainPanel
            current={network.data.dashboard_domain ?? null}
            hasTailscale={network.data.tailscale !== null && network.data.tailscale !== undefined}
            canEdit={me ? hasRole(me.role, 'owner') : false}
          />
          <DashboardAccessPanel
            current={network.data.dashboard_access}
            hasTailscale={network.data.tailscale !== null && network.data.tailscale !== undefined}
            canEdit={me ? hasRole(me.role, 'owner') : false}
          />
        </>
      )}
    </Page>
  )
}

function Address({ value }: { value: string }) {
  return (
    <span className="inline-flex max-w-full items-center gap-0.5 rounded-md border border-border/80 bg-surface/60 py-0.5 pr-0.5 pl-2 font-mono text-caption text-foreground tabular-nums">
      <span className="min-w-0 select-text truncate">{value}</span>
      <span className="shrink-0">
        <CopyButton value={value} label={`Copy ${value}`} />
      </span>
    </span>
  )
}

function DashboardAccessPanel({
  current,
  hasTailscale,
  canEdit,
}: {
  current: Access
  hasTailscale: boolean
  canEdit: boolean
}) {
  const queryClient = useQueryClient()
  const [choice, setChoice] = useState<Access>(current)
  const [dirty, setDirty] = useState(false)
  const [error, setError] = useState('')

  useEffect(() => {
    if (!dirty) setChoice(current)
  }, [current, dirty])

  const save = useMutation({
    mutationFn: (access: Access) => unwrap(api.PUT('/api/v1/system/dashboard-access', { body: { access } })),
    meta: { quietError: true, success: 'Dashboard access saved' },
    onSuccess: (data) => {
      setError('')
      setDirty(false)
      setChoice(data.dashboard_access)
      queryClient.setQueryData(networkQuery.queryKey, data)
    },
    onError: (e) => setError(e.message),
  })

  const activeMode = MODES.find((m) => m.value === current) ?? MODES[0]

  return (
    <Panel title="Dashboard access" description="Webhooks remain reachable regardless of access mode.">
      {canEdit ? (
        <div role="radiogroup" aria-label="Who may open the dashboard" className="grid gap-2.5 sm:grid-cols-2">
          {MODES.map((m) => {
            const selected = choice === m.value
            const unavailable = m.value === 'tailscale' && !hasTailscale
            return (
              <button
                key={m.value}
                type="button"
                role="radio"
                aria-checked={selected}
                disabled={unavailable}
                onClick={() => {
                  setChoice(m.value)
                  setDirty(m.value !== current)
                  setError('')
                }}
                className={cn(
                  'flex flex-col items-start gap-1.5 rounded-lg p-3.5 text-left transition-[box-shadow,background-color] duration-150 outline-none',
                  'shadow-[0_0_0_1px_var(--border)] focus-visible:ring-2 focus-visible:ring-ring disabled:cursor-not-allowed disabled:opacity-55',
                  selected ? 'bg-tint shadow-[0_0_0_1.5px_var(--foreground)]' : 'hover:bg-hover',
                )}
              >
                <span className="flex w-full items-center gap-2 text-body font-medium text-foreground">
                  <m.icon className="size-4 text-muted-foreground" aria-hidden />
                  {m.title}
                  {current === m.value ? (
                    <Badge variant="solid" color="emerald" size="compact" className="ml-auto">
                      Active
                    </Badge>
                  ) : null}
                </span>
                <span className="text-caption leading-snug text-muted-foreground">
                  {unavailable ? 'Tailscale is not running.' : m.hint}
                </span>
              </button>
            )
          })}
        </div>
      ) : (
        <dl className="grid gap-x-6 gap-y-2 text-body sm:grid-cols-[11rem_1fr]">
          <dt className="text-muted-foreground">Current mode</dt>
          <dd className="flex flex-wrap items-center gap-2 text-foreground">
            <activeMode.icon className="size-4 text-muted-foreground" aria-hidden />
            <span className="font-medium">{activeMode.title}</span>
            <Badge variant="solid" color="emerald" size="compact">
              Active
            </Badge>
          </dd>
          <dt className="text-muted-foreground">Scope</dt>
          <dd className="text-muted-foreground">{activeMode.hint}</dd>
        </dl>
      )}
      {error ? (
        <div role="alert" className="mt-3 rounded-lg border border-fail/30 bg-destructive-light px-3 py-2 text-body text-fail">
          {error}
        </div>
      ) : null}
      <div className="mt-4 flex flex-wrap items-center justify-between gap-3 border-t border-border/70 pt-3.5">
        <div className="flex min-w-0 max-w-full flex-wrap items-center gap-1.5 text-caption text-muted-foreground">
          <span>Locked out? Run on host:</span>
          <CommandPill command={RECOVERY_ACCESS_CMD} label="Copy dashboard-access recovery command" />
        </div>
        {canEdit ? (
          <Button
            className="ml-auto"
            disabled={choice === current || save.isPending}
            onClick={() => save.mutate(choice)}
          >
            {save.isPending ? <Spinner data-icon="inline-start" /> : null}
            Save
          </Button>
        ) : (
          <span className="ml-auto text-caption text-muted-foreground">Owner role required to change</span>
        )}
      </div>
    </Panel>
  )
}

function DashboardDomainPanel({
  current,
  hasTailscale,
  canEdit,
}: {
  current: DashboardDomain | null
  hasTailscale: boolean
  canEdit: boolean
}) {
  const queryClient = useQueryClient()
  const [host, setHost] = useState(current?.host ?? '')
  const [tls, setTls] = useState<TlsMode>(current?.tls_mode ?? 'auto')
  const [dirty, setDirty] = useState(false)
  const [fieldError, setFieldError] = useState('')
  const [savedUrl, setSavedUrl] = useState<string | null>(null)
  const [clearing, setClearing] = useState(false)

  const currentHost = current?.host ?? ''
  const currentTls: TlsMode = current?.tls_mode ?? 'auto'

  useEffect(() => {
    if (!dirty) {
      setHost(currentHost)
      setTls(currentTls)
    }
  }, [currentHost, currentTls, dirty])

  const save = useMutation({
    mutationFn: (body: { host: string | null; tls_mode: TlsMode }) =>
      unwrap(api.PUT('/api/v1/system/dashboard-domain', { body })),
    meta: { quietError: true, success: 'Dashboard address saved' },
    onSuccess: (data) => {
      setFieldError('')
      setDirty(false)
      queryClient.setQueryData(networkQuery.queryKey, data)
      const next = data.dashboard_domain
      setHost(next?.host ?? '')
      setTls(next?.tls_mode ?? 'auto')
      if (next && next.host !== window.location.hostname) {
        setSavedUrl(`${next.tls_mode === 'off' ? 'http' : 'https'}://${next.host}/`)
      } else {
        setSavedUrl(null)
      }
    },
    onError: (e) => setFieldError(e.message),
  })

  const trimmed = host.trim().toLowerCase()
  const unchanged = trimmed === currentHost && tls === currentTls
  const ipWithAuto = trimmed.length > 0 && tls === 'auto' && isIpLiteral(trimmed)

  function submit(e: FormEvent) {
    e.preventDefault()
    setFieldError('')
    if (ipWithAuto) {
      setFieldError("Automatic (Let's Encrypt) requires a domain name, not an IP address. Switch HTTPS to Private CA.")
      return
    }
    save.mutate({ host: trimmed || null, tls_mode: tls })
  }

  const currentTlsLabel = TLS_ITEMS.find((i) => i.value === currentTls)?.label ?? currentTls

  return (
    <Panel
      title="Dashboard address"
      description={
        current ? (
          <>
            Served at{' '}
            <a
              className="font-mono text-caption text-foreground underline underline-offset-2"
              href={`${current.tls_mode === 'off' ? 'http' : 'https'}://${current.host}/`}
            >
              {current.host}
            </a>
            .
          </>
        ) : undefined
      }
    >
      {canEdit ? (
        <form onSubmit={submit}>
          <FieldGroup>
            <div className="grid gap-4 sm:grid-cols-[minmax(0,1fr)_14rem]">
              <Field data-invalid={fieldError || ipWithAuto ? true : undefined}>
                <FieldLabel htmlFor="dashboard-host">Domain</FieldLabel>
                <Input
                  id="dashboard-host"
                  value={host}
                  onChange={(e) => {
                    setHost(e.target.value)
                    setDirty(true)
                    setFieldError('')
                  }}
                  placeholder="hoplet.example.com"
                  autoComplete="off"
                  spellCheck={false}
                  aria-invalid={fieldError || ipWithAuto ? true : undefined}
                />
                {fieldError ? (
                  <FieldError>{fieldError}</FieldError>
                ) : ipWithAuto ? (
                  <FieldError className="flex flex-wrap items-center gap-2">
                    <span>Automatic HTTPS requires a domain name, not an IP address.</span>
                    <button
                      type="button"
                      onClick={() => {
                        setTls('internal')
                        setDirty(true)
                        setFieldError('')
                      }}
                      className="rounded-sm font-medium text-foreground underline underline-offset-2 hover:text-primary focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring"
                    >
                      Use Private CA
                    </button>
                  </FieldError>
                ) : null}
              </Field>
              <Field>
                <FieldLabel htmlFor="dashboard-tls">HTTPS</FieldLabel>
                <Select
                  value={tls}
                  onValueChange={(v) => {
                    setTls(v as TlsMode)
                    setDirty(true)
                    setFieldError('')
                  }}
                >
                  <SelectTrigger id="dashboard-tls" className="w-full" />
                  <SelectContent>
                    {TLS_ITEMS.map((item, i) => (
                      <SelectItem key={item.value} index={i} value={item.value} disabled={item.value === 'tailscale' && !hasTailscale}>
                        {item.label}
                      </SelectItem>
                    ))}
                  </SelectContent>
                </Select>
              </Field>
            </div>
            <FieldDescription className="flex min-w-0 max-w-full flex-wrap items-center gap-1.5">
              <span>Point DNS A record at this server first. Clear from SSH:</span>
              <CommandPill command={RECOVERY_DOMAIN_CMD} label="Copy dashboard-domain recovery command" />
            </FieldDescription>
          </FieldGroup>

          {savedUrl ? (
            <div
              role="status"
              className="mt-4 flex flex-wrap items-center justify-between gap-3 rounded-lg border border-primary/30 bg-tint px-3.5 py-2.5 text-caption text-foreground"
            >
              <span>
                Address saved. If using Let&apos;s Encrypt, certificate issuance can take 5–15 seconds before the new URL is ready.
              </span>
              <a
                href={savedUrl}
                className="inline-flex items-center gap-1.5 font-mono text-caption font-medium text-primary underline underline-offset-2"
              >
                Open {savedUrl}
                <ExternalLink className="size-3.5" aria-hidden />
              </a>
            </div>
          ) : null}

          <div className="mt-4 flex flex-wrap items-center justify-end gap-2 border-t border-border/70 pt-3.5">
            {current ? (
              <Button
                type="button"
                variant="ghost"
                disabled={save.isPending}
                onClick={() => {
                  setFieldError('')
                  setClearing(true)
                }}
              >
                Clear domain
              </Button>
            ) : null}
            <Button type="submit" disabled={unchanged || ipWithAuto || save.isPending}>
              {save.isPending ? <Spinner data-icon="inline-start" /> : null}
              Save address
            </Button>
          </div>
        </form>
      ) : (
        <div className="space-y-4">
          <dl className="grid gap-x-6 gap-y-2.5 text-body sm:grid-cols-[11rem_1fr]">
            <dt className="text-muted-foreground">Domain</dt>
            <dd className="min-w-0 break-all font-mono text-caption text-foreground">
              {current?.host ?? <span className="font-sans text-body text-muted-foreground">Not configured</span>}
            </dd>
            <dt className="text-muted-foreground">HTTPS</dt>
            <dd className="text-foreground">{current ? currentTlsLabel : '—'}</dd>
          </dl>
          <div className="flex flex-wrap items-center justify-between gap-3 border-t border-border/70 pt-3.5">
            <div className="flex min-w-0 max-w-full flex-wrap items-center gap-1.5 text-caption text-muted-foreground">
              <span>Clear from SSH:</span>
              <CommandPill command={RECOVERY_DOMAIN_CMD} label="Copy dashboard-domain recovery command" />
            </div>
            <span className="ml-auto text-caption text-muted-foreground">Owner role required to change</span>
          </div>
        </div>
      )}
      <ConfirmDialog
        open={clearing}
        onOpenChange={setClearing}
        title="Clear dashboard domain?"
        description="The dashboard stops being served at this address."
        target={current?.host}
        confirmLabel="Clear domain"
        onConfirm={async () => {
          await save.mutateAsync({ host: null, tls_mode: 'off' })
        }}
      />
    </Panel>
  )
}
