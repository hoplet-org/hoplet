import { useMutation, useQueryClient, useSuspenseQuery } from '@tanstack/react-query'
import { Link, Outlet, createFileRoute, redirect, useLocation, useMatches, useNavigate } from '@tanstack/react-router'
import { ChevronLeft } from 'lucide-react'
import { Fragment, useEffect, useRef, useState, type FormEvent } from 'react'
import { api, ApiError, unwrap, type Schemas } from '@/api/client'
import { meQuery, setupStatusQuery } from '@/api/queries'
import { AppSidebar } from '@/components/app/app-sidebar'
import { AuthLayout } from '@/components/app/auth-layout'
import { CommandMenu } from '@/components/app/command-menu'
import { DiskBanner } from '@/components/app/disk-banner'
import { JobIsland } from '@/components/app/job-island'
import { ThemeToggle } from '@/components/app/theme-toggle'
import {
  Breadcrumb,
  BreadcrumbItem,
  BreadcrumbLink,
  BreadcrumbList,
  BreadcrumbPage,
} from '@hoplet/ui/breadcrumb'
import { Field, FieldDescription, FieldError, FieldGroup, FieldLabel } from '@hoplet/ui/field'
import { PasswordInput } from '@hoplet/ui/password-input'
import {
  SIDEBAR_COOKIE_NAME,
  SidebarInset,
  SidebarProvider,
  SidebarTrigger,
  useSidebar,
} from '@hoplet/ui/sidebar'
import { Button } from '@/components/ui/button'
import { Spinner } from '@/components/ui/spinner'
import { useSyncBranding } from '@/lib/branding'
import { usePreferences } from '@/lib/preferences'
import { useServerEvents } from '@/hooks/use-server-events'

declare module '@tanstack/react-router' {
  interface StaticDataRouteOption {
    /** Breadcrumb label for this route. */
    crumb?: string
  }
}

function readSidebarCookie(): boolean {
  if (typeof document === 'undefined') return true
  const match = document.cookie
    .split('; ')
    .find((entry) => entry.startsWith(`${SIDEBAR_COOKIE_NAME}=`))
  if (!match) return true
  return match.slice(SIDEBAR_COOKIE_NAME.length + 1) !== 'false'
}

export const Route = createFileRoute('/_app')({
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
        throw redirect({ to: '/login', search: location.pathname === '/' ? {} : { next: location.pathname } })
      }
      throw e
    }
  },
  component: AppLayout,
})

function focusPageHeading(waitForMobileDrawer: boolean): () => void {
  if (typeof document === 'undefined') return () => {}
  let cancelled = false
  let timer: number | undefined
  let raf: number | undefined
  const started = performance.now()
  let waitedAfterDrawer = false

  const attempt = () => {
    if (cancelled) return
    const drawerOpen = document.querySelector('[data-sidebar="sidebar"][data-mobile="true"]')
    if (waitForMobileDrawer && drawerOpen && performance.now() - started < 600) {
      timer = window.setTimeout(attempt, 32)
      return
    }
    if (waitForMobileDrawer && !waitedAfterDrawer) {
      // Let the drawer dialog finish its unmount focus-restore before moving focus to the heading.
      waitedAfterDrawer = true
      timer = window.setTimeout(() => {
        raf = window.requestAnimationFrame(attempt)
      }, 24)
      return
    }
    const heading = document.querySelector<HTMLElement>('#main h1, [data-slot="sidebar-inset"] h1')
    if (!heading) {
      if (performance.now() - started < 600) {
        raf = window.requestAnimationFrame(attempt)
      }
      return
    }
    if (!heading.hasAttribute('tabindex')) {
      heading.setAttribute('tabindex', '-1')
    }
    heading.classList.add('focus:outline-none', 'scroll-mt-14')
    heading.focus({ preventScroll: true })
  }

  raf = window.requestAnimationFrame(attempt)
  return () => {
    cancelled = true
    if (timer !== undefined) window.clearTimeout(timer)
    if (raf !== undefined) window.cancelAnimationFrame(raf)
  }
}

function RouteFocusManager({ mobileNavigation }: { mobileNavigation: number }) {
  const { pathname } = useLocation()
  const { openMobile, setOpenMobile } = useSidebar()
  const prevPathRef = useRef(pathname)
  const openMobileRef = useRef(openMobile)
  openMobileRef.current = openMobile
  const previousNavigation = useRef(mobileNavigation)

  useEffect(() => {
    const fromDrawer = previousNavigation.current !== mobileNavigation
    if (!fromDrawer && prevPathRef.current === pathname) return
    previousNavigation.current = mobileNavigation
    prevPathRef.current = pathname
    if (openMobileRef.current) setOpenMobile(false)
    return focusPageHeading(fromDrawer || openMobileRef.current || !!document.querySelector('[data-sidebar="sidebar"][data-mobile="true"]'))
  }, [pathname, mobileNavigation, setOpenMobile])

  return null
}

function AppLayout() {
  const { data: me } = useSuspenseQuery(meQuery)
  const { prefs } = usePreferences()
  const { pathname } = useLocation()
  const navigate = useNavigate()
  const [mobileNavigation, setMobileNavigation] = useState(0)
  const [initialSidebarOpen] = useState(readSidebarCookie)

  useSyncBranding({
    orgName: me.org.name,
    logoUrl: me.org.logo_url,
  })
  useServerEvents(!me.must_change_password)

  // Apply preferred default home once per browser tab session when opening `/`,
  // while still letting the user click Overview in the sidebar anytime.
  useEffect(() => {
    try {
      if (sessionStorage.getItem('hoplet-home-applied')) return
      sessionStorage.setItem('hoplet-home-applied', '1')
    } catch {
      return
    }
    if (pathname === '/' && prefs.defaultHome !== '/') {
      void navigate({ to: prefs.defaultHome, replace: true })
    }
  }, [pathname, prefs.defaultHome, navigate])

  if (me.must_change_password) {
    return <ForcePasswordChange me={me} />
  }

  return (
    <SidebarProvider defaultOpen={initialSidebarOpen} persist peek={prefs.sidebarPeek}>
      <a
        href="#main"
        className="sr-only focus:not-sr-only focus:absolute focus:top-2 focus:left-2 focus:z-50 focus:rounded-md focus:bg-foreground focus:px-3 focus:py-1.5 focus:text-background"
      >
        Skip to content
      </a>
      <RouteFocusManager mobileNavigation={mobileNavigation} />
      <AppSidebar me={me} onMobileNavigate={() => setMobileNavigation((n) => n + 1)} />
      <SidebarInset className="min-w-0 bg-background">
        <header className="sticky top-0 z-20 flex h-12 shrink-0 items-center gap-2 border-b border-border/75 bg-background px-3">
          <SidebarTrigger className="pointer-coarse:size-11" />
          <Crumbs />
          <div className="ml-auto flex items-center gap-1.5">
            <JobIsland />
            <CommandMenu me={me} />
            <ThemeToggle />
          </div>
        </header>
        <div id="main" tabIndex={-1} className="min-w-0 flex-1 focus:outline-none">
          <DiskBanner />
          <Outlet />
        </div>
      </SidebarInset>
    </SidebarProvider>
  )
}

function ForcePasswordChange({ me }: { me: Schemas['Me'] }) {
  const queryClient = useQueryClient()
  const navigate = useNavigate()
  const [error, setError] = useState('')
  const [mismatch, setMismatch] = useState(false)

  const change = useMutation({
    mutationFn: (body: Schemas['ChangePasswordRequest']) =>
      unwrap(api.POST('/api/v1/auth/password', { body })),
    meta: { quietError: true, success: 'Password updated' },
    onSuccess: async () => {
      await queryClient.invalidateQueries({ queryKey: meQuery.queryKey })
    },
    onError: (e) => setError(e.message),
  })

  const signOut = useMutation({
    mutationFn: () => unwrap(api.POST('/api/v1/auth/logout')),
    onSettled: async () => {
      queryClient.clear()
      await navigate({ to: '/login' })
    },
  })

  function submit(e: FormEvent<HTMLFormElement>) {
    e.preventDefault()
    setError('')
    const form = new FormData(e.currentTarget)
    const next = String(form.get('new') ?? '')
    if (next !== String(form.get('confirm') ?? '')) {
      setMismatch(true)
      return
    }
    setMismatch(false)
    change.mutate({ current_password: String(form.get('current') ?? ''), new_password: next })
  }

  return (
    <AuthLayout
      mode="login"
      title="Set a permanent password"
      description={`Signed in as ${me.user.email} with a temporary password. Choose a new password to continue.`}
      branding={{
        org_name: me.org.name,
        logo_url: me.org.logo_url ?? null,
        accent_color: me.org.accent_color ?? 'emerald',
        env_label: me.org.env_label ?? null,
        env_color: me.org.env_color ?? null,
      }}
    >
      <form onSubmit={submit} className="space-y-4">
        <FieldGroup>
          <Field>
            <FieldLabel htmlFor="fpw-current">Temporary password</FieldLabel>
            <PasswordInput
              id="fpw-current"
              name="current"
              required
              autoFocus
              autoComplete="current-password"
            />
          </Field>
          <Field>
            <FieldLabel htmlFor="fpw-new">New password</FieldLabel>
            <PasswordInput
              id="fpw-new"
              name="new"
              required
              minLength={10}
              autoComplete="new-password"
            />
            <FieldDescription>At least 10 characters.</FieldDescription>
          </Field>
          <Field data-invalid={mismatch || undefined}>
            <FieldLabel htmlFor="fpw-confirm">Repeat new password</FieldLabel>
            <PasswordInput
              id="fpw-confirm"
              name="confirm"
              required
              autoComplete="new-password"
              aria-invalid={mismatch || undefined}
              onChange={() => mismatch && setMismatch(false)}
            />
            {mismatch ? <FieldError>The two new passwords do not match.</FieldError> : null}
          </Field>
          {error ? (
            <div role="alert" className="rounded-lg border border-fail/30 bg-destructive-light px-3 py-2 text-body text-fail-text">
              {error}
            </div>
          ) : null}
          <Button type="submit" size="lg" className="w-full" disabled={change.isPending}>
            {change.isPending ? <Spinner data-icon="inline-start" /> : null}
            Update password and continue
          </Button>
          <Button
            type="button"
            variant="ghost"
            size="sm"
            className="w-full"
            disabled={signOut.isPending}
            onClick={() => signOut.mutate()}
          >
            Sign out
          </Button>
        </FieldGroup>
      </form>
    </AuthLayout>
  )
}

function Crumbs() {
  const crumbs = useMatches()
    .flatMap((m) => {
      // A loader can name its parents too, so a page outside a layout route
      // (an app, a project) still reads Projects › project › app.
      const data = m.loaderData as { crumb?: string; parents?: { label: string; to: string }[] } | undefined
      return [...(data?.parents ?? []), { label: data?.crumb ?? m.staticData.crumb, to: m.pathname }]
    })
    .filter((c): c is { label: string; to: string } => Boolean(c.label))
    // Nested matches can repeat a parent path; keep the deepest label.
    .filter((c, i, all) => all.findLastIndex((o) => o.to === c.to) === i)

  // Avoid repeating top-level page headings directly above their own <h1>.
  if (crumbs.length <= 1) return null

  const parent = crumbs[crumbs.length - 2]!

  return (
    <>
      <Link
        to={parent.to}
        className="inline-flex min-w-0 items-center gap-1 rounded-md py-1 pr-2 text-caption font-medium text-muted-foreground transition-colors hover:text-foreground focus-visible:ring-2 focus-visible:ring-[color:var(--focus-ring)] focus-visible:outline-none md:hidden"
      >
        <ChevronLeft className="size-4 shrink-0" strokeWidth={1.75} aria-hidden="true" />
        <span className="truncate">{parent.label}</span>
      </Link>
      <Breadcrumb size="compact" className="hidden min-w-0 md:flex">
        <BreadcrumbList className="flex-nowrap">
          {crumbs.map((c, i) => {
            const last = i === crumbs.length - 1
            return (
              <Fragment key={c.to}>
                <BreadcrumbItem className={last ? 'min-w-0' : undefined}>
                  {last ? (
                    <BreadcrumbPage className="truncate">{c.label}</BreadcrumbPage>
                  ) : (
                    <BreadcrumbLink render={<Link to={c.to} />}>{c.label}</BreadcrumbLink>
                  )}
                </BreadcrumbItem>
              </Fragment>
            )
          })}
        </BreadcrumbList>
      </Breadcrumb>
    </>
  )
}
