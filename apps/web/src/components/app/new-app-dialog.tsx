import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import { Link, useNavigate } from '@tanstack/react-router'
import { ArrowLeft, ExternalLink, GitBranch, Globe, Lock, RefreshCw, ShieldCheck } from 'lucide-react'
import { useMemo, useState, type FormEvent, type ReactNode } from 'react'
import { toast } from '@hoplet/ui/toast'
import { api, ApiError, unwrap, type Schemas } from '@/api/client'
import { githubBranchesQuery, githubQuery, githubReposQuery, meQuery } from '@/api/queries'
import { BrandMark } from '@/components/app/service-icons'
import { Accordion, AccordionContent, AccordionItem, AccordionTrigger } from '@hoplet/ui/accordion'
import { Banner, BannerActions, BannerDescription, BannerTitle } from '@hoplet/ui/banner'
import { Checkbox } from '@hoplet/ui/checkbox'
import { Combobox, ComboboxContent, ComboboxEmpty, ComboboxInput, ComboboxItem, ComboboxList } from '@hoplet/ui/combobox'
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from '@hoplet/ui/dialog'
import { Field, FieldDescription, FieldGroup, FieldLabel } from '@hoplet/ui/field'
import { Input } from '@hoplet/ui/input'
import { Button } from '@/components/ui/button'
import { Skeleton } from '@/components/ui/skeleton'
import { keepComboboxEnter } from '@/lib/forms'
import { hasRole } from '@/lib/nav'
import { cn } from '@hoplet/ui/lib/utils'

type Provider = 'github' | 'git' | 'image'
type BuildType = Schemas['BuildType']
type Repo = Schemas['GithubRepo']

const DEFAULT_DOCKERFILE = 'Dockerfile'
const DEFAULT_COMPOSE_FILE = 'docker-compose.yml'

const BUILD_OPTIONS: { id: BuildType; title: string; hint: string }[] = [
  { id: 'auto', title: 'Auto-detect', hint: 'Dockerfile if present, else Railpack.' },
  { id: 'dockerfile', title: 'Dockerfile', hint: 'Build from a Dockerfile path.' },
  { id: 'compose', title: 'Docker Compose', hint: 'Multi-service compose stack.' },
  { id: 'railpack', title: 'Railpack', hint: 'Zero-config buildpacks.' },
  { id: 'spa', title: 'Static / SPA', hint: 'Build & serve via Caddy (0 MB RAM).' },
]

const PROVIDERS: { id: Provider; mark: 'github' | 'git' | 'docker'; title: string; hint: string }[] = [
  { id: 'github', mark: 'github', title: 'GitHub', hint: 'Pick a repo; deploy on push' },
  { id: 'git', mark: 'git', title: 'Git URL', hint: 'Any public https:// or ssh:// repo' },
  { id: 'image', mark: 'docker', title: 'Docker image', hint: 'Pull a prebuilt image' },
]

/** Lowercase, dash-separated, as the API accepts for app names. */
function suggestName(source: string) {
  const base = source.split('/').pop()?.replace(/\.git$/, '').split(':')[0] ?? ''
  return base
    .toLowerCase()
    .replace(/[^a-z0-9-]+/g, '-')
    .replace(/^-+|-+$/g, '')
    .slice(0, 64)
}

export function NewAppDialog({ project, onClose }: { project: Schemas['Project'] | null; onClose: () => void }) {
  return (
    <Dialog open={project !== null} onOpenChange={(open) => (open ? undefined : onClose())}>
      <DialogContent size="lg" className="flex max-h-[90dvh] flex-col gap-0 overflow-hidden p-0 sm:max-w-[620px]">
        {project ? <NewAppForm key={project.id} project={project} onClose={onClose} /> : null}
      </DialogContent>
    </Dialog>
  )
}

function NewAppForm({ project, onClose }: { project: Schemas['Project']; onClose: () => void }) {
  const queryClient = useQueryClient()
  const navigate = useNavigate()
  const [provider, setProvider] = useState<Provider | null>(null)
  const [repo, setRepo] = useState<Repo | null>(null)
  const [branch, setBranch] = useState('')
  const [buildType, setBuildType] = useState<BuildType>('auto')
  const [dockerfilePath, setDockerfilePath] = useState(DEFAULT_DOCKERFILE)
  const [composePath, setComposePath] = useState(DEFAULT_COMPOSE_FILE)
  const [composeService, setComposeService] = useState('')
  const [staticOutput, setStaticOutput] = useState('dist')
  const [spaFallback, setSpaFallback] = useState(true)
  const [name, setName] = useState('')
  const [nameTouched, setNameTouched] = useState(false)
  const [gitUrl, setGitUrl] = useState('')
  const [image, setImage] = useState('')
  const [deployNow, setDeployNow] = useState(true)
  const [autoDeploy, setAutoDeploy] = useState(true)
  const [buildCmd, setBuildCmd] = useState('')
  const [startCmd, setStartCmd] = useState('')
  const [releaseCmd, setReleaseCmd] = useState('')
  const github = useQuery({ ...githubQuery, enabled: provider === 'github' })
  const githubMissing = provider === 'github' && github.isSuccess && !github.data.app

  const create = useMutation({
    mutationFn: async (body: Schemas['CreateAppRequest']) => {
      const app = await unwrap(api.POST('/api/v1/apps', { body }))
      if (!deployNow) return { app, deployed: null }
      const deployed = await unwrap(api.POST('/api/v1/apps/{id}/deploy', { params: { path: { id: app.id } } })).then(
        () => true,
        () => false,
      )
      return { app, deployed }
    },
    onSuccess: async ({ app, deployed }) => {
      onClose()
      if (deployed === null) toast.success(`${app.name} created. Deploy it when you are ready`)
      else if (deployed) toast.success(`${app.name} created. Deploying now`)
      else toast.warning(`${app.name} created, but the first deploy did not start. Use Redeploy to try again.`)
      void queryClient.invalidateQueries({ queryKey: ['apps'] })
      void queryClient.invalidateQueries({ queryKey: ['projects'] })
      await navigate({ to: deployed ? '/apps/$appId/deployments' : '/apps/$appId', params: { appId: app.id } })
    },
  })

  function autoName(source: string) {
    if (!nameTouched) setName(suggestName(source))
  }

  function submit(e: FormEvent<HTMLFormElement>) {
    e.preventDefault()
    if (!provider) return
    const form = new FormData(e.currentTarget)
    const text = (key: string) => String(form.get(key) ?? '').trim()
    const isSpa = provider !== 'image' && buildType === 'spa'
    const isCompose = provider !== 'image' && buildType === 'compose'
    const common = {
      project_id: project.id,
      name: name.trim(),
      port: isSpa ? 80 : Number(text('port')) || 3000,
      volumes: isSpa || isCompose ? [] : text('volumes').split(/[\s,]+/).filter(Boolean),
      health_path: isSpa ? null : text('health_path') || null,
    }
    if (provider === 'image') {
      create.mutate({
        ...common,
        source_kind: 'image',
        image: image.trim(),
        start_cmd: startCmd.trim() || null,
        release_cmd: releaseCmd.trim() || null,
      })
    } else {
      const url = provider === 'github' ? repo?.clone_url : gitUrl.trim()
      if (!url) return
      create.mutate({
        ...common,
        source_kind: 'git',
        auto_deploy: provider === 'github' ? autoDeploy : undefined,
        build_type: buildType,
        git_url: url,
        git_branch: branch.trim() || null,
        dockerfile_path: buildType === 'dockerfile' ? dockerfilePath.trim() || DEFAULT_DOCKERFILE : DEFAULT_DOCKERFILE,
        compose_path: isCompose ? composePath.trim() || DEFAULT_COMPOSE_FILE : null,
        compose_service: isCompose ? composeService.trim() || null : null,
        service_kind: isSpa ? 'static' : 'server',
        static_site: isSpa
          ? { output: staticOutput.trim() || 'dist', spa: spaFallback }
          : null,
        build_cmd: buildCmd.trim() || null,
        start_cmd: isSpa || isCompose ? null : startCmd.trim() || null,
        release_cmd: isSpa || isCompose ? null : releaseCmd.trim() || null,
      })
    }
  }

  if (!provider) {
    return (
      <>
        <DialogHeader className="mb-0 shrink-0 px-6 pt-6 pr-12 pb-4">
          <DialogTitle>New app</DialogTitle>
          <DialogDescription>In {project.name}. Choose a source.</DialogDescription>
        </DialogHeader>
        <div className="min-h-0 flex-1 overflow-y-auto px-6 py-1">
          <div className="grid gap-2.5 sm:grid-cols-3">
            {PROVIDERS.map((p) => (
              <button
                key={p.id}
                type="button"
                onClick={() => setProvider(p.id)}
                className={cn(
                  'group flex flex-col items-start gap-3 rounded-lg bg-card p-4 text-left outline-none',
                  'shadow-[0_0_0_1px_var(--border)] transition-[box-shadow,background-color] duration-150',
                  'hover:bg-hover hover:shadow-[0_0_0_1px_var(--ring)] focus-visible:ring-1 focus-visible:ring-[color:var(--focus-ring)]',
                )}
              >
                <BrandMark name={p.mark} className="size-5" />
                <span>
                  <span className="block font-medium text-foreground">{p.title}</span>
                  <span className="mt-0.5 block text-caption leading-snug text-muted-foreground">{p.hint}</span>
                </span>
              </button>
            ))}
          </div>
        </div>
        <DialogFooter className="mt-0 shrink-0 border-t border-border/70 px-6 py-4">
          <Button type="button" variant="outline" onClick={onClose}>
            Cancel
          </Button>
        </DialogFooter>
      </>
    )
  }

  const current = PROVIDERS.find((p) => p.id === provider)!
  const isGit = provider !== 'image'
  const waitingForGithubRepo = provider === 'github' && !githubMissing && repo === null
  const sourceReady =
    provider === 'github'
      ? repo !== null
      : provider === 'git'
        ? gitUrl.trim().length > 0
        : image.trim().length > 0
  const hasName = name.trim().length > 0
  const canSubmit = !create.isPending && sourceReady && hasName && !githubMissing
  const disabledReason = githubMissing
    ? null
    : waitingForGithubRepo
      ? 'Select a repository to continue.'
      : provider === 'git' && !gitUrl.trim()
        ? 'Enter a repository URL to continue.'
        : provider === 'image' && !image.trim()
          ? 'Enter an image reference to continue.'
          : !hasName
            ? 'Enter an app name to continue.'
            : null

  return (
    <form onSubmit={submit} onKeyDown={keepComboboxEnter} className="flex min-h-0 flex-1 flex-col">
      <DialogHeader className="mb-0 shrink-0 border-b border-border/70 px-6 pt-6 pr-12 pb-4">
        <div className="flex items-center gap-2">
          <Button
            type="button"
            variant="ghost"
            size="icon-sm"
            aria-label="Choose another source"
            onClick={() => {
              setProvider(null)
              setRepo(null)
            }}
            className="-ml-1.5"
          >
            <ArrowLeft />
          </Button>
          <DialogTitle className="flex items-center gap-2">
            <BrandMark name={current.mark} className="size-4" />
            New app from {current.title}
          </DialogTitle>
        </div>
        <DialogDescription>In {project.name}.</DialogDescription>
      </DialogHeader>

      <FieldGroup className="min-h-0 flex-1 overflow-y-auto px-6 py-5">
        <Section title="Source">
          {provider === 'github' ? (
            <GithubSource
              onUseGitUrl={() => setProvider('git')}
              repo={repo}
              onRepo={(r) => {
                setRepo(r)
                setBranch(r?.default_branch ?? '')
                if (r) autoName(r.full_name)
              }}
            />
          ) : provider === 'git' ? (
            <Field>
              <FieldLabel htmlFor="app-git-url">Repository URL</FieldLabel>
              <Input
                id="app-git-url"
                name="git_url"
                required
                autoFocus
                placeholder="https://github.com/myorg/api.git"
                autoComplete="off"
                spellCheck={false}
                className="font-mono text-body"
                value={gitUrl}
                onChange={(e) => {
                  setGitUrl(e.target.value)
                  autoName(e.target.value)
                }}
              />
              <FieldDescription>Public repos only. Use GitHub for private repositories.</FieldDescription>
            </Field>
          ) : (
            <Field>
              <FieldLabel htmlFor="app-image">Image</FieldLabel>
              <Input
                id="app-image"
                name="image"
                required
                autoFocus
                maxLength={255}
                placeholder="ghcr.io/myorg/api:latest"
                autoComplete="off"
                spellCheck={false}
                className="font-mono text-body"
                value={image}
                onChange={(e) => {
                  setImage(e.target.value)
                  autoName(e.target.value)
                }}
              />
            </Field>
          )}
          {isGit && !githubMissing && !waitingForGithubRepo ? (
            <BranchField id="app-git-branch" repo={provider === 'github' ? repo : null} github={provider === 'github'} value={branch} onChange={setBranch} />
          ) : null}
          {provider === 'github' && !githubMissing && !waitingForGithubRepo ? (
            <label className="flex cursor-pointer items-start gap-3 rounded-lg border border-border/80 bg-surface/40 px-3 py-2.5 text-body select-none">
              <Checkbox
                className="mt-0.5"
                checked={autoDeploy}
                onCheckedChange={(v) => setAutoDeploy(v === true)}
                aria-label="Deploy on push"
              />
              <span className="min-w-0">
                <span className="block font-medium">Deploy on push</span>
                <span className="block text-caption text-muted-foreground">
                  Redeploy automatically when {branch.trim() ? <code className="font-mono">{branch.trim()}</code> : 'the branch'} updates.
                </span>
              </span>
            </label>
          ) : null}
        </Section>

        {githubMissing || waitingForGithubRepo ? null : (
          <>
            {isGit ? (
              <Section title="Build type">
                <div role="radiogroup" aria-label="Build type" className="grid gap-2 sm:grid-cols-2">
                  {BUILD_OPTIONS.map((opt, idx) => (
                    <Choice
                      key={opt.id}
                      selected={buildType === opt.id}
                      onSelect={() => setBuildType(opt.id)}
                      title={opt.title}
                      className={idx === 0 ? 'sm:col-span-2' : undefined}
                    >
                      {opt.hint}
                    </Choice>
                  ))}
                </div>

                {buildType === 'dockerfile' ? (
                  <Field>
                    <FieldLabel htmlFor="app-dockerfile">Dockerfile path</FieldLabel>
                    <Input
                      id="app-dockerfile"
                      name="dockerfile_path"
                      required
                      value={dockerfilePath}
                      onChange={(e) => setDockerfilePath(e.target.value)}
                      placeholder="Dockerfile or docker/api.Dockerfile"
                      autoComplete="off"
                      spellCheck={false}
                      className="font-mono text-body"
                    />
                    <FieldDescription>Relative path inside the repository.</FieldDescription>
                  </Field>
                ) : null}

                {buildType === 'compose' ? (
                  <div className="grid gap-3 sm:grid-cols-2">
                    <Field>
                      <FieldLabel htmlFor="app-compose-path">Compose file path</FieldLabel>
                      <Input
                        id="app-compose-path"
                        name="compose_path"
                        required
                        value={composePath}
                        onChange={(e) => setComposePath(e.target.value)}
                        placeholder="docker-compose.yml"
                        autoComplete="off"
                        spellCheck={false}
                        className="font-mono text-body"
                      />
                      <FieldDescription>
                        E.g. <code className="font-mono">docker-compose.yml</code> or{' '}
                        <code className="font-mono">compose.yaml</code>.
                      </FieldDescription>
                    </Field>
                    <Field>
                      <FieldLabel htmlFor="app-compose-service">Ingress service (optional)</FieldLabel>
                      <Input
                        id="app-compose-service"
                        name="compose_service"
                        value={composeService}
                        onChange={(e) => setComposeService(e.target.value)}
                        placeholder="Auto-detect (e.g. web, api)"
                        autoComplete="off"
                        spellCheck={false}
                        className="font-mono text-body"
                      />
                      <FieldDescription>Service in the compose file that receives HTTP traffic.</FieldDescription>
                    </Field>
                  </div>
                ) : null}

                {buildType === 'spa' ? (
                  <div className="grid gap-3">
                    <div className="grid gap-3 sm:grid-cols-2">
                      <Field>
                        <FieldLabel htmlFor="app-spa-build-cmd">Build command</FieldLabel>
                        <Input
                          id="app-spa-build-cmd"
                          value={buildCmd}
                          onChange={(e) => setBuildCmd(e.target.value)}
                          placeholder="npm run build"
                          autoComplete="off"
                          spellCheck={false}
                          className="font-mono text-caption"
                        />
                      </Field>
                      <Field>
                        <FieldLabel htmlFor="app-spa-output">Output directory</FieldLabel>
                        <Input
                          id="app-spa-output"
                          required
                          value={staticOutput}
                          onChange={(e) => setStaticOutput(e.target.value)}
                          placeholder="dist"
                          autoComplete="off"
                          spellCheck={false}
                          className="font-mono text-caption"
                        />
                      </Field>
                    </div>
                    <label className="flex cursor-pointer items-start gap-3 rounded-lg border border-border/80 bg-surface/40 px-3 py-2.5 text-body select-none">
                      <Checkbox
                        className="mt-0.5"
                        checked={spaFallback}
                        onCheckedChange={(v) => setSpaFallback(v === true)}
                        aria-label="SPA fallback routing"
                      />
                      <span className="min-w-0">
                        <span className="block font-medium">SPA fallback routing</span>
                        <span className="block text-caption text-muted-foreground">
                          Rewrite unknown paths to <code className="font-mono">/index.html</code> for client-side routers (React, Vue, Vite).
                        </span>
                      </span>
                    </label>
                  </div>
                ) : null}

                {buildType === 'auto' || buildType === 'railpack' || buildType === 'dockerfile' ? (
                  <Accordion type="single" collapsible size="compact" className="rounded-lg border border-border/80">
                    <AccordionItem value="commands">
                      <AccordionTrigger className="px-3 text-body font-medium">
                        {buildType === 'dockerfile'
                          ? 'Start & release command overrides (optional)'
                          : 'Build & start command overrides (optional)'}
                      </AccordionTrigger>
                      <AccordionContent className="px-3 pb-3">
                        <div className="grid gap-3 pt-1">
                          {buildType !== 'dockerfile' ? (
                            <Field>
                              <FieldLabel htmlFor="app-build-cmd">Build command</FieldLabel>
                              <Input
                                id="app-build-cmd"
                                value={buildCmd}
                                onChange={(e) => setBuildCmd(e.target.value)}
                                placeholder="Auto-detected from repository"
                                autoComplete="off"
                                spellCheck={false}
                                className="font-mono text-caption"
                              />
                            </Field>
                          ) : null}
                          <div className="grid gap-3 sm:grid-cols-2">
                            <Field>
                              <FieldLabel htmlFor="app-start-cmd">Start command</FieldLabel>
                              <Input
                                id="app-start-cmd"
                                value={startCmd}
                                onChange={(e) => setStartCmd(e.target.value)}
                                placeholder={buildType === 'dockerfile' ? 'Dockerfile CMD' : 'Auto-detected'}
                                autoComplete="off"
                                spellCheck={false}
                                className="font-mono text-caption"
                              />
                            </Field>
                            <Field>
                              <FieldLabel htmlFor="app-release-cmd">Release command</FieldLabel>
                              <Input
                                id="app-release-cmd"
                                value={releaseCmd}
                                onChange={(e) => setReleaseCmd(e.target.value)}
                                placeholder="Optional pre-start step"
                                autoComplete="off"
                                spellCheck={false}
                                className="font-mono text-caption"
                              />
                            </Field>
                          </div>
                        </div>
                      </AccordionContent>
                    </AccordionItem>
                  </Accordion>
                ) : null}
              </Section>
            ) : null}

            <Section title="Runtime">
              <div className={cn('grid gap-4', isGit && buildType === 'spa' ? 'grid-cols-1' : 'sm:grid-cols-[1fr_9rem]')}>
                <Field>
                  <FieldLabel htmlFor="app-name">Name</FieldLabel>
                  <Input
                    id="app-name"
                    required
                    maxLength={64}
                    value={name}
                    onChange={(e) => {
                      setName(e.target.value)
                      setNameTouched(true)
                    }}
                    placeholder="api"
                    autoComplete="off"
                    spellCheck={false}
                  />
                </Field>
                {!(isGit && buildType === 'spa') ? (
                  <Field>
                    <FieldLabel htmlFor="app-port">
                      {isGit && buildType === 'compose' ? 'Service port' : 'Port'}
                    </FieldLabel>
                    <Input
                      id="app-port"
                      name="port"
                      type="number"
                      inputMode="numeric"
                      required
                      min={1}
                      max={65535}
                      key={provider}
                      defaultValue={provider === 'image' ? 80 : 3000}
                    />
                  </Field>
                ) : null}
              </div>
              {!(isGit && buildType === 'spa') ? (
                <FieldDescription className="-mt-1.5">
                  {isGit && buildType === 'compose'
                    ? 'Internal port of the ingress service to route HTTP/HTTPS domains to.'
                    : <>Listening port inside the container (also injected as <code className="font-mono">PORT</code>).</>}
                </FieldDescription>
              ) : (
                <FieldDescription className="-mt-1.5">
                  Served directly by Caddy with precompressed Brotli, Zstd, and Gzip assets (0 MB idle RAM).
                </FieldDescription>
              )}

              {!(isGit && buildType === 'spa') ? (
                <Accordion type="single" collapsible size="compact" className="rounded-lg border border-border/80">
                  <AccordionItem value="advanced">
                    <AccordionTrigger className="px-3 text-body font-medium">
                      {isGit && buildType === 'compose'
                        ? 'Advanced — health check'
                        : 'Advanced — health check & persistent paths'}
                    </AccordionTrigger>
                    <AccordionContent className="px-3 pb-3">
                      <div className="grid gap-4 pt-1">
                        <Field>
                          <FieldLabel htmlFor="app-health">Health check path</FieldLabel>
                          <Input id="app-health" name="health_path" placeholder="/healthz" autoComplete="off" spellCheck={false} className="font-mono text-body" />
                          <FieldDescription>Optional. Waits for 2xx before routing traffic.</FieldDescription>
                        </Field>
                        {!(isGit && buildType === 'compose') ? (
                          <Field>
                            <FieldLabel htmlFor="app-volumes">Persistent paths</FieldLabel>
                            <Input id="app-volumes" name="volumes" placeholder="/data" autoComplete="off" spellCheck={false} className="font-mono text-body" />
                            <FieldDescription>Comma-separated mount paths kept across deploys.</FieldDescription>
                          </Field>
                        ) : null}
                        {provider === 'image' ? (
                          <div className="grid gap-3 sm:grid-cols-2">
                            <Field>
                              <FieldLabel htmlFor="app-img-start">Start command</FieldLabel>
                              <Input
                                id="app-img-start"
                                value={startCmd}
                                onChange={(e) => setStartCmd(e.target.value)}
                                placeholder="Image default"
                                autoComplete="off"
                                spellCheck={false}
                                className="font-mono text-caption"
                              />
                            </Field>
                            <Field>
                              <FieldLabel htmlFor="app-img-release">Release command</FieldLabel>
                              <Input
                                id="app-img-release"
                                value={releaseCmd}
                                onChange={(e) => setReleaseCmd(e.target.value)}
                                placeholder="Optional pre-start step"
                                autoComplete="off"
                                spellCheck={false}
                                className="font-mono text-caption"
                              />
                            </Field>
                          </div>
                        ) : null}
                      </div>
                    </AccordionContent>
                  </AccordionItem>
                </Accordion>
              ) : null}
            </Section>
          </>
        )}
      </FieldGroup>

      <DialogFooter className="mt-0 shrink-0 flex-wrap items-center gap-y-2 border-t border-border/70 px-6 py-4 sm:justify-between">
        {githubMissing ? (
          <span />
        ) : disabledReason ? (
          <p className="text-caption text-muted-foreground" role="status">
            {disabledReason}
          </p>
        ) : (
          <label className="flex cursor-pointer items-center gap-2 text-body text-muted-foreground select-none">
            <Checkbox checked={deployNow} onCheckedChange={(v) => setDeployNow(v === true)} />
            Deploy right after creating
          </label>
        )}
        <div className="flex gap-2">
          <Button type="button" variant="outline" onClick={onClose}>
            Cancel
          </Button>
          {githubMissing ? null : (
            <Button type="submit" loading={create.isPending} disabled={!canSubmit}>
              {deployNow ? 'Create and deploy' : 'Create app'}
            </Button>
          )}
        </div>
      </DialogFooter>
    </form>
  )
}

function Section({ title, children }: { title: string; children: ReactNode }) {
  return (
    <fieldset className="grid gap-3.5">
      <legend className="mb-2 text-caption font-medium text-muted-foreground">{title}</legend>
      {children}
    </fieldset>
  )
}

function Choice({
  selected,
  onSelect,
  title,
  children,
  className,
}: {
  selected: boolean
  onSelect: () => void
  title: string
  children: ReactNode
  className?: string
}) {
  return (
    <button
      type="button"
      role="radio"
      aria-checked={selected}
      onClick={onSelect}
      className={cn(
        'flex items-start gap-2.5 rounded-lg p-3 text-left outline-none transition-[box-shadow,background-color] duration-150',
        'shadow-[0_0_0_1px_var(--border)] hover:bg-hover focus-visible:ring-1 focus-visible:ring-[color:var(--focus-ring)]',
        selected && 'bg-tint shadow-[0_0_0_1.5px_var(--foreground)]',
        className,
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
        <span className="block text-body font-medium">{title}</span>
        <span className="mt-0.5 block text-caption leading-snug text-muted-foreground">{children}</span>
      </span>
    </button>
  )
}

export function GithubSource({
  repo,
  onRepo,
  onUseGitUrl,
}: {
  repo: Repo | null
  onRepo: (repo: Repo | null) => void
  onUseGitUrl: () => void
}) {
  const { data: me } = useQuery(meQuery)
  const admin = me ? hasRole(me.role, 'admin') : false
  const status = useQuery(githubQuery)
  const app = status.data?.app ?? null
  const repos = useQuery({ ...githubReposQuery, enabled: app !== null, refetchOnWindowFocus: true })

  const items = useMemo(
    () => (repos.data ?? []).map((r) => ({ value: r.full_name, label: r.full_name, repo: r })),
    [repos.data],
  )

  if (status.isPending) return <Skeleton className="h-[68px]" />
  if (status.isError) return <Notice tone="fail" title="Could not reach GitHub settings" action={<RetryButton onClick={() => status.refetch()} />} />

  if (!app) {
    return (
      <Notice
        title="No GitHub App connected"
        action={
          <div className="flex flex-wrap gap-2">
            {admin ? (
              <Button nativeButton={false} size="sm" render={<Link to="/settings/github" />}>
                Connect GitHub
              </Button>
            ) : null}
            <Button type="button" variant="outline" size="sm" onClick={onUseGitUrl}>
              Use a Git URL instead
            </Button>
          </div>
        }
      >
        {admin
          ? 'Connect a GitHub App once for the organization to pick private repositories and deploy on push.'
          : 'An admin needs to connect GitHub first. Public repositories still work via Git URL.'}
      </Notice>
    )
  }

  const account = (
    <div className="flex items-center gap-2.5 rounded-lg border border-border/80 bg-surface/40 px-3 py-2">
      <BrandMark name="github" className="size-4 shrink-0" />
      <div className="min-w-0 flex-1 leading-tight">
        <div className="truncate text-body font-medium">{app.owner}</div>
        <div className="truncate text-caption text-muted-foreground">via {app.name}</div>
      </div>
      <a
        href={app.install_url}
        target="_blank"
        rel="noreferrer"
        className="inline-flex shrink-0 items-center gap-1 text-caption text-muted-foreground underline-offset-4 hover:text-foreground hover:underline"
      >
        Configure access
        <ExternalLink className="size-3" aria-hidden="true" />
      </a>
    </div>
  )

  let picker: ReactNode
  if (repos.isPending) {
    picker = <Skeleton className="h-9" />
  } else if (repos.isError) {
    const reason = repos.error instanceof ApiError ? repos.error.message : 'GitHub did not answer.'
    picker = <Notice tone="fail" title="Could not list repositories" action={<RetryButton onClick={() => repos.refetch()} />}>{reason}</Notice>
  } else if (items.length === 0) {
    picker = (
      <Notice
        title="No repositories granted yet"
        action={
          <a href={app.install_url} target="_blank" rel="noreferrer" className="font-medium text-foreground underline-offset-4 hover:underline">
            Choose repositories on GitHub
          </a>
        }
      >
        Grant repository access on GitHub, then return here. The list refreshes automatically.
      </Notice>
    )
  } else {
    picker = (
      <Combobox
        items={items}
        value={repo?.full_name ?? ''}
        onValueChange={(v) => onRepo(repos.data?.find((r) => r.full_name === v) ?? null)}
      >
        <ComboboxInput id="app-repo" placeholder={`Search ${items.length} repositories`} autoFocus />
        <ComboboxContent>
          <ComboboxEmpty>No repository matches. Missing one? Use “Configure access”.</ComboboxEmpty>
          <ComboboxList>
            {(item) => {
              const r = (item as (typeof items)[number]).repo
              const [owner, repoName] = r.full_name.split('/')
              return (
                <ComboboxItem key={r.full_name} value={r.full_name}>
                  <span className="flex w-full min-w-0 items-center gap-2">
                    <span className="min-w-0 flex-1 truncate">
                      <span className="text-muted-foreground">{owner}/</span>
                      <span className="font-medium">{repoName}</span>
                    </span>
                    {r.private ? (
                      <Lock className="size-3.5 shrink-0 text-muted-foreground" aria-label="Private" />
                    ) : (
                      <Globe className="size-3.5 shrink-0 text-muted-foreground/60" aria-label="Public" />
                    )}
                  </span>
                </ComboboxItem>
              )
            }}
          </ComboboxList>
        </ComboboxContent>
      </Combobox>
    )
  }

  return (
    <>
      <Field>
        <FieldLabel>Account</FieldLabel>
        {account}
      </Field>
      <Field>
        <div className="flex items-center justify-between">
          <FieldLabel htmlFor="app-repo">Repository</FieldLabel>
          {repos.isSuccess ? (
            <button
              type="button"
              onClick={() => repos.refetch()}
              className="inline-flex items-center gap-1 text-caption text-muted-foreground hover:text-foreground"
            >
              <RefreshCw className={cn('size-3', repos.isFetching && 'animate-spin')} aria-hidden="true" />
              Refresh
            </button>
          ) : null}
        </div>
        {picker}
      </Field>
    </>
  )
}

export function BranchField({
  id,
  name,
  repo,
  github,
  value,
  onChange,
}: {
  id: string
  name?: string
  repo: Repo | null
  github: boolean
  value: string
  onChange: (branch: string) => void
}) {
  const branches = useQuery({ ...githubBranchesQuery(repo?.full_name ?? ''), enabled: repo !== null })
  const items = useMemo(
    () => (branches.data ?? []).map((b) => ({ value: b.name, label: b.name, branch: b })),
    [branches.data],
  )
  const hidden = name ? <input type="hidden" name={name} value={value} /> : null

  if (github && !repo) {
    return (
      <Field>
        <FieldLabel htmlFor={id}>Branch</FieldLabel>
        <Input id={id} disabled placeholder="Pick a repository first" className="font-mono text-body" />
      </Field>
    )
  }

  if (repo && branches.isPending) {
    return (
      <Field>
        <FieldLabel htmlFor={id}>Branch</FieldLabel>
        <Skeleton className="h-9" />
        {hidden}
      </Field>
    )
  }

  if (repo && branches.isSuccess && items.length > 0) {
    const known = items.some((i) => i.value === value)
    return (
      <Field>
        <FieldLabel htmlFor={id}>Branch</FieldLabel>
        <Combobox items={items} value={known ? value : ''} onValueChange={(v) => v && onChange(String(v))}>
          <ComboboxInput id={id} placeholder={`Search ${items.length} branch${items.length === 1 ? '' : 'es'}`} />
          <ComboboxContent>
            <ComboboxEmpty>No branch matches.</ComboboxEmpty>
            <ComboboxList>
              {(item) => {
                const b = (item as (typeof items)[number]).branch
                return (
                  <ComboboxItem key={b.name} value={b.name}>
                    <span className="flex w-full min-w-0 items-center gap-2">
                      <GitBranch className="size-3.5 shrink-0 text-muted-foreground" aria-hidden="true" />
                      <span className="min-w-0 flex-1 truncate font-mono text-body">{b.name}</span>
                      {b.default ? <span className="shrink-0 text-micro text-muted-foreground">default</span> : null}
                      {b.protected ? (
                        <ShieldCheck className="size-3.5 shrink-0 text-muted-foreground" aria-label="Protected" />
                      ) : null}
                    </span>
                  </ComboboxItem>
                )
              }}
            </ComboboxList>
          </ComboboxContent>
        </Combobox>
        {hidden}
        {!known && value ? (
          <FieldDescription>
            <code className="font-mono">{value}</code> no longer exists on GitHub. Pick a branch.
          </FieldDescription>
        ) : null}
      </Field>
    )
  }

  return (
    <Field>
      <FieldLabel htmlFor={id}>Branch</FieldLabel>
      <Input
        id={id}
        name={name}
        value={value}
        onChange={(e) => onChange(e.target.value)}
        placeholder="Default branch"
        autoComplete="off"
        spellCheck={false}
        className="font-mono text-body"
      />
      {repo && branches.isError ? (
        <FieldDescription>
          Couldn’t list branches ({branches.error instanceof ApiError ? branches.error.message : 'GitHub did not answer'}).
          Type one, or{' '}
          <button type="button" className="underline underline-offset-4" onClick={() => branches.refetch()}>
            try again
          </button>
          .
        </FieldDescription>
      ) : repo ? (
        <FieldDescription>This repository has no branches yet.</FieldDescription>
      ) : null}
    </Field>
  )
}

function Notice({
  title,
  children,
  action,
  tone,
}: {
  title: string
  children?: ReactNode
  action?: ReactNode
  tone?: 'fail'
}) {
  return (
    <Banner status={tone === 'fail' ? 'error' : 'default'} contrast={tone === 'fail' ? 'high' : 'low'}>
      <BannerTitle>{title}</BannerTitle>
      {children ? <BannerDescription>{children}</BannerDescription> : null}
      {action ? <BannerActions>{action}</BannerActions> : null}
    </Banner>
  )
}

function RetryButton({ onClick }: { onClick: () => void }) {
  return (
    <Button type="button" variant="outline" size="sm" onClick={onClick}>
      Try again
    </Button>
  )
}
