// Validate the same environment and Compose model Hoplet stages, without pulling images.
import assert from 'node:assert/strict'
import { execFileSync } from 'node:child_process'
import { readFileSync } from 'node:fs'
import { fileURLToPath } from 'node:url'

const catalog = JSON.parse(readFileSync(new URL('../packages/ui/src/lib/catalog.json', import.meta.url)))
for (const t of catalog.filter(t => t.services)) {
  const file = fileURLToPath(new URL(`../crates/hoplet-server/src/catalog_stacks/${t.id}.yml`, import.meta.url))
  const env = Object.fromEntries(t.variables.map(v => [
    v.key, v.public_url ? 'https://app.example.org' : v.generate ? 'a'.repeat(64) : v.value ?? '',
  ]))
  if (t.id === 'nextcloud') env.NEXTCLOUD_TRUSTED_DOMAINS = 'app.example.org'
  const { services } = JSON.parse(execFileSync('docker', [
    'compose', '--project-name', `catalog-check-${t.id}`, '-f', file, 'config', '--format', 'json',
  ], { env: { PATH: process.env.PATH, HOME: process.env.HOME, ...env } }))
  assert.deepEqual(Object.keys(services).sort(), [...t.services].sort(), t.id)
  assert.equal(services.web.image, t.image)
  assert.ok(services.web.expose.map(Number).includes(t.port), t.id)
  for (const [name, service] of Object.entries(services)) {
    assert.ok(!service.ports?.length && !service.container_name && !service.privileged, name)
    assert.ok(service.network_mode !== 'host', name)
    for (const mount of service.volumes ?? []) assert.equal(mount.type, 'volume', name)
    assert.ok(service.deploy.resources.limits.memory, name)
  }
  const source = readFileSync(file, 'utf8')
  for (const key of Object.keys(env)) assert.ok(source.includes('${' + key), `${t.id}: unused ${key}`)
  console.log(`${t.id} · ${t.services.join(', ')}`)
}
