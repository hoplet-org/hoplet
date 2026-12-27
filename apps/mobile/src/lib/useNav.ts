import { flushSync } from 'react-dom'
import { useCallback, useEffect, useState } from 'react'
import type { ResourceKind } from './ipc'

export type Route =
  | { name: 'home' }
  | { name: 'pair'; url?: string; replaceId?: string }
  | { name: 'server'; id: string }
  | { name: 'resource'; id: string; kind: ResourceKind; target: string }

const HOME: Route = { name: 'home' }

/** History-backed, so the Android back gesture moves between screens. */
export function useNav() {
  const [route, setRoute] = useState<Route>(HOME)

  const navigate = useCallback((next: Route, back = false) => {
    const root = document.documentElement
    root.dataset.direction = back ? 'back' : 'forward'
    if (
      !document.startViewTransition ||
      root.classList.contains('scanning') ||
      window.matchMedia('(prefers-reduced-motion: reduce)').matches
    ) {
      setRoute(next)
      return
    }
    document.startViewTransition(() => flushSync(() => setRoute(next)))
  }, [])

  useEffect(() => {
    window.history.replaceState(HOME, '')
    const onPop = (event: PopStateEvent) => navigate((event.state as Route | null) ?? HOME, true)
    window.addEventListener('popstate', onPop)
    return () => window.removeEventListener('popstate', onPop)
  }, [navigate])

  const push = useCallback(
    (next: Route) => {
      window.history.pushState(next, '')
      navigate(next)
    },
    [navigate],
  )
  const replace = useCallback(
    (next: Route) => {
      window.history.replaceState(next, '')
      navigate(next)
    },
    [navigate],
  )
  const back = useCallback(() => window.history.back(), [])

  return { route, push, replace, back }
}
