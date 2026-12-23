import { useCallback, useEffect, useRef, useState } from 'react'
import type { Schemas } from '@/api/client'

export type LogLine = Schemas['LogLine']
export type StreamState = 'connecting' | 'reconnecting' | 'live' | 'ended' | 'error'

export interface DisplayLogLine extends LogLine {
  /** Stable unique client key so replayed runtime seq numbers never collide. */
  _key?: string
  /** True for client-synthesized continuity/error markers. */
  _synthetic?: boolean
}

export interface LogStreamStatusEvent {
  reason: string
  message: string
  source?: string | null
  terminal?: boolean
}

export const MAX_RETAINED_LINES = 5000

/**
 * Follows a Hoplet log endpoint (server-sent events).
 *
 * Lines are buffered and flushed once per animation frame, so a chatty
 * build costs one render per frame rather than one per line.
 *
 * `replays`: the endpoint sends its tail history again on every connection
 * (the container log does; the deployment log resumes from `Last-Event-ID`).
 * Prior lines are retained across reconnects with a continuity marker.
 */
export function useLogStream(url: string | null, { replays = false }: { replays?: boolean } = {}) {
  const [lines, setLines] = useState<DisplayLogLine[]>([])
  const [state, setState] = useState<StreamState>('connecting')
  /** The deployment `end` event's payload: a deployment's final status. */
  const [result, setResult] = useState<string | null>(null)
  /** Actionable cause from `stream_error`, runtime `end`, or connection failure. */
  const [errorMessage, setErrorMessage] = useState<string | null>(null)
  /** Machine-readable end reason for runtime streams (`source_error`, `ended`, `eof`, `auth_expired`). */
  const [endReason, setEndReason] = useState<string | null>(null)
  /** Number of earlier non-synthetic lines trimmed from the live tail buffer. */
  const lastSeq = useRef(0)
  /** Total non-synthetic lines received during this stream. */
  const [totalReceived, setTotalReceived] = useState(0)
  const [connectNonce, setConnectNonce] = useState(0)

  const lastUrlRef = useRef<string | null>(null)
  const epochRef = useRef(0)
  const syntheticSeqRef = useRef(0)
  const hasLinesRef = useRef(false)


  const retry = useCallback(() => {
    setErrorMessage(null)
    setEndReason(null)
    setState('connecting')
    setConnectNonce((n) => n + 1)
  }, [])

  useEffect(() => {
    const urlChanged = lastUrlRef.current !== url
    lastUrlRef.current = url

    if (urlChanged) {
      setLines([])
      setResult(null)
      setErrorMessage(null)
      setEndReason(null)
      hasLinesRef.current = false
      lastSeq.current = 0
      setTotalReceived(0)
      setState('connecting')
    }
    if (!url) return

    const sessionId = ++epochRef.current
    const isManualReconnect = !urlChanged && connectNonce > 0 && hasLinesRef.current
    const source = new EventSource(url)
    let pending: DisplayLogLine[] = []
    let pendingRealCount = 0
    let frame = 0
    let openedCount = 0
    let consecutiveErrors = 0
    let closedByEvent = false

    const flush = () => {
      frame = 0
      if (pending.length === 0) return
      const batch = pending
      const addedReal = pendingRealCount
      pending = []
      pendingRealCount = 0
      if (addedReal > 0) {
        setTotalReceived((prev) => prev + addedReal)
      }
      hasLinesRef.current = true
      if (!replays && addedReal) lastSeq.current = batch.findLast((line) => !line._synthetic)!.seq
      setLines((prev) => prev.concat(batch).slice(-MAX_RETAINED_LINES))
    }

    const pushSynthetic = (message: string) => {
      const id = ++syntheticSeqRef.current
      pending.push({
        seq: -id,
        ts: new Date().toISOString(),
        stream: 'system',
        line: message,
        _key: `sys:${sessionId}:${id}`,
        _synthetic: true,
      })
      frame ||= requestAnimationFrame(flush)
    }

    source.addEventListener('open', () => {
      consecutiveErrors = 0
      openedCount += 1
      if (replays && (openedCount > 1 || isManualReconnect)) {
        pushSynthetic('Reconnected — replaying recent container lines (messages during the disconnect may be missing).')
      }
      setState('live')
      setErrorMessage(null)
      setEndReason(null)
    })

    source.addEventListener('log', (e) => {
      try {
        const parsed = JSON.parse((e as MessageEvent<string>).data) as LogLine
        // A newly opened EventSource has no Last-Event-ID after manual Retry.
        if (!replays && parsed.seq <= lastSeq.current) return
        pending.push({
          ...parsed,
          _key: replays ? `${sessionId}:${openedCount}:${parsed.seq}` : `seq:${parsed.seq}`,
        })
        pendingRealCount += 1
      } catch {
        return
      }
      frame ||= requestAnimationFrame(flush)
    })

    source.addEventListener('stream_error', (e) => {
      try {
        const parsed = JSON.parse((e as MessageEvent<string>).data) as LogStreamStatusEvent
        const msg = parsed.message || 'Log source reported an error.'
        setErrorMessage(msg)
        pushSynthetic(msg)
      } catch {
        const raw = (e as MessageEvent<string>).data
        const msg = raw || 'Log source reported an error.'
        setErrorMessage(msg)
        pushSynthetic(msg)
      }
    })

    source.addEventListener('end', (e) => {
      closedByEvent = true
      if (frame) {
        cancelAnimationFrame(frame)
        flush()
      } else {
        flush()
      }
      const raw = (e as MessageEvent<string>).data
      try {
        const parsed = JSON.parse(raw) as Partial<LogStreamStatusEvent> & { status?: string }
        if (typeof parsed.reason === 'string') {
          setEndReason(parsed.reason)
          if (parsed.message) setErrorMessage(parsed.message)
          if (parsed.reason === 'source_error' || parsed.reason === 'auth_expired') {
            setState('error')
          } else {
            setState('ended')
          }
          source.close()
          return
        }
      } catch {
        // Legacy or plain string deployment end payload.
      }
      setResult(raw)
      setState('ended')
      source.close()
    })

    source.addEventListener('error', () => {
      if (closedByEvent) return
      if (frame) {
        cancelAnimationFrame(frame)
        flush()
      }
      if (source.readyState === EventSource.CLOSED) {
        setState('error')
        setErrorMessage((prev) => prev ?? 'Log stream closed by server.')
        return
      }
      consecutiveErrors += 1
      if (openedCount === 0 && consecutiveErrors >= 3) {
        setState('error')
        setErrorMessage((prev) => prev ?? 'Could not connect to log stream.')
        source.close()
      } else if (openedCount > 0) {
        setState('reconnecting')
        setErrorMessage((prev) => prev ?? 'Connection interrupted. Reconnecting…')
      } else {
        setState('connecting')
      }
    })

    return () => {
      source.close()
      if (frame) cancelAnimationFrame(frame)
    }
  }, [url, replays, connectNonce])

  return {
    lines,
    state,
    result,
    errorMessage,
    endReason,
    droppedCount: Math.max(0, totalReceived - lines.filter((line) => !line._synthetic).length),
    totalReceived,
    retry,
  }
}
