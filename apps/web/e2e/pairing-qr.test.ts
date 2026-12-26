import assert from 'node:assert/strict'
import test from 'node:test'
import { pairingQrPayload } from '../src/lib/pairing-qr.ts'

test('pairing QR payload is versioned JSON with origin and code', () => {
  const payload = pairingQrPayload('https://hoplet.example', 'ABCD-1234')
  assert.deepEqual(JSON.parse(payload), { v: 1, url: 'https://hoplet.example', code: 'ABCD-1234' })
})
