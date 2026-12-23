import type { ComponentType } from 'react'
import { Tabs, TabsItem } from '@hoplet/ui/tabs'
import { cn } from '@hoplet/ui/lib/utils'

export interface SegmentedOption<T extends string | number> {
  value: T
  label: string
  icon?: ComponentType<{ size?: number; strokeWidth?: number; className?: string }>
  disabled?: boolean
}

/** Shared segmented control backed by @hoplet/ui Tabs so every 2–5 choice picker looks and behaves identically. */
export function SegmentedControl<T extends string | number>({
  value,
  options,
  onChange,
  disabled,
  className,
  'aria-label': ariaLabel,
}: {
  value: T
  options: SegmentedOption<T>[]
  onChange: (next: T) => void
  disabled?: boolean
  className?: string
  'aria-label'?: string
}) {
  const selectedIndex = Math.max(
    0,
    options.findIndex((o) => o.value === value),
  )
  return (
    <div
      className={cn(
        'inline-flex rounded-lg border border-border/80 bg-surface p-0.5',
        disabled && 'pointer-events-none opacity-55',
        className,
      )}
    >
      <Tabs
        size="compact"
        aria-label={ariaLabel}
        className="mx-0 my-0 max-w-full px-0 py-0"
        selectedIndex={selectedIndex}
        onSelect={(idx) => {
          const opt = options[idx]
          if (opt && !opt.disabled && !disabled) onChange(opt.value)
        }}
      >
        {options.map((opt, idx) => (
          <TabsItem key={String(opt.value)} index={idx} label={opt.label} icon={opt.icon} />
        ))}
      </Tabs>
    </div>
  )
}
