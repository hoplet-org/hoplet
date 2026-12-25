import type { UpdateCheckResult, UpdateProgress } from './types'

export type UpdatePhase = 'idle' | 'checking' | 'downloading' | 'ready' | 'installing'

export interface DesktopUpdateState {
  phase: UpdatePhase
  result: UpdateCheckResult | null
  progress: UpdateProgress | null
  /** Why the last download or install failed. A failed check is `result.error`. */
  error: string | null
}

export const CHECK_INTERVAL_MS = 6 * 60 * 60_000

/** Whole percent, or undefined when the size is not known. */
export function updatePercent(progress: UpdateProgress | null): number | undefined {
  if (!progress?.total) return undefined
  return Math.min(100, Math.floor((progress.downloaded / progress.total) * 100))
}

/** Label for the header button, or null when there is nothing to act on. */
export function updatePillLabel({ phase, result }: DesktopUpdateState): string | null {
  if (phase === 'ready') return 'Restart to update'
  if (phase === 'downloading' || phase === 'installing') return null
  return result?.update_available && result.latest_version ? `Update to v${result.latest_version}` : null
}

export interface UpdateBanner {
  status: 'info' | 'success' | 'warning'
  title: string
  detail: string | null
}

export function updateBanner(state: DesktopUpdateState, checkedAgo: string): UpdateBanner | null {
  const { phase, result, error, progress } = state
  if (!result) return null
  const version = `v${result.latest_version}`
  if (error) return { status: 'warning', title: `Could not update to ${version}`, detail: error }
  if (phase === 'downloading') {
    const percent = updatePercent(progress)
    return {
      status: 'info',
      title: `Downloading ${version}${percent === undefined ? '' : ` (${percent}%)`}`,
      detail: 'You can keep working.',
    }
  }
  if (phase === 'ready' || phase === 'installing') {
    return { status: 'success', title: `${version} is ready to install`, detail: 'Hoplet Desktop restarts to finish.' }
  }
  if (result.error) return { status: 'warning', title: 'Update check failed', detail: result.error }
  if (!result.latest_version) {
    return { status: 'info', title: 'No release has been published yet', detail: `Checked ${checkedAgo}.` }
  }
  if (!result.update_available) {
    return { status: 'success', title: `Up to date (v${result.current_version})`, detail: `Checked ${checkedAgo}.` }
  }
  return {
    status: 'info',
    title: `${version} is available`,
    detail: result.can_install
      ? `You have v${result.current_version}.`
      : `You have v${result.current_version}. This copy can’t update itself, so download the new version and install it over this one.`,
  }
}
