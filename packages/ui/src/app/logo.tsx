import { useEffect, useState } from 'react'
import { cn } from '../lib/utils'

/** The Rig corner mark on its app tile (32-unit grid: arm 16, stroke 2, square 4). */
export function Logo({ className }: { className?: string }) {
  return (
    <svg viewBox="0 0 32 32" aria-hidden="true" shapeRendering="crispEdges" className={cn('size-6', className)}>
      <rect width="32" height="32" rx="7" fill="#12151C" />
      <path d="M8 8H24V10H10V24H8Z" fill="#EDF1F6" />
      <rect x="12" y="12" width="4" height="4" fill="#C45D86" />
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
        'size-6 shrink-0 rounded-[7px] bg-surface object-cover ring-1 ring-border/70',
        className,
      )}
    />
  )
}
