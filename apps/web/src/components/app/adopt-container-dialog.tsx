import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import { useNavigate } from '@tanstack/react-router'
import {
  AlertTriangle,
  ArrowLeft,
  Box,
  HardDrive,
  KeyRound,
  RefreshCw,
} from 'lucide-react'
import { useEffect, useState, type FormEvent } from 'react'
import { toast } from '@hoplet/ui/toast'
import { api, unwrap, type Schemas } from '@/api/client'
import { projectsQuery } from '@/api/queries'
import { EmptyState } from '@/components/app/state'
import { Button } from '@/components/ui/button'
import { Badge } from '@hoplet/ui/badge'
import { Banner, BannerDescription, BannerTitle } from '@hoplet/ui/banner'
import { ChevronDown, ChevronRight } from 'lucide-react'
import { Checkbox } from '@hoplet/ui/checkbox'
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from '@hoplet/ui/dialog'
import { Field, FieldGroup, FieldLabel } from '@hoplet/ui/field'
import { Input } from '@hoplet/ui/input'
import { Stepper } from '@hoplet/ui/stepper'
import { Select, SelectContent, SelectItem, SelectTrigger } from '@hoplet/ui/select'

type DiscoveredContainer = Schemas['DiscoveredContainer']
type AdoptPreview = Schemas['AdoptPreview']
type AdoptStep = 'select' | 'review'

const ADOPT_STEPS: { id: AdoptStep; label: string }[] = [
  { id: 'select', label: 'Select container' },
  { id: 'review', label: 'Review and adopt' },
]

export function AdoptContainerDialog({
  open,
  onOpenChange,
  defaultProjectId,
}: {
  open: boolean
  onOpenChange: (open: boolean) => void
  defaultProjectId?: string
}) {
  return (
    <Dialog open={open} onOpenChange={onOpenChange}>
      <DialogContent size="lg" className="flex max-h-[90dvh] flex-col gap-0 overflow-hidden p-0 sm:max-w-[620px]">
        {open ? (
          <AdoptContainerFlow
            defaultProjectId={defaultProjectId}
            onClose={() => onOpenChange(false)}
          />
        ) : null}
      </DialogContent>
    </Dialog>
  )
}

function AdoptContainerFlow({
  defaultProjectId,
  onClose,
}: {
  defaultProjectId?: string
  onClose: () => void
}) {
  const queryClient = useQueryClient()
  const navigate = useNavigate()
  const { data: projects = [] } = useQuery(projectsQuery)

  const containersQuery = useQuery({
    queryKey: ['adopt', 'containers'],
    queryFn: () => unwrap(api.GET('/api/v1/adopt/containers')),
    staleTime: 0,
  })

  const [selected, setSelected] = useState<DiscoveredContainer | null>(null)
  const [projectId, setProjectId] = useState<string>(
    defaultProjectId || projects[0]?.id || '__new__',
  )
  const [newProjectName, setNewProjectName] = useState('Adopted')
  const [appName, setAppName] = useState('')
  const [port, setPort] = useState('')
  const [memoryMb, setMemoryMb] = useState('')
  const [healthPath, setHealthPath] = useState('')
  const [domainsInput, setDomainsInput] = useState('')
  const [keepOld, setKeepOld] = useState(false)
  const [preview, setPreview] = useState<AdoptPreview | null>(null)
  const [showArtifacts, setShowArtifacts] = useState(false)
  const [error, setError] = useState<string | null>(null)

  useEffect(() => {
    if (!projectId && projects.length > 0) {
      setProjectId(projects[0]!.id)
    }
  }, [projectId, projects])

  const previewMutation = useMutation({
    mutationFn: (body: Schemas['AdoptPreviewRequest']) =>
      unwrap(api.POST('/api/v1/adopt/preview', { body })),
    onSuccess: (data) => {
      setPreview(data)
      setError(null)
    },
    onError: (err) => {
      setError(err instanceof Error ? err.message : String(err))
    },
  })

  const executeMutation = useMutation({
    mutationFn: async () => {
      if (!selected) throw new Error('Select a container first')
      let targetProjectId = projectId
      if (targetProjectId === '__new__') {
        const created = await unwrap(
          api.POST('/api/v1/projects', {
            body: { name: newProjectName.trim() || 'Adopted', description: '' },
          }),
        )
        targetProjectId = created.id
      }
      const parsedPort = port.trim() ? Number(port) : undefined
      const parsedMem = memoryMb.trim() ? Number(memoryMb) : undefined
      const parsedDomains = parseDomains(domainsInput)
      return unwrap(
        api.POST('/api/v1/adopt/execute', {
          body: {
            container_id: selected.id,
            project_id: targetProjectId,
            app_name: appName.trim() || null,
            port: parsedPort && Number.isFinite(parsedPort) ? parsedPort : null,
            memory_mb: parsedMem && Number.isFinite(parsedMem) ? parsedMem : null,
            health_path: healthPath.trim() || null,
            domains: parsedDomains,
            stop_old: !keepOld,
            remove_old: false,
          },
        }),
      )
    },
    onSuccess: async (res) => {
      onClose()
      void queryClient.invalidateQueries({ queryKey: ['apps'] })
      void queryClient.invalidateQueries({ queryKey: ['projects'] })
      void queryClient.invalidateQueries({ queryKey: ['adopt', 'containers'] })
      if (res.proxy_synced === false || (res.warnings && res.warnings.length > 0)) {
        toast.warning(`Adopted ${res.app.name} with warnings`, {
          description: res.warnings?.[0] ?? 'Reverse proxy routes need sync.',
        })
      } else {
        toast.success(`Adopted ${res.app.name}`, {
          description:
            res.secrets_encrypted > 0
              ? `${res.secrets_encrypted} secret(s) encrypted in vault.`
              : undefined,
        })
      }
      await navigate({ to: '/apps/$appId', params: { appId: res.app.id } })
    },
    onError: (err) => {
      setError(err instanceof Error ? err.message : String(err))
    },
  })

  function openPreviewFor(container: DiscoveredContainer) {
    setSelected(container)
    const initialProj =
      (projectId && projectId !== '__new__' && projects.some((p) => p.id === projectId)
        ? projectId
        : projects[0]?.id) ?? '__new__'
    setProjectId(initialProj)
    setAppName(container.service || container.name)
    setPort(container.detected_port ? String(container.detected_port) : '')
    setMemoryMb(container.memory_mb ? String(container.memory_mb) : '')
    setHealthPath(container.health_path ?? '')
    setDomainsInput(container.domains.map((d) => d.host).join(', '))
    setKeepOld(false)
    setPreview(null)
    setShowArtifacts(false)
    setError(null)
    previewMutation.mutate({
      container_id: container.id,
      project_id: initialProj !== '__new__' ? initialProj : null,
      stop_old: true,
    })
  }

  function refreshPreview() {
    if (!selected) return
    const parsedPort = port.trim() ? Number(port) : undefined
    const parsedMem = memoryMb.trim() ? Number(memoryMb) : undefined
    previewMutation.mutate({
      container_id: selected.id,
      project_id: projectId !== '__new__' ? projectId : null,
      app_name: appName.trim() || null,
      port: parsedPort && Number.isFinite(parsedPort) ? parsedPort : null,
      memory_mb: parsedMem && Number.isFinite(parsedMem) ? parsedMem : null,
      health_path: healthPath.trim() || null,
      domains: parseDomains(domainsInput),
      stop_old: !keepOld,
    })
  }

  function backToContainers() {
    setSelected(null)
    setPreview(null)
    setError(null)
  }

  function handleExecute(e: FormEvent) {
    e.preventDefault()
    setError(null)
    executeMutation.mutate()
  }

  // Step 1: Discover unmanaged containers
  if (!selected) {
    const containers = containersQuery.data ?? []
    return (
      <>
        <DialogHeader className="mb-0 shrink-0 border-b border-border/70 px-6 pt-6 pr-12 pb-4">
          <DialogTitle>Adopt existing container</DialogTitle>
          <DialogDescription>
            Bring running Docker, Podman, Compose, Coolify, or Dokploy containers under Hoplet with preserved mounts and encrypted secrets.
          </DialogDescription>
          <Stepper<AdoptStep> steps={ADOPT_STEPS} current="select" className="mt-3" />
        </DialogHeader>

        <div className="min-h-0 flex-1 space-y-4 overflow-y-auto px-6 py-5">
          {containersQuery.isError ? (
            <Banner role="alert" status="error" contrast="high" size="compact">
              <BannerDescription>
                {containersQuery.error instanceof Error
                  ? containersQuery.error.message
                  : 'Failed to discover containers.'}
              </BannerDescription>
            </Banner>
          ) : null}

          {containersQuery.isPending ? (
            <div className="divide-y divide-border/70 rounded-lg border border-border/80">
              {[0, 1, 2].map((i) => (
                <div key={i} className="flex items-center justify-between gap-3 px-3.5 py-3">
                  <div className="space-y-1.5">
                    <div className="h-4 w-40 animate-pulse rounded bg-muted" />
                    <div className="h-3 w-56 animate-pulse rounded bg-muted/70" />
                  </div>
                  <div className="h-7 w-20 animate-pulse rounded bg-muted" />
                </div>
              ))}
            </div>
          ) : containers.length === 0 ? (
            <EmptyState
              icon={Box}
              title="No unmanaged containers found"
              action={
                <Button
                  type="button"
                  variant="outline"
                  size="sm"
                  onClick={() => void containersQuery.refetch()}
                >
                  <RefreshCw className="size-3.5" />
                  Rescan
                </Button>
              }
            >
              All containers on this server are already managed by Hoplet.
            </EmptyState>
          ) : (
            <div className="divide-y divide-border/70 rounded-lg border border-border/80 bg-surface/40">
              {containers.map((c) => {
                const secretCount = c.env.filter((e) => e.is_secret_guess).length
                return (
                  <div
                    key={c.id}
                    className="flex flex-wrap items-center justify-between gap-3 px-3.5 py-3"
                  >
                    <div className="min-w-0 flex-1 space-y-1">
                      <div className="flex flex-wrap items-center gap-2">
                        <span className="truncate font-medium text-body text-foreground" title={c.name}>
                          {c.name}
                        </span>
                        <Badge
                          variant="solid"
                          color={c.state === 'running' ? 'emerald' : 'gray'}
                          size="compact"
                        >
                          {c.state}
                        </Badge>
                        <Badge variant="solid" color="gray" size="compact">
                          {c.stack ? `${c.origin}:${c.stack}` : c.origin}
                        </Badge>
                      </div>
                      <div className="flex flex-wrap items-center gap-x-3 gap-y-1 text-caption text-muted-foreground">
                        <span className="max-w-xs truncate font-mono" title={c.image}>
                          {c.image}
                        </span>
                        {c.detected_port ? (
                          <span className="font-mono tabular-nums">:{c.detected_port}</span>
                        ) : null}
                        <span className="inline-flex items-center gap-1 tabular-nums">
                          <HardDrive className="size-3" />
                          {c.mounts.length} {c.mounts.length === 1 ? 'mount' : 'mounts'}
                        </span>
                        {secretCount > 0 ? (
                          <span className="inline-flex items-center gap-1 tabular-nums">
                            <KeyRound className="size-3" />
                            {secretCount} {secretCount === 1 ? 'secret' : 'secrets'}
                          </span>
                        ) : null}
                      </div>
                    </div>
                    <Button
                      type="button"
                      size="sm"
                      variant="outline"
                      onClick={() => openPreviewFor(c)}
                    >
                      Preview
                    </Button>
                  </div>
                )
              })}
            </div>
          )}
        </div>

        <DialogFooter className="mt-0 shrink-0 border-t border-border/70 px-6 py-4">
          <Button
            type="button"
            variant="ghost"
            onClick={() => void containersQuery.refetch()}
            disabled={containersQuery.isFetching}
          >
            <RefreshCw className={`size-3.5 ${containersQuery.isFetching ? 'animate-spin' : ''}`} />
            Refresh
          </Button>
          <Button type="button" variant="outline" onClick={onClose}>
            Close
          </Button>
        </DialogFooter>
      </>
    )
  }

  // Step 2: Configure overrides, inspect dry-run preview, and execute cutover
  const hasWritableMounts = selected.mounts.some((m) => !m.read_only)
  return (
    <form onSubmit={handleExecute} className="flex min-h-0 flex-1 flex-col">
      <DialogHeader className="mb-0 shrink-0 border-b border-border/70 px-6 pt-6 pr-12 pb-4">
        <div className="flex items-center gap-2">
          <Button
            type="button"
            variant="ghost"
            size="icon-sm"
            aria-label="Back to containers"
            className="-ml-1.5"
            onClick={backToContainers}
          >
            <ArrowLeft />
          </Button>
          <DialogTitle className="truncate">Adopt {selected.name}</DialogTitle>
        </div>
        <DialogDescription>
          <span className="font-mono text-foreground">{selected.image}</span> ·{' '}
          {preview?.cutover_strategy ?? (hasWritableMounts ? 'stop-start-with-rollback' : 'zero-downtime')}
        </DialogDescription>
        <Stepper<AdoptStep>
          steps={ADOPT_STEPS.map((step) => ({ ...step, disabled: executeMutation.isPending }))}
          current="review"
          onStepSelect={backToContainers}
          className="mt-3"
        />
      </DialogHeader>

      <FieldGroup className="min-h-0 flex-1 overflow-y-auto px-6 py-5">
        {error ? (
          <Banner role="alert" status="error" contrast="high" size="compact">
            <BannerDescription>{error}</BannerDescription>
          </Banner>
        ) : null}
        <div className="grid gap-3.5 sm:grid-cols-2">
          <Field>
            <FieldLabel htmlFor="adopt-project">Project</FieldLabel>
            <Select value={projectId} onValueChange={setProjectId}>
              <SelectTrigger id="adopt-project" className="w-full" />
              <SelectContent>
                {projects.map((p, i) => (
                  <SelectItem key={p.id} index={i} value={p.id}>
                    {p.name}
                  </SelectItem>
                ))}
                <SelectItem index={projects.length} value="__new__">
                  + Create new project…
                </SelectItem>
              </SelectContent>
            </Select>
          </Field>
          <Field>
            <FieldLabel htmlFor="adopt-app-name">App Name</FieldLabel>
            <Input
              id="adopt-app-name"
              required
              maxLength={64}
              value={appName}
              onChange={(e) => setAppName(e.target.value)}
              className="font-mono"
            />
          </Field>
        </div>

        {projectId === '__new__' ? (
          <Field>
            <FieldLabel htmlFor="adopt-new-project">New Project Name</FieldLabel>
            <Input
              id="adopt-new-project"
              required
              value={newProjectName}
              onChange={(e) => setNewProjectName(e.target.value)}
              placeholder="Adopted, Production…"
            />
          </Field>
        ) : null}

        <div className="grid gap-3.5 sm:grid-cols-3">
          <Field>
            <FieldLabel htmlFor="adopt-port">Port</FieldLabel>
            <Input
              id="adopt-port"
              type="number"
              min={1}
              max={65535}
              value={port}
              onChange={(e) => setPort(e.target.value)}
              placeholder={String(selected.detected_port ?? 80)}
              className="font-mono tabular-nums"
            />
          </Field>
          <Field>
            <FieldLabel htmlFor="adopt-mem">Memory (MB)</FieldLabel>
            <Input
              id="adopt-mem"
              type="number"
              min={64}
              max={65536}
              step={64}
              value={memoryMb}
              onChange={(e) => setMemoryMb(e.target.value)}
              placeholder="512"
              className="font-mono tabular-nums"
            />
          </Field>
          <Field>
            <FieldLabel htmlFor="adopt-health">Health Path</FieldLabel>
            <Input
              id="adopt-health"
              value={healthPath}
              onChange={(e) => setHealthPath(e.target.value)}
              placeholder="/health (TCP if blank)"
              className="font-mono"
            />
          </Field>
        </div>

        <Field>
          <FieldLabel htmlFor="adopt-domains">Domains (comma-separated)</FieldLabel>
          <Input
            id="adopt-domains"
            value={domainsInput}
            onChange={(e) => setDomainsInput(e.target.value)}
            placeholder="app.example.com"
            className="font-mono"
          />
        </Field>

        <div className="flex items-start gap-2.5 rounded-lg border border-border/80 bg-surface/50 px-3 py-2.5">
          <Checkbox
            id="adopt-keep-old"
            checked={keepOld}
            disabled={hasWritableMounts}
            onCheckedChange={(checked) => setKeepOld(checked)}
            className="mt-0.5"
          />
          <div className="min-w-0 flex-1">
            <label
              htmlFor="adopt-keep-old"
              className="text-body font-medium text-foreground"
            >
              Keep old container running after cutover
            </label>
            {hasWritableMounts ? (
              <p className="text-caption text-muted-foreground">
                Unavailable when writable mounts are attached — Hoplet pauses the old container to prevent concurrent writes and restarts it automatically if health checks fail.
              </p>
            ) : null}
          </div>
        </div>

        <div className="flex items-center justify-between">
          <span className="text-caption font-medium text-muted-foreground">Dry-run preview</span>
          <Button
            type="button"
            variant="ghost"
            size="sm"
            onClick={refreshPreview}
            disabled={previewMutation.isPending}
          >
            <RefreshCw className={`size-3.5 ${previewMutation.isPending ? 'animate-spin' : ''}`} />
            Update preview
          </Button>
        </div>

        {previewMutation.isPending && !preview ? (
          <div className="space-y-2 rounded-lg border border-border/80 bg-surface/50 p-3.5">
            <div className="h-4 w-48 animate-pulse rounded bg-muted" />
            <div className="h-3 w-full animate-pulse rounded bg-muted/70" />
            <div className="h-3 w-2/3 animate-pulse rounded bg-muted/70" />
          </div>
        ) : preview ? (
          <div className="space-y-3 rounded-lg border border-border/80 bg-surface/50 p-3.5 text-caption">
            {preview.warnings.length > 0 ? (
              <Banner status="warning" size="compact">
                <BannerTitle className="flex items-center gap-1.5">
                  <AlertTriangle className="size-3.5 shrink-0" />
                  Cutover notes
                </BannerTitle>
                <BannerDescription>
                  <ul className="list-disc space-y-1 pl-4">
                    {preview.warnings.map((w, idx) => (
                      <li key={idx}>{w}</li>
                    ))}
                  </ul>
                </BannerDescription>
              </Banner>
            ) : null}

            <dl className="grid gap-2">
              <div className="flex gap-2">
                <dt className="w-24 shrink-0 text-muted-foreground">Strategy</dt>
                <dd className="font-mono text-foreground">{preview.cutover_strategy}</dd>
              </div>
              <div className="flex gap-2">
                <dt className="w-24 shrink-0 text-muted-foreground">Memory</dt>
                <dd className="font-mono tabular-nums text-foreground">
                  {preview.memory_mb ?? 512} MB
                </dd>
              </div>
              <div className="flex gap-2">
                <dt className="w-24 shrink-0 text-muted-foreground">Mounts</dt>
                <dd className="min-w-0 flex-1 space-y-1">
                  {preview.mounts.length === 0 ? (
                    <span className="text-muted-foreground">Stateless</span>
                  ) : (
                    preview.mounts.map((m) => (
                      <div key={m.destination} className="truncate font-mono text-micro" title={`${m.source} -> ${m.destination}`}>
                        [{m.kind}] {m.source} → {m.destination} ({m.read_only ? 'ro' : 'rw'})
                      </div>
                    ))
                  )}
                </dd>
              </div>
              <div className="flex gap-2">
                <dt className="w-24 shrink-0 text-muted-foreground">Env vars</dt>
                <dd className="min-w-0 flex-1 tabular-nums">
                  {preview.env_keys.length} total ({preview.env_keys.filter((e) => e.is_secret).length} encrypted in vault)
                </dd>
              </div>
            </dl>

            <div>
              <button
                type="button"
                className="inline-flex items-center gap-1 text-caption font-medium text-muted-foreground hover:text-foreground"
                onClick={() => setShowArtifacts((v) => !v)}
              >
                {showArtifacts ? <ChevronDown className="size-3.5" /> : <ChevronRight className="size-3.5" />}
                {showArtifacts ? 'Hide hoplet.toml & Quadlet preview' : 'Show hoplet.toml & Quadlet preview'}
              </button>
              {showArtifacts ? (
                <div className="mt-2 space-y-2">
                  <pre className="max-h-40 overflow-auto rounded-md border border-border/70 bg-background p-2.5 font-mono text-micro leading-relaxed text-foreground">
                    {preview.hoplet_toml}
                  </pre>
                  <pre className="max-h-40 overflow-auto rounded-md border border-border/70 bg-background p-2.5 font-mono text-micro leading-relaxed text-foreground">
                    {preview.quadlet_container}
                  </pre>
                </div>
              ) : null}
            </div>
          </div>
        ) : null}
      </FieldGroup>

      <DialogFooter className="mt-0 shrink-0 border-t border-border/70 px-6 py-4">
        <Button type="button" variant="outline" onClick={onClose}>
          Cancel
        </Button>
        <Button
          type="submit"
          loading={executeMutation.isPending}
          disabled={executeMutation.isPending || previewMutation.isPending || !appName.trim()}
        >
          Adopt container
        </Button>
      </DialogFooter>
    </form>
  )
}

function parseDomains(raw: string): Schemas['AddDomainRequest'][] | null {
  const hosts = raw
    .split(',')
    .map((h) => h.trim())
    .filter(Boolean)
  if (hosts.length === 0) return null
  return hosts.map((host) => ({
    host,
    tls_mode: 'auto' as const,
    access: 'public' as const,
  }))
}
