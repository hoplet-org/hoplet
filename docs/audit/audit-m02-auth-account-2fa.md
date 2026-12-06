# Module M02 Audit Report — Auth, Account Security, 2FA & Personal Access Tokens

**Scope:** `crates/rig-server/src/{auth,totp,crypto,dashboard,error,routes/auth,routes/account,routes/members,routes/devices,routes/org,routes/mod}.rs`, `crates/rig-server/migrations/{0009,0012,0013,0016}_*.sql`, `crates/rig-client/src/{lib,error}.rs`, `crates/rig-cli/src/{lib,config,commands/auth,commands/tokens,commands/context,commands/setup}.rs`, `web/src/{main,api/client,api/queries,lib/query,lib/nav,lib/format,routes/login,routes/_app,routes/_app/settings/account,routes/_app/settings/tokens,components/app/auth-layout,components/app/app-sidebar,components/app/image-picker,components/app/user-avatar}.tsx`, `apps/desktop/src-tauri/{tauri.conf.json,src/commands.rs}`, `apps/desktop/src/{App,components/AccountSettingsPanel,components/ImagePicker,components/MediaImage,components/AddServerModal,components/SettingsView}.tsx`.  
**Mode:** Audit & report only (zero project files modified outside `docs/audit/`).

---

## 1. Summary Scorecard

| Dimension | Score (1–5) | Verdict |
| --- | :---: | --- |
| **Happy-Path Ergonomics** | **3.5 / 5** | Branded Web `/login` + 2FA + recovery codes, 12 crisp avatar presets, and `rig setup` → `rig context` flows feel smooth; however, `rig login` lacks password/2FA/pairing support, headless temp-password onboarding hits a dead end, and Desktop renders 2FA prompts inside a red error banner. |
| **Error, Empty & Recovery States** | **2.5 / 5** | Web `/login` error feedback is clear, but Web Account & 2FA modals show zero inline errors (only distant bottom-right toasts) and lack Cancel buttons; expired 2FA challenges look identical to wrong codes; Desktop lets users accidentally `Esc`-dismiss one-time recovery codes; and `rig logout --revoke` fails on `rig setup` contexts. |
| **Cross-Surface Parity** | **2.5 / 5** | Active browser sessions (`/api/v1/account/sessions`) exist on the server but are unwired on every client and blocked on Desktop (`require_session`); Desktop omits token `last_used`/`expires_at`, role filtering, and external `https://` avatar rendering (blocked by CSP); CLI cannot sign in with password/2FA/pairing or manage profile/2FA. |
| **Safety & Scope Boundaries** | **2.0 / 5** | Strong cryptographic core (Argon2id, XChaCha20-Poly1305, HMAC-SHA256 v2 recovery codes, atomic TOTP replay guard, SameSite=Strict + CSRF rotation), **undermined by a P0 `require_interactive` bypass** where any expiring `kind = 'api'` token can mint a permanent `kind = 'device'` token via `POST /api/v1/devices/pair`, plus invisible failed-login audit logs (`org_id = NULL`), shell-history `--token` hints, and Desktop keeping personal API tokens inside Server Settings. |
| **Latency & Feedback** | **3.5 / 5** | Fast query cache updates, transparent CSRF rotation via `x-rig-csrf` response header, and coarse 1m/5m token/session touch throttling; docked for Desktop `EditProfileDialog` wiping unsaved display names on avatar refetch and stale `ImagePicker` URL state after reset. |
| **UI Layout, Copy & A11y** | **3.0 / 5** | Clean desktop typography, light/dark contrast, and an orphan-free 6×2 avatar preset grid; docked for severe mobile `375×812` layout breakage on `/settings/account` (`"Ale..."` / `"O..."` + clipped tabs), missing password show/hide toggles across all password-change & 2FA dialogs, missing ARIA labels in Desktop `ImagePicker`, and leftover marketing copy on `/login`. |
| **Overall UX Heuristic Score** | **5.0 / 10** | **Band 3–5** — core browser sign-in and account management work well on desktop viewports, but 4 P0 blockers (privilege escalation, headless temp-password deadlock, Desktop CSP breaking external avatars, broken `rig logout --revoke`) and 10 P1 UX/layout/audit defects degrade real-world usage. |

---

## 2. Live Verification & Test Execution Log

| Check | Command / Action | Result |
| --- | --- | --- |
| Server M02 unit tests | `cargo test -p rig-server --bin rig-server -- auth:: totp:: crypto:: routes::auth:: routes::org:: routes::members:: routes::devices::` | **PASS** (20/20 passed) |
| CLI M02 unit tests | `cargo test -p rig-cli -- config:: commands::auth::` | **PASS** (4/4 passed) |
| Desktop Rust unit tests | `cargo test -p rig-desktop` | **PASS** (13/13 passed) |
| Desktop frontend typecheck + bundle | `pnpm --dir apps/desktop build` (`tsc -b && vite build`) | **PASS** (0 errors) |
| Live full & headless API + CLI audit (`:17463` full, `:17464` headless) | `rig setup`, `rig context`, `rig tokens`, `rig login`, `rig logout --revoke`, `RIG_TOKEN` override, `devices/pair` escalation, `account/sessions`, `account/profile`, `members` temp-password on headless, full TOTP + recovery lifecycle, `audit_log` DB vs API diff, 25-device token quota test | **Executed** — reproduced 10 live API/CLI defects; cleaned up cleanly |
| Playwright Web visual & E2E inspection (`:17465` full) | Desktop `1440×900` Light/Dark + Mobile `375×812` across `/login`, `/login` 2FA challenge, `/settings/account`, Edit Profile modal, 2FA Turn-Off dialog error state, `/settings/tokens`, Secret dialog, and `ForcePasswordChange` screen | **Executed** — 10 screenshots captured under `./m02-shots/`; zero stray processes |

### Live Screenshots Captured

````carousel
![Login Desktop 1440x900 Light — clean split-screen branding, but repeats SIGN IN / Sign in + form restatement and marketing feature list](./m02-shots/01-login-desktop-1440-light.png)
<!-- slide -->
![Login Desktop 1440x900 Dark — crisp dark-mode contrast and visible eye toggle on password input](./m02-shots/02-login-desktop-1440-dark.png)
<!-- slide -->
![Login 2FA Challenge — Step 2 of 2 error state cannot distinguish wrong code from expired 5-minute challenge token](./m02-shots/03-login-2fa-challenge.png)
<!-- slide -->
![Account Security Desktop 1440x900 — clean vertical divided rows, but omits Active Browser Sessions despite server endpoint existing](./m02-shots/04-account-security-1440.png)
<!-- slide -->
![Account Edit Profile Modal — clean 6x2 orphan-free avatar preset grid with upload and URL tabs](./m02-shots/05-account-edit-profile-modal.png)
<!-- slide -->
![Account 2FA Turn-Off Dialog — wrong password shows ZERO inline error (toast floats bottom-right outside dimmed overlay), no Cancel button, no password eye toggle](./m02-shots/06-account-2fa-dialog-no-inline-err.png)
<!-- slide -->
![Tokens Desktop 1440x900 — clean table, but inconsistent "never" vs "Never" casing in adjacent Last used / Expires columns](./m02-shots/07-tokens-page-1440.png)
<!-- slide -->
![Tokens Secret Dialog — copyable CLI command uses --token rig_... which leaks plaintext secret into shell history](./m02-shots/08-tokens-secret-dialog.png)
<!-- slide -->
![Account Mobile 375x812 — profile header crushes user name/role/email to "Ale...", "O...", "alex..." and Tabs bar clips "Appearance & Preferences"](./m02-shots/09-account-mobile-375.png)
<!-- slide -->
![Force Password Change Desktop 1440x900 — clean browser flow, missing show/hide password toggles, and completely unreachable on headless servers or Rig Desktop](./m02-shots/10-force-password-change-1440.png)
````

---

## 3. What's Working Well (Preserve These)

1. **Strong Cryptographic & Session Hygiene on the Server**:
   - Passwords use Argon2id on `spawn_blocking` with constant-time dummy verification on missing/disabled users ([crypto.rs:322-337](file:///home/xlr8/code/rig/crates/rig-server/src/crypto.rs#L322-L337), [routes/auth.rs:394-405](file:///home/xlr8/code/rig/crates/rig-server/src/routes/auth.rs#L394-L405)).
   - Session cookies are `HttpOnly`, `SameSite=Strict`, dynamically `Secure` behind loopback proxies, rotated on password/2FA changes, and paired with constant-time `x-rig-csrf` + `Origin` verification ([auth.rs:288-300,400-442,524-571](file:///home/xlr8/code/rig/crates/rig-server/src/auth.rs#L288-L300)). Web's `openapi-fetch` middleware seamlessly picks up rotated `x-rig-csrf` headers ([client.ts:30-44](file:///home/xlr8/code/rig/web/src/api/client.ts#L30-L44)).
   - TOTP implements RFC 6238 with constant-time step comparison across ±1 skew, atomic single-use step tracking (`totp_last_step < ?`) to prevent replay races, 15-minute enrollment expiry, server-rendered SVG QR codes, and Vault-keyed HMAC-SHA256 (`v2:`) recovery codes ([totp.rs:76-134](file:///home/xlr8/code/rig/crates/rig-server/src/totp.rs#L76-L134), [routes/account.rs:159-254](file:///home/xlr8/code/rig/crates/rig-server/src/routes/account.rs#L159-L254)).
2. **Strict Role Ceiling & Instant Stream Revocation**:
   - API/device tokens never exceed their owner's current role (`token_role.min(member_role)` at [auth.rs:251](file:///home/xlr8/code/rig/crates/rig-server/src/auth.rs#L251)), member demotion lowers stored token roles ([routes/members.rs:244-256](file:///home/xlr8/code/rig/crates/rig-server/src/routes/members.rs#L244-L256)), and `verify_still_valid` checks `disabled`, `must_change_password`, expiry, and idle timeout on active SSE/WebSocket streams ([auth.rs:331-378](file:///home/xlr8/code/rig/crates/rig-server/src/auth.rs#L331-L378)).
3. **Safe Media Uploads & Private Avatar Serving**:
   - Raster image uploads validate magic bytes, enforce a 768 KB cap, refuse SVG uploads to avoid active-content XSS, set `X-Content-Type-Options: nosniff`, and return uniform `404` on unauthorized/cross-org private avatars ([routes/org.rs:88-133,319-390](file:///home/xlr8/code/rig/crates/rig-server/src/routes/org.rs#L88-L133)).
   - Desktop fetches `/api/v1/media/{id}` through Rust IPC (`fetch_media_data_url`) with bearer auth and pinned TLS ([commands.rs:2231-2243](file:///home/xlr8/code/rig/apps/desktop/src-tauri/src/commands.rs#L2231-L2243), [MediaImage.tsx:173-187](file:///home/xlr8/code/rig/apps/desktop/src/components/MediaImage.tsx#L173-L187)).
4. **Atomic 0600 CLI Config & Plain-HTTP Guard**:
   - `Config::save` writes `~/.config/rig/config.toml` via a `0600` temp file + atomic rename, and `normalize_url` blocks plain HTTP to non-loopback hosts unless `--insecure` is explicitly passed ([config.rs:82-111,227-269](file:///home/xlr8/code/rig/crates/rig-cli/src/config.rs#L82-L111)).
5. **Cohesive Desktop Account Placement & Orphan-Free Avatar Presets**:
   - Both Web (`AppSidebar` footer menu) and Desktop (`App.tsx` sidebar footer) anchor `Account` at the user footer rather than inside Server Settings, and both ship 12 well-crafted inline SVG avatar presets in an orphan-free 6×2 grid ([user-avatar.tsx:11-155](file:///home/xlr8/code/rig/web/src/components/app/user-avatar.tsx#L11-L155), [MediaImage.tsx:13-157](file:///home/xlr8/code/rig/apps/desktop/src/components/MediaImage.tsx#L13-L157)).

---

## 4. Issues Found

### P0 — Blockers

#### P0-1. Non-Interactive `kind = 'api'` Tokens Can Self-Escalate into Permanent Interactive `kind = 'device'` Tokens (`require_interactive` Bypass)
- **Surfaces:** Server API
- **Location:** [routes/devices.rs:246-267](file:///home/xlr8/code/rig/crates/rig-server/src/routes/devices.rs#L246-L267) (`create_pairing`), [routes/devices.rs:440-459](file:///home/xlr8/code/rig/crates/rig-server/src/routes/devices.rs#L440-L459) (`revoke_device`), cf. [auth.rs:99-106](file:///home/xlr8/code/rig/crates/rig-server/src/auth.rs#L99-L106) & [routes/auth.rs:682-692](file:///home/xlr8/code/rig/crates/rig-server/src/routes/auth.rs#L682-L692)
- **Live Proof:** Reproduced live on `127.0.0.1:17463`:
  1. Created a 7-day expiring `kind = 'api'` token (`ci-runner`, role `developer`).
  2. `POST /api/v1/tokens` with `ci-runner` returned `HTTP 403` (`"sign in to the dashboard or Rig Desktop to create API tokens"`).
  3. Calling `POST /api/v1/devices/pair` with the exact same `ci-runner` API token returned `HTTP 200` (`code: "GEFT-S972"`).
  4. Exchanging `GEFT-S972` at `POST /api/v1/devices/exchange` returned `HTTP 200` with a **non-expiring** (`expires_at: null`) `kind = 'device'` token.
  5. Calling `POST /api/v1/tokens` with that escalated token returned `HTTP 200` and created a persistent backdoor API token (`backdoor-escalated`).
- **User Impact:** Completely defeats the platform's `auth.require_interactive(...)` trust boundary documented in `AGENTS.md`. Any leaked CI/MCP `kind = 'api'` token — even a short-lived expiring token — can self-mint a non-expiring interactive `kind = 'device'` token and bypass interactive protections across token creation, member management, GitHub App connect/disconnect, dashboard network settings, and device revocation (and `DELETE /api/v1/devices/{id}` also lacks `require_interactive`, letting a leaked API token disconnect all paired Desktop clients).
- **Recommended Fix:** Add `auth.require_interactive("sign in to the dashboard or Rig Desktop to pair devices")?;` at the top of `create_pairing`, and enforce the same `require_interactive` (or self-revocation `auth.token_id.as_deref() == Some(id.as_str())`) guard in `revoke_device` matching `delete_token`. Add a server integration test asserting a `kind = 'api'` token gets `403` on both endpoints.

#### P0-2. Temporary Password (`must_change_password`) Is an Unrecoverable Dead-End on `--mode headless` Servers and Rig Desktop
- **Surfaces:** Server API, Rig Desktop, CLI
- **Location:** [auth.rs:121-143](file:///home/xlr8/code/rig/crates/rig-server/src/auth.rs#L121-L143), [routes/devices.rs:377-381](file:///home/xlr8/code/rig/crates/rig-server/src/routes/devices.rs#L377-L381), [routes/members.rs:157-214,346-399](file:///home/xlr8/code/rig/crates/rig-server/src/routes/members.rs#L157-L214), [AddServerModal.tsx:147-175](file:///home/xlr8/code/rig/apps/desktop/src/components/AddServerModal.tsx#L147-L175)
- **Live Proof:** Reproduced live on `127.0.0.1:17464` (`--mode headless`):
  1. Owner added team member `jordan@headless.test` via `POST /api/v1/members`, receiving a 7-day temporary password (`must_change_password = 1`).
  2. `POST /api/v1/devices/login` with Jordan's email and temporary password returned `HTTP 403 {"error":{"code":"forbidden","message":"you must change your temporary password before pairing a device"}}`.
  3. `GET /` on `:17464` returned `HTTP 404 Rig headless API — connect via rig CLI or Rig Desktop.`
- **User Impact:** On any `--mode headless` server (no web dashboard), newly added team members and users whose password was reset (`rig-server reset-password` or Team → Reset Password) **cannot sign in or set a permanent password** through Rig Desktop or the `rig` CLI. Even on `--mode full` servers, users signing in via Rig Desktop hit a raw 403 wall with no in-app password-change flow.
- **Recommended Fix:** Add a dedicated password-change-on-login path (e.g. a distinct `password_change_required` code or an endpoint accepting `{ email, current_password, code?, challenge_token?, new_password }` that clears `must_change_password` atomically, OR allow `TokenKind::Device` on `allowed_during_password_reset` paths when `must_change_password` is true) and handle it directly in Desktop `AddServerModal` and CLI `rig login`.

#### P0-3. Rig Desktop Strict CSP Silently Breaks All External `https://` User Avatars and Organization Logos
- **Surfaces:** Rig Desktop
- **Location:** [tauri.conf.json:26](file:///home/xlr8/code/rig/apps/desktop/src-tauri/tauri.conf.json#L26), [MediaImage.tsx:173-187,217-232](file:///home/xlr8/code/rig/apps/desktop/src/components/MediaImage.tsx#L173-L187), [ImagePicker.tsx:139-154,283-309](file:///home/xlr8/code/rig/apps/desktop/src/components/ImagePicker.tsx#L139-L154)
- **User Impact:** Rig Desktop's CSP sets `img-src 'self' data: blob:` (blocking all `https:` URLs). However, `useServerMediaUrl` in `MediaImage.tsx:174-186` only proxies `/api/v1/media/*` through Rust IPC (`fetch_media_data_url`) and returns external `https://` URLs raw to `<img src>`. When a user pastes an external `https://` avatar or org logo in Desktop `ImagePicker` (or sets one on Web and views it in Desktop), the API saves it and toasts `"Avatar updated"`, yet WebKitGTK/WKWebView/WebView2 blocks the image and silently renders initials instead — with zero preview and zero error in Desktop `ImagePicker`.
- **Recommended Fix:** Keep Tauri's strict `img-src 'self' data: blob:` CSP (preserving zero webview HTTP egress) and extend Rust IPC (`fetch_media_data_url` or a bounded `fetch_external_image_data_url` with HTTPS-only + private-IP SSRF guard + 768 KB limit) so `useServerMediaUrl` loads both `/api/v1/media/*` and validated `https://` images as `data:` URLs — and add a live preview + load-error message to Desktop `ImagePicker` matching Web.

#### P0-4. `rig logout --revoke` Always Fails on `rig setup` Contexts (Device Tokens) and Prints a Broken Recovery Hint
- **Surfaces:** CLI (`rig logout`, `rig setup`)
- **Location:** [commands/auth.rs:138-162](file:///home/xlr8/code/rig/crates/rig-cli/src/commands/auth.rs#L138-L162), [commands/setup.rs:217-235](file:///home/xlr8/code/rig/crates/rig-cli/src/commands/setup.rs#L217-L235), [routes/auth.rs:671-674](file:///home/xlr8/code/rig/crates/rig-server/src/routes/auth.rs#L671-L674)
- **Live Proof:** Reproduced live on `127.0.0.1:17463`: after initializing with `rig setup ... --context-name full-dev`, running `rig logout full-dev --revoke` exited with code `4`:
  `rig: could not match this token on the server to revoke it; revoke it manually with: rig tokens ls`
- **User Impact:** `rig setup` mints a `kind = 'device'` token, whereas `run_logout --revoke` calls `GET /api/v1/tokens` (which filters `AND kind = 'api'`). Consequently, `rig logout --revoke` fails 100% of the time for `rig setup` contexts, leaves the local context intact, and points the user to `rig tokens ls` — which ALSO hides the device token!
- **Recommended Fix:** Have `run_logout --revoke` check both `api.list_tokens()` and `api.list_devices()` (revoking via `delete_token` or `revoke_device` respectively), or add a server endpoint `DELETE /api/v1/tokens/current` that revokes `auth.token_id` directly with zero prefix-collision risk.

---

### P1 — High UX Friction, Security Hygiene & Layout Defects

#### P1-1. Failed Logins & 2FA Challenges Are Recorded with `org_id = NULL`, Making Them Invisible in the Audit Log
- **Surfaces:** Server API, Web Dashboard, Rig Desktop, CLI (`rig audit`)
- **Location:** [routes/auth.rs:341,413,456,476](file:///home/xlr8/code/rig/crates/rig-server/src/routes/auth.rs#L341) vs [routes/auth.rs:792-795](file:///home/xlr8/code/rig/crates/rig-server/src/routes/auth.rs#L792-L795)
- **Live Proof:** Reproduced live on `127.0.0.1:17463`: after triggering a wrong-password login, a 2FA challenge, and a wrong-2FA-code login, SQLite `audit_log` contained 3 rows (`auth.login_failed`, `auth.login_challenge`, `auth.login_failed` with `org_id = NULL`), while `GET /api/v1/audit` (`WHERE org_id = ?`) returned ONLY `['auth.totp_enabled']`.
- **User Impact:** Organization admins auditing security incidents via Web, Desktop, or `rig audit` see successful sign-ins and TOTP toggles, but **never see failed logins or 2FA brute-force attempts**.
- **Recommended Fix:** Resolve the user's primary `org_id` (or the instance's single organization when the email is unknown) when writing `auth.login_failed` and `auth.login_challenge` audit events, or return `org_id = ? OR org_id IS NULL` for single-org admins in `list_audit`.

#### P1-2. Web Mobile `/settings/account` (`375×812`) Crushes User Identity to `"Ale..."`/`"O..."` and Clips the Tabs Bar
- **Surfaces:** Web Dashboard (Mobile)
- **Location:** [account.tsx:142-189](file:///home/xlr8/code/rig/web/src/routes/_app/settings/account.tsx#L142-L189), [account.tsx:196-204](file:///home/xlr8/code/rig/web/src/routes/_app/settings/account.tsx#L196-L204)
- **Live Proof:** Screenshot `09-account-mobile-375.png` — because `min-w-0 flex-1` sits alongside `Edit profile` and `Sign out` inside one `flex-wrap` container, flexbox shrinks the middle column to ~40px before wrapping the buttons, rendering `"Ale..."`, `"O..."`, and `"alex..."`. Directly below, `<Tabs className="w-fit">` overflows the viewport and clips `"Appearance & Preferences"` to `"Appearance & Preferenc"`.
- **Recommended Fix:** Stack the profile header vertically on mobile (`flex flex-col gap-3.5 sm:flex-row sm:items-center`) with Avatar + Name/Badge/Email grouped in one `flex min-w-0 flex-1 items-center gap-3.5` row, and make the section `<Tabs>` bar `max-w-full overflow-x-auto` (or shorter labels `Security` / `Preferences` so both fit comfortably at `375px`).

#### P1-3. Web Account & 2FA Dialogs Show Zero Inline Errors and Omit `Cancel` Buttons
- **Surfaces:** Web Dashboard
- **Location:** [account.tsx:670-697](file:///home/xlr8/code/rig/web/src/routes/_app/settings/account.tsx#L670-L697), [account.tsx:820-881](file:///home/xlr8/code/rig/web/src/routes/_app/settings/account.tsx#L820-L881), [account.tsx:895-920,922-980,1019-1063](file:///home/xlr8/code/rig/web/src/routes/_app/settings/account.tsx#L895-L920)
- **Live Proof:** Screenshot `06-account-2fa-dialog-no-inline-err.png` — submitting a wrong password inside `Turn off two-factor sign-in` renders **zero** error feedback inside the dialog (`hasInlineErr: 0`); only a bottom-right toast appears outside the dimmed modal overlay. Additionally, `PasswordStep`, `ScanStep`, and `ConfirmStep` all lack a `Cancel` button (`hasCancel: 0`), forcing users to spot the corner `×` icon or press `Esc`.
- **Recommended Fix:** Add `meta: { quietError: true }` on dialog mutations (`change`, `setup`, `enable`, `disable`, `regenerate`, `updateProfile`) and render an inline alert / `<FieldError>` inside each dialog; add an explicit `Cancel` button to `PasswordStep`, `ScanStep`, and `ConfirmStep`.

#### P1-4. Desktop `AddServerModal` Displays the 2FA Challenge Inside a Red Error Banner and Retains Stale `challengeToken`
- **Surfaces:** Rig Desktop
- **Location:** [AddServerModal.tsx:147-175](file:///home/xlr8/code/rig/apps/desktop/src/components/AddServerModal.tsx#L147-L175), [AddServerModal.tsx:240-244,416-474](file:///home/xlr8/code/rig/apps/desktop/src/components/AddServerModal.tsx#L416-L474)
- **User Impact:**
  1. On `second_factor_required`, line 163 calls `setError('Enter your 6-digit authenticator or recovery code...')`, which displays inside `<Banner status="error">` (red error styling) — making users think their password was rejected.
  2. Email and Password remain editable while `challengeToken` is set, and editing them (or switching between `Pair Code` and `Password` tabs) does **not** clear `challengeToken` — so submitting after editing email/password still sends the stale `challengeToken` to the server (which ignores the new email/password at `routes/auth.rs:294`).
- **Recommended Fix:** Use a dedicated info banner or Step-2-of-2 subview (matching Web `login.tsx`) when `challengeToken` is active, clear `challengeToken`/`totpCode` whenever email, password, or tab changes, and add `autoComplete="one-time-code"` to `#login-totp`.

#### P1-5. Active Browser Sessions API (`/api/v1/account/sessions`) Is Unwired on All Clients and Blocked on Desktop (`require_session`)
- **Surfaces:** Server API, Web Dashboard, Rig Desktop, CLI
- **Location:** [routes/account.rs:306-371](file:///home/xlr8/code/rig/crates/rig-server/src/routes/account.rs#L306-L371), [account.tsx:702-786](file:///home/xlr8/code/rig/web/src/routes/_app/settings/account.tsx#L702-L786), [AccountSettingsPanel.tsx:119-217](file:///home/xlr8/code/rig/apps/desktop/src/components/AccountSettingsPanel.tsx#L119-L217)
- **Live Proof:** Reproduced live on `127.0.0.1:17463`: `GET /api/v1/account/sessions` with a paired Owner device token returns `HTTP 403 {"error":{"code":"forbidden","message":"sign in to the dashboard to view active sessions"}}`. Repo-wide search confirms zero callers in `web/`, `apps/desktop/`, `rig-client/`, or `rig-cli/`.
- **User Impact:** Users have no way to see where they are signed in or revoke a lost browser session without changing their password or toggling 2FA — despite the server endpoints already being built and documented in OpenAPI.
- **Recommended Fix:** Switch `list_sessions` and `revoke_session` to `auth.require_interactive(...)`, wire client methods in `rig-client`, and add an `Active browser sessions` section to Account → Security on both Web and Desktop.

#### P1-6. `RIG_TOKEN` Environment Variable Is Silently Ignored Unless `RIG_URL` / `--server` Is Also Set
- **Surfaces:** CLI (`rig`)
- **Location:** [config.rs:115-160](file:///home/xlr8/code/rig/crates/rig-cli/src/config.rs#L115-L160), [rig-cli/src/lib.rs:117-131](file:///home/xlr8/code/rig/crates/rig-cli/src/lib.rs#L117-L131)
- **Live Proof:** Reproduced live: with a saved API-token context active (`ci-ctx`), running `RIG_TOKEN=<owner_device_token> rig tokens create ...` (without `RIG_URL`) silently ignored `RIG_TOKEN`, sent `ci-ctx`'s token instead, and failed with `403`. Adding `RIG_URL` made the exact same command succeed.
- **User Impact:** Developers or CI scripts setting `RIG_TOKEN` against a linked directory (`.rig/link.json`) or `--context prod` unexpectedly authenticate with the saved local token instead of the explicit `RIG_TOKEN` override.
- **Recommended Fix:** After resolving the context in `Config::resolve_with` (via `--context`, `.rig/link.json`, or `current`), if `opts.token` is non-empty, override `ctx.token` with it.

#### P1-7. Desktop Personal API Tokens Misplaced in Server Settings with Unfiltered Role Picker, Missing Metadata, and Undismissable Secret Banner
- **Surfaces:** Rig Desktop
- **Location:** [SettingsView.tsx:400-406,1384-1417,1445-1455,1774-1791](file:///home/xlr8/code/rig/apps/desktop/src/components/SettingsView.tsx#L1384-L1417), [AccountSettingsPanel.tsx:68-218](file:///home/xlr8/code/rig/apps/desktop/src/components/AccountSettingsPanel.tsx#L68-L218)
- **User Impact:**
  1. **Scope leak (`app-ui-architecture` Gate 1):** Personal API tokens (`WHERE user_id = ?`) live inside Server Settings → `Access` alongside org-wide settings, while `AccountSettingsPanel` has zero link or count for API tokens (unlike Web `account.tsx:764-784`).
  2. **Broken RBAC role picker:** `Create API / CLI Token` hardcodes all 4 roles (`Viewer`, `Developer`, `Admin`, `Owner`) and defaults to `developer` — a `viewer` hits `403` on submit (Web filters roles via `hasRole(me.role, r.value)` at `tokens.tsx:161`).
  3. **Missing token metadata:** Desktop token rows show only `prefix · role · created`, omitting `last_used_at`, `last_ip`, and `expires_at` / `Expired` badge (both Web and CLI display `Last used` and `Expires`).
  4. **Undismissable secret banner:** The inline `<Banner>` showing `createdToken.secret` has no `Dismiss` button, leaving the plaintext secret on screen until navigation.
- **Recommended Fix:** Filter token roles by `me.role`, show `last_used_at` + `expires_at` / `Expired` badge (with `tabular-nums`), display the created secret in a one-time modal (or add a Dismiss button), and link/move Personal API Tokens under `Account`.

#### P1-8. CLI `rig login` Only Accepts API Tokens (Unusable Alone on Headless Servers & Breaks `rig tokens create`)
- **Surfaces:** CLI (`rig login`, `rig tokens`)
- **Location:** [commands/auth.rs:56-75](file:///home/xlr8/code/rig/crates/rig-cli/src/commands/auth.rs#L56-L75), [commands/tokens.rs:94-124](file:///home/xlr8/code/rig/crates/rig-cli/src/commands/tokens.rs#L94-L124)
- **User Impact:** `rig login` prompts `"API token (create one in the dashboard under Settings → API tokens)"` — impossible on a `--mode headless` server if no Desktop is paired yet, and offers no password+2FA or pairing-code login. Furthermore, once signed in via `rig login` (API token), `rig tokens ls` prints `"No API tokens yet. Create one with: rig tokens create <name>"`, which immediately fails `403` because `kind = 'api'` tokens cannot create other tokens.
- **Recommended Fix:** Extend `rig login <url>` to support interactive email/password (+ 2FA prompt) or `--pair <code>` (minting a `kind = 'device'` token via `/api/v1/devices/login` or `/api/v1/devices/exchange`) alongside `--token` / `RIG_TOKEN` for headless CI automation.

#### P1-9. Desktop Recovery Codes Dialog Allows Accidental Dismissal via Esc/Backdrop & `EditProfileDialog` Wipes Typed Name on Avatar Change
- **Surfaces:** Rig Desktop
- **Location:** [AccountSettingsPanel.tsx:276-281,633,799](file:///home/xlr8/code/rig/apps/desktop/src/components/AccountSettingsPanel.tsx#L633)
- **User Impact:**
  1. Unlike Web (`account.tsx:789`, which guards `!open && step.kind !== 'codes'`), Desktop's `EnableTotpDialog` (`:633`) and `ManageTotpDialog` (`:799`) close immediately on backdrop click or `Esc` while showing one-time recovery codes, permanently losing them before the user copies or saves them.
  2. `EditProfileDialog`'s `useEffect(..., [open, me])` resets `name` whenever `me` refetches — so editing Display Name and clicking an avatar preset (which triggers `onSaved()` → `refetch()`) silently wipes out the unsaved name.
- **Recommended Fix:** Prevent backdrop/Esc close while `step === 'codes'` or `Boolean(newCodes)` until the user clicks `"I've Saved These Codes"` / `"Done"`, and reset `name` only when `open` transitions to `true`.

#### P1-10. `create_token` Counts Paired Devices Against the 25 API Token Cap & Profile/Avatar Endpoints Lack `require_interactive`
- **Surfaces:** Server API
- **Location:** [routes/auth.rs:699-712](file:///home/xlr8/code/rig/crates/rig-server/src/routes/auth.rs#L699-L712), [routes/account.rs:63-147](file:///home/xlr8/code/rig/crates/rig-server/src/routes/account.rs#L63-L147)
- **Live Proof:** Reproduced live on `127.0.0.1:17463`:
  1. With 25 `kind = 'device'` rows in `api_tokens`, `POST /api/v1/tokens` failed with `HTTP 422 {"error":{"code":"validation","message":"you can have at most 25 active API tokens; revoke an unused one first"}}` even when fewer than 25 API tokens existed.
  2. `PATCH /api/v1/account/profile` succeeded (`HTTP 200`, changed name to `"Hijacked By CI Token"`) using a non-interactive `kind = 'api'` CI token.
- **Recommended Fix:** Add `AND kind = 'api'` to the count query in `create_token` (matching `mint_device_token`'s `AND kind = 'device'`), and add `auth.require_interactive(...)` to `update_profile`, `upload_avatar`, and `delete_avatar`.

---

### P2 — Polish, Parity & Accessibility

#### P2-1. Web & Desktop "Copy CLI Command" Suggests `--token <secret>`, Leaking Tokens into Shell History
- **Surfaces:** Web Dashboard, Rig Desktop
- **Location:** [tokens.tsx:241](file:///home/xlr8/code/rig/web/src/routes/_app/settings/tokens.tsx#L241), [SettingsView.tsx:1408](file:///home/xlr8/code/rig/apps/desktop/src/components/SettingsView.tsx#L1408), cf. [commands/auth.rs:24](file:///home/xlr8/code/rig/crates/rig-cli/src/commands/auth.rs#L24)
- **Live Proof:** Screenshot `08-tokens-secret-dialog.png` displays `rig login http://127.0.0.1:17465 --token rig_R...`, directly contradicting the CLI's own security guidance (`"Prefer RIG_TOKEN or the interactive prompt, which keep it out of shell history"`).
- **Recommended Fix:** Change the copied command to `rig login <origin>` (prompting securely without echo) or provide an optional CI snippet (`export RIG_TOKEN=...`) with a short note about shell history.

#### P2-2. TOTP `otpauth://` URI Hardcodes Issuer `"Rig"`, Causing Multi-Server Authenticator Collisions
- **Surfaces:** Server API
- **Location:** [routes/account.rs:428](file:///home/xlr8/code/rig/crates/rig-server/src/routes/account.rs#L428)
- **Live Proof:** Verified live: `totp_setup` returned `otpauth://totp/Rig:alex%40northstar.test?secret=...&issuer=Rig&...` despite the organization being named `Northstar Labs`.
- **Impact:** Operators managing multiple Rig servers (Production, Staging, Homelab) with the same email address get colliding/overwritten `"Rig (email)"` entries in Google Authenticator, Authy, and 1Password.
- **Recommended Fix:** Query `organizations.name` for `auth.org_id` and pass `format!("Rig ({org_name})")` as the `otpauth_uri` issuer.

#### P2-3. Server Returns Identical `401 unauthorized` for Wrong 2FA Code vs Expired 5-Minute Challenge Token
- **Surfaces:** Server API, Web Dashboard, Rig Desktop
- **Location:** [routes/auth.rs:315-327,351](file:///home/xlr8/code/rig/crates/rig-server/src/routes/auth.rs#L315-L327), [login.tsx:64-71](file:///home/xlr8/code/rig/web/src/routes/login.tsx#L64-L71), [AddServerModal.tsx:170-171](file:///home/xlr8/code/rig/apps/desktop/src/components/AddServerModal.tsx#L170-L171)
- **Live Proof:** Screenshot `03-login-2fa-challenge.png` shows the hedged message `"That code did not work, or the sign-in session expired. Try again."` If the 5-minute `pending_2fa` challenge actually expired, retrying on Step 2 can never succeed until the user manually clicks `Back`.
- **Recommended Fix:** Return a distinct `401` code (`challenge_expired`) when `pending_2fa` is absent/expired so Web and Desktop automatically reset to Step 1 with `"Your sign-in session expired. Enter your password again."`.

#### P2-4. Missing Show/Hide Password Toggles Across All Password-Change & 2FA Confirmation Dialogs
- **Surfaces:** Web Dashboard, Rig Desktop
- **Location:** [_app.tsx:178-212](file:///home/xlr8/code/rig/web/src/routes/_app.tsx#L178-L212), [account.tsx:848-868,910,1048](file:///home/xlr8/code/rig/web/src/routes/_app/settings/account.tsx#L848-L868), [AccountSettingsPanel.tsx:453-485,663,830](file:///home/xlr8/code/rig/apps/desktop/src/components/AccountSettingsPanel.tsx#L453-L485)
- **Live Proof:** Screenshots `06-account-2fa-dialog-no-inline-err.png` and `10-force-password-change-1440.png` — only `/login` and Desktop `AddServerModal` offer an eye toggle; every password-change and 2FA-confirmation input hides input permanently.
- **Recommended Fix:** Add a shared `@rig/ui` `PasswordInput` component with an accessible `aria-label` eye toggle and adopt it across all password fields.

#### P2-5. Web `/login` Does Not Redirect Signed-In Users, Lacks `spellCheck={false}` on Email, Uses Rigid TOTP `pattern`, and Keeps Marketing Copy
- **Surfaces:** Web Dashboard
- **Location:** [login.tsx:20-27,131,173-190](file:///home/xlr8/code/rig/web/src/routes/login.tsx#L20-L27), [auth-layout.tsx:80-101,164-201](file:///home/xlr8/code/rig/web/src/components/app/auth-layout.tsx#L80-L101)
- **Live Proof:** Verified live: visiting `/login` while already signed in remained at `/login` instead of redirecting to `/`. Also `pattern="[0-9 ]{6,7}"` rejects hyphenated TOTP pastes (`123-456`), `#email` lacks `spellCheck={false}`, and `01-login-desktop-1440-light.png` shows redundant `"SIGN IN"` eyebrow + `"Sign in to Northstar Labs"` + `"Enter your account email and password..."` alongside a 3-item marketing feature list on an already-owned server.
- **Recommended Fix:** Redirect authenticated visitors out of `/login` in `beforeLoad`, add `spellCheck={false}` to `#email`, normalize non-digit separators in TOTP submit instead of rejecting with HTML5 `pattern`, and trim redundant eyebrow/prose copy.

#### P2-6. Desktop `ImagePicker`, `AccountSettingsPanel` & Sidebar Footer Accessibility and Polish Gaps
- **Surfaces:** Rig Desktop
- **Location:** [ImagePicker.tsx:31-81,219-236,285-298](file:///home/xlr8/code/rig/apps/desktop/src/components/ImagePicker.tsx#L219-L236), [AccountSettingsPanel.tsx:294,377,431,609,626,688,792](file:///home/xlr8/code/rig/apps/desktop/src/components/AccountSettingsPanel.tsx#L688), [App.tsx:667-691](file:///home/xlr8/code/rig/apps/desktop/src/App.tsx#L667-L691)
- **Impact:**
  - Desktop `ImagePicker` preset buttons lack `aria-label` and `aria-pressed` (present in Web `image-picker.tsx:240-241`), and its URL `<Input>` lacks a `<label>` or `aria-label`.
  - Desktop `ImagePicker` uploads images ≤ 750 KB raw without square-cropping avatars and lacks a max raw size check before decoding (Web caps raw files at 5 MB and crops avatars to 256×256 square).
  - `AccountSettingsPanel` embeds `qr_svg` via `dangerouslySetInnerHTML` instead of `<img src="data:image/svg+xml,...">`, leaves `Save Name` enabled when unchanged, and prints raw lowercase server error strings (`"that password is not correct"`).
  - Desktop sidebar footer (`App.tsx:682-689`) shows a generic `<UserIcon>` + email instead of the user's customized `<UserAvatar>` + display name.
- **Recommended Fix:** Add proper ARIA attributes and labels to Desktop `ImagePicker`, unify avatar square-crop & 5 MB pre-check with Web, render TOTP QR via `data:image/svg+xml` `<img>`, sentence-case IPC error strings, disable `Save Name` when unchanged, and render `<UserAvatar>` + display name in the Desktop sidebar footer.

#### P2-7. Web `ImagePicker` Stale URL State After Reset & `tokens.tsx` Column Casing Mismatch
- **Surfaces:** Web Dashboard
- **Location:** [image-picker.tsx:158-159](file:///home/xlr8/code/rig/web/src/components/app/image-picker.tsx#L158-L159), [tokens.tsx:120,127](file:///home/xlr8/code/rig/web/src/routes/_app/settings/tokens.tsx#L120)
- **Live Proof:** Screenshot `07-tokens-page-1440.png` shows lowercase `"never"` under `Last used` directly beside capitalized `"Never"` under `Expires`. In `image-picker.tsx:159`, `useState(initialExternal)` does not clear when `currentUrl` is reset to `null`.
- **Recommended Fix:** Sync `urlValue` when `currentUrl` changes, capitalize `Last used` empty state (`Never`) to match `Expires`, and add `tabular-nums` to timestamp columns.

#### P2-8. Server `validate_avatar_preset` Accepts Any Arbitrary Slug Rather Than Checking Known Presets
- **Surfaces:** Server API
- **Location:** [routes/org.rs:72-86](file:///home/xlr8/code/rig/crates/rig-server/src/routes/org.rs#L72-L86)
- **Impact:** Sending `{"avatar_url": "preset:nonexistent"}` returns `200 OK` and persists an unknown preset that silently falls back to initials in both UIs.
- **Recommended Fix:** Validate against the canonical 12-item preset allowlist (shared via `rig-api`).

#### P2-9. `rig context ls` Omits `ROLE` Column Despite Persisting and Exporting It in JSON
- **Surfaces:** CLI (`rig context`)
- **Location:** [commands/context.rs:58-81](file:///home/xlr8/code/rig/crates/rig-cli/src/commands/context.rs#L58-L81)
- **Live Proof:** Verified live: `rig context ls` rendered `NAME | SERVER | USER | ORG`, omitting `ROLE` even though `rig login` and `rig setup` persist `ctx.role` and `rig context ls --json` includes `"role"`.
- **Recommended Fix:** Add a `ROLE` column to the `rig context ls` table.

---

## 5. Cross-Surface Parity Matrix (M02)

> **MCP Scope Assessment (`—` in module map):** Intentional scope boundary. An AI coding agent over `rig mcp` should **not** have tools to change passwords, toggle 2FA, mint/revoke API tokens, or mutate account credentials. That intentional boundary makes **P0-1** (`kind = 'api'` tokens able to mint interactive device tokens via `/api/v1/devices/pair`) especially critical to close.

| Capability | Server API | `rig` CLI | MCP | Web Dashboard | Rig Desktop |
| --- | :---: | :---: | :---: | :---: | :---: |
| Password + TOTP 2FA sign-in | Yes | **Missing (P1-8)** | N/A | Yes | Yes (**red error banner + stale token, P1-4**) |
| Recovery code sign-in | Yes | **Missing (P1-8)** | N/A | Yes | Yes |
| Temporary password forced reset (`must_change_password`) | Session-only (**blocks headless/Desktop, P0-2**) | **Missing (P0-2)** | N/A | Yes (`ForcePasswordChange`) | **Blocked 403 (P0-2)** |
| Edit display name & avatar presets | Yes (**missing `require_interactive`, P1-10**) | — | N/A | Yes | Yes (**wipes name on avatar pick, P1-9**) |
| Upload custom avatar (raster) | Yes | — | N/A | Yes (256px square crop) | Yes (no square crop ≤750 KB) |
| External `https://` avatar URL | Yes | — | N/A | Yes (live preview) | **Broken by CSP (P0-3)** |
| Change own password | Yes (`require_interactive`) | — | N/A | Yes (no eye toggle, no inline err) | Yes (no eye toggle) |
| TOTP 2FA enroll / QR / recovery codes / disable | Yes (`require_interactive`, hardcoded `"Rig"` issuer) | — | N/A | Yes (no inline err / Cancel; guards codes close) | Yes (**Esc closes codes dialog, P1-9**) |
| View & revoke active browser sessions | Yes (**`require_session` blocks Desktop, P1-5**) | **Missing** | N/A | **Unwired (P1-5)** | **Unwired & 403 (P1-5)** |
| List / create / revoke personal API tokens | Yes (**25-cap counts devices, P1-10**) | Yes (**403 after `rig login`, P1-8**) | N/A | Yes (role-filtered, `Last used` + `Expires`) | Yes (**wrong scope, unfiltered roles, missing dates, P1-7**) |
| Revoke current credential on logout | Via `DELETE /tokens/{id}` or `/devices/{id}` | **Broken on `rig setup` (P0-4)** | N/A | Yes (`/auth/logout`) | Yes (`remove_server` / revoke device) |
| Multi-server contexts & `RIG_TOKEN` CI mode | N/A | Partial (**`RIG_TOKEN` ignored without `RIG_URL`, P1-6**) | Uses `ClientSource` | N/A (single server) | Yes (OS keychain multi-server) |
| Audit trail of failed logins & 2FA challenges | **Hidden (`org_id = NULL`, P1-1)** | **Hidden (P1-1)** | N/A | **Hidden (P1-1)** | **Hidden (P1-1)** |

---

## 6. Top 5 Fixes for Maximum UX & Security Impact (Recommended Order)

1. **Close the `require_interactive` Privilege Escalation & Audit Blind Spot (`P0-1`, `P1-1`, `P1-10`)** — Require `auth.require_interactive(...)` on `POST /api/v1/devices/pair`, `DELETE /api/v1/devices/{id}`, and `/api/v1/account/{profile,avatar}`; populate `org_id` on `auth.login_failed` / `auth.login_challenge` audit rows; and filter `AND kind = 'api'` in `create_token`'s 25-token quota check.
2. **Unblock Temporary Password Onboarding on Headless Servers & Desktop (`P0-2`, `P1-4`)** — Support completing `must_change_password` from `POST /api/v1/devices/login` (and Desktop `AddServerModal` / CLI `rig login`), and fix Desktop's 2FA prompt styling (info banner, not red error) and stale `challengeToken` state.
3. **Fix Desktop CSP External Avatar Rendering, Recovery-Code Guard & Token Scope/Parity (`P0-3`, `P1-7`, `P1-9`)** — Proxy validated `https://` avatars/logos through Rust IPC (keeping `img-src` strict), block `Esc`/backdrop dismissal while one-time recovery codes are visible, filter Desktop token roles by `me.role`, display `last_used_at`/`expires_at`, and link/move Personal API Tokens under Account.
4. **Fix CLI Auth Flows: `rig logout --revoke`, `RIG_TOKEN` Override, and Password/Pairing `rig login` (`P0-4`, `P1-6`, `P1-8`)** — Make `rig logout --revoke` revoke both `api` and `device` tokens, ensure `RIG_TOKEN` overrides the resolved context token even without `RIG_URL`, and let `rig login` authenticate via password+2FA or pairing code on headless servers.
5. **Fix Web Mobile Account Breakage, Inline Modal Errors, Active Sessions UI & Shell-Safe CLI Copy (`P1-2`, `P1-3`, `P1-5`, `P2-1`)** — Fix the `375px` profile header & tabs clipping on `/settings/account`, add inline errors + `Cancel` buttons + password eye toggles to all Account/2FA dialogs, wire `/api/v1/account/sessions` (with `require_interactive`) on Web and Desktop, and stop recommending `--token <secret>` in copied CLI commands.
