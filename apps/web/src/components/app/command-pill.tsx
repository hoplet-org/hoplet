import { CopyButton } from '@/components/app/copy-button'
import { cn } from '@hoplet/ui/lib/utils'

/** Copyable inline command pill shared across setup and settings screens. */
export function CommandPill({
  command,
  label,
  className,
}: {
  command: string
  label: string
  className?: string
}) {
  return (
    <span
      className={cn(
        'inline-flex w-full min-w-0 max-w-full items-start gap-1.5 rounded-md border border-border/80 bg-surface/60 py-1 pr-1 pl-2.5 font-mono text-caption leading-snug text-foreground sm:w-auto sm:items-center sm:py-0.5 sm:pr-0.5',
        className,
      )}
    >
      <code className="min-w-0 flex-1 select-text break-words [overflow-wrap:anywhere]">{command}</code>
      <span className="shrink-0">
        <CopyButton value={command} label={label} />
      </span>
    </span>
  )
}
