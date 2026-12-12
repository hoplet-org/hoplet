import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import { createFileRoute, Link, useNavigate } from '@tanstack/react-router'
import { useState, type FormEvent } from 'react'

import { api, unwrap, type Schemas } from '@/api/client'
import { appQuery, githubQuery, githubReposQuery, meQuery } from '@/api/queries'
import { CopyButton } from '@/components/app/copy-button'
import { BranchField, GithubSource } from '@/components/app/new-app-dialog'
import { Panel } from '@rig/ui/app/page'
import { normalizeSleepValue, sleepOptionsFor } from '@rig/ui/app/domain'
import { ErrorState } from '@/components/app/state'
import { Checkbox } from '@rig/ui/checkbox'
import { Field, FieldDescription, FieldGroup, FieldLabel } from '@rig/ui/field'
import { Input } from '@rig/ui/input'
import { Select, SelectContent, SelectItem, SelectTrigger } from '@rig/ui/select'
import { Switch } from '@rig/ui/switch'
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
import { keepComboboxEnter } from '@/lib/forms'
import { hasRole } from '@/lib/nav'
import { cn } from '@rig/ui/lib/utils'

type App = Schemas['App']
type BuildType = Schemas['BuildType']

const BUILD_TYPE_OPTIONS: { id: BuildType; title: string; hint: string }[] = [
  { id: 'auto', title: 'Auto-detect', hint: 'Dockerfile if present, else Railpack.' },
  { id: 'dockerfile', title: 'Dockerfile', hint: 'Build from a Dockerfile path.' },
  { id: 'compose', title: 'Docker Compose', hint: 'Multi-service compose stack.' },
  { id: 'railpack', title: 'Railpack', hint: 'Zero-config buildpacks.' },
  { id: 'spa', title: 'Static / SPA', hint: 'Serve static bundle via Caddy.' },
]

export const Route = createFileRoute('/_app/apps/$appId/settings')({
  staticData: { crumb: 'Settings' },
  component: AppSettings,
})

function AppSettings() {
  const { appId } = Route.useParams()
  const app = useQuery(appQuery(appId))
  const { data: me } = useQuery(meQuery)
  const canEdit = me ? hasRole(me.role, 'developer') : false
  const canDelete = me ? hasRole(me.role, 'admin') : false

  if (app.isPending) {
    return (
      <Panel title="General">
        <div className="space-y-3">
          {Array.from({ length: 4 }, (_, i) => (
            <Skeleton key={i} className="h-9" />
          ))}
        </div>
      </Panel>
    )
  }
  if (app.isError) return <ErrorState error={app.error} onRetry={() => void app.refetch()} />

  const current = app.data
  const formKey = JSON.stringify([
    current.name,
    current.build_type,
    current.image,
    current.git_url,
    current.git_branch,
    current.dockerfile_path,
    current.compose_path,
    current.compose_service,
    current.build_cmd,
    current.start_cmd,
    current.release_cmd,
    current.static_site,
    current.port,
    current.health_path,
    current.memory_mb,
    current.cpu_millis,
    current.sleep_after_secs,
    current.volumes,
  ])

  return (
    <div className="flex flex-col gap-6">
      <GeneralPanel key={formKey} app={current} canEdit={canEdit} />
      {current.source_kind === 'git' && <PushPanel app={current} canEdit={canEdit} />}
      {canEdit ? <WebhookPanel app={current} /> : null}
      {canDelete ? <DeletePanel app={current} /> : null}
    </div>
  )
}

function PushPanel({ app, canEdit }: { app: App; canEdit: boolean }) {
  const queryClient = useQueryClient()
  const toggle = useMutation({
    mutationFn: (auto_deploy: boolean) =>
      unwrap(api.PATCH('/api/v1/apps/{id}', { params: { path: { id: app.id } }, body: { auto_deploy } })),
    meta: { success: 'Saved' },
    onSuccess: () => queryClient.invalidateQueries({ queryKey: ['apps', app.id] }),
  })
  const on = toggle.isPending ? Boolean(toggle.variables) : app.auto_deploy

  return (
    <Panel title="Deploy on push">
      <div className="flex items-center justify-between gap-4">
        <div className="space-y-0.5 text-[13px]">
          <div className="font-medium text-foreground">
            Auto-deploy commits on <code className="font-mono text-xs">{app.git_branch || 'default branch'}</code>
          </div>
          <div className="text-[12.5px] text-muted-foreground">
            Uses the{' '}
            <Link to="/settings/github" className="text-foreground underline underline-offset-4">
              GitHub App
            </Link>{' '}
            webhook, with branch polling fallback.
          </div>
        </div>
        <Switch
          checked={on}
          disabled={!canEdit || toggle.isPending}
          onToggle={() => toggle.mutate(!on)}
          aria-label="Deploy on push"
        />
      </div>
    </Panel>
  )
}

function GeneralPanel({ app, canEdit }: { app: App; canEdit: boolean }) {
  const queryClient = useQueryClient()
  const [dirty, setDirty] = useState(false)
  const [buildType, setBuildType] = useState<BuildType>(app.build_type ?? 'auto')
  const [spaFallback, setSpaFallback] = useState<boolean>(app.static_site?.spa ?? true)
  const [sleepSecs, setSleepSecs] = useState<string>(normalizeSleepValue(app.sleep_after_secs))

  const save = useMutation({
    mutationFn: (body: Schemas['UpdateAppRequest']) =>
      unwrap(api.PATCH('/api/v1/apps/{id}', { params: { path: { id: app.id } }, body })),
    meta: { success: 'Settings saved' },
    onSuccess: () => {
      setDirty(false)
      return queryClient.invalidateQueries({ queryKey: ['apps', app.id] })
    },
  })

  function submit(e: FormEvent<HTMLFormElement>) {
    e.preventDefault()
    if (!canEdit) return
    const form = new FormData(e.currentTarget)
    const text = (name: string) => String(form.get(name) ?? '').trim()
    const isSpa = app.source_kind !== 'image' && buildType === 'spa'
    const isCompose = app.source_kind !== 'image' && buildType === 'compose'

    const body: Schemas['UpdateAppRequest'] = {
      name: text('name'),
      port: isSpa ? 80 : Number(text('port')) || app.port,
      health_path: isSpa ? '' : text('health_path'),
      memory_mb: isSpa ? undefined : Math.round(Number(text('memory_mb') || 0)),
      cpu_millis: isSpa ? undefined : Math.round(Number(text('cpu') || 0) * 1000),
      sleep_after_secs: isSpa || isCompose ? undefined : Number(sleepSecs) || 0,
      volumes: isSpa || isCompose ? undefined : text('volumes').split(/[\s,]+/).filter(Boolean),
    }
    if (app.source_kind === 'image') {
      body.image = text('image')
      body.start_cmd = text('start_cmd')
      body.release_cmd = text('release_cmd')
    } else {
      body.build_type = buildType
      body.service_kind = isSpa ? 'static' : 'server'
      if (app.source_kind === 'git') {
        body.git_url = text('git_url')
        body.git_branch = text('git_branch')
      }
      if (buildType === 'dockerfile' || buildType === 'auto') {
        body.dockerfile_path = text('dockerfile_path') || 'Dockerfile'
      }
      if (buildType === 'dockerfile') {
        body.start_cmd = text('start_cmd')
        body.release_cmd = text('release_cmd')
      }
      if (buildType === 'compose') {
        body.compose_path = text('compose_path') || 'docker-compose.yml'
        body.compose_service = text('compose_service')
      }
      if (buildType === 'spa') {
        body.build_cmd = text('build_cmd')
        body.static_site = {
          output: text('static_output') || 'dist',
          spa: spaFallback,
          headers: app.static_site?.headers,
          redirects: app.static_site?.redirects,
        }
      }
      if (buildType === 'railpack' || buildType === 'auto') {
        body.build_cmd = text('build_cmd')
        body.start_cmd = text('start_cmd')
        body.release_cmd = text('release_cmd')
      }
    }
    save.mutate(body)
  }

  const isSpa = app.source_kind !== 'image' && buildType === 'spa'
  const isCompose = app.source_kind !== 'image' && buildType === 'compose'

  return (
    <Panel title="General" description="Applied on the next deploy.">
      <form onSubmit={submit} onChange={() => setDirty(true)} onKeyDown={keepComboboxEnter}>
        <fieldset disabled={!canEdit} className="min-w-0">
          <FieldGroup>
            <Field>
              <FieldLabel htmlFor="app-name">Name</FieldLabel>
              <Input id="app-name" name="name" defaultValue={app.name} required maxLength={64} autoComplete="off" />
            </Field>

            {app.source_kind === 'image' ? (
              <>
                <Field>
                  <FieldLabel htmlFor="app-image">Image</FieldLabel>
                  <Input
                    id="app-image"
                    name="image"
                    className="font-mono"
                    defaultValue={app.image ?? ''}
                    required
                    placeholder="ghcr.io/myorg/web:latest"
                    autoCapitalize="none"
                    autoComplete="off"
                    spellCheck={false}
                  />
                </Field>
                <div className="grid gap-5 sm:grid-cols-2">
                  <Field>
                    <FieldLabel htmlFor="app-img-start-cmd">Start command</FieldLabel>
                    <Input
                      id="app-img-start-cmd"
                      name="start_cmd"
                      className="font-mono"
                      defaultValue={app.start_cmd ?? ''}
                      placeholder="(image default)"
                      autoCapitalize="none"
                      autoComplete="off"
                      spellCheck={false}
                    />
                  </Field>
                  <Field>
                    <FieldLabel htmlFor="app-img-release-cmd">Release command</FieldLabel>
                    <Input
                      id="app-img-release-cmd"
                      name="release_cmd"
                      className="font-mono"
                      defaultValue={app.release_cmd ?? ''}
                      placeholder="(optional, runs before traffic switch)"
                      autoCapitalize="none"
                      autoComplete="off"
                      spellCheck={false}
                    />
                  </Field>
                </div>
              </>
            ) : (
              <>
                {app.source_kind === 'git' ? <SourceField app={app} canEdit={canEdit} onDirty={() => setDirty(true)} /> : null}

                <Field>
                  <FieldLabel>Build type</FieldLabel>
                  <div role="radiogroup" aria-label="Build type" className="grid gap-2 sm:grid-cols-2">
                    {BUILD_TYPE_OPTIONS.map((opt, idx) => {
                      const selected = buildType === opt.id
                      return (
                        <button
                          key={opt.id}
                          type="button"
                          role="radio"
                          aria-checked={selected}
                          onClick={() => {
                            setBuildType(opt.id)
                            setDirty(true)
                          }}
                          className={cn(
                            'flex items-start gap-2.5 rounded-lg p-3 text-left outline-none transition-[box-shadow,background-color] duration-150',
                            'shadow-[0_0_0_1px_var(--border)] hover:bg-hover focus-visible:ring-1 focus-visible:ring-[color:var(--focus-ring)]',
                            idx === 0 && 'sm:col-span-2',
                            selected && 'bg-tint shadow-[0_0_0_1.5px_var(--foreground)]',
                          )}
                        >
                          <span
                            aria-hidden="true"
                            className={cn(
                              'mt-0.5 grid size-3.5 shrink-0 place-items-center rounded-full shadow-[0_0_0_1.5px_var(--border)]',
                              selected && 'shadow-[0_0_0_1.5px_var(--foreground)]',
                            )}
                          >
                            {selected ? <span className="size-1.5 rounded-full bg-foreground" /> : null}
                          </span>
                          <span>
                            <span className="block text-[13px] font-medium">{opt.title}</span>
                            <span className="mt-0.5 block text-[12px] leading-snug text-muted-foreground">{opt.hint}</span>
                          </span>
                        </button>
                      )
                    })}
                  </div>
                </Field>

                {buildType === 'dockerfile' || buildType === 'auto' ? (
                  <Field>
                    <FieldLabel htmlFor="app-dockerfile">Dockerfile path</FieldLabel>
                    <Input
                      id="app-dockerfile"
                      name="dockerfile_path"
                      className="font-mono"
                      defaultValue={app.dockerfile_path}
                      required={buildType === 'dockerfile'}
                      placeholder="Dockerfile"
                      autoCapitalize="none"
                      autoComplete="off"
                      spellCheck={false}
                    />
                  </Field>
                ) : null}

                {isCompose ? (
                  <div className="grid gap-5 sm:grid-cols-2">
                    <Field>
                      <FieldLabel htmlFor="app-compose-path">Compose file path</FieldLabel>
                      <Input
                        id="app-compose-path"
                        name="compose_path"
                        className="font-mono"
                        defaultValue={app.compose_path || 'docker-compose.yml'}
                        required
                        placeholder="docker-compose.yml"
                        autoCapitalize="none"
                        autoComplete="off"
                        spellCheck={false}
                      />
                    </Field>
                    <Field>
                      <FieldLabel htmlFor="app-compose-service">Ingress service</FieldLabel>
                      <Input
                        id="app-compose-service"
                        name="compose_service"
                        className="font-mono"
                        defaultValue={app.compose_service ?? ''}
                        placeholder="Auto-detect (e.g. web, api)"
                        autoCapitalize="none"
                        autoComplete="off"
                        spellCheck={false}
                      />
                      <FieldDescription>Leave empty to auto-detect from the compose file.</FieldDescription>
                    </Field>
                  </div>
                ) : null}

                {isSpa ? (
                  <>
                    <div className="grid gap-5 sm:grid-cols-2">
                      <Field>
                        <FieldLabel htmlFor="app-spa-build-cmd">Build command</FieldLabel>
                        <Input
                          id="app-spa-build-cmd"
                          name="build_cmd"
                          className="font-mono"
                          defaultValue={app.build_cmd ?? ''}
                          placeholder="npm run build"
                          autoCapitalize="none"
                          autoComplete="off"
                          spellCheck={false}
                        />
                      </Field>
                      <Field>
                        <FieldLabel htmlFor="app-spa-output">Output directory</FieldLabel>
                        <Input
                          id="app-spa-output"
                          name="static_output"
                          className="font-mono"
                          defaultValue={app.static_site?.output ?? 'dist'}
                          required
                          placeholder="dist"
                          autoCapitalize="none"
                          autoComplete="off"
                          spellCheck={false}
                        />
                      </Field>
                    </div>
                    <label className="flex cursor-pointer items-start gap-3 rounded-lg border border-border/80 bg-surface/40 px-3 py-2.5 text-[13px] select-none">
                      <Checkbox
                        className="mt-0.5"
                        checked={spaFallback}
                        onCheckedChange={(v) => {
                          setSpaFallback(v === true)
                          setDirty(true)
                        }}
                        aria-label="SPA fallback routing"
                      />
                      <span className="min-w-0">
                        <span className="block font-medium">SPA fallback routing</span>
                        <span className="block text-[12px] text-muted-foreground">
                          Rewrite unknown paths to <code className="font-mono">/index.html</code>.
                        </span>
                      </span>
                    </label>
                  </>
                ) : null}

                {buildType === 'dockerfile' ? (
                  <div className="grid gap-5 sm:grid-cols-2">
                    <Field>
                      <FieldLabel htmlFor="app-df-start-cmd">Start command</FieldLabel>
                      <Input
                        id="app-df-start-cmd"
                        name="start_cmd"
                        className="font-mono"
                        defaultValue={app.start_cmd ?? ''}
                        placeholder="(Dockerfile CMD)"
                        autoCapitalize="none"
                        autoComplete="off"
                        spellCheck={false}
                      />
                    </Field>
                    <Field>
                      <FieldLabel htmlFor="app-df-release-cmd">Release command</FieldLabel>
                      <Input
                        id="app-df-release-cmd"
                        name="release_cmd"
                        className="font-mono"
                        defaultValue={app.release_cmd ?? ''}
                        placeholder="(optional, runs before traffic switch)"
                        autoCapitalize="none"
                        autoComplete="off"
                        spellCheck={false}
                      />
                    </Field>
                  </div>
                ) : null}

                {buildType === 'railpack' || buildType === 'auto' ? (
                  <div className="grid gap-5 sm:grid-cols-3">
                    <Field>
                      <FieldLabel htmlFor="app-build-cmd">Build command</FieldLabel>
                      <Input
                        id="app-build-cmd"
                        name="build_cmd"
                        className="font-mono"
                        defaultValue={app.build_cmd ?? ''}
                        placeholder="(auto)"
                        autoCapitalize="none"
                        autoComplete="off"
                        spellCheck={false}
                      />
                    </Field>
                    <Field>
                      <FieldLabel htmlFor="app-start-cmd">Start command</FieldLabel>
                      <Input
                        id="app-start-cmd"
                        name="start_cmd"
                        className="font-mono"
                        defaultValue={app.start_cmd ?? ''}
                        placeholder="(auto)"
                        autoCapitalize="none"
                        autoComplete="off"
                        spellCheck={false}
                      />
                    </Field>
                    <Field>
                      <FieldLabel htmlFor="app-release-cmd">Release command</FieldLabel>
                      <Input
                        id="app-release-cmd"
                        name="release_cmd"
                        className="font-mono"
                        defaultValue={app.release_cmd ?? ''}
                        placeholder="(optional)"
                        autoCapitalize="none"
                        autoComplete="off"
                        spellCheck={false}
                      />
                    </Field>
                  </div>
                ) : null}
              </>
            )}

            {!isSpa ? (
              <>
                <div className="grid gap-5 sm:grid-cols-2">
                  <Field>
                    <FieldLabel htmlFor="app-port">
                      {isCompose ? 'Ingress service port' : 'Container port'}
                    </FieldLabel>
                    <Input
                      id="app-port"
                      name="port"
                      type="number"
                      inputMode="numeric"
                      min={1}
                      max={65535}
                      step={1}
                      defaultValue={app.port}
                      required
                    />
                  </Field>
                  <Field>
                    <FieldLabel htmlFor="app-health">Health check path</FieldLabel>
                    <Input
                      id="app-health"
                      name="health_path"
                      className="font-mono"
                      defaultValue={app.health_path ?? ''}
                      placeholder="/healthz"
                      autoCapitalize="none"
                      autoComplete="off"
                      spellCheck={false}
                    />
                    <FieldDescription>Leave empty to check the open port.</FieldDescription>
                  </Field>
                </div>

                {!isCompose ? (
                  <>
                    <div className="grid gap-5 sm:grid-cols-2">
                      <Field>
                        <FieldLabel htmlFor="app-memory">Memory limit (MB)</FieldLabel>
                        <Input
                          id="app-memory"
                          name="memory_mb"
                          type="number"
                          inputMode="numeric"
                          min={0}
                          step={1}
                          defaultValue={app.memory_mb ?? ''}
                          placeholder="512"
                        />
                        <FieldDescription>Defaults to 512 MB when empty.</FieldDescription>
                      </Field>
                      <Field>
                        <FieldLabel htmlFor="app-cpu">CPU limit (cores)</FieldLabel>
                        <Input
                          id="app-cpu"
                          name="cpu"
                          type="number"
                          inputMode="decimal"
                          min={0}
                          step="any"
                          defaultValue={app.cpu_millis ? app.cpu_millis / 1000 : ''}
                          placeholder="Unlimited"
                        />
                        <FieldDescription>E.g. 0.5 for half a core.</FieldDescription>
                      </Field>
                    </div>
                    <Field>
                      <FieldLabel htmlFor="app-volumes">Persistent paths</FieldLabel>
                      <Input
                        id="app-volumes"
                        name="volumes"
                        className="font-mono"
                        defaultValue={app.volumes.join(', ')}
                        placeholder="/data, /uploads"
                        autoCapitalize="none"
                        autoComplete="off"
                        spellCheck={false}
                      />
                      <FieldDescription>
                        Comma-separated absolute mount paths preserved across deploys. Apps with persistent paths stop briefly during swaps.
                      </FieldDescription>
                    </Field>
                    <div className="flex flex-wrap items-center justify-between gap-4 rounded-lg border border-border/80 bg-surface/40 px-3.5 py-3">
                      <div className="min-w-0">
                        <div className="text-[13px] font-medium text-foreground">Idle sleep</div>
                        <div className="text-[12px] text-muted-foreground">
                          Stops container after inactivity; wakes on the next HTTP request.
                        </div>
                      </div>
                      <Select
                        value={sleepSecs}
                        onValueChange={(v) => {
                          setSleepSecs(v)
                          setDirty(true)
                        }}
                      >
                        <SelectTrigger aria-label="Idle sleep" className="w-40" />
                        <SelectContent>
                          {sleepOptionsFor(sleepSecs).map((opt, idx) => (
                            <SelectItem key={opt.value} index={idx} value={opt.value}>
                              {opt.label}
                            </SelectItem>
                          ))}
                        </SelectContent>
                      </Select>
                    </div>
                  </>
                ) : null}
              </>
            ) : null}
          </FieldGroup>

          {canEdit ? (
            <div className="mt-5 flex items-center justify-end gap-3 border-t border-border/70 pt-4">
              {dirty ? <span className="text-[12.5px] text-muted-foreground">Unsaved changes</span> : null}
              <Button type="submit" disabled={!dirty || save.isPending}>
                {save.isPending ? <Spinner data-icon="inline-start" /> : null}
                Save changes
              </Button>
            </div>
          ) : (
            <p className="mt-5 text-[12.5px] text-muted-foreground">
              Developer role or higher required to edit settings.
            </p>
          )}
        </fieldset>
      </form>
    </Panel>
  )
}

function DeletePanel({ app }: { app: App }) {
  const [open, setOpen] = useState(false)
  const isSpa = app.build_type === 'spa' || app.service_kind === 'static'

  return (
    <Panel title="Danger zone" tone="danger">
      <div className="flex flex-wrap items-center justify-between gap-x-6 gap-y-3">
        <p className="max-w-[55ch] text-[13px] text-muted-foreground">
          {isSpa
            ? 'Permanently deletes this app, its static releases, deployments, variables, and domains.'
            : 'Permanently deletes this app, its containers, volumes, deployments, variables, and domains.'}
        </p>
        <Button variant="destructive" onClick={() => setOpen(true)}>
          Delete app
        </Button>
      </div>
      <DeleteAppDialog app={app} open={open} onOpenChange={setOpen} />
    </Panel>
  )
}

function DeleteAppDialog({
  app,
  open,
  onOpenChange,
}: {
  app: App
  open: boolean
  onOpenChange: (open: boolean) => void
}) {
  const queryClient = useQueryClient()
  const navigate = useNavigate()
  const [typed, setTyped] = useState('')

  const close = (next: boolean) => {
    if (!next) setTyped('')
    onOpenChange(next)
  }

  const remove = useMutation({
    mutationFn: () => unwrap(api.DELETE('/api/v1/apps/{id}', { params: { path: { id: app.id } } })),
    meta: { success: 'App deleted' },
    onSuccess: async () => {
      queryClient.setQueryData<Schemas['App'][]>(['apps'], (list) => list?.filter((a) => a.id !== app.id))
      void queryClient.invalidateQueries({ queryKey: ['projects'] })
      await navigate({ to: '/projects/$projectId', params: { projectId: app.project_id } })
      queryClient.removeQueries({ queryKey: ['apps', app.id] })
      void queryClient.invalidateQueries({ queryKey: ['apps'], exact: true })
    },
  })

  const isSpa = app.build_type === 'spa' || app.service_kind === 'static'

  return (
    <AlertDialog open={open} onOpenChange={close}>
      <AlertDialogContent>
        <AlertDialogHeader>
          <AlertDialogTitle>Delete “{app.name}”?</AlertDialogTitle>
          <AlertDialogDescription>
            {isSpa
              ? 'Static releases, deployments, variables, and domains will be permanently removed.'
              : 'Containers, volumes, deployments, variables, and domains will be permanently removed.'}
          </AlertDialogDescription>
        </AlertDialogHeader>
        <Field>
          <FieldLabel htmlFor="app-delete-confirm">Type {app.name} to confirm</FieldLabel>
          <Input
            id="app-delete-confirm"
            value={typed}
            onChange={(e) => setTyped(e.target.value)}
            autoComplete="off"
            spellCheck={false}
          />
        </Field>
        <AlertDialogFooter>
          <AlertDialogCancel>Keep app</AlertDialogCancel>
          <AlertDialogAction
            variant="destructive"
            disabled={remove.isPending || typed !== app.name}
            onClick={(e) => {
              e.preventDefault()
              remove.mutate()
            }}
          >
            {remove.isPending ? <Spinner data-icon="inline-start" /> : null}
            Delete app
          </AlertDialogAction>
        </AlertDialogFooter>
      </AlertDialogContent>
    </AlertDialog>
  )
}

function WebhookPanel({ app }: { app: Schemas['App'] }) {
  const [hook, setHook] = useState<Schemas['AppWebhook'] | null>(null)
  const [confirmRotate, setConfirmRotate] = useState(false)
  const reveal = useMutation({
    mutationFn: () => unwrap(api.GET('/api/v1/apps/{id}/webhook', { params: { path: { id: app.id } } })),
    onSuccess: setHook,
  })
  const rotate = useMutation({
    mutationFn: () => unwrap(api.POST('/api/v1/apps/{id}/webhook/rotate', { params: { path: { id: app.id } } })),
    onSuccess: (next) => {
      setHook(next)
      setConfirmRotate(false)
    },
    meta: { success: 'New webhook secret created. Update it wherever the old one is used' },
  })
  const url = hook ? `${window.location.origin}${hook.path}` : null
  const busy = reveal.isPending || rotate.isPending

  return (
    <Panel
      title="Deploy webhook"
      description={
        app.source_kind === 'git'
          ? `Trigger a deploy from GitHub, GitLab, or CI for ${app.git_branch ?? 'the default branch'}.`
          : 'Trigger a redeploy from CI after pushing a new image.'
      }
    >
      {hook && url ? (
        <dl className="grid gap-4 text-[13px]">
          <div className="grid gap-1.5">
            <dt className="text-[12.5px] font-medium text-muted-foreground">Payload URL</dt>
            <dd className="flex min-w-0 items-center gap-1 rounded-lg border border-border/80 bg-surface/60 py-1 pr-1 pl-3">
              <code className="min-w-0 flex-1 truncate font-mono text-xs">{url}</code>
              <CopyButton value={url} label="Copy URL" />
            </dd>
          </div>
          <div className="grid gap-1.5">
            <dt className="text-[12.5px] font-medium text-muted-foreground">Secret</dt>
            <dd className="flex min-w-0 items-center gap-1 rounded-lg border border-border/80 bg-surface/60 py-1 pr-1 pl-3">
              <code className="min-w-0 flex-1 truncate font-mono text-xs">{hook.secret}</code>
              <CopyButton value={hook.secret} label="Copy secret" />
            </dd>
          </div>
          <p className="text-[12.5px] text-muted-foreground">
            Send <code className="font-mono">application/json</code> signed with{' '}
            <code className="font-mono">X-Hub-Signature-256</code>, <code className="font-mono">X-Gitlab-Token</code>, or{' '}
            <code className="font-mono">X-Rig-Signature: sha256=&lt;hex&gt;</code>.
          </p>
          <div>
            <Button variant="outline" size="sm" disabled={busy} onClick={() => setConfirmRotate(true)}>
              {rotate.isPending ? <Spinner /> : null}
              Rotate secret
            </Button>
          </div>
        </dl>
      ) : (
        <Button variant="outline" size="sm" disabled={busy} onClick={() => reveal.mutate()}>
          {reveal.isPending ? <Spinner /> : null}
          Show webhook
        </Button>
      )}
      <AlertDialog open={confirmRotate} onOpenChange={setConfirmRotate}>
        <AlertDialogContent>
          <AlertDialogHeader>
            <AlertDialogTitle>Rotate webhook secret?</AlertDialogTitle>
            <AlertDialogDescription>
              The current secret stops working immediately. Any GitHub, GitLab, or CI webhook still using it will fail with 401 until updated.
            </AlertDialogDescription>
          </AlertDialogHeader>
          <AlertDialogFooter>
            <AlertDialogCancel>Keep current secret</AlertDialogCancel>
            <AlertDialogAction
              variant="destructive"
              disabled={rotate.isPending}
              onClick={(e) => {
                e.preventDefault()
                rotate.mutate()
              }}
            >
              {rotate.isPending ? <Spinner data-icon="inline-start" /> : null}
              Rotate secret
            </AlertDialogAction>
          </AlertDialogFooter>
        </AlertDialogContent>
      </AlertDialog>
    </Panel>
  )
}

function SourceField({ app, canEdit, onDirty }: { app: App; canEdit: boolean; onDirty: () => void }) {
  const status = useQuery(githubQuery)
  const repos = useQuery({ ...githubReposQuery, enabled: canEdit && Boolean(status.data?.app) })
  const [url, setUrl] = useState(app.git_url ?? '')
  const [branch, setBranch] = useState(app.git_branch ?? '')
  const [typed, setTyped] = useState(false)
  const norm = (u: string) => u.trim().replace(/\.git$/, '').toLowerCase()
  const match = repos.data?.find((r) => norm(r.clone_url) === norm(url)) ?? null
  const picker = canEdit && !typed && Boolean(status.data?.app) && repos.isSuccess && (match !== null || !url.trim())

  if (picker) {
    return (
      <>
        <input type="hidden" name="git_url" value={url} />
        <GithubSource
          repo={match}
          onRepo={(r) => {
            setUrl(r?.clone_url ?? '')
            setBranch(r?.default_branch ?? '')
            onDirty()
          }}
          onUseGitUrl={() => setTyped(true)}
        />
        <BranchField
          id="app-git-branch"
          name="git_branch"
          repo={match}
          github
          value={branch}
          onChange={(b) => {
            setBranch(b)
            onDirty()
          }}
        />
      </>
    )
  }
  return (
    <>
      <Field>
        <FieldLabel htmlFor="app-git-url">Git URL</FieldLabel>
        <Input
          id="app-git-url"
          name="git_url"
          className="font-mono"
          value={url}
          onChange={(e) => {
            setUrl(e.target.value)
            onDirty()
          }}
          required
          placeholder="https://github.com/myorg/web.git"
          autoCapitalize="none"
          autoComplete="off"
          spellCheck={false}
        />
      </Field>
      <BranchField
        id="app-git-branch"
        name="git_branch"
        repo={null}
        github={false}
        value={branch}
        onChange={(b) => {
          setBranch(b)
          onDirty()
        }}
      />
    </>
  )
}
