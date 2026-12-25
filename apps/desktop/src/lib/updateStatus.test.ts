import assert from 'node:assert/strict'
import test from 'node:test'
import type { UpdateCheckResult } from './types.ts'
import { updateBanner, updatePercent, updatePillLabel, type DesktopUpdateState } from './updateStatus.ts'

const result = (patch: Partial<UpdateCheckResult> = {}): UpdateCheckResult => ({
  current_version: '0.1.0',
  latest_version: '0.2.0',
  update_available: true,
  can_install: true,
  downloaded: false,
  release_url: 'https://github.com/hoplet-org/hoplet/releases',
  checked_at: '2026-12-25T10:00:00Z',
  ...patch,
})
const state = (patch: Partial<DesktopUpdateState> = {}): DesktopUpdateState => ({
  phase: 'idle',
  result: result(),
  progress: null,
  error: null,
  ...patch,
})

test('no published release is not reported as up to date', () => {
  const banner = updateBanner(state({ result: result({ latest_version: null, update_available: false }) }), 'just now')
  assert.equal(banner?.title, 'No release has been published yet')
  assert.notEqual(banner?.status, 'success')
})

test('copies that cannot update themselves are told to download the release', () => {
  const banner = updateBanner(state({ result: result({ can_install: false }) }), 'just now')
  assert.match(banner?.detail ?? '', /download the new version/)
})

test('a failed download shows its reason and keeps the update on offer', () => {
  const failed = state({ error: 'The download was interrupted.' })
  assert.equal(updateBanner(failed, '')?.detail, 'The download was interrupted.')
  assert.equal(updatePillLabel(failed), 'Update to v0.2.0')
})

test('the header button follows the update and hides when there is nothing to do', () => {
  assert.equal(updatePillLabel(state()), 'Update to v0.2.0')
  assert.equal(updatePillLabel(state({ phase: 'downloading' })), null)
  assert.equal(updatePillLabel(state({ phase: 'ready' })), 'Restart to update')
  assert.equal(updatePillLabel(state({ result: result({ update_available: false }) })), null)
  assert.equal(updatePillLabel(state({ result: null })), null)
})

test('progress is only a percentage when the size is known', () => {
  assert.equal(updatePercent({ downloaded: 50, total: 200 }), 25)
  assert.equal(updatePercent({ downloaded: 50, total: null }), undefined)
  assert.equal(updatePercent(null), undefined)
})
