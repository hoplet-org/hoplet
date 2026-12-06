# Zero-Config Source Deploys & `rig.toml` as Source of Truth — Design

Status: **Approved design** (2026-11-25). Open decisions resolved (see end). Nothing here is built yet.
Scope: (A) first-class deploys for Next.js / Node / NestJS / React / Flask / FastAPI / Django
without a Dockerfile; (B) `rig.toml` v2 as the human-readable topology file, synced both ways with
the server, Desktop, web dashboard and MCP; (C) previews, scale-to-zero, cgroup v2 memory budgets.

---

## 0. TL;DR

1. **Builds without a Dockerfile already work, but they are a hidden fallback.** Rig runs Railpack when it
   finds no Dockerfile, but it never tells you what it detected, serves static SPAs from a container,
   has no build-time env, no release/migrate step, builds one at a time, and `rig up` only builds
   locally when a Dockerfile exists. Part A turns this into a visible **Detect → Plan → Build** flow
   with framework presets, a **static-site path served directly by Caddy (0 MB RAM)**, release commands,
   build env, and local Railpack builds that offload small VPSes.
2. **`rig.toml` v2** describes the topology of a whole project (services, databases, routes, memory,
   sleep rules, volumes, env with `vault:` refs). It is parsed and edited by a new shared crate,
   **`crates/rig-config`**, which uses `toml_edit` to read the file, normalize it, hash it, diff it,
   merge it and patch it. The CLI, the server, the Desktop core and the MCP all link this one crate.
3. **One write path on the server.** Every topology change goes through a single `SpecService` and
   creates a numbered **spec revision**, whether it comes from `rig apply`, a Desktop slider, a web form,
   MCP or `rig adopt`. Because the server keeps the revision log, both sides know the common base, so sync
   is a **three-way merge** (base revision / local file / server head) on canonical field paths. Most
   changes auto-merge, and only real conflicts reach the user (or an MCP/Desktop conflict object).
4. **Plan/apply is transactional:** containers for changed services are staged, health-checked and
   switched in *one* Caddy reload. The revision is committed only if everything is healthy. Otherwise
   nothing visible changes.
5. **MCP agents can only apply what they planned.** `rig_plan_config` returns a `plan_id` with a RAM-budget
   check, and `rig_apply_config` only accepts that id. An optional server policy holds MCP applies for one-click
   human approval in Desktop/web.

---

## 1. How Rig handles these apps today (findings)

| Area | Current behaviour | Where |
|---|---|---|
| Source kinds | `image`, `git`, `local` | `crates/rig-api` `SourceKind`; Desktop `DeployModal.tsx` |
| No-Dockerfile builds | `railpack prepare` → BuildKit frontend (pinned digest). Docker: `docker buildx`; Podman: a privileged BuildKit container (rootless only) with a `BUILDKIT_CACHE` volume, image exported as a tar and loaded | `crates/rig-server/src/railpack.rs`, `runtime/docker.rs` `build_plan_buildx/buildkit` |
| Dockerfile resolution | `dockerfile_path` defaults to `Dockerfile`, then `Containerfile`, otherwise Railpack | `deploy.rs` (~1114) |
| `rig up` | Three modes: direct binary, **local build (only with a Dockerfile)**, remote delta tarball (respects `.gitignore`/`.dockerignore`) → server builds with Dockerfile or Railpack | `crates/rig-cli/src/ops/up.rs` |
| Build concurrency | One global `build_lock` permit, so builds queue behind each other | `deploy.rs` |
| Runtime | Docker Engine API (bollard) against Docker **or** Podman. Quadlet is *not* used at runtime | `runtime/docker.rs` |
| Quadlet | Preview strings only (`render_quadlet_units`) for `rig adopt` | `adopt.rs:538` |
| `rig.toml` | Flat `RigLink` (`app`, `project`, `image`, `port`, `dockerfile`, `memory_mb`, `cpu_millis`, `volumes`, `domains`…) read with `toml`, **rewritten with `toml::to_string_pretty` (comments lost)**. `rig adopt` renders its own flat string | `crates/rig-cli/src/link.rs`, `adopt.rs:491` |
| Port | User-entered (Desktop defaults to 3000); `PORT` env is injected | `deploy.rs` pipeline |
| Health | Waits for 2 consecutive passes, optional `health_path` | `deploy.rs` `wait_healthy` |
| Secrets | Env vars with an `is_secret` flag, encrypted at rest with `master.key` (`crypto.rs`). No named vault paths | `routes/env`, `crypto.rs` |
| Proxy | Caddy config rebuilt from the DB and loaded in one request | `proxy.rs` |
| Detection (Desktop) | `detect_stacks()` labels stacks for display only | `apps/desktop/src-tauri/src/local_git.rs` |

### Gaps per framework

| Framework | What breaks or hurts today |
|---|---|
| **React (Vite/CRA)**, Astro static, Next `output: 'export'` | Railpack builds a container to serve static files: wasted RAM, a cold container and slower rollbacks. No SPA fallback control. `VITE_*` values need to exist **at build time**, and there's no way to set them. |
| **Next.js** | `NEXT_PUBLIC_*` is needed at build time. `next build` regularly OOMs on 1 GB VPSes, and builds can't be offloaded locally without a Dockerfile. Rig doesn't detect `output: 'standalone'` (≈1 GB → ≈150 MB images). Startup can be slow, so health checks need grace. |
| **Node / Express / Fastify / NestJS** | Mostly fine via Railpack. The port is a guess, and there's no `release` step (Prisma/TypeORM migrations), no worker processes and no health defaults. |
| **Flask / FastAPI** | Railpack picks gunicorn/uvicorn, but the port (8000 vs 5000) and the WSGI/ASGI entrypoint aren't surfaced, and nobody can see what was detected. |
| **Django** | Needs `collectstatic` (build), `migrate` (release, before traffic), `ALLOWED_HOSTS` / `CSRF_TRUSTED_ORIGINS` derived from domains, and static files served efficiently. None of this is modelled. |
| **All** | No "what did you detect?" step before the first deploy, no preview deploys, no scale-to-zero, a single build queue, and no build-cache visibility. |

---

## Part A — Zero-config source deploys

### A1. Detect → Plan → Build pipeline

A new pure-Rust module **`rig_config::detect`** runs **client-side** (CLI/Desktop: instant, offline, before
any upload) and server-side (git/webhook deploys). It never runs project code. It reads only manifests:
`package.json`, lockfiles, `next.config.*`, `vite.config.*`, `nest-cli.json`, `pyproject.toml`,
`requirements.txt`, `Pipfile`, `manage.py`, `go.mod`, `Cargo.toml`, `composer.json`, `Procfile`, `.nvmrc`/`.python-version`.

```rust
pub struct DetectReport {
    pub framework: Framework,            // NextJs{mode}, Vite, Cra, NestJs, Node, Flask, FastApi, Django, …, Unknown
    pub runtime: Runtime,                // node@22 / python@3.12 / bun / go / …
    pub package_manager: Option<Pm>,     // npm | pnpm | yarn | bun | pip | poetry | uv
    pub kind: ServiceKind,               // Server | Static
    pub build_cmd: Option<String>,
    pub start_cmd: Option<String>,
    pub release_cmd: Option<String>,     // suggestion only (e.g. Django migrate)
    pub port: u16,
    pub health: HealthDefaults,          // path + start grace
    pub static_output: Option<String>,   // dist/, build/, out/
    pub build_env_prefixes: Vec<&'static str>, // NEXT_PUBLIC_, VITE_, PUBLIC_, REACT_APP_
    pub hints: Vec<Hint>,                // "enable output: 'standalone' to cut image ~85%"
    pub confidence: Confidence,
}
```

**Build strategy resolution (deterministic, shown in the build log's first lines):**

1. `image = "…"` → pull.
2. `build.dockerfile` set, or `Dockerfile`/`Containerfile` present → Dockerfile build.
3. `kind = static` (detected or declared) → **Static build** (A2).
4. Otherwise → **Railpack** build, with the detected values passed to Railpack (`RAILPACK_BUILD_CMD`,
   `RAILPACK_START_CMD`, `RAILPACK_PACKAGES`). Detection and Railpack can't disagree silently, because what you
   see is what runs.

Detection runs **once**. `rig init` / the first `rig up` writes the results into `rig.toml`, so later
builds are reproducible and editable. Detection afterwards only produces *hints* ("Next 15 detected, but
`output: 'standalone'` is off").

### A2. Static sites served by Caddy

- Build in BuildKit (Railpack or a minimal Node build stage), then **export only the output dir**
  (`--output type=local`) into `<data>/static/<app>/<deployment-id>/`.
- At build time, pre-compress `*.js|css|html|svg|json|wasm` to `.br` + `.zst` + `.gz`. Caddy serves them with
  `file_server { precompressed zstd br gzip }`.
- Hashed assets (`/assets/*-[hash].*`, `/_next/static/*`) get `Cache-Control: public, max-age=31536000, immutable`.
  HTML gets `no-cache`.
- `spa = true` → `try_files {path} /index.html`. Custom headers and redirects come from `rig.toml`.
- **Deploy = atomic symlink swap** `current → <deployment-id>` + Caddy reload. **Rollback = swap back (~50 ms).**
  Keep the last 5 builds.
- **0 MB idle RAM, no container, no health check needed.** This is the biggest perf and cost win for React/Vite/Astro sites.

### A3. Framework presets (defaults the detector writes)

| Framework | kind | build | start | port | health / grace | extras |
|---|---|---|---|---|---|---|
| Next.js (server) | server | `<pm> build` | standalone: `node server.js`; else `<pm> start` | 3000 | `/` · 30 s | `HOSTNAME=0.0.0.0`; hint to enable `standalone`; `NEXT_PUBLIC_*` → build env; `.next/cache` cache mount |
| Next.js (`output: export`) | static | `<pm> build` | — | — | — | output `out/` |
| Vite / React / Vue / Svelte SPA | static | `<pm> build` | — | — | — | output `dist/`, `spa = true`, `VITE_*` → build env |
| CRA | static | `<pm> build` | — | — | — | output `build/`, `REACT_APP_*` |
| Astro / SvelteKit / Nuxt / Remix | static or server (adapter-detected) | `<pm> build` | adapter entry | 3000/4321 | `/` | |
| NestJS | server | `<pm> build` | `node dist/main` | 3000 | `/` (hint `/health`) | release suggestion if Prisma/TypeORM migrations found |
| Express / Fastify / plain Node | server | if `build` script | `<pm> start` | from `PORT` usage, else 3000 | `/` | |
| Flask | server | — | `gunicorn -w ${WEB_CONCURRENCY:-2} -b 0.0.0.0:$PORT <module>:app` | 8000 | `/` | entry detected from `app.py`/`wsgi.py`/factory |
| FastAPI | server | — | `uvicorn <module>:app --host 0.0.0.0 --port $PORT` | 8000 | `/docs` → `/` | |
| Django | server | `python manage.py collectstatic --noinput` | `gunicorn <proj>.wsgi` | 8000 | `/` · 20 s | **release `python manage.py migrate`**; auto env `ALLOWED_HOSTS`, `CSRF_TRUSTED_ORIGINS` from domains; static served by Caddy from a shared volume, or WhiteNoise hint |
| Go / Rust / Bun / Deno / PHP | Railpack defaults | | | | | |

`WEB_CONCURRENCY` is derived from `memory.max` (≈ 1 worker per 128 MB for Python, capped by CPU).

### A4. New per-service capabilities (all optional in `rig.toml`)

- **`build_env`**: values injected at build time only. Plan **errors** if a `vault:` secret is placed in
  `build_env` under a public prefix (`NEXT_PUBLIC_`, `VITE_`…), because it would end up in the shipped bundle.
- **`release`**: a one-off container from the *new* image, with the service's env and network, run **before the
  traffic switch**. A non-zero exit aborts the deploy and the old version keeps serving. Logs go to the deploy
  stream. Timeout defaults to 10 min.
- **`from = "web"`** (processes): workers (Celery, BullMQ, cron runners) reuse another service's image with a
  different `start`. Built once, deployed N times.
- **Internal URLs**: `${services.api.url}` interpolation resolves to `http://rig-<slug>:<port>` on the project network.

### A5. Build performance

| Problem | Change |
|---|---|
| Builds queue globally (one permit) | `build_concurrency = "auto"` → `max(1, floor(free_RAM / 1.5 GiB))`, capped at the CPU count. Queue position shown in the log |
| Small VPS OOMs on `next build` | **Local Railpack builds**: `rig up` builds on the dev machine when local Docker/Podman + buildx is available (Railpack binary fetched with the same pinned SHA logic), then reuses the existing layer-dedup upload. Default `build.where = "auto"` → local if server RAM < 2 GiB or the last remote build was OOM-killed (exit 137 → a clear message plus a suggestion) |
| Cache scope | Persistent BuildKit cache (already a volume on Podman). Add a per-app cache key so `npm`/`pip`/`.next/cache` mounts stay warm. `rig cache prune` + a disk usage panel |
| Upload size | Default ignores even without `.gitignore`: `node_modules`, `.next`, `dist`, `.venv`, `__pycache__`, `.turbo`, `target`. A `.rigignore` overrides them |
| No-op `rig up` | `.rig/cache.json` (path → mtime+size+sha). Unchanged tree + unchanged spec → "Nothing to deploy" in < 1 s, with no upload or build |
| Next image size | Hint plus an opt-in `next.standalone = true` that sets `output: 'standalone'` via env (`NEXT_OUTPUT=standalone` isn't standard, so this is a **hint only** unless the user enables it in `next.config`) |

### A6. DX: what the developer sees

```
$ cd my-next-app && rig up
◆ Detected  Next.js 15 · pnpm · server · port 3000      (rig.toml not found)
◆ Hints     enable `output: 'standalone'` in next.config.ts → ~150 MB image instead of ~1 GB
◆ Wrote     rig.toml  (review & commit it)  · added .rig/ to .gitignore
◆ Plan      + service web  (512M max, sleep off)   + domain web.acme.dev
? Deploy to prod (acme)? › Yes
◆ Build     local (server has 1 GiB RAM)  ·  12 layers, 3 uploaded (41 MB)   38s
◆ Release   none
◆ Health    GET / → 200 (2/2)  4.1s
✔ Live      https://web.acme.dev   rev 1 · 52s
```

Desktop and web show the same Detect card before the first deploy (framework icon, commands, port; every field
editable). Railpack's raw "could not build" error is replaced by the detector's specific reason ("no `start`
script in package.json and no `main` field → set `start` in rig.toml").

---

## Part B — `rig.toml` v2 schema

### B1. Design rules

- **One file per project**, at the repository root (monorepos: one file, many services with `source` paths).
- **Names, not ids.** The file is portable across servers. The server maps names to ids.
- **Units as strings humans write:** `"512M"`, `"1.5G"`, `"15m"`, `"7d"`. Normalized to bytes/seconds in the canonical model.
- **Everything optional except `version` and `[services.*]`/`[databases.*]`.** Defaults come from `[defaults]`, then the framework preset.
- **No secret values.** Env values are literals (non-secret) or references: `vault:<scope>/<name>`,
  `${services.x.url}`, `${databases.db.url}`.
- A JSON Schema is published (`rig schema > rig.schema.json`) and referenced with `#:schema` so Taplo / VS Code give completion.

### B2. Full example

```toml
#:schema https://rig.sh/schema/rig.v2.json
version = 2

[project]
name   = "acme"
server = "prod"              # saved CLI context name or URL; overridable with --context
# node = "vm-1"              # reserved for multi-node

[defaults]
memory      = { high = "384M", max = "512M" }
sleep_after = "off"          # scale-to-zero disabled for production by default

# --- Next.js frontend --------------------------------------------------------
[services.web]
source    = "./apps/web"     # local path | git = { url, branch } | image = "…"
framework = "nextjs"         # written by detection; selects defaults
build     = "pnpm build"
start     = "node .next/standalone/server.js"
port      = 3000
domains   = ["acme.com", "www.acme.com"]
health    = { path = "/api/health", grace = "30s" }
memory    = { high = "448M", max = "640M" }   # cgroup v2 memory.high / memory.max
cpu       = 0.5
release   = "pnpm prisma migrate deploy"

[services.web.env]
NODE_ENV     = "production"
API_URL      = "${services.api.url}"
DATABASE_URL = "${databases.db.url}"          # resolved from the managed DB (secret, never written)
STRIPE_KEY   = "vault:prod/stripe_key"

[services.web.build_env]
NEXT_PUBLIC_SITE = "https://acme.com"

# --- Django API --------------------------------------------------------------
[services.api]
source    = "./apps/api"
framework = "django"
port      = 8000
domains   = ["api.acme.com"]
release   = "python manage.py migrate --noinput"
volumes   = ["media:/app/media"]
memory    = { max = "512M" }

[services.api.env]
SECRET_KEY = "vault:prod/django_secret"

[services.worker]
from   = "api"                                # reuse api's image
start  = "celery -A acme worker -l info"
memory = { max = "256M" }
sleep_after = "off"

# --- Static marketing site (no container) ------------------------------------
[services.site]
source  = "./apps/site"
static  = { output = "dist", spa = false }
domains = ["about.acme.com"]

# --- Managed database --------------------------------------------------------
[databases.db]
engine  = "postgres"
version = "16"
memory  = { max = "512M" }
backups = { schedule = "daily", keep = 7 }

# --- Previews ----------------------------------------------------------------
[previews]
domain      = "preview.acme.com"   # needs *.preview.acme.com → this server
services    = ["web", "api"]       # which services get preview copies
sleep_after = "10m"
ttl         = "7d"                 # delete after 7 days without a deploy
memory      = { max = "384M" }

[previews.env]                     # overlays applied to every preview
STRIPE_KEY = "vault:preview/stripe_key"

# --- Escape hatch ------------------------------------------------------------
[services.web.runtime]             # validated allowlist, see §E2
shm_size = "256M"
```

### B3. Legacy compatibility

A v1 file (no `version`, top-level `app = …`) is read as a **single-service project**: `app` → the service name,
`project` → `[project].name`, the remaining fields map 1:1 (`memory_mb` → `memory.max`, `dockerfile` → `build.dockerfile`).
`rig config migrate` rewrites it to v2. This is the only command that rewrites the whole file; it keeps comments by
moving them onto their mapped keys. `rig adopt` switches to emitting v2 through `rig-config`, not string formatting.

---

## Part C — `rig up`, previews and the daily loop

### C1. `rig up` semantics with a `rig.toml`

`rig up` = **detect (first time) → drift check → plan → build changed sources → apply**, in one command.

| Situation | Behaviour |
|---|---|
| Only code changed | No prompt. Builds and rolls out the changed services ("code-only deploy") |
| `rig.toml` topology changed | Prints the plan and asks to confirm (`--yes` skips). CI uses `--yes` |
| Server changed and file unchanged since base | **Fast-forward pull**: the file gets patched (shown as a diff), then deploy continues |
| Both changed, no overlapping fields | Auto-merge, show the merged plan, confirm |
| Real conflict | Interactive resolver (§D5). Non-TTY → exit code 3 with a JSON conflict object |
| `rig up web` | Limits the run to one service |

### C2. Preview deploys

- `rig up --preview` → preview named after the current git branch (or `--preview <name>`). Optional
  `[previews] auto = true` + GitHub App → a preview per PR, deleted when the PR closes, with a comment on the PR with the URL.
- **URL:** `<service>--<preview>.<previews.domain>`, e.g. `web--feat-login.preview.acme.com`.
  Single-level labels (`--` instead of `.`) keep **one** wildcard covering everything.
- **DNS/TLS setup (one time):** the user creates `*.preview.acme.com → server IP`. Caddy uses **on-demand TLS** with
  an `ask` endpoint on rig-server that only approves hostnames of existing previews, so no DNS-provider
  API token is needed. (A wildcard cert via DNS-01 is an optional advanced setting.) The settings page checks
  that the wildcard resolves before enabling previews ("Previews need configuration" banner otherwise).
- **Model:** a preview is an app row with `parent_app_id` + `preview_name`. It inherits the service spec and applies the
  `[previews]` overlay (memory, env overlay, `sleep_after`). It is not part of the project's spec revision
  (previews are ephemeral and never written back to `rig.toml`).
- **Defaults:** scale-to-zero after 10 min, TTL 7 days since the last deploy, memory from `[previews].memory`.
- **Databases:** v1 shares the parent's DB env (with a plan warning that previews share the production DB, so
  set `[previews.env] DATABASE_URL`). Later: `previews.database = "fork"` restores the latest backup into a throwaway DB.
- `rig previews ls | open | rm`. Desktop/web: a "Previews" tab per app with sleep state and expiry.

---

## Part D — Bidirectional sync engine

### D1. Building blocks

```
             ┌────────────── crates/rig-config ───────────────┐
 rig.toml ──►│ parse (toml_edit::DocumentMut)                 │
             │   → ProjectSpec (typed, rig-api)               │
             │   → normalize (units, defaults, sort)          │
             │   → canonical JSON → sha256  = spec hash       │
             │ diff(a,b) → Vec<Change{path, old, new}>        │
             │ merge3(base, local, remote) → Merged | Conflicts│
             │ patch(doc, changes) → doc  (format-preserving) │
             │ detect(dir) → DetectReport                     │
             └────────────────────────────────────────────────┘
      linked by: rig-cli (CLI + MCP) · rig-server · apps/desktop/src-tauri
```

- `ProjectSpec` and friends live in **`rig-api`** (utoipa schemas), so the web dashboard gets typed JSON too.
- **Canonical form:** defaults applied, units → integers, maps key-sorted, domains lowercased and sorted, `framework`
  kept (it changes defaults), comments and formatting excluded. `spec_hash = "sha256:" + hex(sha256(canonical_json))`.
  **Per-service hashes** let plans say which services changed without diffing everything.
- **Field paths** are the unit of diff, merge and patch: `services.web.memory.max`, `services.web.domains[]`
  (set semantics), `services.web.env.STRIPE_KEY`.

### D2. Server: one write path + revision log

New tables:

```sql
CREATE TABLE spec_revisions (
  id          TEXT PRIMARY KEY,
  project_id  TEXT NOT NULL REFERENCES projects(id) ON DELETE CASCADE,
  revision    INTEGER NOT NULL,             -- 1,2,3… per project
  hash        TEXT NOT NULL,
  spec_json   TEXT NOT NULL,                -- canonical
  source_text TEXT,                         -- rig.toml text when it came from a file (for fresh clones / web view)
  origin      TEXT NOT NULL,                -- cli | desktop | web | mcp | adopt | api | migration
  author_id   TEXT,
  summary     TEXT NOT NULL,                -- "web.memory.max 512M→768M"
  created_at  TEXT NOT NULL,
  UNIQUE(project_id, revision)
);
ALTER TABLE projects ADD COLUMN spec_revision INTEGER;   -- head
CREATE TABLE spec_plans (id, project_id, base_revision, spec_json, ops_json, budget_json,
                         created_by, origin, expires_at, applied_at);
```

- **`SpecService::apply(project, new_spec, expected_head)`** is the only code that mutates topology
  (apps, domains, volumes, memory, env bindings, sleep rules). The existing REST endpoints (`PATCH /apps/{id}`,
  `POST /domains`, env, `adopt`) become thin wrappers: load head spec → apply a field patch → `SpecService`.
  The memory slider in Desktop is literally a `services.web.memory.max` patch.
- **Optimistic concurrency:** every apply carries `expected_head`. A mismatch returns `409 { head, conflict }`.
- **Bootstrap:** on first upgrade, each existing project gets revision 1 generated from current DB rows (`origin = migration`).

### D3. Local state

`.rig/state.json` (gitignored automatically by `rig init`):

```json
{ "server": "https://rig.acme.com", "project_id": "prj_…",
  "base_revision": 16, "base_hash": "sha256:…",
  "services": { "web": "app_…", "api": "app_…" } }
```

**Fresh clone / teammate:** there's no state file, so the CLI asks the server for a revision whose `hash` equals the
committed file's hash. That's usually a hit, because people commit what they applied, so the base is found exactly. If none
matches, it falls back to a two-way diff, where every differing field is treated as a conflict.

### D4. Directions

**File → live (`rig plan` / `rig apply` / `rig up`)**

1. Parse + validate locally (schema, refs exist, no plaintext secrets, budget pre-check with cached host info).
2. `POST /projects/{id}/spec/plan { spec, base_revision }` → the server runs `merge3(base, local, head)` + diff vs head +
   a **runtime diff** (containers, proxy routes) + RAM budget, and stores a `spec_plan` (TTL 15 min).
3. Render the Terraform-style output:

```
rig plan — acme @ prod   revision 16 → 17

  ~ service web
      memory.max     512M → 768M
      domains        + www.acme.com
      image          rebuild (source changed: 14 files)
  + service worker   from api · start "celery -A acme worker" · 256M
  - domain           old.acme.com  (service web)
  ~ env api.SECRET_KEY   vault:prod/django_secret → vault:prod/django_secret_v2

  RAM budget (host 3.8 GiB, system reserve 512M)
      guaranteed  memory.high Σ  2.1 → 2.4 GiB   ✓ fits
      worst case  memory.max  Σ  2.9 → 3.4 GiB   ⚠ 104% of available (overcommit allowed: 1.25×)

  Plan: 1 to add, 2 to change, 1 to remove.   rebuild: web
```

4. `POST /spec/apply { plan_id, expected_head }` starts an **apply job** (it reuses the deployment queue and SSE log stream):
   1. **Validate** again against head (stale → 409).
   2. **Build** changed sources (in parallel up to `build_concurrency`).
   3. **Release** commands for services that have one.
   4. **Stage**: start the new containers next to the old ones (stateful services with volumes use the existing
      stop→start "stateful swap" path, with resume-on-failure).
   5. **Health-gate all staged services.**
   6. **Switch**: one Caddy config load containing all route changes (`proxy.rs` already rebuilds atomically from DB).
   7. **Commit** the revision + DB rows in one SQLite transaction. Then stop the old containers and remove deleted services.
   8. **Any failure before step 7** → stop the staged containers, resume any swapped ones, leave the proxy untouched,
      don't write the revision. Result: `failed (rolled back)`, with the failing phase and log.
5. The CLI writes the new `base_revision/hash` to `.rig/state.json`.

**Live / UI → file (`rig pull` / auto-sync)**

- `rig pull` → `GET /spec?since=base` → `merge3(base, local, head)` → `rig_config::patch` applies **only the changed
  paths** to the `DocumentMut` → atomic write (temp + rename, aborted if the file changed since read) → shows a
  colored diff. `--dry-run` prints the patch.
- **Desktop auto-sync:** when a server project is linked to a local folder (Desktop already tracks local repos),
  a UI change applies to the server **and** patches `rig.toml` on disk right away, with a toast
  "rig.toml updated (1 change) · View diff". A `notify` watcher on `rig.toml` shows "2 unapplied changes · Plan".
- **Web dashboard** can't reach the dev's disk. Its edits create revisions. The next `rig up`/`rig pull`/Desktop sync
  fast-forwards the file. The web UI shows "Changes made here sync to rig.toml on the next pull", plus
  a read-only *rig.toml* tab rendered from head (`source_text` patched with the latest changes), with Download.
- **`rig adopt`** creates a revision and writes/patches `rig.toml` through the same engine.

### D5. Drift detection & conflict resolution

Three kinds of drift, each handled differently:

| Drift | Detected by | Resolution |
|---|---|---|
| **Local** (file ≠ base) | hash compare | normal: plan/apply |
| **Remote** (head ≠ base: UI/MCP/teammate changed things) | revision numbers | auto-merge per field, conflicts → resolver |
| **Runtime** (head ≠ actual: container gone, manual `docker` edit, proxy mismatch) | reconciler compares DB/head with engine + Caddy | `rig apply` reconciles, server auto-heals restarts. **Never written to the file** |

`merge3` per field path: `local==base → take remote`; `remote==base → take local`; `local==remote → same`;
otherwise **conflict**. Set fields (`domains`) merge element-wise, so adding different domains on both sides isn't a conflict.

**Structured conflict object** (same JSON for the CLI's `--json`, Desktop, web and MCP):

```json
{
  "kind": "spec_conflict",
  "project": "acme",
  "base_revision": 14, "head_revision": 16, "local_hash": "sha256:…",
  "auto_merged": [
    { "path": "services.web.domains", "from": "remote", "change": "+ www.acme.com" }
  ],
  "conflicts": [
    { "path": "services.web.memory.max",
      "base": "512M", "local": "768M", "remote": "1G",
      "remote_origin": { "origin": "desktop", "author": "saurav", "revision": 16, "at": "2026-11-25T09:12:00Z" } }
  ],
  "choices": ["keep_local", "take_remote", "per_field"]
}
```

Resolution request: `{ "strategy": "per_field", "fields": { "services.web.memory.max": "local" } }`. The result is a merged
spec, which then goes through the normal plan. CLI resolver:

```
Conflict  services.web.memory.max
   base 512M   local 768M   remote 1G  (Desktop · saurav · 4 min ago)
   [l] keep local   [r] take remote   [e] edit   [a] keep local for all   [R] remote for all
```

### D6. Comment- and format-preserving patching (`toml_edit`)

- Only touched values are rewritten. Each value keeps its **decor** (leading/trailing comments, whitespace).
- **Semantic equality before writing:** `"512M"` vs `536870912` count as equal, so no rewrite. A changed value is written in
  the *style the user already used* (unit suffix, inline table vs dotted keys vs sub-table).
- **New keys** are inserted at the end of their table, after the last sibling. New services/tables get appended
  after the last `[services.*]` block, with a one-line `# added by rig (desktop · 2026-11-25)` comment. That comment is
  optional and can be turned off with `[sync] annotate = false`.
- **Removed keys** remove the key's own leading comment lines, but never a comment separated by a blank line (it
  probably documents the section).
- **Invariant, property-tested:** `patch(doc, []) == doc` byte-for-byte; `parse(patch(doc, d)) ≡ apply(spec, d)`;
  a round-trip corpus with tricky TOML (comments everywhere, CRLF, dotted keys, arrays of inline tables).

---

## Part E — Runtime mapping

### E1. cgroup v2 memory budgets

- `memory.max` → Engine API `HostConfig.Memory` (hard limit; OOM-kill when exceeded). Already supported as `memory_mb`.
- `memory.high` → **throttling/reclaim threshold**. Docker's `--memory-reservation` maps to `memory.low` on cgroup v2,
  not `memory.high`, so there's no portable Engine-API field for it. Plan: after the container starts, rig-server writes
  `memory.high` into the container's cgroup (`/sys/fs/cgroup/…/<id>/memory.high`, path from `docker inspect`
  → `CgroupParent`/systemd scope). Podman also supports it natively (`--cgroup-conf=memory.high=`) through its libpod API.
  If the cgroup isn't writable (cgroup v1, or rootless without memory delegation), `rig plan` shows
  `⚠ memory.high unsupported on this host; only memory.max enforced`. `/meta` exposes `capabilities.memory_high`.
- **Budget check** (plan/MCP): `available = host_total − system_reserve (default 512M or 10%) − managed DBs − rig-server`.
  Rules: Σ `memory.high` ≤ available (**error**); Σ `memory.max` ≤ available × `overcommit` (default 1.25, **warning**
  above 1.0, **error** above the ratio); each service `high ≤ max`; sleeping services count toward `max` (they can wake).
  Builds reserve `build_memory` (default 1.5 GiB) when they run on the server.
- Desktop slider: shows the same budget bar live (`GET /system/budget`), clamps at error, and marks the overcommit zone.

### E2. Quadlet

**Rig doesn't run Quadlet today**, because the runtime is the Docker Engine API on Docker or Podman. There are two honest options (see Open decisions):

- **(Recommended now) Spec-level runtime options + Quadlet export.** `[services.x.runtime]` holds a validated
  allowlist of portable settings (`shm_size`, `ulimits`, `cap_add`, `read_only`, `tmpfs`, `user`, `stop_signal`,
  `stop_timeout`, `init`) that map onto the Engine API. `rig export quadlet` renders `.container`/`.network`/`.volume`
  units from the spec (extending `render_quadlet_units`) for people who want to run systemd-native.
- **(Later) A `quadlet` runtime backend** implementing the `Runtime` trait by writing units to
  `~/.config/containers/systemd/`, then `systemctl --user daemon-reload` and starting them. Then `[services.x.quadlet]` raw
  directives (`PodmanArgs`, `[Service] MemoryHigh=`…) become meaningful, gated by `capabilities.quadlet`. Raw
  directives would be validated against a denylist (`Privileged`, host `Network=host`, `/` bind mounts) unless the
  token is owner-level.

### E3. Scale-to-zero (`sleep_after`)

- **Idle signal:** Caddy JSON access logs go over a `net` writer to a rig-server unix socket. rig-server keeps an
  in-memory `last_request[app]` (and active WebSocket/SSE count from Caddy upstream metrics), so there's no
  per-request DB write. A sweeper every 30 s **stops** apps idle longer than `sleep_after` (`docker stop`, not remove,
  so the next start is fast). Apps with a `worker` sibling or `sleep_after = "off"` are skipped.
- **Wake:** when an app sleeps, proxy sync points its routes at rig-server's **activator** (`/__rig/wake/<app>`
  upstream). The activator holds the request, starts the container (single-flight per app), waits for health, swaps the
  route back with one Caddy load, and proxies the held request. Browsers (`Accept: text/html`) waiting more than 800 ms get a tiny
  "Waking up…" page that auto-retries. API clients just wait (timeout 30 s → 503 `Retry-After`).
- **Targets:** p50 wake < 1.5 s for Node/Python (started, not recreated); static sites never sleep (no container).
- UI: a 💤 state badge, "last request 12m ago", and a wake button. Metrics count sleeping RAM as 0.

---

## Part F — Secrets: `vault:` references

- New **project-scoped secrets store**: `secrets(project_id, path, value_enc, version, created_by, updated_at)`,
  `path = "<scope>/<name>"` (`prod/db_url`, `preview/stripe_key`), encrypted with the existing `master.key` scheme
  (`crypto.rs`). Values are **write-only** over the API (reveal stays an interactive, audited, admin-only action, same as env today).
- `rig secrets set prod/stripe_key` (reads stdin or a prompt, never argv), `rig secrets ls` (paths + versions only), `rig secrets rm`.
  Desktop/web: a Secrets panel per project.
- **Sealed transport:** `/meta` publishes the server's X25519 public key. The CLI/Desktop seal the value (`crypto_box`)
  before sending, so plaintext never crosses intermediaries (TLS-terminating proxies, logs), and the server unseals
  and re-encrypts at rest. Accurately named: *encrypted in transit and at rest, plaintext only inside the server
  process and the target container*. True E2E isn't possible, because the server must inject the value into the container.
- **Resolution** happens at container start (deploy, wake, restart). A missing ref makes the plan fail:
  `✗ services.api.env.SECRET_KEY → vault:prod/django_secret does not exist (rig secrets set prod/django_secret)`.
  Rotating a secret marks the services that reference it as "restart needed", and `rig apply` offers to restart them.
- **Plaintext guard:** `rig-config` validation reuses the `adopt.rs` secret classifier (key names like `*_SECRET`,
  `*_TOKEN`, `PASSWORD`, URLs with credentials, high-entropy strings). A literal that looks like a secret → **plan error**.
  `rig plan --fix` moves it into the vault and rewrites the line to a `vault:` ref with toml_edit.
  `rig pull` never writes a secret value, because the server only knows refs for spec env.
- Migration: existing `is_secret` env vars get a vault entry `prod/<KEY>` and the spec env gets the ref.

---

## Part G — MCP & AI-agent safety

New tools in `rig mcp`, sitting next to the existing `deploy_app`, `set_env` and the rest:

| Tool | Input | Output | Side effects |
|---|---|---|---|
| `rig_read_config` | `project?` (defaults to the cwd `rig.toml`) | file text, canonical spec, head revision, drift summary | none |
| `rig_plan_config` | `toml` (full proposed file) **or** `patch: [{path, value}]` against `base_revision` | `plan_id`, rendered diff, structured ops, RAM budget, validation errors, conflicts | stores the plan (TTL 15 min) |
| `rig_check_drift` | `project?` | local/remote/runtime drift + conflict object | none |
| `rig_apply_config` | `plan_id`, `expected_head`, `write_file = true` | apply job id / result, or `pending_approval` | applies; patches the local `rig.toml` |

Safety rules:

- **No blind apply:** `rig_apply_config` takes *only* a `plan_id` the same principal created. Stale head → 409 with a
  fresh drift report, so the agent has to re-plan.
- **Budget gate:** plans with budget **errors** can't be applied. Warnings need `acknowledge_warnings: true`.
- **Policy:** server setting `mcp_apply = "allow" | "approval" | "deny"` (default `approval` for `prod`-tagged projects).
  `approval` makes the plan *pending*. Desktop/web show "Claude wants to apply: +1 service, 512M → 768M" with
  Approve/Reject and the plan diff, and the MCP call returns `pending_approval` with a poll handle.
- The **origin is recorded** (`mcp` + token) on the revision and in the audit log. Destructive ops (removing a service with
  volumes, a database) always need approval, whatever the policy.
- Untrusted output: build logs returned to agents stay marked untrusted (existing server instruction).

---

## Part H — Surfaces

### CLI

```
rig init [--from <app>]        detect, write rig.toml (or pull an existing project into a new file)
rig up [svc] [--preview [n]]   detect/plan/build/apply in one command
rig plan [--json] [--fix]      show diff + budget; --fix moves plaintext secrets to vault
rig apply [--yes] [--plan id]  apply (re-plans if needed)
rig pull [--dry-run]           patch rig.toml from server head
rig drift [--json]             local/remote/runtime drift
rig secrets set|ls|rm
rig previews ls|open|rm
rig config migrate | validate | schema
rig export quadlet [svc]
```

Exit codes: `0` ok · `2` plan has changes (`plan --detailed-exitcode`, like Terraform) · `3` conflict · `4` budget error.

### Desktop (Tauri)

- A **Project › Topology** view: services as cards (framework icon, memory bar, sleep state, domains), a sync pill
  `In sync · rev 16` / `rig.toml: 2 unapplied` / `Server: 1 newer change · Pull` / `Conflict · Resolve`.
- The memory slider, domains and sleep toggle all apply live and auto-patch the linked `rig.toml` (D4).
- A three-column conflict resolver (base / file / server) with per-field radio buttons.
- Approval inbox for MCP plans. Previews tab. Detect card in `DeployModal` replaces the free-text Dockerfile/port defaults.
- All networking stays in `src-tauri` via `rig-client`, and file patching via `rig-config` in Rust (security boundary unchanged).

### Web dashboard

- The same sync pill and revision history ("rev 16 · desktop · saurav · memory web 512M→1G", with diff and
  "Revert to this revision" → plan).
- A read-only `rig.toml` tab with Download. A Secrets panel. Previews tab. Budget card on the system page.
- Conflict resolution through the server `merge3` endpoint (the browser can't run Rust; WASM isn't needed).

---

## Part I — API additions (`rig-api`, OpenAPI)

```
GET  /api/v1/projects/{id}/spec                    → SpecHead { revision, hash, spec, source_text? }
GET  /api/v1/projects/{id}/spec/revisions[?since]  → [SpecRevisionSummary]
GET  /api/v1/projects/{id}/spec/revisions/{rev}
POST /api/v1/projects/{id}/spec/plan               { spec | patch, base_revision } → Plan
POST /api/v1/projects/{id}/spec/merge              { base_revision, spec, resolutions? } → Merged | SpecConflict
POST /api/v1/projects/{id}/spec/apply              { plan_id, expected_head } → ApplyJob (SSE logs reuse deployments stream)
POST /api/v1/projects/{id}/spec/plans/{pid}/approve|reject
GET  /api/v1/projects/{id}/drift                   → DriftReport (incl. runtime)
GET  /api/v1/system/budget                         → host RAM, reserve, Σhigh, Σmax, per-app
POST /api/v1/detect                                { files: {path: content} } → DetectReport  (server-side detect for web uploads/git)
GET|PUT|DELETE /api/v1/projects/{id}/secrets[/{path}]
GET|POST|DELETE /api/v1/apps/{id}/previews[/{name}]
GET  /api/v1/internal/tls/ask?domain=               (Caddy on-demand TLS gate, loopback only)
```

`/meta.capabilities` additions: `project_spec`, `static_sites`, `previews`, `scale_to_zero`, `memory_high`,
`vault`, `quadlet` (future). Clients hide features the server lacks (existing version-negotiation pattern in `rig-client`).

---

## Part J — Performance budgets

| Operation | Target |
|---|---|
| `detect` (client) | < 50 ms |
| `rig plan` (warm) | < 300 ms (one round trip; parse+hash locally < 5 ms) |
| No-op `rig up` | < 1 s, zero bytes uploaded |
| Static site deploy (Vite, cached deps) | < 15 s end-to-end; rollback < 100 ms |
| Code-only Node redeploy (cached layers) | < 45 s on a 2 vCPU VPS |
| Wake from sleep (Node/Python) | p50 < 1.5 s, p95 < 4 s |
| Idle tracking overhead | 0 DB writes per request; O(apps) memory |
| `rig.toml` patch | rewrites only touched spans; never reformats untouched lines |

---

## Part K — Phasing

| Milestone | Contents | Why this order |
|---|---|---|
| **M1 Source deploys** | `rig-config::detect`, Detect card / CLI output, presets, **static sites via Caddy**, `build_env`, `release`, `from` processes, default ignores, local Railpack builds, `build_concurrency`, OOM messaging | Biggest user value; independent of sync |
| **M2 `rig.toml` v2 + plan/apply** | `rig-config` (toml_edit parse/normalize/hash/diff/patch), v1 migration, `spec_revisions`, `SpecService` single write path, plan/apply transaction, vault secrets + plaintext guard, budget check | Foundation for everything below |
| **M3 Sync everywhere** | `rig pull`, merge3, conflict object + resolvers (CLI/Desktop/web), Desktop auto-patch + watcher, revision history UI, MCP `rig_*_config` tools + approval policy | Builds on M2's revision log |
| **M4 Previews & scale-to-zero** | preview apps, on-demand TLS gate, TTL sweeper, activator + idle sweeper, `memory.high` cgroup writer | Needs M2 overlays; benefits from M1 static path |
| **M5 (optional) Quadlet backend** | `Runtime` impl over systemd units, raw directive passthrough | Only if wanted (see decision 1) |

Testing: `rig-config` gets property tests (round-trip, merge laws: `merge3(b,b,r)=r`, `merge3(b,l,b)=l`, symmetric conflicts)
and a TOML fixture corpus. Detection gets fixture repos per framework (`crates/rig-config/tests/fixtures/{next,vite,nest,flask,fastapi,django}`).
The apply transaction gets the existing `StubRuntime` pattern (`routes/apps.rs` tests) with failure injected per phase.

---

## Decisions (resolved 2026-11-25)

1. **Quadlet:** keep the Docker Engine API runtime (Docker or Podman). `rig.toml` gets a validated
   `[services.x.runtime]` allowlist table, and `rig export quadlet` renders systemd units from the spec.
   A real Quadlet runtime backend (M5) stays optional and unscheduled.
2. **Authority model:** the server keeps a spec revision log. `rig.toml` is the editable source of intent;
   the revision log provides the merge base for three-way sync and lets web/Desktop/MCP edits flow back to the file.
3. **Preview databases:** previews share the parent's env by default, and `rig plan` warns that they share the
   production DB unless `[previews.env] DATABASE_URL` is set. `previews.database = "fork"` comes later.
4. **Preview TLS:** Caddy on-demand TLS with a loopback-only `ask` gate that approves only existing preview
   hostnames. Wildcard certificates via DNS-01 remain an optional advanced setting.
5. **Build location:** `build.where = "auto"` — build locally when the server has < 2 GiB RAM or the last
   remote build was OOM-killed; otherwise build on the server. `--local-build` / `--remote-build` override.
