#!/usr/bin/env node
// Runs debug builds of the server and CLI against the real Worker code and a stand-in for PostHog,
// and checks what arrives, and that nothing arrives when telemetry is off or the wait isn't over.
//
//   cargo build -p hoplet-server -p hoplet-cli
//   HOPLET_TELEMETRY_WORKER=<checkout of hoplet-org/telemetry> node scripts/e2e/telemetry.mjs
//
// The Worker lives in a private repository, so only maintainers can run this.

import assert from 'node:assert/strict'
import { execFile, spawn } from 'node:child_process'
import fs from 'node:fs'
import http from 'node:http'
import os from 'node:os'
import path from 'node:path'
import { pathToFileURL } from 'node:url'
import { promisify } from 'node:util'

const checkout = process.env.HOPLET_TELEMETRY_WORKER
if (!checkout) {
  console.error('Set HOPLET_TELEMETRY_WORKER to a checkout of hoplet-org/telemetry')
  process.exit(2)
}
const { default: worker } = await import(pathToFileURL(path.resolve(checkout, 'src/index.ts')).href)

const run = promisify(execFile)
const root = path.resolve(import.meta.dirname, '../..')
const target = path.join(process.env.CARGO_TARGET_DIR ?? path.join(root, 'target'), 'debug')
const tmp = fs.mkdtempSync(path.join(os.tmpdir(), 'hoplet-telemetry-'))
const sleep = (ms) => new Promise((r) => setTimeout(r, ms))
const DAY = 86_400

const listen = async (handler) => {
  const server = http.createServer(async (req, res) => {
    const chunks = []
    for await (const c of req) chunks.push(c)
    await handler(req, Buffer.concat(chunks), res)
  })
  await new Promise((r) => server.listen(0, '127.0.0.1', r))
  return { server, url: `http://127.0.0.1:${server.address().port}` }
}

const events = []
const posthog = await listen((_req, body, res) => {
  events.push(...JSON.parse(body).batch)
  res.end('{}')
})
const refused = []
const edge = await listen(async (req, body, res) => {
  const request = new Request(`https://t.example${req.url}`, { method: req.method, headers: { 'cf-connecting-ip': '203.0.113.9' }, body })
  Object.defineProperty(request, 'cf', { value: { country: 'IN' } })
  const out = await worker.fetch(request, { POSTHOG_HOST: posthog.url, POSTHOG_KEY: 'k' })
  if (out.status !== 204) refused.push(`${out.status} ${await out.text()} ${body}`)
  res.writeHead(out.status).end()
})

const free = await listen(() => {})
const port = free.server.address().port
await new Promise((r) => free.server.close(r))
const base = `http://127.0.0.1:${port}`
const data = path.join(tmp, 'data')
const env = { PATH: process.env.PATH, HOME: tmp, HOPLET_TELEMETRY_URL: `${edge.url}/v1/report` }
let server
const start = async (extra = {}) => {
  server = spawn(path.join(target, 'hoplet-server'), ['--data-dir', data, '--listen', `127.0.0.1:${port}`], {
    env: { ...env, ...extra },
    stdio: ['ignore', fs.openSync(path.join(tmp, 'server.log'), 'a'), fs.openSync(path.join(tmp, 'server.log'), 'a')],
  })
  for (let i = 0; i < 100; i++) {
    if (await fetch(`${base}/api/v1/setup`).then((r) => r.ok, () => false)) return
    await sleep(100)
  }
  throw new Error(`server did not start, see ${tmp}/server.log`)
}
const stop = () => new Promise((r) => (server.once('exit', r), server.kill('SIGTERM')))
const until = async (ok, ms = 8000) => {
  for (const end = Date.now() + ms; Date.now() < end; await sleep(100)) if (ok()) return true
  return false
}
const edit = (file, change) => {
  const s = JSON.parse(fs.readFileSync(file, 'utf8'))
  change(s)
  fs.writeFileSync(file, JSON.stringify(s))
}
const now = () => Math.floor(Date.now() / 1000)
const MARK = 'zqmarker'

let failed = true
try {
  // --- server
  await start()
  const { stdout } = await run(path.join(target, 'hoplet-server'), ['--data-dir', data, 'setup-token'], { env })
  const json = (r) => r.json()
  const setup = await fetch(`${base}/api/v1/setup`, {
    method: 'POST',
    headers: { 'content-type': 'application/json', origin: base },
    body: JSON.stringify({ token: stdout.trim(), name: MARK, email: `${MARK}@example.com`, password: 'a-long-password-1', org_name: MARK }),
  })
  assert.equal(setup.status, 200, await setup.clone().text())
  const cookie = setup.headers.getSetCookie().map((c) => c.split(';')[0]).join('; ')
  const csrf = (await setup.json()).csrf_token
  const call = (method, url, body) =>
    fetch(`${base}${url}`, {
      method,
      headers: { cookie, 'x-hoplet-csrf': csrf, 'content-type': 'application/json', origin: base },
      body: body && JSON.stringify(body),
    })

  let info = await call('GET', '/api/v1/system/telemetry').then(json)
  assert.deepEqual([info.enabled, info.notice_due], [true, true])
  info = await call('POST', '/api/v1/system/telemetry/notice').then(json)
  assert.ok(!info.notice_due && Date.parse(info.sends_from) > Date.now() + 23 * 3600_000)

  assert.equal((await call('POST', '/api/v1/projects', { name: MARK })).ok, true)
  await call('POST', '/api/v1/system/telemetry/views', { view: 'apps.app.logs' })
  await call('POST', '/api/v1/system/telemetry/views', { view: `/apps/${MARK}@x` })
  const preview = (await call('GET', '/api/v1/system/telemetry/preview').then(json)).report
  assert.equal(preview.counts['action.dashboard/project.create'], 1)
  assert.equal(preview.counts['view/apps.app.logs'], 1)
  assert.ok(!JSON.stringify(preview).includes(MARK))
  await stop()

  await start()
  await sleep(1500)
  assert.equal(events.length, 0, 'sent before the wait was over')
  await stop()

  const state = path.join(data, 'telemetry.json')
  edit(state, (s) => (s.notice_at = now() - DAY - 10))
  await start()
  assert.ok(await until(() => events.some((e) => e.event === 'server_report')), `no report. ${refused}`)
  const report = events.find((e) => e.event === 'server_report').properties
  assert.equal(report['action.dashboard/project.create'], 1)
  assert.equal(report.projects, '1')
  assert.equal(events.find((e) => e.event === 'country').properties.country, 'IN')
  const wire = JSON.stringify(events)
  for (const secret of [MARK, '203.0.113.9', os.hostname(), tmp]) assert.ok(!wire.includes(secret), secret)
  await sleep(300)
  assert.ok(JSON.parse(fs.readFileSync(state)).sent_at, 'success was not recorded')

  // --- off, by choice and by environment
  assert.equal((await call('PUT', '/api/v1/system/telemetry', { enabled: false })).status, 200)
  assert.deepEqual(JSON.parse(fs.readFileSync(state)).counts, {})
  await stop()
  const overdue = (s) => Object.assign(s, { sent_at: null, attempted_at: null, notice_at: now() - 9 * DAY })
  edit(state, overdue)
  events.length = 0
  await start()
  await sleep(1500)
  await stop()
  edit(state, (s) => (s.enabled = true))
  await start({ DO_NOT_TRACK: '1' })
  info = await call('GET', '/api/v1/system/telemetry').then(json)
  assert.deepEqual([info.enabled, info.locked_by], [false, 'DO_NOT_TRACK'])
  assert.equal((await call('PUT', '/api/v1/system/telemetry', { enabled: true })).status, 409)
  await sleep(1500)
  assert.equal(events.length, 0, 'sent while off')
  await stop()

  // --- CLI
  const cliDir = path.join(tmp, 'cli')
  const cliEnv = { ...env, HOPLET_CONFIG: path.join(cliDir, 'config.toml') }
  const cli = (args, extra = {}) =>
    run(path.join(target, 'hoplet'), args, { env: { ...cliEnv, ...extra } }).then((r) => ({ ...r, code: 0 }), (e) => e)
  await cli(['completions', 'bash'])
  assert.ok(!fs.existsSync(path.join(cliDir, 'telemetry.json')), 'counted before the notice')
  await cli(['telemetry', 'on'])
  const failing = await cli(['--server', `https://${MARK}.invalid`, 'apps', 'show', MARK], { HOPLET_TOKEN: MARK })
  assert.notEqual(failing.code, 0)
  const cliState = path.join(cliDir, 'telemetry.json')
  edit(cliState, (s) => (s.notice_at = now() - DAY - 10))
  const began = Date.now()
  await cli(['completions', 'bash'])
  const took = Date.now() - began
  assert.ok(await until(() => events.some((e) => e.event === 'cli_report')), `no CLI report. ${refused}`)
  const usage = events.find((e) => e.event === 'cli_report').properties
  assert.equal(usage['command/apps.show'], 1)
  assert.equal(usage[`command.failed/apps.show.${failing.code}`], 1)
  assert.equal(usage['flag/server'], 1)
  assert.ok(!JSON.stringify(events).includes(MARK))

  // An endpoint that never answers must not slow a command down.
  const hang = await listen(() => new Promise(() => {}))
  edit(cliState, overdue)
  const slow = Date.now()
  await cli(['completions', 'bash'], { HOPLET_TELEMETRY_URL: hang.url })
  assert.ok(Date.now() - slow < 2000, 'waited for the endpoint')
  hang.server.closeAllConnections()
  hang.server.close()

  events.length = 0
  edit(cliState, overdue)
  await cli(['completions', 'bash'], { HOPLET_TELEMETRY: 'off' })
  await cli(['completions', 'bash'], { CI: 'true' })
  await sleep(1000)
  assert.equal(events.length, 0, 'CLI sent while off')

  assert.deepEqual(refused, [])
  failed = false
  console.log(`telemetry: ok (CLI command with a report due took ${took} ms)`)
  console.log(JSON.stringify(report, null, 2))
} finally {
  if (server?.exitCode === null) server.kill('SIGKILL')
  posthog.server.close()
  edge.server.close()
  if (failed) console.error(`kept ${tmp}`)
  else fs.rmSync(tmp, { recursive: true, force: true })
}
