import { Lock, ShieldCheck, Terminal } from 'lucide-react'
import { motion, useReducedMotion } from 'motion/react'
import type { ReactNode } from 'react'
import type { Schemas } from '@/api/client'
import { OrgMark } from '@rig/ui/app/logo'
import { ThemeToggle } from '@/components/app/theme-toggle'
import { Badge } from '@rig/ui/badge'
import { isEnvBadgeColor } from '@/lib/preferences'
import { cn } from '@rig/ui/lib/utils'

export interface AuthLayoutProps {
  mode: 'login' | 'setup'
  title: string
  description?: ReactNode
  eyebrow?: string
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
  eyebrow,
  branding,
  children,
}: AuthLayoutProps) {
  const reduceMotion = useReducedMotion()
  const brandName = branding?.org_name?.trim() || 'Rig'
  const logoUrl = branding?.logo_url ?? null
  const envLabel = branding?.env_label ?? null
  const envColor = isEnvBadgeColor(branding?.env_color) ? branding.env_color : 'emerald'

  return (
    <div className="grid min-h-dvh bg-background lg:grid-cols-[minmax(0,0.88fr)_minmax(0,1.12fr)]">
      {/* Left context panel */}
      <aside className="relative hidden flex-col justify-between overflow-hidden border-r border-border/80 bg-surface p-10 xl:p-14 lg:flex">
        {/* Subtle hairline grid */}
        <div
          aria-hidden="true"
          className="pointer-events-none absolute inset-0 opacity-[0.32] dark:opacity-[0.2]"
          style={{
            backgroundImage:
              'linear-gradient(to right, var(--border) 1px, transparent 1px), linear-gradient(to bottom, var(--border) 1px, transparent 1px)',
            backgroundSize: '48px 48px',
            maskImage: 'radial-gradient(ellipse 80% 70% at 30% 35%, #000 20%, transparent 100%)',
            WebkitMaskImage: 'radial-gradient(ellipse 80% 70% at 30% 35%, #000 20%, transparent 100%)',
          }}
        />

        {/* Top brand bar */}
        <div className="relative z-10 flex items-center justify-between gap-4">
          <div className="flex min-w-0 items-center gap-3">
            <OrgMark logoUrl={logoUrl} name={brandName} className="size-8 rounded-lg shadow-xs" />
            <div className="flex min-w-0 items-center gap-2">
              <span className="truncate text-[15px] font-semibold tracking-tight text-foreground">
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
          {mode !== 'setup' ? (
            <p className="mb-3 font-mono text-[11.5px] font-medium tracking-wider text-muted-foreground uppercase">
              Self-hosted control plane
            </p>
          ) : null}

          <h2 className="text-[28px] leading-[1.16] font-semibold tracking-[-0.025em] text-foreground xl:text-[30px] text-balance">
            {mode === 'setup'
              ? 'Claim this server and initialize your workspace.'
              : branding?.org_name
                ? `${branding.org_name} control plane.`
                : 'Rig control plane.'}
          </h2>

          <p className="mt-3 text-[14px] leading-relaxed text-muted-foreground text-pretty">
            {mode === 'setup'
              ? 'All application state, databases, and encryption keys remain on this host.'
              : 'Self-hosted on this server. Sign in with your workspace credentials or connect via Rig Desktop and the CLI.'}
          </p>

          {mode === 'setup' ? <SetupChecklist /> : null}
        </motion.div>

        {/* Bottom capability strip */}
        <div className="relative z-10 flex flex-wrap items-center gap-x-5 gap-y-2 border-t border-border/70 pt-5 text-[12px] text-muted-foreground">
          <span className="inline-flex items-center gap-1.5">
            <ShieldCheck className="size-3.5 text-primary" />
            2FA &amp; audit logging
          </span>
          <span className="inline-flex items-center gap-1.5">
            <Lock className="size-3.5 text-primary" />
            Automatic HTTPS
          </span>
          <span className="inline-flex items-center gap-1.5">
            <Terminal className="size-3.5 text-primary" />
            CLI &amp; MCP ready
          </span>
        </div>
      </aside>

      {/* Right auth form panel */}
      <div className="flex min-h-dvh flex-col bg-background">
        <header className="flex h-14 shrink-0 items-center justify-between px-5 sm:px-8">
          <div className="flex min-w-0 items-center gap-2.5 lg:invisible">
            <OrgMark logoUrl={logoUrl} name={brandName} className="size-7 rounded-lg" />
            <span className="truncate text-[14.5px] font-semibold tracking-tight text-foreground">
              {brandName}
            </span>
            {envLabel ? (
              <Badge variant="solid" color={envColor} size="compact">
                {envLabel}
              </Badge>
            ) : null}
          </div>
          <ThemeToggle />
        </header>

        <main className="flex flex-1 items-center justify-center px-5 py-8 sm:px-8">
          <motion.div
            initial={reduceMotion ? false : { opacity: 0, y: 8 }}
            animate={{ opacity: 1, y: 0 }}
            transition={{ duration: 0.25, ease: [0.22, 1, 0.36, 1] }}
            className="w-full max-w-[400px]"
          >
            {eyebrow ? (
              <p className="mb-2 text-[12px] font-medium tracking-wide text-primary uppercase">
                {eyebrow}
              </p>
            ) : null}
            <h1 className="text-[22px] font-semibold tracking-[-0.02em] text-foreground">{title}</h1>
            {description ? (
              <p className="mt-1.5 mb-6 text-[13.5px] leading-relaxed text-muted-foreground">{description}</p>
            ) : (
              <div className="mb-6" />
            )}
            {children}
          </motion.div>
        </main>

        <footer className="flex h-12 shrink-0 items-center justify-between px-5 text-[11.5px] text-muted-foreground sm:px-8">
          <span>{brandName}</span>
          <span className="font-mono">Self-hosted</span>
        </footer>
      </div>
    </div>
  )
}

function SetupChecklist() {
  const steps = [
    {
      num: '01',
      title: 'Create owner account',
      body: 'Initialize your organization and first owner credentials.',
      active: true,
    },
    {
      num: '02',
      title: 'Deploy apps & databases',
      body: 'Connect GitHub, pull container images, or launch managed databases.',
      active: false,
    },
    {
      num: '03',
      title: 'Configure domains & access',
      body: 'Caddy manages HTTPS certificates automatically with scoped access modes.',
      active: false,
    },
  ]

  return (
    <div className="mt-7 space-y-2.5">
      {steps.map((step) => (
        <div
          key={step.num}
          className={cn(
            'flex items-start gap-3.5 rounded-xl border px-4 py-3',
            step.active
              ? 'border-primary/40 bg-card shadow-[var(--shadow-2)]'
              : 'border-border/75 bg-card/60',
          )}
        >
          <span
            className={cn(
              'mt-0.5 grid size-6 shrink-0 place-items-center rounded-md font-mono text-[11px] font-semibold',
              step.active
                ? 'bg-primary text-primary-foreground'
                : 'bg-surface text-muted-foreground ring-1 ring-border',
            )}
          >
            {step.num}
          </span>
          <div className="min-w-0 flex-1">
            <div className="flex items-center justify-between gap-2 text-[13px] font-medium text-foreground">
              <span>{step.title}</span>
              {step.active ? (
                <span className="inline-flex items-center gap-1.5 font-mono text-[10.5px] font-medium text-primary">
                  <span className="size-1.5 rounded-full bg-primary" aria-hidden="true" />
                  Current
                </span>
              ) : null}
            </div>
            <p className="mt-0.5 text-[12px] leading-relaxed text-muted-foreground">{step.body}</p>
          </div>
        </div>
      ))}
    </div>
  )
}
