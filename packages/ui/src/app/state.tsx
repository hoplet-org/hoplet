import type { LucideIcon } from 'lucide-react'
import type { ReactNode } from 'react'
import { Badge } from '../components/badge'
import { cn } from '../lib/utils'

export type Tone = 'ok' | 'busy' | 'warn' | 'fail' | 'idle'

const BADGE_COLOR: Record<Tone, 'emerald' | 'blue' | 'amber' | 'red' | 'gray'> = {
  ok: 'emerald',
  busy: 'blue',
  warn: 'amber',
  fail: 'red',
  idle: 'gray',
}

export function statusTone(status: string): Tone {
  switch (status.toLowerCase()) {
    case 'running':
    case 'online':
    case 'succeeded':
    case 'completed':
    case 'connected':
    case 'streaming':
      return 'ok'
    case 'deploying':
    case 'building':
    case 'queued':
    case 'connecting':
      return 'busy'
    case 'degraded':
    case 'warning':
      return 'warn'
    case 'failed':
    case 'crashed':
    case 'error':
    case 'unauthorized':
    case 'tls_mismatch':
      return 'fail'
    default:
      return 'idle'
  }
}

/** A state dot with its label, built on Fluid's Badge. Color never carries meaning alone. */
export function Status({
  tone,
  children,
  className,
  variant = 'ghost',
  size = 'default',
}: {
  tone: Tone
  children: ReactNode
  className?: string
  variant?: 'ghost' | 'dot' | 'solid'
  size?: 'default' | 'compact'
}) {
  return (
    <Badge
      variant={variant}
      color={BADGE_COLOR[tone]}
      size={size}
      className={cn(
        'font-normal',
        size === 'compact'
          ? 'text-[length:var(--fs-caption,0.75rem)] leading-[var(--lh-caption,1rem)]'
          : 'text-[length:var(--fs-body,0.8125rem)] leading-[var(--lh-body,1.25rem)]',
        tone === 'busy' && '[&>span:first-child]:animate-pulse',
        className,
      )}
    >
      {children}
    </Badge>
  )
}

export function EmptyState({
  icon: Icon,
  title,
  children,
  action,
  bordered = false,
  className,
}: {
  icon: LucideIcon
  title: string
  children?: ReactNode
  action?: ReactNode
  /** Add a dashed outer frame for standalone page-level empty states. */
  bordered?: boolean
  className?: string
}) {
  return (
    <div
      className={cn(
        'flex flex-col items-center justify-center px-6 py-10 text-center',
        bordered && 'rounded-xl border border-dashed border-border/90 bg-card/50 py-12',
        className,
      )}
    >
      <Icon className="mb-3 size-5 text-muted-foreground" strokeWidth={1.75} aria-hidden />
      <div className="text-subtitle font-medium tracking-tight text-foreground">{title}</div>
      {children ? (
        <p className="mt-1.5 max-w-md text-body text-muted-foreground">
          {children}
        </p>
      ) : null}
      {action ? (
        <div className="mt-4 flex flex-wrap items-center justify-center gap-2">{action}</div>
      ) : null}
    </div>
  )
}
