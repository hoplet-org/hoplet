import assert from 'node:assert/strict'
import test from 'node:test'
import { formatSessionAgent, isTokenExpired, safeAccountSection } from '../src/lib/account-helpers.ts'

test('formatSessionAgent matches mobile identifiers before desktop OS strings', () => {
  // Real iPhone Safari UA contains "like Mac OS X".
  assert.equal(
    formatSessionAgent(
      'Mozilla/5.0 (iPhone; CPU iPhone OS 18_1 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/18.1 Mobile/15E148 Safari/604.1',
    ),
    'Safari on iPhone',
  )
  // Chrome on iOS (CriOS) contains both CriOS and Safari plus Mac OS X.
  assert.equal(
    formatSessionAgent(
      'Mozilla/5.0 (iPhone; CPU iPhone OS 18_1 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) CriOS/131.0.6778.73 Mobile/15E148 Safari/604.1',
    ),
    'Chrome on iPhone',
  )
  // Firefox on iPad.
  assert.equal(
    formatSessionAgent(
      'Mozilla/5.0 (iPad; CPU OS 18_1 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) FxiOS/132.0 Mobile/15E148 Safari/605.1.15',
    ),
    'Firefox on iPad',
  )
  // Edge on iPhone.
  assert.equal(
    formatSessionAgent(
      'Mozilla/5.0 (iPhone; CPU iPhone OS 18_1 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) EdgiOS/131.0 Mobile/15E148 Safari/605.1.15',
    ),
    'Edge on iPhone',
  )
  // Android Chrome contains Linux.
  assert.equal(
    formatSessionAgent(
      'Mozilla/5.0 (Linux; Android 15; Pixel 9) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Mobile Safari/537.36',
    ),
    'Chrome on Android',
  )
  // Desktop browsers.
  assert.equal(
    formatSessionAgent(
      'Mozilla/5.0 (Macintosh; Intel Mac OS X 14_7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36',
    ),
    'Chrome on macOS',
  )
  assert.equal(
    formatSessionAgent(
      'Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Edg/131.0.0.0',
    ),
    'Edge on Windows',
  )
  assert.equal(
    formatSessionAgent('Mozilla/5.0 (X11; Linux x86_64; rv:132.0) Gecko/20100101 Firefox/132.0'),
    'Firefox on Linux',
  )
  assert.equal(formatSessionAgent(null), 'Browser session')
  assert.equal(formatSessionAgent(''), 'Browser session')
})

test('isTokenExpired handles missing, valid, and past dates', () => {
  const now = Date.parse('2026-12-21T12:00:00.000Z')
  assert.equal(isTokenExpired(new Date(now).toISOString(), now), true)
  assert.equal(isTokenExpired(null, now), false)
  assert.equal(isTokenExpired(undefined, now), false)
  assert.equal(isTokenExpired('not-a-date', now), false)
  assert.equal(isTokenExpired('2026-12-21T11:59:59.000Z', now), true)
  assert.equal(isTokenExpired('2026-12-21T12:00:01.000Z', now), false)
})

test('safeAccountSection defaults unknown values to security', () => {
  assert.equal(safeAccountSection('preferences'), 'preferences')
  assert.equal(safeAccountSection('security'), 'security')
  assert.equal(safeAccountSection('other'), 'security')
  assert.equal(safeAccountSection(undefined), 'security')
})
