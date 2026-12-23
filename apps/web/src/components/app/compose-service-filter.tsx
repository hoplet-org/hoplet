import type { Schemas } from '@/api/client'
import { cn } from '@hoplet/ui/lib/utils'

/** Shared compact compose service selector used by Logs and Terminal tabs. */
export function ComposeServiceFilter({
  services,
  activeService,
  includeAll = false,
  disableStopped = false,
  label,
  onSelect,
}: {
  services: Schemas['ComposeServiceStatus'][]
  activeService?: string
  includeAll?: boolean
  disableStopped?: boolean
  label?: string
  onSelect: (service: string | undefined) => void
}) {
  return (
    <div role="tablist" aria-label={label ?? 'Compose service'} className="flex flex-wrap items-center gap-1">
      {label ? <span className="mr-1.5 text-caption text-muted-foreground">{label}</span> : null}
      {includeAll ? (
        <button
          type="button"
          role="tab"
          aria-selected={activeService === 'all'}
          onClick={() => onSelect(undefined)}
          className={cn(
            'h-7 rounded-md px-2.5 text-caption font-medium transition-colors outline-none focus-visible:ring-2 focus-visible:ring-ring',
            activeService === 'all'
              ? 'bg-active text-foreground'
              : 'text-muted-foreground hover:bg-hover hover:text-foreground',
          )}
        >
          All ({services.length})
        </button>
      ) : null}
      {services.map((svc) => {
        const running = svc.status === 'running'
        const active = activeService === svc.name
        const disabled = disableStopped && !running
        return (
          <button
            key={svc.name}
            type="button"
            role="tab"
            aria-selected={active}
            disabled={disabled}
            onClick={() => onSelect(svc.name)}
            className={cn(
              'inline-flex h-7 items-center gap-1.5 rounded-md px-2.5 font-mono text-caption transition-colors outline-none focus-visible:ring-2 focus-visible:ring-ring disabled:cursor-not-allowed disabled:opacity-50',
              active
                ? 'bg-active font-medium text-foreground'
                : 'text-muted-foreground hover:bg-hover hover:text-foreground',
            )}
          >
            <span
              aria-hidden="true"
              className={cn('size-1.5 rounded-full', running ? 'bg-ok' : 'bg-idle')}
            />
            {svc.name}
          </button>
        )
      })}
    </div>
  )
}
