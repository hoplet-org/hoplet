import test from 'node:test'
import assert from 'node:assert/strict'
import { pairingQrPayload } from '../../web/src/lib/pairing-qr.ts'
import { httpsUrl, parsePairingQr } from '../src/lib/pairing.ts'
import { writeCache, readCache, purgeCache } from '../src/lib/cache.ts'

test('dashboard pairing works with public, Tailscale and LAN addresses', () => {
  for (const url of ['https://hoplet.example', 'https://box.tail.ts.net', 'https://[fd00::1]:9443']) {
    const result = parsePairingQr(pairingQrPayload(url, 'ABCD-1234'))
    assert.deepEqual(result, { url, code: 'ABCD1234' })
    assert.equal(httpsUrl(result.url), url)
  }
  assert.deepEqual(parsePairingQr('hoplet://pair?code=abcd-1234&fp=untrusted'), {code:'ABCD1234'})
})
test('rejects unsupported codes and unsafe origins', () => {
  for (const raw of ['{}','null','hoplet://pair?code=123','{"v":2,"code":"12345678"}']) {
    assert.equal(parsePairingQr(raw), null)
  }
  for (const url of ['http://box','https://foo@box','https://box/a','https://box?token=secret']) {
    assert.equal(httpsUrl(url), null)
  }
})
test('offline view omits private fields and cannot be repopulated by late requests after revocation', () => {
  const data = new Map()
  globalThis.localStorage = {
    getItem: key => data.get(key), setItem: (key, value) => data.set(key, value), removeItem: key => data.delete(key),
  }
  const snapshot = {apps:[{name:'app',status:'running',git_branch:'private'}], databases:[], system:null}
  writeCache('one',snapshot,42)
  assert.equal(readCache('one').data.apps[0].name,'app')
  assert.doesNotMatch(JSON.stringify(readCache('one')), /private/)
  purgeCache('one')
  writeCache('one',snapshot,43)
  assert.equal(readCache('one'),null)
})
