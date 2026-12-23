import { CatalogCard, CatalogFields, CatalogLinks, CatalogSetup } from '@hoplet/ui/catalog-card'
import { CatalogMark } from '@hoplet/ui/marks'
import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import { Link, createFileRoute, useNavigate } from '@tanstack/react-router'
import { Box, Search, X } from 'lucide-react'
import { useDeferredValue, useEffect, useMemo, useRef, useState, type FormEvent } from 'react'
import { toast } from '@hoplet/ui/toast'
import { api, unwrap, type Schemas } from '@/api/client'
import { meQuery, projectsQuery } from '@/api/queries'
import { AdoptContainerDialog } from '@/components/app/adopt-container-dialog'
import { EmptyState } from '@/components/app/state'
import { ConfirmDialog } from '@hoplet/ui/confirm-dialog'
import { Button } from '@/components/ui/button'
import { Spinner } from '@/components/ui/spinner'
import {
  CATALOG,
  CATALOG_CATEGORIES,
  catalogGridColsClass,
  prepareCatalogApp,
  type CatalogCategory,
  type CatalogTemplate,
} from '@/lib/catalog'
import { hasRole } from '@/lib/nav'
import { Page } from '@hoplet/ui/app/page'
import { Banner, BannerActions, BannerDescription, BannerTitle } from '@hoplet/ui/banner'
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
import { KeyReveal } from '@hoplet/ui/key-reveal'
import { Select, SelectContent, SelectItem, SelectTrigger } from '@hoplet/ui/select'
import { Tabs, TabsItem } from '@hoplet/ui/tabs'

const CATEGORIES = ['all', ...CATALOG_CATEGORIES] as const
const RECENT_CATALOG_APP_KEY = 'hoplet-catalog-recent-app'

interface RecentCatalogApp {
  id: string
  name: string
  deployed: boolean
  hasSecrets: boolean
}

function readRecentCatalogApp(): RecentCatalogApp | null {
  try {
    const raw = sessionStorage.getItem(RECENT_CATALOG_APP_KEY)
    if (!raw) return null
    const parsed = JSON.parse(raw) as Partial<RecentCatalogApp>
    if (typeof parsed.id !== 'string' || typeof parsed.name !== 'string') return null
    return {
      id: parsed.id,
      name: parsed.name,
      deployed: Boolean(parsed.deployed),
      hasSecrets: Boolean(parsed.hasSecrets),
    }
  } catch {
    return null
  }
}

function writeRecentCatalogApp(app: RecentCatalogApp | null) {
  try {
    if (!app) sessionStorage.removeItem(RECENT_CATALOG_APP_KEY)
    else sessionStorage.setItem(RECENT_CATALOG_APP_KEY, JSON.stringify(app))
  } catch {
    // Ignore storage errors.
  }
}

export const Route = createFileRoute('/_app/catalog')({
  staticData: { crumb: 'Catalog' },
  validateSearch: (search: Record<string, unknown>): { project?: string } =>
    typeof search.project === 'string' ? { project: search.project } : {},
  loader: ({ context }) => {
    void context.queryClient.prefetchQuery(projectsQuery)
  },
  component: CatalogPage,
})

function CatalogPage() {
  const { data: me } = useQuery(meQuery)
  const { project: presetProject } = Route.useSearch()
  const canDeploy = me ? hasRole(me.role, 'developer') : false
  const canAdopt = me ? hasRole(me.role, 'admin') : false
  const [category, setCategory] = useState<CatalogCategory | 'all'>('all')
  const [query, setQuery] = useState('')
  const needle = useDeferredValue(query.trim().toLowerCase())
  const [picked, setPicked] = useState<CatalogTemplate | null>(null)
  const [adoptOpen, setAdoptOpen] = useState(false)
  const [recentApp, setRecentApp] = useState<RecentCatalogApp | null>(() => readRecentCatalogApp())

  const handleCreatedDismiss = (app: RecentCatalogApp) => {
    setRecentApp(app)
    writeRecentCatalogApp(app)
  }

  const categoryCounts = useMemo(
    () =>
      CATEGORIES.map((c) => ({
        id: c,
        label:
          c === 'all'
            ? `All (${CATALOG.length})`
            : `${c} (${CATALOG.filter((t) => t.category === c).length})`,
      })),
    [],
  )

  const shown = useMemo(
    () =>
      CATALOG.filter(
        (t) =>
          (category === 'all' || t.category === category) &&
          (!needle ||
            `${t.id} ${t.name} ${t.description} ${t.category} ${t.image} ${t.services ? 'compose ' + t.services.join(' ') : ''}`
              .toLowerCase()
              .includes(needle)),
      ),
    [category, needle],
  )

  const catIndex = CATEGORIES.indexOf(category)

  return (
    <Page
      title="Catalog"
      actions={
        canAdopt ? (
          <Button
            type="button"
            variant="outline"
            size="sm"
            onClick={() => setAdoptOpen(true)}
          >
            <Box className="size-3.5" />
            Adopt container
          </Button>
        ) : undefined
      }
    >
      {recentApp ? (
        <Banner status="info" size="compact">
          <BannerTitle>{recentApp.name} was created</BannerTitle>
          <BannerDescription>
            {recentApp.hasSecrets
              ? 'Generated credentials are stored encrypted under Environment, where authorized roles can reveal them.'
              : 'Open the app to check deployment progress and domains.'}
          </BannerDescription>
          <BannerActions>
            <Button
              size="sm"
              variant="outline"
              nativeButton={false}
              render={
                <Link
                  to={recentApp.deployed ? '/apps/$appId/deployments' : '/apps/$appId'}
                  params={{ appId: recentApp.id }}
                />
              }
            >
              Open {recentApp.name}
            </Button>
            {recentApp.hasSecrets ? (
              <Button
                size="sm"
                variant="outline"
                nativeButton={false}
                render={<Link to="/apps/$appId/environment" params={{ appId: recentApp.id }} />}
              >
                Environment
              </Button>
            ) : null}
            <Button
              type="button"
              variant="ghost"
              size="icon-sm"
              aria-label="Dismiss recent app notice"
              onClick={() => {
                setRecentApp(null)
                writeRecentCatalogApp(null)
              }}
            >
              <X className="size-3.5" />
            </Button>
          </BannerActions>
        </Banner>
      ) : null}

      <div className="flex flex-col gap-3 sm:flex-row sm:flex-wrap sm:items-center sm:justify-between">
        <div className="-mx-4 overflow-x-auto px-4 sm:mx-0 sm:px-0">
          <Tabs
            size="compact"
            selectedIndex={catIndex}
            onSelect={(i) => setCategory(CATEGORIES[i] ?? 'all')}
            aria-label="Category"
            className="w-fit"
          >
            {categoryCounts.map((c, i) => (
              <TabsItem key={c.id} index={i} label={c.label} />
            ))}
          </Tabs>
        </div>
        <div className="relative sm:w-64">
          <Search className="pointer-events-none absolute top-1/2 left-2.5 z-10 size-3.5 -translate-y-1/2 text-muted-foreground" />
          <Input
            type="search"
            size="compact"
            value={query}
            onChange={(e) => setQuery(e.target.value)}
            placeholder="Search apps or images"
            aria-label="Search apps"
            className="pl-8"
          />
        </div>
      </div>

      {shown.length === 0 ? (
        <EmptyState
          icon={Search}
          title="No apps match"
          action={
            <div className="flex flex-wrap items-center justify-center gap-2">
              <Button
                type="button"
                variant="outline"
                size="sm"
                onClick={() => {
                  setCategory('all')
                  setQuery('')
                }}
              >
                Clear filters
              </Button>
              <Button nativeButton={false} render={<Link to="/projects" />} size="sm" variant="ghost">
                Go to projects
              </Button>
            </div>
          }
        >
          Try another search term, or deploy any image directly from a project.
        </EmptyState>
      ) : (
        <div className={`grid gap-4 ${catalogGridColsClass(shown.length)}`}>
          {shown.map((t) => (
            <CatalogCard
              key={t.id}
              template={t}
              action={canDeploy && (
                <Button size="sm" variant="outline" onClick={() => setPicked(t)} aria-label={`Deploy ${t.name}`}>
                  Deploy
                </Button>
              )}
            />
          ))}
        </div>
      )}

      <DeployDialog
        template={picked}
        onClose={() => setPicked(null)}
        onDismissWithApp={handleCreatedDismiss}
      />
      {canAdopt ? (
        <AdoptContainerDialog
          open={adoptOpen}
          onOpenChange={setAdoptOpen}
          defaultProjectId={presetProject}
        />
      ) : null}
    </Page>
  )
}

function DeployDialog({
  template,
  onClose,
  onDismissWithApp,
}: {
  template: CatalogTemplate | null
  onClose: () => void
  onDismissWithApp: (app: RecentCatalogApp) => void
}) {
  const [holdingSecrets, setHoldingSecrets] = useState(false)
  useEffect(() => {
    if (!template) setHoldingSecrets(false)
  }, [template])

  return (
    <Dialog
      open={template !== null}
      dismissible={!holdingSecrets}
      onOpenChange={(open) => {
        if (!open && !holdingSecrets) onClose()
      }}
    >
      <DialogContent
        size="lg"
        showCloseButton={!holdingSecrets}
      >
        {template ? (
          <DeployForm
            key={template.id}
            template={template}
            onClose={onClose}
            onHoldingSecretsChange={setHoldingSecrets}
            onDismissWithApp={onDismissWithApp}
          />
        ) : null}
      </DialogContent>
    </Dialog>
  )
}

function DeployForm({
  template: t,
  onClose,
  onHoldingSecretsChange,
  onDismissWithApp,
}: {
  template: CatalogTemplate
  onClose: () => void
  onHoldingSecretsChange: (holding: boolean) => void
  onDismissWithApp: (app: RecentCatalogApp) => void
}) {
  const queryClient = useQueryClient()
  const navigate = useNavigate()
  const { data: projects = [] } = useQuery(projectsQuery)
  const { project: preset } = Route.useSearch()

  const initialProject =
    (preset && projects.some((p) => p.id === preset) ? preset : undefined) ??
    projects[0]?.id ??
    '__new__'
  const [projectId, setProjectId] = useState<string>(initialProject)
  const [projectTouched, setProjectTouched] = useState(false)
  const [newProjectName, setNewProjectName] = useState('Apps')
  const [appName, setAppName] = useState(t.id)
  const [memoryMb, setMemoryMb] = useState(t.memoryMb)
  const [varValues, setVarValues] = useState<Record<string, string>>(() => {
    const defaults: Record<string, string> = {}
    for (const v of t.variables) {
      if (v.value !== undefined) defaults[v.key] = v.value
    }
    return defaults
  })
  const [error, setError] = useState<string | null>(null)
  const [createdResult, setCreatedResult] = useState<{
    app: Schemas['App']
    deployed: boolean
    generatedSecrets: { key: string; value: string; description?: string }[]
  } | null>(null)
  const [confirmDismiss, setConfirmDismiss] = useState(false)
  const dialogPanelRef = useRef<HTMLDivElement>(null)

  useEffect(() => {
    if (!projectTouched && projectId === '__new__' && projects.length > 0) {
      const preferred = preset && projects.some((p) => p.id === preset) ? preset : projects[0].id
      setProjectId(preferred)
    }
  }, [preset, projectId, projectTouched, projects])

  // While generated credentials are displayed, intercept Escape and outside clicks
  // so users confirm dismissal instead of accidentally losing the summary.
  useEffect(() => {
    if (!createdResult || confirmDismiss) return

    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key === 'Escape') {
        event.preventDefault()
        event.stopPropagation()
        setConfirmDismiss(true)
      }
    }

    const onPointerDown = (event: PointerEvent) => {
      const target = event.target as HTMLElement | null
      if (!target) return
      const dialogEl = dialogPanelRef.current?.closest('[role="dialog"]')
      if (dialogEl && dialogEl.contains(target)) return
      if (target.closest('[role="alertdialog"]')) return
      event.preventDefault()
      event.stopPropagation()
      setConfirmDismiss(true)
    }

    window.addEventListener('keydown', onKeyDown, true)
    document.addEventListener('pointerdown', onPointerDown, true)
    return () => {
      window.removeEventListener('keydown', onKeyDown, true)
      document.removeEventListener('pointerdown', onPointerDown, true)
    }
  }, [createdResult, confirmDismiss])

  const deploy = useMutation({
    mutationFn: async () => {
      const { source, env, generatedSecrets } = prepareCatalogApp(t, varValues)
      let targetProjectId = projectId
      if (targetProjectId === '__new__') {
        const createdProj = await unwrap(
          api.POST('/api/v1/projects', {
            body: { name: newProjectName.trim() || 'Apps', description: '' },
          }),
        )
        targetProjectId = createdProj.id
      }

      const app = await unwrap(
        api.POST('/api/v1/apps', {
          body: {
            project_id: targetProjectId,
            name: appName.trim(),
            ...source,
            port: t.port,
            memory_mb: Number(memoryMb) || t.memoryMb,
            health_path: t.healthPath,
            env,
          },
        }),
      )
      const deployed = await unwrap(
        api.POST('/api/v1/apps/{id}/deploy', { params: { path: { id: app.id } } }),
      ).then(
        () => true,
        () => false,
      )
      return { app, deployed, generatedSecrets }
    },
    onSuccess: async (result) => {
      void queryClient.invalidateQueries({ queryKey: ['apps'] })
      void queryClient.invalidateQueries({ queryKey: ['projects'] })
      if (result.deployed) toast.success(`${result.app.name} created. Deploying now`)
      else toast.warning(`${result.app.name} created, but the first deploy did not start. Use Redeploy to try again.`)

      if (result.generatedSecrets.length > 0) {
        setCreatedResult(result)
        return
      }
      onClose()
      await navigate({
        to: result.deployed ? '/apps/$appId/deployments' : '/apps/$appId',
        params: { appId: result.app.id },
      })
    },
    onError: (err) => {
      setError(err instanceof Error ? err.message : String(err))
    },
  })

  // Keep the form mounted until the server responds and credentials can be shown.
  useEffect(() => {
    onHoldingSecretsChange(deploy.isPending || Boolean(createdResult))
    return () => onHoldingSecretsChange(false)
  }, [deploy.isPending, createdResult, onHoldingSecretsChange])

  function submit(e: FormEvent<HTMLFormElement>) {
    e.preventDefault()
    if (deploy.isPending || !appName.trim()) return
    setError(null)
    deploy.mutate()
  }

  // Post-create one-time secret copy callout
  if (createdResult) {
    const recentEntry: RecentCatalogApp = {
      id: createdResult.app.id,
      name: createdResult.app.name,
      deployed: createdResult.deployed,
      hasSecrets: true,
    }
    const openCreatedApp = async (tab: 'default' | 'environment' = 'default') => {
      onDismissWithApp(recentEntry)
      setConfirmDismiss(false)
      onHoldingSecretsChange(false)
      onClose()
      await navigate({
        to:
          tab === 'environment'
            ? '/apps/$appId/environment'
            : createdResult.deployed
              ? '/apps/$appId/deployments'
              : '/apps/$appId',
        params: { appId: createdResult.app.id },
      })
    }
    const confirmLeaveOnCatalog = () => {
      onDismissWithApp(recentEntry)
      setConfirmDismiss(false)
      onHoldingSecretsChange(false)
      onClose()
    }

    return (
      <div ref={dialogPanelRef} className="contents">
        <Button
          type="button"
          variant="ghost"
          size="icon-sm"
          aria-label="Close"
          onClick={() => setConfirmDismiss(true)}
          className="absolute top-3 right-3 text-muted-foreground hover:text-foreground"
        >
          <X className="size-4" />
        </Button>
        <DialogHeader className="pr-8">
          <DialogTitle>{createdResult.app.name} created</DialogTitle>
          <DialogDescription>
            Credentials are encrypted in Environment. {t.setup}
          </DialogDescription>
        </DialogHeader>
        <div className="space-y-3">
          {createdResult.generatedSecrets.map((s) => (
            <div key={s.key} className="space-y-1">
              <KeyReveal label={s.key} value={s.value} />
              {s.description ? (
                <p className="text-caption text-muted-foreground">{s.description}</p>
              ) : null}
            </div>
          ))}
        </div>
        <DialogFooter className="flex-wrap gap-2">
          <Button
            type="button"
            variant="outline"
            onClick={() => void openCreatedApp('environment')}
          >
            Open Environment
          </Button>
          <Button type="button" onClick={() => void openCreatedApp('default')}>
            Continue to {createdResult.app.name}
          </Button>
        </DialogFooter>

        <ConfirmDialog
          open={confirmDismiss}
          onOpenChange={setConfirmDismiss}
          tone="warning"
          title="Close generated credentials?"
          description={`These values are saved encrypted in ${createdResult.app.name} → Environment. Authorized users can reveal them there. Closing hides this summary and keeps a link to ${createdResult.app.name} on the Catalog page.`}
          confirmLabel="Close summary"
          cancelLabel="Keep credentials open"
          onConfirm={confirmLeaveOnCatalog}
        >
          <Button type="button" variant="outline" onClick={() => void openCreatedApp('default')}>
            Open {createdResult.app.name}
          </Button>
        </ConfirmDialog>
      </div>
    )
  }

  return (
    <form onSubmit={submit} className="contents">
      <DialogHeader>
        <DialogTitle className="flex items-center gap-2.5">
          <CatalogMark id={t.id} />
          Deploy {t.name}
        </DialogTitle>
        <DialogDescription>
          {t.description}
        </DialogDescription>
        <CatalogLinks template={t} />
        <CatalogSetup template={t} />
      </DialogHeader>
      <FieldGroup>
        {t.notice ? (
          <Banner status="warning" size="compact">
            <BannerDescription>{t.notice}</BannerDescription>
          </Banner>
        ) : null}
        {error ? (
          <Banner role="alert" status="error" contrast="high" size="compact">
            <BannerDescription>{error}</BannerDescription>
          </Banner>
        ) : null}

        <div className="grid gap-4 sm:grid-cols-2">
          <Field>
            <FieldLabel htmlFor="cat-project">Project</FieldLabel>
            <Select
              value={projectId}
              onValueChange={(next) => {
                setProjectTouched(true)
                setProjectId(next)
              }}
            >
              <SelectTrigger id="cat-project" className="w-full" />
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
            <FieldLabel htmlFor="cat-name">Name</FieldLabel>
            <Input
              id="cat-name"
              name="name"
              required
              maxLength={64}
              value={appName}
              onChange={(e) => setAppName(e.target.value)}
              autoComplete="off"
              autoFocus
              className="font-mono"
            />
          </Field>
        </div>

        {projectId === '__new__' ? (
          <Field>
            <FieldLabel htmlFor="cat-new-project">New Project Name</FieldLabel>
            <Input
              id="cat-new-project"
              required
              value={newProjectName}
              onChange={(e) => setNewProjectName(e.target.value)}
              placeholder="Apps, Homelab…"
            />
          </Field>
        ) : null}

        <div className="grid gap-4 sm:grid-cols-2">
          <Field>
            <FieldLabel htmlFor="cat-image">Container Image</FieldLabel>
            <Input
              id="cat-image"
              readOnly
              value={t.image}
              className="bg-surface/60 font-mono text-muted-foreground"
            />
          </Field>
          <Field>
            <FieldLabel htmlFor="cat-memory">{t.services?.length ? 'Memory budget (MB)' : 'Memory limit (MB)'}</FieldLabel>
            <Input
              id="cat-memory"
              readOnly={Boolean(t.services?.length)}
              type="number"
              min={64}
              max={65536}
              step={64}
              value={memoryMb}
              onChange={(e) => setMemoryMb(Number(e.target.value))}
              className="font-mono tabular-nums"
            />
          </Field>
        </div>

        <CatalogFields
          template={t}
          values={varValues}
          onChange={(key, value) => setVarValues(prev => ({ ...prev, [key]: value }))}
        />

        <dl className="grid gap-2 rounded-lg border border-border/80 bg-surface/60 p-3 text-caption">
          <div className="flex gap-2">
            <dt className="w-24 shrink-0 text-muted-foreground">Storage</dt>
            <dd className="min-w-0 font-mono text-xs leading-5 break-all">
              {t.services?.length ? 'Compose volumes' : t.volumes.length ? t.volumes.join(', ') : 'Stateless'}
            </dd>
          </div>
        </dl>
      </FieldGroup>
      <DialogFooter>
        <Button type="button" variant="outline" disabled={deploy.isPending} onClick={onClose}>
          Cancel
        </Button>
        <Button type="submit" disabled={deploy.isPending || !appName.trim()}>
          {deploy.isPending ? <Spinner /> : null}
          Deploy
        </Button>
      </DialogFooter>
    </form>
  )
}
