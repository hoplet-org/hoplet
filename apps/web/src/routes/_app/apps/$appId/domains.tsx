import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import { createFileRoute } from '@tanstack/react-router'
import { ChevronDown, ChevronRight, ExternalLink, Globe, Plus, RefreshCw, Trash2, TriangleAlert, X } from 'lucide-react'
import { useEffect, useState, type FormEvent } from 'react'

import { toast } from 'sonner'
import { api, unwrap, type Schemas } from '@/api/client'
import { appQuery, composeServicesQuery, domainsQuery, meQuery, networkQuery, systemQuery } from '@/api/queries'
import { ACCESS_KEYS, ACCESS_LABEL, TLS_HINT, TLS_KEYS, TLS_LABEL } from '@rig/ui/app/domain'
import { Panel } from '@rig/ui/app/page'
import { EmptyState, ErrorState } from '@/components/app/state'
import { Badge } from '@rig/ui/badge'
import { Banner, BannerAction, BannerActions, BannerDescription, BannerTitle } from '@rig/ui/banner'
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from '@rig/ui/dialog'
import { Field, FieldDescription, FieldError, FieldGroup, FieldLabel } from '@rig/ui/field'
import { Input } from '@rig/ui/input'
import { Select, SelectContent, SelectItem, SelectTrigger } from '@rig/ui/select'
import { Checkbox } from '@rig/ui/checkbox'
import { Table, TableBody, TableCell, TableHead, TableHeader, TableRow } from '@rig/ui/table'
import { Tooltip } from '@rig/ui/tooltip'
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
import {
  DOMAIN_RECHECK_NOTE,
  dismissDomainWarning,
  pruneDomainWarnings,
  readDomainWarnings,
  saveDomainWarning,
  type DomainWarningMap,
} from '@/lib/domain-warnings'
import { timeAgo } from '@/lib/format'
import { hasRole } from '@/lib/nav'
import { cn } from '@rig/ui/lib/utils'

type Domain = Schemas['Domain']
type TlsMode = Schemas['TlsMode']
type Access = Schemas['Access']
type ComposeServiceStatus = Schemas['ComposeServiceStatus']

function domainUrl(d: Pick<Domain, 'host' | 'tls_mode' | 'port' | 'path'>) {
  const pathSuffix = d.path && d.path !== '/' ? d.path : ''
  return `${d.tls_mode === 'off' ? 'http' : 'https'}://${d.host}${d.port ? `:${d.port}` : ''}${pathSuffix}`
}

export const Route = createFileRoute('/_app/apps/$appId/domains')({
  staticData: { crumb: 'Domains' },
  validateSearch: (search: Record<string, unknown>): { service?: string; port?: number } => ({
    service: typeof search.service === 'string' && search.service ? search.service : undefined,
    port: typeof search.port === 'number' ? search.port : Number(search.port) || undefined,
  }),
  component: AppDomains,
})

function AppDomains() {
  const { appId } = Route.useParams()
  const search = Route.useSearch()
  return <AppDomainsBody key={appId} appId={appId} search={search} />
}

function AppDomainsBody({
  appId,
  search,
}: {
  appId: string
  search: { service?: string; port?: number }
}) {
  const { data: app } = useQuery(appQuery(appId))
  const domains = useQuery(domainsQuery(appId))
  const system = useQuery(systemQuery)
  const sys = system.data
  const isCompose = app?.build_type === 'compose'
  const isSpa = app?.build_type === 'spa' || app?.service_kind === 'static'
  const composeServices = useQuery({
    ...composeServicesQuery(appId),
    enabled: Boolean(isCompose),
  })
  const { data: me } = useQuery(meQuery)
  const canEdit = me ? hasRole(me.role, 'developer') : false

  const [adding, setAdding] = useState(Boolean(search.service))
  const [removing, setRemoving] = useState<Domain | null>(null)
  const [savedWarnings, setSavedWarnings] = useState<DomainWarningMap>(() => readDomainWarnings(appId))
  const [lastRecheckedAt, setLastRecheckedAt] = useState<string | null>(null)

  useEffect(() => {
    if (!domains.isSuccess) return
    pruneDomainWarnings(appId, domains.data.map((d) => d.id))
  }, [appId, domains.data, domains.isSuccess])

  const visibleWarnings: DomainWarningMap = domains.isSuccess
    ? Object.fromEntries(
        Object.entries(savedWarnings).filter(([id]) => domains.data.some((d) => d.id === id)),
      )
    : savedWarnings
  const warningList = Object.values(visibleWarnings)
  const rechecking = domains.isFetching || system.isFetching

  async function handleRecheck() {
    const results = await Promise.all([domains.refetch(), system.refetch()])
    if (results.some((result) => !result.isSuccess)) {
      setLastRecheckedAt(null)
      toast.error('Could not refresh domain and proxy status. Try again.')
      return
    }
    setLastRecheckedAt(new Date().toISOString())
  }

  function handleCreatedWarning(created: Domain) {
    if (created.proxy_warning && created.proxy_warning.trim()) {
      setSavedWarnings(
        saveDomainWarning(appId, {
          domainId: created.id,
          host: `${created.host}${created.path && created.path !== '/' ? created.path : ''}`,
          warning: created.proxy_warning,
        }),
      )
    }
  }

  function handleDismissWarning(domainId: string) {
    setSavedWarnings(dismissDomainWarning(appId, domainId))
  }

  const addButton = canEdit ? (
    <Button onClick={() => setAdding(true)}>
      <Plus data-icon="inline-start" />
      Add domain
    </Button>
  ) : undefined

  const recheckButton = (
    <Button
      type="button"
      variant="outline"
      size="sm"
      disabled={rechecking}
      onClick={() => void handleRecheck()}
    >
      <RefreshCw data-icon="inline-start" className={cn(rechecking && 'animate-spin')} />
      Recheck
    </Button>
  )

  return (
    <div className="flex flex-col gap-4">
      {sys && (!sys.proxy_ready || sys.proxy_sync_ok === false) ? (
        <Banner role="alert" status={!sys.proxy_ready ? 'error' : 'warning'} contrast="high">
          <BannerDescription>
            {!sys.proxy_ready
              ? 'Caddy is unreachable — domain changes are saved but not routed until Caddy recovers.'
              : `Caddy failed to apply the latest proxy config: ${sys.proxy_sync_error ?? 'unknown error'}`}
          </BannerDescription>
          <BannerActions>
            <BannerAction disabled={rechecking} onClick={() => void handleRecheck()}>
              Recheck
            </BannerAction>
          </BannerActions>
        </Banner>
      ) : null}

      {warningList.length > 0 ? (
        <Banner role="status" status="warning" icon={TriangleAlert}>
          <BannerTitle>
            {warningList.length === 1
              ? `Saved setup warning for ${warningList[0].host}`
              : `${warningList.length} saved domain setup warnings`}
          </BannerTitle>
          <BannerDescription>
            <div className="space-y-1.5">
              {warningList.map((w) => (
                <div key={w.domainId} className="flex flex-wrap items-start justify-between gap-2">
                  <span className="min-w-0 flex-1">
                    {warningList.length > 1 ? <strong className="font-mono text-xs">{w.host}:</strong> : null}{' '}
                    {w.warning}{' '}
                    <span className="text-caption text-muted-foreground">({timeAgo(w.recordedAt)})</span>
                  </span>
                  <Button
                    type="button"
                    variant="ghost"
                    size="xs"
                    aria-label={`Dismiss warning for ${w.host}`}
                    onClick={() => handleDismissWarning(w.domainId)}
                    className="shrink-0"
                  >
                    <X data-icon="inline-start" />
                    Dismiss
                  </Button>
                </div>
              ))}
              <p className="text-caption text-muted-foreground">
                {DOMAIN_RECHECK_NOTE}
                {lastRecheckedAt ? (
                  <>
                    {' '}
                    Last rechecked {timeAgo(lastRecheckedAt)}:{' '}
                    {sys?.proxy_ready && sys?.proxy_sync_ok !== false
                      ? 'Caddy is currently healthy.'
                      : 'Caddy is reporting a proxy issue above.'}
                  </>
                ) : null}
              </p>
            </div>
          </BannerDescription>
          <BannerActions>
            <BannerAction disabled={rechecking} onClick={() => void handleRecheck()}>
              Recheck
            </BannerAction>
          </BannerActions>
        </Banner>
      ) : lastRecheckedAt ? (
        <p role="status" className="text-caption text-muted-foreground">
          Proxy rechecked {timeAgo(lastRecheckedAt)}:{' '}
          {sys?.proxy_ready && sys?.proxy_sync_ok !== false
            ? 'Caddy is serving.'
            : 'Caddy reported an issue.'}{' '}
          {DOMAIN_RECHECK_NOTE}
        </p>
      ) : null}

      {domains.data?.length ? (
        <div className="flex flex-wrap items-center justify-between gap-3">
          <span className="text-body text-muted-foreground tabular-nums">
            {domains.data.length} {domains.data.length === 1 ? 'route' : 'routes'}
          </span>
          <div className="flex items-center gap-2">
            {recheckButton}
            {addButton}
          </div>
        </div>
      ) : null}

      {domains.isPending ? (
        <Panel>
          <div className="space-y-2">
            {Array.from({ length: 2 }, (_, i) => (
              <Skeleton key={i} className="h-9" />
            ))}
          </div>
        </Panel>
      ) : domains.isError ? (
        <ErrorState error={domains.error} onRetry={() => void domains.refetch()} />
      ) : domains.data.length === 0 ? (
        <Panel>
          <EmptyState icon={Globe} title="No domains yet" action={addButton}>
            {isCompose
              ? 'Add a domain and pick which compose service and container port should serve it.'
              : 'Add a domain to route HTTPS traffic to this app with automatic certificates.'}
          </EmptyState>
        </Panel>
      ) : (
        <Panel flush>
          <div className="overflow-x-auto">
            <Table>
              <TableHeader>
                <TableRow>
                  <TableHead className="pl-4">Domain &amp; Path</TableHead>
                  <TableHead>Target</TableHead>
                  <TableHead>TLS</TableHead>
                  <TableHead className="hidden md:table-cell">Reachable by</TableHead>
                  <TableHead className="hidden text-right sm:table-cell">Added</TableHead>
                  <TableHead className="w-10 pr-4" />
                </TableRow>
              </TableHeader>
              <TableBody>
                {domains.data.map((d, index) => {
                  const pathSuffix = d.path && d.path !== '/' ? d.path : ''
                  const targetPort = d.container_port ?? app?.port
                  const targetSvc = d.service_name || (isCompose ? app?.compose_service : null)
                  const rowWarning = visibleWarnings[d.id]
                  const href = domainUrl(d)
                  return (
                    <TableRow key={d.id} index={index}>
                      <TableCell className="min-w-0 pl-4">
                        <div className="flex min-w-0 flex-wrap items-center gap-2">
                          <a
                            href={href}
                            target="_blank"
                            rel="noreferrer"
                            title={href}
                            className="inline-flex min-w-0 max-w-full items-center gap-1.5 font-mono text-body font-medium text-foreground underline-offset-4 hover:underline"
                          >
                            <span className="min-w-0 truncate">
                              {d.host}
                              {d.port ? <span className="text-muted-foreground">:{d.port}</span> : null}
                              {pathSuffix ? <span className="text-primary">{pathSuffix}</span> : null}
                            </span>
                            <ExternalLink className="size-3 shrink-0 text-muted-foreground" aria-hidden />
                          </a>
                          {rowWarning ? (
                            <Tooltip content={`${rowWarning.warning} (Saved ${timeAgo(rowWarning.recordedAt)})`}>
                              <Badge variant="solid" color="amber" size="compact" icon={TriangleAlert}>
                                Setup warning
                              </Badge>
                            </Tooltip>
                          ) : null}
                          {d.strip_path ? (
                            <Badge variant="solid" color="gray" size="compact">
                              Strip path{d.internal_path ? ` → ${d.internal_path}` : ''}
                            </Badge>
                          ) : d.internal_path ? (
                            <Badge variant="solid" color="gray" size="compact">
                              → {d.internal_path}
                            </Badge>
                          ) : null}
                        </div>
                      </TableCell>
                      <TableCell>
                        {isSpa ? (
                          <Badge variant="solid" color="gray" size="compact">
                            Static (Caddy)
                          </Badge>
                        ) : (
                          <Badge variant="solid" color="gray" size="compact" className="font-mono tabular-nums">
                            {targetSvc ? `${targetSvc}:${targetPort ?? ''}` : `:${targetPort ?? ''}`}
                          </Badge>
                        )}
                      </TableCell>
                      <TableCell>
                        <Badge variant="solid" color={d.tls_mode === 'off' ? 'gray' : 'emerald'} size="compact">
                          {TLS_LABEL[d.tls_mode]}
                        </Badge>
                      </TableCell>
                      <TableCell className="hidden text-muted-foreground md:table-cell">
                        {ACCESS_LABEL[d.access]}
                      </TableCell>
                      <TableCell className="hidden text-right text-muted-foreground tabular-nums sm:table-cell">
                        {timeAgo(d.created_at)}
                      </TableCell>
                      <TableCell className="pr-4 text-right">
                        {canEdit ? (
                          <Button
                            variant="ghost"
                            size="icon-sm"
                            aria-label={`Remove ${d.host}${pathSuffix}`}
                            className="hover:text-fail"
                            onClick={() => setRemoving(d)}
                          >
                            <Trash2 />
                          </Button>
                        ) : null}
                      </TableCell>
                    </TableRow>
                  )
                })}
              </TableBody>
            </Table>
          </div>
        </Panel>
      )}

      <AddDomainDialog
        appId={appId}
        app={app}
        services={composeServices.data ?? []}
        initialService={search.service}
        initialPort={search.port}
        open={adding}
        onOpenChange={setAdding}
        onCreated={handleCreatedWarning}
      />
      <RemoveDomainDialog
        appId={appId}
        domain={removing}
        onRemoved={(domainId) => handleDismissWarning(domainId)}
        onClose={() => setRemoving(null)}
      />
    </div>
  )
}

function AddDomainDialog({
  appId,
  app,
  services,
  initialService,
  initialPort,
  open,
  onOpenChange,
  onCreated,
}: {
  appId: string
  app: Schemas['App'] | undefined
  services: ComposeServiceStatus[]
  initialService?: string
  initialPort?: number
  open: boolean
  onOpenChange: (open: boolean) => void
  onCreated: (domain: Domain) => void
}) {
  return (
    <Dialog open={open} onOpenChange={onOpenChange}>
      <DialogContent size="lg">
        {open ? (
          <AddDomainForm
            appId={appId}
            app={app}
            services={services}
            initialService={initialService}
            initialPort={initialPort}
            onClose={() => onOpenChange(false)}
            onCreated={onCreated}
          />
        ) : null}
      </DialogContent>
    </Dialog>
  )
}

function AddDomainForm({
  appId,
  app,
  services,
  initialService,
  initialPort,
  onClose,
  onCreated,
}: {
  appId: string
  app: Schemas['App'] | undefined
  services: ComposeServiceStatus[]
  initialService?: string
  initialPort?: number
  onClose: () => void
  onCreated: (domain: Domain) => void
}) {
  const queryClient = useQueryClient()
  const isCompose = app?.build_type === 'compose'
  const isSpa = app?.build_type === 'spa' || app?.service_kind === 'static'
  const defaultSvc =
    initialService ||
    services.find((s) => s.is_primary)?.name ||
    services[0]?.name ||
    app?.compose_service ||
    ''
  const defaultSvcObj = services.find((s) => s.name === defaultSvc)
  const defaultPort = String(initialPort ?? defaultSvcObj?.ports?.[0] ?? app?.port ?? 3000)

  const [tls, setTls] = useState<TlsMode>('auto')
  const [access, setAccess] = useState<Access>('public')
  const [host, setHost] = useState('')
  const [path, setPath] = useState('/')
  const [stripPath, setStripPath] = useState(false)
  const [internalPath, setInternalPath] = useState('')
  const [serviceName, setServiceName] = useState(defaultSvc)
  const [containerPort, setContainerPort] = useState(defaultPort)
  const [listenerPort, setListenerPort] = useState('')
  const [showAdvanced, setShowAdvanced] = useState(false)
  const [formError, setFormError] = useState<string | null>(null)
  const network = useQuery(networkQuery)
  const tailnetName = network.data?.tailscale?.dns_name ?? null
  const tailscaleUnavailable = network.isSuccess && !network.data?.tailscale

  const selectedService = services.find((s) => s.name === serviceName)

  function fillTailnetName() {
    if (!tailnetName) return
    setHost(tailnetName)
    setTls('tailscale')
    setAccess('tailscale')
    setShowAdvanced(true)
    setFormError(null)
  }

  const add = useMutation({
    mutationFn: (body: Schemas['AddDomainRequest']) =>
      unwrap(api.POST('/api/v1/apps/{id}/domains', { params: { path: { id: appId } }, body })),
    meta: { success: 'Domain added' },
    onSuccess: async (created) => {
      onCreated(created)
      setFormError(null)
      onClose()
      await queryClient.invalidateQueries({ queryKey: ['apps', appId] })
      await queryClient.invalidateQueries({ queryKey: ['system'] })
    },
    onError: (err) => {
      setFormError(err instanceof Error ? err.message : String(err))
    },
  })

  function submit(e: FormEvent<HTMLFormElement>) {
    e.preventDefault()
    setFormError(null)
    const cleanPath = path.trim() || '/'
    const cPort = !isSpa && containerPort.trim() ? Number(containerPort.trim()) : null
    const lPort = listenerPort.trim() ? Number(listenerPort.trim()) : null
    add.mutate({
      host: host.trim().toLowerCase(),
      tls_mode: tls,
      access,
      port: lPort && Number.isFinite(lPort) ? lPort : null,
      path: cleanPath,
      strip_path: stripPath,
      internal_path: internalPath.trim() || null,
      container_port: cPort && Number.isFinite(cPort) ? cPort : null,
      service_name: isCompose ? serviceName.trim() || null : null,
    })
  }

  const cleanPreviewPath = path.trim() || '/'

  return (
    <form onSubmit={submit} className="contents">
      <DialogHeader>
        <DialogTitle>{isCompose ? 'Add Compose service domain' : 'Add domain'}</DialogTitle>
        <DialogDescription>
          {isCompose
            ? 'Choose the target compose service and container port. You can bind multiple paths on the same host.'
            : 'Point DNS at this server before enabling automatic TLS.'}
        </DialogDescription>
      </DialogHeader>
      <FieldGroup>
        {isCompose ? (
          <Field>
            <FieldLabel htmlFor="domain-service">Compose service</FieldLabel>
            {services.length > 0 ? (
              <Select
                value={serviceName}
                onValueChange={(nextSvc) => {
                  setServiceName(nextSvc)
                  const found = services.find((s) => s.name === nextSvc)
                  const ports = found?.ports ?? []
                  if (ports.length > 0) {
                    setContainerPort(String(ports[0]))
                  }
                }}
              >
                <SelectTrigger id="domain-service" aria-label="Compose service" className="w-full" />
                <SelectContent>
                  {services.map((svc, i) => {
                    const ports = svc.ports ?? []
                    return (
                      <SelectItem key={svc.name} index={i} value={svc.name}>
                        {svc.name}
                        {ports.length > 0 ? ` (:${ports.join(', :')})` : ''}
                      </SelectItem>
                    )
                  })}
                </SelectContent>
              </Select>
            ) : (
              <Input
                id="domain-service"
                required
                value={serviceName}
                onChange={(e) => setServiceName(e.target.value)}
                placeholder="e.g. web, api"
                className="font-mono"
                autoCapitalize="none"
                autoComplete="off"
                spellCheck={false}
              />
            )}
          </Field>
        ) : null}

        <div className={cn('grid gap-4', !isSpa && 'sm:grid-cols-[minmax(0,2fr)_minmax(0,1fr)]')}>
          <Field>
            <FieldLabel htmlFor="domain-host">Host</FieldLabel>
            <Input
              id="domain-host"
              name="host"
              required
              aria-invalid={Boolean(formError)}
              maxLength={253}
              placeholder="app.example.com"
              value={host}
              onChange={(e) => {
                setHost(e.target.value)
                if (formError) setFormError(null)
              }}
              autoFocus
              autoCapitalize="none"
              autoComplete="off"
              spellCheck={false}
            />
            {formError ? <FieldError>{formError}</FieldError> : null}
            {tailnetName && host !== tailnetName ? (
              <FieldDescription>
                <button
                  type="button"
                  className="font-medium text-foreground underline underline-offset-4"
                  onClick={fillTailnetName}
                >
                  Use {tailnetName}
                </button>{' '}
                for Tailscale access.
              </FieldDescription>
            ) : null}
          </Field>

          {!isSpa ? (
            <Field>
              <FieldLabel htmlFor="domain-cport">Container port</FieldLabel>
              <Input
                id="domain-cport"
                name="container_port"
                type="number"
                inputMode="numeric"
                min={1}
                max={65535}
                required={Boolean(isCompose)}
                placeholder={String(app?.port ?? 3000)}
                value={containerPort}
                onChange={(e) => {
                  setContainerPort(e.target.value)
                  if (formError) setFormError(null)
                }}
                className="font-mono"
              />
            </Field>
          ) : null}
        </div>

        {isCompose && selectedService && (selectedService.ports?.length ?? 0) > 0 ? (
          <div className="-mt-2 flex flex-wrap items-center gap-1.5 text-xs text-muted-foreground">
            <span>Detected ports on {selectedService.name}:</span>
            {(selectedService.ports ?? []).map((p) => (
              <button
                key={p}
                type="button"
                onClick={() => setContainerPort(String(p))}
                className={cn(
                  'rounded border px-2 py-0.5 font-mono text-micro transition-colors',
                  containerPort === String(p)
                    ? 'border-primary/70 bg-primary/12 text-foreground'
                    : 'border-border/80 bg-surface text-muted-foreground hover:text-foreground',
                )}
              >
                :{p}
              </button>
            ))}
          </div>
        ) : null}

        <div className="grid gap-4 sm:grid-cols-2">
          <Field>
            <FieldLabel htmlFor="domain-path">Path</FieldLabel>
            <Input
              id="domain-path"
              name="path"
              value={path}
              onChange={(e) => setPath(e.target.value)}
              placeholder="/"
              className="font-mono"
              autoCapitalize="none"
              autoComplete="off"
              spellCheck={false}
            />
            <FieldDescription>Match a prefix like <code className="font-mono">/api</code>, or <code className="font-mono">/</code> for all paths.</FieldDescription>
          </Field>

          <div className="flex flex-col justify-center">
            <label
              htmlFor="domain-strip-path"
              className="flex cursor-pointer items-start gap-3 rounded-lg border border-border/80 bg-surface/40 px-3 py-2.5 select-none"
            >
              <Checkbox
                id="domain-strip-path"
                className="mt-0.5"
                checked={stripPath}
                onCheckedChange={(v) => setStripPath(v === true)}
                aria-label="Strip path"
              />
              <span className="min-w-0">
                <span className="block text-body font-medium">Strip path</span>
                <span className="block text-caption text-muted-foreground">
                  {stripPath && cleanPreviewPath !== '/'
                    ? `${cleanPreviewPath}/users → ${internalPath.trim() ? `${internalPath.trim()}/users` : '/users'}`
                    : 'Remove matched prefix before forwarding'}
                </span>
              </span>
            </label>
          </div>
        </div>

        <div className="grid gap-4 sm:grid-cols-2">
          <Field>
            <FieldLabel htmlFor="domain-tls">TLS</FieldLabel>
            <Select
              value={tls}
              onValueChange={(v) => {
                const next = v as TlsMode
                setTls(next)
                if (next === 'tailscale') setShowAdvanced(true)
              }}
            >
              <SelectTrigger id="domain-tls" aria-label="TLS" className="w-full" />
              <SelectContent>
                {TLS_KEYS.map((key, i) => {
                  const disabled = key === 'tailscale' && tailscaleUnavailable
                  return (
                    <SelectItem key={key} index={i} value={key} disabled={disabled}>
                      {TLS_LABEL[key]}
                      {disabled ? ' (not running)' : ''}
                    </SelectItem>
                  )
                })}
              </SelectContent>
            </Select>
            <FieldDescription>{TLS_HINT[tls]}</FieldDescription>
          </Field>

          <Field>
            <FieldLabel htmlFor="domain-access">Reachable by</FieldLabel>
            <Select
              value={access}
              onValueChange={(v) => {
                setAccess(v as Access)
                if (formError) setFormError(null)
              }}
            >
              <SelectTrigger id="domain-access" aria-label="Reachable by" className="w-full" />
              <SelectContent>
                {ACCESS_KEYS.map((key, i) => {
                  const disabled = key === 'tailscale' && tailscaleUnavailable
                  return (
                    <SelectItem key={key} index={i} value={key} disabled={disabled}>
                      {ACCESS_LABEL[key]}
                      {disabled ? ' (not running)' : ''}
                    </SelectItem>
                  )
                })}
              </SelectContent>
            </Select>
          </Field>
        </div>

        <div>
          <button
            type="button"
            onClick={() => setShowAdvanced((v) => !v)}
            className="inline-flex items-center gap-1 text-xs font-medium text-muted-foreground hover:text-foreground"
          >
            {showAdvanced ? <ChevronDown className="size-3.5" /> : <ChevronRight className="size-3.5" />}
            Advanced routing (internal path & external listener port)
          </button>

          {showAdvanced ? (
            <div className="mt-3 grid gap-4 rounded-lg border border-border/80 bg-surface/40 p-3.5 sm:grid-cols-2">
              <Field>
                <FieldLabel htmlFor="domain-internal-path">Internal path</FieldLabel>
                <Input
                  id="domain-internal-path"
                  value={internalPath}
                  onChange={(e) => setInternalPath(e.target.value)}
                  placeholder="/v1 (optional)"
                  className="font-mono"
                  autoCapitalize="none"
                  autoComplete="off"
                  spellCheck={false}
                />
                <FieldDescription>Optional prefix prepended after stripping the matched path.</FieldDescription>
              </Field>
              <Field>
                <FieldLabel htmlFor="domain-port">External listener port</FieldLabel>
                <Input
                  id="domain-port"
                  name="port"
                  type="number"
                  inputMode="numeric"
                  min={1024}
                  max={65535}
                  placeholder={tls === 'off' ? '80' : '443'}
                  required={tls === 'tailscale'}
                  value={listenerPort}
                  onChange={(e) => setListenerPort(e.target.value)}
                  className="font-mono"
                />
                <FieldDescription>
                  {tls === 'tailscale'
                    ? 'Required: each app on your tailnet hostname needs its own port.'
                    : 'Leave empty for standard ports 80/443.'}
                </FieldDescription>
              </Field>
            </div>
          ) : null}
        </div>
      </FieldGroup>
      <DialogFooter>
        <Button type="button" variant="outline" onClick={onClose}>
          Cancel
        </Button>
        <Button type="submit" loading={add.isPending} disabled={add.isPending}>
          Add domain
        </Button>
      </DialogFooter>
    </form>
  )
}

function RemoveDomainDialog({
  appId,
  domain,
  onRemoved,
  onClose,
}: {
  appId: string
  domain: Domain | null
  onRemoved: (domainId: string) => void
  onClose: () => void
}) {
  const queryClient = useQueryClient()
  const remove = useMutation({
    mutationFn: (domainId: string) =>
      unwrap(
        api.DELETE('/api/v1/apps/{id}/domains/{domain_id}', { params: { path: { id: appId, domain_id: domainId } } }),
      ),
    meta: { success: 'Domain removed' },
    onSuccess: async (_data, domainId) => {
      onRemoved(domainId)
      onClose()
      await queryClient.invalidateQueries({ queryKey: ['apps', appId] })
    },
  })

  const pathSuffix = domain?.path && domain.path !== '/' ? domain.path : ''

  return (
    <AlertDialog open={domain !== null} onOpenChange={(open) => (open ? undefined : onClose())}>
      <AlertDialogContent>
        <AlertDialogHeader>
          <AlertDialogTitle>
            Remove {domain?.host}
            {pathSuffix}?
          </AlertDialogTitle>
          <AlertDialogDescription>
            This route stops forwarding traffic and its certificate is discarded if no other path uses the host. You can
            add it back later.
          </AlertDialogDescription>
        </AlertDialogHeader>
        <AlertDialogFooter>
          <AlertDialogCancel>Keep domain</AlertDialogCancel>
          <AlertDialogAction
            variant="destructive"
            disabled={remove.isPending}
            onClick={(e) => {
              e.preventDefault()
              if (domain) remove.mutate(domain.id)
            }}
          >
            {remove.isPending ? <Spinner data-icon="inline-start" /> : null}
            Remove domain
          </AlertDialogAction>
        </AlertDialogFooter>
      </AlertDialogContent>
    </AlertDialog>
  )
}
