# Module M07 Audit Report — App Catalog & Container Adoption (`rig adopt`)

**Scope:** `web/src/lib/catalog.ts`, `web/src/routes/_app/catalog.tsx`, `apps/desktop/src/lib/catalog.ts`, `apps/desktop/src/components/CatalogView.tsx`, `apps/desktop/src/App.tsx` (Catalog wiring), `packages/ui/src/components/card.tsx` (`CardGroup`), `crates/rig-server/src/adopt.rs`, `crates/rig-server/src/routes/adopt.rs`, `crates/rig-server/src/runtime/docker.rs` (`list_external_containers`, `inspect_container_full`), `crates/rig-server/src/routes/apps.rs` (`update_app` volume handling), `crates/rig-server/src/deploy.rs` (post-adopt redeploy), `crates/rig-server/migrations/0015_local_and_adopt.sql`, `crates/rig-config/src/quadlet.rs`, `crates/rig-config/src/secrets.rs`, `crates/rig-api/src/lib.rs` (adopt types), `crates/rig-client/src/lib.rs`, `crates/rig-cli/src/commands/adopt.rs`, `crates/rig-cli/src/mcp/tools.rs`, `crates/rig-cli/tests/up_and_adopt.rs`, `packaging/install.sh` (`rig-caddy` labels).  
**Mode:** Audit & report only (zero project source files modified).

---

## 1. Summary Scorecard

| Dimension | Score (1–5) | Verdict |
| --- | :---: | --- |
| **Happy-Path Ergonomics** | **3.5 / 5** | Curated 17-app Catalog (all 17 image manifests verified live) and CLI `rig adopt` happy paths work smoothly; however, Web hides Gotify/linkding initial credential hints and blocks 0-project users, while `rig adopt` truncates container names in non-interactive tables and stalls silently for 90s on failing health checks. |
| **Error, Empty & Recovery States** | **2.5 / 5** | Automatic rollback on failed adopt health check and non-destructive `owned = 0` bind-mount preservation work reliably; however, saving *any* App Setting on an adopted bind-mount app fails permanently with `HTTP 409 "that name is already in use"`, Desktop Catalog deploy has a partial-failure retry trap, and `proxy::sync` failures are swallowed during cutover. |
| **Cross-Surface Parity** | **2.0 / 5** | Container Adoption (`rig adopt`) is completely absent from both Web and Desktop despite 100% server-side APIs already existing in `rig-client` and `schema.d.ts` (accidental parity gap). MCP adoption tools omit `domains`/`secret_keys`/`plain_keys`. Web and Desktop duplicate `catalog.ts` and diverge sharply on project creation, memory/secret editing, RBAC, counts, and secret generation. |
| **Safety & Scope Boundaries** | **2.5 / 5** | Strong secret-masking heuristics and host-mount preservation (`owned = 0`); however, `rig adopt` exposes Rig's own `rig-caddy` proxy container (`rig.system=proxy`) as adoptable, Desktop `CatalogView` leaks 17 active `Deploy` buttons to `viewer` users, `execute_adopt` silently caps uncapped containers to 512 MB RAM, and `--keep-old` is silently ignored on stateful containers. |
| **Latency & Feedback** | **3.0 / 5** | Catalog filtering (`useDeferredValue`) and Desktop/Web search are instant; however, `execute_adopt` emits no SSE events (`EventBus`) and no `spec_revisions` entry (leaving UI & `rig.toml` stale), `list_external_containers` runs sequential N+1 Docker inspects, and CLI cutover prints zero progress ticks during health-check waits. |
| **UI Layout, Copy & A11y** | **2.0 / 5** | Desktop Catalog renders cleanly at `1440×900` Light/Dark, **but** Web Catalog completely breaks on mobile (`375px`–`640px`) because `CardGroup` applies inline `grid-template-columns: repeat(3, ...)` crushing every app title to `0px` width; both surfaces leave orphan blank grid cells (17 items in 3 cols; 1-item `Automation`/`Web` tabs leaving 67% empty row). |
| **Overall UX Heuristic Score** | **5.2 / 10** | **Band 3–5/6–8 boundary** — adoption rollback & mount safety are thoughtfully engineered, but 4 P0 blockers (`rig-caddy` exposure, `PATCH` 409 on adopted bind mounts, mobile Catalog collapse, broken Quadlet `.network` filenames) and 11 P1 parity/UX defects degrade real migrations and mobile/Desktop workflows. |

---

## 2. Live Verification & Test Execution Log

| Check | Command / Action | Result |
| --- | --- | --- |
| Server M07 unit & E2E tests | `cargo test -p rig-server --bin rig-server adopt` | **PASS** (7/7 passed) |
| Config secret & Quadlet tests | `cargo test -p rig-config` (`quadlet` filter matched 0 direct unit tests; covered via integration test) | **PASS** (11/11 passed) |
| CLI & MCP adoption tests | `cargo test -p rig-cli --test up_and_adopt` | **PASS** (2/2 passed) |
| Desktop frontend & Rust tests | `pnpm --dir apps/desktop build && cargo test -p rig-desktop` | **PASS** (build clean; 16/16 Rust tests passed) |
| Web TypeScript check | `pnpm --dir web exec tsc --noEmit` | **PASS** |
| Catalog registry manifest check | Parallel `docker manifest inspect` across all 17 Catalog images (`web/src/lib/catalog.ts`) | **PASS** (17/17 manifests exist & resolve) |
| Live ephemeral `rig-server` (`127.0.0.1:17477`) + 3 Docker containers | `rig setup`, `GET /api/v1/adopt/containers`, RBAC (`developer`/`viewer` 403), `rig adopt --dry-run --export-quadlets --write-rig-toml`, live 90s rollback (`rig-audit-m07-failhealth`), live cutover (`rig-audit-m07-coolify`), `PATCH /api/v1/apps/{id}`, `DELETE`, `--keep-old`, SQLite `spec_revisions` check | **Executed** — reproduced 8 live server/CLI bugs (`rig-caddy` exposure, 409 on `PATCH`, Quadlet `.network` mismatch, silent 512 MB cap, `--keep-old` ignored, `spec_revisions` empty, table truncation, 90s silent wait) |
| Live `rig mcp` stdio session | JSON-RPC `initialize`, `tools/list`, `discover_containers`, `preview_adopt` (valid & missing container) | **Executed** — confirmed `rig-caddy` exposure and omitted `domains`/`secret_keys`/`plain_keys` params |
| Playwright visual layout audit (Web & Desktop) | Chromium headless across Web (`1440×900` Light/Dark, `375×812` Mobile, `Automation` filter, Gotify dialog, 0-project dialog, empty search) and compiled Desktop bundle (`1440×900` Light/Dark, Gotify dialog, `viewer` RBAC) | **Executed** — captured 11 screenshots below; reproduced P0 mobile collapse (`h2` width `0px`) and Desktop `viewer` 403 bug live |
| Ephemeral cleanup | Killed `rig-server`, removed all 3 `rig-audit-m07-*` containers & project network, deleted `/tmp/rig-audit-m07` | **PASS** (zero leftover containers or temp files) |

### Live Screenshots Captured

````carousel
![Web Catalog 1440x900 Light — clean typography, but 17 cards leave an orphan 18th cell and stateless bottom-row cards are shorter than rows 1–5](./m07-shots/01-web-catalog-1440-light.png)
<!-- slide -->
![Web Catalog 1440x900 Dark — dark contrast is solid, same 18th orphan cell and truncated Mealie image tag](./m07-shots/02-web-catalog-1440-dark.png)
<!-- slide -->
![Web Catalog Automation filter — 1 solitary card (n8n) in a 3-column grid leaving 67% empty canvas to the right](./m07-shots/03-web-catalog-automation-orphan.png)
<!-- slide -->
![Web Gotify Deploy dialog — hides "name: admin" username hint, locks out memory limit editing, and cannot customize secrets or create a project inline](./m07-shots/04-web-catalog-gotify-dialog.png)
<!-- slide -->
![Web 0-projects Deploy dead-end — blocks Catalog deploy and forces user to leave to /projects instead of inline project creation](./m07-shots/05-web-catalog-no-projects.png)
<!-- slide -->
![Web Catalog empty search — missing "Clear filters" action button and no link to /projects](./m07-shots/06-web-catalog-empty-search.png)
<!-- slide -->
![Web Catalog Mobile 375x812 (P0 BLOCKER) — CardGroup inline gridTemplateColumns forces 3 crushed columns, collapsing every app title to 0px width and clipping icons/images](./m07-shots/07-web-catalog-mobile-375.png)
<!-- slide -->
![Desktop Catalog 1440x900 Light — shows category counts, RAM badges, volume counts, and clean spacing, but still carries 17-item orphan cell and redundant subtitle](./m07-shots/08-desktop-catalog-1440-light.png)
<!-- slide -->
![Desktop Catalog 1440x900 Dark — strong contrast and crisp cards](./m07-shots/09-desktop-catalog-1440-dark.png)
<!-- slide -->
![Desktop Gotify Deploy dialog — strong UX with editable Memory Limit, inline project creation, and visible "name: admin" description](./m07-shots/10-desktop-catalog-gotify-dialog.png)
<!-- slide -->
![Desktop Catalog Viewer RBAC bug (P1-1) — sidebar hides "Deploy App", yet CatalogView shows all 17 Deploy buttons enabled and fails with raw HTTP 403 on submit](./m07-shots/11-desktop-catalog-viewer-rbac-bug.png)
````

---

## 3. What's Working Well (Preserve These)

1. **Non-Destructive Host Mount Preservation (`owned = 0`)**: [adopt.rs:1118-1132](file:///home/xlr8/code/rig/crates/rig-server/src/adopt.rs#L1118-L1132) and [deploy.rs:1145-1155](file:///home/xlr8/code/rig/crates/rig-server/src/deploy.rs#L1145-L1155) mark adopted host bind mounts and pre-existing named volumes with `owned = 0`, verified live: deleting an adopted app removed only the Rig container and left `/tmp/rig-audit-m07/bind/sentinel.txt` completely intact.
2. **Real Automatic Rollback on Failed Health Check**: [adopt.rs:974-1025](file:///home/xlr8/code/rig/crates/rig-server/src/adopt.rs#L974-L1025) safely pauses writable-mount source containers, starts the adopted replacement, verifies health, and on failure removes the broken replacement, restarts the original container, and inserts zero database rows (verified live on `rig-audit-m07-failhealth`).
3. **Zero-Leak Secret Classification & Vault Encryption**: [adopt.rs:89-106](file:///home/xlr8/code/rig/crates/rig-server/src/adopt.rs#L89-L106) and [secrets.rs:37-106](file:///home/xlr8/code/rig/crates/rig-config/src/secrets.rs#L37-L106) reliably flag sensitive keys (`STRIPE_SECRET_KEY`, `DATABASE_URL`), URL credentials, token prefixes, and high-entropy strings, returning `preview_value: null` during discovery and encrypting live values directly from the engine socket into XChaCha20-Poly1305.
4. **Rich Origin & Reverse-Proxy Detection**: [adopt.rs:136-298](file:///home/xlr8/code/rig/crates/rig-server/src/adopt.rs#L136-L298) accurately classifies Coolify, Dokploy, Docker Compose, and standalone containers while extracting domain/TLS rules from Traefik v2/v3, Caddy docker-proxy, and `VIRTUAL_HOST`/`LETSENCRYPT_HOST`.
5. **100% Validated, Pinned Catalog Images**: Live `docker manifest inspect` confirmed all 17 curated images in [web/src/lib/catalog.ts](file:///home/xlr8/code/rig/web/src/lib/catalog.ts#L37-L295) exist and resolve cleanly on Docker Hub / GHCR, with accurate ports, health paths, and persistent mount paths.
6. **Desktop Catalog Dialog Ergonomics**: [CatalogView.tsx:314-469](file:///home/xlr8/code/rig/apps/desktop/src/components/CatalogView.tsx#L314-L469) sets a strong UX bar with inline `+ Create new project…`, editable memory limits, category counts (`All (17)`), search across image names, `"Clear filters"` empty-state recovery, and visible credential hints (e.g., Gotify's `name: admin`).

---

## 4. Issues Found

### P0 — Blockers

#### P0-1. `rig adopt` Exposes Rig's Own Reverse Proxy (`rig-caddy`) as an Unmanaged Adoptable Container
- **Surfaces:** `Server`, `CLI`, `MCP`
- **Location:** [adopt.rs:59-62](file:///home/xlr8/code/rig/crates/rig-server/src/adopt.rs#L59-L62), [docker.rs:1280-1299](file:///home/xlr8/code/rig/crates/rig-server/src/runtime/docker.rs#L1280-L1299), [install.sh:684-687](file:///home/xlr8/code/rig/packaging/install.sh#L684-L687)
- **Live Proof:** On the live server (`127.0.0.1:17477`), `GET /api/v1/adopt/containers`, `rig adopt`, and MCP `discover_containers` all listed `rig-audit-m07-proxy-sim` (labeled `--label rig.system=proxy`, identical to `install.sh:685`) as well as the host's `rig-caddy-dev` as adoptable standalone containers.
- **User Impact:** On every standard `install.sh` Rig host, `rig-caddy` is started with `--label rig.system=proxy` — **not** `rig.managed=true`. Because `is_rig_internal()` only checks `rig.managed == "true"` and `name.starts_with("rig-buildkit")`, Rig's own host-networked ingress proxy shows up in discovery lists for admins and AI agents. Attempting to adopt `rig-caddy` pauses its writable `rig-caddy-data`/`rig-caddy-config` volumes and moves it off host networking, taking down ingress, TLS, and the dashboard for the entire server.
- **Recommended Fix:** Exclude `c.labels.contains_key("rig.system") || c.name == "rig-caddy"` in both `is_rig_internal()` ([adopt.rs:59](file:///home/xlr8/code/rig/crates/rig-server/src/adopt.rs#L59)) and `list_external_containers()` ([docker.rs:1291](file:///home/xlr8/code/rig/crates/rig-server/src/runtime/docker.rs#L1291)), and add `--label rig.managed=true` to `install.sh:685`.

#### P0-2. Editing Any App Setting on an Adopted Bind-Mount App Fails Permanently With `HTTP 409 "that name is already in use"`
- **Surfaces:** `Server`, `Web`, `Desktop`
- **Location:** [routes/apps.rs:296-297](file:///home/xlr8/code/rig/crates/rig-server/src/routes/apps.rs#L296-L297), [routes/apps.rs:1135-1165](file:///home/xlr8/code/rig/crates/rig-server/src/routes/apps.rs#L1135-L1165), [web/.../settings.tsx:165](file:///home/xlr8/code/rig/web/src/routes/_app/apps/$appId/settings.tsx#L165), [AppsView.tsx:571](file:///home/xlr8/code/rig/apps/desktop/src/components/AppsView.tsx#L571)
- **Live Proof:** After adopting `rig-audit-m07-coolify` (with host bind mount `/tmp/rig-audit-m07/bind -> /data`), sending `PATCH /api/v1/apps/{id}` with `{"memory_mb": 512, "volumes": ["/data"]}` (the exact payload Web and Desktop App Settings send on every save) returned:
  ```json
  HTTP 409: {"error":{"code":"conflict","message":"that name is already in use"}}
  ```
- **User Impact:** `app_select!` includes adopted `kind = 'bind'` mount paths in `app.volumes`, so Web and Desktop pre-fill `/data` and submit it back on every Settings save. `update_app` queries `SELECT id, mount_path FROM app_volumes WHERE app_id = ? AND kind = 'volume'` — missing the `kind = 'bind'` row — and then attempts to `INSERT` a duplicate `(app_id, '/data')`, violating `UNIQUE (app_id, mount_path)`. Users are completely locked out from changing memory, CPU, port, or health path on any adopted app with a bind mount, and get a baffling `"that name is already in use"` error. Additionally, if an adopted app has an external named volume (`kind = 'volume', owned = 0`), `update_app` treats it as Rig-owned and can delete/re-create it as `owned = 1`.
- **Recommended Fix:** In `update_app`, select all `app_volumes` rows (including `kind` and `owned`), never re-insert a `mount_path` already backed by a `kind = 'bind'` or `owned = 0` mount, and refuse to silently drop/overwrite `owned = 0` volumes via the managed-paths array.

#### P0-3. Web Catalog Collapses Completely on Mobile (`375px`–`640px`) — Every App Name Is Crushed to `0px` Width
- **Surfaces:** `Web`, `@rig/ui`
- **Location:** [catalog.tsx:97-106](file:///home/xlr8/code/rig/web/src/routes/_app/catalog.tsx#L97-L106), [card.tsx:187-197](file:///home/xlr8/code/rig/packages/ui/src/components/card.tsx#L187-L197)
- **Live Proof:** Screenshot `07-web-catalog-mobile-375.png` and Playwright DOM audit at `375×812`: `h2 ("Uptime Kuma")` measured `h2Rect: { x: 81, y: 235, w: 0, h: 21 }`.
- **User Impact:** `CatalogPage` passes `<CardGroup columns={3} className="grid-cols-1 sm:grid-cols-2 lg:grid-cols-3">`, expecting 1 column on phones and 2 on tablets. However, `CardGroup` ([card.tsx:195-197](file:///home/xlr8/code/rig/packages/ui/src/components/card.tsx#L195-L197)) sets inline `style={{ gridTemplateColumns: 'repeat(3, minmax(0, 1fr))' }}`, which always beats Tailwind classes! Mobile users see 3 ultra-narrow (~105px) crushed cards where every app title is completely invisible, `↗` icons overlap clipped category text (`Monitor`, `Product`), and Docker images shrink to a single character (`l`, `g`, `v`).
- **Recommended Fix:** Replace `CardGroup`'s inline `gridTemplateColumns` style with Tailwind grid classes (or omit the inline style when callers pass responsive `grid-cols-*` classes), or render the Catalog grid with standard responsive CSS Grid classes (`grid-cols-1 sm:grid-cols-2 lg:grid-cols-3`) matching Desktop [CatalogView.tsx:137](file:///home/xlr8/code/rig/apps/desktop/src/components/CatalogView.tsx#L137).

#### P0-4. Exported Podman Quadlet `.container` References a Different `.network` Filename Than `--export-quadlets` Writes (Plus Broken Env Placeholders & `curl` Assumption)
- **Surfaces:** `Server`, `CLI`, `Config`
- **Location:** [adopt.rs:490-569](file:///home/xlr8/code/rig/crates/rig-server/src/adopt.rs#L490-L569), [commands/adopt.rs:428-439](file:///home/xlr8/code/rig/crates/rig-cli/src/commands/adopt.rs#L428-L439), [quadlet.rs:28-194](file:///home/xlr8/code/rig/crates/rig-config/src/quadlet.rs#L28-L194)
- **Live Proof:** `rig adopt rig-audit-m07-coolify --project AuditProj --dry-run --export-quadlets /tmp/rig-audit-m07/export` wrote:
  - File on disk: `rig-rig-audit-m07-coolify.network`
  - Inside `rig-rig-audit-m07-coolify.container`: `Network=rig-1b0d920bf7de.network`, `Environment=APP_ENV=<from-rig-state>`, `HealthCmd=curl -fsS http://127.0.0.1:8080/ || exit 1`, `Restart=no`.
- **User Impact:** Dropping exported Quadlet units into `~/.config/containers/systemd/` fails immediately under `podman-systemd-generator` because `rig-1b0d920bf7de.network` does not exist on disk (`commands/adopt.rs:437` hardcodes `rig-{app_name}.network`). Even after renaming the file, literal `<from-rig-state>` strings corrupt container env vars, `HealthCmd=curl` fails inside minimal/Alpine/distroless containers (like `caddy:2-alpine`), unquoted `Exec=` breaks arguments with spaces, and `adopt.rs` duplicates `rig-config/src/quadlet.rs` with conflicting naming and restart rules (`Restart=no` vs Rig's runtime `unless-stopped`/`always`).
- **Recommended Fix:** Route adoption Quadlet export through `rig_config::quadlet::export_quadlet`, return `(filename, content)` pairs in `AdoptPreview`/`AdoptExecuteResult` so CLI writes the exact referenced `.network` filename, emit real non-secret env values (keeping `Secret=` for vault keys), shell-escape `Exec=`, and avoid hardcoding `curl` when `HealthCmd` is generated.

---

### P1 — High UX Friction, Parity & Safety Defects

#### P1-1. Desktop `CatalogView` Ignores `viewer` RBAC Role — Exposes 17 Clickable `Deploy` Buttons That Fail With Raw HTTP 403
- **Surfaces:** `Desktop`
- **Location:** [App.tsx:212-215](file:///home/xlr8/code/rig/apps/desktop/src/App.tsx#L212-L215), [App.tsx:1178-1190](file:///home/xlr8/code/rig/apps/desktop/src/App.tsx#L1178-L1190), [CatalogView.tsx:39-43, 194-202](file:///home/xlr8/code/rig/apps/desktop/src/components/CatalogView.tsx#L39-L43)
- **Live Proof:** Screenshot `11-desktop-catalog-viewer-rbac-bug.png` — while signed in as `viewer`, `App.tsx` hides the sidebar `Deploy App` button using `canDeploy`, yet passes no `canDeploy` prop to `<CatalogView>`. All 17 cards render active `Deploy` buttons; submitting opens an error banner: `Error: HTTP 403: your role does not allow this action`.
- **User Impact:** Read-only `viewer` team members can fill out the entire Catalog deploy form (including entering custom secrets and project names) only to be rejected on submit, contradicting Web ([catalog.tsx:44, 166](file:///home/xlr8/code/rig/web/src/routes/_app/catalog.tsx#L44)) and M14 RBAC expectations.
- **Recommended Fix:** Pass `canDeploy={canDeploy}` into `<CatalogView>` and omit/disable the `Deploy` button when `!canDeploy`.

#### P1-2. Web Catalog Deploy Dialog Hides Initial Credential Hints (`name: admin`), Blocks 0-Project Users, and Disallows Memory/Secret Customization
- **Surfaces:** `Web`
- **Location:** [catalog.tsx:239, 281-295, 297-355](file:///home/xlr8/code/rig/web/src/routes/_app/catalog.tsx#L239), [web/src/lib/catalog.ts:66, 168-174](file:///home/xlr8/code/rig/web/src/lib/catalog.ts#L66)
- **Live Proof:** Screenshots `04-web-catalog-gotify-dialog.png` and `05-web-catalog-no-projects.png` vs Desktop `10-desktop-catalog-gotify-dialog.png`.
- **User Impact:**
  1. For Gotify (`GOTIFY_DEFAULTUSER_PASS`) and linkding (`LD_SUPERUSER_NAME=admin`), Web filters out variables with `generate` or default `value`, so `description: "Password for the initial admin user (name: admin)."` is **never shown**. Users deploy Gotify with zero clue what username to log in with (and `admin` isn't even in Gotify's Environment tab!).
  2. When a fresh server has 0 projects, Web blocks the user with `"Apps live in a project. Create one first, then come back here."` and forces them off the page, whereas Desktop offers inline `+ Create new project…`.
  3. Users on Web cannot customize `memory_mb` or supply an existing secret (e.g., an `N8N_ENCRYPTION_KEY` or `ADMIN_TOKEN`), and auto-generated secrets are never shown for one-time copy upon creation.
- **Recommended Fix:** Align Web `DeployForm` with Desktop: support inline `+ Create new project…`, editable Memory Limit, editable env/secret inputs rendering each variable's `description` (with show/hide toggle and blank-to-auto-generate placeholder), and an optional post-create one-time secret copy callout.

#### P1-3. Desktop Catalog Deploy Has a Partial-Failure Retry Trap (Orphaned Project/App + Broken Retry)
- **Surfaces:** `Desktop`
- **Location:** [CatalogView.tsx:263-309](file:///home/xlr8/code/rig/apps/desktop/src/components/CatalogView.tsx#L263-L309)
- **User Impact:** Desktop runs `createProject` → `createApp` → `appAction('deploy')` inside a single `try/catch`. If `appAction('deploy')` throws (e.g., Docker unavailable or disk low), the modal remains open displaying the error without calling `onDeployed(created)`. Clicking `Deploy` again re-runs `createProject`/`createApp` and fails with `409 Conflict` because the app (and new project) were already created! Web ([catalog.tsx:244-257](file:///home/xlr8/code/rig/web/src/routes/_app/catalog.tsx#L244-L257)) correctly isolates `deploy` errors and navigates to the created app with a warning toast.
- **Recommended Fix:** Catch `desktopApi.appAction(serverId, created.id, 'deploy')` separately: if the app was created but initial deploy failed to start, still close the dialog, call `onDeployed(created)`, and show a warning toast telling the user to click **Redeploy**.

#### P1-4. Container Adoption (`rig adopt`) Has Zero UI Surface in Web Dashboard or Rig Desktop (Accidental Parity Gap)
- **Surfaces:** `Web`, `Desktop`
- **Location:** [web/src/api/schema.d.ts:170-223](file:///home/xlr8/code/rig/web/src/api/schema.d.ts#L170-L223), [crates/rig-client/src/lib.rs:563-575](file:///home/xlr8/code/rig/crates/rig-client/src/lib.rs#L563-L575), [apps/desktop/src/lib/ipc.ts](file:///home/xlr8/code/rig/apps/desktop/src/lib/ipc.ts) (absent)
- **Scope Assessment:** **Accidental parity gap**, not an intentional scope boundary. Unlike `rig up` (which accesses local laptop files), container discovery, dry-run preview, and cutover run **entirely server-side** over `/api/v1/adopt/{containers,preview,execute}` and are already wired into `rig-client` and OpenAPI `schema.d.ts`. Yet neither Web nor Desktop exposes any way to discover or adopt existing Docker/Podman/Coolify/Dokploy containers — hiding a flagship `PRODUCT.md` capability ("one-click adoption") behind the CLI/MCP.
- **Recommended Fix:** Add an Admin-gated **"Adopt existing container"** workflow (e.g., a secondary action on `Catalog` or `Apps` / Project "Add app") exposing: (1) discovered container list with origin/ports/mounts/masked-secret badges, (2) dry-run preview panel (warnings, cutover strategy, domains, generated `rig.toml`), and (3) explicit confirmation to execute cutover.

#### P1-5. `execute_adopt` Silently Caps Uncapped Containers at 512 MB RAM With Zero Preview Warning or Override Flag
- **Surfaces:** `Server`, `CLI`, `MCP`
- **Location:** [adopt.rs:725, 752, 958, 1070](file:///home/xlr8/code/rig/crates/rig-server/src/adopt.rs#L958)
- **Live Proof:** Original `rig-audit-m07-coolify` ran with `HostConfig.Memory = 0` (uncapped). `preview_adopt` reported `memory_mb: null`, emitted zero memory warning, and omitted memory from `rig.toml`/Quadlet — yet `execute_adopt` started the adopted container with `HostConfig.Memory = 536870912` (512 MB) while saving `apps.memory_mb = NULL` in SQLite.
- **User Impact:** Adopting a previously uncapped container that uses >512 MB RAM (JVM apps, Node SSR, media servers, local databases) silently OOM-kills it right after cutover, and neither `rig adopt` nor `AdoptExecuteRequest` provides a `--memory` / `memory_mb` override!
- **Recommended Fix:** Add an explicit warning in `preview_adopt` when `discovered.memory_mb.is_none()` (`"Source container has no memory limit; Rig will apply a default 512 MB cap unless overridden with --memory"`), add optional `memory_mb` to `AdoptPreviewRequest`/`AdoptExecuteRequest`/CLI/MCP, and record the effective limit clearly.

#### P1-6. `execute_adopt` Emits No SSE Event (`EventBus`) and Skips `spec_service::record_mutation`
- **Surfaces:** `Server`, `Desktop`, `Web`, `Topology`
- **Location:** [adopt.rs:1168-1212](file:///home/xlr8/code/rig/crates/rig-server/src/adopt.rs#L1168-L1212) vs [routes/apps.rs:875](file:///home/xlr8/code/rig/crates/rig-server/src/routes/apps.rs#L875), [deploy.rs:1007](file:///home/xlr8/code/rig/crates/rig-server/src/deploy.rs#L1007)
- **Live Proof:** Live SQLite query after adopting two containers into `AuditProj` confirmed `SELECT * FROM spec_revisions` was empty (`[]`), and no SSE event was published on `state.events`.
- **User Impact:** Open Desktop and Web sessions do not receive live updates when a container is adopted via CLI or MCP (requiring a manual refresh), and declarative `rig.toml` revision history silently omits the newly adopted app.
- **Recommended Fix:** Call `crate::spec_service::record_mutation(&state, &req.project_id, "adopt", Some(&auth.user_id), &format!("adopt {app_name}"))` and `state.events.publish(&auth.org_id, "deploy.finished", format!("Adopted {app_name}"))` after the DB commit in `execute_adopt`.

#### P1-7. Adopted Apps Built From Local-Only Images Fail on Subsequent Redeploy
- **Surfaces:** `Server`
- **Location:** [adopt.rs:840-848, 1060](file:///home/xlr8/code/rig/crates/rig-server/src/adopt.rs#L840-L848), [deploy.rs:795-824](file:///home/xlr8/code/rig/crates/rig-server/src/deploy.rs#L795-L824)
- **User Impact:** Locally built Coolify, Dokploy, and Compose containers have no remote registry digest (`image_digest: None`). Initial adoption succeeds because `adopt.rs:844` runs `raw.image_id`, storing `source_kind = 'image'` and `image = discovered.image`. However, the first time the user changes an env var or clicks **Redeploy**, `deploy.rs:818-823` unconditionally executes `state.runtime.pull(&image)` without checking if the image already exists locally — failing with `pull access denied` / `manifest unknown`.
- **Recommended Fix:** In `deploy.rs`, for `source_kind == 'image'` apps where `adopted_from` is set (or when `pull` fails while the engine already has the local image/current deployment `image_id`), fall back to reusing the local engine image with a clear build log line.

#### P1-8. `--keep-old` Is Silently Ignored for Any Container With Writable Mounts
- **Surfaces:** `Server`, `CLI`, `MCP`
- **Location:** [adopt.rs:971-986, 1187-1195](file:///home/xlr8/code/rig/crates/rig-server/src/adopt.rs#L971-L986), [commands/adopt.rs:61-63, 198](file:///home/xlr8/code/rig/crates/rig-cli/src/commands/adopt.rs#L61-L63)
- **Live Proof:** Running `rig adopt rig-audit-m07-coolify --project AuditProj --keep-old --yes --json` returned `old_container_stopped: true` and left `rig-audit-m07-coolify` in `exited` state with zero warning or error.
- **User Impact:** Operators explicitly passing `--keep-old` (or MCP `stop_old: false`) expect the legacy container to keep running alongside the adopted one. Because `adopt.rs:974` stops any running container with writable mounts regardless of `req.stop_old`, the flag is silently overridden without telling the user.
- **Recommended Fix:** Return `422 Validation` when `!req.stop_old && has_writable_mounts` (`"cannot use --keep-old with writable mounts because two containers cannot safely write the same volume simultaneously; omit --keep-old to pause the old container safely with automatic rollback"`).

#### P1-9. `rig adopt` Non-Interactive Table Truncates Container Names to 12 Chars & 90s Health Wait Gives Zero Progress Feedback
- **Surfaces:** `CLI`, `Server`
- **Location:** [commands/adopt.rs:180-201, 275-321](file:///home/xlr8/code/rig/crates/rig-cli/src/commands/adopt.rs#L275-L321), [adopt.rs:1012-1025](file:///home/xlr8/code/rig/crates/rig-server/src/adopt.rs#L1012-L1025)
- **Live Proof:**
  1. Running `rig adopt` non-interactively printed 3 identically truncated names (`rig-audit-m…`, `rig-audit-m…`, `rig-audit-m…`) followed by `rig: pass container name(s) or ID(s) on the command line`, even though IDs aren't displayed and full names are cut off!
  2. During live rollback on `rig-audit-m07-failhealth`, `rig adopt` sat completely silent for **90 seconds** after `Adopting ... via stop-start-with-rollback...` while the old stateful container was paused, then returned `"nothing answered on GET /healthz on port 8080 within 90s. Check that the app listens on 0.0.0.0:8080..."` even though the app *was* listening and answering HTTP `500`.
- **Recommended Fix:** Avoid truncating the `NAME` column (or include short `ID`) in `rig adopt`'s discovery table; render a live spinner + elapsed seconds during `execute_adopt`; and report the actual last HTTP status code (`"GET /healthz returned HTTP 500"`) in `wait_container_healthy` errors instead of claiming nothing answered.

#### P1-10. Orphan Grid Asymmetry Across Both Web & Desktop Catalogs (17 Items in 3 Columns + 1-Item Categories)
- **Surfaces:** `Web`, `Desktop`
- **Location:** [catalog.tsx:97-106](file:///home/xlr8/code/rig/web/src/routes/_app/catalog.tsx#L97-L106), [CatalogView.tsx:137-207](file:///home/xlr8/code/rig/apps/desktop/src/components/CatalogView.tsx#L137-L207), [web/src/lib/catalog.ts:37-295](file:///home/xlr8/code/rig/web/src/lib/catalog.ts#L37-L295)
- **Live Proof:** Screenshots `01-web-catalog-1440-light.png`, `02-web-catalog-1440-dark.png`, `03-web-catalog-automation-orphan.png`, and `08-desktop-catalog-1440-light.png`.
- **User Impact:** Violates `app-ui-architecture` Gate 3: 17 items in a 3-column grid always leave 1 dangling blank hole on Row 6; `Productivity` (8), `Monitoring` (2), and `Media` (2) leave 1 empty hole; `Automation` (1) and `Web` (1) leave 2 blank holes (67% dead space). On Web, stateless cards (`Excalidraw`, `IT-Tools`) omit the badge row altogether, making Row 6 shorter than Rows 1–5.
- **Recommended Fix:** Bring the catalog to 18 curated templates (`6×3` / `9×2`, zero orphan in `All`) and merge 1-item categories (`Automation`/`Web`) into broader groups (or adapt columns cleanly when `filtered.length < 3`, e.g. 2-col or horizontal cards), and show consistent metadata badges (including RAM `tabular-nums` + `Stateless` when `volumes.length === 0`) on Web cards for uniform height.

#### P1-11. MCP Adoption Tools Omit `domains`/`secret_keys`/`plain_keys` Overrides, and `proxy::sync` Failure Is Silently Swallowed on Cutover
- **Surfaces:** `MCP`, `Server`
- **Location:** [mcp/tools.rs:486-581, 1300-1302, 1322-1324](file:///home/xlr8/code/rig/crates/rig-cli/src/mcp/tools.rs#L486-L581), [adopt.rs:1181-1184](file:///home/xlr8/code/rig/crates/rig-server/src/adopt.rs#L1181-L1184)
- **Live Proof:** `tools/list` confirmed `preview_adopt` and `adopt_container` omit `domains`, `secret_keys`, and `plain_keys` (hardcoded `None` in `tools.rs`). On live cutover with unreachable Caddy (`127.0.0.1:19999`), `execute_adopt` stopped the old container and returned `201 Created` with `domains_registered: ["m07-demo.example.test"]` and zero warning that Caddy routing was never applied.
- **Recommended Fix:** Expose `domains`, `secret_keys`, and `plain_keys` parameters on both `preview_adopt` and `adopt_container` MCP tools; include `proxy_synced: bool` / `warnings: Vec<String>` in `AdoptExecuteResult` so CLI/MCP/UI warn clearly when Caddy sync failed instead of printing `"Live at https://..."`.

---

### P2 — Polish, Parity & Maintenance Drift

#### P2-1. Duplicated `catalog.ts` Source of Truth, Dead `'Analytics'` Category, and `Math.random()` Fallback in Desktop Secret Generator
- **Surfaces:** `Web`, `Desktop`
- **Location:** [web/src/lib/catalog.ts:1-304](file:///home/xlr8/code/rig/web/src/lib/catalog.ts#L1-L304), [apps/desktop/src/lib/catalog.ts:1-319](file:///home/xlr8/code/rig/apps/desktop/src/lib/catalog.ts#L306-L319)
- **Impact:** Both frontends maintain copy-pasted 300-line catalog arrays (guaranteed to drift on future template updates), both declare an unused `'Analytics'` category union member, and Desktop's `generateSecret()` falls back to **non-cryptographic `Math.random()`** at line 316 while producing a different character set (alphanumeric) than Web's Base64URL (`A-Za-z0-9-_`).
- **Recommended Fix:** Move the catalog data, types, monogram helper, and a single CSPRNG-only `generateSecret()` (using `crypto.getRandomValues` rejection sampling without `Math.random()`) into `packages/ui` (or expose `GET /api/v1/catalog` from `rig-server`), and remove the unused `'Analytics'` union variant.

#### P2-2. Web vs Desktop Catalog Micro-UX & Accessibility Divergences
- **Surfaces:** `Web`, `Desktop`
- **Location:** [catalog.tsx:55, 73-75, 92-95, 114-123, 241-258](file:///home/xlr8/code/rig/web/src/routes/_app/catalog.tsx#L55), [CatalogView.tsx:45-49, 88-95, 100, 191, 276, 338-340, 388-396](file:///home/xlr8/code/rig/apps/desktop/src/components/CatalogView.tsx#L88-L95)
- **Impact:**
  - **Web:** Category tabs omit counts (making 1-item categories surprising), search ignores `t.image`, empty search state (`06-web-catalog-empty-search.png`) lacks a `"Clear filters"` button, `Monogram` slices 2 chars (`"UP"`, `"AC"`, `"ME"` collision for both `Memos` and `Mealie`) vs Desktop's initials (`"UK"`, `"AB"`), and API errors in `DeployDialog` rely only on global toasts without an inline error banner.
  - **Desktop:** `<Page description>` adds redundant prose (`"persistent storage & auto-generated secrets"`), `<Tabs>` lacks `aria-label="Category"`, truncated `tpl.image` lacks `title={tpl.image}`, `Project` `<FieldLabel>` lacks `htmlFor`/`id`, `Memory Limit` stepper increments by `1 MB` instead of `64`/`128`, secret inputs lack a show/hide toggle, and clearing a default non-secret env var (`GITEA__database__DB_TYPE`) silently restores `v.value` (`CatalogView.tsx:276`).
- **Recommended Fix:** Unify both views on shared `@rig/ui` catalog primitives with tab counts, `"Clear filters"` CTA, `aria-label="Category"`, image search + `title` tooltips, `step={64}` on Memory Limit, and password reveal toggles.

#### P2-3. `render_rig_toml` in `adopt.rs` Omits `env`, `start` Command, and `extra_networks`
- **Surfaces:** `Server`, `CLI`, `MCP`
- **Location:** [adopt.rs:436-486](file:///home/xlr8/code/rig/crates/rig-server/src/adopt.rs#L436-L486)
- **Live Proof:** Exported `/tmp/rig-audit-m07/export/rig.toml` omitted `APP_ENV`, vault secret references (`vault:...`), and `start = "caddy respond --listen :8080 --body hello-m07"`. Running `rig apply` from that exported file would silently drop the container's runtime command and environment variables.
- **Recommended Fix:** Include non-secret `env` entries, `vault:<key>` secret placeholders, and `start` command in `render_rig_toml`.

#### P2-4. Traefik Service Port Label Is Ignored When No Router Rule Exists
- **Surfaces:** `Server`
- **Location:** [adopt.rs:180-239, 356-382](file:///home/xlr8/code/rig/crates/rig-server/src/adopt.rs#L180-L239)
- **Live Proof:** `rig-audit-m07-failhealth` had `--label traefik.http.services.fail.loadbalancer.server.port=8080` with no router rule; `detected_port` ignored `8080` and fell back to `80` (from image `EXPOSE`).
- **Recommended Fix:** Pass `default_traefik_port` into `detect_primary_port` even when `router_rules` is empty.

#### P2-5. CLI `rig adopt` Multi-Container `--domain` Collision & Ambiguous Short ID Prefixes
- **Surfaces:** `CLI`
- **Location:** [commands/adopt.rs:85-89, 110-125, 250-259](file:///home/xlr8/code/rig/crates/rig-cli/src/commands/adopt.rs#L85-L89)
- **Impact:** `--app` and `--port` are properly rejected when `selected.len() > 1`, but `--domain` is not — sending the same domain to every container in a multi-container batch and guaranteeing `409 Conflict` on the second container. Also, `c.id.starts_with(w_trim)` silently matches multiple containers on short prefixes without warning.
- **Recommended Fix:** Reject `--domain` when `selected.len() > 1`, and reject ambiguous short container-ID prefixes unless matching a Compose/Coolify/Dokploy `stack` name.

#### P2-6. Sequential N+1 Container & Image Inspection in `list_external_containers`
- **Surfaces:** `Server`
- **Location:** [docker.rs:1280-1327](file:///home/xlr8/code/rig/crates/rig-server/src/runtime/docker.rs#L1280-L1327)
- **Impact:** Discovery loops sequentially through every container, issuing 2 synchronous engine calls (`inspect_container` + `inspect_image`) per container — creating multi-second latency on hosts with 30+ legacy containers.
- **Recommended Fix:** Bound-parallelize container inspection with `futures_util::stream::iter(...).buffer_unordered(8)` and deduplicate `inspect_image` lookups by image name.

#### P2-7. `/api/v1/meta` `CAPABILITIES` Does Not Advertise `adopt`
- **Surfaces:** `Server`, `Client`
- **Location:** [routes/system.rs:42-54](file:///home/xlr8/code/rig/crates/rig-server/src/routes/system.rs#L42-L54)
- **Impact:** Clients cannot negotiate adoption capability via `/api/v1/meta` alongside `local_deploy`, `server_snapshot`, and `project_spec`.
- **Recommended Fix:** Add `"adopt"` to `CAPABILITIES`.

#### P2-8. No CLI or MCP Catalog Access (`rig catalog`)
- **Surfaces:** `CLI`, `MCP`
- **Scope Assessment:** Partially intentional (Catalog browsing is primarily visual), but exposing a server-backed `GET /api/v1/catalog` plus `rig catalog ls` / `rig catalog deploy <id>` (and optional MCP `list_catalog`) would eliminate duplicated frontend catalogs and let terminal/AI users deploy curated apps with auto-generated secrets and volumes in one command.

#### P2-9. `rig-config/src/quadlet.rs` Lacks Direct Unit Tests & Diverges From `adopt.rs`
- **Surfaces:** `Config`, `Server`
- **Location:** [quadlet.rs:1-194](file:///home/xlr8/code/rig/crates/rig-config/src/quadlet.rs#L1-L194), [adopt.rs:490-569](file:///home/xlr8/code/rig/crates/rig-server/src/adopt.rs#L490-L569)
- **Impact:** `cargo test -p rig-config quadlet` ran 0 tests, and `adopt.rs` maintains a second incompatible Quadlet renderer.
- **Recommended Fix:** Add targeted unit tests in `quadlet.rs` (bind mounts, named volumes, `vault:` secrets, runtime opts, Exec quoting) and delete the duplicate renderer in `adopt.rs`.

---

## 5. Cross-Surface Parity Matrix (M07)

| Capability | Server / API | `rig` CLI | `rig mcp` | Web Dashboard | Rig Desktop |
| --- | :---: | :---: | :---: | :---: | :---: |
| Browse & filter 17 Catalog templates | None (frontend-only) | Missing *(P2-8)* | Missing *(P2-8)* | Yes (**broken on mobile, P0-3**; no tab counts) | Yes (counts + image search + RAM badges) |
| Catalog RBAC (`viewer` deploy guard) | Yes (`403`) | N/A | N/A | Yes (hides `Deploy`) | **Broken — 17 buttons active, hits 403 (P1-1)** |
| Catalog inline project creation (0 projects) | Yes | N/A | N/A | **Blocked dead-end (P1-2)** | Yes (`+ Create new project…`) |
| Catalog custom RAM / custom secrets / credential hints | Yes | N/A | N/A | **Hidden (`name: admin` lost, P1-2)** | Yes (editable RAM + env/secret inputs) |
| Catalog partial-failure deploy recovery | Yes | N/A | N/A | Yes (warning toast + navigate) | **Broken retry trap (P1-3)** |
| Discover unmanaged containers (`rig adopt`) | Yes (**leaks `rig-caddy`, P0-1**) | Yes (**truncates names, P1-9**) | Yes (`discover_containers`) | **Missing (P1-4)** | **Missing (P1-4)** |
| Dry-run preview (`rig.toml` + Quadlets + warnings) | Yes (**no 512MB warning, P1-5**) | Yes (`--dry-run`) | Yes (**no domain/secret overrides, P1-11**) | **Missing (P1-4)** | **Missing (P1-4)** |
| Export Quadlet `.container`/`.network` units | Yes (**placeholder env, P0-4**) | Yes (**broken `.network` name, P0-4**) | In JSON response | **Missing (P1-4)** | **Missing (P1-4)** |
| Execute adoption w/ rollback & mount preservation | Yes (**`--keep-old` ignored, P1-8; no SSE/spec rev, P1-6**) | Yes (**90s silent wait, P1-9**) | Yes (**no domain/secret overrides, P1-11**) | **Missing (P1-4)** | **Missing (P1-4)** |
| Post-adopt App Settings edit (`PATCH`) & Redeploy | **Broken 409 on bind mounts (P0-2); local-image pull fails (P1-7)** | Affected via `apps update` / `deploy` | Affected via `deploy_app` | **Broken 409 on Save (P0-2)** | **Broken 409 on Save (P0-2)** |

---

## 6. Top 5 Fixes for Maximum UX Impact (Recommended Order)

1. **Block Rig system containers (`rig.system=*` / `rig-caddy`) from adoption & fix `update_app` `HTTP 409` on adopted bind mounts** (`P0-1`, `P0-2`) — eliminates the two highest-severity operational hazards (taking down the server proxy and locking users out of editing any adopted bind-mount app).
2. **Fix `CardGroup` mobile grid collapse in `@rig/ui` & Web Catalog layout/dialog parity** (`P0-3`, `P1-2`, `P1-10`) — immediately restores readable mobile Catalog cards, reveals Gotify/linkding admin credential hints, adds inline project creation + editable RAM/secrets on Web, and resolves orphan grid holes.
3. **Fix Desktop `CatalogView` `viewer` RBAC guard & partial-failure deploy recovery, and unify `catalog.ts` into `@rig/ui`** (`P1-1`, `P1-3`, `P2-1`) — stops `viewer` users from hitting raw 403s, eliminates the broken retry state, removes `Math.random()` from secret generation, and prevents future Web/Desktop catalog drift.
4. **Unify Quadlet export on `rig-config::quadlet`, fix `.network` filename mismatch, and fix post-adopt runtime edge cases** (`P0-4`, `P1-5`, `P1-6`, `P1-7`, `P1-8`) — makes exported Podman Quadlets actually runnable, warns/supports overrides for the 512 MB memory cap, fixes local-image redeploys, rejects incompatible `--keep-old` on writable mounts, and syncs SSE + `spec_revisions`.
5. **Surface Admin "Adopt Container" UI in Web & Desktop + finish CLI/MCP adoption ergonomics** (`P1-4`, `P1-9`, `P1-11`) — unlocks one-click container adoption for GUI users over the existing server API, adds `domains`/`secret_keys`/`plain_keys` to MCP tools, shows full names + live progress in `rig adopt`, and surfaces `proxy::sync` warnings explicitly.
