import { useEffect, useState } from 'react'
import { cn } from '../lib/utils'

/** The Rig corner mark on its app tile (32-unit grid: arm 16, stroke 2, square 4). */
export function Logo({ className }: { className?: string }) {
  return (
    <svg viewBox="0 0 32 32" aria-hidden="true" className={cn('size-6', className)}>
      <rect width="32" height="32" rx="7" fill="oklch(0.18 0.008 70)" />
      <path d="M8 8H24V10H10V24H8Z" fill="oklch(0.955 0.004 75)" />
      <rect x="12" y="12" width="4" height="4" fill="oklch(0.74 0.135 164)" />
    </svg>
  )
}

/**
 * Renders the organization's uploaded/linked logo when set, falling back cleanly
 * to the default Rig mark if unset or if an external link fails to load.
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
