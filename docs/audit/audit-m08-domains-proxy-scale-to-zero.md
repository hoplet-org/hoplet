# Module M08 Audit Report — Domains, Reverse Proxy (Caddy), TLS & Scale-to-Zero

**Scope:** `crates/rig-server/src/{proxy,activator,watch,access,compose,metrics,spec_service,error}.rs`, `crates/rig-server/src/runtime/docker.rs`, `crates/rig-server/src/routes/{mod,apps,system,previews}.rs`, `crates/rig-server/migrations/0010_domain_access.sql` & `0019_compose_domains_and_routing.sql`, `crates/rig-api/src/lib.rs`, `crates/rig-client/src/lib.rs`, `crates/rig-cli/src/commands/{domains,open,apps,mod}.rs`, `crates/rig-cli/src/mcp/tools.rs` (`list_domains`, `add_domain`, `remove_domain`), `web/src/routes/_app/{index,projects/$projectId,apps/$appId,apps/$appId/domains,apps/$appId/settings}.tsx`, `packages/ui/src/{app/page,components/table,components/dialog}.tsx`, `apps/desktop/src/components/{AppsView,TopologyView,OverviewView,CommandPalette}.tsx`, `apps/desktop/src/App.tsx`, `apps/desktop/src/lib/format.ts`.  
**Mode:** Audit & report only (zero project source files modified; multi-agent execution via GPT-6.2 Sol High + Gemini 4 Hydrogen High, independently validated by Gemini 4 Neon High).

---

## 1. Summary Scorecard

| Dimension | Score (1–5) | Verdict |
| --- | :---: | --- |
| **Happy-Path Ergonomics** | **3.0 / 5** | Clean happy-path domain attach (Compose service picker + detected port chips, rewrite preview, one-click `.ts.net` helper on Web). Held back by completely missing scale-to-zero controls on Web/CLI, Desktop `Container Port` snap-back mid-typing, and wrong `https://` URL opens for plain-HTTP, custom-port, or subpath domains. |
| **Error, Empty & Recovery States** | **2.0 / 5** | Empty states and domain list error-recovery (`19-web-domain-list-recovery-light.png`) work cleanly, **but** Caddy `/load` sync failures are silently swallowed behind `201`/`204` + `proxy_ready: true`, selecting `Loopback only` in Web crashes with HTTP `500`, invalid hostnames show toast-only (no inline `FieldError`), and `WAKING_HTML` loops every `2s` forever on wake failure. |
| **Cross-Surface Parity** | **2.0 / 5** | Severe fragmentation: `sleep_after_secs` exists only on Desktop/API/`rig.toml` (absent from Web and CLI); `Loopback only` (`access = local`) exists only on Web (and crashes with 500); MCP `add_domain` lacks 5 Compose/path parameters; Desktop and Web disagree on TLS/Access terminology and `.ts.net` quick-fill; `TopologyView` vs `AppsView` disagree on Compose sleep support. |
| **Safety & Scope Boundaries** | **2.0 / 5** | Strong container-bridge CIDR exclusion in Caddy (`proxy.rs:259-264`) and Web Viewer RBAC (`10-web-domains-viewer-light.png`), undermined by `/__rig/wake/{app_id}` acting as an unauthenticated SSRF/CIDR bypass under `public` dashboard access (while returning `403` to public sleeping apps under `lan`/`tailscale`), `rig.toml` able to hijack `dashboard_domain`, and Desktop `TopologyView` leaking editable sleep/memory/wake controls to Viewers (`18`/`20`). |
| **Latency & Feedback** | **2.0 / 5** | Single-flight wake has a `Notify::notified()` missed-wakeup 30s hang; `published_port` stalls `proxy::sync` 3s sequentially per unpublished domain; `watch.rs` marks sleeping apps `failed` after ~30s; `last_request_at` freezes after first wake, `app.slept` SSE is missing, and Desktop `detailQuery` doesn't invalidate on `app.woke`. |
| **UI Layout, Copy & A11y** | **2.0 / 5** | Crash watcher breaks scale-to-zero within 30s; first-request wake drops `Host` & path rewrites; `stop_app` leaves `sleeping = 1`; non-preset sleep timeouts render as `"Never sleep"` on actively sleeping apps; mobile Web (`375×812`) hard-clips Target/TLS/Remove controls (`08`) and overflows the Add Domain modal (`23`); nonexistent and non-Compose `service_name`s are accepted and silently omitted from Caddy. |
| **Overall UX Heuristic Score** | **4.3 / 10** | **High-risk band** — solid single-document Caddy reconciliation and Compose UI ergonomics, dragged down by **5 P0 correctness/security blockers** (`watch.rs` killing sleeping apps, `/__rig/wake` 403 + SSRF bypass, swallowed Caddy `/load` errors, unvalidated `rig.toml` domain hijack, and broken first-request wake forwarding) and **12 P1** defects. |

---

## 2. Live Verification & Test Execution Log

| Check | Command / Action | Result |
| --- | --- | --- |
| Frontend typecheck & Desktop bundle | `pnpm --dir web exec tsc --noEmit` & `pnpm --dir apps/desktop build` (`tsc -b && vite build`) | **PASS** (exit `0` on both; 3,110 Desktop modules built cleanly) |
| Server & CLI prebuilt unit/integration tests | `rig_server` `proxy::tests` (8/8), `access::tests` (4/4), `watch::tests` (6/6); `rig-cli` `phase2` `apps_lifecycle_domains_deploy_attach_and_pagination` (1/1) | **PASS** (19/19 passed) |
| Live ephemeral `rig-server` (`127.0.0.1:17481` & `127.0.0.1:17482` + mock Caddy `:17483`) | Exercised REST domain CRUD, `rig domains`, `rig open`, live `rig mcp` stdio JSON-RPC (`list_domains`, `add_domain`, `remove_domain`), RBAC (`owner`/`developer`/`viewer`), unreachable & 400-returning Caddy `/load`, `dashboard_access=lan` vs `/__rig/wake`, `rig.toml` `dashboard_domain` hijack, IPv4+`auto`, port collisions, nonexistent/non-Compose `service_name`, `access=local` SQLite `500`, and crash-watcher marking sleeping container `failed` | **Executed** — reproduced all 5 P0 blockers and verified generated Caddy JSON payloads directly |
| Playwright visual layout & interaction audit | Headless Chromium across live Web (`1440×900` Light/Dark, `375×812` Mobile, Viewer RBAC, Compose selector, Add error, Loopback 500, Waking page) and compiled Desktop bundle (`1440×900` Light/Dark, `960×640` Narrow, Domains tab, Topology idle controls, Viewer 403) | **Executed** — 23 screenshots captured under `./m08-shots/` (13 highest-signal verified captures embedded below) |
| Ephemeral cleanup | Killed ephemeral `rig-server` processes and Docker audit fixtures, deleted `/tmp/rig-audit-m08-*`, verified ports `17481`/`17482` closed | **PASS** (zero leftover audit containers, processes, or temp dirs) |

### Live Screenshots Captured

````carousel
![Web Domains Empty State 1440x900 Light — clean empty state with single primary Add domain CTA](./m08-shots/01-web-domains-empty-light.png)
<!-- slide -->
![Web Domains Populated 1440x900 Light — clear rewrite pills, plus proves non-Compose Audit Standard accepted service_name=api (api:9000), mixed TLS on m08.example.test, and header link omitting :18443/docs](./m08-shots/02-web-domains-populated-light.png)
<!-- slide -->
![P1-11: Web Add Domain Validation Error 1440x900 Light — invalid host surfaces only in a transient bottom-right toast with no inline FieldError on the Host input](./m08-shots/03-web-add-domain-error-light.png)
<!-- slide -->
![P1-7: Web Compose Domains Dark 1440x900 — accepts nonexistent no-such-service:8080 and renders it identically to valid routes while Caddy silently drops it](./m08-shots/05-web-compose-domains-dark.png)
<!-- slide -->
![Strength: Web Compose Service Selector 1440x900 Dark — inline detected ports (web :8080) and clickable port chips](./m08-shots/06-web-compose-service-selector-dark.png)
<!-- slide -->
![P1-2: Web Domains Mobile 375x812 — Panel overflow-hidden hard-clips Target, TLS, and Remove (trash) controls off-screen with no horizontal scroll](./m08-shots/08-web-domains-mobile-375.png)
<!-- slide -->
![P1-2: Web Add Domain Tailscale Mobile 375x812 — expanding Tailscale/Advanced pushes both dialog header/close and Cancel/Add domain footer outside the viewport with no scroll area](./m08-shots/23-web-tailscale-advanced-mobile-375.png)
<!-- slide -->
![P1-1: Web Loopback-Only Access HTTP 500 1440x900 Light — choosing Reachable by: Loopback only (local) crashes with HTTP 500 due to SQLite domains CHECK constraint](./m08-shots/21-web-loopback-access-error-light.png)
<!-- slide -->
![Desktop AppsView Domains Tab 1440x900 Light — clean inline form and actions, raw "TLS: off · Access: public" enum labels, and non-Compose api:9000 badge](./m08-shots/12-desktop-domains-populated-light.png)
<!-- slide -->
![P1-5 & P1-9: Desktop Topology Idle Controls 1440x900 Dark — Audit Failure simultaneously shows "• sleeping (Wake)" AND "Idle sleep: Never sleep"; Audit Compose exposes half-wired Idle sleep selector](./m08-shots/15-desktop-idle-topology-dark.png)
<!-- slide -->
![P1-3: Desktop Topology Viewer RBAC Bug 1440x900 Dark — Audit Viewer sees active Memory slider, Idle sleep dropdown, and Wake button](./m08-shots/18-desktop-viewer-idle-controls-dark.png)
<!-- slide -->
![P1-3: Desktop Topology Viewer 403 Error 1440x900 Dark — clicking After 5m idle as Viewer fails with red toast "Error: your role does not allow this action"](./m08-shots/20-desktop-viewer-idle-denied-dark.png)
<!-- slide -->
![P1-10: Live Browser Waking Page 1440x900 Dark — /__rig/wake/{app_id} WAKING_HTML card with clean visuals but infinite 2s meta-refresh loop on failure](./m08-shots/22-browser-waking-retry-page.png)
````

---

## 3. What's Working Well (Preserve These)

1. **Single-Document Declarative Caddy Reconciliation & Path Specificity Sorting**: [proxy.rs:137-206](file:///home/xlr8/code/rig/crates/rig-server/src/proxy.rs#L137-L206) and [proxy.rs:219-227](file:///home/xlr8/code/rig/crates/rig-server/src/proxy.rs#L219-L227) rebuild the complete Caddy JSON document from SQLite on every `POST /load`, sort longer path prefixes before `/` on shared hosts, chain `strip_path` before `internal_path` rewrites, and auto-repair Caddy after proxy restarts via `proxy::supervisor` ([proxy.rs:813-831](file:///home/xlr8/code/rig/crates/rig-server/src/proxy.rs#L813-L831)).
2. **Container-Bridge CIDR Exclusion on `lan` / `tailscale` Routes**: [access.rs:164-273](file:///home/xlr8/code/rig/crates/rig-server/src/access.rs#L164-L273) and [proxy.rs:259-269](file:///home/xlr8/code/rig/crates/rig-server/src/proxy.rs#L259-L269) exclude active `docker*`/`br-*`/`podman*`/`cni*` subnets from `remote_ip` matchers so compromised containers cannot spoof trusted RFC1918 LAN clients through host Caddy.
3. **Compose Service-Aware Domain Picker & Live Rewrite Preview**: Both Web ([domains.tsx:363-477,497-505](file:///home/xlr8/code/rig/web/src/routes/_app/apps/$appId/domains.tsx#L363-L477)) and Desktop ([AppsView.tsx:1622-1729,1777-1785](file:///home/xlr8/code/rig/apps/desktop/src/components/AppsView.tsx#L1622-L1729)) surface detected Compose service ports as one-click chips and show a live path-rewrite preview (`06-web-compose-service-selector-dark.png`).
4. **Web One-Click Tailscale MagicDNS Helper & Clean Viewer RBAC**: Web's `AddDomainForm` queries `/api/v1/network` and offers a one-click `Use <tailnet>.ts.net` button that fills host, `tls=tailscale`, `access=tailscale`, and opens the listener port field ([domains.tsx:309-320,426-437](file:///home/xlr8/code/rig/web/src/routes/_app/apps/$appId/domains.tsx#L309-L320)); Web also cleanly hides domain write controls from Viewers (`10-web-domains-viewer-light.png`) and provides retryable `ErrorState` recovery (`19-web-domain-list-recovery-light.png`).
5. **Zero-DB-Write Access-Log Idle Tracking & Static Zero-RAM Serving**: Caddy streams JSON access logs over an ephemeral loopback TCP socket (`soft_start: true`, [proxy.rs:390-404](file:///home/xlr8/code/rig/crates/rig-server/src/proxy.rs#L390-L404), [activator.rs:89-127](file:///home/xlr8/code/rig/crates/rig-server/src/activator.rs#L89-L127)) keeping SQLite write-free on HTTP hits, while static/SPA apps serve directly from Caddy `file_server` with precompression and immutable asset headers ([proxy.rs:443-520](file:///home/xlr8/code/rig/crates/rig-server/src/proxy.rs#L443-L520)).
6. **Loopback-Only On-Demand TLS Ask Gate**: [routes/previews.rs:112-124](file:///home/xlr8/code/rig/crates/rig-server/src/routes/previews.rs#L112-L124) restricts `/api/v1/internal/tls/ask` to direct loopback peers and validates active preview hostnames before ACME issuance.

---

## 4. Issues Found

### P0 — Blockers

#### P0-1. Crash Watcher Marks Intentionally Sleeping Apps `failed`, Fires False `AppDown` Alerts, and Strips Their Caddy Wake Route
- **Surfaces:** `Server` (propagates to `Web`, `Desktop`, `CLI`, Alerts, Caddy)
- **Location:** [watch.rs:83-88,165,185-211](file:///home/xlr8/code/rig/crates/rig-server/src/watch.rs#L83-L88), [activator.rs:188-203](file:///home/xlr8/code/rig/crates/rig-server/src/activator.rs#L188-L203), [proxy.rs:620](file:///home/xlr8/code/rig/crates/rig-server/src/proxy.rs#L620)
- **Live Proof:** After `activator::sweep_once` stops an idle container and sets `sleeping = 1` (leaving `status = 'running'`), `watch::check` queries `WHERE a.status = 'running' AND d.container_id IS NOT NULL` **without** `AND a.sleeping = 0`. Two 15s ticks (~30s later) observe `ContainerState::Exited(_)`, trigger `Verdict::Failed`, set `status = 'failed'`, fire `AlertEvent::AppDown`, and cause the next `proxy::sync` (`WHERE a.status = 'running'`) to remove the app's `/__rig/wake/{app_id}` route completely.
- **User Impact:** Scale-to-zero breaks in production within ~30 seconds of sleeping — every sleeping app is falsely flagged crashed, pages operators, and stops waking on incoming traffic.
- **Recommended Fix:** Add `AND a.sleeping = 0` to both the `SELECT` ([watch.rs:87](file:///home/xlr8/code/rig/crates/rig-server/src/watch.rs#L87)) and the `UPDATE` guards ([watch.rs:165,191](file:///home/xlr8/code/rig/crates/rig-server/src/watch.rs#L191)), clear `down.remove(&id)` on sleep, and add a regression test in `watch::tests`.

#### P0-2. `/__rig/wake/{app_id}` Breaks Public Sleeping Apps Under `lan`/`tailscale` Dashboard Access AND Allows Unauthenticated SSRF / Domain-Access Bypass Under `public` Access
- **Surfaces:** `Server` (Caddy + Axum)
- **Location:** [routes/mod.rs:167-175,193-196](file:///home/xlr8/code/rig/crates/rig-server/src/routes/mod.rs#L167-L175), [access.rs:364-389](file:///home/xlr8/code/rig/crates/rig-server/src/access.rs#L364-L389), [activator.rs:235-266,368-470](file:///home/xlr8/code/rig/crates/rig-server/src/activator.rs#L235-L266), [proxy.rs:521-535](file:///home/xlr8/code/rig/crates/rig-server/src/proxy.rs#L521-L535)
- **Live Proof:**
  1. **Availability failure:** Set `dashboard_access = lan`, then sent `GET /__rig/wake/{aid}` with `X-Forwarded-For: 198.51.100.42` (as Caddy sends for a public sleeping app): returned **`403 Forbidden`** (`"This Rig server only answers on the local network."`) because `access::guard` only exempts `/api/v1/hooks/` ([access.rs:366](file:///home/xlr8/code/rig/crates/rig-server/src/access.rs#L366)).
  2. **Security bypass:** Under `dashboard_access = public`, `/__rig/wake/{app_id}/{*rest}` performs **zero** loopback/origin check and `wake_app_inner` ([activator.rs:241](file:///home/xlr8/code/rig/crates/rig-server/src/activator.rs#L241)) never requires `a.sleeping = 1`. Any unauthenticated internet client knowing `app_id` can call `https://<dashboard>/__rig/wake/{app_id}/...` to proxy arbitrary HTTP requests directly to **any** app's internal `127.0.0.1:<host_port>` — bypassing Caddy's `lan`/`tailscale` CIDR firewall and even reaching internal apps with zero attached domains.
- **User Impact:** Locking the dashboard to LAN/Tailscale breaks all public scale-to-zero apps; leaving the dashboard public exposes every private app on the server to unauthenticated direct proxying.
- **Recommended Fix:** Exempt `/__rig/wake/` from `access::guard` **only** when both `peer.ip().is_loopback()` AND a per-boot random internal header (`X-Rig-Wake-Secret`, injected by Caddy's `WakeActivator` handler and stripped/rejected on external dashboard routes) match; also require `a.sleeping = 1` (or an active in-flight wake) inside `handle_wake_proxy`.

#### P0-3. Caddy `/load` Sync Failures Are Silently Swallowed While Domain APIs Return `201`/`204` and `proxy_ready` Reports `true`
- **Surfaces:** `Server`, `CLI`, `MCP`, `Web`, `Desktop`
- **Location:** [routes/apps.rs:430-434,2696,2757](file:///home/xlr8/code/rig/crates/rig-server/src/routes/apps.rs#L430-L434), [proxy.rs:130-160](file:///home/xlr8/code/rig/crates/rig-server/src/proxy.rs#L130-L160), [metrics.rs:157-162](file:///home/xlr8/code/rig/crates/rig-server/src/metrics.rs#L157-L162), [routes/system.rs:152](file:///home/xlr8/code/rig/crates/rig-server/src/routes/system.rs#L152)
- **Live Proof:** With Caddy unreachable (`127.0.0.1:17481`) or returning `HTTP 400 {"error":"bad caddy config"}` on `POST /load` (`127.0.0.1:17483`), `POST/DELETE /api/v1/apps/{id}/domains` returned `201 Created` / `204 No Content`, and `GET /api/v1/system` continued reporting `proxy_ready: true` because `ready()` only checks `GET /config/`.
- **User Impact:** A single rejected route freezes Caddy updates for **every** app on the server while every UI shows green `"Caddy serving"` and reports domain edits as successful.
- **Recommended Fix:** Track `last_sync_ok`, `last_sync_error`, and `last_sync_at` in `AppState`, expose them in `SystemInfo` (and surface an alert banner in Web/Desktop Domains & Network views), and return a sync warning or roll back on Caddy `4xx` config rejection.

#### P0-4. `rig.toml` Apply Bypasses Domain Validation, Can Hijack `dashboard_domain`, and Silently Drops Conflicts
- **Surfaces:** `Server`, `CLI` (`rig apply`), `MCP` (`rig_apply_config`), `Desktop` (`TopologyView`)
- **Location:** [spec_service.rs:1200-1230](file:///home/xlr8/code/rig/crates/rig-server/src/spec_service.rs#L1200-L1230)
- **Live Proof:** Configured `dashboard_domain = dash.example.com`, then planned and applied a `rig.toml` with `domains = ["dash.example.com"]` on service `web`: `POST /spec/plan` reported 0 validation errors, `POST /spec/apply` returned `200 {"status":"applied"}`, and `dash.example.com` was attached to `web`! Additionally, `INSERT OR IGNORE` silently drops conflicts with other apps, hardcodes `tls_mode='auto', access='public'`, and deletes by `(app_id, host)` (wiping multi-path/custom-port variants).
- **User Impact:** Applying `rig.toml` can hijack the Rig dashboard hostname, silently lose domain assignments on conflict, or destroy custom TLS/access/path domain config.
- **Recommended Fix:** Run every `svc.domains` entry through shared `validate_host` + `check_domain` + uniqueness checks during both `plan` and `apply` (replacing `INSERT OR IGNORE` with checked inserts), and preserve non-host domain attributes unless explicitly declared.

#### P0-5. First-Request Wake Proxying Drops `Host`, Path Rewrites (`strip_path`/`internal_path`), Compose Targets, and >2 MB Bodies
- **Surfaces:** `Server` (Caddy + Activator)
- **Location:** [proxy.rs:521-535,692-709](file:///home/xlr8/code/rig/crates/rig-server/src/proxy.rs#L521-L535), [activator.rs:235-285,423-470](file:///home/xlr8/code/rig/crates/rig-server/src/activator.rs#L235-L285), [routes/mod.rs:190](file:///home/xlr8/code/rig/crates/rig-server/src/routes/mod.rs#L190)
- **Live Proof:** `RouteTarget::WakeActivator` omits `prepend_path_rewrites` ([proxy.rs:521-535](file:///home/xlr8/code/rig/crates/rig-server/src/proxy.rs#L521-L535)); `handle_wake_proxy` strips `header::HOST` ([activator.rs:449](file:///home/xlr8/code/rig/crates/rig-server/src/activator.rs#L449)) so upstream sees `Host: 127.0.0.1:<port>`; `wake_app_inner` always forwards to primary `deployments.host_port` (ignoring custom `container_port`/`service_name`); and [routes/mod.rs:190](file:///home/xlr8/code/rig/crates/rig-server/src/routes/mod.rs#L190) applies a 2 MB `RequestBodyLimitLayer` above `/__rig/wake`, silently truncating `activator.rs:437`'s 10 MB body limit.
- **User Impact:** The initial cold-start request fails on frameworks checking `Host` (Django `ALLOWED_HOSTS`, Next.js/Rails, OAuth), returns `404` on `strip_path`/`internal_path` routes, breaks WebSocket upgrades, and returns `413` on 2–10 MB payloads.
- **Recommended Fix:** Apply `prepend_path_rewrites` before rewriting to `/__rig/wake/{app_id}` in Caddy, preserve the incoming `Host` header when forwarding, resolve per-domain target ports, and mount `/__rig/wake` outside the 2 MB JSON API body limit.

---

### P1 — High UX Friction

#### P1-1. Web `"Loopback only"` (`access = "local"`) Domain Option Crashes With `HTTP 500` Due to SQLite `CHECK` Constraint
- **Surfaces:** `Server`, `Web`, `CLI`, `MCP`, `Desktop`
- **Location:** [0010_domain_access.sql:17](file:///home/xlr8/code/rig/crates/rig-server/migrations/0010_domain_access.sql#L17), [0019_compose_domains_and_routing.sql:1-12](file:///home/xlr8/code/rig/crates/rig-server/migrations/0019_compose_domains_and_routing.sql#L1-L12), [routes/apps.rs:2660-2695](file:///home/xlr8/code/rig/crates/rig-server/src/routes/apps.rs#L2660-L2695), [domains.tsx:60-68](file:///home/xlr8/code/rig/web/src/routes/_app/apps/$appId/domains.tsx#L60-L68), [AppsView.tsx:1750-1753](file:///home/xlr8/code/rig/apps/desktop/src/components/AppsView.tsx#L1750-L1753), [commands/domains.rs:40-44](file:///home/xlr8/code/rig/crates/rig-cli/src/commands/domains.rs#L40-L44), [mcp/tools.rs:989-997](file:///home/xlr8/code/rig/crates/rig-cli/src/mcp/tools.rs#L989-L997)
- **Live Proof:** Screenshot `21-web-loopback-access-error-light.png` — choosing `Reachable by: Loopback only` (`local`) in Web fails with opaque `HTTP 500 ("Something went wrong on the server")` because SQLite's `CHECK (access IN ('public','lan','tailscale'))` rejects `'local'`. Meanwhile Desktop, CLI, and MCP omit `local` entirely.
- **User Impact:** A first-class option in Web's Add Domain form always crashes with a 500 error.
- **Recommended Fix:** Add a migration widening `domains.access` `CHECK` to `('public','lan','tailscale','local')` (matching `access.rs:50,57` `LOCAL_RANGES`) and expose `local` consistently across Desktop, CLI, and MCP — or reject `local` with `422` and remove it from Web if loopback-only app domains are intentionally unsupported.

#### P1-2. Web Mobile (`375×812`) Hard-Clips Domains Table Controls AND Overflows Add Domain Modal With No Scroll
- **Surfaces:** `Web`, `@rig/ui`
- **Location:** [page.tsx:59](file:///home/xlr8/code/rig/packages/ui/src/app/page.tsx#L59), [table.tsx:328](file:///home/xlr8/code/rig/packages/ui/src/components/table.tsx#L328), [domains.tsx:143-221,257](file:///home/xlr8/code/rig/web/src/routes/_app/apps/$appId/domains.tsx#L143-L221), [dialog.tsx:281-292](file:///home/xlr8/code/rig/packages/ui/src/components/dialog.tsx#L281-L292)
- **Live Proof:** Screenshots `08-web-domains-mobile-375.png` (Target, TLS, and Remove trash button completely clipped by `Panel`'s `overflow-hidden` with no scroll) and `23-web-tailscale-advanced-mobile-375.png` (expanding Tailscale/Advanced pushes both header/`×` and `Cancel`/`Add domain` footer outside the viewport with no scroll container because `DialogContent` omits `max-h-[90dvh] overflow-y-auto`).
- **User Impact:** Mobile/narrow-viewport users cannot view TLS/target status, cannot delete any domain, and cannot submit a Tailscale/advanced domain form.
- **Recommended Fix:** Wrap `<Table>` in `overflow-x-auto` (or render stacked mobile cards below `sm:`) in [domains.tsx:143-221](file:///home/xlr8/code/rig/web/src/routes/_app/apps/$appId/domains.tsx#L143-L221), and add `max-h-[90dvh] overflow-y-auto` to `DialogContent` in [dialog.tsx:281-292](file:///home/xlr8/code/rig/packages/ui/src/components/dialog.tsx#L281-L292).

#### P1-3. Desktop `TopologyView` Leaks Editable Idle Sleep, Memory Slider, and Wake Controls to Viewers
- **Surfaces:** `Desktop`
- **Location:** [App.tsx:1143-1157](file:///home/xlr8/code/rig/apps/desktop/src/App.tsx#L1143-L1157), [TopologyView.tsx:59-67,893-1006](file:///home/xlr8/code/rig/apps/desktop/src/components/TopologyView.tsx#L59-L67)
- **Live Proof:** Screenshots `18-desktop-viewer-idle-controls-dark.png` & `20-desktop-viewer-idle-denied-dark.png` — signed in as `Audit Viewer`, `TopologyView` renders editable Memory slider, `Idle sleep` dropdown, and `Wake` button, failing with red toast `Error: your role does not allow this action` (`403`) on click.
- **User Impact:** Viewers encounter active write controls that fail with `403`, violating Rig's RBAC UI contract (contrast with `AppsView` Domains tab and Web `10-web-domains-viewer-light.png`).
- **Recommended Fix:** Pass `role={activeMe?.role}` into `TopologyView` from `App.tsx:1143`, compute `canDeploy`, and hide/disable Wake, Memory slider, and Idle sleep selector for Viewers.

#### P1-4. Scale-to-Zero Idle Sleep Configuration Absent From Web UI, CLI, and MCP
- **Surfaces:** `Web`, `CLI`, `MCP`
- **Location:** [settings.tsx:135-450](file:///home/xlr8/code/rig/web/src/routes/_app/apps/$appId/settings.tsx#L135-L450), [commands/apps.rs:100-170](file:///home/xlr8/code/rig/crates/rig-cli/src/commands/apps.rs#L100-L170), [commands/mod.rs:37-120](file:///home/xlr8/code/rig/crates/rig-cli/src/commands/mod.rs#L37-L120), [mcp/tools.rs](file:///home/xlr8/code/rig/crates/rig-cli/src/mcp/tools.rs)
- **Live Proof:** Web App Settings has zero `sleep_after_secs` controls (despite Web rendering a `Wake` button on sleeping apps); CLI has no `rig apps set --sleep-after` flag and no `rig wake <app>` command; MCP has no `wake_app` tool.
- **User Impact:** Web-only and CLI-only users cannot configure or disable idle sleep without manually writing `rig.toml` or opening Rig Desktop.
- **Recommended Fix:** Add the Idle Sleep selector to Web `AppSettings`, add `--sleep-after <duration|off>` to `rig apps create|set` plus `rig wake <app>`, and expose `wake_app` in MCP.

#### P1-5. Desktop Sleep Selector Silently Displays `"Never sleep"` for `600s` (All PR Previews) & Non-Preset Timeouts
- **Surfaces:** `Desktop`
- **Location:** [AppsView.tsx:146-152,2471-2474](file:///home/xlr8/code/rig/apps/desktop/src/components/AppsView.tsx#L2471-L2474), [TopologyView.tsx:69-75,975-978](file:///home/xlr8/code/rig/apps/desktop/src/components/TopologyView.tsx#L975-L978), [previews.rs:19](file:///home/xlr8/code/rig/crates/rig-server/src/previews.rs#L19)
- **Live Proof:** Screenshots `15-desktop-idle-topology-dark.png` & `18-desktop-viewer-idle-controls-dark.png` — `Audit Failure` simultaneously shows `• sleeping [Wake]` AND `Idle sleep: Never sleep` because `SLEEP_OPTIONS` only contains `{0, 300, 900, 1800, 3600}` (missing PR previews' `600s` default and any custom `rig.toml` duration), falling back to `'0'`.
- **User Impact:** Operators see contradictory `"Never sleep"` on actively sleeping apps and PR previews, and saving Settings silently resets custom timeouts to `0`.
- **Recommended Fix:** Include `600` (`After 10m idle`) in `SLEEP_OPTIONS` and dynamically inject a formatted custom option whenever `sleep_after_secs` is non-zero and not in the preset list.

#### P1-6. Incomplete Sleeping State UX Across Web Lists/Header AND `stop_app` Leaves `sleeping = 1`
- **Surfaces:** `Server`, `Web`, `Desktop`
- **Location:** [web/.../index.tsx:163-181](file:///home/xlr8/code/rig/web/src/routes/_app/index.tsx#L163-L181), [$projectId.tsx:431-465](file:///home/xlr8/code/rig/web/src/routes/_app/projects/$projectId.tsx#L431-L465), [$appId.tsx:163-165,213-238](file:///home/xlr8/code/rig/web/src/routes/_app/apps/$appId.tsx#L213-L238), [routes/apps.rs:1893](file:///home/xlr8/code/rig/crates/rig-server/src/routes/apps.rs#L1893)
- **Live Proof:** Web Overview and Project rows render `APP_STATUS[app.status]` (`Running`) ignoring `app.sleeping`; `$appId.tsx` renders `Wake`, `Restart`, and `Stop` simultaneously. Additionally, `stop_app` ([routes/apps.rs:1893](file:///home/xlr8/code/rig/crates/rig-server/src/routes/apps.rs#L1893)) sets `status = 'stopped', current_deployment_id = NULL` **without** resetting `sleeping = 0` — stopping a sleeping app leaves it displaying `"Sleeping"` with a broken `Wake` button (`app has no active deployment to wake`) on both Web and Desktop.
- **User Impact:** Conflicting status indicators across views and broken `"Sleeping"` apps after manual `Stop`.
- **Recommended Fix:** Reset `sleeping = 0` in `stop_app` ([routes/apps.rs:1893](file:///home/xlr8/code/rig/crates/rig-server/src/routes/apps.rs#L1893)), show `Sleeping` (`tone="idle"`) in Web Overview & Project rows, and hide `Restart` while `app.sleeping` is true in `$appId.tsx`.

#### P1-7. Incomplete Domain Validation Accepts IPv4+`auto`, Server/Caddy Port Collisions, Nonexistent Compose Services, and `service_name` on Non-Compose Apps
- **Surfaces:** `Server`, `Web`, `Desktop`, `CLI`
- **Location:** [routes/apps.rs:261-277,2633-2645,2703-2738](file:///home/xlr8/code/rig/crates/rig-server/src/routes/apps.rs#L2633-L2645), [proxy.rs:716-759](file:///home/xlr8/code/rig/crates/rig-server/src/proxy.rs#L716-L759)
- **Live Proof:** Screenshots `05-web-compose-domains-dark.png` & `14-desktop-compose-domains-dark.png` (`no-such-service:8080`) and `02-web-domains-populated-light.png` & `12-desktop-domains-populated-light.png` (`ignored-target.m08.example.test → api:9000` on non-Compose `Audit Standard`) — both return `201 Created`, render as active routes in Web/Desktop, and are silently omitted by [proxy.rs:756-759](file:///home/xlr8/code/rig/crates/rig-server/src/proxy.rs#L756-L759). `add_domain` also accepts `host: "192.168.1.50", tls_mode: "auto"` and `port == 7460` (`listen_port`) / `2019` (Caddy admin).
- **User Impact:** Broken domains appear healthy while silently dropping traffic or crashing Caddy listener binds / Let's Encrypt issuance.
- **Recommended Fix:** Reject `service_name` on non-Compose apps, validate `service_name` against staged Compose services when deployed (or show an `Unmatched service` warning pill), reject IPv4 literals with `TlsMode::Auto`, and reject `state.config.listen_port` and Caddy's admin port in `check_domain`.

#### P1-8. Shared-Host Multi-Path/Multi-Port Domains Collide in Caddy TLS Policies and 1:1 `host_map` Idle Tracking
- **Surfaces:** `Server` (Caddy + Activator)
- **Location:** [proxy.rs:328-360,627,662,781](file:///home/xlr8/code/rig/crates/rig-server/src/proxy.rs#L328-L360), [activator.rs:41,54-70,116-124](file:///home/xlr8/code/rig/crates/rig-server/src/activator.rs#L54-L70)
- **Live Proof:** `proxy.rs:328-360` emits `tls.automation.policies` keyed only by hostname (ignoring port/path; e.g., `m08.example.test/api` `auto` + `/plain` `off` in `02-web-domains-populated-light.png`, or mixed `internal`/`auto` across ports on one hostname, conflict in Caddy). Meanwhile `host_map` maps `host -> app_id` 1:1 and `access_log_listener` ignores `request.uri`, so only the last-inserted app on a shared host receives idle-reset hits.
- **User Impact:** Sharing a hostname across multiple apps/paths can break TLS policy or put actively used sibling apps to sleep.
- **Recommended Fix:** Forbid conflicting non-`off` TLS policies on the same hostname in `check_domain`, and store `host -> Vec<(path_prefix, app_id)>` sorted longest-prefix-first in `IdleTracker`, matching `request.uri` from Caddy's access log.

#### P1-9. Compose Scale-to-Zero Is Half-Wired Across Server & Desktop
- **Surfaces:** `Server`, `Desktop`
- **Location:** [activator.rs:148,188-196](file:///home/xlr8/code/rig/crates/rig-server/src/activator.rs#L148-L196), [TopologyView.tsx:919-1006](file:///home/xlr8/code/rig/apps/desktop/src/components/TopologyView.tsx#L919-L1006), [AppsView.tsx:2461](file:///home/xlr8/code/rig/apps/desktop/src/components/AppsView.tsx#L2461)
- **Live Proof:** Screenshots `13`/`15`/`18` show `Idle sleep` exposed on `Audit Compose` in `TopologyView` while `AppsView.tsx:2461` hides it. `sweep_once` only stops `deployments.container_id` (the primary container), leaving sidecar Redis/worker containers running and breaking secondary service routes when sleeping.
- **User Impact:** Enabling sleep on Compose stacks from Topology stops only half the stack and breaks multi-service wake routing.
- **Recommended Fix:** Either implement full-stack `compose stop`/`start` in `activator.rs` OR explicitly exclude `build_type = 'compose'` in `sweep_once`, `update_app`, `spec_service`, and `TopologyView` (matching `AppsView`).

#### P1-10. Wake Activator Reliability & Sync Latency: Infinite `2s` Browser Refresh, Missed-Wakeup 30s Hang, and 3s/Domain `published_port` Stall
- **Surfaces:** `Server` (Activator, Proxy, Docker Runtime)
- **Location:** [activator.rs:210-233,326-349,384-408](file:///home/xlr8/code/rig/crates/rig-server/src/activator.rs#L210-L233), [docker.rs:400-436](file:///home/xlr8/code/rig/crates/rig-server/src/runtime/docker.rs#L400-L436), [proxy.rs:725](file:///home/xlr8/code/rig/crates/rig-server/src/proxy.rs#L725)
- **Live Proof:** Screenshot `22-browser-waking-retry-page.png` (`<meta http-equiv="refresh" content="2" />` loops indefinitely if container start fails and turns `POST` requests into `GET`); `activator.rs:219-222` drops the `waking` lock before registering `notify.notified()`, causing concurrent followers to miss wakeups and hang for `WAKE_TIMEOUT` (30s); `docker.rs:402-434` loops `20 × 150ms = 3.0s` per unpublished port sequentially inside `proxy::sync`.
- **User Impact:** Concurrent requests during wake can stall 30s, broken wakes spin browsers forever, and adding Compose domains lags 3+ seconds per route.
- **Recommended Fix:** Use `tokio::sync::watch` (or register `notified()` before releasing the lock), add a single-attempt `published_port_once` for `proxy::sync`, and replace blind `<meta refresh>` with a bounded JS status poll + error/retry screen after 30s.

#### P1-11. Domain Form Ergonomics: Desktop `Container Port` Snaps Back Mid-Typing, TLS/Access Leak Across App Switches, and No Inline `FieldError`
- **Surfaces:** `Desktop`, `Web`
- **Location:** [AppsView.tsx:199-200,302-335,476-511](file:///home/xlr8/code/rig/apps/desktop/src/components/AppsView.tsx#L302-L335), [domains.tsx:322-330,411-438](file:///home/xlr8/code/rig/web/src/routes/_app/apps/$appId/domains.tsx#L322-L330)
- **Live Proof:** In Desktop `AppsView`, backspacing `Container Port` to empty triggers `useEffect` (`!newDomainContainerPort`) and snaps it back to `selectedApp.port`; switching apps resets 8 fields but omits `newDomainTls` and `newDomainAccess`; neither Desktop nor Web (`03-web-add-domain-error-light.png`) shows an inline `<FieldError>` on the Host input (toast only).
- **User Impact:** Typing a custom container port fights backspace, switching apps accidentally carries over `off`/`lan`/`tailscale`, and transient error toasts disappear while editing.
- **Recommended Fix:** Hydrate `newDomainContainerPort` only on `selectedAppId`/Compose-service change (remove `newDomainContainerPort` from `useEffect` deps), reset `newDomainTls`/`newDomainAccess` on app switch, and add persistent inline `<FieldError>` on Host/Port/Path across both surfaces.

#### P1-12. Desktop & CLI Open Wrong URLs (`https://` Hardcoded, Port & Path Dropped)
- **Surfaces:** `Desktop`, `CLI`, `Web` (header label)
- **Location:** [open.rs:29-30](file:///home/xlr8/code/rig/crates/rig-cli/src/commands/open.rs#L29-L30), [format.ts:70-76](file:///home/xlr8/code/rig/apps/desktop/src/lib/format.ts#L70-L76), [AppsView.tsx:708-710,2938-2939](file:///home/xlr8/code/rig/apps/desktop/src/components/AppsView.tsx#L708-L710), [OverviewView.tsx:352-353](file:///home/xlr8/code/rig/apps/desktop/src/components/OverviewView.tsx#L352-L353), [CommandPalette.tsx:254](file:///home/xlr8/code/rig/apps/desktop/src/components/CommandPalette.tsx#L254), [$appId.tsx:131,205](file:///home/xlr8/code/rig/web/src/routes/_app/apps/$appId.tsx#L131)
- **Live Proof:** Attached `http://plain.lan:8080/api` (`tls_mode: off, port: 8080, path: /api`) — `rig open web --print` printed `https://plain.lan` (wrong scheme, missing `:8080/api`); Desktop `AppsView` list, `OverviewView`, and `CommandPalette` call `domainToUrl(primaryDomain)` with no `tls_mode`/`port`/`path`; `AppsView` header drops `path`; Web header text (`02-web-domains-populated-light.png`) omits `:18443/docs` (though its `href` is right).
- **User Impact:** Opening plain-HTTP, custom-port, or subpath apps from Desktop lists/Command Palette or `rig open` lands on TLS errors or `404`.
- **Recommended Fix:** Have `rig open` query `list_domains` (or embed structured primary domain metadata on `App`), extend `domainToUrl` to include `path`, and display `:port` + `path` in header link labels.

---

### P2 — Polish & Parity

#### P2-1. MCP `add_domain` Missing 5 Routing Params; MCP `remove_domain` & CLI `rig domains rm` Ambiguous on Shared Hosts
- **Surfaces:** `MCP`, `CLI`
- **Location:** [mcp/tools.rs:252-296,1133-1168](file:///home/xlr8/code/rig/crates/rig-cli/src/mcp/tools.rs#L252-L296), [commands/domains.rs:196-204](file:///home/xlr8/code/rig/crates/rig-cli/src/commands/domains.rs#L196-L204)
- **Live Proof:** Live `tools/list` returned only `['access', 'app', 'host', 'port', 'tls_mode']` (missing `path`, `strip_path`, `internal_path`, `container_port`, `service_name`); `rig domains rm web plain.lan --yes` silently deleted `/api` when both `/api` and `/v2` shared `plain.lan`.
- **Recommended Fix:** Add the 5 routing parameters to MCP `add_domain`, and error with matching domain IDs (or support `--port`/`--path`) when removing by hostname matches >1 row.

#### P2-2. Compose Post-Deploy Non-Primary Domain Fallback to Bridge IP Breaks on Rootless Podman
- **Surfaces:** `Server`, `Web`, `Desktop`
- **Location:** [compose.rs:538-577](file:///home/xlr8/code/rig/crates/rig-server/src/compose.rs#L538-L577), [proxy.rs:724-755](file:///home/xlr8/code/rig/crates/rig-server/src/proxy.rs#L724-L755), [docker.rs:438-450](file:///home/xlr8/code/rig/crates/rig-server/src/runtime/docker.rs#L438-L450)
- **User Impact:** Secondary Compose domains added post-deploy fall back to `container_bridge_ip()`, which host Caddy cannot reach under rootless Podman (`pasta`/`slirp4netns`) until manually redeployed.
- **Recommended Fix:** Return/display a clear `"Redeploy stack to bind loopback port"` notice whenever a non-primary Compose route lacks a published loopback port.

#### P2-3. Tailscale Options Ungated When Tailscale Is Unavailable; Desktop Lacks `.ts.net` Auto-Fill Helper
- **Surfaces:** `Web`, `Desktop`
- **Location:** [domains.tsx:529](file:///home/xlr8/code/rig/web/src/routes/_app/apps/$appId/domains.tsx#L529), [AppsView.tsx:1743,1752](file:///home/xlr8/code/rig/apps/desktop/src/components/AppsView.tsx#L1743)
- **Recommended Fix:** Disable/annotate Tailscale TLS & Access options when `/api/v1/network` reports Tailscale unavailable, and bring Web's one-click `Use <tailnet>.ts.net` helper to Desktop `AppsView`.

#### P2-4. Static/SPA Apps Display Irrelevant `Container port` Input and `:80` Target Badge
- **Surfaces:** `Web`, `Desktop`
- **Location:** [domains.tsx:158,190,440-455](file:///home/xlr8/code/rig/web/src/routes/_app/apps/$appId/domains.tsx#L158-L190), [AppsView.tsx:1689-1702,1841-1865](file:///home/xlr8/code/rig/apps/desktop/src/components/AppsView.tsx#L1689-L1702)
- **Recommended Fix:** Hide `Container port` when `isSpa` is true and render `Static (Caddy)` instead of `:80` in the Target column.

#### P2-5. Scale-to-Zero Freshness Gaps: Stale `last_request_at`, Missing `app.slept` SSE, and Desktop `detailQuery` Not Invalidated on `app.woke`
- **Surfaces:** `Server`, `Desktop`
- **Location:** [activator.rs:47-52,192-204,301-309](file:///home/xlr8/code/rig/crates/rig-server/src/activator.rs#L192-L204), [App.tsx:244-290](file:///home/xlr8/code/rig/apps/desktop/src/App.tsx#L244-L290)
- **Recommended Fix:** Flush dirty `last_request_at` timestamps (instead of `COALESCE(last_request_at, ?)`), publish `app.slept` on `EventBus` in `sweep_once`, and invalidate `['desktop', serverId, 'app', event.app_id]` in Desktop `App.tsx`.

#### P2-6. Copy & Visual Polish Consistency
- **Surfaces:** `Web`, `Desktop`
- **Location:** [domains.tsx:117-121,657-663](file:///home/xlr8/code/rig/web/src/routes/_app/apps/$appId/domains.tsx#L117-L121), [AppsView.tsx:1874,2468](file:///home/xlr8/code/rig/apps/desktop/src/components/AppsView.tsx#L1874), [TopologyView.tsx:904](file:///home/xlr8/code/rig/apps/desktop/src/components/TopologyView.tsx#L904)
- **User Impact:** Desktop renders raw enum strings (`TLS: off · Access: public`) instead of Web's human labels (`Private CA`, `Local network`, `Anyone`), says `"Automatically pause container"` when Rig stops containers, toasts `"Waking …"` after wake finishes, Web `RemoveDomainDialog` omits a `<Spinner>` while deleting, and Web's Domains panel has a redundant subtitle.
- **Recommended Fix:** Share TLS/Access human labels in `@rig/ui`, change `"pause"` → `"stop"` and `"Waking"` → `"Woke"`, add `<Spinner>` to `RemoveDomainDialog`, and trim redundant prose.

---

## 5. Cross-Surface Parity Matrix

| Capability | Server API | CLI (`rig`) | MCP (`rig mcp`) | Web Dashboard | Rig Desktop | Gap Classification |
| --- | :---: | :---: | :---: | :---: | :---: | --- |
| **List domains (incl. path/port/service)** | Yes | Yes (`domains ls`) | Yes (`list_domains`) | Yes *(clipped on mobile)* | Yes *(raw enum labels)* | Parity (UI bugs) |
| **Add domain (`host`, `tls`, `access`, `port`)** | Yes | Yes (`domains add`) | Yes (`add_domain`) | Yes *(overflows mobile modal)* | Yes *(port snap-back / state leak)* | Parity (UI bugs) |
| **Advanced routing (`path`, `strip_path`, `internal_path`, `container_port`, `service_name`)** | Yes | Yes | **Missing** (5 params omitted) | Yes | Yes | **Accidental** MCP gap |
| **`access = local` (`Loopback only`)** | **Broken (`500` CHECK)** | **Missing** | **Missing** | Exposed (**hits 500**) | **Missing** | **Accidental** schema & parity bug |
| **Safe removal on shared host** | Yes (by `domain_id`) | Ambiguous (first match) | Ambiguous (first match) | Yes (by row ID) | Yes (by row ID) | **Accidental** CLI/MCP hazard |
| **Tailscale `.ts.net` one-click helper** | Yes (`/api/v1/network`) | N/A | N/A | Yes | **Missing** | **Accidental** Desktop gap |
| **Open app URL with exact scheme/port/path** | `Domain` metadata | **Broken** (`https://` hardcoded) | N/A *(stdio agent)* | Correct `href` *(label drops port/path)* | Row: Yes; List/Overview/⌘K: **Broken** | **Accidental** bug |
| **Configure `sleep_after_secs` (Idle Sleep)** | Yes (`PATCH /apps`, `rig.toml`) | **Missing** (`apps set` lacks flag) | Via `rig_plan_config` only | **Missing** | Yes *(hides non-preset as `Never sleep`; Compose mismatch)* | **Accidental** parity gap |
| **Manual Wake (`POST /apps/{id}/wake`)** | Yes | **Missing** (`rig wake`) | **Missing** (`wake_app`) | Yes (App header) | Yes (App header + Topology) | **Accidental** CLI/MCP gap |
| **Sleeping status badge across views** | Yes (`app.sleeping`) | Partial (`apps show`) | Yes (`get_app` JSON) | Header only (**Overview/Projects say Running**) | Yes *(Topology leaks to Viewers)* | **Accidental** parity gap |
| **Caddy `/load` sync error visibility** | **Swallowed** (`proxy_ready` masks `/load`) | **Missing** | **Missing** | **Missing** | **Missing** | **Accidental P0** visibility gap |

---

## 6. Top 5 Fixes for Maximum UX Impact

1. **Fix Scale-to-Zero Core Correctness & Security (`P0-1`, `P0-2`, `P0-5`, `P1-6`)**: Add `AND a.sleeping = 0` to `watch.rs` and reset `sleeping = 0` in `stop_app`; authenticate `/__rig/wake/{app_id}` via loopback + per-boot Caddy secret header while exempting it from `access::guard` and requiring `a.sleeping = 1`; preserve `Host`, `strip_path`/`internal_path`, and >2 MB bodies on the first waking request.
2. **Surface Caddy `/load` Sync Failures & Enforce Domain Validation (`P0-3`, `P0-4`, `P1-7`)**: Track and expose real Caddy sync status (`last_sync_ok`/`last_sync_error`) instead of masking errors behind `201`/`proxy_ready: true`; route `rig.toml` domain sync through shared `validate_host` + `check_domain` + conflict checks; reject IPv4+`auto`, port collisions (`7460`/`2019`), and nonexistent or non-Compose `service_name`s.
3. **Fix `Access::Local` HTTP 500 & Close Scale-to-Zero Parity Gaps (`P1-1`, `P1-4`, `P1-5`)**: Widen `domains.access` SQLite `CHECK` to include `'local'` (or remove it from Web cleanly); add Idle Sleep controls to Web App Settings and `rig apps set --sleep-after` + `rig wake`; preserve non-preset timeouts (`600s` PR previews) in Desktop's sleep selector instead of falling back to `"Never sleep"`.
4. **Fix Web Mobile Clipping/Overflow & Desktop Viewer RBAC (`P1-2`, `P1-3`)**: Make Web's Domains table horizontally scrollable (or responsive cards) and add `max-h-[90dvh] overflow-y-auto` to `@rig/ui` `DialogContent`; pass `role` to Desktop `TopologyView` and gate Wake, Memory slider, and Idle sleep behind `canDeploy`.
5. **Fix URL Launching, Domain Form Ergonomics & Multi-Host/Wake Edge Cases (`P1-8`, `P1-10`, `P1-11`, `P1-12`)**: Preserve scheme/port/path across `rig open` and Desktop `domainToUrl`; fix Desktop `Container Port` snap-back & TLS/Access reset + add inline `<FieldError>`; fix `Notify` missed-wakeup 30s hang, 3s/domain `published_port` stall, and path-aware `IdleTracker` host mapping.
