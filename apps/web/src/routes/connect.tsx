import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import { createFileRoute, redirect, useNavigate } from '@tanstack/react-router'
import { CheckCircle2, Clock, Laptop, ShieldAlert } from 'lucide-react'
import { useEffect, useRef, useState, type KeyboardEvent } from 'react'
import { api, ApiError, unwrap, type Schemas } from '@/api/client'
import { mcpPolicyQuery, meQuery, setupStatusQuery } from '@/api/queries'
import { ForcePasswordChange } from '@/components/app/force-password-change'
import { ThemeToggle } from '@/components/app/theme-toggle'
import { OrgMark } from '@hoplet/ui/app/logo'
import { Badge } from '@hoplet/ui/badge'
import { Banner, BannerDescription } from '@hoplet/ui/banner'
import { Button } from '@/components/ui/button'
import { Skeleton } from '@/components/ui/skeleton'
import { Spinner } from '@/components/ui/spinner'
import { useSyncBranding } from '@/lib/branding'
import { isEnvBadgeColor } from '@/lib/preferences'
import {
  MCP_ROLE_OPTIONS,
  type McpConnectionRole,
} from '@hoplet/ui/lib/mcp-clients'
import { cn } from '@hoplet/ui/lib/utils'

type Role = Schemas['Role']

const ROLE_RANK: Record<Role, number> = {
  viewer: 0,
  developer: 1,
  admin: 2,
  owner: 3,
}

const CONSENT_ROLE_DESCRIPTIONS: Record<McpConnectionRole, string> = {
  viewer: 'See projects, apps, logs and settings. Secret values are never shown.',
  developer: 'Also deploy, restart, roll back and change apps.',
  admin: 'Also delete databases and backups, and adopt containers.',
}

function parseRequestParam(value: unknown): string | undefined {
  if (typeof value !== 'string') return undefined
  const trimmed = value.trim()
  return trimmed ? trimmed : undefined
}

function clampConnectionRole(role: Role, maxRole: Role): McpConnectionRole {
  const maxRank = Math.min(ROLE_RANK[maxRole], ROLE_RANK.admin)
  const targetRank = Math.min(ROLE_RANK[role], maxRank)
  if (targetRank >= ROLE_RANK.admin) return 'admin'
  if (targetRank >= ROLE_RANK.developer) return 'developer'
  return 'viewer'
}

export const Route = createFileRoute('/connect')({
  validateSearch: (search: Record<string, unknown>): { request?: string } => ({
    request: parseRequestParam(search.request),
  }),
  beforeLoad: async ({ context, location }) => {
    const [setupRes, meRes] = await Promise.allSettled([
      context.queryClient.ensureQueryData(setupStatusQuery),
      context.queryClient.ensureQueryData(meQuery),
    ])
    if (setupRes.status === 'rejected') throw setupRes.reason
    if (!setupRes.value.setup_complete) throw redirect({ to: '/setup' })
    if (meRes.status === 'rejected') {
      const e = meRes.reason
      if (e instanceof ApiError && e.status === 401) {
        const next = `${location.pathname}${location.searchStr}`
        throw redirect({ to: '/login', search: { next } })
      }
      throw e
    }
    return { me: meRes.value }
  },
  component: ConnectPage,
})

function ConnectPage() {
  const { request } = Route.useSearch()
  const { me: initialMe } = Route.useRouteContext()
  const queryClient = useQueryClient()
  const navigate = useNavigate()
  const { data: meData } = useQuery({ ...meQuery, initialData: initialMe })
  const me = meData ?? initialMe
  const currentHref = request ? `/connect?request=${encodeURIComponent(request)}` : '/connect'

  useSyncBranding({
    orgName: me.org.name,
    logoUrl: me.org.logo_url,
  })

  const [selectedRole, setSelectedRole] = useState<McpConnectionRole | null>(null)
  const [actionError, setActionError] = useState('')
  const [expiredDuringAction, setExpiredDuringAction] = useState(false)
  const [completed, setCompleted] = useState<'approved' | 'denied' | null>(null)
  const headingRef = useRef<HTMLHeadingElement | null>(null)
  const radioRefs = useRef<(HTMLButtonElement | null)[]>([])

  const canLoadRequest = !me.must_change_password && Boolean(request)

  const consentQuery = useQuery({
    queryKey: ['oauth', 'request', request ?? ''],
    queryFn: () =>
      unwrap(
        api.GET('/api/v1/oauth/requests/{id}', {
          params: { path: { id: request! } },
        }),
      ),
    enabled: canLoadRequest,
    staleTime: Infinity,
    refetchOnWindowFocus: false,
    retry: (count, error) => {
      if (error instanceof ApiError && error.status > 0 && error.status < 500) return false
      return count < 1
    },
  })

  const policyQuery = useQuery({
    ...mcpPolicyQuery,
    enabled: canLoadRequest,
  })

  const consent = consentQuery.data

  useEffect(() => {
    if (!consent || completed) return
    headingRef.current?.focus({ preventScroll: true })
  }, [consent, completed])

  const approve = useMutation({
    mutationFn: (role: McpConnectionRole) =>
      unwrap(
        api.POST('/api/v1/oauth/requests/{id}/approve', {
          params: { path: { id: request! } },
          body: { role },
        }),
      ),
    meta: { quietError: true },
    onSuccess: (res) => {
      setActionError('')
      setCompleted('approved')
      window.location.assign(res.redirect_to)
    },
    onError: (e) => {
      if (e instanceof ApiError && e.status === 404) {
        setExpiredDuringAction(true)
        return
      }
      setActionError(e.message)
    },
  })

  const deny = useMutation({
    mutationFn: () =>
      unwrap(
        api.POST('/api/v1/oauth/requests/{id}/deny', {
          params: { path: { id: request! } },
        }),
      ),
    meta: { quietError: true },
    onSuccess: (res) => {
      setActionError('')
      setCompleted('denied')
      window.location.assign(res.redirect_to)
    },
    onError: (e) => {
      if (e instanceof ApiError && e.status === 404) {
        setExpiredDuringAction(true)
        return
      }
      setActionError(e.message)
    },
  })

  const switchAccount = useMutation({
    mutationFn: () => unwrap(api.POST('/api/v1/auth/logout')),
    meta: { quietError: true },
    onSettled: async () => {
      queryClient.clear()
      await navigate({ to: '/login', search: { next: currentHref } })
    },
  })

  if (me.must_change_password) {
    return <ForcePasswordChange me={me} signOutNext={currentHref} />
  }

  const brandName = me.org.name.trim() || 'Hoplet'
  const envColor = isEnvBadgeColor(me.org.env_color) ? me.org.env_color : 'emerald'
  const isExpired =
    !request ||
    expiredDuringAction ||
    (consentQuery.error instanceof ApiError && consentQuery.error.status === 404)

  const allowedRoles = consent
    ? MCP_ROLE_OPTIONS.filter((opt) => ROLE_RANK[opt.value] <= Math.min(ROLE_RANK[consent.max_role], ROLE_RANK.admin))
    : []

  const effectiveRole: McpConnectionRole = consent
    ? selectedRole && allowedRoles.some((r) => r.value === selectedRole)
      ? selectedRole
      : clampConnectionRole(consent.suggested_role, consent.max_role)
    : 'viewer'

  const policy = policyQuery.data?.mcp_apply
  const policyNote =
    (effectiveRole === 'developer' || effectiveRole === 'admin') && policy === 'approval'
      ? 'Destructive config changes still wait for a person to approve them in Hoplet.'
      : (effectiveRole === 'developer' || effectiveRole === 'admin') && policy === 'deny'
        ? 'Config changes from connected apps are blocked by your server policy.'
        : null

  const busy = approve.isPending || deny.isPending || switchAccount.isPending || completed !== null

  function handleRoleKeyDown(e: KeyboardEvent<HTMLButtonElement>, index: number) {
    let next = -1
    if (e.key === 'ArrowDown' || e.key === 'ArrowRight') {
      next = (index + 1) % allowedRoles.length
    } else if (e.key === 'ArrowUp' || e.key === 'ArrowLeft') {
      next = (index - 1 + allowedRoles.length) % allowedRoles.length
    } else if (e.key === 'Home') {
      next = 0
    } else if (e.key === 'End') {
      next = allowedRoles.length - 1
    }
    if (next < 0) return
    e.preventDefault()
    setSelectedRole(allowedRoles[next].value)
    radioRefs.current[next]?.focus()
  }

  return (
    <div className="flex min-h-dvh flex-col bg-background">
      <header className="flex h-14 shrink-0 items-center justify-between px-4 sm:px-6">
        <div className="flex min-w-0 items-center gap-2.5">
          <OrgMark logoUrl={me.org.logo_url} name={brandName} className="size-7 shrink-0 rounded-lg" />
          <span className="truncate text-subtitle font-semibold tracking-tight text-foreground">
            {brandName}
          </span>
          {me.org.env_label ? (
            <Badge variant="solid" color={envColor} size="compact" className="shrink-0">
              {me.org.env_label}
            </Badge>
          ) : null}
        </div>
        <ThemeToggle />
      </header>

      <main className="flex flex-1 items-center justify-center px-4 py-8 sm:px-6">
        <div className="w-full max-w-[440px] rounded-xl border border-border/80 bg-card p-5 shadow-xs sm:p-6">
          {completed ? (
            <div className="space-y-3 py-2 text-center" role="status" aria-live="polite">
              <div className="mx-auto flex size-10 items-center justify-center rounded-full bg-surface text-foreground">
                <CheckCircle2 className="size-5 text-ok-text" aria-hidden />
              </div>
              <h1 className="text-title font-semibold tracking-[-0.02em] text-foreground">
                {completed === 'approved' ? 'Connection approved' : 'Connection cancelled'}
              </h1>
              <p className="text-body text-muted-foreground">You can close this tab.</p>
            </div>
          ) : isExpired ? (
            <div className="space-y-3 py-2">
              <div className="flex size-10 items-center justify-center rounded-lg bg-surface text-muted-foreground">
                <Clock className="size-5" aria-hidden />
              </div>
              <h1 className="text-title font-semibold tracking-[-0.02em] text-foreground">
                Connection request expired
              </h1>
              <p className="text-body leading-relaxed text-muted-foreground">
                This request expired, was already used, or remote MCP is turned off. Start again from the app you were connecting.
              </p>
            </div>
          ) : consentQuery.isPending ? (
            <div className="space-y-4" aria-busy="true" aria-label="Loading connection request">
              <Skeleton className="h-7 w-4/5" />
              <Skeleton className="h-5 w-full" />
              <div className="space-y-2 pt-2">
                <Skeleton className="h-16 w-full" />
                <Skeleton className="h-16 w-full" />
              </div>
              <div className="flex justify-end gap-2 pt-2">
                <Skeleton className="h-9 w-20" />
                <Skeleton className="h-9 w-24" />
              </div>
            </div>
          ) : consentQuery.isError ? (
            <div className="space-y-4 py-2">
              <div className="flex size-10 items-center justify-center rounded-lg bg-destructive-light text-fail-text">
                <ShieldAlert className="size-5" aria-hidden />
              </div>
              <div className="space-y-1.5" role="alert" aria-live="polite">
                <h1 className="text-title font-semibold tracking-[-0.02em] text-foreground">
                  Could not load request
                </h1>
                <p className="text-body leading-relaxed text-muted-foreground">
                  {consentQuery.error.message}
                </p>
              </div>
              <Button
                type="button"
                variant="outline"
                size="sm"
                onClick={() => void consentQuery.refetch()}
              >
                Try again
              </Button>
            </div>
          ) : consent ? (
            <div className="space-y-5">
              <div className="space-y-2">
                <h1
                  ref={headingRef}
                  tabIndex={-1}
                  className="text-title font-semibold tracking-[-0.02em] text-foreground focus:outline-none [overflow-wrap:anywhere]"
                >
                  Connect {consent.client_name} to {brandName}
                </h1>
                <p className="text-body leading-relaxed text-muted-foreground">
                  You will be sent back to{' '}
                  <code className="rounded bg-surface px-1.5 py-0.5 font-mono text-body font-semibold text-foreground break-all">
                    {consent.client_host}
                  </code>
                </p>
              </div>

              {consent.local ? (
                <Banner status="info" contrast="low" size="compact" icon={Laptop}>
                  <BannerDescription>
                    This connects an app running on this computer. Continue only if you started it yourself.
                  </BannerDescription>
                </Banner>
              ) : !consent.verified ? (
                <Banner status="warning" contrast="high" size="compact">
                  <BannerDescription>
                    This app name is not verified. Continue only if you just started this from that site.
                  </BannerDescription>
                </Banner>
              ) : null}

              <fieldset className="space-y-2">
                <legend className="text-caption font-medium text-muted-foreground">Access</legend>
                <div role="radiogroup" aria-label="Access level" className="space-y-2">
                  {allowedRoles.map((opt, index) => {
                    const checked = effectiveRole === opt.value
                    const descId = `connect-role-desc-${opt.value}`
                    const description = CONSENT_ROLE_DESCRIPTIONS[opt.value] ?? opt.description
                    return (
                      <button
                        key={opt.value}
                        ref={(el) => {
                          radioRefs.current[index] = el
                        }}
                        type="button"
                        role="radio"
                        aria-checked={checked}
                        aria-describedby={descId}
                        tabIndex={checked ? 0 : -1}
                        disabled={busy}
                        onClick={() => {
                          setSelectedRole(opt.value)
                          setActionError('')
                        }}
                        onKeyDown={(e) => handleRoleKeyDown(e, index)}
                        className={cn(
                          'flex w-full items-start gap-3 rounded-lg p-3 text-left transition-[box-shadow,background-color] duration-150 outline-none',
                          'shadow-[0_0_0_1px_var(--border)] focus-visible:ring-2 focus-visible:ring-[color:var(--focus-ring)] disabled:cursor-not-allowed disabled:opacity-60',
                          checked ? 'bg-tint shadow-[0_0_0_1.5px_var(--foreground)]' : 'hover:bg-hover',
                        )}
                      >
                        <span
                          aria-hidden="true"
                          className={cn(
                            'mt-0.5 flex size-4 shrink-0 items-center justify-center rounded-full border transition-colors',
                            checked ? 'border-foreground' : 'border-border',
                          )}
                        >
                          {checked ? <span className="size-2 rounded-full bg-foreground" /> : null}
                        </span>
                        <span className="min-w-0 flex-1">
                          <span className="block text-body font-medium text-foreground">
                            {opt.label}
                          </span>
                          <span id={descId} className="mt-0.5 block text-caption leading-snug text-muted-foreground">
                            {description}
                          </span>
                        </span>
                      </button>
                    )
                  })}
                </div>
                {policyNote ? (
                  <p className="pt-1 text-caption leading-snug text-muted-foreground">
                    {policyNote}
                  </p>
                ) : null}
              </fieldset>

              <div aria-live="polite">
                {actionError ? (
                  <div
                    role="alert"
                    className="rounded-lg border border-fail/30 bg-destructive-light px-3 py-2 text-body text-fail-text"
                  >
                    {actionError}
                  </div>
                ) : null}
              </div>

              <div className="flex flex-wrap items-center justify-between gap-2 border-t border-border/75 pt-4 text-caption text-muted-foreground">
                <span className="min-w-0 truncate">
                  Signed in as <span className="font-medium text-foreground">{me.user.email}</span>
                </span>
                <button
                  type="button"
                  disabled={busy}
                  onClick={() => switchAccount.mutate()}
                  className="shrink-0 rounded-sm font-medium text-foreground underline underline-offset-4 transition-colors hover:text-primary focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-[color:var(--focus-ring)] disabled:cursor-not-allowed disabled:opacity-50"
                >
                  Switch account
                </button>
              </div>

              <div className="flex flex-col-reverse gap-2 sm:flex-row sm:justify-end">
                <Button
                  type="button"
                  variant="outline"
                  disabled={busy}
                  onClick={() => {
                    setActionError('')
                    deny.mutate()
                  }}
                >
                  {deny.isPending ? <Spinner data-icon="inline-start" /> : null}
                  Cancel
                </Button>
                <Button
                  type="button"
                  disabled={busy}
                  onClick={() => {
                    setActionError('')
                    approve.mutate(effectiveRole)
                  }}
                >
                  {approve.isPending ? <Spinner data-icon="inline-start" /> : null}
                  Connect
                </Button>
              </div>
            </div>
          ) : null}
        </div>
      </main>
    </div>
  )
}
