import assert from 'node:assert/strict'
import test from 'node:test'
import { errorPlace } from './errorPlace.ts'

test('keeps the place and drops the message', () => {
  const e = new TypeError('acme-secret.js:1:1 is not a function')
  e.stack = 'render@tauri://localhost/assets/index-4f2a.js:12:345\nother@tauri://localhost/x.js:1:2'
  assert.equal(errorPlace(e), 'TypeError:index-4f2a.js:12:345')
  assert.equal(errorPlace('acme failed'), 'Error:unknown:0')
})

test('never reads a place out of the message', () => {
  // V8 puts the message at the top of the stack.
  const e = new TypeError('cannot open acme-secret.js:1:1')
  e.stack = `TypeError: ${e.message}\n    at render (http://tauri.localhost/assets/index-4f2a.js:12:345)`
  assert.equal(errorPlace(e), 'TypeError:index-4f2a.js:12:345')
})
