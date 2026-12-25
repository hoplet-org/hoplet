#!/usr/bin/env node
// Writes latest.json, the manifest Hoplet Desktop reads to update itself.
//
// Usage: node scripts/release/updater-manifest.mjs <assets-dir> <version> <required-target>...
//   e.g. node scripts/release/updater-manifest.mjs release-assets 0.1.0 linux-x86_64-appimage
//
// Every signed file is checked the way installed apps check it: against the public key in
// tauri.conf.json, and for exactly this version. Installed apps would refuse anything else,
// so this fails instead of publishing it.
import { createHash, createPublicKey, verify } from 'node:crypto'
import { existsSync, readdirSync, readFileSync, writeFileSync } from 'node:fs'
import { join } from 'node:path'
import { fileURLToPath } from 'node:url'

const REPO = 'https://github.com/hoplet-org/hoplet'
const CONF = fileURLToPath(new URL('../../apps/desktop/src-tauri/tauri.conf.json', import.meta.url))

// .deb and .rpm are left out: they belong to the system package manager.
const KINDS = [
  [/\.AppImage$/, 'linux', 'appimage'],
  [/\.app\.tar\.gz$/, 'darwin', 'app'],
  [/-setup\.exe$/, 'windows', 'nsis'],
  [/\.msi$/, 'windows', 'msi'],
]

export function targetFor(name) {
  const kind = KINDS.find(([pattern]) => pattern.test(name))
  if (!kind) return null
  const arch = /(aarch64|arm64)/i.test(name) ? 'aarch64' : /(x86_64|amd64|x64)/i.test(name) ? 'x86_64' : null
  if (!arch) throw new Error(`Cannot tell the CPU architecture of ${name}`)
  return `${kind[1]}-${arch}-${kind[2]}`
}

/** Splits a base64-wrapped minisign file into its lines. */
const minisign = (text) => Buffer.from(text.trim(), 'base64').toString('utf8').split('\n')

export function checkSignature(file, signature, pubkey, version) {
  const key = Buffer.from(minisign(pubkey)[1], 'base64')
  const [, signatureLine, trusted = '', globalLine = ''] = minisign(signature)
  const sig = Buffer.from(signatureLine, 'base64')
  if (sig.length !== 74 || sig.toString('latin1', 0, 2) !== 'ED') throw new Error('unsupported signature format')
  if (!sig.subarray(2, 10).equals(key.subarray(2, 10))) {
    throw new Error('signed with a different key than the public key in tauri.conf.json')
  }
  const spki = Buffer.concat([Buffer.from('302a300506032b6570032100', 'hex'), key.subarray(10)])
  const publicKey = createPublicKey({ key: spki, format: 'der', type: 'spki' })
  const digest = createHash('blake2b512').update(file).digest()
  if (!verify(null, digest, publicKey, sig.subarray(10))) throw new Error('signature does not match the file')

  const comment = trusted.replace(/^trusted comment: /, '')
  const signed = Buffer.concat([sig.subarray(10), Buffer.from(comment)])
  if (!verify(null, signed, publicKey, Buffer.from(globalLine, 'base64'))) {
    throw new Error('signature comment was changed')
  }
  const signedVersion = comment.split('\t').find((part) => part.startsWith('version:'))?.slice('version:'.length)
  if (signedVersion !== version) throw new Error(`signed for version ${signedVersion ?? 'none'}, not ${version}`)
}

export function buildManifest(dir, version, required, pubkey) {
  const platforms = {}
  for (const sigName of readdirSync(dir).filter((f) => f.endsWith('.sig')).sort()) {
    const name = sigName.slice(0, -'.sig'.length)
    const target = targetFor(name)
    if (!target) continue
    if (platforms[target]) throw new Error(`More than one file for ${target}`)
    if (!existsSync(join(dir, name))) throw new Error(`${sigName} has no matching file`)
    // GitHub renames these on upload, which would break the link.
    if (!/^[A-Za-z0-9._-]+$/.test(name)) throw new Error(`Rename "${name}": GitHub changes such names`)
    const signature = readFileSync(join(dir, sigName), 'utf8').trim()
    try {
      checkSignature(readFileSync(join(dir, name)), signature, pubkey, version)
    } catch (e) {
      throw new Error(`${name}: ${e.message}`)
    }
    platforms[target] = { signature, url: `${REPO}/releases/download/v${version}/${name}` }
  }
  const missing = required.filter((target) => !platforms[target])
  if (missing.length) throw new Error(`No signed update for: ${missing.join(', ')}`)
  return { version, pub_date: new Date().toISOString(), platforms }
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  const [dir, rawVersion, ...required] = process.argv.slice(2)
  if (!dir || !rawVersion || required.length === 0) {
    console.error('usage: updater-manifest.mjs <assets-dir> <version> <required-target>...')
    process.exit(2)
  }
  try {
    const { pubkey } = JSON.parse(readFileSync(CONF, 'utf8')).plugins.updater
    const manifest = buildManifest(dir, rawVersion.replace(/^v/, ''), required, pubkey)
    writeFileSync(join(dir, 'latest.json'), `${JSON.stringify(manifest, null, 2)}\n`)
    console.log(`ok: latest.json covers ${Object.keys(manifest.platforms).join(', ')}`)
  } catch (e) {
    console.error(`error: ${e.message}`)
    process.exit(1)
  }
}
