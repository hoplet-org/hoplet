import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import { createFileRoute, useNavigate } from '@tanstack/react-router'
import { ExternalLink, GitBranch, Lock, RefreshCw, Trash2 } from 'lucide-react'
import { useRef, useState, type FormEvent } from 'react'
import { toast } from 'sonner'
import { api, unwrap, type Schemas } from '@/api/client'
import { githubQuery, githubReposQuery, meQuery } from '@/api/queries'
import { CopyButton } from '@/components/app/copy-button'
import { Page, Panel } from '@rig/ui/app/page'
import { BrandMark } from '@/components/app/service-icons'
import { EmptyState, ErrorState } from '@/components/app/state'
import { Badge } from '@rig/ui/badge'
import { Banner, BannerDescription, BannerTitle } from '@rig/ui/banner'
import { Field, FieldError, FieldLabel } from '@rig/ui/field'
import { Input } from '@rig/ui/input'
import { InputCopy } from '@rig/ui/input-copy'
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
import { timeAgo } from '@/lib/format'
import { hasRole } from '@/lib/nav'
import { cn } from '@rig/ui/lib/utils'

export const Route = createFileRoute('/_app/settings/github/')({
  staticData: { crumb: 'GitHub' },
  validateSearch: (search: Record<string, unknown>): { q?: string } => ({
    q: typeof search.q === 'string' && search.q.length <= 200 && search.q ? search.q : undefined,
  }),
  loader: ({ context }) => void context.queryClient.prefetchQuery(githubQuery),
  component: GithubPage,
})

function isPrivateOrLoopbackUrl(raw: string): boolean {
  try {
    const host = new URL(raw).hostname.toLowerCase().replace(/^\[|\]$/g, '')
    if (host === 'localhost' || host === '::1' || host === '0.0.0.0' || host.endsWith('.local')) {
      return true
    }
    if (/^127\./.test(host) || /^10\./.test(host) || /^192\.168\./.test(host)) {
      return true
    }
    const match = /^172\.(\d+)\./.exec(host)
    if (match) {
      const octet = Number(match[1])
      if (octet >= 16 && octet <= 31) return true
    }
    return false
  } catch {
    return false
  }
}

function GithubPage() {
  const status = useQuery(githubQuery)
  const me = useQuery(meQuery)
  const isAdmin = me.data ? hasRole(me.data.role, 'admin') : false
  const isDeveloper = me.data ? hasRole(me.data.role, 'developer') : false

  return (
    <Page title="GitHub">
      {status.isPending ? (
        <Panel>
          <Skeleton className="h-24" />
        </Panel>
      ) : status.isError ? (
        <ErrorState error={status.error} onRetry={() => status.refetch()} />
      ) : status.data.app ? (
        <Connected status={status.data} isAdmin={isAdmin} isDeveloper={isDeveloper} />
      ) : (
        <Connect isAdmin={isAdmin} />
      )}
    </Page>
  )
}

type GithubStatus = Schemas['GithubStatus']

function Connect({ isAdmin }: { isAdmin: boolean }) {
  const [organization, setOrganization] = useState('')
  const [orgError, setOrgError] = useState<string | null>(null)
  const form = useRef<HTMLFormElement>(null)
  const manifestInput = useRef<HTMLInputElement>(null)

  const start = useMutation({
    mutationFn: () =>
      unwrap(
        api.POST('/api/v1/github/manifest', {
          body: { organization: organization.trim() || null },
        }),
      ),
    meta: { quietError: true },
    onMutate: () => setOrgError(null),
    onSuccess: (m) => {
      if (!form.current || !manifestInput.current) return
      form.current.action = m.post_url
      manifestInput.current.value = m.manifest
      form.current.submit()
    },
    onError: (err) => {
      setOrgError(err instanceof Error ? err.message : 'Could not start GitHub App setup.')
    },
  })

  if (!isAdmin) {
    return (
      <EmptyState icon={GitBranch} title="No GitHub App connected">
        Ask an admin to connect a GitHub App.
      </EmptyState>
    )
  }

  const submit = (e: FormEvent) => {
    e.preventDefault()
    start.mutate()
  }

  return (
    <Panel title="Connect GitHub App">
      <div className="space-y-5">
        <ol className="grid gap-4 text-[13px] md:grid-cols-3">
          {[
            ['Create the App', 'Registers a private GitHub App with read-only code and webhook permissions.'],
            ['Install it', 'Pick which repositories or organizations the App can access.'],
            ['Deploy on push', 'Apps list those repos and redeploy automatically on push.'],
          ].map(([title, body], i) => (
            <li key={title} className="flex gap-3 rounded-lg border border-border/70 bg-surface/40 p-3.5">
              <span className="grid size-6 shrink-0 place-items-center rounded-full bg-muted font-mono text-[12px] text-muted-foreground tabular-nums">
                {i + 1}
              </span>
              <span className="min-w-0">
                <span className="block font-medium text-foreground">{title}</span>
                <span className="mt-0.5 block text-[12.5px] text-muted-foreground">{body}</span>
              </span>
            </li>
          ))}
        </ol>
        <form onSubmit={submit} className="flex flex-col gap-3 border-t border-border/80 pt-4 sm:flex-row sm:items-start">
          <Field className="min-w-0 flex-1" data-invalid={Boolean(orgError)}>
            <FieldLabel htmlFor="gh-org">Organization (optional)</FieldLabel>
            <Input
              id="gh-org"
              value={organization}
              onChange={(e) => {
                setOrganization(e.target.value)
                if (orgError) setOrgError(null)
              }}
              aria-invalid={Boolean(orgError)}
              placeholder="Personal account if empty"
              autoComplete="off"
            />
            {orgError ? <FieldError>{orgError}</FieldError> : null}
          </Field>
          <Button type="submit" loading={start.isPending} className="shrink-0 sm:mt-[22px]">
            <BrandMark name="github" data-icon="inline-start" />
            Create GitHub App
          </Button>
        </form>
      </div>
      <form ref={form} method="post" className="hidden" aria-hidden>
        <input ref={manifestInput} type="hidden" name="manifest" />
      </form>
    </Panel>
  )
}

function Connected({
  status,
  isAdmin,
  isDeveloper,
}: {
  status: GithubStatus
  isAdmin: boolean
  isDeveloper: boolean
}) {
  const app = status.app!
  const qc = useQueryClient()
  const search = Route.useSearch()
  const navigate = useNavigate({ from: Route.fullPath })
  const [confirm, setConfirm] = useState(false)
  const filter = search.q ?? ''
  const setFilter = (next: string) => {
    void navigate({
      search: next ? { q: next } : {},
      replace: true,
    })
  }
  const repos = useQuery({ ...githubReposQuery, enabled: isDeveloper && Boolean(status.app) })

  const disconnect = useMutation({
    mutationFn: () => unwrap(api.DELETE('/api/v1/github')),
    onSuccess: () => {
      setConfirm(false)
      toast.success('GitHub disconnected', {
        description: 'Delete the App on GitHub too if you no longer need it.',
      })
      void qc.invalidateQueries({ queryKey: ['github'] })
    },
  })

  const allRepos = repos.data ?? []
  const needle = filter.trim().toLowerCase()
  const filteredRepos = needle
    ? allRepos.filter((r) => r.full_name.toLowerCase().includes(needle))
    : allRepos

  return (
    <>
      <Panel
        title={app.name}
        description={`Owned by ${app.owner} · connected ${timeAgo(app.created_at)}`}
        actions={
          isAdmin ? (
            <div className="flex flex-wrap items-center gap-2">
              <Button
                variant="outline"
                nativeButton={false}
                render={<a href={app.install_url} target="_blank" rel="noreferrer" />}
              >
                Install on repositories
                <ExternalLink data-icon="inline-end" />
              </Button>
              <Button
                variant="ghost"
                nativeButton={false}
                render={<a href={app.html_url} target="_blank" rel="noreferrer" />}
              >
                App settings
                <ExternalLink data-icon="inline-end" />
              </Button>
            </div>
          ) : undefined
        }
      >
        <p className="text-[13px] text-muted-foreground">
          Private repositories clone with short-lived installation tokens. Enable{' '}
          <span className="font-medium text-foreground">Deploy on push</span> in an app&apos;s Settings tab.
        </p>
      </Panel>

      <Polling status={status} />

      {isDeveloper ? (
        <Panel
          title={
            <>
              Repositories
              {repos.isSuccess ? (
                <Badge color="gray" size="compact" className="font-mono tabular-nums">
                  {needle ? `${filteredRepos.length}/${allRepos.length}` : allRepos.length}
                </Badge>
              ) : null}
            </>
          }
          actions={
            <div className="flex items-center gap-2">
              {repos.isSuccess && allRepos.length > 0 ? (
                <Input
                  value={filter}
                  onChange={(e) => setFilter(e.target.value)}
                  placeholder="Filter repositories…"
                  aria-label="Filter repositories"
                  size="compact"
                  className="w-44 sm:w-56"
                />
              ) : null}
              <Button
                type="button"
                variant="ghost"
                size="sm"
                onClick={() => void repos.refetch()}
                disabled={repos.isFetching}
              >
                <RefreshCw
                  className={cn('size-3.5', repos.isFetching && 'animate-spin')}
                  data-icon="inline-start"
                  aria-hidden="true"
                />
                Refresh
              </Button>
            </div>
          }
          flush
        >
          {repos.isPending ? (
            <div className="space-y-2 p-4">
              <Skeleton className="h-8" />
              <Skeleton className="h-8" />
            </div>
          ) : repos.isError ? (
            <div className="p-4">
              <ErrorState error={repos.error} onRetry={() => repos.refetch()} />
            </div>
          ) : allRepos.length === 0 ? (
            <div className="flex flex-col items-center gap-1.5 px-4 py-10 text-center">
              <GitBranch className="size-5 text-muted-foreground" aria-hidden="true" />
              <p className="text-[14px] font-medium text-foreground">No repositories installed</p>
              <p className="text-[13px] text-muted-foreground">
                Install the App on the repositories you want to deploy.
              </p>
            </div>
          ) : filteredRepos.length === 0 ? (
            <div className="flex flex-col items-center gap-2 px-4 py-10 text-center">
              <p className="text-[13px] text-muted-foreground">
                No repositories match &ldquo;{filter.trim()}&rdquo;.
              </p>
              <Button type="button" variant="outline" size="sm" onClick={() => setFilter('')}>
                Clear filter
              </Button>
            </div>
          ) : (
            <ul className="divide-y divide-border/80">
              {filteredRepos.map((r) => (
                <li key={r.full_name} className="flex min-w-0 items-center gap-3 px-4 py-2.5 text-[13px]">
                  <span className="min-w-0 flex-1 truncate font-medium text-foreground">{r.full_name}</span>
                  {r.private && <Lock className="size-3.5 shrink-0 text-muted-foreground" aria-label="Private" />}
                  <span className="hidden shrink-0 font-mono text-xs text-muted-foreground sm:inline">{r.default_branch}</span>
                  <CopyButton value={r.clone_url} label="Copy clone URL" />
                </li>
              ))}
            </ul>
          )}
        </Panel>
      ) : null}

      {isAdmin ? (
        <Panel title="Danger zone" tone="danger">
          <div className="flex flex-wrap items-center justify-between gap-x-6 gap-y-3">
            <p className="max-w-[55ch] text-[13px] text-muted-foreground">
              Removes the App&apos;s keys from Rig. Private repositories stop cloning and push deploys stop.
            </p>
            <Button variant="destructive" onClick={() => setConfirm(true)}>
              <Trash2 data-icon="inline-start" />
              Disconnect
            </Button>
          </div>
        </Panel>
      ) : null}

      <AlertDialog open={confirm} onOpenChange={setConfirm}>
        <AlertDialogContent>
          <AlertDialogHeader>
            <AlertDialogTitle>Disconnect GitHub?</AlertDialogTitle>
            <AlertDialogDescription>
              Rig removes the App&apos;s keys. Private repos stop cloning and push deploys stop. Delete the App on GitHub too if no longer needed.
            </AlertDialogDescription>
          </AlertDialogHeader>
          <AlertDialogFooter>
            <AlertDialogCancel>Cancel</AlertDialogCancel>
            <AlertDialogAction variant="destructive" onClick={() => disconnect.mutate()} disabled={disconnect.isPending}>
              {disconnect.isPending && <Spinner data-icon="inline-start" />}
              Disconnect
            </AlertDialogAction>
          </AlertDialogFooter>
        </AlertDialogContent>
      </AlertDialog>
    </>
  )
}

function Polling({ status }: { status: GithubStatus }) {
  const webhook =
    status.webhook_full_url ??
    ((typeof window === 'undefined' ? '' : window.location.origin) + status.webhook_url)
  const unreachable = isPrivateOrLoopbackUrl(webhook)
  return (
    <Banner status="info" contrast="low">
      <BannerTitle>Webhook &amp; polling</BannerTitle>
      <BannerDescription>
        <p>
          {status.poll_interval > 0
            ? `Polls deploy-on-push branches every ${status.poll_interval}s when GitHub webhooks cannot reach this server.`
            : 'Branch polling is disabled (--poll-interval 0).'}
        </p>
        {unreachable ? (
          <p className="mt-1 text-muted-foreground">
            {status.poll_interval > 0
              ? 'GitHub webhooks cannot reach this private or loopback origin; polling fallback handles deploys.'
              : 'GitHub webhooks cannot reach this private or loopback origin, and polling is disabled (--poll-interval 0).'}
          </p>
        ) : null}
        <div className="mt-2.5 w-full min-w-0 max-w-lg space-y-1">
          <span className="text-xs font-medium text-muted-foreground">Webhook URL</span>
          <InputCopy value={webhook} size="compact" />
        </div>
      </BannerDescription>
    </Banner>
  )
}
