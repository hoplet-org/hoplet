import { cn } from '@hoplet/ui/lib/utils'

/** Layout-matched skeleton list rows for async panels (replaces centered "Loading…" prose). */
export function SkeletonRows({
  rows = 3,
  className,
}: {
  rows?: number
  className?: string
}) {
  return (
    <div
      role="status"
      aria-label="Loading"
      className={cn('divide-y divide-border/70', className)}
    >
      {Array.from({ length: rows }).map((_, i) => (
        <div key={i} className="flex items-center justify-between gap-4 px-5 py-3.5">
          <div className="min-w-0 flex-1 space-y-2">
            <div
              className="h-3.5 animate-pulse rounded bg-muted"
              style={{ width: `${38 + ((i * 17) % 28)}%` }}
            />
            <div
              className="h-2.5 animate-pulse rounded bg-muted/70"
              style={{ width: `${24 + ((i * 23) % 34)}%` }}
            />
          </div>
          <div className="h-6 w-16 shrink-0 animate-pulse rounded-md bg-muted/80" />
        </div>
      ))}
    </div>
  )
}
