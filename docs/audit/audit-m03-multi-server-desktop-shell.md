# Module M03 Audit Report — Multi-Server Pairing, Transport, Live Health & Desktop Shell

**Scope:** `crates/rig-client/src/{lib,sse,tls,error}.rs`, `crates/rig-server/src/{events,auth,main,error,routes/devices,routes/events,routes/system}.rs`, `crates/rig-server/migrations/0016_device_pairing.sql`, `crates/rig-cli/src/commands/{devices,auth}.rs`, `apps/desktop/src-tauri/src/{lib,commands,connection,keychain,registry}.rs`, `apps/desktop/src-tauri/{tauri.conf.json,Cargo.toml}`, `apps/desktop/src/{App,main}.tsx`, `apps/desktop/src/components/{ServerRail,AddServerModal,DesktopSettingsView,SettingsView,CommandPalette,OverviewView}.tsx`, `apps/desktop/src/lib/{ipc,preferences,format,types}.ts`, and Web Dashboard parity check (`web/src/routes/_app/settings/`).  
**Mode:** Audit & report only (zero project source or configuration files modified).

---

## 1. Summary Scorecard

| Dimension | Score (1–5) | Verdict |
| --- | :---: | --- |
| **Happy-Path Ergonomics** | **4.0 / 5** | Pairing via code or password, switching servers in `ServerRail`, keyboard shortcuts (`Ctrl/Cmd+K`, `1–9`, `+/-`, `,`), dark/light theming, and `DesktopSettingsView` are fast, cohesive, and well-scoped. |
| **Error, Empty & Recovery States** | **2.0 / 5** | TLS certificate rotation/mismatch is swallowed as generic `"could not reach server"` (`ClientError::TlsPinMismatch` is dead code); revoked device tokens have no re-pair/re-auth flow, flash green `Online`, and silently blank out `SettingsView`; invalid pairing codes report `"Not signed in. The token may be expired or revoked"`. |
| **Cross-Surface Parity** | **2.5 / 5** | Web Dashboard completely lacks paired-device management despite server error messages telling users to *"sign in to the dashboard ... to pair devices"*; `SettingsView → Devices` omits role/TTL options available in CLI; `rig-server devices revoke` rejects short IDs that `rig devices ls` prints. |
| **Safety & Scope Boundaries** | **3.5 / 5** | Zero HTTP in Desktop webview, strict CSP, OS keychain primary storage, single-use atomic pairing exchange, rate limiting, and clean Tier-1 vs Tier-2 scope separation (`DesktopSettingsView` vs `SettingsView`). Gaps: removing a server never revokes its server-side token, plaintext fallback file (`tokens.fallback.json`) is hidden from the user, and corrupted `servers.json` is silently wiped. |
| **Latency & Feedback** | **4.0 / 5** | Cached snapshots + warm per-server `reqwest` pools deliver instant `<100ms` server switching; stream cancellation on switch is clean; SSE resume via `Last-Event-ID`/`?after=` works well. Gaps: `select_server` does synchronous disk I/O under write lock, device revocation waits up to 30s on active SSE streams, and watcher `meta` refreshes never push to the UI. |
| **UI Layout, Copy & A11y** | **3.5 / 5** | Clean Fluid Functionalism hierarchy, crisp `960×640` minimum-window fit (zero horizontal overflow), `<MotionConfig reducedMotion="user">`, and restrained copy. Visual bugs: `AddServerModal` step indicator collides directly with the `×` close button, health dot colors conflict between `ServerRail` and `Paired Rig Servers`, and `ServerRail` buttons omit health state in `aria-label`. |
| **Overall UX Heuristic Score** | **6.2 / 10** | **Solid shell architecture & clean visual craft**, undermined by 3 P0 transport/recovery blockers (TLS pin rotation, device revocation dead end, broken pairing error copy) and 8 P1 UX/parity defects. |

---

## 2. Live Verification & Test Execution Log

| Check | Command / Action | Result |
| --- | --- | --- |
| `rig-client` unit tests | `cargo test -p rig-client` | **PASS** (5/5 passed: SSE chunking/UTF-8, TLS fingerprint normalization, SSRF/filename helpers) |
| `rig-server` M03 unit tests | `cargo test -p rig-server --bin rig-server devices && cargo test -p rig-server --bin rig-server events` | **PASS** (3/3 passed: pairing code format, headless meta + E2E pairing/revocation/RBAC, EventBus org-scoped ring resume) |
| `rig-desktop` Rust core tests | `cargo test -p rig-desktop` | **PASS** (13/13 passed: registry CRUD/reorder/persistence, backup reminder logic, log engine, env diff, local git, GitHub OAuth) |
| Desktop frontend typecheck + bundle | `pnpm --dir apps/desktop build` (`tsc -b && vite build`) | **PASS** (built in 1.20s; note: `index-*.js` is 1,346.65 kB unsplit) |
| Zero-HTTP Webview invariant check | `rg -n "\bfetch\(\|new WebSocket" apps/desktop/src/` | **PASS** (0 occurrences in `apps/desktop/src/`) |
| Live `rig-server` + CLI pairing & revocation (`127.0.0.1:17463`) | First-run setup, `rig-server devices pair`, `rig login --pair`, invalid & replayed code errors, `rig devices ls`, `rig devices pair --role viewer --ttl 120`, `rig devices revoke <short-id>`, revoked token against `/auth/me` (`401`), `/events` (`401`), and `/meta` (`200 OK`) | **Executed** — reproduced `P0-2`, `P0-3`, `P1-2`, `P1-8` live |
| Live self-signed TLS proxy pin match & mismatch (`127.0.0.1:17468`) | Generated X.509 self-signed cert via `openssl`, paired with `--tls-pin <real-fp>`, verified `rig status` succeeds, mutated pin to simulate cert rotation, re-ran `rig status` | **Executed** — reproduced `P0-1` live (pin mismatch swallowed as `"could not reach ..."`) |
| Playwright Desktop UI visual & layout audit | Rendered compiled `apps/desktop/dist` backed by live `rig-server` (`127.0.0.1:17465`) at `1440×900` (Dark & Light) and `960×640` (`tauri.conf.json` minimum window size); captured 11 screenshots | **Executed** — zero horizontal overflow at `960×640` (`scrollWidth === 960`); visually captured `P0-2`, `P0-3`, `P1-1`, `P1-5`, `P1-6`, `P1-7`, `P2-4` |

### Live Screenshots Captured

````carousel
![Empty Desktop shell 1440x900 Dark — clean first-run empty state with single primary CTA and App Settings entry](./m03-shots/01-empty-no-servers-1440-dark.png)
<!-- slide -->
![AddServerModal Step 1 — "Step 1 of 2 · Connect" overlaps the top-right × close button; transport capability prose duplicated in DialogDescription and FieldDescription](./m03-shots/02-add-server-step1-url-1440.png)
<!-- slide -->
![AddServerModal TLS TOFU — "Verify TLS" collides with × close button; break-all splits hex byte "99" across lines with no copy button or server verification command](./m03-shots/03-add-server-tls-tofu-1440.png)
<!-- slide -->
![AddServerModal Pair Code error — mistyped pairing code ZZZZ-YYYY shows misleading "Not signed in. The token may be expired or revoked" error; "Step 2 of 2 · Authenticate" collides with ×](./m03-shots/04-add-server-step2-pair-error-1440.png)
<!-- slide -->
![Multi-server Desktop Shell 1440x900 Dark — ServerRail with health dots, sidebar navigation, Overview gauges, and breadcrumb](./m03-shots/05-desktop-shell-multi-server-1440-dark.png)
<!-- slide -->
![Offline / Revoked Server 1440x900 Light — banner shows revoked token error with only a Reconnect button and zero Re-authenticate / Re-pair recovery path](./m03-shots/06-desktop-shell-offline-revoked-1440-light.png)
<!-- slide -->
![SettingsView Devices tab — active pairing code with non-functional QR code (rig://pair missing host & TLS pin), no role/TTL picker, and no "This device" marker on paired rows](./m03-shots/07-server-settings-devices-pair-1440.png)
<!-- slide -->
![App Settings General 1440x900 — clean vertical divided rows, instant switches, keyboard shortcuts table; no Close button or Esc dismissal](./m03-shots/08-app-settings-general-1440.png)
<!-- slide -->
![App Settings Servers 1440x900 — color semantic mismatch visible side-by-side: HL (deploying) is amber in ServerRail vs blue in list; SU (degraded) is red in ServerRail vs amber in list; unconditionally claims OS keychain](./m03-shots/09-app-settings-servers-1440.png)
<!-- slide -->
![App Settings Versions & Updates 1440x900 — clean Version Matrix; lacks live server-switch latency and Log Perf Benchmark trigger documented in apps/desktop/AGENTS.md](./m03-shots/10-app-settings-updates-1440.png)
<!-- slide -->
![App Settings at 960x640 minWidth — zero horizontal overflow (scrollWidth 960 === clientWidth 960) and clean control density](./m03-shots/11-app-settings-minwidth-960x640.png)
````

---

## 3. What's Working Well (Preserve These)

1. **Strict Zero-HTTP Webview & CSP Security Boundary**: Verified via `rg` across `apps/desktop/src/` — zero direct `fetch()` or `WebSocket` calls exist in frontend code. [tauri.conf.json:26](file:///home/xlr8/code/rig/apps/desktop/src-tauri/tauri.conf.json#L26) locks `connect-src` to `ipc: http://ipc.localhost` and `img-src` to `'self' data: blob:`, while all API, SSE, WebSocket, and media traffic flows through [ipc.ts](file:///home/xlr8/code/rig/apps/desktop/src/lib/ipc.ts) → [commands.rs](file:///home/xlr8/code/rig/apps/desktop/src-tauri/src/commands.rs) → `rig-client`.
2. **Atomic, Single-Use, Rate-Limited Device Pairing**: [routes/devices.rs:35-59](file:///home/xlr8/code/rig/crates/rig-server/src/routes/devices.rs#L35-L59) uses an unambiguous Crockford-style alphabet (omitting `0/O`, `1/I/L`), normalizes case/hyphens ([routes/devices.rs:61-66](file:///home/xlr8/code/rig/crates/rig-server/src/routes/devices.rs#L61-L66)), rate-limits guesses per IP (`MAX_PAIRING_ATTEMPTS_PER_IP = 12`, [routes/devices.rs:283](file:///home/xlr8/code/rig/crates/rig-server/src/routes/devices.rs#L283)), consumes codes atomically (`UPDATE ... WHERE used_at IS NULL AND expires_at > ?`, [routes/devices.rs:311-323](file:///home/xlr8/code/rig/crates/rig-server/src/routes/devices.rs#L311-L323)), and caps device roles at `requested_role.min(member_role)` while enforcing `auth.require_interactive(...)` to block non-interactive `kind = 'api'` token escalation ([routes/devices.rs:251,491](file:///home/xlr8/code/rig/crates/rig-server/src/routes/devices.rs#L251)).
3. **Unified Client Transport with Shared TLS Pinning Across HTTP, SSE & WebSockets**: [rig-client/src/lib.rs:112-142](file:///home/xlr8/code/rig/crates/rig-client/src/lib.rs#L112-L142) and [rig-client/src/lib.rs:1837-1846](file:///home/xlr8/code/rig/crates/rig-client/src/lib.rs#L1837-L1846) apply `tls::pinned_tls_config` uniformly across REST, SSE, and terminal WebSocket connections, disable automatic redirects to prevent bearer-token leakage ([rig-client/src/lib.rs:119](file:///home/xlr8/code/rig/crates/rig-client/src/lib.rs#L119)), and parse chunked multi-byte UTF-8 SSE frames safely ([sse.rs:23-60](file:///home/xlr8/code/rig/crates/rig-client/src/sse.rs#L23-L60)).
4. **Fast Cached Multi-Server Switching & Warm Client Pools**: [connection.rs:102-130](file:///home/xlr8/code/rig/apps/desktop/src-tauri/src/connection.rs#L102-L130) caches per-server `reqwest` HTTP/TLS clients off the keychain hot path; [App.tsx:182-200](file:///home/xlr8/code/rig/apps/desktop/src/App.tsx#L182-L200) hydrates immediately from `activeServer.cache` via `placeholderData`; [commands.rs:624-636](file:///home/xlr8/code/rig/apps/desktop/src-tauri/src/commands.rs#L624-L636) stops all active log streams and terminal sessions immediately on server switch; and [App.tsx:209-216](file:///home/xlr8/code/rig/apps/desktop/src/App.tsx#L209-L216) debounces bursty SSE snapshot invalidations (`300ms`).
5. **Clean Tier-1 Desktop Scope Separation & Responsive Minimum-Window Layout**: Compared to earlier iterations, Desktop `App Settings` ([DesktopSettingsView.tsx](file:///home/xlr8/code/rig/apps/desktop/src/components/DesktopSettingsView.tsx)) cleanly owns local preferences, appearance/zoom, server list management, CLI/MCP detection, and updates with vertical divided rows and instant-apply switches, while `Account` has been moved cleanly out of Server Settings into the bottom sidebar anchor ([App.tsx:654-729](file:///home/xlr8/code/rig/apps/desktop/src/App.tsx#L654-L729)). Both `1440×900` and `960×640` render with zero horizontal overflow (`scrollWidth === 960`), and `<MotionConfig reducedMotion="user">` is globally wired via [fluid-provider.tsx:30](file:///home/xlr8/code/rig/packages/ui/src/lib/fluid-provider.tsx#L30).
6. **Clean In-Memory Org-Scoped Event Bus with Lag Catch-Up**: [events.rs:41-99](file:///home/xlr8/code/rig/crates/rig-server/src/events.rs#L41-L99) and [routes/events.rs:45-124](file:///home/xlr8/code/rig/crates/rig-server/src/routes/events.rs#L45-L124) maintain monotonic IDs, org isolation, `Last-Event-ID` / `?after=` replay, and graceful catch-up from the 256-entry ring buffer on `RecvError::Lagged`.

---

## 4. Issues Found

### P0 — Blockers

#### P0-1. TLS Pin Mismatch Is Silently Swallowed as Generic "Could Not Reach Server" — Zero Cert-Change Warning or Re-Pin Recovery
- **Surfaces:** `rig-client`, `CLI`, `Rig Desktop`
- **Location:** [tls.rs:72-80](file:///home/xlr8/code/rig/crates/rig-client/src/tls.rs#L72-L80), [error.rs:30-31](file:///home/xlr8/code/rig/crates/rig-client/src/error.rs#L30-L31), [rig-client/src/lib.rs:198-217](file:///home/xlr8/code/rig/crates/rig-client/src/lib.rs#L198-L217), [connection.rs:195-211](file:///home/xlr8/code/rig/apps/desktop/src-tauri/src/connection.rs#L195-L211), [App.tsx:877-921](file:///home/xlr8/code/rig/apps/desktop/src/App.tsx#L877-L921)
- **Live Proof:** Test #13 — after pairing with a live self-signed HTTPS proxy (`https://127.0.0.1:17468`) using `--tls-pin <real-fp>` (succeeded) and changing the pinned fingerprint to simulate certificate rotation, `rig --context tls-ok status` printed:
  `rig: could not reach https://127.0.0.1:17468. Is the server running and the address right?`
- **User Impact:** Caddy's `--tls internal` CA automatically rotates leaf certificates every **12 hours** by default, and any cert renewal or MITM attack changes the leaf SHA-256 fingerprint. Because `reqwest` marks TLS handshake errors as `e.is_connect() == true`, `Client::send` ([rig-client/src/lib.rs:199-213](file:///home/xlr8/code/rig/crates/rig-client/src/lib.rs#L199-L213)) discards the underlying `PinnedCertVerifier` error and replaces it with a generic "could not reach server" message. `ClientError::TlsPinMismatch` ([error.rs:30-31](file:///home/xlr8/code/rig/crates/rig-client/src/error.rs#L30-L31)) is completely dead code (never constructed anywhere). Consequently:
  1. Users get **zero security warning** when a pinned certificate changes — defeating the core purpose of TOFU pinning.
  2. Users on `--tls internal` LAN servers appear mysteriously "offline" every time Caddy rotates its leaf cert, and neither Desktop nor CLI provides an in-place **"Inspect & Update Pin"** recovery flow (forcing them to delete and re-pair the server).
- **Recommended Fix:**
  1. Walk `std::error::Error::source()` on `reqwest::Error` in `Client::send` (or store the last mismatch `(expected, actual)` in an `Arc<Mutex<...>>` inside `PinnedCertVerifier`) and return `ClientError::TlsPinMismatch { expected, actual }` before falling back to `ClientError::Network`.
  2. In `ConnectionManager`, stop exponential backoff on `TlsPinMismatch`, emit a distinct health/error state (`tls_mismatch` or structured error payload), and show a dedicated high-contrast warning banner in `App.tsx` with a **"Verify New Certificate"** modal that probes the new fingerprint and updates `pinned_tls_sha256` in-place via a new `update_server_tls_pin` IPC command.
  3. Longer term, consider pinning the **root/intermediate CA cert** (for Caddy's local CA, valid 10 years) or leaf SPKI alongside leaf fallback so routine 12-hour Caddy leaf renewals do not break LAN Desktop connections twice a day.

#### P0-2. Revoked Device Tokens Have No Re-Authenticate Flow in Desktop, Flash Green "Online", and Silently Blank Out Server Settings
- **Surfaces:** `Server`, `Rig Desktop`
- **Location:** [routes/system.rs:71-88](file:///home/xlr8/code/rig/crates/rig-server/src/routes/system.rs#L71-L88), [routes/events.rs:28,82-86](file:///home/xlr8/code/rig/crates/rig-server/src/routes/events.rs#L28), [connection.rs:185-260](file:///home/xlr8/code/rig/apps/desktop/src-tauri/src/connection.rs#L185-L260), [commands.rs:535-619,743-812,1163-1188](file:///home/xlr8/code/rig/apps/desktop/src-tauri/src/commands.rs#L535-L619), [App.tsx:877-921](file:///home/xlr8/code/rig/apps/desktop/src/App.tsx#L877-L921), [SettingsView.tsx:416-424](file:///home/xlr8/code/rig/apps/desktop/src/components/SettingsView.tsx#L416-L424)
- **Live Proof:** Test #11 confirmed that with a revoked device token, `GET /api/v1/meta` still returns `HTTP 200` (with `mode` and `access` omitted) while `GET /api/v1/auth/me` and `GET /api/v1/events` return `HTTP 401`. Screenshot `06-desktop-shell-offline-revoked-1440-light.png` shows the alert banner offering only a `Reconnect` button.
- **User Impact:** When a user's device token is revoked on the server:
  1. An already-open SSE `/api/v1/events` stream waits up to **30 seconds** (`AUTH_RECHECK_INTERVAL`) and then closes cleanly (`Ok(None)`), not with an error event.
  2. `ConnectionManager` reconnects, calls `client.meta()` ([connection.rs:185](file:///home/xlr8/code/rig/apps/desktop/src-tauri/src/connection.rs#L185)) which **succeeds with `200 OK`**, briefly flashes the server rail dot **green (`Online`)**, overwrites `servers.json` `meta` with `mode: None, access: None`, and then fails `401` on `/api/v1/events` and terminates the watcher loop.
  3. The Desktop alert banner only renders **`Reconnect`** ([App.tsx:909-918](file:///home/xlr8/code/rig/apps/desktop/src/App.tsx#L909-L918)). Clicking `Reconnect` repeats the green-flash → `401`-offline loop forever.
  4. There is **no "Re-authenticate / Re-pair"** action for an existing server. If the user opens `AddServerModal` to re-pair the same URL, `finish_add_server` ([commands.rs:543](file:///home/xlr8/code/rig/apps/desktop/src-tauri/src/commands.rs#L543)) mints a new UUIDv7 and creates a **duplicate** server entry, losing the user's custom name, accent, rail order, cached snapshot, and `BackupReminder` schedule while leaving the broken entry behind.
  5. Navigating to `Settings` on a revoked/offline server hits `get_server_settings` ([commands.rs:1163-1188](file:///home/xlr8/code/rig/apps/desktop/src-tauri/src/commands.rs#L1163-L1188)), which swallows every error with `.ok()` / `.unwrap_or_default()`, so `settingsQuery.isError` ([SettingsView.tsx:416](file:///home/xlr8/code/rig/apps/desktop/src/components/SettingsView.tsx#L416)) never fires and the user sees empty `"No paired devices found."` / `"No alert channels configured yet."` panels instead of an authentication error.
- **Recommended Fix:**
  1. Check `client.me().await` (or verify `meta.mode.is_some()`) before marking `ServerHealth::Online` in `ConnectionManager` so a revoked token never flashes green or clobbers `mode`/`access`.
  2. Distinguish `ServerHealth::Unauthorized` (or an explicit `auth_expired: bool` flag) from `Offline`, and render a primary **"Re-authenticate"** CTA in the top alert banner that opens `AddServerModal` pre-filled with the existing `server_id` + `url` + `pinned_tls_sha256` to replace the keychain token in-place (preserving server ID, order, cache, and backup reminders).
  3. In `get_server_settings`, fail the IPC command if `client.me()` returns `ClientError::Auth` or `ClientError::Network` so `SettingsView`'s error banner actually renders.
  4. Consider emitting an explicit `event: revoked` SSE frame (or broadcasting token revocation in-process) so active desktop streams disconnect immediately instead of waiting up to 30 seconds.

#### P0-3. Invalid, Expired, or Replayed Pairing Codes Return `"Not signed in. The token may be expired or revoked"`
- **Surfaces:** `Server`, `rig-client`, `CLI`, `Rig Desktop`
- **Location:** [routes/devices.rs:287-323](file:///home/xlr8/code/rig/crates/rig-server/src/routes/devices.rs#L287-L323), [error.rs:16-17](file:///home/xlr8/code/rig/crates/rig-server/src/error.rs#L16-L17), [rig-client/src/lib.rs:2164-2167](file:///home/xlr8/code/rig/crates/rig-client/src/lib.rs#L2164-L2167), [AddServerModal.tsx:134-154](file:///home/xlr8/code/rig/apps/desktop/src/components/AddServerModal.tsx#L134-L154)
- **Live Proof:** Tests #5 & #6 (`rig login http://127.0.0.1:17463 --pair ZZZZ-YYYY` and replaying an already-used code) both printed:
  `rig: not signed in. The token may be expired or revoked (http://127.0.0.1:17463).`  
  Screenshot `04-add-server-step2-pair-error-1440.png` shows the exact same confusing alert in Rig Desktop right above the `One-time Pairing Code` input.
- **User Impact:** First-time users who mistype one character of a pairing code or exceed its 5-minute TTL are told *"Not signed in. The token may be expired or revoked"* — even though they are entering a pairing code and have never received a token. The same generic suffix (`. The token may be expired or revoked (...)`) is also appended by `map_error_response` ([rig-client/src/lib.rs:2165-2167](file:///home/xlr8/code/rig/crates/rig-client/src/lib.rs#L2165-L2167)) to wrong-password `401` errors during `device_login`!
- **Recommended Fix:**
  1. In [routes/devices.rs:287-323](file:///home/xlr8/code/rig/crates/rig-server/src/routes/devices.rs#L287-L323), return a clear domain error (`"pairing code is invalid, expired, or already used"` — e.g. `401` with code `invalid_pairing_code` or `422` validation error).
  2. In [rig-client/src/lib.rs:2164-2167](file:///home/xlr8/code/rig/crates/rig-client/src/lib.rs#L2164-L2167), only append `"The token may be expired or revoked"` when the client actually sent a bearer token (`self.token.is_some()`), never on unauthenticated `exchange_pairing` / `device_login` / `complete_setup` requests.

---

### P1 — High UX Friction & Layout Defects

#### P1-1. `AddServerModal` Step Indicator Collides Directly with the Dialog `×` Close Button
- **Surfaces:** `Rig Desktop`
- **Location:** [AddServerModal.tsx:259-272](file:///home/xlr8/code/rig/apps/desktop/src/components/AddServerModal.tsx#L259-L272)
- **Live Proof:** Screenshots `02-add-server-step1-url-1440.png`, `03-add-server-tls-tofu-1440.png`, and `04-add-server-step2-pair-error-1440.png` — the right-aligned step text (`Step 1 of 2 · Connect`, `Verify TLS`, `Step 2 of 2 · Authenticate`) renders directly underneath the absolutely positioned top-right `×` close button of `DialogContent`, obscuring the trailing characters and making the close button visually collide with the header text.
- **User Impact:** Broken visual craft on the very first modal every new Rig Desktop user sees; misclicks on the step label can accidentally close the modal and lose typed form inputs.
- **Recommended Fix:** Add `pr-8` to the header row (`<div className="flex items-center justify-between gap-3 pr-8">`) or render the step counter as a compact pill directly beneath/beside the title on the left so it never competes with the dialog close button.

#### P1-2. Web Dashboard Completely Lacks Paired Devices Management (Accidental Parity Gap)
- **Surfaces:** `Web Dashboard`, `Server`
- **Location:** [routes/devices.rs:251,491](file:///home/xlr8/code/rig/crates/rig-server/src/routes/devices.rs#L251), [web/src/routes/_app/settings/tokens.tsx](file:///home/xlr8/code/rig/web/src/routes/_app/settings/tokens.tsx), `web/src/routes/_app/settings/` (no Devices UI)
- **Live Proof:** Test #12 — running `RIG_TOKEN=<api-token> rig devices pair` returned `rig: sign in to the dashboard or Rig Desktop to pair devices`, yet a full search of `web/src/` confirms **zero** UI calls to `/api/v1/devices`, `/api/v1/devices/pair`, or `/api/v1/devices/{id}` (they exist only in generated `schema.d.ts`).
- **User Impact:** While multi-server switching/rail/keychain are intentionally Desktop-only, generating a pairing code and revoking a lost/stolen Desktop device are **server/account security controls**. Today, a `--mode full` user logged into the Web Dashboard cannot generate a pairing code for their new laptop without SSHing in or using `rig` CLI, and cannot revoke a stolen laptop from the browser!
- **Recommended Fix:** Add a **Paired Devices** section inside Web `Settings → Account` (alongside active browser sessions) or a `Devices` tab in Web `Settings → Access tokens` supporting `GET /api/v1/devices`, `POST /api/v1/devices/pair` (with role & TTL selector), and `DELETE /api/v1/devices/{id}`.

#### P1-3. Removing a Server from Desktop Leaves an Orphaned, Never-Expiring Device Token Active on the Server
- **Surfaces:** `Rig Desktop`
- **Location:** [commands.rs:639-653](file:///home/xlr8/code/rig/apps/desktop/src-tauri/src/commands.rs#L639-L653), [DesktopSettingsView.tsx:1240-1253](file:///home/xlr8/code/rig/apps/desktop/src/components/DesktopSettingsView.tsx#L1240-L1253)
- **User Impact:** `remove_server` stops the watcher and deletes the local keychain token without calling `DELETE /api/v1/tokens/current` on the Rig server. Because device tokens have `expires_at = NULL`, every server removal or re-pairing leaves a permanent live credential on the server, cluttering `Paired Devices` and gradually consuming the `MAX_DEVICES_PER_USER = 32` limit ([routes/devices.rs:33](file:///home/xlr8/code/rig/crates/rig-server/src/routes/devices.rs#L33)).
- **Recommended Fix:** Best-effort call `client.revoke_current_token().await` (with a short 3s timeout, ignoring offline/network errors) inside `remove_server` before deleting the local keychain credential, and update the confirmation copy to note that the device token is also revoked on the server when reachable.

#### P1-4. Stale `pinnedFp` Persists Across "Back" in `AddServerModal` When Switching to Another Server
- **Surfaces:** `Rig Desktop`
- **Location:** [AddServerModal.tsx:91-121,358,446,582,675](file:///home/xlr8/code/rig/apps/desktop/src/components/AddServerModal.tsx#L91-L121)
- **User Impact:** If a user probes a self-signed LAN server, clicks `Trust & Pin Certificate` (setting `pinnedFp`), then clicks `Back` (`setStep('url')`) and enters a different public HTTPS server (whose cert is trusted by standard roots), `runProbe` does **not** clear `pinnedFp` ([AddServerModal.tsx:106-108](file:///home/xlr8/code/rig/apps/desktop/src/components/AddServerModal.tsx#L106-L108)). Submitting Pair Code or Password then passes the *old server's* SHA-256 fingerprint to `pairServer`/`loginServer`, causing an unexplained failure on the new server. Clicking `Back` also leaves stale `error` banners visible on Step 1.
- **Recommended Fix:** In `runProbe`, explicitly set `setPinnedFp(acceptFingerprint ?? null)` whenever `res.needs_tls_pin_confirmation` is false, and clear `error` (and `pinnedFp`) when navigating `Back` to `'url'`.

#### P1-5. Health Indicator Color Semantics Conflict Side-by-Side Between `ServerRail` and `Paired Rig Servers`
- **Surfaces:** `Rig Desktop`
- **Location:** [ServerRail.tsx:12-18](file:///home/xlr8/code/rig/apps/desktop/src/components/ServerRail.tsx#L12-L18), [App.tsx:560-572,884-896](file:///home/xlr8/code/rig/apps/desktop/src/App.tsx#L560-L572), [packages/ui/src/app/state.tsx:25-31](file:///home/xlr8/code/rig/packages/ui/src/app/state.tsx#L25-L31), [DesktopSettingsView.tsx:770-772](file:///home/xlr8/code/rig/apps/desktop/src/components/DesktopSettingsView.tsx#L770-L772)
- **Live Proof:** Screenshot `09-app-settings-servers-1440.png` — on the exact same viewport:
  - `Homelab LAN` (`deploying`) displays an **amber** dot (`bg-warn`) in `ServerRail` and Sidebar, but a **blue** dot (`busy`) in `Paired Rig Servers`.
  - `Staging US` (`degraded`) displays a **red** dot (`bg-fail`) in `ServerRail` and Sidebar, but an **amber** dot (`warn`) in `Paired Rig Servers` and the top alert banner (`border-warn/30`).
- **User Impact:** Conflicting status colors erode trust in at-a-glance incident triage across multiple servers.
- **Recommended Fix:** Derive `ServerRail` and `App.tsx` sidebar dot classes from the shared `statusTone(server.health)` helper (`online` → `bg-ok`, `deploying`/`connecting` → `bg-busy animate-pulse`, `degraded` → `bg-warn`, `offline` → `bg-idle`), so every surface speaks one consistent color language.

#### P1-6. `Paired Devices` List Cannot Identify `"This device"`, Shows Non-Functional QR Code (`rig://pair`), and Omits Role/TTL Controls
- **Surfaces:** `Server`, `Rig Desktop`, `CLI`
- **Location:** [routes/devices.rs:68-82,132-139,465-480](file:///home/xlr8/code/rig/crates/rig-server/src/routes/devices.rs#L68-L82), [SettingsView.tsx:1230-1349](file:///home/xlr8/code/rig/apps/desktop/src/components/SettingsView.tsx#L1230-L1349), [commands.rs:1386-1395](file:///home/xlr8/code/rig/apps/desktop/src-tauri/src/commands.rs#L1386-L1395)
- **Live Proof:** Screenshot `07-server-settings-devices-pair-1440.png` and Test #8 (`tls_fingerprint` is always `None`).
- **User Impact:**
  1. `GET /api/v1/devices` returns `ApiToken` without a `current: bool` field (unlike `SessionInfo` which marks the current session). In `SettingsView → Devices` (and `rig devices ls`), multiple Desktop instances look nearly identical (`workstation · Rig Desktop`), making it easy to accidentally revoke the device you are currently using.
  2. `SettingsView.tsx:1256-1261` prominently renders a `96×96` QR code SVG encoding `rig://pair?code=XXXX-YYYY` — which omits both the server URL and TLS fingerprint (`issue_pairing_code` hardcodes `None` at line 132 & 138), while neither Rig Desktop (`Cargo.toml` / `tauri.conf.json`) nor any mobile app registers `rig://` or scans QR codes.
  3. Clicking `Pair Device` in Desktop immediately creates an Owner-scoped 5-minute code with no option to restrict the device role (`viewer`/`developer`/`admin`/`owner`) or TTL, unlike `rig devices pair --role <role> --ttl <secs>`.
- **Recommended Fix:**
  1. Add `current: bool` (matching `auth.token_id.as_deref() == Some(&id)`) to paired device responses and display a `This device` badge (plus an extra warning in the revoke confirmation if revoking the active device).
  2. Hide the QR code until a real `rig://` deep-link handler / mobile scanner exists (and when enabled, include `url` and actual leaf/CA `fp`).
  3. Add a compact role selector (defaulting to the user's role, capped at `auth.role`) before generating a pairing code in Desktop `SettingsView → Devices`.

#### P1-7. `DesktopSettingsView` Misleadingly Claims `"Operating system keychain"` on Plaintext Fallback, and Corrupted `servers.json` Silently Wipes Paired Servers
- **Surfaces:** `Rig Desktop`
- **Location:** [keychain.rs:41-57](file:///home/xlr8/code/rig/apps/desktop/src-tauri/src/keychain.rs#L41-L57), [registry.rs:162-171](file:///home/xlr8/code/rig/apps/desktop/src-tauri/src/registry.rs#L162-L171), [DesktopSettingsView.tsx:881-884](file:///home/xlr8/code/rig/apps/desktop/src/components/DesktopSettingsView.tsx#L881-L884), [commands.rs:1683-1697](file:///home/xlr8/code/rig/apps/desktop/src-tauri/src/commands.rs#L1683-L1697)
- **Live Proof:** Screenshot `09-app-settings-servers-1440.png` shows `Device Token Storage: Operating system keychain` hardcoded in JSX.
- **User Impact:**
  1. On Linux WMs/headless setups without `gnome-keyring`/`kwallet`, [keychain.rs:49-55](file:///home/xlr8/code/rig/apps/desktop/src-tauri/src/keychain.rs#L49-L55) silently falls back to storing raw bearer tokens in plaintext JSON (`tokens.fallback.json`, mode `0600`), yet `DesktopSettingsView` still tells the user tokens are stored in `"Operating system keychain"`.
  2. In [registry.rs:166](file:///home/xlr8/code/rig/apps/desktop/src-tauri/src/registry.rs#L166), `serde_json::from_str(&raw).unwrap_or_default()` silently replaces a corrupt/truncated `servers.json` with an empty list and overwrites the file on next save — losing all server metadata, TLS pins, and backup schedules without backing up the corrupt file or warning the user.
- **Recommended Fix:** Expose `token_storage_backend: "os_keychain" | "file_fallback"` (plus fallback path when active) from `get_app_info` and show an honest warning badge if fallback file storage is active. In `ServerRegistry::load`, return a parse error on malformed `servers.json` (backing up the unreadable file to `servers.json.bak` in `lib.rs` and notifying the user) rather than silently discarding it.

#### P1-8. `AddServerModal` Pair Code Hint Omits `sudo -u rig --data-dir /var/lib/rig` and `rig-server devices revoke` Rejects Short IDs
- **Surfaces:** `Rig Desktop`, `Server CLI`
- **Location:** [AddServerModal.tsx:433-443](file:///home/xlr8/code/rig/apps/desktop/src/components/AddServerModal.tsx#L433-L443), [main.rs:649-662](file:///home/xlr8/code/rig/crates/rig-server/src/main.rs#L649-L662), [commands/devices.rs:100-108](file:///home/xlr8/code/rig/crates/rig-cli/src/commands/devices.rs#L100-L108)
- **Live Proof:** Test #15 — `rig-server --data-dir ... devices revoke 3abe4d2e` (the 8-char tail ID shown by `rig devices ls`) failed with `Error: no paired device matches '3abe4d2e'`, requiring the full 36-char UUID. Meanwhile `AddServerModal` instructs users to run bare `rig-server devices pair` (which defaults to `./data/rig.db` instead of `/var/lib/rig` on standard installs, failing with `"Rig is not set up yet"`).
- **User Impact:** Operators following `AddServerModal`'s own pairing hint on a systemd host hit a confusing `"Rig is not set up yet"` error, and operators pasting a short device ID from `rig devices ls` into `rig-server devices revoke` hit `"no paired device matches"`.
- **Recommended Fix:** Update `AddServerModal.tsx:440` to `sudo -u rig rig-server --data-dir /var/lib/rig devices pair` (matching the setup hint at line 647), and match 4+ char tail IDs or device names (with ambiguity guard) in `rig-server devices revoke`.

---

### P2 — Polish, Parity & Accessibility

#### P2-1. `ServerRail` Drag-and-Drop Missing `dataTransfer.setData` (Fails on WebKitGTK/Linux) & Buttons Omit Health in `aria-label`
- **Surfaces:** `Rig Desktop`
- **Location:** [ServerRail.tsx:85-101,117-147](file:///home/xlr8/code/rig/apps/desktop/src/components/ServerRail.tsx#L85-L101)
- **User Impact:** On WebKitGTK (Linux Tauri's webview) and Firefox, HTML5 drag-and-drop requires `e.dataTransfer.setData('text/plain', server.id)` in `onDragStart` or dragging may fail to initiate. Additionally, each rail button sets `aria-label={server.name}` while hiding the status dot (`aria-hidden="true"`), so screen-reader and keyboard users cannot perceive whether a server is `online`, `degraded`, `deploying`, or `offline` without hovering (`PRODUCT.md` a11y requirement).
- **Recommended Fix:** Call `e.dataTransfer.setData('text/plain', server.id); e.dataTransfer.effectAllowed = 'move'` in `onDragStart`, and set `aria-label={`${server.name} (${server.health})`}`.

#### P2-2. `App Settings` Lacks `Esc` / Close Button, Has Stale Tab Navigation via `key={appSettingsTab}`, and Omits Live Server-Switch Latency / Log Benchmark Diagnostics
- **Surfaces:** `Rig Desktop`
- **Location:** [App.tsx:289-292,371-373,925-955](file:///home/xlr8/code/rig/apps/desktop/src/App.tsx#L289-L292), [DesktopSettingsView.tsx:154,271-290,1108-1135](file:///home/xlr8/code/rig/apps/desktop/src/components/DesktopSettingsView.tsx#L154), [ipc.ts:389-403](file:///home/xlr8/code/rig/apps/desktop/src/lib/ipc.ts#L389-L403)
- **Live Proof:** Screenshots `08`, `10`, `11` — no Close/Back button in `App Settings` header; `Versions & Updates` shows only `Rig Desktop`, `Platform`, `Session Uptime`, and `Active Streams`.
- **User Impact:**
  1. Exiting `App Settings` requires discovering the clickable server name in the breadcrumb or clicking a rail icon (`Esc` does nothing).
  2. If the user opens `App Settings` (`appSettingsTab === 'general'`), switches to `Servers`, then uses `Ctrl+K` → `App Settings (General)`, `key={appSettingsTab}` does not change (`'general' === 'general'`), leaving the user stuck on `Servers`.
  3. `apps/desktop/AGENTS.md:46-47` documents a built-in Log Perf Benchmark (`start_log_benchmark` is wired in Rust + `ipc.ts`) and live `<100ms` server-switch latency measurement in `Desktop Performance Diagnostics`, neither of which is surfaced anywhere in `DesktopSettingsView`.
- **Recommended Fix:** Make `tab` controlled by `App.tsx` (passing `tab` + `onTabChange`), add a compact `Done` / `Back to <server>` action in `Page actions` plus `Esc` dismissal (when no modal is open), and expose last server-switch latency (ms) and a "Run Log Throughput Benchmark (5,000 lines/s)" diagnostic under `Versions & Updates`.

#### P2-3. `DesktopSettingsView` Inline Server Edit Lacks `<form>` Enter-Submit & Accessible Labels; Appearance Toggles Lack `aria-pressed`
- **Surfaces:** `Rig Desktop`
- **Location:** [DesktopSettingsView.tsx:564-621,692-750](file:///home/xlr8/code/rig/apps/desktop/src/components/DesktopSettingsView.tsx#L692-L750)
- **User Impact:** Pressing `Enter` while renaming a server in `App Settings → Servers` does nothing (not wrapped in `<form>`), the rename `<Input>` has no `aria-label` or `<label>`, the 9 accent swatches have only `title={key}` without `aria-label`/`aria-pressed`, and Appearance surface/accent buttons omit `aria-pressed={active}`.
- **Recommended Fix:** Wrap inline server editing in `<form onSubmit={...}>`, add `aria-label="Server display name"`, and add `aria-label` + `aria-pressed={picked}` to all swatch/preset buttons.

#### P2-4. `AddServerModal` Duplicates Transport Copy, Splits TLS Fingerprint Mid-Byte (`break-all`), and Lacks Copy/Verify Guidance
- **Surfaces:** `Rig Desktop`
- **Location:** [AddServerModal.tsx:273-275,300-303,348-355](file:///home/xlr8/code/rig/apps/desktop/src/components/AddServerModal.tsx#L273-L275)
- **Live Proof:** Screenshot `02-add-server-step1-url-1440.png` shows *"Connect public HTTPS, LAN (internal CA), or Tailscale servers."* followed immediately by *"Supports domain HTTPS, LAN internal CA (with fingerprint pinning), and Tailscale MagicDNS."* Screenshot `03-add-server-tls-tofu-1440.png` splits byte `99` across lines (`...:88:9` / `9:AA:...`).
- **Recommended Fix:** Remove the duplicate `FieldDescription` under `#srv-url`; format the SHA-256 fingerprint as two clean 16-byte rows (`0..16`, `16..32`) with a one-click Copy button and a concise note on how to compare it against the host certificate.

#### P2-5. Shell State & I/O Edge Cases (`LocalReposView` Key, Stale Watcher `meta`, Synchronous Disk Write on Switch, Terminal Shortcut Collision)
- **Surfaces:** `Rig Desktop`
- **Location:** [App.tsx:218-235,363-395,1070-1084](file:///home/xlr8/code/rig/apps/desktop/src/App.tsx#L1070-L1084), [connection.rs:185-189](file:///home/xlr8/code/rig/apps/desktop/src-tauri/src/connection.rs#L185-L189), [commands.rs:624-636](file:///home/xlr8/code/rig/apps/desktop/src-tauri/src/commands.rs#L624-L636)
- **User Impact:**
  1. `<LocalReposView>` ([App.tsx:1071](file:///home/xlr8/code/rig/apps/desktop/src/App.tsx#L1071)) is the only server view missing `key={activeServer.id}`, so local UI state carries over when switching servers.
  2. When `connection.rs:188` updates `ServerMeta` after connecting, it does not include `meta` in `rig://server-status` or emit a registry refresh event, leaving `server.meta` stale (`null`) until a manual servers refetch.
  3. `select_server` ([commands.rs:630-635](file:///home/xlr8/code/rig/apps/desktop/src-tauri/src/commands.rs#L630-L635)) writes the entire `servers.json` (including cached snapshots for all servers) synchronously while holding the `RwLock` write lock (unlike `get_server_snapshot` which properly stages and writes via `spawn_blocking`).
  4. On Linux/Windows, global `Ctrl+K` / `Ctrl+N` / `Ctrl+0` listeners in [App.tsx:364-395](file:///home/xlr8/code/rig/apps/desktop/src/App.tsx#L364-L395) intercept standard shell control sequences (`Ctrl+K` kill-to-EOL, `Ctrl+N` next history) when the container terminal (`xterm.js`) has focus.
- **Recommended Fix:** Add `key={activeServer.id}` to `<LocalReposView>`, include optional `meta` in `ServerStatusPayload`, offload `set_active` disk persistence to `spawn_blocking` like `stage_snapshot_update`, and bypass `Ctrl+K`/`Ctrl+N` when focus is inside `.xterm` (or require `Ctrl+Shift+K` inside terminal).

#### P2-6. Minor Copy, Metadata & Bundle Polish
- **Surfaces:** `Rig Desktop`, `Server`
- **Location:** [ServerRail.tsx:153,157](file:///home/xlr8/code/rig/apps/desktop/src/components/ServerRail.tsx#L153), [CommandPalette.tsx:219](file:///home/xlr8/code/rig/apps/desktop/src/components/CommandPalette.tsx#L219), [routes/system.rs:68,86](file:///home/xlr8/code/rig/crates/rig-server/src/routes/system.rs#L68), `apps/desktop/dist/assets/index-*.js`
- **User Impact:**
  - `ServerRail` labels the button `"Add Rig server"` (sentence case) while `App.tsx:974` and `AddServerModal` use `"Add Rig Server"` (Title Case).
  - `CommandPalette.tsx:219` still describes Server Settings as `"General, GitHub, Team, Access, Alerts, Backup, Audit"` even though the tab was renamed from `Access` to `Devices` ([SettingsView.tsx:369](file:///home/xlr8/code/rig/apps/desktop/src/components/SettingsView.tsx#L369)).
  - `GET /api/v1/meta` doc comment ([routes/system.rs:68](file:///home/xlr8/code/rig/crates/rig-server/src/routes/system.rs#L68)) states `sealed_box_public_key` is included only when authenticated, yet line 86 returns it unauthenticated too (verified live in Test #1).
  - Vite emits a single `1,346.65 kB` (`402.44 kB` gzip) main JS chunk — lazy-loading heavy views (`SettingsView`, `DesktopSettingsView`, `TopologyView`, `CatalogView`) will improve cold-start parse time on WebKitGTK toward the `< 1 s` budget.

---

## 5. Cross-Surface Parity Matrix (M03)

| Capability | Server API | `rig-server` CLI | `rig` CLI | MCP (`rig mcp`) | Web Dashboard | Rig Desktop |
| --- | :---: | :---: | :---: | :---: | :---: | :---: |
| Generate one-time pairing code | `POST /api/v1/devices/pair` | `devices pair` | `rig devices pair` (with `--role`, `--ttl`) | N/A *(intentional: non-interactive)* | **Missing (P1-2 — accidental gap)** | Yes (`Settings → Devices`, **no role/TTL — P1-6**) |
| Exchange pairing code | `POST /api/v1/devices/exchange` | N/A | `rig login --pair` | N/A | N/A *(intentional)* | Yes (`AddServerModal`) |
| Password + 2FA / temp-pw device login | `POST /api/v1/devices/login` | N/A | `rig login --email` | N/A | Browser session login (M02) | Yes (`AddServerModal`) |
| List paired devices + `"This device"` | `GET /api/v1/devices` (**no `current` — P1-6**) | `devices list` (all users) | `rig devices ls` (no `current`) | N/A *(intentional)* | **Missing (P1-2 — accidental gap)** | Yes (no `current` — P1-6) |
| Revoke paired device | `DELETE /api/v1/devices/{id}` | `devices revoke` (**full UUID only — P1-8**) | `rig devices revoke` (id/short/name/prefix) | N/A *(intentional)* | **Missing (P1-2 — accidental gap)** | Yes (`Settings → Devices`) |
| Auto-revoke token on local disconnect | `DELETE /api/v1/tokens/current` | N/A | `rig logout --revoke` | N/A | Sign out revokes session | **Missing (P1-3)** |
| Self-signed TLS TOFU pin on connect | N/A | N/A | `--tls-pin` / TOFU prompt | Uses CLI config pin | Browser warning | Yes (`AddServerModal` TLS step) |
| Cert-change warning & in-place re-pin | N/A | N/A | **Broken — swallowed as network error (P0-1)** | **Broken (P0-1)** | Browser cert warning | **Broken — swallowed as offline + no re-pin UI (P0-1)** |
| Live `/api/v1/events` SSE health & resume | `GET /api/v1/events` | N/A | Not exposed *(intentional)* | N/A | Not used *(intentional: single server)* | Yes (`ConnectionManager` + `ServerRail`) |
| Graceful re-auth after device revocation | Returns `401` on `/events`, **`200` on `/meta`** | N/A | Re-run `rig login` | N/A | Redirects to `/login` | **Broken — flashes Online, no Re-auth CTA (P0-2)** |
| Multi-server switcher, cache & local prefs | N/A *(intentional)* | N/A | `rig context` | Uses active CLI context | N/A *(intentional: single-server embedded UI)* | Yes (`ServerRail` + `DesktopSettingsView`) |

**Parity Assessment of Blank Matrix Cells (`platform-audit-modules.md`):**
- **MCP (`—`)**: **Intentional scope boundary.** AI agents running over `rig mcp` must not mint interactive device pairing codes, pair devices, or revoke human devices (`require_interactive` explicitly enforces this boundary).
- **Web (`—`)**: **Partially intentional, partially accidental gap.** Multi-server rail, OS keychain, and local Desktop preferences are strictly Desktop-only (intentional). However, **Paired Devices listing, pairing-code generation, and remote device revocation** are server/account security operations whose absence in Web is an **accidental parity gap (P1-2)** — confirmed by the server's own error copy telling users to *"sign in to the dashboard or Rig Desktop to pair/revoke devices"*.

---

## 6. Top 5 Fixes for Maximum UX Impact (Recommended Order)

1. **Surface `ClientError::TlsPinMismatch` in `rig-client` + Add Desktop "Verify New Certificate" In-Place Re-Pin Flow** (`P0-1`) — prevents LAN/`--tls internal` users from silently appearing "offline" whenever Caddy rotates leaf certs and restores the core security guarantee of TOFU pinning.
2. **Fix Revoked Device Handling Across `ConnectionManager`, `App.tsx`, and `get_server_settings` + Add In-Place "Re-authenticate" Flow** (`P0-2`, `P1-3`) — stops the green `Online` flash on revoked tokens, stops `SettingsView` from rendering fake empty lists on `401`, gives revoked users a one-click re-pair path that preserves server settings/reminders, and revokes server tokens on disconnect.
3. **Return Clear Pairing-Code Errors & Guard `rig-client`'s `"token may be expired"` Suffix** (`P0-3`) — immediately fixes the jarring *"Not signed in. The token may be expired or revoked"* alert on mistyped or expired pairing codes across CLI and Desktop.
4. **Fix `AddServerModal` Visual/State Bugs & Unify Server Health Colors** (`P1-1`, `P1-4`, `P1-5`) — stops the step indicator from overlapping the dialog `×` close button, resets `pinnedFp` on `Back`, and aligns `ServerRail` dot colors with `statusTone()` so `deploying` and `degraded` never contradict each other on screen.
5. **Add Paired Devices UI to Web Dashboard + `"This device"` Badge & Role Selector** (`P1-2`, `P1-6`, `P1-7`) — closes the accidental Web parity gap for pairing/revoking Desktop devices, prevents accidental self-revocation, removes the non-functional `rig://pair` QR code, and accurately reports keychain vs fallback token storage.
