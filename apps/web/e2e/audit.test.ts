import assert from 'node:assert/strict'
import test from 'node:test'
import {
  formatAuditDateSpan,
  isAuditDateRangeInvalid,
  parseAuditPaginationHeaders,
} from '../src/lib/audit-helpers.ts'

test('parseAuditPaginationHeaders handles new headers and older servers without headers', () => {
  const withMore = new Headers({
    'x-hoplet-has-more': 'true',
    'x-hoplet-next-cursor': '2026-11-22T12:00:00.000Z|aud-9',
  })
  assert.deepEqual(parseAuditPaginationHeaders(withMore), {
    nextCursor: '2026-11-22T12:00:00.000Z|aud-9',
    hasMore: true,
  })

  const end = new Headers({ 'x-hoplet-has-more': 'false' })
  assert.deepEqual(parseAuditPaginationHeaders(end), { nextCursor: null, hasMore: false })

  const legacy = new Headers()
  assert.deepEqual(parseAuditPaginationHeaders(legacy), { nextCursor: null, hasMore: false })
})

test('isAuditDateRangeInvalid detects inverted YYYY-MM-DD ranges', () => {
  assert.equal(isAuditDateRangeInvalid('', ''), false)
  assert.equal(isAuditDateRangeInvalid('2026-11-01', ''), false)
  assert.equal(isAuditDateRangeInvalid('2026-11-01', '2026-11-01'), false)
  assert.equal(isAuditDateRangeInvalid('2026-11-01', '2026-11-30'), false)
  assert.equal(isAuditDateRangeInvalid('2026-11-30', '2026-11-01'), true)
})

test('formatAuditDateSpan summarizes oldest to newest loaded entries', () => {
  assert.equal(formatAuditDateSpan([], (s) => s), null)
  assert.equal(
    formatAuditDateSpan(
      [{ created_at: '2026-11-22T12:00:00Z' }, { created_at: '2026-11-01T00:00:00Z' }],
      (s) => s.slice(0, 10),
    ),
    '2026-11-01 – 2026-11-22',
  )
})
