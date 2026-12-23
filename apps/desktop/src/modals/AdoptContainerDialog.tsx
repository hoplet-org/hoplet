import {
  AlertTriangle,
  ArrowLeft,
  Box,
  HardDrive,
  KeyRound,
  RefreshCw,
} from 'lucide-react'
import { useEffect, useState, type FormEvent } from 'react'
import { EmptyState } from '@hoplet/ui/app/state'
import { Badge } from '@hoplet/ui/badge'
import { Banner, BannerDescription, BannerTitle } from '@hoplet/ui/banner'
import { Button } from '@hoplet/ui/button'
import { Checkbox } from '@hoplet/ui/checkbox'
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from '@hoplet/ui/dialog'
import { Field, FieldLabel } from '@hoplet/ui/field'
import { Input } from '@hoplet/ui/input'
import { Select, SelectContent, SelectItem, SelectTrigger } from '@hoplet/ui/select'
import { Stepper } from '@hoplet/ui/stepper'
import { toast } from '@hoplet/ui/toast'
import { desktopApi } from '@/lib/ipc'
import type {
  AddDomainRequest,
  AdoptPreview,
  App,
  DiscoveredContainer,
  Project,
} from '@/lib/types'

const ADOPT_STEPS = [
  { id: 'container', label: 'Container' },
  { id: 'review', label: 'Review' },
]

export function AdoptContainerDialog({
  serverId,
  projects,
  open,
  onOpenChange,
  onAdopted,
}: {
  serverId: string
  projects: Project[]
  open: boolean
  onOpenChange: (open: boolean) => void
  onAdopted: (app: App) => void
}) {
  return (
    <Dialog open={open} onOpenChange={onOpenChange}>
      <DialogContent size="lg">
        {open ? (
          <AdoptContainerFlow
            serverId={serverId}
            projects={projects}
            onClose={() => onOpenChange(false)}
            onAdopted={onAdopted}
          />
        ) : null}
      </DialogContent>
    </Dialog>
  )
}

function AdoptContainerFlow({
  serverId,
  projects,
  onClose,
  onAdopted,
}: {
  serverId: string
  projects: Project[]
  onClose: () => void
  onAdopted: (app: App) => void
}) {
  const [containers, setContainers] = useState<DiscoveredContainer[]>([])
  const [loading, setLoading] = useState(true)
  const [loadError, setLoadError] = useState<string | null>(null)

  const [selected, setSelected] = useState<DiscoveredContainer | null>(null)
  const [projectId, setProjectId] = useState(projects[0]?.id ?? '__new__')
  const [newProjectName, setNewProjectName] = useState('Adopted')
  const [appName, setAppName] = useState('')
  const [port, setPort] = useState('')
  const [memoryMb, setMemoryMb] = useState('')
  const [healthPath, setHealthPath] = useState('')
  const [domainsInput, setDomainsInput] = useState('')
  const [keepOld, setKeepOld] = useState(false)

  const [preview, setPreview] = useState<AdoptPreview | null>(null)
  const [previewing, setPreviewing] = useState(false)
  const [executing, setExecuting] = useState(false)
  const [showArtifacts, setShowArtifacts] = useState(false)
  const [error, setError] = useState<string | null>(null)

  async function loadContainers() {
    setLoading(true)
    setLoadError(null)
    try {
      const list = await desktopApi.listAdoptableContainers(serverId)
      setContainers(list)
    } catch (err) {
      setLoadError(String(err))
    } finally {
      setLoading(false)
    }
  }

  useEffect(() => {
    void loadContainers()
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [serverId])

  async function fetchPreview(
    container: DiscoveredContainer,
    overrides?: {
      projectId?: string
      appName?: string
      port?: string
      memoryMb?: string
      healthPath?: string
      domainsInput?: string
      keepOld?: boolean
    },
  ) {
    const pid = overrides?.projectId ?? projectId
    const nameVal = overrides?.appName ?? appName
    const portVal = overrides?.port ?? port
    const memVal = overrides?.memoryMb ?? memoryMb
    const hpVal = overrides?.healthPath ?? healthPath
    const domVal = overrides?.domainsInput ?? domainsInput
    const keepVal = overrides?.keepOld ?? keepOld

    setPreviewing(true)
    setError(null)
    try {
      const parsedPort = portVal.trim() ? Number(portVal) : undefined
      const parsedMem = memVal.trim() ? Number(memVal) : undefined
      const res = await desktopApi.previewAdopt(serverId, {
        container_id: container.id,
        project_id: pid !== '__new__' ? pid : null,
        app_name: nameVal.trim() || null,
        port: parsedPort && Number.isFinite(parsedPort) ? parsedPort : null,
        memory_mb: parsedMem && Number.isFinite(parsedMem) ? parsedMem : null,
        health_path: hpVal.trim() || null,
        domains: parseDomains(domVal),
        stop_old: !keepVal,
      })
      setPreview(res)
    } catch (err) {
      setError(String(err))
    } finally {
      setPreviewing(false)
    }
  }

  function selectContainer(c: DiscoveredContainer) {
    const initialProj = projects[0]?.id ?? '__new__'
    const initialName = c.service || c.name
    const initialPort = c.detected_port ? String(c.detected_port) : ''
    const initialMem = c.memory_mb ? String(c.memory_mb) : ''
    const initialHealth = c.health_path ?? ''
    const initialDomains = c.domains.map((d) => d.host).join(', ')

    setSelected(c)
    setProjectId(initialProj)
    setAppName(initialName)
    setPort(initialPort)
    setMemoryMb(initialMem)
    setHealthPath(initialHealth)
    setDomainsInput(initialDomains)
    setKeepOld(false)
    setPreview(null)
    setShowArtifacts(false)
    setError(null)

    void fetchPreview(c, {
      projectId: initialProj,
      appName: initialName,
      port: initialPort,
      memoryMb: initialMem,
      healthPath: initialHealth,
      domainsInput: initialDomains,
      keepOld: false,
    })
  }

  async function handleExecute(e: FormEvent) {
    e.preventDefault()
    if (!selected || !appName.trim()) return
    setExecuting(true)
    setError(null)
    try {
      let targetProjectId = projectId
      if (targetProjectId === '__new__') {
        const createdProj = await desktopApi.createProject(
          serverId,
          newProjectName.trim() || 'Adopted',
          '',
        )
        targetProjectId = createdProj.id
      }
      const parsedPort = port.trim() ? Number(port) : undefined
      const parsedMem = memoryMb.trim() ? Number(memoryMb) : undefined
      const res = await desktopApi.executeAdopt(serverId, {
        container_id: selected.id,
        project_id: targetProjectId,
        app_name: appName.trim(),
        port: parsedPort && Number.isFinite(parsedPort) ? parsedPort : null,
        memory_mb: parsedMem && Number.isFinite(parsedMem) ? parsedMem : null,
        health_path: healthPath.trim() || null,
        domains: parseDomains(domainsInput),
        stop_old: !keepOld,
        remove_old: false,
      })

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
      onAdopted(res.app)
      onClose()
    } catch (err) {
      setError(String(err))
    } finally {
      setExecuting(false)
    }
  }

  function backToContainers() {
    setSelected(null)
    setPreview(null)
    setError(null)
  }

  // Step 1: Discover unmanaged containers
  if (!selected) {
    return (
      <>
        <DialogHeader>
          <DialogTitle>Adopt existing container</DialogTitle>
          <DialogDescription>
            Bring unmanaged Docker, Podman, Compose, Coolify, or Dokploy containers under Hoplet with preserved mounts and encrypted secrets.
          </DialogDescription>
        </DialogHeader>

        <Stepper steps={ADOPT_STEPS} current="container" />

        {loadError ? (
          <Banner role="alert" status="error" contrast="high" size="compact">
            <BannerDescription>{loadError}</BannerDescription>
          </Banner>
        ) : null}

        {loading ? (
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
                variant="tertiary"
                size="compact"
                leadingIcon={RefreshCw}
                onClick={() => void loadContainers()}
              >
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
                      <span
                        className="truncate text-body font-medium text-foreground"
                        title={c.name}
                      >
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
                    variant="secondary"
                    size="compact"
                    onClick={() => selectContainer(c)}
                  >
                    Preview
                  </Button>
                </div>
              )
            })}
          </div>
        )}

        <DialogFooter>
          <Button
            type="button"
            variant="ghost"
            leadingIcon={RefreshCw}
            loading={loading}
            onClick={() => void loadContainers()}
          >
            Refresh
          </Button>
          <Button type="button" variant="ghost" onClick={onClose}>
            Close
          </Button>
        </DialogFooter>
      </>
    )
  }

  // Step 2: Configure & Dry-run Preview
  const hasWritableMounts = selected.mounts.some((m) => !m.read_only)
  return (
    <form onSubmit={handleExecute} className="space-y-4">
      <DialogHeader>
        <div className="flex items-center">
          <Button
            type="button"
            variant="ghost"
            size="compact"
            leadingIcon={ArrowLeft}
            className="-ml-2"
            onClick={backToContainers}
          >
            Containers
          </Button>
        </div>
        <DialogTitle>Adopt {selected.name}</DialogTitle>
        <DialogDescription>
          <span className="font-mono text-foreground">{selected.image}</span> ·{' '}
          {preview?.cutover_strategy ??
            (hasWritableMounts ? 'stop-start-with-rollback' : 'zero-downtime')}
        </DialogDescription>
      </DialogHeader>

      <Stepper
        steps={ADOPT_STEPS}
        current="review"
        onStepSelect={executing ? undefined : backToContainers}
      />

      {error ? (
        <Banner role="alert" status="error" contrast="high" size="compact">
          <BannerDescription>{error}</BannerDescription>
        </Banner>
      ) : null}

      <div className="grid grid-cols-1 gap-3.5 sm:grid-cols-2">
        <Field>
          <FieldLabel htmlFor="desktop-adopt-project">Project</FieldLabel>
          <Select value={projectId} onValueChange={setProjectId}>
            <SelectTrigger id="desktop-adopt-project" className="w-full" placeholder="Select project" />
            <SelectContent>
              {projects.map((p, idx) => (
                <SelectItem key={p.id} index={idx} value={p.id}>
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
          <FieldLabel htmlFor="desktop-adopt-app">App Name</FieldLabel>
          <Input
            id="desktop-adopt-app"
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
          <FieldLabel htmlFor="desktop-adopt-new-proj">New Project Name</FieldLabel>
          <Input
            id="desktop-adopt-new-proj"
            required
            value={newProjectName}
            onChange={(e) => setNewProjectName(e.target.value)}
            placeholder="Adopted, Production…"
          />
        </Field>
      ) : null}

      <div className="grid grid-cols-1 gap-3.5 sm:grid-cols-3">
        <Field>
          <FieldLabel htmlFor="desktop-adopt-port">Port</FieldLabel>
          <Input
            id="desktop-adopt-port"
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
          <FieldLabel htmlFor="desktop-adopt-mem">Memory (MB)</FieldLabel>
          <Input
            id="desktop-adopt-mem"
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
          <FieldLabel htmlFor="desktop-adopt-health">Health Path</FieldLabel>
          <Input
            id="desktop-adopt-health"
            value={healthPath}
            onChange={(e) => setHealthPath(e.target.value)}
            placeholder="/health (TCP if blank)"
            className="font-mono"
          />
        </Field>
      </div>

      <Field>
        <FieldLabel htmlFor="desktop-adopt-domains">Domains (comma-separated)</FieldLabel>
        <Input
          id="desktop-adopt-domains"
          value={domainsInput}
          onChange={(e) => setDomainsInput(e.target.value)}
          placeholder="app.example.com"
          className="font-mono"
        />
      </Field>

      <div className="flex items-start gap-2.5 rounded-lg border border-border/80 bg-surface/50 px-3 py-2.5">
        <Checkbox
          id="desktop-adopt-keep-old"
          checked={keepOld}
          disabled={hasWritableMounts}
          onCheckedChange={(checked) => setKeepOld(checked)}
          className="mt-0.5"
        />
        <div className="min-w-0 flex-1">
          <label
            htmlFor="desktop-adopt-keep-old"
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
          size="compact"
          leadingIcon={RefreshCw}
          loading={previewing}
          onClick={() => void fetchPreview(selected)}
        >
          Update preview
        </Button>
      </div>

      {previewing && !preview ? (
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
            <div className="grid grid-cols-1 gap-1 sm:grid-cols-[120px_minmax(0,1fr)] sm:gap-3">
              <dt className="text-muted-foreground">Strategy</dt>
              <dd className="font-mono text-foreground">{preview.cutover_strategy}</dd>
            </div>
            <div className="grid grid-cols-1 gap-1 sm:grid-cols-[120px_minmax(0,1fr)] sm:gap-3">
              <dt className="text-muted-foreground">Memory</dt>
              <dd className="font-mono tabular-nums text-foreground">
                {preview.memory_mb ?? 512} MB
              </dd>
            </div>
            <div className="grid grid-cols-1 gap-1 sm:grid-cols-[120px_minmax(0,1fr)] sm:gap-3">
              <dt className="text-muted-foreground">Mounts</dt>
              <dd className="min-w-0 space-y-1">
                {preview.mounts.length === 0 ? (
                  <span className="text-muted-foreground">Stateless</span>
                ) : (
                  preview.mounts.map((m) => (
                    <div
                      key={m.destination}
                      className="truncate font-mono text-caption"
                      title={`${m.source} -> ${m.destination}`}
                    >
                      [{m.kind}] {m.source} → {m.destination} ({m.read_only ? 'ro' : 'rw'})
                    </div>
                  ))
                )}
              </dd>
            </div>
            <div className="grid grid-cols-1 gap-1 sm:grid-cols-[120px_minmax(0,1fr)] sm:gap-3">
              <dt className="text-muted-foreground">Env vars</dt>
              <dd className="min-w-0 tabular-nums">
                {preview.env_keys.length} total (
                {preview.env_keys.filter((e) => e.is_secret).length} encrypted in vault)
              </dd>
            </div>
          </dl>

          <div>
            <button
              type="button"
              className="text-caption font-medium text-primary hover:underline"
              onClick={() => setShowArtifacts((v) => !v)}
            >
              {showArtifacts
                ? 'Hide hoplet.toml & Quadlet preview'
                : 'Show hoplet.toml & Quadlet preview'}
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

      <DialogFooter>
        <Button type="button" variant="ghost" onClick={onClose}>
          Cancel
        </Button>
        <Button
          type="submit"
          variant="primary"
          loading={executing}
          disabled={previewing || !appName.trim()}
        >
          Adopt container
        </Button>
      </DialogFooter>
    </form>
  )
}

function parseDomains(raw: string): AddDomainRequest[] | null {
  const hosts = raw
    .split(',')
    .map((h) => h.trim())
    .filter(Boolean)
  if (hosts.length === 0) return null
  return hosts.map((host) => ({
    host,
    tls_mode: 'auto',
    access: 'public',
  }))
}
