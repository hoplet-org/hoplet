import { useSyncExternalStore } from 'react'
import { desktopApi } from './ipc'
import type { DesktopUpdateState } from './updateStatus'

let state: DesktopUpdateState = { phase: 'idle', result: null, progress: null, error: null }
const listeners = new Set<() => void>()

function set(patch: Partial<DesktopUpdateState>) {
  state = { ...state, ...patch }
  for (const listener of listeners) listener()
}

export function useDesktopUpdate(): DesktopUpdateState {
  return useSyncExternalStore(
    (listener) => {
      listeners.add(listener)
      return () => listeners.delete(listener)
    },
    () => state,
  )
}

/** Looks for a new release. Does nothing while an update is on its way. */
export async function checkForUpdates(): Promise<void> {
  if (state.phase !== 'idle') return
  set({ phase: 'checking' })
  try {
    const result = await desktopApi.checkDesktopUpdates()
    set({ result, error: null, phase: result.downloaded ? 'ready' : 'idle' })
  } catch (e) {
    set({ phase: 'idle', error: state.result ? String(e) : null })
  }
}

/** The background check. A failure keeps what an earlier check found. */
export async function checkForUpdatesQuietly(): Promise<void> {
  if (state.phase !== 'idle') return
  const before = state
  await checkForUpdates()
  if (before.result && state.result?.error) set({ result: before.result, error: before.error })
}

export async function downloadUpdate(): Promise<void> {
  if (state.phase !== 'idle') return
  set({ phase: 'downloading', progress: null, error: null })
  try {
    await desktopApi.downloadDesktopUpdate((progress) => set({ progress }))
    set({ phase: 'ready' })
  } catch (e) {
    set({ phase: 'idle', error: String(e) })
  }
}

/** Installs the download and restarts the app. */
export async function installUpdate(): Promise<void> {
  if (state.phase !== 'ready') return
  set({ phase: 'installing', error: null })
  try {
    await desktopApi.installDesktopUpdate()
  } catch (e) {
    set({ phase: 'ready', error: String(e) })
  }
}
