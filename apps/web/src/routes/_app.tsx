import { ApprovalPrompt } from '@hoplet/ui/app/approvals'
import { useQuery, useSuspenseQuery } from '@tanstack/react-query'
import { Link, Outlet, createFileRoute, redirect, useLocation, useMatches, useNavigate } from '@tanstack/react-router'
import { ChevronLeft } from 'lucide-react'
import { Fragment, useEffect, useRef, useState } from 'react'
import { approvalsQuery } from '@/api/approvals'
import { ApiError } from '@/api/client'
import { meQuery, setupStatusQuery } from '@/api/queries'
import { AppSidebar } from '@/components/app/app-sidebar'
import { CommandMenu } from '@/components/app/command-menu'
import { DiskBanner } from '@/components/app/disk-banner'
import { ForcePasswordChange } from '@/components/app/force-password-change'
import { JobIsland } from '@/components/app/job-island'
import { TelemetryBar, useCountScreens } from '@/components/app/telemetry'
import { ThemeToggle } from '@/components/app/theme-toggle'
import {
  Breadcrumb,
  BreadcrumbItem,
  BreadcrumbLink,
  BreadcrumbList,
  BreadcrumbPage,
} from '@hoplet/ui/breadcrumb'
import {
  SIDEBAR_COOKIE_NAME,
  SidebarInset,
  SidebarProvider,
  SidebarTrigger,
  useSidebar,
} from '@hoplet/ui/sidebar'
import { useSyncBranding } from '@/lib/branding'
import { hasRole } from '@/lib/nav'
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
        const next = `${location.pathname}${location.searchStr}`
        throw redirect({ to: '/login', search: next === '/' ? {} : { next } })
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
  useCountScreens(!me.must_change_password)
  const approvals = useQuery({ ...approvalsQuery, enabled: !me.must_change_password })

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
          {pathname.startsWith('/approvals') ? null : (
            <div className="px-4 pt-3 empty:hidden md:px-8">
              <ApprovalPrompt
                approvals={approvals.data}
                onReview={(planId) => void navigate({ to: '/approvals/{-$planId}', params: { planId } })}
              />
            </div>
          )}
          {hasRole(me.role, 'admin') ? <TelemetryBar /> : null}
          <Outlet />
        </div>
      </SidebarInset>
    </SidebarProvider>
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
