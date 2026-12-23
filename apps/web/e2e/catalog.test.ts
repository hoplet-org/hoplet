import assert from 'node:assert/strict'
import test from 'node:test'
import { CATALOG, isCatalogStack, prepareCatalogApp } from '../../../packages/ui/src/lib/catalog.ts'

test('catalog stacks use server recipes and isolated generated credentials', () => {
  const stacks = CATALOG.filter(t => t.services?.length)
  assert.deepEqual(stacks.map(t => t.id).sort(), [
    'filebrowser-quantum', 'immich', 'karakeep', 'nextcloud', 'paperless-ngx', 'umami', 'wordpress',
  ])
  for (const t of stacks) {
    const values = Object.fromEntries(t.variables.filter(v => v.public_url).map(v => [v.key, 'https://app.example.org']))
    const { source, generatedSecrets, env } = prepareCatalogApp(t, values)
    assert.equal(source.source_kind, 'local')
    assert.equal(source.build_type, 'compose')
    assert.equal(source.compose_service, 'web')
    assert.equal(isCatalogStack(source), true)
    assert.deepEqual(source.volumes, [])
    assert.equal(source.image, undefined)
    assert.ok(generatedSecrets.length > 0)
    for (const { key, value } of generatedSecrets) {
      assert.match(value, /^[0-9a-f]{64}$/)
      assert.ok(env.some(v => v.key === key && v.is_secret && v.value === value))
    }
    assert.notDeepEqual(generatedSecrets, prepareCatalogApp(t, values).generatedSecrets)
  }
})

test('local uploads remain local and catalog images retain their mounts', () => {
  assert.equal(isCatalogStack({ source_kind: 'local', build_type: 'compose', compose_path: 'docker-compose.yml' }), false)
  const t = CATALOG.find(t => t.id === 'gotify')!
  const { source, generatedSecrets, env } = prepareCatalogApp(t, { GOTIFY_DEFAULTUSER_PASS: 'my-password' })
  assert.deepEqual(source, { source_kind: 'image', image: t.image, volumes: ['/app/data'] })
  assert.deepEqual(generatedSecrets, [])
  assert.equal(env[0].is_secret, true)
})

test('require a public HTTPS origin before creating a project', () => {
  const template = { ...CATALOG[0], variables: [{ key: 'APP_URL', public_url: true }] }
  for (const value of ['', 'http://example.org', 'https://example.org/path', 'https://user@example.org']) {
    assert.throws(() => prepareCatalogApp(template, { APP_URL: value }), /APP_URL/)
  }
})
