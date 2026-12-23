import { Lock, ShieldCheck, Terminal } from 'lucide-react'
import { motion, useReducedMotion } from 'motion/react'
import type { ReactNode } from 'react'
import type { Schemas } from '@/api/client'
import { OrgMark } from '@hoplet/ui/app/logo'
import { ThemeToggle } from '@/components/app/theme-toggle'
import { Badge } from '@hoplet/ui/badge'
import { isEnvBadgeColor } from '@/lib/preferences'
import { cn } from '@hoplet/ui/lib/utils'

export interface AuthLayoutProps {
  mode: 'login' | 'setup'
  title: string
  description?: ReactNode
  branding?: Schemas['PublicBranding'] | null
  children: ReactNode
}

/**
 * Split-screen layout for signed-out screens (Login & Initial Setup):
 * - Left: brand identity and quiet operational context.
 * - Right: focused auth form with clean hierarchy and theme toggle.
 */
export function AuthLayout({
  mode,
  title,
  description,
  branding,
  children,
}: AuthLayoutProps) {
  const reduceMotion = useReducedMotion()
  const brandName = branding?.org_name?.trim() || 'Hoplet'
  const logoUrl = branding?.logo_url ?? null
  const envLabel = branding?.env_label ?? null
  const envColor = isEnvBadgeColor(branding?.env_color) ? branding.env_color : 'emerald'

  return (
    <div className="grid min-h-dvh bg-background lg:grid-cols-[minmax(0,0.88fr)_minmax(0,1.12fr)]">
      {/* Left context panel */}
      <aside className="relative hidden flex-col justify-between overflow-hidden border-r border-border/80 bg-surface p-10 xl:p-14 lg:flex">
        {/* Top brand bar */}
        <div className="relative z-10 flex items-center justify-between gap-4">
          <div className="flex min-w-0 items-center gap-3">
            <OrgMark logoUrl={logoUrl} name={brandName} className="size-8 rounded-lg shadow-xs" />
            <div className="flex min-w-0 items-center gap-2">
              <span className="truncate text-subtitle font-semibold tracking-tight text-foreground">
                {brandName}
              </span>
              {envLabel ? (
                <Badge variant="solid" color={envColor} size="compact">
                  {envLabel}
                </Badge>
              ) : null}
            </div>
          </div>
        </div>

        {/* Center editorial content */}
        <motion.div
          initial={reduceMotion ? false : { opacity: 0, y: 10 }}
          animate={{ opacity: 1, y: 0 }}
          transition={{ duration: 0.3, ease: [0.22, 1, 0.36, 1] }}
          className="relative z-10 mx-auto my-auto w-full max-w-md py-8"
        >
          <h2 className="text-display font-semibold tracking-[-0.025em] text-foreground text-balance">
            {mode === 'setup'
              ? 'Claim this server and initialize your workspace'
              : branding?.org_name
                ? `${branding.org_name} control plane`
                : 'Hoplet control plane'}
          </h2>

          <p className="mt-3 text-body leading-relaxed text-muted-foreground text-pretty">
            {mode === 'setup'
              ? 'All application state, databases, and encryption keys remain on this host.'
              : 'Self-hosted on this server. Sign in with your workspace credentials or connect via Hoplet Desktop and the CLI.'}
          </p>

          {mode === 'setup' ? <SetupChecklist /> : null}
        </motion.div>

        {/* Bottom capability strip */}
        <div className="relative z-10 flex flex-wrap items-center gap-x-5 gap-y-2 border-t border-border/70 pt-5 text-caption text-muted-foreground">
          <span className="inline-flex items-center gap-1.5">
            <ShieldCheck className="size-3.5 text-muted-foreground" aria-hidden />
            2FA &amp; audit logging
          </span>
          <span className="inline-flex items-center gap-1.5">
            <Lock className="size-3.5 text-muted-foreground" aria-hidden />
            Automatic HTTPS
          </span>
          <span className="inline-flex items-center gap-1.5">
            <Terminal className="size-3.5 text-muted-foreground" aria-hidden />
            CLI &amp; MCP ready
          </span>
        </div>
      </aside>

      {/* Right auth form panel */}
      <div className="flex min-h-dvh flex-col bg-background">
        <header className="flex h-14 shrink-0 items-center justify-between px-5 sm:px-8">
          <div className="flex min-w-0 items-center gap-2.5 lg:hidden">
            <OrgMark logoUrl={logoUrl} name={brandName} className="size-7 rounded-lg" />
            <span className="truncate text-subtitle font-semibold tracking-tight text-foreground">
              {brandName}
            </span>
            {envLabel ? (
              <Badge variant="solid" color={envColor} size="compact">
                {envLabel}
              </Badge>
            ) : null}
          </div>
          <div className="ml-auto">
            <ThemeToggle />
          </div>
        </header>

        <main className="flex flex-1 items-center justify-center px-5 py-8 sm:px-8">
          <motion.div
            initial={reduceMotion ? false : { opacity: 0, y: 8 }}
            animate={{ opacity: 1, y: 0 }}
            transition={{ duration: 0.25, ease: [0.22, 1, 0.36, 1] }}
            className="w-full max-w-[400px]"
          >
            <h1 className="text-title font-semibold tracking-[-0.02em] text-foreground">{title}</h1>
            {description ? (
              <p className="mt-1.5 mb-6 text-body leading-relaxed text-muted-foreground">{description}</p>
            ) : (
              <div className="mb-6" />
            )}
            {children}
          </motion.div>
        </main>

        <footer className="flex h-12 shrink-0 items-center justify-between px-5 text-caption text-muted-foreground sm:px-8">
          <span>{brandName}</span>
          <span>Self-hosted</span>
        </footer>
      </div>
    </div>
  )
}

function SetupChecklist() {
  const steps = [
    {
      title: 'Create owner account',
      body: 'Initialize your organization and first owner credentials.',
      active: true,
    },
    {
      title: 'Deploy apps & databases',
      body: 'Connect GitHub, pull container images, or launch managed databases.',
      active: false,
    },
    {
      title: 'Configure domains & access',
      body: 'Caddy manages HTTPS certificates automatically with scoped access modes.',
      active: false,
    },
  ]

  return (
    <ul className="mt-7 divide-y divide-border/70 border-y border-border/70">
      {steps.map((step) => (
        <li key={step.title} className="py-3">
          <div className="flex items-center justify-between gap-2">
            <span
              className={cn(
                'text-body font-medium',
                step.active ? 'text-foreground' : 'text-muted-foreground',
              )}
            >
              {step.title}
            </span>
          </div>
          <p className="mt-0.5 text-caption leading-relaxed text-muted-foreground">{step.body}</p>
        </li>
      ))}
    </ul>
  )
}
