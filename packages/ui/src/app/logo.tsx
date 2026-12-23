import { useEffect, useState } from 'react'
import { cn } from '../lib/utils'
import { HopletIcon } from './hoplet-mark'

/** The compact Hoplet mark on a tile that inverts with the theme. */
export function Logo({ className }: { className?: string }) {
  return (
    <span
      aria-hidden="true"
      className={cn(
        'inline-grid size-6 shrink-0 place-items-center rounded-[22%] bg-foreground text-background',
        className,
      )}
    >
      <HopletIcon className="size-[74%]" />
    </span>
  )
}

/**
 * Renders the organization's uploaded/linked logo when set, falling back cleanly
 * to the default Hoplet mark if unset or if an external link fails to load.
 */
export function OrgMark({
  logoUrl,
  name,
  className,
}: {
  logoUrl?: string | null
  name?: string
  className?: string
}) {
  const [failed, setFailed] = useState(false)

  useEffect(() => {
    setFailed(false)
  }, [logoUrl])

  if (!logoUrl || failed) {
    return <Logo className={className} />
  }

  return (
    <img
      src={logoUrl}
      alt={name ? `${name} logo` : 'Organization logo'}
      referrerPolicy="no-referrer"
      onError={() => setFailed(true)}
      className={cn(
        'size-6 shrink-0 rounded-lg bg-surface object-cover ring-1 ring-border/70',
        className,
      )}
    />
  )
}
