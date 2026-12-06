# Module M01 Audit Report — Server Install, First-Run Setup & Access Modes

**Scope:** `packaging/install.sh`, `packaging/rig.service`, `scripts/package.sh`, `scripts/vm-test.sh`, `docs/deploy-on-a-server.md`, `crates/rig-server/src/{main,setup,wizard,access,proxy,dashboard,routes/auth,routes/system}.rs`, `crates/rig-cli/src/commands/{setup,status}.rs`, `web/src/routes/{setup,_app/settings/network}.tsx`, `web/src/components/app/auth-layout.tsx`, `apps/desktop/src/components/{AddServerModal,SettingsView}.tsx`, `apps/desktop/src-tauri/src/commands.rs`.  
**Mode:** Audit & report only (zero project files modified).

---

## 1. Summary Scorecard

| Dimension | Score (1–5) | Verdict |
| --- | :---: | --- |
| **Happy-Path Ergonomics** | **3.5 / 5** | Standard `--mode full` + public/browser setup is fast and clear; interactive wizard, `--mode headless`, `--access local`, and `--tls internal` CLI flows hit sharp dead ends. |
| **Error, Empty & Recovery States** | **2.5 / 5** | Recovery commands shown in Web UI omit `sudo -u rig --data-dir /var/lib/rig` (creating a bogus `./data/rig.db`); Desktop `probe_server` silently swallows 403/connection errors and advances to Step 2; invalid IP toast overlaps controls on Web. |
| **Cross-Surface Parity** | **2.0 / 5** | `local` access mode is missing from Web UI; `public_ip` is missing from Web UI; Network settings are completely read-only in Desktop and blocked on headless servers by `require_session`; CLI has no `rig network` command and `rig status` hides mode/access. |
| **Safety & Scope Boundaries** | **3.0 / 5** | Strong server-side security primitives (rootless Podman, hardened systemd unit, bridge CIDR exclusion, loopback enforcement, lockout guard), but lockout guard omits `blocked_bridges`, domain change redirects immediately with no rollback, and Desktop `SettingsView` leaks Client-local (`Remove Server`) and Account tabs into Server Settings. |
| **Latency & Feedback** | **3.5 / 5** | Fast setup flow and cached network probes (30s TTL); however, `--access local` installs stall 15s waiting for Caddy routes that never exist, and Web `DashboardAccessPanel`/`DashboardDomainPanel` have stale `useState(current)` sync bugs. |
| **UI Layout, Copy & A11y** | **2.5 / 5** | Setup screen wastes significant vertical/horizontal space while repeating `"Initial setup"` twice and setup instructions three times, plus shows a misleading green checkmark (`CheckCircle2`) on uncompleted Step 01. |
| **Overall UX Heuristic Score** | **5.5 / 10** | **Band 3–5/6–8 boundary** — core happy path works, but 4 P0 blockers and 10 P1 UX/layout defects break headless, local, self-signed CLI, and recovery journeys. |

---

## 2. Live Verification & Test Execution Log

| Check | Command / Action | Result |
| --- | --- | --- |
| Installer shell syntax | `bash -n packaging/install.sh && bash -n dist/install.sh` (`diff -u` empty) | **PASS** |
| Server M01 unit tests | `cargo test -p rig-server --bin rig-server wizard` (5), `access` (7), `system` (1), `dashboard` (6) | **PASS** (19/19 passed) |
| Live `--mode full` server (`127.0.0.1:17461`) | Redirect `/` → `/setup`, bad token alert, valid setup → `/`, `/settings/network`, invalid IP test, `dashboard-access local` + reload | **Executed** — reproduced 6 live UI/UX bugs |
| Live `--mode headless` server (`127.0.0.1:17462`) | `GET /` (bare `404`), `rig setup` missing flags / bad token / short pw / success / duplicate, `rig status`, `PUT /api/v1/system/dashboard-{access,domain}` with device token | **Executed** — reproduced `403` `require_session` dead end |
| Playwright visual layout inspection | Desktop `1440×900` (Light & Dark) + Mobile `375×812` on `/setup` and `/settings/network` | **Executed** — zero horizontal overflow; layout/duplication/toast-overlap/blank-state issues captured below |

### Live Screenshots Captured

````carousel
![Setup Desktop 1440x900 Light — duplicated "INITIAL SETUP" & instructions, misleading green checkmark on Step 01, wide blank bands](./m01-shots/01-setup-desktop-1440.png)
<!-- slide -->
![Setup Desktop 1440x900 Dark — dark-mode contrast is clean, but the same duplicated copy and premature Step 01 checkmark persist](./m01-shots/02-setup-desktop-dark.png)
<!-- slide -->
![Setup Mobile 375x812 — clean responsive stacking with zero horizontal overflow](./m01-shots/03-setup-mobile-375.png)
<!-- slide -->
![Setup Error State — invalid token renders raw lowercase API error string directly in the alert banner](./m01-shots/04-setup-error-state.png)
<!-- slide -->
![Network Desktop 1440x900 — missing Public IP row, incomplete SSH recovery commands, 480px empty horizontal margins in embedded build](./m01-shots/05-network-desktop-1440.png)
<!-- slide -->
![Network Desktop invalid IP error — floating bottom-right toast overlaps Tailnet card and Save button, no inline field error](./m01-shots/06-network-invalid-ip-toast.png)
<!-- slide -->
![Network Mobile 375x812 — error toast covers the HTTPS dropdown needed to fix the error; Save button flips left-aligned](./m01-shots/07-network-mobile-375.png)
<!-- slide -->
![Network Desktop in --access local mode — ZERO radio cards selected or marked Active, hiding the active security mode](./m01-shots/08-network-local-mode-bug.png)
````

---

## 3. What's Working Well (Preserve These)

1. **Hardened, Zero-Downtime Server Install & Uninstall Architecture**: [rig.service](file:///home/xlr8/code/rig/packaging/rig.service#L19-L40) runs as unprivileged `rig` user with `ProtectSystem=strict`, empty `CapabilityBoundingSet`, and `ReadWritePaths=/var/lib/rig`. [install.sh](file:///home/xlr8/code/rig/packaging/install.sh#L179-L207) and [install.sh](file:///home/xlr8/code/rig/packaging/install.sh#L664-L674) pre-pull Caddy before swapping and leave running apps/databases/Caddy untouched during upgrades and `--uninstall`.
2. **Atomic, Constant-Time, Rate-Limited First-Run Setup**: [setup.rs](file:///home/xlr8/code/rig/crates/rig-server/src/setup.rs#L53-L66) and [routes/auth.rs](file:///home/xlr8/code/rig/crates/rig-server/src/routes/auth.rs#L179-L190) consume the one-time setup token atomically inside a DB transaction (race-safe), never log the token to journald when stderr is non-TTY ([main.rs](file:///home/xlr8/code/rig/crates/rig-server/src/main.rs#L387-L399)), and rate-limit failures per IP.
3. **Thoughtful Container-Bridge Security & Direct-Loopback Local Guard**: [access.rs](file:///home/xlr8/code/rig/crates/rig-server/src/access.rs#L162-L273) excludes `docker*`/`br-*`/`podman*`/`cni*` subnets from LAN access so compromised containers cannot impersonate LAN peers, and [access.rs](file:///home/xlr8/code/rig/crates/rig-server/src/access.rs#L371-L377) completely ignores forwarded headers in `local` mode.
4. **Live DNS Probe & Distro Engine Detection in Wizard**: [wizard.rs](file:///home/xlr8/code/rig/crates/rig-server/src/wizard.rs#L688-L740) and [wizard.rs](file:///home/xlr8/code/rig/crates/rig-server/src/wizard.rs#L914-L1039) probe DNS records with re-check/continue/change-option recovery and gracefully handle Debian 12's older Podman 4.3 without silent failure.
5. **Clean Bridge Collapsing in Addresses Panel**: Both [network.tsx](file:///home/xlr8/code/rig/web/src/routes/_app/settings/network.tsx#L58-L93) and [SettingsView.tsx](file:///home/xlr8/code/rig/apps/desktop/src/components/SettingsView.tsx#L745-L766) collapse noisy `172.16/12` Docker bridge IPs behind a `+N bridge` disclosure toggle.
6. **Clean Mobile Responsive Form Stacking (Zero Overflow)**: Both `/setup` and `/settings/network` render at `375×812` with `scrollWidth === 375` (zero horizontal scrolling).

---

## 4. Issues Found

### P0 — Blockers

#### P0-1. Interactive Installer Permanently Skips the "Install Mode" (`full` vs `headless`) Prompt
- **Surfaces:** Installer (`install.sh` + `rig-server install-wizard`)
- **Location:** [install.sh:123](file:///home/xlr8/code/rig/packaging/install.sh#L123), [install.sh:387](file:///home/xlr8/code/rig/packaging/install.sh#L387), [wizard.rs:427-435](file:///home/xlr8/code/rig/crates/rig-server/src/wizard.rs#L427-L435)
- **User Impact:** Line 123 unconditionally defaults `OPT_MODE=${OPT_MODE:-${RIG_MODE:-full}}`. Line 387 then sees `[ -n "$OPT_MODE" ]` is always true and passes `--mode full` to `rig-server install-wizard`. Inside the wizard, `args.mode.is_some()` skips the interactive mode picker completely and logs `Install mode: full (from CLI flag)` even when the user passed zero flags. Interactive users can never select Headless mode.
- **Recommended Fix:** Leave `OPT_MODE=${OPT_MODE:-${RIG_MODE:-}}` empty during argument parsing so it is only passed to `install-wizard` when explicitly provided; fall back to `full` only in the non-interactive branch (`PLAN_MODE=${OPT_MODE:-full}` at line 429) and only validate non-empty `OPT_MODE`.

#### P0-2. `--access local` and `--mode headless` Fresh Installs Print Broken Setup Instructions & Stall 15s
- **Surfaces:** Installer (`install.sh` + `wizard.rs`), Server (`routes/mod.rs`)
- **Location:** [install.sh:620-621](file:///home/xlr8/code/rig/packaging/install.sh#L620-L621), [install.sh:735-750](file:///home/xlr8/code/rig/packaging/install.sh#L735-L750), [wizard.rs:456-459](file:///home/xlr8/code/rig/crates/rig-server/src/wizard.rs#L456-L459), [routes/mod.rs:176-180](file:///home/xlr8/code/rig/crates/rig-server/src/routes/mod.rs#L176-L180)
- **User Impact:**
  1. When installing with `--access local`, `proxy.rs:198` omits the dashboard route from Caddy entirely, yet `install.sh` still prompts for a public domain/HTTPS, writes `RIG_PUBLIC_URL=http://<public-ip>` (or `https://<domain>`), stalls for a full 15 seconds at line 735 polling Caddy for a `rig_` route that will never exist, and prints `Open http://<public-ip> and enter this one-time setup token` — a URL that fails to connect / returns 404.
  2. When installing with `--mode headless`, `GET /` returns a completely empty `HTTP 404` (`body: ""`, confirmed live on `127.0.0.1:17462`), yet `install.sh:747` tells the user `Open $url and enter this one-time setup token` instead of `rig setup $url` or connecting from Rig Desktop.
- **Recommended Fix:**
  - If `PLAN_ACCESS=local`, skip Caddy dashboard wait if no apps exist, set `PLAN_PUBLIC_URL=http://127.0.0.1:7460`, and print the SSH tunnel command (`ssh -L 7460:127.0.0.1:7460 ...`) + `rig setup http://127.0.0.1:7460`.
  - If `PLAN_MODE=headless`, print `rig setup $url --token ...` and Rig Desktop instructions instead of "Open $url", and consider returning a concise `200`/`404` plain-text/JSON banner on `GET /` in headless mode (`"Rig headless API — connect via rig CLI or Rig Desktop"`).

#### P0-3. `rig setup` Cannot Initialize Servers Installed with `--tls internal` (Self-Signed CA)
- **Surfaces:** CLI (`rig setup`)
- **Location:** [commands/setup.rs:72-76](file:///home/xlr8/code/rig/crates/rig-cli/src/commands/setup.rs#L72-L76), [config.rs:222-254](file:///home/xlr8/code/rig/crates/rig-cli/src/config.rs#L222-L254), [rig-client/src/lib.rs:111-128](file:///home/xlr8/code/rig/crates/rig-client/src/lib.rs#L111-L128)
- **User Impact:** `--tls internal` is Rig's recommended HTTPS option for LAN/IP servers without a public domain. `rig setup` builds a `rig_client::Client` with `pinned_tls_sha256: None` and no `--tls-pin` / interactive TOFU confirmation prompt (and `--insecure` only allows `http://`, not self-signed TLS). Users who install a headless LAN server with `--tls internal` cannot initialize it with `rig setup` at all — TLS handshake fails outright.
- **Recommended Fix:** Reuse `rig_client::probe_tls` in `rig setup` (and `rig login` / `Context` config) to prompt for SHA-256 fingerprint confirmation (TOFU) or accept `--tls-pin <sha256>`, and persist `pinned_tls_sha256` inside `~/.config/rig/config.toml`.

#### P0-4. Network Access & Dashboard Domain Endpoints Block Paired Desktop & Headless Admins (`require_session`)
- **Surfaces:** Server API, Rig Desktop, Headless Mode
- **Location:** [routes/system.rs:353](file:///home/xlr8/code/rig/crates/rig-server/src/routes/system.rs#L353), [routes/system.rs:403](file:///home/xlr8/code/rig/crates/rig-server/src/routes/system.rs#L403), [SettingsView.tsx:700-824](file:///home/xlr8/code/rig/apps/desktop/src/components/SettingsView.tsx#L700-L824)
- **User Impact:** Confirmed live: calling `PUT /api/v1/system/dashboard-access` or `PUT /api/v1/system/dashboard-domain` with a paired device token returns `HTTP 403 {"error":{"code":"forbidden","message":"sign in to the dashboard to change network access settings"}}`. On a `--mode headless` server, **there is no web dashboard**, making it impossible to manage domain or access policy from Rig Desktop or CLI without SSHing into the host. Even on full servers, Desktop Owners are forced to leave Desktop and open a browser just to view/change network settings.
- **Recommended Fix:** Switch both handlers from `auth.require_session(...)` to `auth.require_interactive(...)` (matching `AGENTS.md`'s rule for paired Desktop devices while still blocking non-interactive `kind = 'api'` tokens), and expose Dashboard Domain & Access controls to Owners in Desktop `SettingsView`.

---

### P1 — High UX Friction & Layout Defects

#### P1-1. Web `DashboardAccessPanel` Omits `local` Mode — Renders Zero Active Options When Server Is in `local` Mode
- **Surfaces:** Web Dashboard
- **Location:** [network.tsx:32-36](file:///home/xlr8/code/rig/web/src/routes/_app/settings/network.tsx#L32-L36), [network.tsx:156-188](file:///home/xlr8/code/rig/web/src/routes/_app/settings/network.tsx#L156-L188)
- **Live Proof:** Screenshot `08-network-local-mode-bug.png` — after `rig-server dashboard-access local`, all 3 cards (`Anywhere`, `Local network`, `Tailnet`) render `aria-checked="false"` with no `Active` badge.
- **User Impact:** An operator accessing a `local`-mode server via SSH tunnel (`127.0.0.1:7460`) cannot tell which access mode is active, and cannot switch a server into `local` mode from the dashboard.
- **Recommended Fix:** Add `Local only` (`value: 'local'`, loopback `127.0.0.1` / `::1` only, with a clear note that Caddy drops the dashboard route) as a 4th option in a balanced `2×2` grid (`sm:grid-cols-2`), keeping orphan-free symmetry per `app-ui-architecture` Gate 3.

#### P1-2. Web Recovery Commands in `/setup` and `/settings/network` Are Incomplete and Silently Fail on Standard Installs
- **Surfaces:** Web Dashboard, Desktop `AddServerModal`
- **Location:** [setup.tsx:95](file:///home/xlr8/code/rig/web/src/routes/setup.tsx#L95), [network.tsx:192](file:///home/xlr8/code/rig/web/src/routes/_app/settings/network.tsx#L192), [network.tsx:290](file:///home/xlr8/code/rig/web/src/routes/_app/settings/network.tsx#L290), [AddServerModal.tsx:467](file:///home/xlr8/code/rig/apps/desktop/src/components/AddServerModal.tsx#L467)
- **User Impact:** The UI tells locked-out users to run `rig-server setup-token`, `rig-server dashboard-access public`, or `rig-server dashboard-domain --clear`. On every standard `install.sh` host, running those commands without `sudo -u rig` and `--data-dir /var/lib/rig` defaults to `--data-dir ./data`, creating an empty `./data/rig.db` in the user's home directory and having **zero effect** on the real server!
- **Recommended Fix:** Display the exact copyable recovery command (`sudo -u rig rig-server --data-dir /var/lib/rig ...`) with a one-click copy button, matching `install.sh:781-784`.

#### P1-3. Web `Addresses` Panel Omits `Public IP` Right Above a Form Asking the User to "Point the DNS A record at this server first"
- **Surfaces:** Web Dashboard
- **Location:** [network.tsx:75-110](file:///home/xlr8/code/rig/web/src/routes/_app/settings/network.tsx#L75-L110) vs [routes/system.rs:330](file:///home/xlr8/code/rig/crates/rig-server/src/routes/system.rs#L330)
- **Live Proof:** Screenshot `05-network-desktop-1440.png` — `Addresses` shows `Local network`, `Tailscale`, and `You are connecting from`, while `public_ip` is returned by `/api/v1/system/network` and shown in Desktop `SettingsView.tsx:725-735`, yet omitted in Web.
- **User Impact:** Users configuring a custom dashboard domain have to SSH or open their cloud console to find the server's public IPv4 address for their DNS A record even though Rig already detected it.
- **Recommended Fix:** Add a `Public IP` row at the top of the `Addresses` `<dl>` with a `<CopyButton>` (and `Not detected` fallback).

#### P1-4. Desktop `probe_server` Silently Swallows Unreachable / 403 / Non-Rig Server Errors and Advances to Step 2
- **Surfaces:** Rig Desktop (`AddServerModal` + Rust IPC)
- **Location:** [commands.rs:319-336](file:///home/xlr8/code/rig/apps/desktop/src-tauri/src/commands.rs#L319-L336), [AddServerModal.tsx:83-102](file:///home/xlr8/code/rig/apps/desktop/src/components/AddServerModal.tsx#L83-L102)
- **User Impact:** Because `client.meta().await.ok()` and `client.setup_status().await.ok()` discard errors, entering a mistyped URL, an offline server, a non-Rig website, or a server returning `403` (due to `--access lan` / `local`) silently succeeds and advances the user into Step 2 (`Pair Code` / `Password`) with a misleading info banner: *"Server did not expose /api/v1/meta (older Rig version)."*
- **Recommended Fix:** Inspect the actual error from `meta()` / `setup_status()`: fail Step 1 immediately with an actionable message on network errors, non-404 HTTP errors (especially `403` access-mode blocks, surfacing the server's exact `This Rig server only answers on...` message), or when both `/api/v1/meta` and `/api/v1/setup` fail.

#### P1-5. `/setup` Layout Has Excessive Whitespace, Triple-Duplicated Copy, and a Misleading Green Checkmark on Uncompleted Step 01
- **Surfaces:** Web Dashboard
- **Location:** [auth-layout.tsx:41-166](file:///home/xlr8/code/rig/web/src/components/app/auth-layout.tsx#L41-L166), [auth-layout.tsx:208-262](file:///home/xlr8/code/rig/web/src/components/app/auth-layout.tsx#L208-L262), [setup.tsx:73-141](file:///home/xlr8/code/rig/web/src/routes/setup.tsx#L73-L141)
- **Live Proof:** Screenshots `01-setup-desktop-1440.png` & `02-setup-desktop-dark.png`.
- **User Impact:**
  - `INITIAL SETUP` eyebrow appears twice side-by-side (`auth-layout.tsx:88` and `setup.tsx:75`).
  - The same setup instruction (`"Enter/Paste the one-time setup token from your server terminal/console..."`) is repeated **3 times** on a single viewport.
  - Step `01` renders `<CheckCircle2>` in emerald green (`auth-layout.tsx:255`), which signals "completed" before the user has even filled in the form.
  - Password field repeats `"At least 10 characters"` in both `placeholder` (`setup.tsx:128`) and `FieldDescription` (`setup.tsx:141`).
  - Left column (`720px`) left-aligns a `448px` (`max-w-md`) block leaving ~200px+ empty space on the right, top, and bottom.
- **Recommended Fix:** Cut the duplicate eyebrow and left-column prose (per `app-ui-architecture` Gate 2 & Krug's Law 3), replace `<CheckCircle2>` on Step 01 with an active dot/in-progress indicator (or remove the marketing-style checklist in favor of compact server status/host metadata), remove the duplicate password `FieldDescription` (replace with live length counter `0/10`), and rebalance the split ratio (`lg:grid-cols-[minmax(0,0.85fr)_minmax(0,1.15fr)]` with centered inner content).

#### P1-6. Web `DashboardDomainPanel` Shows No Inline Validation Error, Overlaps Controls on Mobile/Desktop, and Redirects Blindly on Save
- **Surfaces:** Web Dashboard
- **Location:** [network.tsx:219-230](file:///home/xlr8/code/rig/web/src/routes/_app/settings/network.tsx#L219-L230), [network.tsx:259-303](file:///home/xlr8/code/rig/web/src/routes/_app/settings/network.tsx#L259-L303)
- **Live Proof:** Screenshots `06-network-invalid-ip-toast.png` & `07-network-mobile-375.png`.
- **User Impact:**
  1. Validation failures (e.g. entering an IP with `Automatic (Let's Encrypt)`) only emit a floating Sonner toast that covers the `HTTPS` select dropdown on mobile (`375px`) and covers the `Tailnet` card + `Save` button on desktop (`1440px`), without marking `#dashboard-host` invalid.
  2. On save, `window.location.assign('https://' + next.host + '/')` fires **immediately** before Let's Encrypt ACME issuance completes (~5–15s), stranding the user on a browser SSL error page with no explanation or confirmation step.
  3. Clearing a domain requires manually deleting the text in the `Domain` input and clicking a button labeled `"Save address"` — there is no dedicated `"Clear domain"` action.
- **Recommended Fix:** Use `meta: { quietError: true }` + inline `<FieldError>` directly beneath `#dashboard-host`; add a client-side IP-literal check that suggests switching `HTTPS` to `Private CA`; add an explicit secondary `"Clear domain"` button when `current` is set; and after saving a new domain, show a status banner with a clickable link (or brief reachability poll) before redirecting.

#### P1-7. Stale React State in Web `DashboardAccessPanel` & `DashboardDomainPanel`
- **Surfaces:** Web Dashboard
- **Location:** [network.tsx:147](file:///home/xlr8/code/rig/web/src/routes/_app/settings/network.tsx#L147), [network.tsx:217-218](file:///home/xlr8/code/rig/web/src/routes/_app/settings/network.tsx#L217-L218)
- **User Impact:** `useState(current)` only reads `current` on initial mount. If the dashboard access mode or domain changes on the host (via CLI/another tab) and `networkQuery` refetches on window focus, the form keeps stale selections and either disables `Save` incorrectly or overwrites the server with outdated state.
- **Recommended Fix:** Track dirty state or sync `choice`, `host`, and `tls` via `useEffect` when `current` changes and the user has no unsaved edits (or key the panel form by serialized `current`).

#### P1-8. Lockout Guard in `set_dashboard_access` Disagrees with `access::guard` Over Container Bridge CIDRs
- **Surfaces:** Server API
- **Location:** [routes/system.rs:359](file:///home/xlr8/code/rig/crates/rig-server/src/routes/system.rs#L359) vs [access.rs:378-379](file:///home/xlr8/code/rig/crates/rig-server/src/access.rs#L378-L379)
- **User Impact:** `set_dashboard_access` checks `access::allows(req.access, you)` without `blocked_bridges`, whereas `access::guard` enforces `allows_with_blocked(mode, ip, &blocked)`. An operator connecting from a container bridge subnet (e.g. Docker Desktop or local bridge proxy) passes the lockout check when switching to `lan` and is **immediately locked out (`403`)** on the next request.
- **Recommended Fix:** Call `access::allows_with_blocked(req.access, you, &state.access.blocked_bridges())` in `set_dashboard_access`.

#### P1-9. Desktop `SettingsView` Scope Leakage & 8-Tab Horizontal Overflow
- **Surfaces:** Rig Desktop
- **Location:** [SettingsView.tsx:359-388](file:///home/xlr8/code/rig/apps/desktop/src/components/SettingsView.tsx#L359-L388), [SettingsView.tsx:700-856](file:///home/xlr8/code/rig/apps/desktop/src/components/SettingsView.tsx#L700-L856)
- **User Impact:** Violates `app-ui-architecture` Gate 1:
  - **8 tabs** (`General`, `GitHub`, `Team`, `Access`, `Alerts`, `Backup`, `Audit`, `Account`) exceed the `≤ 6–7` tab budget and require horizontal scrolling on narrower windows.
  - `Disconnect from This Device / Remove Server` (a **Client-Local** Tier 1 action, already present in `DesktopSettingsView → Servers`) sits at the bottom of **Server Settings → General**, blurring whether it affects the server or just this laptop.
  - `Account` (Tier 3 personal profile/password/2FA) is mixed into Server Settings instead of anchored under the user menu like Web.
- **Recommended Fix:** Move `Remove Server` strictly to `DesktopSettingsView → Servers` (or server rail context menu), separate `Account` into the user footer/header menu, and give `Network` either its own clean section (once editable) or keep General strictly to Organization + Network + MCP policy.

#### P1-10. `rig setup` Hides Setup Token Input, Lacks Password Confirmation, and Leaves Ambiguous Partial-Failure State
- **Surfaces:** CLI (`rig setup`)
- **Location:** [commands/setup.rs:85-128](file:///home/xlr8/code/rig/crates/rig-cli/src/commands/setup.rs#L85-L128)
- **User Impact:**
  1. The user enters all 5 prompts blindly (no client-side email/password-length validation and no password confirmation prompt). A single typo in the hidden password either fails after 5 prompts or worse, initializes the owner account with an unknown typoed password requiring `rig-server reset-password`.
  2. If `complete_setup` succeeds (consuming the token) and the follow-up `device_login` fails, the CLI prints only the login error without telling the user that initialization actually succeeded and they should run `rig login` next.
- **Recommended Fix:** Validate email format and password length locally before calling the API, add a `Confirm owner password` prompt in interactive mode, and wrap `device_login` errors with `"Server initialized as <email>, but automatic CLI login failed (<err>). Run: rig login <url>"`.

---

### P2 — Polish, Parity & Maintenance Drift

#### P2-1. `GET /api/v1/setup` Hardcodes `version: None`, Making `AuthLayout`'s Version Badge Dead UI
- **Surfaces:** Server API, Web Dashboard
- **Location:** [routes/auth.rs:136](file:///home/xlr8/code/rig/crates/rig-server/src/routes/auth.rs#L136), [setup.tsx:78](file:///home/xlr8/code/rig/web/src/routes/setup.tsx#L78), [auth-layout.tsx:73-77](file:///home/xlr8/code/rig/web/src/components/app/auth-layout.tsx#L73-L77), [auth-layout.tsx:162](file:///home/xlr8/code/rig/web/src/components/app/auth-layout.tsx#L162)
- **Impact:** If intentional for unauthenticated fingerprinting hygiene, remove the dead `version` prop and badge code in `AuthLayout`/`setup.tsx`/`login.tsx`; otherwise populate it consistently with `/api/v1/meta` (which already returns `server_version` unauthenticated at [routes/system.rs:81](file:///home/xlr8/code/rig/crates/rig-server/src/routes/system.rs#L81)!).

#### P2-2. `scripts/vm-test.sh` and `docs/deploy-on-a-server.md` Are Out of Sync with Implemented Headless & Password-Reset Behavior
- **Surfaces:** Docs & E2E Test Harness
- **Location:** [vm-test.sh:84](file:///home/xlr8/code/rig/scripts/vm-test.sh#L84), [vm-test.sh:156](file:///home/xlr8/code/rig/scripts/vm-test.sh#L156), [deploy-on-a-server.md:45](file:///home/xlr8/code/rig/docs/deploy-on-a-server.md#L45), [deploy-on-a-server.md:63-64](file:///home/xlr8/code/rig/docs/deploy-on-a-server.md#L63-L64), [wizard.rs:793,837](file:///home/xlr8/code/rig/crates/rig-server/src/wizard.rs#L793)
- **Impact:**
  - `vm-test.sh:84` asserts `./install.sh --headless` prints `"coming soon"` (fails now that headless is implemented).
  - `vm-test.sh:156` parses `/New password:/`, while `main.rs:260` prints `New temporary password (valid 7 days):` (fails password-reset VM test).
  - `deploy-on-a-server.md` still calls headless `"coming soon"` and omits `local` from `--access <public|lan|tailscale>`.
  - `wizard.rs:793` still says `"(coming later)"` for SSH tunnels in `--access local`.
- **Recommended Fix:** Update `vm-test.sh` assertions to test `--mode headless` and the new temporary-password output, update `deploy-on-a-server.md`, and replace `"(coming later)"` in `wizard.rs` with the concrete `ssh -L 7460:127.0.0.1:7460` command.

#### P2-3. Desktop `AddServerModal` Setup Form Missing Show/Hide Password, `autoFocus`, and Has Duplicate Intro Copy
- **Surfaces:** Rig Desktop
- **Location:** [AddServerModal.tsx:346-349](file:///home/xlr8/code/rig/apps/desktop/src/components/AddServerModal.tsx#L346-L349), [AddServerModal.tsx:454-456](file:///home/xlr8/code/rig/apps/desktop/src/components/AddServerModal.tsx#L454-L456), [AddServerModal.tsx:460-516](file:///home/xlr8/code/rig/apps/desktop/src/components/AddServerModal.tsx#L460-L516)
- **Impact:** Two back-to-back intro paragraphs explain initialization; `#setup-tok` lacks `autoFocus`; `#setup-pass` has no show/hide toggle or confirmation field; and if `complete_setup` succeeds but `device_login` fails ([commands.rs:374-395](file:///home/xlr8/code/rig/apps/desktop/src-tauri/src/commands.rs#L374-L395)), the modal stays on the `setup` tab where retrying returns `"setup has already been completed"`.
- **Recommended Fix:** Remove the duplicate `<p>` at line 454, add `autoFocus` to `#setup-tok`, add a password reveal toggle, and on `device_login` failure switch the modal to `tab = 'password'` with a clear banner.

#### P2-4. `rig status` Does Not Display Server Mode (`full`/`headless`), Access Mode, or Dashboard Domain, and No `rig network` Command Exists
- **Surfaces:** CLI
- **Location:** [commands/status.rs:28-60](file:///home/xlr8/code/rig/crates/rig-cli/src/commands/status.rs#L28-L60)
- **Impact:** Confirmed live on `127.0.0.1:17462`: `rig status` printed `Server http://127.0.0.1:17462 · Rig 0.1.0` with no mention of `headless` mode, `public`/`lan`/`tailscale`/`local` access, or `dashboard_domain` / `public_ip` / Tailscale addresses.
- **Recommended Fix:** Include `mode` and `access` (from `/api/v1/meta`) in `rig status` (e.g. `Mode     headless · access: public`), and consider adding `rig network` for inspecting addresses and Tailscale status from the terminal.

#### P2-5. Web `/settings/network` Layout Density & Mobile Button Alignment Inconsistency
- **Surfaces:** Web Dashboard
- **Location:** [network.tsx:190-202](file:///home/xlr8/code/rig/web/src/routes/_app/settings/network.tsx#L190-L202), [network.tsx:293-302](file:///home/xlr8/code/rig/web/src/routes/_app/settings/network.tsx#L293-L302), [packages/ui/src/app/page.tsx:19](file:///home/xlr8/code/rig/packages/ui/src/app/page.tsx#L19)
- **Live Proof:** Screenshot `07-network-mobile-375.png` shows `Save address` right-aligned while `Save` in `Dashboard access` wraps to the left edge on mobile (`375px`). Also note that the previously compiled `target/debug/rig-server` binary had an older `704px` narrow page container (leaving `480px` / 40.5% dead horizontal whitespace on `1440px`, visible in `05-network-desktop-1440.png`); current `packages/ui/src/app/page.tsx` uses `max-w-6xl` (`1152px`), which eliminates the outer gutter but will stretch `Dashboard address`'s single-line `Domain` input wide — constraining form inputs (`max-w-2xl` or `sm:grid-cols-[minmax(0,26rem)_14rem]`) keeps forms comfortable at both `1152px` and `1440px`.
- **Recommended Fix:** Add `ml-auto` to the `Save` button in `DashboardAccessPanel` so footer actions align consistently on mobile; cap input field widths cleanly inside `max-w-6xl`; ensure `crates/rig-server/build.rs` tracks `web/dist` so rebuilding `web` automatically refreshes the embedded binary.

#### P2-6. `install.sh` Blocks ARM64 Linux Hosts & Misses IPv6 Literals in Non-Interactive `--tls auto` Validation
- **Surfaces:** Installer (`install.sh`)
- **Location:** [install.sh:211](file:///home/xlr8/code/rig/packaging/install.sh#L211), [install.sh:434](file:///home/xlr8/code/rig/packaging/install.sh#L434)
- **Impact:** Line 211 hard-aborts on `aarch64` even when running from a locally built ARM64 bundle, and line 434 only checks IPv4 regex (`^[0-9]+(\.[0-9]+){3}$`), letting IPv6 literals slip past non-interactive `--tls auto` validation until `rig-server dashboard-domain` fails later in the install.
- **Recommended Fix:** Validate `--domain` via `"$HERE/rig-server"` early (or check for `:` in addition to IPv4 regex), and allow local bundles matching `$(uname -m)` instead of hardcoding `x86_64`.

#### P2-7. `rig-server dashboard-access` Requires Manual Restart While `dashboard-domain` Hot-Reloads Within 60s
- **Surfaces:** Server CLI
- **Location:** [main.rs:207-208](file:///home/xlr8/code/rig/crates/rig-server/src/main.rs#L207-L208), [main.rs:290-294](file:///home/xlr8/code/rig/crates/rig-server/src/main.rs#L290-L294)
- **Impact:** Operators running emergency lockout recovery (`dashboard-access public`) may forget `sudo systemctl restart rig` because `dashboard-domain --clear` auto-applies within a minute (and `network.tsx:192` doesn't even mention restarting Rig!).
- **Recommended Fix:** Either have `proxy::supervisor` also reload `dashboard_access` from SQLite into `state.access` on its 60s loop (making both recovery commands hot-apply identically), or prominently include `&& sudo systemctl restart rig` in all recovery hints.

#### P2-8. Error Message Casing Inconsistency Across Setup & Network APIs
- **Surfaces:** Server API → Web & Desktop UI
- **Location:** [routes/auth.rs:169](file:///home/xlr8/code/rig/crates/rig-server/src/routes/auth.rs#L169), [routes/system.rs:360-368,410](file:///home/xlr8/code/rig/crates/rig-server/src/routes/system.rs#L360-L368)
- **Impact:** Screenshots `04-setup-error-state.png` and `06-network-invalid-ip-toast.png` render raw lowercase API strings directly in UI alert banners (`"setup token is invalid or has expired"`, `"automatic HTTPS requires a domain name..."`).
- **Recommended Fix:** Sentence-case user-facing validation errors in API responses (or normalize first-letter casing in the Web/Desktop `ApiError` formatter).

---

## 5. Cross-Surface Parity Matrix (M01)

| Capability | `install.sh` / Wizard | `rig-server` CLI | `rig` CLI | Web Dashboard | Rig Desktop |
| --- | :---: | :---: | :---: | :---: | :---: |
| First-run setup (full server) | Prints token | `setup-token` | `rig setup` | `/setup` | `AddServerModal` |
| First-run setup (headless server) | **Broken hint (P0-2)** | `setup-token` | `rig setup` | N/A (bare 404) | `AddServerModal` |
| First-run setup (`--tls internal`) | Works | `setup-token` | **Broken (P0-3)** | Works (browser warn) | Works (TOFU pin) |
| Choose `full` vs `headless` interactively | **Broken (P0-1)** | `--mode` flag | N/A | N/A | N/A |
| View Public IP / LAN / Tailscale / Your IP | Wizard probe | — | Missing (`rig status` omits) | **Missing Public IP (P1-3)** | Yes (all 4 shown) |
| View active `mode` & `access` | Summary | — | **Missing (P2-4)** | **Missing `local` (P1-1)** | Yes (inline in Version row) |
| Edit Dashboard Domain & TLS | Fresh install only | `dashboard-domain` | Missing | Yes (Owner) | **Read-only + 403 (P0-4)** |
| Edit Dashboard Access (`public`/`lan`/`tailscale`/`local`) | Fresh install only | `dashboard-access` | Missing | **No `local` (P1-1)** | **Read-only + 403 (P0-4)** |
| Password reveal toggle on setup | N/A | N/A | Hidden input | Yes | **Missing (P2-3)** |
| Password confirmation on setup | N/A | N/A | **Missing (P1-10)** | **Missing** | **Missing** |

---

## 6. Top 5 Fixes for Maximum UX Impact (Recommended Order)

1. **Fix `install.sh` mode default + `--access local` / `--mode headless` post-install output** (`P0-1`, `P0-2`) — immediately repairs interactive headless installs, stops the 15s local-mode stall, and stops printing unreachable URLs.
2. **Switch `set_dashboard_access` and `set_dashboard_domain` to `auth.require_interactive` + add Desktop controls & Web `local` mode card** (`P0-4`, `P1-1`) — unlocks network management for Desktop and headless servers and eliminates the blank-radio state in Web.
3. **Add TLS TOFU / `--tls-pin` to `rig setup` & fix `probe_server` error swallowing in Desktop** (`P0-3`, `P1-4`) — makes self-signed LAN servers work cleanly from CLI and stops Desktop from advancing past dead/403 URLs.
4. **Fix Web `/settings/network` & `/setup` UX/layout** (`P1-2`, `P1-3`, `P1-5`, `P1-6`, `P1-7`) — show `Public IP`, fix incomplete recovery commands (`sudo -u rig --data-dir /var/lib/rig`), add inline errors + Clear domain button, sync stale `useState`, and deduplicate `/setup` copy & remove the misleading Step 01 green checkmark.
5. **Align `set_dashboard_access` lockout check with `blocked_bridges` and update `vm-test.sh` + `deploy-on-a-server.md`** (`P1-8`, `P2-2`) — prevents container-bridge self-lockout and restores automated VM verification.
