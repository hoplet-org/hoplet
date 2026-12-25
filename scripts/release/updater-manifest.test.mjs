import assert from 'node:assert/strict'
import { createHash, generateKeyPairSync, randomBytes, sign } from 'node:crypto'
import { mkdtempSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import test from 'node:test'
import { buildManifest, targetFor } from './updater-manifest.mjs'

/** A throwaway minisign key pair in the format `tauri signer` writes. */
function testKey() {
  const { publicKey, privateKey } = generateKeyPairSync('ed25519')
  const id = randomBytes(8)
  const raw = publicKey.export({ format: 'der', type: 'spki' }).subarray(-32)
  const wrap = (lines) => Buffer.from(`${lines.join('\n')}\n`).toString('base64')
  return {
    pubkey: wrap(['untrusted comment: test', Buffer.concat([Buffer.from('Ed'), id, raw]).toString('base64')]),
    sign(file, version) {
      const sig = sign(null, createHash('blake2b512').update(file).digest(), privateKey)
      const comment = `timestamp:1\tfile:x\tversion:${version}`
      return wrap([
        'untrusted comment: test',
        Buffer.concat([Buffer.from('ED'), id, sig]).toString('base64'),
        `trusted comment: ${comment}`,
        sign(null, Buffer.concat([sig, Buffer.from(comment)]), privateKey).toString('base64'),
      ])
    },
  }
}

function withAssets(files, run) {
  const dir = mkdtempSync(join(tmpdir(), 'hoplet-manifest-'))
  try {
    for (const [name, content] of Object.entries(files)) writeFileSync(join(dir, name), content)
    return run(dir)
  } finally {
    rmSync(dir, { recursive: true })
  }
}

const key = testKey()
const app = 'Hoplet.Desktop_0.2.0_amd64.AppImage'
const LINUX = ['linux-x86_64-appimage']

test('lists signed files under the release tag and skips system packages', () => {
  const deb = 'Hoplet.Desktop_0.2.0_amd64.deb'
  withAssets({ [app]: 'app', [`${app}.sig`]: key.sign('app', '0.2.0'), [deb]: 'deb', [`${deb}.sig`]: 'ignored' }, (dir) => {
    const { version, platforms } = buildManifest(dir, '0.2.0', LINUX, key.pubkey)
    assert.equal(version, '0.2.0')
    assert.deepEqual(Object.keys(platforms), LINUX)
    assert.equal(platforms[LINUX[0]].url, `https://github.com/hoplet-org/hoplet/releases/download/v0.2.0/${app}`)
  })
})

test('refuses what installed apps would refuse', () => {
  const cases = [
    [{ [app]: 'app', [`${app}.sig`]: testKey().sign('app', '0.2.0') }, /different key/],
    [{ [app]: 'changed', [`${app}.sig`]: key.sign('app', '0.2.0') }, /does not match the file/],
    [{ [app]: 'app', [`${app}.sig`]: key.sign('app', '0.1.0') }, /signed for version 0\.1\.0/],
    [{ [app]: 'app' }, /No signed update for: linux-x86_64-appimage/],
    [{ [`${app}.sig`]: key.sign('app', '0.2.0') }, /no matching file/],
  ]
  for (const [files, message] of cases) {
    withAssets(files, (dir) => assert.throws(() => buildManifest(dir, '0.2.0', LINUX, key.pubkey), message))
  }
})

test('recognises the file names of every platform', () => {
  assert.equal(targetFor('hoplet-desktop-linux-arm64.AppImage'), 'linux-aarch64-appimage')
  assert.equal(targetFor('hoplet-desktop-macos-arm64.app.tar.gz'), 'darwin-aarch64-app')
  assert.equal(targetFor('Hoplet.Desktop_0.2.0_x64-setup.exe'), 'windows-x86_64-nsis')
  assert.equal(targetFor('Hoplet.Desktop_0.2.0_x64_en-US.msi'), 'windows-x86_64-msi')
  assert.equal(targetFor('Hoplet.Desktop_0.2.0_amd64.deb'), null)
  assert.throws(() => targetFor('Hoplet.Desktop.app.tar.gz'), /architecture/)
})
