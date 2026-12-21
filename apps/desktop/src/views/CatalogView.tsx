import {
  Box,
  ExternalLink,
  HardDrive,
  KeyRound,
  LayoutGrid,
  Rocket,
  Sparkles,
} from 'lucide-react'
import { useDeferredValue, useEffect, useMemo, useState, type FormEvent } from 'react'
import { toast } from 'sonner'
import { Page } from '@rig/ui/app/page'
import { EmptyState } from '@rig/ui/app/state'
import { Badge } from '@rig/ui/badge'
import { Banner, BannerDescription } from '@rig/ui/banner'
import { Button } from '@rig/ui/button'
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from '@rig/ui/dialog'
import { Field, FieldDescription, FieldLabel } from '@rig/ui/field'
import { Input } from '@rig/ui/input'
import { InputCopy } from '@rig/ui/input-copy'
import { PasswordInput } from '@rig/ui/password-input'
import { Select, SelectContent, SelectItem, SelectTrigger } from '@rig/ui/select'
import { Tabs, TabsItem } from '@rig/ui/tabs'
import { AdoptContainerDialog } from '../modals/AdoptContainerDialog'
import { SearchInput } from '../components/SearchInput'
import {
  CATALOG,
  CATALOG_CATEGORIES,
  catalogGridColsClass,
  catalogMonogram,
  generateSecret,
  type CatalogCategory,
  type CatalogTemplate,
} from '@/lib/catalog'
import { desktopApi } from '@/lib/ipc'
import type { App, Project, SetEnvVarRequest } from '@/lib/types'

interface CatalogViewProps {
  serverId: string
  projects: Project[]
  canDeploy: boolean
  canAdopt?: boolean
  onDeployed: (app: App) => void
}

export function CatalogView({
  serverId,
  projects,
  canDeploy,
  canAdopt = false,
  onDeployed,
}: CatalogViewProps) {
  const [category, setCategory] = useState<'All' | CatalogCategory>('All')
  const [search, setSearch] = useState('')
  const deferredSearch = useDeferredValue(search)
  const [selected, setSelected] = useState<CatalogTemplate | null>(null)
  const [adoptOpen, setAdoptOpen] = useState(false)

  const categories = useMemo(
    () => [
      { id: 'All' as const, label: `All (${CATALOG.length})` },
      ...CATALOG_CATEGORIES.map((c) => ({
        id: c,
        label: `${c} (${CATALOG.filter((t) => t.category === c).length})`,
      })),
    ],
    [],
  )
  const categoryIdx = Math.max(
    0,
    categories.findIndex((c) => c.id === category),
  )

  const filtered = useMemo(() => {
    const q = deferredSearch.trim().toLowerCase()
    return CATALOG.filter((t) => {
      if (category !== 'All' && t.category !== category) return false
      if (!q) return true
      return (
        t.name.toLowerCase().includes(q) ||
        t.description.toLowerCase().includes(q) ||
        t.category.toLowerCase().includes(q) ||
        t.image.toLowerCase().includes(q)
      )
    })
  }, [category, deferredSearch])

  return (
    <Page
      title="Catalog"
      actions={
        canAdopt ? (
          <Button
            type="button"
            variant="secondary"
            size="compact"
            leadingIcon={Box}
            onClick={() => setAdoptOpen(true)}
          >
            Adopt container
          </Button>
        ) : undefined
      }
    >
      <div className="flex flex-wrap items-center justify-between gap-3 border-b border-border/80 pb-3">
        <div className="min-w-0 max-w-full overflow-x-auto scrollbar-hide">
          <Tabs
            size="compact"
            aria-label="Category"
            selectedIndex={categoryIdx}
            onSelect={(idx) => setCategory(categories[idx]?.id ?? 'All')}
          >
            {categories.map((c, idx) => (
              <TabsItem key={c.id} index={idx} label={c.label} />
            ))}
          </Tabs>
        </div>

        <SearchInput
          value={search}
          onChange={setSearch}
          placeholder="Search templates…"
          className="w-full sm:w-64"
        />
      </div>

      {filtered.length === 0 ? (
        <EmptyState
          icon={LayoutGrid}
          title="No matching templates"
          action={
            <Button
              type="button"
              variant="tertiary"
              onClick={() => {
                setCategory('All')
                setSearch('')
              }}
            >
              Clear filters
            </Button>
          }
        >
          Try another search term or switch back to all categories.
        </EmptyState>
      ) : (
        <div className={`grid gap-3.5 ${catalogGridColsClass(filtered.length)}`}>
          {filtered.map((tpl) => {
            const generatedCount = tpl.variables.filter((v) => v.generate === 'password').length
            return (
              <article
                key={tpl.id}
                className="flex flex-col rounded-xl bg-card shadow-[var(--shadow-2)] transition-colors duration-100 hover:bg-surface-2"
              >
                <div className="flex items-start justify-between gap-3 px-4 pt-4 pb-2.5">
                  <div className="flex min-w-0 items-center gap-3">
                    <span className="flex size-9 shrink-0 items-center justify-center rounded-lg border border-border/80 bg-surface font-mono text-[12px] font-semibold text-foreground">
                      {catalogMonogram(tpl.name)}
                    </span>
                    <div className="min-w-0">
                      <h2 className="truncate text-[14.5px] font-semibold text-foreground">
                        {tpl.name}
                      </h2>
                      <div className="text-[12px] text-muted-foreground">{tpl.category}</div>
                    </div>
                  </div>
                  <Button
                    type="button"
                    variant="ghost"
                    size="icon-compact"
                    aria-label={`Open ${tpl.name} website`}
                    title={tpl.website}
                    onClick={() => void desktopApi.openExternalUrl(tpl.website)}
                  >
                    <ExternalLink />
                  </Button>
                </div>

                <div className="flex-1 space-y-3 px-4 pb-3.5">
                  <p className="line-clamp-2 text-[13px] leading-relaxed text-muted-foreground">
                    {tpl.description}
                  </p>
                  <div className="flex flex-wrap items-center gap-1.5">
                    <Badge variant="solid" color="gray" size="compact" className="font-mono tabular-nums">
                      {tpl.memoryMb} MB
                    </Badge>
                    {tpl.volumes.length > 0 ? (
                      <Badge variant="solid" color="emerald" size="compact" icon={HardDrive}>
                        {tpl.volumes.length} {tpl.volumes.length === 1 ? 'volume' : 'volumes'}
                      </Badge>
                    ) : (
                      <Badge variant="solid" color="gray" size="compact">
                        Stateless
                      </Badge>
                    )}
                    {generatedCount > 0 ? (
                      <Badge variant="solid" color="amber" size="compact" icon={Sparkles}>
                        Auto-secrets
                      </Badge>
                    ) : null}
                  </div>
                </div>

                <div className="mt-auto flex items-center justify-between gap-2 border-t border-border/70 px-4 py-2.5">
                  <span
                    className="min-w-0 flex-1 truncate font-mono text-[11.5px] text-muted-foreground"
                    title={tpl.image}
                  >
                    {tpl.image}
                  </span>
                  {canDeploy ? (
                    <Button
                      type="button"
                      variant="secondary"
                      size="compact"
                      leadingIcon={Rocket}
                      onClick={() => setSelected(tpl)}
                    >
                      Deploy
                    </Button>
                  ) : null}
                </div>
              </article>
            )
          })}
        </div>
      )}

      {canDeploy ? (
        <DeployTemplateDialog
          serverId={serverId}
          template={selected}
          projects={projects}
          onClose={() => setSelected(null)}
          onDeployed={onDeployed}
        />
      ) : null}

      {canAdopt ? (
        <AdoptContainerDialog
          serverId={serverId}
          projects={projects}
          open={adoptOpen}
          onOpenChange={setAdoptOpen}
          onAdopted={onDeployed}
        />
      ) : null}
    </Page>
  )
}

function DeployTemplateDialog({
  serverId,
  template,
  projects,
  onClose,
  onDeployed,
}: {
  serverId: string
  template: CatalogTemplate | null
  projects: Project[]
  onClose: () => void
  onDeployed: (app: App) => void
}) {
  const [projectId, setProjectId] = useState(projects[0]?.id ?? '__new__')
  const [newProjectName, setNewProjectName] = useState('Apps')
  const [appName, setAppName] = useState('')
  const [memoryMb, setMemoryMb] = useState(512)
  const [varValues, setVarValues] = useState<Record<string, string>>({})
  const [deploying, setDeploying] = useState(false)
  const [error, setError] = useState<string | null>(null)
  const [confirmDismissCredentials, setConfirmDismissCredentials] = useState(false)
  const [createdResult, setCreatedResult] = useState<{
    app: App
    generatedSecrets: { key: string; value: string; description?: string }[]
  } | null>(null)

  useEffect(() => {
    if (!template) return
    setProjectId(projects[0]?.id ?? '__new__')
    setAppName(template.id)
    setMemoryMb(template.memoryMb)
    const defaults: Record<string, string> = {}
    for (const v of template.variables) {
      if (v.value !== undefined) defaults[v.key] = v.value
    }
    setVarValues(defaults)
    setError(null)
    setConfirmDismissCredentials(false)
    setCreatedResult(null)
    // Only reset form state when switching to a different template, not on background projects refetches.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [template?.id])

  async function handleSubmit(e: FormEvent) {
    e.preventDefault()
    if (!template || !appName.trim()) return
    setDeploying(true)
    setError(null)
    try {
      let targetProjectId = projectId
      if (targetProjectId === '__new__') {
        const createdProj = await desktopApi.createProject(
          serverId,
          newProjectName.trim() || 'Apps',
          '',
        )
        targetProjectId = createdProj.id
      }

      const generatedSecrets: { key: string; value: string; description?: string }[] = []
      const env: SetEnvVarRequest[] = template.variables.flatMap((v) => {
        const hasKey = Object.prototype.hasOwnProperty.call(varValues, v.key)
        const supplied = hasKey ? (varValues[v.key] ?? '').trim() : (v.value ?? '').trim()
        if (v.generate === 'password' && !supplied) {
          const val = generateSecret(32)
          generatedSecrets.push({ key: v.key, value: val, description: v.description })
          return [{ key: v.key, value: val, is_secret: true }]
        }
        return supplied
          ? [{ key: v.key, value: supplied, is_secret: Boolean(v.secret || v.generate) }]
          : []
      })

      const created = await desktopApi.createApp(serverId, {
        project_id: targetProjectId,
        name: appName.trim(),
        source_kind: 'image',
        image: template.image,
        port: template.port,
        memory_mb: Number(memoryMb) || template.memoryMb,
        health_path: template.healthPath,
        volumes: template.volumes,
        env,
      })

      let deployStarted = true
      try {
        await desktopApi.appAction(serverId, created.id, 'deploy')
      } catch {
        deployStarted = false
      }

      if (deployStarted) {
        toast.success(`Deploying ${created.name}`, {
          description:
            env.some((eVar) => eVar.is_secret)
              ? 'Auto-generated secrets are saved in the app Env tab.'
              : undefined,
        })
      } else {
        toast.warning(`${created.name} created, but the first deploy did not start`, {
          description: 'Use Redeploy to try again.',
        })
      }

      if (generatedSecrets.length > 0) {
        setCreatedResult({ app: created, generatedSecrets })
      } else {
        onDeployed(created)
        onClose()
      }
    } catch (err) {
      setError(String(err))
    } finally {
      setDeploying(false)
    }
  }

  const editableVars = template?.variables ?? []

  return (
    <Dialog
      open={Boolean(template)}
      onOpenChange={(open) => {
        if (!open) {
          if (createdResult) {
            setConfirmDismissCredentials(true)
            return
          }
          onClose()
        }
      }}
    >
      <DialogContent size="lg" className="max-h-[85vh] overflow-y-auto">
        {createdResult ? (
          confirmDismissCredentials ? (
            <>
              <DialogHeader>
                <DialogTitle>Dismiss generated credentials?</DialogTitle>
                <DialogDescription>
                  These generated values are encrypted and saved in{' '}
                  <strong>{createdResult.app.name} → Env</strong>. You can reveal or rotate them
                  later from the app&apos;s Env tab.
                </DialogDescription>
              </DialogHeader>
              <DialogFooter className="flex-wrap justify-between gap-2">
                <Button
                  type="button"
                  variant="ghost"
                  onClick={() => {
                    setConfirmDismissCredentials(false)
                    setCreatedResult(null)
                    onClose()
                  }}
                >
                  Close &amp; Stay in Catalog
                </Button>
                <div className="flex flex-wrap items-center gap-2">
                  <Button
                    type="button"
                    variant="secondary"
                    onClick={() => setConfirmDismissCredentials(false)}
                  >
                    Keep Viewing Credentials
                  </Button>
                  <Button
                    type="button"
                    variant="primary"
                    onClick={() => {
                      const created = createdResult.app
                      setConfirmDismissCredentials(false)
                      setCreatedResult(null)
                      onDeployed(created)
                      onClose()
                    }}
                  >
                    Open {createdResult.app.name}
                  </Button>
                </div>
              </DialogFooter>
            </>
          ) : (
            <>
              <DialogHeader>
                <DialogTitle>{createdResult.app.name} created</DialogTitle>
                <DialogDescription>
                  Copy these generated credentials now. They are stored encrypted in{' '}
                  <strong>{createdResult.app.name} → Env</strong>, where you can reveal or rotate
                  them later.
                </DialogDescription>
              </DialogHeader>
              <div className="space-y-3">
                {createdResult.generatedSecrets.map((s) => (
                  <div key={s.key} className="space-y-1">
                    <InputCopy label={s.key} value={s.value} variant="button" />
                    {s.description ? (
                      <p className="text-[12px] text-muted-foreground">{s.description}</p>
                    ) : null}
                  </div>
                ))}
              </div>
              <DialogFooter>
                <Button
                  type="button"
                  variant="ghost"
                  onClick={() => setConfirmDismissCredentials(true)}
                >
                  Stay in Catalog
                </Button>
                <Button
                  type="button"
                  variant="primary"
                  onClick={() => {
                    const created = createdResult.app
                    setConfirmDismissCredentials(false)
                    setCreatedResult(null)
                    onDeployed(created)
                    onClose()
                  }}
                >
                  Continue to {createdResult.app.name}
                </Button>
              </DialogFooter>
            </>
          )
        ) : template ? (
          <>
            <DialogHeader>
              <DialogTitle className="flex items-center gap-2.5">
                <span className="flex size-7 items-center justify-center rounded-md border border-border/80 bg-surface font-mono text-[11px] font-semibold">
                  {catalogMonogram(template.name)}
                </span>
                Deploy {template.name}
              </DialogTitle>
              <DialogDescription>{template.description}</DialogDescription>
            </DialogHeader>

            <form onSubmit={handleSubmit} className="space-y-4">
              {error ? (
                <Banner role="alert" status="error" contrast="high" size="compact">
                  <BannerDescription>{error}</BannerDescription>
                </Banner>
              ) : null}

              <div className="grid grid-cols-1 gap-3.5 sm:grid-cols-2">
                <Field>
                  <FieldLabel htmlFor="cat-project">Project</FieldLabel>
                  <Select value={projectId} onValueChange={setProjectId}>
                    <SelectTrigger id="cat-project" className="w-full" placeholder="Select project" />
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
                  <FieldLabel htmlFor="cat-app-name">App Name</FieldLabel>
                  <Input
                    id="cat-app-name"
                    type="text"
                    required
                    value={appName}
                    onChange={(e) => setAppName(e.target.value)}
                    className="font-mono"
                  />
                </Field>
              </div>

              {projectId === '__new__' ? (
                <Field>
                  <FieldLabel htmlFor="cat-new-proj">New Project Name</FieldLabel>
                  <Input
                    id="cat-new-proj"
                    type="text"
                    required
                    value={newProjectName}
                    onChange={(e) => setNewProjectName(e.target.value)}
                    placeholder="Apps, Homelab…"
                  />
                </Field>
              ) : null}

              <div className="grid grid-cols-1 gap-3.5 sm:grid-cols-2">
                <Field>
                  <FieldLabel htmlFor="cat-image">Container Image</FieldLabel>
                  <Input
                    id="cat-image"
                    readOnly
                    value={template.image}
                    className="bg-surface/60 font-mono text-muted-foreground"
                  />
                </Field>
                <Field>
                  <FieldLabel htmlFor="cat-mem">Memory Limit (MB)</FieldLabel>
                  <Input
                    id="cat-mem"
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

              {template.volumes.length > 0 ? (
                <div className="rounded-lg border border-border/80 bg-surface/60 px-3.5 py-2.5 text-[12.5px]">
                  <div className="flex items-center gap-1.5 font-medium text-foreground">
                    <HardDrive className="size-3.5 text-primary" />
                    Persistent storage attached automatically
                  </div>
                  <div className="mt-1.5 flex flex-wrap gap-1.5 font-mono text-[11.5px]">
                    {template.volumes.map((vol) => (
                      <Badge key={vol} variant="solid" color="gray" size="compact">
                        {vol}
                      </Badge>
                    ))}
                  </div>
                </div>
              ) : null}

              {editableVars.length > 0 ? (
                <div className="space-y-3 rounded-lg border border-border/80 bg-surface/60 p-3.5">
                  <div className="flex items-center gap-1.5 text-[12.5px] font-medium text-foreground">
                    <KeyRound className="size-3.5 text-primary" />
                    Environment &amp; Generated Secrets
                  </div>
                  {editableVars.map((v) => {
                    const isSecret = Boolean(v.secret || v.generate)
                    return (
                      <Field key={v.key}>
                        <FieldLabel htmlFor={`cat-var-${v.key}`} className="font-mono text-[12px]">
                          {v.key}
                          {v.generate === 'password' ? (
                            <span className="ml-2 font-sans text-[11px] font-normal text-muted-foreground">
                              (leave blank to auto-generate)
                            </span>
                          ) : null}
                        </FieldLabel>
                        {isSecret ? (
                          <PasswordInput
                            id={`cat-var-${v.key}`}
                            required={Boolean(v.required && !v.generate)}
                            value={varValues[v.key] ?? ''}
                            onChange={(e) =>
                              setVarValues((prev) => ({ ...prev, [v.key]: e.target.value }))
                            }
                            placeholder={
                              v.generate === 'password'
                                ? 'Auto-generated 32-char secret'
                                : v.value ?? ''
                            }
                            className="font-mono"
                          />
                        ) : (
                          <Input
                            id={`cat-var-${v.key}`}
                            type="text"
                            required={Boolean(v.required && !v.generate)}
                            value={varValues[v.key] ?? ''}
                            onChange={(e) =>
                              setVarValues((prev) => ({ ...prev, [v.key]: e.target.value }))
                            }
                            placeholder={v.value ?? ''}
                            className="font-mono"
                          />
                        )}
                        {v.description ? <FieldDescription>{v.description}</FieldDescription> : null}
                      </Field>
                    )
                  })}
                </div>
              ) : null}

              <DialogFooter>
                <Button type="button" variant="ghost" onClick={onClose}>
                  Cancel
                </Button>
                <Button
                  type="submit"
                  variant="primary"
                  leadingIcon={Rocket}
                  loading={deploying}
                  disabled={!appName.trim()}
                >
                  Deploy {template.name}
                </Button>
              </DialogFooter>
            </form>
          </>
        ) : null}
      </DialogContent>
    </Dialog>
  )
}
