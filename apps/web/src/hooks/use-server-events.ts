import { APPROVAL_EVENTS } from '@hoplet/ui/app/approvals'
import { useQueryClient } from '@tanstack/react-query'
import { useEffect } from 'react'

import type { Schemas } from '@/api/client'

export const ENV_UPDATED_EVENT = 'hoplet:env-updated'
export const SECRET_UPDATED_EVENT = 'hoplet:secret-updated'

/**
 * Keeps open Web Dashboard views fresh when another client (CLI, Desktop, MCP,
 * or another browser tab) mutates env vars, vault secrets, or deployments.
 */
export function useServerEvents(enabled: boolean) {
  const queryClient = useQueryClient()

  useEffect(() => {
    if (!enabled || typeof EventSource === 'undefined') return

    const source = new EventSource('/api/v1/events', { withCredentials: true })

    const handleEvent = (ev: MessageEvent<string>) => {
      let parsed: Schemas['ServerEvent'] | null = null
      try {
        parsed = JSON.parse(ev.data) as Schemas['ServerEvent']
      } catch {
        return
      }
      if (!parsed) return

      if (parsed.kind === 'env.updated') {
        if (parsed.app_id) {
          void queryClient.invalidateQueries({ queryKey: ['apps', parsed.app_id, 'env'] })
          void queryClient.invalidateQueries({ queryKey: ['apps', parsed.app_id] })
          window.dispatchEvent(
            new CustomEvent(ENV_UPDATED_EVENT, {
              detail: { appId: parsed.app_id, key: parsed.detail ?? null },
            }),
          )
        } else {
          void queryClient.invalidateQueries({ queryKey: ['apps'] })
        }
      } else if (parsed.kind === 'secret.updated') {
        const match = parsed.detail?.match(/^project:([^\s]+)/)
        const projectId = match?.[1] ?? null
        if (projectId) {
          void queryClient.invalidateQueries({ queryKey: ['projects', projectId, 'secrets'] })
        } else {
          void queryClient.invalidateQueries({ queryKey: ['projects'] })
        }
        void queryClient.invalidateQueries({ queryKey: ['apps'] })
        window.dispatchEvent(
          new CustomEvent(SECRET_UPDATED_EVENT, { detail: { projectId } }),
        )
      } else if (
        parsed.kind === 'spec.approval_needed' ||
        (APPROVAL_EVENTS as readonly string[]).includes(parsed.kind)
      ) {
        // The shell prompt announces new requests, so no toast here.
        void queryClient.invalidateQueries({ queryKey: ['approvals'] })
        void queryClient.invalidateQueries({ queryKey: ['projects'] })
      } else if (parsed.kind === 'spec.applied') {
        void queryClient.invalidateQueries({ queryKey: ['projects'] })
        void queryClient.invalidateQueries({ queryKey: ['apps'] })
        void queryClient.invalidateQueries({ queryKey: ['databases'] })
        void queryClient.invalidateQueries({ queryKey: ['system'] })
      } else if (
        parsed.kind === 'deploy.finished' ||
        parsed.kind === 'deploy.failed' ||
        parsed.kind === 'deploy.started'
      ) {
        if (parsed.app_id) {
          void queryClient.invalidateQueries({ queryKey: ['apps', parsed.app_id] })
        }
        void queryClient.invalidateQueries({ queryKey: ['apps'] })
      }
    }

    const kinds = [
      'env.updated',
      'secret.updated',
      'spec.approval_needed',
      ...APPROVAL_EVENTS,
      'spec.applied',
      'deploy.started',
      'deploy.finished',
      'deploy.failed',
    ] as const
    for (const k of kinds) {
      source.addEventListener(k, handleEvent as EventListener)
    }
    source.onmessage = handleEvent

    return () => {
      for (const k of kinds) {
        source.removeEventListener(k, handleEvent as EventListener)
      }
      source.close()
    }
  }, [enabled, queryClient])
}
