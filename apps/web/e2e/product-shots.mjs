// Captures the Hoplet dashboard screenshots used on the public website from the built
// dashboard (HOPLET_WEB_DIST or apps/web/dist) using mocked API responses — no running server needed.
//
// Usage:
//   node apps/web/e2e/product-shots.mjs
//
// Outputs (1360x820, dark theme, deviceScaleFactor 1, WebP):
//   docs/public/product/overview.webp
//   docs/public/product/catalog.webp
//   docs/public/product/database.webp
//   docs/public/product/spec.webp
// And the homepage laptop screen (1200x900 at 2x, a busier 8 GB demo server):
//   docs/public/product/dashboard.webp
import { spawnSync } from 'node:child_process'
import { createServer } from 'node:http'
import { mkdir, mkdtemp, readFile, rm, stat } from 'node:fs/promises'
import os from 'node:os'
import path from 'node:path'
import { fileURLToPath } from 'node:url'
import { launch } from './browser.mjs'

const here = path.dirname(fileURLToPath(import.meta.url))
const repoRoot = path.resolve(here, '../../..')
const distDir = path.resolve(process.env.HOPLET_WEB_DIST || path.join(here, '../dist'))
const outDir = path.resolve(process.env.HOPLET_PRODUCT_SHOTS_OUT || path.join(repoRoot, 'docs/public/product'))

const VIEWPORT = { width: 1360, height: 820 }
const LOCALE = 'en-US'
const TIMEZONE = 'UTC'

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

function findWebpConverter() {
  const candidates = [
    {
      name: 'magick',
      args: (src, dst) => [src, '-quality', '90', dst],
    },
    {
      name: 'cwebp',
      args: (src, dst) => ['-quiet', '-q', '90', src, '-o', dst],
    },
    {
      name: 'ffmpeg',
      args: (src, dst) => ['-y', '-loglevel', 'error', '-i', src, '-c:v', 'libwebp', '-lossless', '0', '-quality', '90', '-compression_level', '6', dst],
    },
  ]
  for (const c of candidates) {
    const probe = spawnSync('which', [c.name], { stdio: 'ignore' })
    if (probe.status === 0) return c
  }
  return null
}

function convertPngToWebp(converter, src, dst) {
  const res = spawnSync(converter.name, converter.args(src, dst), { encoding: 'utf8' })
  if (res.status !== 0) {
    throw new Error(`${converter.name} failed converting ${src} -> ${dst}: ${res.stderr || res.stdout}`)
  }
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

const nowMs = Date.now()
const ago = (minutes) => new Date(nowMs - minutes * 60 * 1000).toISOString()
const nowIso = new Date(nowMs).toISOString()

const GiB = 1024 ** 3
const MiB = 1024 ** 2

const MEM_TOTAL = 2 * GiB
const MEM_USED = Math.round(0.9 * GiB)
const DISK_TOTAL = 40 * GiB
const DISK_USED = 14 * GiB

const ORG = {
  id: 'org-northwind',
  name: 'Northwind',
  slug: 'northwind',
  logo_url: null,
  accent_color: 'neutral',
  env_label: null,
  env_color: null,
}

const ME = {
  csrf_token: 'csrf-product-shots',
  must_change_password: false,
  role: 'owner',
  user: {
    id: 'user-sam-lee',
    name: 'Sam Lee',
    email: 'sam@example.com',
    avatar_url: null,
  },
  org: ORG,
}

const PROJECTS = [
  {
    id: 'proj-shop',
    name: 'shop',
    slug: 'shop',
    description: 'Storefront, API, and background jobs',
    app_count: 3,
    created_at: ago(60 * 24 * 14),
    spec_revision: 4,
  },
  {
    id: 'proj-blog',
    name: 'blog',
    slug: 'blog',
    description: 'Company blog and changelog',
    app_count: 1,
    created_at: ago(60 * 24 * 9),
    spec_revision: 2,
  },
]

const APPS = [
  {
    id: 'app-storefront',
    project_id: 'proj-shop',
    project_name: 'shop',
    name: 'storefront',
    slug: 'storefront',
    source_kind: 'git',
    git_url: 'https://example.com/northwind/storefront.git',
    git_branch: 'main',
    dockerfile_path: 'Dockerfile',
    port: 3000,
    domains: ['shop.example.com'],
    primary_url: 'https://shop.example.com',
    volumes: [],
    auto_deploy: true,
    memory_high_mb: 384,
    memory_mb: 512,
    status: 'running',
    created_at: ago(60 * 24 * 14),
    updated_at: ago(18),
  },
  {
    id: 'app-api',
    project_id: 'proj-shop',
    project_name: 'shop',
    name: 'api',
    slug: 'api',
    source_kind: 'git',
    git_url: 'https://example.com/northwind/shop-api.git',
    git_branch: 'main',
    dockerfile_path: 'Dockerfile',
    port: 4000,
    domains: ['api.example.com'],
    primary_url: 'https://api.example.com',
    health_path: '/healthz',
    volumes: [],
    auto_deploy: true,
    memory_high_mb: 256,
    memory_mb: 384,
    status: 'running',
    created_at: ago(60 * 24 * 14),
    updated_at: ago(22),
  },
  {
    id: 'app-worker',
    project_id: 'proj-shop',
    project_name: 'shop',
    name: 'worker',
    slug: 'worker',
    source_kind: 'git',
    git_url: 'https://example.com/northwind/shop-worker.git',
    git_branch: 'main',
    dockerfile_path: 'Dockerfile',
    port: 5000,
    domains: [],
    volumes: [],
    auto_deploy: true,
    memory_high_mb: 192,
    memory_mb: 256,
    status: 'failed',
    last_crash: {
      at: ago(12),
      reason: 'ran out of memory (limit 256 MB). Raise the memory limit in settings',
      restarts: 3,
    },
    created_at: ago(60 * 24 * 12),
    updated_at: ago(12),
  },
  {
    id: 'app-site',
    project_id: 'proj-blog',
    project_name: 'blog',
    name: 'site',
    slug: 'site',
    source_kind: 'git',
    git_url: 'https://example.com/northwind/blog.git',
    git_branch: 'main',
    dockerfile_path: 'Dockerfile',
    port: 3000,
    domains: ['blog.example.com'],
    primary_url: 'https://blog.example.com',
    volumes: [],
    auto_deploy: true,
    memory_high_mb: 128,
    memory_mb: 256,
    status: 'running',
    created_at: ago(60 * 24 * 9),
    updated_at: ago(60 * 3),
  },
]

const DATABASE_ENGINES = [
  { engine: 'postgres', label: 'PostgreSQL', port: 5432, versions: ['17', '16', '15'] },
  { engine: 'mysql', label: 'MySQL', port: 3306, versions: ['8.4', '8.0'] },
  { engine: 'mariadb', label: 'MariaDB', port: 3306, versions: ['11.4', '10.11'] },
  { engine: 'redis', label: 'Redis', port: 6379, versions: ['7.4', '7.2'] },
  { engine: 'mongodb', label: 'MongoDB', port: 27017, versions: ['8.0', '7.0'] },
]

const DATABASES = [
  {
    id: 'db-shop-postgres',
    project_id: 'proj-shop',
    project_name: 'shop',
    name: 'db',
    db_name: 'shop',
    engine: 'postgres',
    version: '17',
    username: 'shop',
    host: 'db',
    port: 5432,
    host_port: null,
    status: 'running',
    error: null,
    created_at: ago(60 * 24 * 14),
  },
  {
    id: 'db-shop-redis',
    project_id: 'proj-shop',
    project_name: 'shop',
    name: 'cache',
    db_name: '0',
    engine: 'redis',
    version: '7.4',
    username: 'default',
    host: 'cache',
    port: 6379,
    host_port: null,
    status: 'running',
    error: null,
    created_at: ago(60 * 24 * 14),
  },
]

const SHOP_TOML = `version = 2

[project]
name = "shop"

[services.storefront]
source = "./apps/storefront"
port = 3000
domains = ["shop.example.com"]
memory = { high = "384M", max = "512M" }

[services.storefront.env]
API_URL = "http://api:4000"

[services.api]
source = "./apps/api"
port = 4000
domains = ["api.example.com"]
health = { path = "/healthz" }
memory = { high = "256M", max = "384M" }

[services.api.env]
DATABASE_URL = "vault:shop/database_url"
REDIS_URL = "vault:shop/redis_url"
`

const SHOP_SPEC = {
  project_id: 'proj-shop',
  revision: 4,
  hash: '9f4c2b8e1a73d04f6e2c11b9a0587d3e4410b2ac8c7f192d05a3e6b7c8d9e0f1',
  source_text: SHOP_TOML,
  spec: {
    version: 2,
    project: { name: 'shop' },
    services: {
      storefront: {
        source: './apps/storefront',
        port: 3000,
        domains: ['shop.example.com'],
        memory: { high: '384M', max: '512M' },
        env: { API_URL: 'http://api:4000' },
      },
      api: {
        source: './apps/api',
        port: 4000,
        domains: ['api.example.com'],
        health: { path: '/healthz' },
        memory: { high: '256M', max: '384M' },
        env: {
          DATABASE_URL: 'vault:shop/database_url',
          REDIS_URL: 'vault:shop/redis_url',
        },
      },
    },
    databases: {},
  },
}

const BLOG_SPEC = {
  project_id: 'proj-blog',
  revision: 2,
  hash: '4a1e8d9c2b73f501a6e4c2d8f0b19372584ac6de10f23b4598c7d6e5f4a3b2c1',
  source_text: `version = 2\n\n[project]\nname = "blog"\n\n[services.site]\nsource = "./apps/site"\nport = 3000\ndomains = ["blog.example.com"]\nmemory = { high = "128M", max = "256M" }\n`,
  spec: {
    version: 2,
    project: { name: 'blog' },
    services: {
      site: {
        source: './apps/site',
        port: 3000,
        domains: ['blog.example.com'],
        memory: { high: '128M', max: '256M' },
      },
    },
    databases: {},
  },
}

function buildHourMetrics() {
  const stepSeconds = 30
  const count = 120
  const endTs = Math.floor(nowMs / 1000 / stepSeconds) * stepSeconds
  const startTs = endTs - (count - 1) * stepSeconds
  const points = []
  for (let i = 0; i < count; i++) {
    const t = i / (count - 1)
    const wave =
      Math.sin(i * 0.22) * 3.5 +
      Math.sin(i * 0.08 + 1.1) * 2.8 +
      Math.cos(i * 0.41) * 1.4
    const spike = i > 84 && i < 96 ? Math.sin(((i - 84) / 12) * Math.PI) * 14 : 0
    const cpu = Math.max(4.5, Math.min(48, 13.5 + wave + spike))

    const memWave =
      Math.sin(i * 0.065 - 0.5) * 38 * MiB +
      Math.sin(i * 0.19) * 14 * MiB +
      (i > 76 && i < 98 ? Math.sin(((i - 76) / 22) * Math.PI) * 72 * MiB : 0)
    const mem = Math.round(Math.max(760 * MiB, Math.min(1150 * MiB, MEM_USED - 20 * MiB + memWave + t * 22 * MiB)))

    const rxSpike = i > 82 && i < 96 ? Math.sin(((i - 82) / 14) * Math.PI) * 36000 : 0
    const txSpike = i > 82 && i < 98 ? Math.sin(((i - 82) / 16) * Math.PI) * 82000 : 0
    const rx = i === 0 ? null : Math.round(Math.max(4200, 18500 + Math.sin(i * 0.31) * 6500 + Math.cos(i * 0.13) * 4200 + rxSpike))
    const tx = i === 0 ? null : Math.round(Math.max(6800, 34000 + Math.sin(i * 0.27 + 0.8) * 11000 + Math.cos(i * 0.11) * 6800 + txSpike))

    points.push({
      ts: startTs + i * stepSeconds,
      cpu_percent: Number(cpu.toFixed(1)),
      memory_bytes: mem,
      net_rx_bps: rx,
      net_tx_bps: tx,
    })
  }
  return {
    range: '1h',
    step_seconds: stepSeconds,
    memory_total: MEM_TOTAL,
    points,
  }
}

const HOST_METRICS = buildHourMetrics()
const LATEST_CPU = HOST_METRICS.points.at(-1).cpu_percent

const SYSTEM_INFO = {
  version: '0.0.1',
  engine: 'docker',
  engine_version: '27.5.1',
  apps_running: 3,
  apps_total: 4,
  cpu_percent: LATEST_CPU,
  memory_total: MEM_TOTAL,
  memory_used: HOST_METRICS.points.at(-1).memory_bytes,
  disk_total: DISK_TOTAL,
  disk_used: DISK_USED,
  proxy_ready: true,
  proxy_sync_ok: true,
  proxy_sync_at: nowIso,
  proxy_sync_error: null,
}

const BUDGET = {
  host_total_bytes: MEM_TOTAL,
  system_reserve_bytes: 256 * MiB,
  server_overhead_bytes: 128 * MiB,
  databases_bytes: 384 * MiB,
  available_bytes: 1664 * MiB,
  guaranteed_high_bytes: 1024 * MiB,
  worst_case_max_bytes: 1536 * MiB,
  overcommit_ratio: 0.62,
  max_overcommit_ratio: 1.5,
  memory_high_supported: true,
  status: 'ok',
  items: [],
  warnings: [],
  errors: [],
}

// The busier demo server shown on the homepage laptop.
function buildFleet() {
  const total = 8 * GiB
  const app = (project, name, domain, minutes, memory_mb) => ({
    ...APPS[0],
    id: `app-${project}-${name}`,
    project_id: `proj-${project}`,
    project_name: project,
    name,
    slug: name,
    domains: domain ? [domain] : [],
    primary_url: domain ? `https://${domain}` : null,
    memory_mb,
    memory_high_mb: Math.round(memory_mb * 0.75),
    updated_at: ago(minutes),
  })
  const apps = [
    app('shop', 'storefront', 'shop.example.com', 4, 1024),
    app('shop', 'api', 'api.example.com', 18, 1024),
    app('shop', 'worker', null, 42, 512),
    app('analytics', 'dashboard', 'stats.example.com', 60 * 3, 768),
    app('blog', 'site', 'blog.example.com', 60 * 26, 256),
  ]
  const db = (project, name, engine, version) => ({
    ...DATABASES[0],
    id: `db-${project}-${name}`,
    project_id: `proj-${project}`,
    project_name: project,
    name,
    engine,
    version,
  })
  const databases = [
    db('shop', 'db', 'postgres', '17'),
    db('shop', 'cache', 'redis', '7.4'),
    db('analytics', 'events', 'postgres', '17'),
  ]
  const bump = (i, at, width) => Math.exp(-(((i - at) / width) ** 2))
  const points = HOST_METRICS.points.map((point, i) => {
    const ripple = Math.sin(i * 0.9) * 1.6 + Math.sin(i * 0.37 + 2) * 2.4 + Math.cos(i * 1.7) * 1.1
    const load = bump(i, 22, 7) * 22 + bump(i, 58, 11) * 34 + bump(i, 96, 6) * 27
    return {
      ts: point.ts,
      cpu_percent: Number((27 + ripple + load + i * 0.06).toFixed(1)),
      memory_bytes: Math.round((4.1 + i * 0.005 + load * 0.014 + Math.sin(i * 0.21) * 0.06) * GiB),
      net_rx_bps: i === 0 ? null : Math.round(420_000 + ripple * 22_000 + load * 38_000),
      net_tx_bps: i === 0 ? null : Math.round(980_000 + ripple * 46_000 + load * 92_000),
    }
  })
  const last = points.at(-1)
  return {
    apps,
    databases,
    metrics: { ...HOST_METRICS, memory_total: total, points },
    system: {
      ...SYSTEM_INFO,
      apps_running: apps.length,
      apps_total: apps.length,
      cpu_percent: last.cpu_percent,
      memory_total: total,
      memory_used: last.memory_bytes,
      disk_total: 160 * GiB,
      disk_used: 67 * GiB,
    },
    budget: { ...BUDGET, host_total_bytes: total, available_bytes: 7 * GiB, guaranteed_high_bytes: 3.5 * GiB, overcommit_ratio: 0.5 },
  }
}

const SMALL_SERVER = { apps: APPS, databases: DATABASES, metrics: HOST_METRICS, system: SYSTEM_INFO, budget: BUDGET }

async function attachApiFixtures(page, unexpectedCalls, server = SMALL_SERVER) {
  await page.route('**/api/v1/**', async (route) => {
    const req = route.request()
    const url = new URL(req.url())
    const p = url.pathname

    if (p === '/api/v1/events') {
      return route.fulfill({ status: 204, body: '' })
    }
    if (p === '/api/v1/setup') {
      return route.fulfill({
        json: {
          setup_complete: true,
          version: '0.0.1',
          branding: {
            org_name: ORG.name,
            logo_url: null,
            accent_color: ORG.accent_color,
            env_label: null,
            env_color: null,
          },
        },
      })
    }
    if (p === '/api/v1/auth/me') return route.fulfill({ json: ME })
    if (p === '/api/v1/system') return route.fulfill({ json: server.system })
    if (p === '/api/v1/system/metrics') return route.fulfill({ json: server.metrics })
    if (p === '/api/v1/system/budget') return route.fulfill({ json: server.budget })
    if (p === '/api/v1/projects') return route.fulfill({ json: PROJECTS })
    if (p === '/api/v1/projects/proj-shop') return route.fulfill({ json: PROJECTS[0] })
    if (p === '/api/v1/projects/proj-blog') return route.fulfill({ json: PROJECTS[1] })
    if (p === '/api/v1/projects/proj-shop/spec') return route.fulfill({ json: SHOP_SPEC })
    if (p === '/api/v1/projects/proj-blog/spec') return route.fulfill({ json: BLOG_SPEC })
    if (p.endsWith('/spec/plans')) return route.fulfill({ json: [] })
    if (p.endsWith('/spec/revisions')) return route.fulfill({ json: [] })
    if (p.endsWith('/drift')) {
      return route.fulfill({
        json: {
          project_id: p.includes('proj-blog') ? 'proj-blog' : 'proj-shop',
          head_revision: p.includes('proj-blog') ? 2 : 4,
          head_hash: p.includes('proj-blog') ? BLOG_SPEC.hash : SHOP_SPEC.hash,
          in_sync: true,
          local_drift: [],
          remote_drift: [],
          runtime_drift: [],
        },
      })
    }
    if (p.endsWith('/secrets')) return route.fulfill({ json: [] })
    if (p === '/api/v1/apps') return route.fulfill({ json: server.apps })
    if (p === '/api/v1/databases') return route.fulfill({ json: server.databases })
    if (p === '/api/v1/databases/engines') return route.fulfill({ json: DATABASE_ENGINES })

    unexpectedCalls.push(`${req.method()} ${p}`)
    return route.fulfill({ status: 404, json: { error: { code: 'not_found', message: `Unmocked fixture route: ${p}` } } })
  })
}

async function waitSettled(page) {
  await page.evaluate(async () => {
    await document.fonts.ready
    await new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r)))
  })
  await page.waitForTimeout(300)
}

const converter = findWebpConverter()
if (!converter) {
  console.error('No WebP converter found. Install ImageMagick (`magick`), `cwebp`, or `ffmpeg` and try again.')
  process.exit(1)
}

await mkdir(outDir, { recursive: true })
const tmpDir = await mkdtemp(path.join(os.tmpdir(), 'hoplet-product-shots-'))
const { server, url: base } = await startStaticServer(distDir)
const browser = await launch()

const consoleErrors = []
const pageErrors = []
const unexpectedCalls = []
const captured = []

try {
  const contextOptions = {
    colorScheme: 'dark',
    locale: LOCALE,
    timezoneId: TIMEZONE,
    reducedMotion: 'reduce',
  }
  const usePreferences = () => {
    localStorage.setItem('hoplet-theme', 'dark')
    localStorage.setItem(
      'hoplet-prefs',
      JSON.stringify({
        timeZone: 'utc',
        hourCycle: '24h',
        timeStyle: 'relative',
        defaultHome: '/',
      }),
    )
  }
  let activeShot = 'init'
  const openPage = async (viewport, deviceScaleFactor, fixtures) => {
    const ctx = await browser.newContext({ ...contextOptions, viewport, deviceScaleFactor })
    await ctx.addInitScript(usePreferences)
    const page = await ctx.newPage()
    page.on('console', (msg) => {
      if (msg.type() === 'error') {
        consoleErrors.push(`[${activeShot}] ${msg.text()}`)
      }
    })
    page.on('pageerror', (err) => {
      pageErrors.push(`[${activeShot}] ${err.message}`)
    })
    await attachApiFixtures(page, unexpectedCalls, fixtures)
    return page
  }

  const page = await openPage(VIEWPORT, 1)

  const takeShot = async (fileName, page) => {
    const pngPath = path.join(tmpDir, fileName.replace(/\.webp$/, '.png'))
    const webpPath = path.join(outDir, fileName)
    await page.screenshot({ path: pngPath, fullPage: false, animations: 'disabled' })
    convertPngToWebp(converter, pngPath, webpPath)
    const info = await stat(webpPath)
    captured.push({ fileName, webpPath, bytes: info.size })
  }

  // 1. Overview (/)
  activeShot = 'overview'
  await page.goto(`${base}/`, { waitUntil: 'networkidle' })
  await page.getByRole('heading', { level: 1, name: 'Overview' }).waitFor()
  await page.getByText('storefront').first().waitFor()
  await page.getByText('docker 27.5.1').waitFor()
  await page.waitForFunction(() => document.querySelectorAll('figure svg path[d]').length >= 8)
  await waitSettled(page)
  await takeShot('overview.webp', page)

  // 2. Catalog (/catalog)
  activeShot = 'catalog'
  await page.goto(`${base}/catalog`, { waitUntil: 'networkidle' })
  await page.getByRole('heading', { level: 1, name: 'Catalog' }).waitFor()
  await page.getByRole('button', { name: 'Adopt container' }).waitFor()
  await page.getByText('Uptime Kuma').first().waitFor()
  await waitSettled(page)
  await takeShot('catalog.webp', page)

  // 3. Databases + create-database dialog (/databases)
  activeShot = 'database'
  await page.goto(`${base}/databases`, { waitUntil: 'networkidle' })
  await page.getByRole('heading', { level: 1, name: 'Databases' }).waitFor()
  await page.getByText('PostgreSQL 17').first().waitFor()
  await page.getByText('Redis 7.4').first().waitFor()
  await page.getByRole('button', { name: 'New database' }).click()
  const dialog = page.getByRole('dialog', { name: 'New database' })
  await dialog.waitFor()
  for (const label of ['PostgreSQL', 'MySQL', 'MariaDB', 'Redis', 'MongoDB']) {
    await dialog.getByRole('radio', { name: label }).waitFor()
  }
  await waitSettled(page)
  await takeShot('database.webp', page)

  // 4. Project hoplet.toml tab (/projects/proj-shop?tab=toml)
  activeShot = 'spec'
  await page.goto(`${base}/projects/proj-shop?tab=toml`, { waitUntil: 'networkidle' })
  await page.getByRole('heading', { level: 1, name: 'shop' }).waitFor()
  await page.getByText('hoplet.toml · rev 4').first().waitFor()
  await page.locator('pre', { hasText: '[services.storefront]' }).waitFor()
  await waitSettled(page)
  await takeShot('spec.webp', page)

  // 5. Homepage laptop: 4:3, sharp enough to fill the screen
  activeShot = 'dashboard'
  const laptop = await openPage({ width: 1200, height: 900 }, 2, buildFleet())
  await laptop.goto(`${base}/`, { waitUntil: 'networkidle' })
  await laptop.getByText('storefront').first().waitFor()
  await laptop.waitForFunction(() => document.querySelectorAll('figure svg path[d]').length >= 8)
  await waitSettled(laptop)
  await takeShot('dashboard.webp', laptop)
} finally {
  await browser.close()
  server.close()
  await rm(tmpDir, { recursive: true, force: true })
}

console.log(`Converter: ${converter.name}`)
for (const c of captured) {
  console.log(`  saved ${c.fileName} (${Math.round(c.bytes / 1024)} KB) -> ${c.webpPath}`)
}

if (unexpectedCalls.length > 0) {
  console.error('\nUnexpected unmocked API calls:')
  for (const call of unexpectedCalls) console.error('  ' + call)
}

if (consoleErrors.length > 0 || pageErrors.length > 0) {
  console.error('\nConsole/page errors detected:')
  for (const e of consoleErrors) console.error('  console.error ' + e)
  for (const e of pageErrors) console.error('  pageerror     ' + e)
  process.exit(1)
}

console.log('\n0 console errors')
