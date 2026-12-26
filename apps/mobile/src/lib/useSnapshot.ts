import { useCallback, useEffect, useRef, useState } from 'react'
import { purgeCache, readCache, writeCache } from './cache'
import { blockFrom, errorText, ipc, type Block, type Snapshot } from './ipc'

const POLL_MS = 5_000

export interface SnapshotState {
  data: Snapshot | null
  /** When `data` was fetched. */
  at: number | null
  /** True only while the last request succeeded. Actions need this. */
  live: boolean
  loading: boolean
  error: string | null
  block: Block | null
}

/** Polls one server while the app is visible, falling back to the last-seen copy. */
export function useSnapshot(id: string) {
  const [state, setState] = useState<SnapshotState>(() => {
    const cached = readCache(id)
    return { data: cached?.data ?? null, at: cached?.at ?? null, live: false, loading: true, error: null, block: null }
  })
  const refreshRef = useRef<() => Promise<void>>(async () => {})

  const stopped = useRef(false)
  const block = useCallback(
    (reason: Block) => {
      stopped.current = true
      if (reason === 'revoked') purgeCache(id)
      setState((s) => ({
        ...s,
        ...(reason === 'revoked' ? { data: null, at: null } : {}),
        live: false,
        loading: false,
        error: null,
        block: reason,
      }))
    },
    [id],
  )

  useEffect(() => {
    let alive = true
    stopped.current = false
    let delay = POLL_MS
    let timer: number | undefined
    let running: Promise<void> | null = null
    let again = false

    async function fetchOnce() {
      try {
        const data = await ipc.snapshot(id)
        if (!alive || stopped.current) return
        delay = POLL_MS
        if (document.hidden) return
        const at = Date.now()
        writeCache(id, data, at)
        setState({ data, at, live: true, loading: false, error: null, block: null })
      } catch (cause) {
        if (!alive || stopped.current) return
        const reason = blockFrom(cause)
        if (reason) {
          block(reason)
        } else {
          delay = Math.min(delay * 2, 60_000)
          setState((s) => ({ ...s, live: false, loading: false, error: errorText(cause) }))
        }
      }
    }

    // One request at a time. A refresh asked for mid-request runs once more
    // afterwards, so the result is never older than the call.
    function refresh(): Promise<void> {
      if (!alive || stopped.current) return Promise.resolve()
      if (running) {
        again = true
        return running
      }
      window.clearTimeout(timer)
      running = (async () => {
        do {
          again = false
          await fetchOnce()
        } while (again && alive && !stopped.current)
        running = null
        if (alive && !stopped.current && !document.hidden) timer = window.setTimeout(refresh, delay)
      })()
      return running
    }

    const wake = () => {
      if (document.hidden) {
        window.clearTimeout(timer)
        // The copy on screen ages while the app is in the background.
        setState((s) => ({ ...s, live: false }))
      } else {
        void refresh()
      }
    }
    const offline = () => setState((s) => ({ ...s, live: false }))

    refreshRef.current = refresh
    document.addEventListener('visibilitychange', wake)
    window.addEventListener('online', wake)
    window.addEventListener('offline', offline)
    void refresh()

    return () => {
      alive = false
      window.clearTimeout(timer)
      document.removeEventListener('visibilitychange', wake)
      window.removeEventListener('online', wake)
      window.removeEventListener('offline', offline)
    }
  }, [id, block])

  const refresh = useCallback(() => refreshRef.current(), [])
  return { ...state, refresh, setBlock: block }
}
