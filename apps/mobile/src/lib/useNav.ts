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

  useEffect(() => {
    window.history.replaceState(HOME, '')
    const onPop = (event: PopStateEvent) => setRoute((event.state as Route | null) ?? HOME)
    window.addEventListener('popstate', onPop)
    return () => window.removeEventListener('popstate', onPop)
  }, [])

  const push = useCallback((next: Route) => {
    window.history.pushState(next, '')
    setRoute(next)
  }, [])
  const replace = useCallback((next: Route) => {
    window.history.replaceState(next, '')
    setRoute(next)
  }, [])
  const back = useCallback(() => window.history.back(), [])

  return { route, push, replace, back }
}
