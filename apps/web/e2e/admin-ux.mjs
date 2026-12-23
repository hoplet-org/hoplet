// Regression checks for web admin UX fixes (auth, shell, nav, command menu, settings, account, tokens, audit, network, github).
// Serves built React output (HOPLET_WEB_DIST or apps/web/dist) with disposable API fixtures — no running Hoplet server needed.
import assert from 'node:assert/strict'
import { createServer } from 'node:http'
import { readFile, stat } from 'node:fs/promises'
import path from 'node:path'
import { fileURLToPath } from 'node:url'
import { launch } from './browser.mjs'

const here = path.dirname(fileURLToPath(import.meta.url))
const distDir = path.resolve(process.env.HOPLET_WEB_DIST || path.join(here, '../dist'))

const MIME = {
  '.html': 'text/html; charset=utf-8',
  '.js': 'text/javascript; charset=utf-8',
  '.css': 'text/css; charset=utf-8',
  '.svg': 'image/svg+xml',
  '.png': 'image/png',
  '.ico': 'image/x-icon',
  '.woff2': 'font/woff2',
  '.json': 'application/json',
}

async function startStaticServer(dir) {
  const server = createServer(async (req, res) => {
    const reqPath = (req.url || '/').split('?')[0]
    let filePath = path.join(dir, reqPath === '/' ? 'index.html' : reqPath)
    if (!filePath.startsWith(dir + path.sep)) {
      res.writeHead(404).end()
      return
    }
    try {
      const info = await stat(filePath)
      if (info.isDirectory()) filePath = path.join(filePath, 'index.html')
    } catch {
      filePath = path.join(dir, 'index.html')
    }
    try {
      const data = await readFile(filePath)
      res.writeHead(200, { 'content-type': MIME[path.extname(filePath)] || 'application/octet-stream' })
      res.end(data)
    } catch {
      res.writeHead(404)
      res.end('Not found')
    }
  })
  await new Promise((resolve) => server.listen(0, '127.0.0.1', resolve))
  const addr = server.address()
  return { server, url: `http://127.0.0.1:${addr.port}` }
}

const nowIso = new Date().toISOString()
const pastIso = new Date(Date.now() - 2 * 24 * 60 * 60 * 1000).toISOString()
const futureIso = new Date(Date.now() + 30 * 24 * 60 * 60 * 1000).toISOString()

const PROJECTS = [
  { id: 'proj-alpha', name: 'Alpha Platform', slug: 'alpha-platform', description: 'Core APIs', app_count: 1, created_at: pastIso, spec_revision: 1 },
  { id: 'proj-beta', name: 'Beta Billing', slug: 'beta-billing', description: 'Payments', app_count: 0, created_at: pastIso, spec_revision: 1 },
]

const APPS = [
  {
    id: 'app-web',
    project_id: 'proj-alpha',
    project_name: 'Alpha Platform',
    name: 'Checkout Web',
    slug: 'checkout-web',
    source_kind: 'image',
    image: 'nginx:alpine',
    dockerfile_path: 'Dockerfile',
    port: 80,
    domains: [],
    volumes: [],
    auto_deploy: false,
    status: 'running',
    created_at: pastIso,
    updated_at: nowIso,
  },
]

const DATABASES = [
  {
    id: 'db-main',
    project_id: 'proj-alpha',
    name: 'main-pg',
    db_name: 'appdb',
    engine: 'postgres',
    host: 'main-pg',
    port: 5432,
    status: 'running',
    created_at: pastIso,
  },
]

const TOKENS = [
  {
    id: 'tok-active',
    name: 'CI Deploy',
    prefix: 'hoplet_act1',
    role: 'developer',
    created_at: pastIso,
    last_used_at: nowIso,
    expires_at: futureIso,
  },
  {
    id: 'tok-expired',
    name: 'CI Deploy',
    prefix: 'hoplet_exp2',
    role: 'viewer',
    created_at: pastIso,
    last_used_at: null,
    expires_at: pastIso,
  },
]

const DEVICES = [
  {
    id: 'dev-1',
    name: 'Work Laptop',
    prefix: 'hoplet_dev1',
    role: 'admin',
    current: false,
    created_at: pastIso,
    last_used_at: nowIso,
    last_ip: '192.168.1.10',
  },
  {
    id: 'dev-2',
    name: 'Work Laptop',
    prefix: 'hoplet_dev2',
    role: 'viewer',
    current: false,
    created_at: pastIso,
    last_used_at: pastIso,
    last_ip: '10.0.0.5',
  },
]

const SESSIONS = [
  {
    id: 'sess-current-1111',
    user_agent: 'Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 Chrome/131.0.0.0 Safari/537.36',
    ip: '127.0.0.1',
    current: true,
    created_at: pastIso,
    last_active_at: nowIso,
  },
  {
    id: 'sess-iphone-2222',
    user_agent: 'Mozilla/5.0 (iPhone; CPU iPhone OS 18_1 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/18.1 Mobile/15E148 Safari/604.1',
    ip: '192.168.1.44',
    current: false,
    created_at: pastIso,
    last_active_at: nowIso,
  },
  {
    id: 'sess-iphone-3333',
    user_agent: 'Mozilla/5.0 (iPhone; CPU iPhone OS 18_1 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/18.1 Mobile/15E148 Safari/604.1',
    ip: '192.168.1.44',
    current: false,
    created_at: pastIso,
    last_active_at: pastIso,
  },
]

const AUDIT_ENTRIES = [
  {
    id: 'aud-1',
    action: 'app.deploy',
    actor: 'ada@example.com',
    target: 'Checkout Web',
    detail: 'manual deploy',
    ip: '127.0.0.1',
    created_at: nowIso,
  },
]

const ROLE_RANK = { viewer: 0, developer: 1, admin: 2, owner: 3 }

function makeMe(role) {
  return {
    csrf_token: 'csrf-test',
    must_change_password: false,
    role,
    user: { id: `user-${role}`, name: `Test ${role}`, email: `${role}@example.com`, avatar_url: null, created_at: pastIso },
    org: { id: 'org-1', name: 'Northstar Ops', slug: 'northstar', logo_url: null, accent_color: 'emerald', env_label: 'Staging', env_color: 'amber', created_at: pastIso },
  }
}

async function attachApiFixtures(page, role, calls, options = {}) {
  const rank = ROLE_RANK[role]
  await page.route('**/api/v1/**', async (route) => {
    const req = route.request()
    const url = new URL(req.url())
    const p = url.pathname
    const method = req.method()
    calls.push({ method, path: p, search: url.search })

    if (p === '/api/v1/events') {
      return route.fulfill({ status: 204, body: '' })
    }
    if (p === '/api/v1/setup') {
      return route.fulfill({
        json: {
          setup_complete: true,
          branding: { org_name: 'Northstar Ops', logo_url: null, accent_color: 'emerald', env_label: 'Staging', env_color: 'amber' },
        },
      })
    }
    if (p === '/api/v1/auth/me') return route.fulfill({ json: makeMe(role) })
    if (p === '/api/v1/system') {
      return route.fulfill({
        json: {
          version: '0.0.1',
          engine: 'docker',
          engine_version: '27.0',
          apps_running: 1,
          apps_total: 1,
          cpu_percent: 12.4,
          memory_total: 8 * 1024 ** 3,
          memory_used: 2 * 1024 ** 3,
          disk_total: 100 * 1024 ** 3,
          disk_used: 20 * 1024 ** 3,
          proxy_ready: true,
          proxy_sync_at: nowIso,
        },
      })
    }
    if (p === '/api/v1/system/metrics') return route.fulfill({ json: { range: '1h', step_seconds: 60, memory_total: 8 * 1024 ** 3, points: [] } })
    if (p === '/api/v1/system/budget') {
      return route.fulfill({
        json: {
          host_total_bytes: 8 * 1024 ** 3,
          system_reserve_bytes: 1024 ** 3,
          server_overhead_bytes: 256 * 1024 ** 2,
          databases_bytes: 512 * 1024 ** 2,
          available_bytes: 6 * 1024 ** 3,
          guaranteed_high_bytes: 2 * 1024 ** 3,
          worst_case_max_bytes: 4 * 1024 ** 3,
          overcommit_ratio: 0.33,
          max_overcommit_ratio: 1.5,
          memory_high_supported: true,
          status: 'ok',
          items: [],
          warnings: [],
          errors: [],
        },
      })
    }
    if (p === '/api/v1/system/mcp-policy') return route.fulfill({ json: { mcp_apply: 'approval' } })
    if (p === '/api/v1/system/network') {
      return route.fulfill({
        json: {
          public_ip: '203.0.113.10',
          lan_addresses: ['192.168.1.5'],
          tailscale: null,
          your_address: '127.0.0.1',
          dashboard_access: 'lan',
          dashboard_domain: { host: 'hoplet.internal.test', tls_mode: 'internal' },
        },
      })
    }
    if (p === '/api/v1/projects') return route.fulfill({ json: PROJECTS })
    if (p === '/api/v1/projects/proj-alpha') return route.fulfill({ json: PROJECTS[0] })
    if (p.endsWith('/spec')) return route.fulfill({ json: { toml: '', revision: 1, updated_at: nowIso } })
    if (p.endsWith('/spec/revisions')) return route.fulfill({ json: [] })
    if (p.endsWith('/spec/plans')) return route.fulfill({ json: [] })
    if (p.endsWith('/drift')) return route.fulfill({ json: { items: [], checked_at: nowIso } })
    if (p.endsWith('/secrets')) return route.fulfill({ json: [] })
    if (p === '/api/v1/apps') return route.fulfill({ json: APPS })
    if (p === '/api/v1/apps/app-web') return route.fulfill({ json: APPS[0] })
    if (p === '/api/v1/apps/app-web/deployments') return route.fulfill({ json: [] })
    if (p === '/api/v1/apps/app-web/env') return route.fulfill({ json: [] })
    if (p === '/api/v1/apps/app-web/domains') return route.fulfill({ json: [] })
    if (p === '/api/v1/databases') return route.fulfill({ json: DATABASES })
    if (p === '/api/v1/databases/engines') return route.fulfill({ json: [] })
    if (p === '/api/v1/tokens') return route.fulfill({ json: TOKENS })
    if (p === '/api/v1/devices') return route.fulfill({ json: DEVICES })
    if (p === '/api/v1/account/sessions') return route.fulfill({ json: SESSIONS })
    if (p === '/api/v1/account/totp') return route.fulfill({ json: { enabled: false, recovery_codes_left: 0 } })
    if (p === '/api/v1/github') {
      return route.fulfill({
        json: {
          app: options.githubConnected
            ? { name: 'hoplet-app', owner: 'northstar', html_url: 'https://github.com/apps/hoplet-app', install_url: 'https://github.com/apps/hoplet-app/installations/new', created_at: pastIso }
            : null,
          webhook_url: '/api/v1/hooks/github',
          webhook_full_url: 'http://127.0.0.1:8080/api/v1/hooks/github',
          poll_interval: 60,
        },
      })
    }
    if (p === '/api/v1/github/repos') {
      if (rank < 1) return route.fulfill({ status: 403, json: { error: { code: 'forbidden', message: 'developer required' } } })
      return route.fulfill({ json: [] })
    }
    if (p === '/api/v1/github/manifest/complete') {
      if (rank < 2) return route.fulfill({ status: 403, json: { error: { code: 'forbidden', message: 'admin required' } } })
      return route.fulfill({ status: 200, json: { app: null, webhook_url: '/api/v1/hooks/github', poll_interval: 60 } })
    }
    if (p === '/api/v1/members') {
      if (rank < 2) return route.fulfill({ status: 403, json: { error: { code: 'forbidden', message: 'admin required' } } })
      return route.fulfill({
        json: [
          { user_id: 'user-owner', name: 'Ada Lovelace', email: 'ada@example.com', role: 'owner', avatar_url: null, last_login_at: nowIso, created_at: pastIso },
        ],
      })
    }
    if (p === '/api/v1/alerts/channels') {
      if (rank < 2) return route.fulfill({ status: 403, json: { error: { code: 'forbidden', message: 'admin required' } } })
      return route.fulfill({
        json: [
          { id: 'ch-1', name: 'Ops Slack', url_host: 'hooks.slack.com', events: ['deploy_failed'], enabled: true, last_sent_at: nowIso, last_attempt_at: nowIso, last_error: null, created_at: pastIso },
          { id: 'ch-2', name: 'Backup Alerts', url_host: 'discord.com', events: ['backup_failed'], enabled: true, last_sent_at: null, last_attempt_at: null, last_error: null, created_at: pastIso },
        ],
      })
    }
    if (p === '/api/v1/audit') {
      if (rank < 2) return route.fulfill({ status: 403, json: { error: { code: 'forbidden', message: 'admin required' } } })
      return route.fulfill({
        headers: { 'x-hoplet-has-more': 'false' },
        json: AUDIT_ENTRIES,
      })
    }
    return route.fulfill({ json: {} })
  })
}

const { server, url: base } = await startStaticServer(distDir)
const browser = await launch()
let failed = 0
const ok = (msg) => console.log('  ok   ', msg)
const fail = (msg, err) => {
  failed++
  console.log('  FAIL ', msg, err ? `— ${err}` : '')
}

async function check(name, fn) {
  try {
    await fn()
    ok(name)
  } catch (e) {
    fail(name, e instanceof Error ? e.message.split('\n')[0] : String(e))
  }
}

try {
  // 1. Mobile navigation drawer: touch click + keyboard Enter + pinned project + current route + focus h1 + single <main>
  {
    const ctx = await browser.newContext({ viewport: { width: 390, height: 844 }, hasTouch: true })
    await ctx.addInitScript(() => {
      localStorage.setItem('hoplet-prefs', JSON.stringify({ pinnedProjects: ['proj-alpha'] }))
    })
    const page = await ctx.newPage()
    const pageErrors = []
    page.on('pageerror', (e) => { pageErrors.push(e.message); console.log('PAGEERROR:', e.message) })
    page.on('console', (m) => { if (m.type() === 'error') console.log('CONSOLE:', m.text()) })
    await attachApiFixtures(page, 'owner', [])

    await page.goto(`${base}/`)
    await page.getByRole('heading', { level: 1, name: 'Overview' }).waitFor({ timeout: 5000 })

    await check('single <main> landmark on desktop/mobile shell', async () => {
      assert.equal(await page.locator('main').count(), 1)
    })

    await check('mobile drawer closes on nav tap (Team) and focuses heading', async () => {
      await page.getByRole('button', { name: 'Toggle sidebar' }).tap()
      const drawer = page.locator('[data-sidebar="sidebar"][data-mobile="true"]')
      await drawer.waitFor()
      await drawer.getByRole('link', { name: 'Team' }).tap()
      await page.waitForURL('**/settings/team')
      await drawer.waitFor({ state: 'detached', timeout: 3000 })
      await page.waitForFunction(() => document.activeElement?.tagName === 'H1' && document.activeElement.textContent?.includes('Team'), { timeout: 3000 })
    })

    await check('mobile drawer closes on keyboard Enter (pinned project) and focuses heading', async () => {
      await page.getByRole('button', { name: 'Toggle sidebar' }).click()
      const drawer = page.locator('[data-sidebar="sidebar"][data-mobile="true"]')
      await drawer.waitFor()
      const link = drawer.getByRole('link', { name: 'Alpha Platform' })
      await link.focus()
      await page.keyboard.press('Enter')
      await page.waitForURL('**/projects/proj-alpha')
      await drawer.waitFor({ state: 'detached', timeout: 3000 })
      await page.waitForFunction(() => document.activeElement?.tagName === 'H1' && document.activeElement.textContent?.includes('Alpha Platform'), { timeout: 3000 })
    })

    await check('mobile drawer closes on current route link and focuses heading', async () => {
      await page.getByRole('button', { name: 'Toggle sidebar' }).tap()
      const drawer = page.locator('[data-sidebar="sidebar"][data-mobile="true"]')
      await drawer.waitFor()
      await drawer.getByRole('link', { name: 'Alpha Platform' }).tap()
      await drawer.waitFor({ state: 'detached', timeout: 3000 })
      await page.waitForFunction(() => document.activeElement?.tagName === 'H1' && document.activeElement.textContent?.includes('Alpha Platform'), { timeout: 3000 })
    })

    // Tokens at 390px: Expired badge visible, unique aria-labels, no horizontal overflow
    await page.goto(`${base}/settings/tokens`)
    await page.getByRole('heading', { level: 1, name: 'Access tokens' }).waitFor()
    await page.getByText('hoplet_exp2…').first().waitFor()
    await check('tokens at 390px show Active and Expired statuses without overflow', async () => {
      assert.equal(await page.getByText('Expired', { exact: true }).locator('visible=true').count(), 1)
      assert.equal(await page.getByText('Active', { exact: true }).locator('visible=true').count(), 1)
      const revokeLabels = await page
        .locator('button[aria-label^="Revoke token "]')
        .locator('visible=true')
        .evaluateAll((els) => els.map((e) => e.getAttribute('aria-label')))
      assert.equal(revokeLabels.length, 2, `Got revoke labels: ${JSON.stringify(revokeLabels)}`)
      assert.equal(new Set(revokeLabels).size, 2, `Duplicate revoke labels: ${JSON.stringify(revokeLabels)}`)
      const overflow = await page.evaluate(() => document.documentElement.scrollWidth - window.innerWidth)
      assert.ok(overflow <= 1, `Horizontal overflow: ${overflow}px`)
      await page.screenshot({ path: '/tmp/hoplet-admin-shots/tokens-390.png', fullPage: true })
    })

    // Account at 390px: iPhone UA detected properly, unique Revoke labels, tab persisted across reload
    await page.goto(`${base}/settings/account`)
    await page.getByRole('heading', { level: 1, name: 'Account' }).waitFor()
    await page.getByText('Safari on iPhone').first().waitFor()
    await page.getByText('Work Laptop').first().waitFor()
    await check('account at 390px identifies iPhone Safari and gives unique revoke labels', async () => {
      assert.ok((await page.getByText('Safari on iPhone').count()) >= 1)
      assert.equal(await page.getByText('Safari on macOS').count(), 0)
      const devRevoke = await page.locator('button[aria-label^="Revoke device "]').evaluateAll((els) => els.map((e) => e.getAttribute('aria-label')))
      const sessRevoke = await page.locator('button[aria-label^="Revoke session "]').evaluateAll((els) => els.map((e) => e.getAttribute('aria-label')))
      assert.equal(devRevoke.length, 2, `Got device revoke labels: ${JSON.stringify(devRevoke)}`)
      assert.equal(new Set(devRevoke).size, 2, `Duplicate device revoke labels: ${JSON.stringify(devRevoke)}`)
      assert.equal(sessRevoke.length, 2, `Got session revoke labels: ${JSON.stringify(sessRevoke)}`)
      assert.equal(new Set(sessRevoke).size, 2, `Duplicate session revoke labels: ${JSON.stringify(sessRevoke)}`)
      const overflow = await page.evaluate(() => document.documentElement.scrollWidth - window.innerWidth)
      assert.ok(overflow <= 1, `Horizontal overflow: ${overflow}px`)
      await page.screenshot({ path: '/tmp/hoplet-admin-shots/account-390.png', fullPage: true })
    })

    await check('account selected tab persists across reload', async () => {
      await page.getByRole('tab', { name: 'Preferences' }).click()
      await page.waitForURL('**?tab=preferences')
      await page.reload()
      await page.getByText('Appearance').waitFor()
      assert.ok(page.url().includes('tab=preferences'))
    })

    // Audit filters persist across reload
    await page.goto(`${base}/settings/audit`)
    await page.getByRole('heading', { level: 1, name: 'Audit log' }).waitFor()
    await check('audit filters persist across reload', async () => {
      await page.getByLabel('Filter audit events').fill('deploy')
      await page.getByLabel('From date').fill('2026-12-01')
      await page.getByLabel('To date').fill('2026-12-21')
      await page.waitForURL((u) => u.searchParams.get('q') === 'deploy' && u.searchParams.get('since') === '2026-12-01' && u.searchParams.get('until') === '2026-12-21')
      await page.reload()
      await page.getByRole('heading', { level: 1, name: 'Audit log' }).waitFor()
      assert.equal(await page.getByLabel('Filter audit events').inputValue(), 'deploy')
      assert.equal(await page.getByLabel('From date').inputValue(), '2026-12-01')
      assert.equal(await page.getByLabel('To date').inputValue(), '2026-12-21')
    })

    // Network at 390px overflow check
    await page.goto(`${base}/settings/network`)
    await page.getByRole('heading', { level: 1, name: 'Network' }).waitFor()
    await check('network at 390px has no horizontal overflow', async () => {
      const overflow = await page.evaluate(() => document.documentElement.scrollWidth - window.innerWidth)
      assert.ok(overflow <= 1, `Horizontal overflow: ${overflow}px`)
      await page.screenshot({ path: '/tmp/hoplet-admin-shots/network-390.png', fullPage: true })
    })

    await check('no uncaught page errors in mobile owner run', async () => {
      assert.deepEqual(pageErrors, [])
    })
    await ctx.close()
  }

  // 2. RBAC parity across viewer, developer, admin, owner + command menu search
  for (const role of ['viewer', 'developer', 'admin', 'owner']) {
    const ctx = await browser.newContext({ viewport: { width: 1280, height: 800 } })
    const page = await ctx.newPage()
    const calls = []
    await attachApiFixtures(page, role, calls)

    await check(`${role}: sidebar & Ctrl+K match role permissions`, async () => {
      await page.goto(`${base}/`)
      await page.getByRole('heading', { level: 1, name: 'Overview' }).waitFor()
      const isAdmin = ROLE_RANK[role] >= ROLE_RANK.admin
      const isDev = ROLE_RANK[role] >= ROLE_RANK.developer
      const sidebar = page.locator('[data-sidebar="sidebar"]').first()
      assert.equal(await sidebar.getByRole('link', { name: 'General' }).count(), isAdmin ? 1 : 0)
      assert.equal(await sidebar.getByRole('link', { name: 'Team' }).count(), isAdmin ? 1 : 0)
      assert.equal(await sidebar.getByRole('link', { name: 'Alerts' }).count(), isAdmin ? 1 : 0)
      assert.equal(await sidebar.getByRole('link', { name: 'Audit log' }).count(), isAdmin ? 1 : 0)
      assert.equal(await sidebar.getByRole('link', { name: 'GitHub' }).count(), isDev ? 1 : 0)
      assert.equal(await sidebar.getByRole('link', { name: 'Network' }).count(), 1)

      // Open command menu with Ctrl+K and verify app/project search + role gating
      await page.keyboard.press('Control+k')
      const cmdDialog = page.getByRole('dialog', { name: 'Jump to' })
      await cmdDialog.waitFor()
      const input = cmdDialog.getByPlaceholder(/Search pages, projects, apps/)
      await input.fill('Checkout')
      await cmdDialog.getByRole('option', { name: /Checkout Web/ }).waitFor()
      await input.fill('Beta Billing')
      await cmdDialog.getByRole('option', { name: /Beta Billing/ }).waitFor()
      await input.fill('Audit log')
      if (isAdmin) {
        await cmdDialog.getByRole('option', { name: /Audit log/ }).waitFor()
      } else {
        assert.equal(await cmdDialog.getByRole('option', { name: /Audit log/ }).count(), 0)
      }
      await page.keyboard.press('Escape')
    })

    await check(`${role}: direct /settings/general matches server permissions`, async () => {
      await page.goto(`${base}/settings/general`)
      await page.getByRole('heading', { level: 1, name: 'General' }).waitFor()
      const isAdmin = ROLE_RANK[role] >= ROLE_RANK.admin
      assert.equal(await page.getByRole('textbox', { name: 'Organization name' }).count(), isAdmin ? 1 : 0)
      assert.equal(await page.getByRole('button', { name: 'Save changes' }).count(), isAdmin ? 1 : 0)
      assert.equal(await page.getByRole('button', { name: 'Allow safe' }).count(), isAdmin ? 1 : 0)
      // Values stay readable for all roles
      assert.ok((await page.getByText('Northstar Ops').count()) >= 1)
      if (role === 'viewer') {
        await page.screenshot({ path: '/tmp/hoplet-admin-shots/general-viewer-1280.png', fullPage: true })
      }
    })

    await check(`${role}: direct /settings/team, /alerts, /audit avoid forbidden calls/forms`, async () => {
      const isAdmin = ROLE_RANK[role] >= ROLE_RANK.admin
      for (const route of ['/settings/team', '/settings/alerts', '/settings/audit']) {
        calls.length = 0
        await page.goto(`${base}${route}`)
        await page.getByRole('heading', { level: 1 }).waitFor()
        if (isAdmin) {
          assert.equal(await page.getByText('Admin access required').count(), 0)
        } else {
          await page.getByText('Admin access required').waitFor()
          assert.equal(await page.getByRole('button', { name: 'Add member' }).count(), 0)
          assert.equal(await page.getByRole('button', { name: 'New channel' }).count(), 0)
          const forbidden = calls.filter((c) => ['/api/v1/members', '/api/v1/alerts/channels', '/api/v1/audit'].includes(c.path))
          assert.equal(forbidden.length, 0, `Unexpected call for ${role} on ${route}: ${JSON.stringify(forbidden)}`)
        }
      }
    })

    await check(`${role}: direct /settings/network matches owner permissions`, async () => {
      const isOwner = role === 'owner'
      await page.goto(`${base}/settings/network`)
      await page.getByRole('heading', { level: 1, name: 'Network' }).waitFor()
      assert.equal(await page.getByRole('button', { name: 'Save address' }).count(), isOwner ? 1 : 0)
      assert.equal(await page.getByRole('radio', { name: /Local network/ }).count(), isOwner ? 1 : 0)
      assert.ok((await page.getByText('hoplet.internal.test').count()) >= 1)
    })

    await check(`${role}: direct /settings/github/callback avoids forbidden mutation`, async () => {
      calls.length = 0
      await page.goto(`${base}/settings/github/callback?code=abc&state=xyz`)
      const isAdmin = ROLE_RANK[role] >= ROLE_RANK.admin
      if (!isAdmin) {
        await page.getByText('Admin role is required to connect a GitHub App.').waitFor()
        const completeCalls = calls.filter((c) => c.path === '/api/v1/github/manifest/complete')
        assert.equal(completeCalls.length, 0)
      }
    })

    await ctx.close()
  }

  // 3. Alerts unique accessible names for Test buttons + auth pages single main & no eyebrow kickers
  {
    const ctx = await browser.newContext({ viewport: { width: 1280, height: 800 } })
    const page = await ctx.newPage()
    await attachApiFixtures(page, 'admin', [])
    await page.goto(`${base}/settings/alerts`)
    await page.getByRole('heading', { level: 1, name: 'Alerts' }).waitFor()
    await check('alerts test buttons have unique accessible names', async () => {
      const labels = await page.locator('button[aria-label^="Send test alert to "]').evaluateAll((els) => els.map((e) => e.getAttribute('aria-label')))
      assert.deepEqual(labels, ['Send test alert to Ops Slack', 'Send test alert to Backup Alerts'])
    })
    await ctx.close()
  }

  // 4. Unauthenticated auth pages (login) single <main> and clean layout at 390px
  {
    const ctx = await browser.newContext({ viewport: { width: 390, height: 844 } })
    const page = await ctx.newPage()
    await page.route('**/api/v1/setup', (route) =>
      route.fulfill({ json: { setup_complete: true, branding: { org_name: 'Northstar Ops', logo_url: null, accent_color: 'emerald' } } }),
    )
    await page.route('**/api/v1/auth/me', (route) =>
      route.fulfill({ status: 401, json: { error: { code: 'unauthorized', message: 'not signed in' } } }),
    )
    await page.goto(`${base}/login`)
    await page.getByRole('heading', { level: 1, name: 'Sign in to Northstar Ops' }).waitFor()
    await check('login at 390px has single <main> and no horizontal overflow', async () => {
      assert.equal(await page.locator('main').count(), 1)
      const overflow = await page.evaluate(() => document.documentElement.scrollWidth - window.innerWidth)
      assert.ok(overflow <= 1, `Horizontal overflow: ${overflow}px`)
    })
    await ctx.close()
  }
} finally {
  await browser.close()
  server.close()
}

console.log(failed ? `\n${failed} check(s) failed` : '\nall admin UX regression checks passed')
process.exit(failed ? 1 : 0)
