import type { LucideIcon } from 'lucide-react'
import { useRef, type KeyboardEvent } from 'react'
import { cn } from '@hoplet/ui/lib/utils'

export interface SegmentedOption<T extends string | number> {
  value: T
  label: string
  icon?: LucideIcon
}

/**
 * Accessible segmented radio control (`role="radiogroup"` / `role="radio"`)
 * for picking a single value among 2–4 mutually exclusive options.
 * Keeps `<Tabs>` reserved strictly for switching view panels.
 */
export function SegmentedControl<T extends string | number>({
  value,
  options,
  onChange,
  'aria-label': ariaLabel,
  className,
}: {
  value: T
  options: readonly SegmentedOption<T>[]
  onChange: (value: T) => void
  'aria-label': string
  className?: string
}) {
  const buttonsRef = useRef<(HTMLButtonElement | null)[]>([])

  function handleKeyDown(e: KeyboardEvent<HTMLButtonElement>, index: number) {
    let next = -1
    if (e.key === 'ArrowRight' || e.key === 'ArrowDown') {
      next = (index + 1) % options.length
    } else if (e.key === 'ArrowLeft' || e.key === 'ArrowUp') {
      next = (index - 1 + options.length) % options.length
    } else if (e.key === 'Home') {
      next = 0
    } else if (e.key === 'End') {
      next = options.length - 1
    }
    if (next < 0) return
    e.preventDefault()
    onChange(options[next].value)
    buttonsRef.current[next]?.focus()
  }

  return (
    <div
      role="radiogroup"
      aria-label={ariaLabel}
      className={cn(
        'inline-flex flex-wrap items-center gap-0.5 rounded-lg bg-surface p-0.5 ring-1 ring-border/80',
        className,
      )}
    >
      {options.map((opt, index) => {
        const selected = opt.value === value
        const Icon = opt.icon
        return (
          <button
            key={String(opt.value)}
            ref={(el) => {
              buttonsRef.current[index] = el
            }}
            type="button"
            role="radio"
            aria-checked={selected}
            tabIndex={selected ? 0 : -1}
            onClick={() => onChange(opt.value)}
            onKeyDown={(e) => handleKeyDown(e, index)}
            className={cn(
              'inline-flex h-7 items-center justify-center gap-1.5 rounded-[6px] px-2.5 text-caption font-medium whitespace-nowrap transition-colors outline-none',
              'focus-visible:ring-2 focus-visible:ring-ring',
              selected
                ? 'bg-card text-foreground shadow-[0_1px_2px_0_var(--shadow-color)]'
                : 'text-muted-foreground hover:text-foreground',
            )}
          >
            {Icon ? <Icon className="size-3.5 shrink-0" aria-hidden /> : null}
            <span>{opt.label}</span>
          </button>
        )
      })}
    </div>
  )
}
