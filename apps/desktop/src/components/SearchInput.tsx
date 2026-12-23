import { Search, X } from 'lucide-react'
import { Input } from '@hoplet/ui/input'
import { cn } from '@hoplet/ui/lib/utils'

/** Consistent filter input with leading search icon and accessible clear button. */
export function SearchInput({
  value,
  onChange,
  placeholder = 'Filter…',
  size = 'compact',
  className,
  inputClassName,
  ariaLabel,
  onKeyDown,
}: {
  value: string
  onChange: (next: string) => void
  placeholder?: string
  size?: 'compact' | 'default'
  className?: string
  inputClassName?: string
  ariaLabel?: string
  onKeyDown?: React.KeyboardEventHandler<HTMLInputElement>
}) {
  const isCompact = size === 'compact'
  return (
    <div className={cn('relative', className)}>
      <Search
        aria-hidden="true"
        className={cn(
          'pointer-events-none absolute top-1/2 -translate-y-1/2 text-muted-foreground',
          isCompact ? 'left-2.5 size-3.5' : 'left-3.5 size-4',
        )}
      />
      <Input
        size={size}
        type="text"
        value={value}
        onChange={(e) => onChange(e.target.value)}
        onKeyDown={onKeyDown}
        placeholder={placeholder}
        aria-label={ariaLabel ?? placeholder}
        autoComplete="off"
        spellCheck={false}
        className={cn(
          isCompact ? 'pl-8 pr-7' : 'pl-10 pr-9',
          inputClassName,
        )}
      />
      {value && (
        <button
          type="button"
          onClick={() => onChange('')}
          aria-label="Clear filter"
          className={cn(
            'absolute top-1/2 -translate-y-1/2 rounded p-0.5 text-muted-foreground transition-colors hover:text-foreground focus-visible:outline-none focus-visible:ring-1 focus-visible:ring-ring',
            isCompact ? 'right-2' : 'right-2.5',
          )}
        >
          <X className="size-3.5" />
        </button>
      )}
    </div>
  )
}
