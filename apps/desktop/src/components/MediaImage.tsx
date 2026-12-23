import { useQuery } from '@tanstack/react-query'
import { useState } from 'react'
import { Logo } from '@hoplet/ui/app/logo'
import {
  AVATAR_PRESETS,
  avatarPreset,
  UserAvatar as SharedUserAvatar,
  type AvatarPreset,
} from '@hoplet/ui/user-avatar'
import { desktopApi } from '@/lib/ipc'
import { cn } from '@hoplet/ui/lib/utils'

export { AVATAR_PRESETS, type AvatarPreset }

export function nameInitials(name: string): string {
  const parts = name.trim().split(/\s+/).filter(Boolean)
  if (parts.length === 0) return '?'
  if (parts.length === 1) return parts[0]!.slice(0, 2).toUpperCase()
  return `${parts[0]![0] ?? ''}${parts[parts.length - 1]![0] ?? ''}`.toUpperCase()
}

/**
 * Resolves a Hoplet media path (`/api/v1/media/{id}`) or external `https://` image
 * URL through the Rust Tauri IPC bridge (honoring bearer auth, pinned TLS,
 * SSRF checks, and strict `img-src 'self' data: blob:` webview CSP) and caches
 * the resulting `data:` URL in React Query.
 */
export function useServerMediaUrl(serverId: string | null | undefined, url?: string | null) {
  return useServerMedia(serverId, url).src
}

function useServerMedia(serverId: string | null | undefined, url?: string | null) {
  const trimmed = url?.trim() ?? ''
  const isMedia = Boolean(serverId && trimmed.startsWith('/api/v1/media/'))
  const isExternal = /^https:\/\/.+/i.test(trimmed)
  const query = useQuery({
    queryKey: isMedia
      ? ['desktop', serverId, 'media', trimmed]
      : ['desktop', 'external-image', trimmed],
    queryFn: () =>
      isMedia
        ? desktopApi.fetchMediaDataUrl(serverId!, trimmed)
        : desktopApi.fetchExternalImageDataUrl(trimmed),
    enabled: isMedia || isExternal,
    staleTime: 1000 * 60 * 30,
    gcTime: 1000 * 60 * 60,
    retry: isMedia ? 1 : 0,
  })
  if (isMedia || isExternal) return { src: query.data ?? null, loading: query.isLoading }
  const inline = trimmed.startsWith('data:') || trimmed.startsWith('blob:')
  return { src: inline ? trimmed : null, loading: false }
}

/**
 * Fetches an external `https://` image through Rust IPC for live preview in
 * `ImagePicker`, returning the data URL, loading state, and load error.
 */
export function useExternalImagePreview(url: string) {
  const trimmed = url.trim()
  const valid = /^https:\/\/[^/\s]+.+/i.test(trimmed)
  const query = useQuery({
    queryKey: ['desktop', 'external-image', trimmed],
    queryFn: () => desktopApi.fetchExternalImageDataUrl(trimmed),
    enabled: valid,
    staleTime: 1000 * 60 * 10,
    gcTime: 1000 * 60 * 30,
    retry: 0,
  })
  return {
    valid,
    src: valid ? (query.data ?? null) : null,
    loading: valid && query.isFetching,
    error: valid && query.isError ? String(query.error) : null,
  }
}

export function UserAvatar({
  serverId,
  name,
  avatarUrl,
  className,
}: {
  serverId?: string | null
  name: string
  avatarUrl?: string | null
  className?: string
}) {
  const { src, loading } = useServerMedia(serverId, avatarUrl)
  return (
    <SharedUserAvatar
      name={name}
      // Only presets and IPC-resolved data URLs: the webview never loads a remote image.
      avatarUrl={avatarPreset(avatarUrl) ? avatarUrl : src}
      loading={loading}
      fallback={nameInitials(name)}
      className={className}
    />
  )
}

export function ServerOrgMark({
  serverId,
  logoUrl,
  name,
  className = 'size-8',
}: {
  serverId?: string | null
  logoUrl?: string | null
  name?: string
  className?: string
}) {
  const resolved = useServerMediaUrl(serverId, logoUrl)
  const [failedSrc, setFailedSrc] = useState<string | null>(null)

  if (resolved && failedSrc !== resolved) {
    return (
      <img
        src={resolved}
        alt={name ? `${name} logo` : 'Organization logo'}
        width={64}
        height={64}
        referrerPolicy="no-referrer"
        onError={() => setFailedSrc(resolved)}
        className={cn(
          'shrink-0 rounded-lg border border-border/70 bg-surface object-cover',
          className,
        )}
      />
    )
  }
  return <Logo className={className} />
}
