# Module M04 Audit Report — Projects, Apps Lifecycle & Build Pipelines

**Scope:** `crates/rig-server/src/routes/{projects,apps,hooks}.rs`, `crates/rig-server/src/{deploy,compose,railpack,static_site}.rs`, `crates/rig-server/src/runtime/{mod,docker}.rs`, `crates/rig-server/migrations/0001_init.sql`, `crates/rig-api/src/lib.rs`, `crates/rig-cli/src/commands/{projects,apps,deploy,deployments,webhook}.rs`, `crates/rig-cli/src/ops/{projects,apps,deployments}.rs`, `crates/rig-cli/src/mcp/tools.rs`, `web/src/routes/_app/{index,projects/index,projects/$projectId,apps/$appId,apps/$appId/index,apps/$appId/deployments,apps/$appId/settings}.tsx`, `web/src/components/app/{project-dialogs,new-app-dialog}.tsx`, `apps/desktop/src/components/{OverviewView,ProjectDialogs,AppsView,DeployModal}.tsx`, and `apps/desktop/src-tauri/src/commands.rs`.  
**Mode:** Audit & report only (zero project source or configuration files modified).

---

## 1. Summary Scorecard

| Dimension | Score (1–5) | Verdict |
| --- | :---: | --- |
| **Happy-Path Ergonomics** | **4.0 / 5** | Creating projects/apps, deploying container images (`2.3–4.6s`), zero-downtime blue/green swaps (`~0.5s`), 5 build pipelines (Auto, Dockerfile, Railpack, Static/SPA, Compose), and CLI/MCP flows are crisp and well-integrated. Dragged down by Desktop `DeployModal` defaulting `nginx:alpine` to port `3000` (guaranteed first-deploy timeout) and Web omitting Start/Restart/Cancel controls. |
| **Error, Empty & Recovery States** | **2.5 / 5** | OOM/crash diagnostic banner with `Open logs` + `Adjust limits` is standout, and webhook/conflict messages are clear. However, Static/SPA rollback & restart always fail (`422`/`409`), Compose rollback queues a doomed single-container deploy (`400 invalid reference format`), renaming an app to an existing name creates unresolvable `409` ambiguity, failed Compose deploys clobber `live_dir`, and Desktop `DeployModal` retry fails after partial project creation. |
| **Cross-Surface Parity** | **2.5 / 5** | Significant drift across surfaces: Web cannot cancel in-progress deploys, restart without rebuilding, start stopped `local` apps, or edit persistent volumes in Settings; CLI `rig deployments ls` prints 8-char IDs rejected with `404` by `show`/`logs`/`cancel`; Desktop ignores RBAC (`me.role`) completely and diverges on resource bounds, confirmation strength, and database-move copy; `PATCH /api/v1/apps/{id}` silently drops `build_env`, `runtime`, and `health_grace_secs`. |
| **Safety & Scope Boundaries** | **3.0 / 5** | Strong blue/green deployment guardrails, constant-time HMAC-SHA256 webhook verification, server-side RBAC, and verified zero-HTTP Desktop webview. Undermined by Desktop's false *"without interruption"* database-move promise, one-click destructive dialogs without name confirmation (Desktop `Delete App`, Web `Delete Project` with apps, Web `Rotate secret`), unvalidated `build_env`/`build_cmd` interpolation into `Dockerfile.static`, and inaccurate partial-failure error claims in `delete_project`. |
| **Latency & Feedback** | **4.0 / 5** | Live Docker zero-downtime swaps succeed in ~500ms (`Healthy after 0.2s`), SSE deployment log streaming has clean filter/auto-scroll/copy controls, and MCP supports `wait: false` + `cancel_deployment`. Gaps: builds cannot be cancelled from Web, `rollback_static_release` (~50ms symlink swap) is implemented but dead code, and zero-flag `rig apps set` / clean Desktop `Save Changes` trigger false success toasts. |
| **UI Layout, Copy & A11y** | **3.5 / 5** | Refined warm-graphite Fluid Functionalism polish in Light and Dark modes, zero page-level horizontal overflow at `1440×900`, `960×640`, and `375×812`, and a symmetric `1 + 2×2` build-type grid in Web's create dialog. Marred by Desktop's 10-tab Compose header clipping `215px` off `960×640` (`Metrics`/`Shell`/`Settings` invisible behind `scrollbar-hide`), Web's 8-tab strip and orphan grid cells in Configuration panels, clipped `Port` input (`3000` → `300`) in Desktop `DeployModal`, containerless SPA showing a `Shell` button & `:80`, blank `local` source rows, and mixed instant vs deferred `Switch` controls. |
| **Overall UX Heuristic Score** | **6.4 / 10** | **Strong core container deployment engine, fast blue/green swaps, and high visual craft**, held back by 4 P0 lifecycle/state blockers (SPA rollback/restart/Podman, Compose rollback failure, duplicate app rename corruption, missing Web Cancel/Restart/Start) and 8 P1 UX/parity/safety defects. |

---

## 2. Live Verification & Test Execution Log

| Check | Command / Action | Result |
| --- | --- | --- |
| Workspace unit & integration tests | `cargo test` | **PASS** — `rig-server` **122/122**, `rig-cli` **30 unit + 16 integration** (`cli.rs` 6, `phase2.rs` 6, `spec_cli.rs` 2, `up_and_adopt.rs` 2), `rig-api`, `rig-client`, `rig-config` all green |
| Rig Desktop Rust core unit tests | `cargo test -p rig-desktop` | **PASS** (16/16 passed) |
| Desktop & Web TypeScript / bundle checks | `pnpm --dir apps/desktop build` & `pnpm --dir web exec tsc -b --noEmit` | **PASS** (0 TS errors; fresh `apps/desktop/dist` & `web/dist` embedded into `target/debug/rig-server`) |
| Zero-HTTP Webview invariant check | `grep -rn "fetch(" apps/desktop/src/` | **PASS** (0 direct HTTP `fetch()` calls in `apps/desktop/src/`) |
| Live `rig-server` + CLI CRUD & Docker deploys (`127.0.0.1:17464`) | `rig setup`, `rig projects create/ls/rename` + duplicate conflict check, `rig apps create edge-web --image caddy:2-alpine --port 80`, real Docker deploy #1 (`4.57s`, HTTP `200` on loopback port `29889`), deploy #2 (blue/green swap), `rig restart` (`515ms`), `rig rollback` (`530ms`), `rig stop`, `rig start` (`490ms`) | **PASS** — container runtime (`docker 29.10.1`), blue/green swap, health checks (`0.2s`), and full cleanup verified live |
| Live bug repros (API & CLI) | Short-ID `rig deployments show/logs 75c9d493` (`exit 4: deployment not found`), duplicate rename via `PATCH /api/v1/apps/{id}` → `resolve` (`409` identical candidates), zero-flag `rig apps set` (`exit 0` false update), running SPA `POST /restart` (`409`) & `POST /rollback` (`422`), Compose `POST /rollback` (`202` → `failed: invalid reference format`), stopped `local` app `POST /deploy` (`202` → `failed: use rig up`) | **Executed** — reproduced `P0-1`, `P0-2`, `P0-3`, `P0-4`, `P1-3`, `P1-6` live |
| Live Webhook E2E | Invalid HMAC (`401`), GitHub `ping` (`200` skipped), wrong-branch push (`200` skipped), secret rotation (`POST /webhook/rotate`), stale HMAC rejected (`401`) | **PASS** — constant-time HMAC & rotation verified end-to-end |
| Live MCP stdio (`rig mcp`) M04 tools | JSON-RPC `initialize`, `tools/list` (39 total tools; 10 M04 tools), live `list_projects`, `list_apps`, `get_app`, `list_deployments`, `restart_app(wait: false)` → `queued`, `cancel_deployment` → `cancelled` (`"Cancelled by user"`) | **PASS** — all 10 M04 MCP tools respond accurately |
| Playwright Web & Desktop visual + DOM audit | Rendered live Web Dashboard (`1440×900` Light/Dark, `375×812` Mobile) and compiled `apps/desktop/dist` backed by live `rig-server` via Tauri IPC bridge (`1440×900` Dark/Light, `960×640` minimum window); captured **17 screenshots** | **Executed** — zero page overflow (`1440/375/960`); measured Desktop `960×640` tab scroller clip (`835px` vs `620px`), Web `8` tabs, `0` Cancel buttons on active build, and visually captured `P0-4`, `P1-2`, `P1-4`, `P1-5`, `P1-7`, `P2-1`–`P2-4` |

### Live Screenshots Captured

````carousel
![Web Overview 1440x900 Light — clean host gauges, Caddy warning banner, live workload list with Failed/Running/Not deployed statuses](./m04-shots/01-web-overview-1440-light.png)
<!-- slide -->
![Web Projects List 1440x900 Light — clean single-column project rows with app/database counts, health pills, and timestamps](./m04-shots/02-web-projects-list-1440.png)
<!-- slide -->
![Web Project Detail 1440x900 Light — Production services list; notice worker-local at bottom renders an icon with completely blank source text](./m04-shots/03-web-project-detail-1440.png)
<!-- slide -->
![Web New App Dialog 1440x900 — clean 1 + 2x2 symmetric build-type selector, overrides accordion, and "Deploy right after creating" checkbox](./m04-shots/04-web-new-app-dialog-build-types-1440.png)
<!-- slide -->
![Web App Overview 1440x900 — standout OOM crash recovery banner ("Open logs" + "Adjust limits"), 8 horizontal tabs, 11-item Configuration grid leaving 1 orphan cell, and "11 minutes ago" wrapping onto 2 lines](./m04-shots/05-web-app-overview-crash-and-config-1440.png)
<!-- slide -->
![Web Deployments 1440x900 — active "Building" deployment (11m 08s) with live log pane and ZERO Cancel button anywhere on the page](./m04-shots/06-web-deployments-no-cancel-1440.png)
<!-- slide -->
![Web Compose Services 1440x900 — per-service Start/Logs/Shell/Route controls, live failed Compose rollback ("compose:docker-compose.yml (web)"), and 9-item Stack Configuration leaving 3 orphan cells on row 3](./m04-shots/07-web-compose-services-1440.png)
<!-- slide -->
![Web App Settings 1440x900 Dark — crisp dark contrast; "SPA fallback routing" uses a Switch inside the Save-button form directly above the instant-save "Deploy on push" Switch; Danger zone still mentions "its container" on a containerless SPA](./m04-shots/08-web-app-settings-dark-1440.png)
<!-- slide -->
![Web Mobile 375x812 Deployments — zero page overflow; 8-tab strip clips mid-letter ("E") without fade cue, and log header truncates "Building" to "B..."](./m04-shots/09-web-mobile-375-deployments.png)
<!-- slide -->
![Desktop Overview 1440x900 Dark — live gauges, workload list with crash warning icon, and crisp Fluid Functionalism dark surfaces](./m04-shots/10-desktop-overview-1440-dark.png)
<!-- slide -->
![Desktop Apps List 1440x900 Dark — inline OOM crash detail, project filter tabs; notice containerless marketing-spa shows a "Shell" button and ":80", and worker-local shows a "Deploy" button that always fails](./m04-shots/11-desktop-apps-list-1440.png)
<!-- slide -->
![Desktop Delete Project Dialog 1440x900 — falsely promises "Databases stay running without interruption; only their project label changes" while the server actually tears down and reprovisions running databases](./m04-shots/12-desktop-delete-project-false-copy-1440.png)
<!-- slide -->
![Desktop DeployModal Step 2 1440x900 — pre-fills nginx:alpine (listens on :80) with Port 3000 (guaranteed health timeout), and the 3000 Port NumberInput is horizontally clipped to "300"](./m04-shots/13-desktop-deploy-modal-nginx-port-3000-1440.png)
<!-- slide -->
![Desktop Compose Detail 1440x900 — 10 horizontal tabs (Services, Deploys, Logs, Env, Domains, Local, Previews, Metrics, Shell, Settings) with Deploy/Restart/Stop actions](./m04-shots/14-desktop-compose-10-tabs-1440.png)
<!-- slide -->
![Desktop Compose Detail 960x640 minWidth — 10-tab strip overflows 835px inside 620px behind scrollbar-hide, slicing Metrics to its icon and completely hiding Shell and Settings](./m04-shots/15-desktop-compose-960x640-tab-overflow.png)
<!-- slide -->
![Desktop Idle App Metrics 1440x900 — shows both "Deploy" and "Start" side-by-side on a never-deployed app, and displays Memory Limit as "Unlimited" when server enforces a 512 MB default](./m04-shots/16-desktop-idle-app-deploy-start-and-unlimited-mem-1440.png)
<!-- slide -->
![Desktop Apps List 1440x900 Light — crisp warm-graphite light theme contrast across badges, borders, and row actions](./m04-shots/17-desktop-apps-list-1440-light.png)
````

---

## 3. What's Working Well (Preserve These)

1. **Fast, Safe Blue/Green Container Swaps & Volume-Aware Lifecycle**: [deploy.rs:869-1047](file:///home/xlr8/code/rig/crates/rig-server/src/deploy.rs#L869-L1047) starts the new container on an ephemeral port, waits for HTTP/TCP health checks (`Healthy after 0.2s` in live runs), swaps Caddy routes, and only then removes the previous container—automatically switching to stop-before-start for stateful apps with persistent volumes to avoid dual-writer corruption ([deploy.rs:875-895](file:///home/xlr8/code/rig/crates/rig-server/src/deploy.rs#L875-L895)).
2. **Actionable OOM & Crash Diagnostics**: Both Web ([apps/$appId/index.tsx:50-71](file:///home/xlr8/code/rig/web/src/routes/_app/apps/$appId/index.tsx#L50-L71)) and Desktop ([AppsView.tsx:1007-1055](file:///home/xlr8/code/rig/apps/desktop/src/components/AppsView.tsx#L1007-L1055)) surface `app.last_crash` (`reason`, `restarts`, `at`) prominently at the top of the view with direct recovery CTAs (`Open logs`, `Adjust limits`) rather than hiding failures inside log tabs (see `05-web-app-overview-crash-and-config-1440.png` and `11-desktop-apps-list-1440.png`).
3. **Zero-Config Build Auto-Detection & Multi-Engine Static Precompression**: [deploy.rs:1077-1114](file:///home/xlr8/code/rig/crates/rig-server/src/deploy.rs#L1077-L1114) and [railpack.rs:70-130](file:///home/xlr8/code/rig/crates/rig-server/src/railpack.rs#L70-L130) cleanly resolve `auto` builds (Compose → Dockerfile → Railpack with auto-download & SHA-256 verification), while [static_site.rs:108-180](file:///home/xlr8/code/rig/crates/rig-server/src/static_site.rs#L108-L180) pre-compresses static bundles in parallel into `.br`, `.zst`, and `.gz` and swaps releases atomically via relative symlinks.
4. **Hardened Webhook Verification & Branch Filtering**: [routes/hooks.rs:41-210](file:///home/xlr8/code/rig/crates/rig-server/src/routes/hooks.rs#L41-L210) verifies GitHub (`X-Hub-Signature-256`), GitLab (`X-Gitlab-Token`), and generic Bearer tokens using constant-time comparison, handles `ping` events cleanly (`200`), filters non-matching branches with clear skip messages, and invalidates old secrets immediately upon rotation (verified live in Test #15).
5. **Clean Concurrency & Deployment Queue Protection**: [routes/apps.rs:1505-1565](file:///home/xlr8/code/rig/crates/rig-server/src/routes/apps.rs#L1505-L1565) enforces one active deployment per app inside a database transaction (`409 Conflict` if `queued`/`building`/`deploying`), prevents deleting projects with in-flight deployments or busy databases ([routes/projects.rs:250-273](file:///home/xlr8/code/rig/crates/rig-server/src/routes/projects.rs#L250-L273)), and supports clean cancellation via `tokio_util::sync::CancellationToken` ([deploy.rs:51-95](file:///home/xlr8/code/rig/crates/rig-server/src/deploy.rs#L51-L95)).
6. **Clean MCP Lifecycle Design & Async Support**: [mcp/tools.rs:344-690](file:///home/xlr8/code/rig/crates/rig-cli/src/mcp/tools.rs#L344-L690) exposes 10 focused M04 tools (`list_projects`, `list_apps`, `get_app`, `deploy_app`, `start_app`, `restart_app`, `stop_app`, `rollback_app`, `list_deployments`, `cancel_deployment`), supports `wait: false` for non-blocking deploys/restarts, and returns structured JSON with exact deployment IDs (verified live in Test #16).
7. **Symmetric Build-Type Picker & Zero-HTTP Desktop Boundary**: Web's [new-app-dialog.tsx:206-254](file:///home/xlr8/code/rig/web/src/components/app/new-app-dialog.tsx#L206-L254) lays out its 5 build types in a balanced `1 + 2×2` grid with zero orphan cells (`04-web-new-app-dialog-build-types-1440.png`), and Desktop maintains zero direct `fetch()` calls across `apps/desktop/src/` while keeping strict Tauri CSP boundaries.

---

## 4. Issues Found

### P0 — Blockers

#### P0-1. Static / SPA (`build_type: "spa"`) Rollback & Restart Always Fail, and Static Builds Fail on Podman
- **Surfaces:** `Server`, `CLI`, `MCP`, `Web Dashboard`, `Rig Desktop`
- **Location:** [routes/apps.rs:1331-1357](file:///home/xlr8/code/rig/crates/rig-server/src/routes/apps.rs#L1331-L1357), [routes/apps.rs:1443-1469](file:///home/xlr8/code/rig/crates/rig-server/src/routes/apps.rs#L1443-L1469), [deploy.rs:1246-1279](file:///home/xlr8/code/rig/crates/rig-server/src/deploy.rs#L1246-L1279), [static_site.rs:74-90](file:///home/xlr8/code/rig/crates/rig-server/src/static_site.rs#L74-L90), [runtime/docker.rs:585-695](file:///home/xlr8/code/rig/crates/rig-server/src/runtime/docker.rs#L585-L695)
- **Live Proof:** Test #14 against a live `running` Static/SPA app (`marketing-spa`) with a `superseded` prior release:
  - `POST /api/v1/apps/{id}/restart` returned **`409 Conflict`**: `"marketing-spa has not been deployed yet. Deploy it first"`.
  - `POST /api/v1/deployments/{superseded_id}/rollback` returned **`422 Validation`**: `"only a deployment that was live before can be rolled back to"`.
- **User Impact:**
  1. `run_static_pipeline` ([deploy.rs:1272](file:///home/xlr8/code/rig/crates/rig-server/src/deploy.rs#L1272)) writes `static_dir` on `deployments` and leaves `image_ref = NULL`. Because `rollback` ([routes/apps.rs:1331-1343](file:///home/xlr8/code/rig/crates/rig-server/src/routes/apps.rs#L1331-L1343)) requires `target.image_ref.is_some()`, **rolling back any Static/SPA deployment is 100% broken**—even though [static_site.rs:74-90](file:///home/xlr8/code/rig/crates/rig-server/src/static_site.rs#L74-L90) already implements `rollback_static_release` (annotated `#[allow(dead_code)]`) for ~50ms atomic symlink swaps!
  2. `restart_app` ([routes/apps.rs:1443-1469](file:///home/xlr8/code/rig/crates/rig-server/src/routes/apps.rs#L1443-L1469)) similarly looks up `image_ref`, falsely telling users of a running SPA that it *"has not been deployed yet"*.
  3. `build_static_export` ([runtime/docker.rs:656-665](file:///home/xlr8/code/rig/crates/rig-server/src/runtime/docker.rs#L656-L665)) hardcodes `Command::new("docker").args(["buildx", "build", ...])` without checking `self.is_podman()`, causing every Static/SPA deploy on Podman hosts to fail immediately.
- **Recommended Fix:**
  1. Wire `rollback` for `BuildType::Spa` to check `target.static_dir.is_some()` and `target.status == Superseded`, invoke `static_site::rollback_static_release(&state.data_dir, &app.id, &target.id)`, sync Caddy, and record a completed `rollback` deployment row.
  2. In `restart_app`, handle `BuildType::Spa` by re-verifying `current` symlink + calling `proxy::sync(&state)` (or reject with a clear `"Static / SPA apps have no container to restart; Caddy serves them directly"` and hide `Restart` in Desktop/Web for SPA apps).
  3. In `build_static_export`, branch on `self.is_podman()` to invoke `podman build --output type=local,dest=...` (matching `build_image_from_dockerfile` in the same file).

#### P0-2. Docker Compose Rollback Queues a Doomed Single-Container Deploy That Fails with `400 invalid reference format`
- **Surfaces:** `Server`, `CLI`, `MCP`, `Web Dashboard`, `Rig Desktop`
- **Location:** [deploy.rs:744,1436](file:///home/xlr8/code/rig/crates/rig-server/src/deploy.rs#L744), [routes/apps.rs:1331-1357](file:///home/xlr8/code/rig/crates/rig-server/src/routes/apps.rs#L1331-L1357), [deployments.tsx:136](file:///home/xlr8/code/rig/web/src/routes/_app/apps/$appId/deployments.tsx#L136), [AppsView.tsx:1312](file:///home/xlr8/code/rig/apps/desktop/src/components/AppsView.tsx#L1312)
- **Live Proof:** Test #14 against `analytics-stack` (`build_type: "compose"`) with a `superseded` deployment: `POST /api/v1/deployments/{id}/rollback` returned **`202 Accepted`**, then failed with:  
  `"inspecting the image: Docker responded with status code 400: invalid reference format"` (also visible in `07-web-compose-services-1440.png` under *Recent deployments*).
- **User Impact:** `run_compose_pipeline` ([deploy.rs:1436](file:///home/xlr8/code/rig/crates/rig-server/src/deploy.rs#L1436)) writes a synthetic display string `"compose:docker-compose.yml (web)"` into `deployments.image_ref`. Because `image_ref` is `Some(...)`, both Web and Desktop show active **Rollback** buttons, and `POST /rollback` accepts the request and passes `preset.image_ref = Some("compose:...")` to `deploy::run`. At [deploy.rs:744](file:///home/xlr8/code/rig/crates/rig-server/src/deploy.rs#L744), `app.build_type == BuildType::Compose && preset.image_ref.is_none()` evaluates to **false**, sending the Compose app down the single-container path where Docker rejects `"compose:docker-compose.yml (web)"` as an invalid image reference.
- **Recommended Fix:**
  1. Either implement real Compose rollback (retain per-deployment staged snapshots or checkout `target.commit_sha` and run `run_compose_pipeline`), **or** explicitly reject `POST /rollback` for `BuildType::Compose` with `422` (`"Rollback is not supported for Docker Compose stacks; redeploy a specific branch/commit instead"`) and hide the Rollback button on Compose deployments in Web and Desktop.
  2. Never overload `deployments.image_ref` with synthetic non-image display strings when downstream lifecycle handlers treat `image_ref` as a pullable/inspectable Docker reference.

#### P0-3. Renaming an App via `PATCH /api/v1/apps/{id}` Allows Duplicate Names in the Same Project, Causing Unresolvable `409` Ambiguity
- **Surfaces:** `Server`, `CLI`, `MCP`, `Web Dashboard`, `Rig Desktop`
- **Location:** [0001_init.sql:114](file:///home/xlr8/code/rig/crates/rig-server/migrations/0001_init.sql#L114), [routes/apps.rs:682-695,891-1053](file:///home/xlr8/code/rig/crates/rig-server/src/routes/apps.rs#L891-L1053)
- **Live Proof:** Test #12 renamed `billing-api` to `edge-web` (same name as an existing app in `Production`):
  - `PATCH /api/v1/apps/{billing_id}` with `{"name":"edge-web"}` returned **`200 OK`**.
  - `GET /api/v1/apps/resolve?ref=Production/edge-web` then returned **`409 Conflict`**:  
    `"Production/edge-web matches several apps: Production/edge-web, Production/edge-web. Use project/app"`.
- **User Impact:** `apps` only enforces `UNIQUE (project_id, slug)` ([0001_init.sql:114](file:///home/xlr8/code/rig/crates/rig-server/migrations/0001_init.sql#L114)), and `update_app` keeps `slug` immutable while skipping any duplicate-name check (unlike `create_app` at [routes/apps.rs:682-695](file:///home/xlr8/code/rig/crates/rig-server/src/routes/apps.rs#L682-L695) and `update_project` at [routes/projects.rs:144-156](file:///home/xlr8/code/rig/crates/rig-server/src/routes/projects.rs#L144-L156)). Once two apps in one project share a name, CLI and MCP commands (`rig deploy Production/edge-web`, `rig logs`, `get_app`, etc.) fail permanently with a nonsensical message telling the user to `"Use project/app"` when they already did!
- **Recommended Fix:** Add a case-insensitive duplicate-name check inside `update_app` (`SELECT 1 FROM apps WHERE project_id = ? AND lower(name) = lower(?) AND id != ?`) returning `409 Conflict` (`"an app named '...' already exists in this project"`), matching `update_project`.

#### P0-4. Web Dashboard Cannot Cancel In-Progress Deployments, Restart Without Rebuilding, or Start Stopped `local` Apps
- **Surfaces:** `Web Dashboard`
- **Location:** [deployments.tsx:114-194](file:///home/xlr8/code/rig/web/src/routes/_app/apps/$appId/deployments.tsx#L114-L194), [apps/$appId.tsx:183-199](file:///home/xlr8/code/rig/web/src/routes/_app/apps/$appId.tsx#L183-L199), [deploy.rs:816](file:///home/xlr8/code/rig/crates/rig-server/src/deploy.rs#L816)
- **Live & Visual Proof:**
  - Screenshot `06-web-deployments-no-cancel-1440.png` and Playwright DOM check (`webDeploymentsCancelBtnCount: 0`) show a live `Building` deployment running for `11m 08s` with **no Cancel button** anywhere in the deployment row, detail header, or log toolbar.
  - Test #14 confirmed that `POST /api/v1/apps/{local_id}/deploy` on a `SourceKind::Local` app returns `202` and immediately fails with `"local apps are deployed from your workstation with \`rig up\`"`, whereas `POST /api/v1/apps/{local_id}/start` reuses the last uploaded image cleanly ([routes/apps.rs:1385-1396](file:///home/xlr8/code/rig/crates/rig-server/src/routes/apps.rs#L1385-L1396)).
- **User Impact:** Web-only operators cannot abort a stuck/runaway build without switching to CLI/Desktop/MCP; cannot restart an app to pick up new env vars without triggering a slow full rebuild; and after clicking `Stop` on a `rig up` local app, clicking the only available primary CTA (`Deploy`) **always fails** because Web never exposes `POST /start`.
- **Recommended Fix:**
  1. Add a **Cancel** button (`POST /api/v1/deployments/{id}/cancel`, developer+ only) on `queued`/`building`/`deploying` deployments in [deployments.tsx](file:///home/xlr8/code/rig/web/src/routes/_app/apps/$appId/deployments.tsx).
  2. In [apps/$appId.tsx:183-199](file:///home/xlr8/code/rig/web/src/routes/_app/apps/$appId.tsx#L183-L199), expose **Restart** (`POST /restart`) for running container apps and **Start** (`POST /start`) for stopped/failed apps with a prior image; for `SourceKind::Local` apps, replace `Deploy` with `Start` (when a prior image exists) or a hint referencing `rig up` / Rig Desktop.

---

### P1 — High UX Friction, Parity & Safety Defects

#### P1-1. Rig Desktop `AppsView` & `OverviewView` Have Zero Role-Based Access Control (RBAC)
- **Surfaces:** `Rig Desktop`
- **Location:** [AppsView.tsx:756-861,1091-1169,1284-1340,1837-2452,2518-2620](file:///home/xlr8/code/rig/apps/desktop/src/components/AppsView.tsx#L756-L861), [OverviewView.tsx:113-119](file:///home/xlr8/code/rig/apps/desktop/src/components/OverviewView.tsx#L113-L119)
- **User Impact:** Neither `AppsView` nor `OverviewView` reads `me.role` (even though `App.tsx:204-211` already fetches `activeMe`). A `viewer` sees active `Deploy App`, `New Project`, `Edit`, `Delete`, `Deploy`, `Start`, `Restart`, `Stop`, `Cancel`, `Rollback`, `Save Changes`, `Webhook`, and `Delete App` buttons—every single one fails with a raw `403` error toast when clicked. Similarly, `developer` users see Admin-only `Delete Project` and `Delete App` buttons. Contrast with Web Dashboard, which properly gates all mutation controls via `canDeploy` / `isAdmin` ([apps/$appId.tsx:177](file:///home/xlr8/code/rig/web/src/routes/_app/apps/$appId.tsx#L177), [projects/$projectId.tsx:119](file:///home/xlr8/code/rig/web/src/routes/_app/projects/$projectId.tsx#L119)).
- **Recommended Fix:** Pass `role: Role` (from `activeMe?.role`) into `OverviewView` and `AppsView`, compute `canDeploy = role !== 'viewer'` and `canAdmin = role === 'admin' || role === 'owner'`, and hide/disable unauthorized controls with a clear tooltip matching Web.

#### P1-2. Desktop `DeleteProjectDialog` Falsely Promises Zero Downtime When Moving Databases
- **Surfaces:** `Rig Desktop`
- **Location:** [ProjectDialogs.tsx:239-242](file:///home/xlr8/code/rig/apps/desktop/src/components/ProjectDialogs.tsx#L239-L242) vs [routes/projects.rs:297-320](file:///home/xlr8/code/rig/crates/rig-server/src/routes/projects.rs#L297-L320) and [project-dialogs.tsx:265](file:///home/xlr8/code/rig/web/src/components/app/project-dialogs.tsx#L265)
- **Visual Proof:** Screenshot `12-desktop-delete-project-false-copy-1440.png` clearly reads:  
  `"Move databases to another project — Databases stay running without interruption; only their project label changes."`
- **User Impact:** This statement is factually false and dangerous in production. When moving a running database, [routes/projects.rs:300-320](file:///home/xlr8/code/rig/crates/rig-server/src/routes/projects.rs#L300-L320) calls `databases::remove_containers(&state, &db_id)`, clears `container_id`/`host_port`, sets `status = 'creating'`, and re-provisions the database on the target project's Docker network—causing real connection drops and downtime. Web's dialog accurately warns `"Running databases restart on the new network."`
- **Recommended Fix:** Update [ProjectDialogs.tsx:240-241](file:///home/xlr8/code/rig/apps/desktop/src/components/ProjectDialogs.tsx#L240-L241) immediately to match Web: `"Running databases restart briefly to attach to the target project's network. Existing data and backups are preserved."`

#### P1-3. CLI `rig deployments ls` Prints 8-Char Short IDs That `show`, `logs`, and `cancel` Reject with `404`
- **Surfaces:** `CLI`
- **Location:** [commands/deployments.rs:112,133,168,183](file:///home/xlr8/code/rig/crates/rig-cli/src/commands/deployments.rs#L112) vs [ops/deployments.rs:68-74](file:///home/xlr8/code/rig/crates/rig-cli/src/ops/deployments.rs#L68-L74)
- **Live Proof:** Test #10:
  ```text
  $ rig deployments ls Production/edge-web
  ID        STATUS      TRIGGER  VERSION         CREATED
  75c9d493  running     api      caddy:2-alpine  just now
  54b59106  superseded  api      caddy:2-alpine  just now

  $ rig deployments show 75c9d493
  rig: deployment not found   (exit code 4)

  $ rig deployments logs 75c9d493
  rig: deployment not found   (exit code 4)
  ```
- **User Impact:** The single most common CLI workflow—running `rig deployments ls` and copy-pasting the displayed ID into `rig deployments show`, `rig deployments logs`, or `rig deployments cancel`—fails 100% of the time because `ls` truncates UUIDs to their last 8 characters (`short(&d.id)`), while `show`/`logs`/`cancel` pass the string verbatim to the server API expecting a 36-char UUIDv7. (By contrast, `rig rollback` resolves 4+ char prefix/suffix matches via `ops/deployments.rs:68-74`.)
- **Recommended Fix:** Either support suffix/prefix deployment ID resolution server-side in `load_deployment` (org-scoped, rejecting ambiguous matches with `409`), or resolve short IDs in `rig deployments {show,logs,cancel}` when an app context or `--app` is given (and add `--full-id` to `ls`).

#### P1-4. Desktop `DeployModal` Defaults `nginx:alpine` to Port `3000`, Clips the Port Input, Fails on Retry After Project Creation, and Has a Duplicate Dockerfile Field
- **Surfaces:** `Rig Desktop`
- **Location:** [DeployModal.tsx:164,187,267,509-516,774,1388,1667](file:///home/xlr8/code/rig/apps/desktop/src/components/DeployModal.tsx#L164)
- **Visual Proof:** Screenshot `13-desktop-deploy-modal-nginx-port-3000-1440.png` shows `Image: nginx:alpine` paired directly with `Port: 3000`, and the `3000` input value clipped horizontally to `300` (with the trailing `0` cut off by the `- / +` stepper buttons).
- **User Impact:**
  1. A first-time user testing Rig Desktop with the pre-filled `nginx:alpine` Docker image clicks `Create & Deploy` and hits a **90-second health-check timeout failure** because `nginx:alpine` listens on port `80`, not `3000`!
  2. The `Port` `NumberInput` is too narrow inside the 3-column `App Name | Project | Port` row, clipping 4- and 5-digit ports (`3000`, `8080`, `10000`) so users cannot read the port they typed.
  3. If the user selects `New project` (`projectId === '__new__'`) and `createProject` succeeds but `createApp` fails (e.g. validation error), `projectId` remains `'__new__'` ([DeployModal.tsx:509-516](file:///home/xlr8/code/rig/apps/desktop/src/components/DeployModal.tsx#L509-L516)); retrying immediately fails with `409` duplicate project name.
  4. When `buildType === 'dockerfile'` and the *Build & start command overrides* accordion is expanded, two separate `Dockerfile` path inputs render simultaneously ([DeployModal.tsx:1388](file:///home/xlr8/code/rig/apps/desktop/src/components/DeployModal.tsx#L1388) and [:1667](file:///home/xlr8/code/rig/apps/desktop/src/components/DeployModal.tsx#L1667)). `DeployModal` also omits `health_path` and Web's `"Deploy right after creating"` toggle.
- **Recommended Fix:**
  1. Default `port` to `80` when `image` is `nginx:*` / `caddy:*` / `httpd:*` (or auto-sync port when switching to Docker Image with default `nginx:alpine`), and widen the Port column or remove `- / +` steppers on the Port input (a plain numeric input is far better for arbitrary ports like `8080`).
  2. Immediately update `setProjectId(created.id)` after `createProject` succeeds so retries reuse the created project.
  3. Remove the duplicate `Dockerfile` input from the overrides accordion when `buildType === 'dockerfile'`, and add `health_path` + a `"Deploy immediately"` checkbox for parity with Web.

#### P1-5. Desktop App Detail Overflows Tab Budget (10 Tabs → `215px` Clipped at `960×640`) & Web Exceeds Tab Budget (8 Tabs)
- **Surfaces:** `Rig Desktop`, `Web Dashboard`
- **Location:** [AppsView.tsx:627-658](file:///home/xlr8/code/rig/apps/desktop/src/components/AppsView.tsx#L627-L658), [apps/$appId.tsx:46-55](file:///home/xlr8/code/rig/web/src/routes/_app/apps/$appId.tsx#L46-L55)
- **Live & Visual Proof:**
  - Screenshots `14-desktop-compose-10-tabs-1440.png` and `15-desktop-compose-960x640-tab-overflow.png`: A Compose + Git app renders **10 horizontal tabs** (`Services (3)`, `Deploys`, `Logs`, `Env`, `Domains`, `Local`, `Previews`, `Metrics`, `Shell`, `Settings`). At `960×640` (`tauri.conf.json` `minWidth`), DOM measurement shows `scrollerScrollWidth: 835px` inside `scrollerClientWidth: 620px` (**215px hidden** behind `scrollbar-hide`), slicing `Metrics` to its bare icon and making **`Shell` and `Settings` completely invisible** with no scroll cue or overflow menu.
  - Screenshot `05-web-app-overview-crash-and-config-1440.png` & `09-web-mobile-375-deployments.png`: Web renders **8 horizontal tabs** (`Overview`, `Deployments`, `Logs`, `Terminal`, `Environment`, `Domains`, `Previews`, `Settings`), clipping mid-word (`E`) on `375px` mobile.
- **User Impact:** Violates `app-ui-architecture` Gate 1 (`≤ 6–7` top-level tabs) and makes critical tabs (`Settings`, `Shell`, `Metrics`) undiscoverable at Rig Desktop's documented minimum window size (`960×640`).
- **Recommended Fix:** Consolidate related tabs to `≤ 6` (e.g., fold `Local` into `Deploys` or `Settings`, `Metrics` into `Overview`/`Services`, and `Previews` into `Deploys` as a sub-view/pill), and add either an explicit overflow `More ▾` menu or gradient edge fade + horizontal scroll buttons whenever a tab bar overflows.

#### P1-6. Persistent Volumes Cannot Be Edited in Web Settings or CLI `rig apps set`, and Server `PATCH` Silently Drops `build_env`, `runtime`, and `health_grace_secs`
- **Surfaces:** `Server`, `CLI`, `Web Dashboard`
- **Location:** [routes/apps.rs:884-1099](file:///home/xlr8/code/rig/crates/rig-server/src/routes/apps.rs#L884-L1099) vs [rig-api/src/lib.rs:814-818](file:///home/xlr8/code/rig/crates/rig-api/src/lib.rs#L814-L818), [apps/$appId/settings.tsx](file:///home/xlr8/code/rig/web/src/routes/_app/apps/$appId/settings.tsx), [commands/apps.rs:97-145](file:///home/xlr8/code/rig/crates/rig-cli/src/commands/apps.rs#L97-L145)
- **Live Proof:** Test #13 also confirmed `rig apps set Production/billing-api` with zero flags sends an empty `PATCH` and prints `"Updated Production/billing-api\nChanges apply on the next deploy"` (exit `0`).
- **User Impact:**
  1. `UpdateAppRequest` ([rig-api/src/lib.rs:814-818](file:///home/xlr8/code/rig/crates/rig-api/src/lib.rs#L814-L818)) exposes `build_env`, `runtime`, and `health_grace_secs` in the OpenAPI schema and typed Rust client, yet `update_app` ([routes/apps.rs:884-1099](file:///home/xlr8/code/rig/crates/rig-server/src/routes/apps.rs#L884-L1099)) **never reads or updates any of those three fields**—silently discarding API/SDK callers' updates while returning `200 OK`!
  2. Web Dashboard lets users configure Persistent Volumes during app creation ([new-app-dialog.tsx](file:///home/xlr8/code/rig/web/src/components/app/new-app-dialog.tsx)) and displays them on Overview, but **completely omits a Persistent Volumes editor in App Settings** (forcing Web users to recreate the app or switch to Desktop).
  3. CLI `rig apps set` omits `--volume`, `--output-dir`, `--no-spa`, and `--release-cmd` flags (all present in `rig apps create`), and silently succeeds on zero-flag invocations.
- **Recommended Fix:** Persist `build_env`, `runtime`, and `health_grace_secs` in `update_app`; add the Persistent Volumes editor to Web `apps/$appId/settings.tsx`; add the missing flags and an empty-update guard (`"pass at least one flag to update"`) to `rig apps set`.

#### P1-7. Desktop App Settings Validation, Dirty-State & Misleading `"Unlimited"` Memory Display
- **Surfaces:** `Rig Desktop`
- **Location:** [AppsView.tsx:527,1357,1890,1902-1904,2038-2040,2317](file:///home/xlr8/code/rig/apps/desktop/src/components/AppsView.tsx#L1357), [deploy.rs:672,914](file:///home/xlr8/code/rig/crates/rig-server/src/deploy.rs#L672)
- **Visual Proof:** Screenshot `16-desktop-idle-app-deploy-start-and-unlimited-mem-1440.png` shows `Memory Limit: Unlimited` for `billing-api` (where `memory_mb` is `null`), whereas Web (`05-web-app-overview-crash-and-config-1440.png`) accurately displays `512 MB (default)`.
- **User Impact:**
  1. Users think their container has unlimited RAM until it OOM-kills at **512 MB** (`DEFAULT_APP_MEMORY_MB` in [deploy.rs:672,914](file:///home/xlr8/code/rig/crates/rig-server/src/deploy.rs#L672)).
  2. Sending `git_branch: editGitBranch.trim() || undefined` ([AppsView.tsx:527](file:///home/xlr8/code/rig/apps/desktop/src/components/AppsView.tsx#L527)) makes it impossible to clear an explicit branch back to the repository's default branch.
  3. Resource inputs hardcode `min={64}` MB and `min={0.1} step={0.25}` CPU ([AppsView.tsx:1890,1902-1904](file:///home/xlr8/code/rig/apps/desktop/src/components/AppsView.tsx#L1890)), rejecting valid server values (`16 MB`, `0.01 CPU` / `10m`) and conflicting with Web (`min=0, step=any`).
  4. Selecting a GitHub branch via Combobox ([AppsView.tsx:2038-2040](file:///home/xlr8/code/rig/apps/desktop/src/components/AppsView.tsx#L2038-L2040)) forgets to call `setSettingsDirty(true)`, and `Save Changes` ([AppsView.tsx:2317](file:///home/xlr8/code/rig/apps/desktop/src/components/AppsView.tsx#L2317)) is never disabled when clean—clicking it accidentally silently pins `memory_mb: 512` (since the input initializes to `512`).
- **Recommended Fix:** Display `512 MB (default)` when `memory_mb == null`; send `""` (empty string) to clear `git_branch`; align memory/CPU `min`/`step` with server validation (`16` MB / `0.01` CPU, blank = server default); mark `settingsDirty = true` on branch select and disable `Save Changes` when `!settingsDirty`.

#### P1-8. Destructive Action Confirmation Gaps & Partial-Failure Data Loss Risks
- **Surfaces:** `Server`, `Web Dashboard`, `Rig Desktop`
- **Location:** [AppsView.tsx:2435-2445](file:///home/xlr8/code/rig/apps/desktop/src/components/AppsView.tsx#L2435-L2445), [project-dialogs.tsx:235-236](file:///home/xlr8/code/rig/web/src/components/app/project-dialogs.tsx#L235-L236), [apps/$appId/settings.tsx:564-578,633](file:///home/xlr8/code/rig/web/src/routes/_app/apps/$appId/settings.tsx#L564-L578), [routes/projects.rs:280-295](file:///home/xlr8/code/rig/crates/rig-server/src/routes/projects.rs#L280-L295), [deploy.rs:1380-1399](file:///home/xlr8/code/rig/crates/rig-server/src/deploy.rs#L1380-L1399)
- **User Impact:**
  1. **Desktop `Delete App`** ([AppsView.tsx:2435-2445](file:///home/xlr8/code/rig/apps/desktop/src/components/AppsView.tsx#L2435-L2445)) uses a one-click `ConfirmDialog` without requiring the user to type the app name (unlike Web [settings.tsx:564-577](file:///home/xlr8/code/rig/web/src/routes/_app/apps/$appId/settings.tsx#L564-L577)).
  2. **Web `Delete Project`** ([project-dialogs.tsx:235-236](file:///home/xlr8/code/rig/web/src/components/app/project-dialogs.tsx#L235-L236)) requires typing the project name only when `dbs.length > 0`, allowing one-click deletion of a project with production apps, volumes, and domains when it has 0 databases (Desktop properly requires typing the name whenever `app_count > 0`).
  3. **Web `DeleteAppDialog`** ([settings.tsx:578](file:///home/xlr8/code/rig/web/src/routes/_app/apps/$appId/settings.tsx#L578)) omits `e.preventDefault()` on confirm, closing the dialog immediately before the `DELETE` call completes or surfaces errors.
  4. **Web `Rotate secret`** ([settings.tsx:633](file:///home/xlr8/code/rig/web/src/routes/_app/apps/$appId/settings.tsx#L633)) rotates the live deploy webhook secret with zero confirmation, instantly breaking CI pipelines (Desktop and CLI both confirm first).
  5. **Server `delete_project`** ([routes/projects.rs:280-295](file:///home/xlr8/code/rig/crates/rig-server/src/routes/projects.rs#L280-L295)) removes each app's containers/volumes in a loop; if app #2 fails after app #1's data volumes were already destroyed, it still returns `"Nothing was deleted"`. It also omits `static_site::app_static_base` cleanup on disk (leaking static bundles unlike `delete_app` at [routes/apps.rs:1129-1132](file:///home/xlr8/code/rig/crates/rig-server/src/routes/apps.rs#L1129-L1132)) and calls `compose_down(..., false)` instead of `true`, leaving orphaned Compose volumes.
  6. **Server `run_compose_pipeline`** ([deploy.rs:1380-1399](file:///home/xlr8/code/rig/crates/rig-server/src/deploy.rs#L1380-L1399)) rotates `next_dir` into `live_dir` and **immediately deletes `backup_dir`** *before* `compose_up` and `wait_healthy` run—so a broken Compose deploy permanently wipes the previous healthy stack's staged directory and `.rig.env`.
- **Recommended Fix:** Require typing the resource name for all destructive app/project deletions with workloads on both Web and Desktop; add `e.preventDefault()` to Web `DeleteAppDialog`; add confirmation to Web `Rotate secret`; keep `backup_dir` in `run_compose_pipeline` until `wait_healthy` passes and restore it on error; clean up `static_site` dirs and Compose volumes in `delete_project` with accurate partial-failure reporting.

---

### P2 — Polish, Parity & Layout Details

1. **Desktop Header Action Redundancy & Containerless SPA Artifacts** ([AppsView.tsx:669-673,733,802-860,2678-2745](file:///home/xlr8/code/rig/apps/desktop/src/components/AppsView.tsx#L669-L673)):
   - Never-deployed `idle` apps show both `Deploy` and `Start` side-by-side (`16-desktop-idle-app-deploy-start-and-unlimited-mem-1440.png`).
   - `Restart` and `Stop` remain enabled while `status === 'deploying'` (guaranteed `409 Conflict`).
   - Containerless `Static / SPA` apps show `:80` in header/row metadata AND an active **`Shell` (`>_ Shell`) button** in the Apps list (`11-desktop-apps-list-1440.png`), while `worker-local` shows a `Deploy` button in the list row that always fails.
   - Empty Desktop Overview renders three `Deploy App` buttons simultaneously (sidebar, header, empty state).
2. **Blank Source Display for `SourceKind::Local` Apps on Web & CLI** ([projects/$projectId.tsx:431-435](file:///home/xlr8/code/rig/web/src/routes/_app/projects/$projectId.tsx#L431-L435), [apps/$appId.tsx:153](file:///home/xlr8/code/rig/web/src/routes/_app/apps/$appId.tsx#L153), [commands/apps.rs:366-370](file:///home/xlr8/code/rig/crates/rig-cli/src/commands/apps.rs#L366-L370)): Because both `image` and `git_url` are `null`, Web renders an icon followed by blank space (`03-web-project-detail-1440.png`, `worker-local`) and CLI prints an empty `SOURCE` cell. Display `"Local upload (rig up)"` instead.
3. **Web `Configuration` & `Stack Configuration` Orphan Grid Cells + Wrapping Timestamps** ([apps/$appId/index.tsx:162-168,178,637](file:///home/xlr8/code/rig/web/src/routes/_app/apps/$appId/index.tsx#L178)): `lg:grid-cols-4` renders 11 facts on single-container Git apps (1 orphan cell, `05-web-app-overview-crash-and-config-1440.png`) and 9 facts on Compose apps (3 orphan cells, `07-web-compose-services-1440.png`), and `w-20` on `Recent deployments` timestamps forces `"11 minutes ago"` / `"30 minutes ago"` to wrap awkwardly onto two lines. Use `lg:grid-cols-3` (3×3 = 9 exact for Compose) or vertical divided rows, and widen `<time>` to `w-28 whitespace-nowrap`.
4. **Mixed Instant vs Deferred `Switch` Controls Inside Forms** ([new-app-dialog.tsx:283,401](file:///home/xlr8/code/rig/web/src/components/app/new-app-dialog.tsx#L283), [apps/$appId/settings.tsx:358](file:///home/xlr8/code/rig/web/src/routes/_app/apps/$appId/settings.tsx#L358), [DeployModal.tsx:1019](file:///home/xlr8/code/rig/apps/desktop/src/components/DeployModal.tsx#L1019)): `SPA fallback routing` uses a toggle `Switch` inside a `Save changes`-submitted panel directly above the instant-apply `Deploy on push` `Switch` (`08-web-app-settings-dark-1440.png`). Use `Checkbox` for form-submitted booleans so `Switch` exclusively signifies instant mutation.
5. **Hardcoded `https://` Domain Links in Web App Header & Endpoints** ([apps/$appId.tsx:164](file:///home/xlr8/code/rig/web/src/routes/_app/apps/$appId.tsx#L164), [apps/$appId/index.tsx:93](file:///home/xlr8/code/rig/web/src/routes/_app/apps/$appId/index.tsx#L93)): Links always prepend `https://`, breaking `tls_mode: "off"` or non-443 domains (unlike Compose routes at [apps/$appId/index.tsx:547](file:///home/xlr8/code/rig/web/src/routes/_app/apps/$appId/index.tsx#L547) and Desktop's `domainToUrl`).
6. **Project Description Length Mismatch Across Surfaces**: Server allows `500` chars ([routes/projects.rs:68,139](file:///home/xlr8/code/rig/crates/rig-server/src/routes/projects.rs#L68)), Web caps `maxLength={200}` ([project-dialogs.tsx:70,141](file:///home/xlr8/code/rig/web/src/components/app/project-dialogs.tsx#L70)), and Desktop caps `maxLength={240}` ([ProjectDialogs.tsx:104](file:///home/xlr8/code/rig/apps/desktop/src/components/ProjectDialogs.tsx#L104)). Align all three to `500`.
7. **Preview App Count Inflation on Web Projects Views** ([projects/index.tsx:69](file:///home/xlr8/code/rig/web/src/routes/_app/projects/index.tsx#L69), [projects/$projectId.tsx:125](file:///home/xlr8/code/rig/web/src/routes/_app/projects/$projectId.tsx#L125)): Web counts and renders PR preview apps (`parent_app_id != null`) in project totals, diverging from server `project.app_count` and Desktop `OverviewView`/`AppsView` (which filter `!a.parent_app_id`).
8. **Unvalidated `build_env` Keys & Multi-Line `build_cmd` Interpolated into `Dockerfile.static`** ([routes/apps.rs:771,813](file:///home/xlr8/code/rig/crates/rig-server/src/routes/apps.rs#L771), [runtime/docker.rs:644-648](file:///home/xlr8/code/rig/crates/rig-server/src/runtime/docker.rs#L644-L648)): `build_env` keys and `build_cmd` are interpolated directly into `ARG {k}\nENV {k}=${k}` and `RUN {build_cmd}` without rejecting newlines or invalid env-var identifiers. Validate keys against `^[A-Za-z_][A-Za-z0-9_]*$` and reject `\n`/`\r` in `build_cmd`.
9. **Web Mobile Log Header Truncation & Tab Fade** ([deployments.tsx](file:///home/xlr8/code/rig/web/src/routes/_app/apps/$appId/deployments.tsx)): At `375×812` (`09-web-mobile-375-deployments.png`), `"Building"` truncates to `"B..."` next to the log filter input; move the filter input onto its own row below `<sm` and add a subtle right-edge fade mask on overflowing tab strips.
10. **Minor CLI & Form Parity Polish**: `release_cmd` and `start_cmd` are hidden for `dockerfile`/`image` apps in Web/Desktop forms even though [deploy.rs:845](file:///home/xlr8/code/rig/crates/rig-server/src/deploy.rs#L845) executes `release_cmd` for all container apps; `rig apps show` omits `build_cmd`/`start_cmd`/`release_cmd`; `rig projects rm` prompts for confirmation before validating `--databases move` without `--move-to` and omits database loss warnings from the prompt; Web Danger zone says *"its container"* even for containerless Static/SPA apps (`08-web-app-settings-dark-1440.png`).

---

## 5. Cross-Surface Parity Matrix

| Capability / Workflow | Server API | CLI (`rig`) | MCP (`rig mcp`) | Web Dashboard | Rig Desktop |
| --- | :---: | :---: | :---: | :---: | :---: |
| **Projects CRUD (list/create/rename/delete)** | ✅ Full | ✅ Full | ⚠️ Read (`list_projects`); mutations via `rig_apply_config` *(intentional)* | ✅ Full *(P1-8: 1-click delete with apps)* | ✅ Full *(P1-2: false DB move copy)* |
| **App Creation (Image / Git / Local)** | ✅ Full | ✅ Full (`apps create` + `up`) | ⚠️ Via `rig_apply_config` *(intentional)* | ✅ Full *(5 build types + volumes)* | ⚠️ `P1-4`: `nginx:alpine`→`:3000`, no `health_path`, no create-only |
| **App Settings Edit & Persistent Volumes** | ⚠️ `P1-6`: drops `build_env`/`runtime`/`health_grace_secs`; `P0-3`: dup rename | ⚠️ `P1-6`: missing `--volume`/`--output-dir`/`--no-spa`/`--release-cmd` | ⚠️ Via `rig_apply_config` *(intentional)* | ⚠️ `P1-6`: no Persistent Volumes editor | ⚠️ `P1-7`: `min=64MB`, can't clear branch, dirty-state bugs |
| **Deploy / Start / Restart / Stop** | ⚠️ `P0-1`: SPA restart `409` | ✅ All 4 (`deploy`, `start`, `restart`, `stop`) | ✅ All 4 (`wait: false` supported) | ❌ `P0-4`: missing `Start` (breaks `local`) & `Restart` | ⚠️ `P2-1`: idle shows `Deploy`+`Start`; `Restart`/`Stop` enabled while deploying |
| **Cancel In-Progress Deployment** | ✅ `POST /deployments/{id}/cancel` | ⚠️ `P1-3`: rejects short ID from `ls` | ✅ `cancel_deployment` | ❌ `P0-4`: no Cancel UI anywhere | ✅ Cancel button works |
| **Rollback Deployment** | ❌ `P0-1` (SPA `422`), `P0-2` (Compose fails `400`) | ✅ Image/Git/Dockerfile; inherits `P0-1`/`P0-2` | ✅ `rollback_app`; inherits `P0-1`/`P0-2` | ⚠️ Inherits `P0-1`/`P0-2` | ⚠️ Inherits `P0-1`/`P0-2` |
| **Deployment History & Live Build Logs** | ✅ REST + SSE | ⚠️ `P1-3`: `show`/`logs` reject short ID | ⚠️ `list_deployments` only (no `get_deployment` or build logs tool) | ✅ Split view + live SSE filter/copy | ✅ Split view + live streaming |
| **5 Build Pipelines (Auto / Dockerfile / Railpack / SPA / Compose)** | ⚠️ `P0-1`: SPA breaks on Podman; `P1-8`: Compose clobbers `live_dir` | ✅ Full | ✅ Via `deploy_app` | ✅ All 5 selectable | ✅ All 5 selectable |
| **Compose Services (list / start / stop / restart / file)** | ✅ Full | ✅ `apps compose` | ❌ Missing compose service tools | ✅ Full (`Services` tab + viewer) | ✅ Full (`Services` tab + viewer) |
| **Deploy Webhooks (view / rotate / trigger)** | ✅ HMAC-SHA256 + branch filter | ✅ `rig webhook show/rotate` | ➖ *(intentional)* | ⚠️ `P1-8`: Rotate has no confirmation | ✅ Show + confirm Rotate |
| **Role-Based UI Gating (`viewer`/`developer`/`admin`)** | ✅ Enforced (`403`) | ✅ Server-enforced | ✅ Policy + token RBAC | ✅ Properly gated (`canDeploy`/`isAdmin`) | ❌ `P1-1`: zero `me.role` gating |

---

## 6. Top 5 Fixes for Maximum UX Impact

1. **Fix Static/SPA & Compose Lifecycle Pipelines (`P0-1`, `P0-2`, `P1-8`)**: Wire up the already-written `static_site::rollback_static_release` in `POST /rollback`, handle `BuildType::Spa` cleanly in `restart_app` and `build_static_export` (Podman support), prevent Compose rollbacks from falling into the single-container Docker image path (either implement snapshot/commit rollback or explicitly return `422` + hide the Rollback button), and preserve Compose `backup_dir` until `wait_healthy` succeeds.
2. **Close Critical Web Dashboard Lifecycle & Settings Gaps (`P0-4`, `P1-6`, `P1-8`)**: Add **Cancel** for in-progress deployments in `deployments.tsx`, expose **Restart** and **Start** (fixing stopped `local` apps) in `$appId.tsx`, add the Persistent Volumes editor to `settings.tsx`, add confirmation on `Rotate secret` + `e.preventDefault()` on `DeleteAppDialog`, and require typing the project name whenever deleting a project that owns apps.
3. **Fix Desktop `AppsView` RBAC, `DeployModal` First-Run Trap & `960×640` Tab Overflow (`P1-1`, `P1-2`, `P1-4`, `P1-5`, `P1-7`)**: Gate Desktop mutations on `activeMe.role`; fix the dangerous false *"without interruption"* database-move copy in `ProjectDialogs.tsx`; default `nginx:alpine` to port `80` and widen the clipped Port input in `DeployModal.tsx`; collapse Desktop's 10 app-detail tabs to `≤ 6` (or add an overflow menu) so `Shell`/`Settings` are never lost at `960×640`; and replace `"Unlimited"` memory display with `"512 MB (default)"`.
4. **Fix Server Rename Integrity & Dropped `PATCH` Fields (`P0-3`, `P1-6`, `P2-8`)**: Enforce case-insensitive per-project app name uniqueness in `PATCH /api/v1/apps/{id}`, persist `build_env`, `runtime`, and `health_grace_secs` in `update_app`, and validate `build_env` keys / single-line `build_cmd` before generating `Dockerfile.static`.
5. **Fix CLI Short-ID Resolution & `rig apps set` Completeness (`P1-3`, `P1-6`)**: Allow `rig deployments show/logs/cancel` (or server `load_deployment`) to resolve the 8-char IDs printed by `rig deployments ls`, add `--volume`/`--output-dir`/`--no-spa`/`--release-cmd` to `rig apps set`, and reject zero-flag `rig apps set` calls instead of printing a false success message.
