import { useEffect } from 'react'

export interface BrandingTarget {
  orgName?: string | null
  logoUrl?: string | null
}

interface FaviconDescriptor {
  href: string
  sizes?: string
  type?: string
}

const DEFAULT_FAVICONS: readonly FaviconDescriptor[] = [
  { href: '/favicon.ico', sizes: '16x16 32x32 48x48' },
  { href: '/favicon.svg', type: 'image/svg+xml', sizes: 'any' },
]

function syncFavicons(logoUrl: string) {
  const desired: readonly FaviconDescriptor[] = logoUrl ? [{ href: logoUrl }] : DEFAULT_FAVICONS
  const existing = [...document.head.querySelectorAll<HTMLLinkElement>('link[rel="icon"]')]
  const matches =
    existing.length === desired.length &&
    desired.every(
      (icon, i) =>
        existing[i].getAttribute('href') === icon.href &&
        (existing[i].getAttribute('sizes') ?? undefined) === icon.sizes &&
        (existing[i].getAttribute('type') ?? undefined) === icon.type,
    )
  if (matches) return

  // Replace the full icon set so default SVG/ICO links do not override a custom org logo.
  for (const el of existing) el.remove()
  for (const icon of desired) {
    const link = document.createElement('link')
    link.rel = 'icon'
    if (icon.type) link.type = icon.type
    if (icon.sizes) link.setAttribute('sizes', icon.sizes)
    link.setAttribute('href', icon.href)
    document.head.appendChild(link)
  }
}

/**
 * Mirrors organization branding (title and favicon) into the document head.
 */
export function useSyncBranding(branding: BrandingTarget | null | undefined) {
  const orgName = branding?.orgName?.trim() || 'Hoplet'
  const logoUrl = branding?.logoUrl?.trim() || ''

  useEffect(() => {
    document.title = orgName
  }, [orgName])

  useEffect(() => {
    syncFavicons(logoUrl)
  }, [logoUrl])
}
