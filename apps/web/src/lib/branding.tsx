import { useEffect } from 'react'

export interface BrandingTarget {
  orgName?: string | null
  logoUrl?: string | null
}

const DEFAULT_FAVICON = '/favicon.svg'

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
    let link = document.querySelector<HTMLLinkElement>('link[rel="icon"]')
    if (!link) {
      link = document.createElement('link')
      link.rel = 'icon'
      document.head.appendChild(link)
    }
    if (logoUrl) {
      link.removeAttribute('type')
      link.href = logoUrl
    } else {
      link.type = 'image/svg+xml'
      link.href = DEFAULT_FAVICON
    }
  }, [logoUrl])
}
