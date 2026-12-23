import type { LucideIcon } from 'lucide-react'
import { motion, useReducedMotion } from 'motion/react'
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

const STACK_TRANSITION = { duration: 0.2, ease: 'easeOut' } as const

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
  const reducedMotion = useReducedMotion()

  return (
    <motion.div
      initial={reducedMotion ? false : 'hidden'}
      animate="shown"
      whileHover="spread"
      className={cn(
        'flex flex-col items-center justify-center px-6 py-10 text-center',
        bordered && 'rounded-xl border border-dashed border-border/90 bg-card/50 py-12',
        className,
      )}
    >
      <div className="relative mb-3 size-10 shrink-0" aria-hidden>
        {[-1, 1].map((side) => (
          <motion.div
            key={side}
            variants={{
              hidden: { rotate: 0, x: 0 },
              shown: { rotate: side * 9, x: side * 7 },
              spread: { rotate: side * 14, x: side * 11 },
            }}
            transition={reducedMotion ? { duration: 0 } : STACK_TRANSITION}
            className="absolute inset-0 rounded-lg border border-border bg-surface"
          />
        ))}
        <motion.div
          variants={{
            hidden: { opacity: 0, y: 4 },
            shown: { opacity: 1, y: 0 },
            spread: { opacity: 1, y: -2 },
          }}
          transition={reducedMotion ? { duration: 0 } : STACK_TRANSITION}
          className="relative flex size-full items-center justify-center rounded-lg border border-border bg-card"
        >
          <Icon className="size-5 text-muted-foreground" strokeWidth={1.75} />
        </motion.div>
      </div>
      <div className="text-subtitle font-medium tracking-tight text-foreground">{title}</div>
      {children ? (
        <p className="mt-1.5 max-w-md text-body text-muted-foreground">
          {children}
        </p>
      ) : null}
      {action ? (
        <div className="mt-4 flex flex-wrap items-center justify-center gap-2">{action}</div>
      ) : null}
    </motion.div>
  )
}
