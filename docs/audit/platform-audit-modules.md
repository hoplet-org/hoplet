# Rig Platform — E2E UX Audit Module Map

This document divides the entire Rig monorepo into **14 vertical, feature-oriented modules** (`M01`–`M14`). Each module cuts end-to-end across every user surface (**Server/API → Client/Config → CLI & MCP → Web Dashboard → Rig Desktop**) so an audit agent pointed at any single module can trace real user journeys from entry point to completion and evaluate both **what works well** and **what is broken, confusing, or inconsistent**.

---

## Module Overview & Dependency Map

```mermaid
flowchart LR
  subgraph Foundation["Onboarding, Access & Shell"]
    M01["M01 Install, Setup & Access"]
    M02["M02 Auth, Account & 2FA"]
    M03["M03 Multi-Server & Desktop Shell"]
    M14["M14 Team, Branding, Audit & UI System"]
  end

  subgraph Compute["Workloads & Delivery"]
    M04["M04 Projects, Apps & Builds"]
    M05["M05 Local Deploys & Git Workspace"]
    M06["M06 GitHub & PR Previews"]
    M07["M07 Catalog & Container Adoption"]
    M08["M08 Domains, Proxy & Scale-to-Zero"]
  end

  subgraph ConfigOps["Config, Data & Operations"]
    M09["M09 Env Vars, Vault & .env Diff"]
    M10["M10 Declarative rig.toml & MCP Approvals"]
    M11["M11 Logs, Metrics, Alerts & Terminal"]
    M12["M12 Managed Databases & Backups"]
    M13["M13 Server Snapshots & Restore"]
  end

  M01 --> M02 --> M03
  M03 --> M04
  M04 --> M05
  M04 --> M06
  M04 --> M07
  M04 --> M08
  M04 --> M09 --> M10
  M04 --> M11
  M04 --> M12 --> M13
  M02 --> M14
```

### Quick Index & Surface Coverage Matrix

| ID | Module | Server / API | CLI | MCP | Web | Desktop | Audit Status |
| --- | --- | :---: | :---: | :---: | :---: | :---: | --- |
| **M01** | Server Install, First-Run Setup & Access Modes | Yes | Yes | — | Yes | Yes | Audited & Remediated ([report](./audit-m01-install-setup-access.md)) |
| **M02** | Auth, Account Security, 2FA & API Tokens | Yes | Yes | — | Yes | Yes | Audited & Remediated ([report](./audit-m02-auth-account-2fa.md)) |
| **M03** | Multi-Server Pairing, Transport & Desktop Shell | Yes | Yes | — | Yes | Yes | Audited & Remediated ([report](./audit-m03-multi-server-desktop-shell.md)) |
| **M04** | Projects, Apps Lifecycle & Build Pipelines | Yes | Yes | Yes | Yes | Yes | Audited & Remediated ([report](./audit-m04-projects-apps-builds.md)) |
| **M05** | Local-First Deploys (`rig up`) & Local Git Workspace | Yes | Yes | Yes | — | Yes | Audited & Remediated ([report](./audit-m05-local-deploys-git-workspace.md)) |
| **M06** | GitHub Integration, Auto-Deploy & PR Previews | Yes | Yes | — | Yes | Yes | Audited — Remediation Pending ([report](./audit-m06-github-previews.md)) |
| **M07** | App Catalog & Container Adoption (`rig adopt`) | Yes | Yes | Yes | Catalog | Catalog | Audited — Remediation Pending ([report](./audit-m07-catalog-adoption.md)) |
| **M08** | Domains, Caddy Reverse Proxy, TLS & Scale-to-Zero | Yes | Yes | Yes | Yes | Yes | Pending Audit |
| **M09** | Environment Variables, Vault Secrets & `.env` Diff | Yes | Yes | Yes | Yes | Yes | Pending Audit |
| **M10** | Declarative Topology (`rig.toml`), Drift & MCP Approvals | Yes | Yes | Yes | Partial | Yes | Pending Audit |
| **M11** | Observability: Logs, Metrics, Alerts & Container Shell | Yes | Yes | Yes | Yes | Yes | Pending Audit |
| **M12** | Managed Databases & Database Backups | Yes | Yes | Yes | Yes | Yes | Pending Audit |
| **M13** | Portable Server Snapshots, Reminders & Restore | Yes | Yes | Yes | — | Yes | Pending Audit |
| **M14** | Team RBAC, Branding, Audit Trail & Shared UI System | Yes | Yes | — | Yes | Yes | Pending Audit |

> [!TIP]
> Blank or `Partial` cells in the matrix are intentional audit targets: agents should determine whether an absence is a deliberate scope boundary (e.g. local folder browsing is Desktop/CLI-only) or an accidental parity gap (e.g. Web missing Snapshot export or Adoption UI).

---

## Standard Audit Rubric (Use for Every Module)

When dispatching an agent to a module, require it to evaluate these **6 dimensions**:

1. **First-Time & Happy-Path Ergonomics**: Can a new user accomplish the core task without reading source code? Are defaults smart, labels clear, and next actions obvious?
2. **Error, Empty & Recovery States**: What happens on invalid input, network loss, auth expiry, container/engine failures, or partial failures? Are errors actionable, or raw HTTP/Rust strings?
3. **Cross-Surface Parity & Consistency**: Do Server API, CLI, MCP, Web, and Desktop agree on terminology, defaults, validation rules, and capabilities?
4. **Scope & Safety Boundaries**: Do controls live at the right blast radius (Desktop vs Server vs Account vs Project vs App)? Are destructive actions guarded with clear confirmation and rollback/undo clarity?
5. **Latency, Feedback & Real-Time Freshness**: Do mutations show immediate loading/progress states, invalidate caches cleanly, and reflect SSE updates without manual reloads?
6. **Code-to-UX Integrity**: Are there dead buttons, unimplemented states, broken deep links, hardcoded assumptions, accessibility gaps (keyboard/focus/ARIA), or silent failures?

---

## Module Definitions

### M01 — Server Install, First-Run Setup & Access Modes
**User Goal**: Install Rig on a fresh Linux host (Docker or Podman), choose network/TLS exposure (`public`, `lan`, `tailscale`, `local`), initialize the first owner account with the one-time setup token, and inspect/change network access safely.

- **Key Files**:
  - **Packaging & Scripts**: [install.sh](file:///home/xlr8/code/rig/packaging/install.sh), [rig.service](file:///home/xlr8/code/rig/packaging/rig.service), [package.sh](file:///home/xlr8/code/rig/scripts/package.sh), [vm-test.sh](file:///home/xlr8/code/rig/scripts/vm-test.sh), [deploy-on-a-server.md](file:///home/xlr8/code/rig/docs/deploy-on-a-server.md)
  - **Server**: [main.rs](file:///home/xlr8/code/rig/crates/rig-server/src/main.rs), [setup.rs](file:///home/xlr8/code/rig/crates/rig-server/src/setup.rs), [wizard.rs](file:///home/xlr8/code/rig/crates/rig-server/src/wizard.rs), [access.rs](file:///home/xlr8/code/rig/crates/rig-server/src/access.rs), [routes/system.rs](file:///home/xlr8/code/rig/crates/rig-server/src/routes/system.rs)
  - **CLI**: [commands/setup.rs](file:///home/xlr8/code/rig/crates/rig-cli/src/commands/setup.rs), [commands/status.rs](file:///home/xlr8/code/rig/crates/rig-cli/src/commands/status.rs)
  - **Web**: [setup.tsx](file:///home/xlr8/code/rig/web/src/routes/setup.tsx), [network.tsx](file:///home/xlr8/code/rig/web/src/routes/_app/settings/network.tsx)
  - **Desktop**: General & Network tab in [SettingsView.tsx](file:///home/xlr8/code/rig/apps/desktop/src/components/SettingsView.tsx)
- **E2E Journeys to Audit**:
  1. Unattended & interactive install (`install.sh` with `--docker`, `--podman`, `--domain`, `--tls`, `--access`).
  2. First-boot setup token generation → claiming ownership via Web `/setup` vs `rig setup`.
  3. Switching/enforcing `--mode full|headless` and `--access public|lan|tailscale|local` (loopback enforcement, forwarded header rejection).
  4. Diagnosing network reachability, LAN/Tailscale IPs, and Caddy TLS readiness from Web & Desktop.

---

### M02 — Auth, Account Security, 2FA & Personal Access Tokens
**User Goal**: Sign in securely (with optional TOTP 2FA), manage personal profile/avatar and password, enroll/disable 2FA with recovery codes, and create/revoke personal API tokens for CLI/CI/MCP.

- **Key Files**:
  - **Server**: [auth.rs](file:///home/xlr8/code/rig/crates/rig-server/src/auth.rs), [totp.rs](file:///home/xlr8/code/rig/crates/rig-server/src/totp.rs), [crypto.rs](file:///home/xlr8/code/rig/crates/rig-server/src/crypto.rs), [routes/auth.rs](file:///home/xlr8/code/rig/crates/rig-server/src/routes/auth.rs), [routes/account.rs](file:///home/xlr8/code/rig/crates/rig-server/src/routes/account.rs)
  - **CLI**: [commands/auth.rs](file:///home/xlr8/code/rig/crates/rig-cli/src/commands/auth.rs), [commands/tokens.rs](file:///home/xlr8/code/rig/crates/rig-cli/src/commands/tokens.rs), [commands/context.rs](file:///home/xlr8/code/rig/crates/rig-cli/src/commands/context.rs), [config.rs](file:///home/xlr8/code/rig/crates/rig-cli/src/config.rs)
  - **Web**: [login.tsx](file:///home/xlr8/code/rig/web/src/routes/login.tsx), [auth-layout.tsx](file:///home/xlr8/code/rig/web/src/components/app/auth-layout.tsx), [account.tsx](file:///home/xlr8/code/rig/web/src/routes/_app/settings/account.tsx), [tokens.tsx](file:///home/xlr8/code/rig/web/src/routes/_app/settings/tokens.tsx), [image-picker.tsx](file:///home/xlr8/code/rig/web/src/components/app/image-picker.tsx), [user-avatar.tsx](file:///home/xlr8/code/rig/web/src/components/app/user-avatar.tsx)
  - **Desktop**: [AccountSettingsPanel.tsx](file:///home/xlr8/code/rig/apps/desktop/src/components/AccountSettingsPanel.tsx), [ImagePicker.tsx](file:///home/xlr8/code/rig/apps/desktop/src/components/ImagePicker.tsx), [MediaImage.tsx](file:///home/xlr8/code/rig/apps/desktop/src/components/MediaImage.tsx)
- **E2E Journeys to Audit**:
  1. Web login (including branded split-screen, CSRF cookie handling, invalid credentials, 2FA challenge, recovery code fallback, session expiry).
  2. CLI `rig login` / `rig logout` / multi-context switching (`rig context`) and `RIG_TOKEN` CI mode.
  3. Profile editing (display name, avatar presets, custom upload, image URL, reset) across Web and Desktop (including CSP-safe `fetch_media_data_url`).
  4. Password change & TOTP 2FA enrollment/QR/downloadable recovery codes/disable — verifying `auth.require_interactive` works on paired Desktop devices while blocking `kind = 'api'` tokens.
  5. API token creation (one-time secret display, role/scope clarity, expiration) and revocation.

---

### M03 — Multi-Server Pairing, Transport, Live Health & Desktop Shell
**User Goal**: Pair multiple Rig servers into Rig Desktop (including LAN servers with self-signed/internal TLS), switch servers instantaneously, stay notified of live incidents, and configure local Desktop preferences.

- **Key Files**:
  - **Shared Transport**: [rig-client/src/lib.rs](file:///home/xlr8/code/rig/crates/rig-client/src/lib.rs), [sse.rs](file:///home/xlr8/code/rig/crates/rig-client/src/sse.rs), [tls.rs](file:///home/xlr8/code/rig/crates/rig-client/src/tls.rs), [error.rs](file:///home/xlr8/code/rig/crates/rig-client/src/error.rs)
  - **Server**: [events.rs](file:///home/xlr8/code/rig/crates/rig-server/src/events.rs), [routes/devices.rs](file:///home/xlr8/code/rig/crates/rig-server/src/routes/devices.rs), [routes/events.rs](file:///home/xlr8/code/rig/crates/rig-server/src/routes/events.rs)
  - **CLI**: [commands/devices.rs](file:///home/xlr8/code/rig/crates/rig-cli/src/commands/devices.rs)
  - **Desktop Rust Core**: [lib.rs](file:///home/xlr8/code/rig/apps/desktop/src-tauri/src/lib.rs), [commands.rs](file:///home/xlr8/code/rig/apps/desktop/src-tauri/src/commands.rs), [connection.rs](file:///home/xlr8/code/rig/apps/desktop/src-tauri/src/connection.rs), [keychain.rs](file:///home/xlr8/code/rig/apps/desktop/src-tauri/src/keychain.rs), [registry.rs](file:///home/xlr8/code/rig/apps/desktop/src-tauri/src/registry.rs)
  - **Desktop UI**: [App.tsx](file:///home/xlr8/code/rig/apps/desktop/src/App.tsx), [ServerRail.tsx](file:///home/xlr8/code/rig/apps/desktop/src/components/ServerRail.tsx), [AddServerModal.tsx](file:///home/xlr8/code/rig/apps/desktop/src/components/AddServerModal.tsx), [DesktopSettingsView.tsx](file:///home/xlr8/code/rig/apps/desktop/src/components/DesktopSettingsView.tsx), Devices tab in [SettingsView.tsx](file:///home/xlr8/code/rig/apps/desktop/src/components/SettingsView.tsx), [ipc.ts](file:///home/xlr8/code/rig/apps/desktop/src/lib/ipc.ts)
- **E2E Journeys to Audit**:
  1. Generating a pairing code (`rig devices` / Settings → Devices) → pairing in `AddServerModal` (plus token login fallback).
  2. Connecting to a LAN/internal-CA server: TLS certificate fingerprint prompt, pinning, and cert-change warning UX.
  3. Switching servers in `ServerRail`: `<100ms` cached snapshot feel, cancelling old log/terminal streams, live health dots, reconnect UX when offline.
  4. Device revocation on server → immediate SSE stream termination (`verify_still_valid`) and graceful Desktop re-auth UX.
  5. Desktop App Settings (`DesktopSettingsView`): theme, zoom, density, shortcuts, server reordering/removal, CLI detection, update checks, and performance diagnostics.

---

### M04 — Projects, Apps Lifecycle & Build Pipelines
**User Goal**: Organize workloads into projects, create apps using any supported source/builder (Dockerfile, Railpack, Static/SPA, Docker Compose, pre-built image), deploy/restart/stop/rollback with zero downtime, and manage resource limits, volumes, and deploy webhooks.

- **Key Files**:
  - **Server**: [deploy.rs](file:///home/xlr8/code/rig/crates/rig-server/src/deploy.rs), [compose.rs](file:///home/xlr8/code/rig/crates/rig-server/src/compose.rs), [railpack.rs](file:///home/xlr8/code/rig/crates/rig-server/src/railpack.rs), [static_site.rs](file:///home/xlr8/code/rig/crates/rig-server/src/static_site.rs), [runtime/mod.rs](file:///home/xlr8/code/rig/crates/rig-server/src/runtime/mod.rs), [runtime/docker.rs](file:///home/xlr8/code/rig/crates/rig-server/src/runtime/docker.rs), [routes/projects.rs](file:///home/xlr8/code/rig/crates/rig-server/src/routes/projects.rs), [routes/apps.rs](file:///home/xlr8/code/rig/crates/rig-server/src/routes/apps.rs), [routes/hooks.rs](file:///home/xlr8/code/rig/crates/rig-server/src/routes/hooks.rs)
  - **CLI & MCP**: [commands/projects.rs](file:///home/xlr8/code/rig/crates/rig-cli/src/commands/projects.rs), [commands/apps.rs](file:///home/xlr8/code/rig/crates/rig-cli/src/commands/apps.rs), [commands/deploy.rs](file:///home/xlr8/code/rig/crates/rig-cli/src/commands/deploy.rs), [commands/deployments.rs](file:///home/xlr8/code/rig/crates/rig-cli/src/commands/deployments.rs), [commands/webhook.rs](file:///home/xlr8/code/rig/crates/rig-cli/src/commands/webhook.rs), [ops/apps.rs](file:///home/xlr8/code/rig/crates/rig-cli/src/ops/apps.rs), [ops/projects.rs](file:///home/xlr8/code/rig/crates/rig-cli/src/ops/projects.rs), [ops/deployments.rs](file:///home/xlr8/code/rig/crates/rig-cli/src/ops/deployments.rs), MCP tools (`list_projects`, `list_apps`, `get_app`, `deploy_app`, `start_app`, `restart_app`, `stop_app`, `rollback_app`, `list_deployments`, `cancel_deployment`)
  - **Web**: [index.tsx](file:///home/xlr8/code/rig/web/src/routes/_app/index.tsx), [projects/index.tsx](file:///home/xlr8/code/rig/web/src/routes/_app/projects/index.tsx), [projects/$projectId.tsx](file:///home/xlr8/code/rig/web/src/routes/_app/projects/$projectId.tsx), [apps/$appId.tsx](file:///home/xlr8/code/rig/web/src/routes/_app/apps/$appId.tsx), [apps/$appId/index.tsx](file:///home/xlr8/code/rig/web/src/routes/_app/apps/$appId/index.tsx), [deployments.tsx](file:///home/xlr8/code/rig/web/src/routes/_app/apps/$appId/deployments.tsx), [settings.tsx](file:///home/xlr8/code/rig/web/src/routes/_app/apps/$appId/settings.tsx), [new-app-dialog.tsx](file:///home/xlr8/code/rig/web/src/components/app/new-app-dialog.tsx), [project-dialogs.tsx](file:///home/xlr8/code/rig/web/src/components/app/project-dialogs.tsx)
  - **Desktop**: [OverviewView.tsx](file:///home/xlr8/code/rig/apps/desktop/src/components/OverviewView.tsx), [AppsView.tsx](file:///home/xlr8/code/rig/apps/desktop/src/components/AppsView.tsx), [ProjectDialogs.tsx](file:///home/xlr8/code/rig/apps/desktop/src/components/ProjectDialogs.tsx)
- **E2E Journeys to Audit**:
  1. Overview triage: spotting crashed/failed/degraded workloads first and jumping straight to action.
  2. Project create, rename/edit, and delete (including safe migration or warning when databases/apps exist inside).
  3. App creation wizard across all 5 build types (`auto`, `dockerfile`, `compose`, `railpack`, `spa`) and Docker images; clarity of required vs optional fields.
  4. Full deploy lifecycle: queue → build → health-check swap → live; cancelling mid-build; rollback to an earlier image; start/stop/restart; Compose multi-service status display.
  5. App Settings: CPU (`cpu_millis`) & memory limits, persistent volumes, health-check path, deploy webhook reveal/rotate/trigger.

---

### M05 — Local-First Deploys (`rig up`) & Local Git Workspace
**User Goal**: Deploy a local directory or pre-compiled Linux ELF binary straight from a developer's laptop with zero Git push, inspect local Git status/diffs/branches in Desktop, and monitor local/remote build streaming.

- **Key Files**:
  - **Server**: [uploads.rs](file:///home/xlr8/code/rig/crates/rig-server/src/uploads.rs), [routes/uploads.rs](file:///home/xlr8/code/rig/crates/rig-server/src/routes/uploads.rs)
  - **CLI & MCP**: [commands/up.rs](file:///home/xlr8/code/rig/crates/rig-cli/src/commands/up.rs), [ops/up.rs](file:///home/xlr8/code/rig/crates/rig-cli/src/ops/up.rs), [commands/link.rs](file:///home/xlr8/code/rig/crates/rig-cli/src/commands/link.rs), [link.rs](file:///home/xlr8/code/rig/crates/rig-cli/src/link.rs), MCP `deploy_local`
  - **Desktop**: [local_git.rs](file:///home/xlr8/code/rig/apps/desktop/src-tauri/src/local_git.rs), [LocalReposView.tsx](file:///home/xlr8/code/rig/apps/desktop/src/components/LocalReposView.tsx), [LocalGitPanel.tsx](file:///home/xlr8/code/rig/apps/desktop/src/components/LocalGitPanel.tsx), [DeployModal.tsx](file:///home/xlr8/code/rig/apps/desktop/src/components/DeployModal.tsx), [LocalBuildLogPanel.tsx](file:///home/xlr8/code/rig/apps/desktop/src/components/LocalBuildLogPanel.tsx), [localBuilds.ts](file:///home/xlr8/code/rig/apps/desktop/src/lib/localBuilds.ts)
- **E2E Journeys to Audit**:
  1. `rig up` in an unlinked directory (auto-detection, `.gitignore`/`.dockerignore` filtering, blob deduplication, `--remote-build` vs local build).
  2. Pre-compiled ELF binary deploy (`rig up --binary` / scratch/distroless wrap) and error handling on wrong architecture or non-ELF file.
  3. Linking local folders (`rig link` / Desktop `LocalReposView`) → inspecting Git branch/dirty state → launching `DeployModal` → live stage progress in `LocalBuildLogPanel`.
  4. Re-deploying after small edits: speed of delta upload, cancellation, and error surfacing when local Docker/Podman is missing.

---

### M06 — GitHub Integration, Auto-Deploy & PR Previews
**User Goal**: Connect a GitHub App to the server, pick repositories and branches without pasting URLs/tokens manually, trigger automatic deploys on push (via webhook or polling fallback), and spin up/tear down ephemeral PR preview environments.

- **Key Files**:
  - **Server**: [github.rs](file:///home/xlr8/code/rig/crates/rig-server/src/github.rs) (incl. branch poller), [previews.rs](file:///home/xlr8/code/rig/crates/rig-server/src/previews.rs), [routes/github.rs](file:///home/xlr8/code/rig/crates/rig-server/src/routes/github.rs), [routes/previews.rs](file:///home/xlr8/code/rig/crates/rig-server/src/routes/previews.rs), [github-mock.py](file:///home/xlr8/code/rig/scripts/github-mock.py)
  - **CLI**: [commands/github.rs](file:///home/xlr8/code/rig/crates/rig-cli/src/commands/github.rs), `previews` subcommands in [commands/spec.rs](file:///home/xlr8/code/rig/crates/rig-cli/src/commands/spec.rs)
  - **Web**: [settings/github/index.tsx](file:///home/xlr8/code/rig/web/src/routes/_app/settings/github/index.tsx), [settings/github/callback.tsx](file:///home/xlr8/code/rig/web/src/routes/_app/settings/github/callback.tsx), [apps/$appId/previews.tsx](file:///home/xlr8/code/rig/web/src/routes/_app/apps/$appId/previews.tsx)
  - **Desktop**: [github_oauth.rs](file:///home/xlr8/code/rig/apps/desktop/src-tauri/src/github_oauth.rs), [GithubConnectPanel.tsx](file:///home/xlr8/code/rig/apps/desktop/src/components/GithubConnectPanel.tsx), [PreviewsPanel.tsx](file:///home/xlr8/code/rig/apps/desktop/src/components/PreviewsPanel.tsx)
- **E2E Journeys to Audit**:
  1. Connecting GitHub App from Web (manifest flow + callback) vs Desktop (OAuth/external browser handoff) and disconnecting cleanly.
  2. Creating an app from a GitHub repo: repository search, branch list, private repo access, and stale installation refresh.
  3. Push-to-deploy via GitHub webhook vs LAN/firewalled server fallback polling (`github.rs`), verifying status feedback.
  4. PR preview lifecycle: enabling previews on an app, viewing preview URL/status/logs, manual create/destroy, and cleanup when PR closes.

---

### M07 — App Catalog & Container Adoption (`rig adopt`)
**User Goal**: Either deploy a curated self-hosted app in one click from the Catalog (with auto-generated secrets and volumes) OR migrate an existing running Docker/Podman/Compose/Coolify/Dokploy container into Rig without data loss or downtime.

- **Key Files**:
  - **Catalog**: [web/src/lib/catalog.ts](file:///home/xlr8/code/rig/web/src/lib/catalog.ts), [web/src/routes/_app/catalog.tsx](file:///home/xlr8/code/rig/web/src/routes/_app/catalog.tsx), [apps/desktop/src/lib/catalog.ts](file:///home/xlr8/code/rig/apps/desktop/src/lib/catalog.ts), [apps/desktop/src/components/CatalogView.tsx](file:///home/xlr8/code/rig/apps/desktop/src/components/CatalogView.tsx)
  - **Adoption**: [adopt.rs](file:///home/xlr8/code/rig/crates/rig-server/src/adopt.rs), [routes/adopt.rs](file:///home/xlr8/code/rig/crates/rig-server/src/routes/adopt.rs), [quadlet.rs](file:///home/xlr8/code/rig/crates/rig-config/src/quadlet.rs), [commands/adopt.rs](file:///home/xlr8/code/rig/crates/rig-cli/src/commands/adopt.rs), MCP tools (`discover_containers`, `preview_adopt`, `adopt_container`)
- **E2E Journeys to Audit**:
  1. Browsing/filtering the 17 Catalog templates on Web and Desktop (checking whether `web/src/lib/catalog.ts` and `apps/desktop/src/lib/catalog.ts` have drifted!).
  2. One-click Catalog install: project selection, secret auto-generation, volume attachment, post-install landing experience and credentials visibility.
  3. Container adoption (`rig adopt`): discovering unmanaged containers, verifying suspected secrets are masked in discovery output, inspecting dry-run `rig.toml` + Podman Quadlet preview, executing adoption with mount preservation, and verifying automatic rollback when health check fails.
  4. **Parity check**: Does Web or Desktop expose `rig adopt` yet, or is it CLI/MCP-only? Should it be surfaced?

---

### M08 — Domains, Reverse Proxy (Caddy), TLS & Scale-to-Zero
**User Goal**: Attach custom domains with automatic HTTPS (public, LAN internal CA, Tailscale, or HTTP-only), route multi-service Compose apps, and configure idle scale-to-zero so sleeping apps wake cleanly on incoming HTTP traffic.

- **Key Files**:
  - **Server**: [proxy.rs](file:///home/xlr8/code/rig/crates/rig-server/src/proxy.rs), [activator.rs](file:///home/xlr8/code/rig/crates/rig-server/src/activator.rs), domain endpoints in [routes/apps.rs](file:///home/xlr8/code/rig/crates/rig-server/src/routes/apps.rs)
  - **CLI & MCP**: [commands/domains.rs](file:///home/xlr8/code/rig/crates/rig-cli/src/commands/domains.rs), [commands/open.rs](file:///home/xlr8/code/rig/crates/rig-cli/src/commands/open.rs), MCP tools (`list_domains`, `add_domain`, `remove_domain`)
  - **Web**: [apps/$appId/domains.tsx](file:///home/xlr8/code/rig/web/src/routes/_app/apps/$appId/domains.tsx)
  - **Desktop**: Domains tab in [AppsView.tsx](file:///home/xlr8/code/rig/apps/desktop/src/components/AppsView.tsx), sleep/idle controls in [TopologyView.tsx](file:///home/xlr8/code/rig/apps/desktop/src/components/TopologyView.tsx)
- **E2E Journeys to Audit**:
  1. Adding/removing custom domains, validation of hostnames/conflicts/ports, choosing `tls_mode` (`auto`, `internal`, `off`, `tailscale`) and `access` (`public`, `lan`, `tailscale`).
  2. Caddy synchronization feedback: what does the user see if Caddy is unreachable, DNS isn't pointed yet, or ACME fails?
  3. Compose service-targeted routing (`0019_compose_domains_and_routing.sql`) — clarity of picking which Compose service receives traffic.
  4. Idle scale-to-zero: configuring sleep timeout, verifying container sleeps, hitting `/__rig/wake/{app_id}` cold-start UX (latency, retries, error page if wake fails).

---

### M09 — Environment Variables, Vault Secrets & `.env` Diffing
**User Goal**: Manage plaintext and encrypted app environment variables safely, share project-level vault secrets (`vault:SECRET_NAME`), and sync/diff local `.env` files against server state without leaking secrets.

- **Key Files**:
  - **Server**: [routes/secrets.rs](file:///home/xlr8/code/rig/crates/rig-server/src/routes/secrets.rs), env endpoints in [routes/apps.rs](file:///home/xlr8/code/rig/crates/rig-server/src/routes/apps.rs), [crypto.rs](file:///home/xlr8/code/rig/crates/rig-server/src/crypto.rs), [seal.rs](file:///home/xlr8/code/rig/crates/rig-client/src/seal.rs), [secrets.rs](file:///home/xlr8/code/rig/crates/rig-config/src/secrets.rs)
  - **CLI & MCP**: [commands/env.rs](file:///home/xlr8/code/rig/crates/rig-cli/src/commands/env.rs), [ops/env.rs](file:///home/xlr8/code/rig/crates/rig-cli/src/ops/env.rs), [commands/spec.rs](file:///home/xlr8/code/rig/crates/rig-cli/src/commands/spec.rs) (`secrets`), MCP tools (`list_env`, `set_env`)
  - **Web**: [apps/$appId/environment.tsx](file:///home/xlr8/code/rig/web/src/routes/_app/apps/$appId/environment.tsx), [project-config-panels.tsx](file:///home/xlr8/code/rig/web/src/components/app/project-config-panels.tsx)
  - **Desktop**: [env_diff.rs](file:///home/xlr8/code/rig/apps/desktop/src-tauri/src/env_diff.rs), [EnvDiffPanel.tsx](file:///home/xlr8/code/rig/apps/desktop/src/components/EnvDiffPanel.tsx), [SecretsPanel.tsx](file:///home/xlr8/code/rig/apps/desktop/src/components/SecretsPanel.tsx), Env tab in [AppsView.tsx](file:///home/xlr8/code/rig/apps/desktop/src/components/AppsView.tsx)
- **E2E Journeys to Audit**:
  1. Adding, bulk-importing (`.env` paste), editing, masking/revealing, and deleting app env vars — clarity that changes require redeploy to take effect.
  2. MCP secret boundary: verifying `list_env` strictly masks secrets and never exposes plaintext values.
  3. Desktop `.env` diff workflow (`EnvDiffPanel`): comparing local `.env` with server env, masking secret diffs, selectively pushing/pulling keys.
  4. Project vault secrets (`SecretsPanel` / `rig secrets`): creating/rotating `vault:KEY` references, wiring into `rig.toml`, and handling missing vault references at plan/deploy time.

---

### M10 — Declarative Topology (`rig.toml`), Revisions, Drift & MCP Approvals
**User Goal**: Manage a project declaratively with `rig.toml` v2, preview structured plans and RAM budgets before applying, resolve 3-way conflicts between local files and live server revisions, detect runtime drift, and review/approve AI agent config plans.

- **Key Files**:
  - **Config Engine**: [rig-config/src/](file:///home/xlr8/code/rig/crates/rig-config/src/lib.rs) (`parse.rs`, `schema.rs`, `detect.rs`, `canonical.rs`, `diff.rs`, `merge.rs`, `patch.rs`, `units.rs`, `quadlet.rs`), [rig-api/src/spec.rs](file:///home/xlr8/code/rig/crates/rig-api/src/spec.rs)
  - **Server**: [spec_service.rs](file:///home/xlr8/code/rig/crates/rig-server/src/spec_service.rs), [budget.rs](file:///home/xlr8/code/rig/crates/rig-server/src/budget.rs), [routes/spec.rs](file:///home/xlr8/code/rig/crates/rig-server/src/routes/spec.rs)
  - **CLI & MCP**: [commands/spec.rs](file:///home/xlr8/code/rig/crates/rig-cli/src/commands/spec.rs) (`init`, `plan`, `apply`, `pull`, `drift`, `config`, `export`, `cache`), MCP tools (`rig_read_config`, `rig_plan_config`, `rig_check_drift`, `rig_apply_config`)
  - **Web**: [project-config-panels.tsx](file:///home/xlr8/code/rig/web/src/components/app/project-config-panels.tsx), [projects/$projectId.tsx](file:///home/xlr8/code/rig/web/src/routes/_app/projects/$projectId.tsx)
  - **Desktop**: [spec_sync.rs](file:///home/xlr8/code/rig/apps/desktop/src-tauri/src/spec_sync.rs), [TopologyView.tsx](file:///home/xlr8/code/rig/apps/desktop/src/components/TopologyView.tsx), [ConflictResolverModal.tsx](file:///home/xlr8/code/rig/apps/desktop/src/components/ConflictResolverModal.tsx), [ApprovalInbox.tsx](file:///home/xlr8/code/rig/apps/desktop/src/components/ApprovalInbox.tsx)
- **E2E Journeys to Audit**:
  1. `rig init` framework auto-detection (Next.js, Vite, Nest, FastAPI, Flask, Django) → generated `rig.toml` accuracy.
  2. `rig plan` / `rig apply` / `rig pull` cycle: diff readability, RAM budget warnings/blocks, plan TTL (15m) expiration UX, and revision revert.
  3. 3-way conflict resolution in `ConflictResolverModal` when local `rig.toml` and server head diverge.
  4. Runtime drift detection (`rig drift` / Topology → Drift) and remediation clarity.
  5. AI/MCP Approval Gate: configuring MCP policy, an AI agent proposing a plan via `rig_plan_config` / `rig_apply_config`, and a human reviewing/approving/rejecting in `ApprovalInbox` (and Web).

---

### M11 — Observability: Live Logs, Metrics, Alerts & Interactive Terminal
**User Goal**: Diagnose live apps and deployments at zero friction via high-throughput streaming logs, historical CPU/memory/network charts, proactive alert notifications (Slack/Discord/webhooks), and an interactive container shell.

- **Key Files**:
  - **Server**: [metrics.rs](file:///home/xlr8/code/rig/crates/rig-server/src/metrics.rs), [alerts.rs](file:///home/xlr8/code/rig/crates/rig-server/src/alerts.rs), [routes/metrics.rs](file:///home/xlr8/code/rig/crates/rig-server/src/routes/metrics.rs), [routes/alerts.rs](file:///home/xlr8/code/rig/crates/rig-server/src/routes/alerts.rs), [routes/terminal.rs](file:///home/xlr8/code/rig/crates/rig-server/src/routes/terminal.rs), log streaming in [routes/apps.rs](file:///home/xlr8/code/rig/crates/rig-server/src/routes/apps.rs)
  - **CLI & MCP**: [commands/logs.rs](file:///home/xlr8/code/rig/crates/rig-cli/src/commands/logs.rs), [commands/exec.rs](file:///home/xlr8/code/rig/crates/rig-cli/src/commands/exec.rs), [commands/metrics.rs](file:///home/xlr8/code/rig/crates/rig-cli/src/commands/metrics.rs), [commands/alerts.rs](file:///home/xlr8/code/rig/crates/rig-cli/src/commands/alerts.rs), MCP tools (`app_logs`, `deployment_logs`, `get_metrics`)
  - **Web**: [apps/$appId/logs.tsx](file:///home/xlr8/code/rig/web/src/routes/_app/apps/$appId/logs.tsx), [apps/$appId/terminal.tsx](file:///home/xlr8/code/rig/web/src/routes/_app/apps/$appId/terminal.tsx), [settings/alerts.tsx](file:///home/xlr8/code/rig/web/src/routes/_app/settings/alerts.tsx), [log-viewer.tsx](file:///home/xlr8/code/rig/web/src/components/app/log-viewer.tsx), [use-log-stream.ts](file:///home/xlr8/code/rig/web/src/hooks/use-log-stream.ts), [terminal.tsx](file:///home/xlr8/code/rig/web/src/components/app/terminal.tsx), [usage.tsx](file:///home/xlr8/code/rig/web/src/components/app/usage.tsx), [disk-banner.tsx](file:///home/xlr8/code/rig/web/src/components/app/disk-banner.tsx)
  - **Desktop**: [log_engine.rs](file:///home/xlr8/code/rig/apps/desktop/src-tauri/src/log_engine.rs), [terminal.rs](file:///home/xlr8/code/rig/apps/desktop/src-tauri/src/terminal.rs), [LogStreamView.tsx](file:///home/xlr8/code/rig/apps/desktop/src/components/LogStreamView.tsx), [UsagePanel.tsx](file:///home/xlr8/code/rig/apps/desktop/src/components/UsagePanel.tsx), [TerminalTabs.tsx](file:///home/xlr8/code/rig/apps/desktop/src/components/TerminalTabs.tsx), Alerts tab in [SettingsView.tsx](file:///home/xlr8/code/rig/apps/desktop/src/components/SettingsView.tsx)
- **E2E Journeys to Audit**:
  1. Live runtime & build logs: ANSI colors, search/grep, pause/follow auto-scroll, font size/line-wrap preferences, SSE resume after disconnect, and WebKitGTK performance under burst load (`>= 5,000 lines/s` benchmark).
  2. Metrics (`1h` / `6h` / `24h`) for Host, App, and Database: chart legibility, empty/insufficient-data state, `tabular-nums`, hover/tooltip clarity, and `rig top` TUI ergonomics.
  3. Container shell (`TerminalTabs` / Web `terminal.tsx` / `rig exec`): PTY resize, multi-tab management, disconnect/reconnect state, and stopped-container error message.
  4. Alert channels: adding/editing/testing/deleting webhook/Slack/Discord targets across all 5 event types (`deploy_failed`, `app_crashed`, `app_down`, `disk_low`, `backup_failed`) + `disk-banner.tsx` warning clarity.

---

### M12 — Managed Databases & Database Backups
**User Goal**: Provision and operate managed PostgreSQL, MySQL, MariaDB, Redis, and MongoDB instances, copy internal connection URLs, monitor usage, and create/download/restore/delete database backups safely.

- **Key Files**:
  - **Server**: [databases.rs](file:///home/xlr8/code/rig/crates/rig-server/src/databases.rs), [backups.rs](file:///home/xlr8/code/rig/crates/rig-server/src/backups.rs), [routes/databases.rs](file:///home/xlr8/code/rig/crates/rig-server/src/routes/databases.rs)
  - **CLI & MCP**: [commands/databases.rs](file:///home/xlr8/code/rig/crates/rig-cli/src/commands/databases.rs), [commands/backup.rs](file:///home/xlr8/code/rig/crates/rig-cli/src/commands/backup.rs), [ops/databases.rs](file:///home/xlr8/code/rig/crates/rig-cli/src/ops/databases.rs), MCP tools (`list_databases`, `create_database`, `start_database`, `stop_database`, `delete_database`, `list_backups`, `create_backup`, `restore_backup`, `delete_backup`)
  - **Web**: [databases/index.tsx](file:///home/xlr8/code/rig/web/src/routes/_app/databases/index.tsx), [new-database-dialog.tsx](file:///home/xlr8/code/rig/web/src/components/app/new-database-dialog.tsx), [backups-sheet.tsx](file:///home/xlr8/code/rig/web/src/components/app/backups-sheet.tsx)
  - **Desktop**: [DatabasesView.tsx](file:///home/xlr8/code/rig/apps/desktop/src/components/DatabasesView.tsx), streaming backup download in [commands.rs](file:///home/xlr8/code/rig/apps/desktop/src-tauri/src/commands.rs)
- **E2E Journeys to Audit**:
  1. Provisioning each of the 5 engines (`postgres`, `mysql`, `mariadb`, `redis`, `mongodb`): version selection, startup progress, and failure recovery.
  2. Retrieving and copying connection strings (internal hostname vs external exposure clarity) and wiring into an app.
  3. Stop/Start/Delete database flows: clarity that `stop` preserves data while `delete` destroys data and backups.
  4. Backup lifecycle: creating a dump while running, streaming download to local disk (native save dialog on Desktop vs browser download on Web), restoring over live data (confirmation strength), and deleting old dumps.

---

### M13 — Portable Server Snapshots, Reminders & Cross-Server Restore
**User Goal**: Export an entire Rig server (branding, projects, apps, decrypted-for-portability secrets, domains, volumes, alerts, DB dumps, optional GitHub App) into a single plaintext or passphrase-encrypted archive, receive periodic backup reminders, dry-run inspect conflicts, and restore cleanly onto any other Rig server.

- **Key Files**:
  - **Server**: [snapshot.rs](file:///home/xlr8/code/rig/crates/rig-server/src/snapshot.rs), [routes/snapshot.rs](file:///home/xlr8/code/rig/crates/rig-server/src/routes/snapshot.rs)
  - **Client**: Snapshot streaming methods in [rig-client/src/lib.rs](file:///home/xlr8/code/rig/crates/rig-client/src/lib.rs)
  - **CLI & MCP**: [commands/snapshot.rs](file:///home/xlr8/code/rig/crates/rig-cli/src/commands/snapshot.rs), MCP tools (`export_server_snapshot`, `inspect_server_snapshot`, `restore_server_snapshot`)
  - **Desktop**: [ServerSnapshotPanel.tsx](file:///home/xlr8/code/rig/apps/desktop/src/components/ServerSnapshotPanel.tsx), reminder ticker in [apps/desktop/src-tauri/src/lib.rs](file:///home/xlr8/code/rig/apps/desktop/src-tauri/src/lib.rs), `BackupReminder` persistence in [registry.rs](file:///home/xlr8/code/rig/apps/desktop/src-tauri/src/registry.rs), overdue banner in [OverviewView.tsx](file:///home/xlr8/code/rig/apps/desktop/src/components/OverviewView.tsx)
- **E2E Journeys to Audit**:
  1. Snapshot export with toggle combinations (`include_databases`, `include_alerts`, `include_github`, passphrase encryption vs plaintext) and streaming progress/file-save UX.
  2. Periodic backup reminders on Desktop: configuring schedule (daily/weekly/biweekly/monthly/custom), 24h snooze, Overview due banner, and OS notification click-through.
  3. Dry-run inspect (`inspect_server_snapshot` / Desktop preview): wrong passphrase error handling, conflict listing, warnings, and archive metadata clarity.
  4. Cross-server restore (`merge` vs `replace`): destructive warning clarity for `replace`, secret re-encryption under target `master.key`, preservation of target users/sessions/devices, and post-restore app redeploy status.
  5. **Parity check**: Web dashboard currently lacks Snapshot UI (`Settings → Backup & Restore` is Desktop/CLI/MCP only) — evaluate whether Web admins need it or a clear pointer.

---

### M14 — Team RBAC, Workspace Branding, Audit Trail & Shared UI System
**User Goal**: Customize workspace identity (org name, logo, accent, environment badge), manage team members and roles (`viewer`, `developer`, `admin`, `owner`), audit all actions, and navigate cleanly across Web and Desktop using a cohesive, accessible design system (`@rig/ui`, Command Palette, personal preferences).

- **Key Files**:
  - **Server**: [routes/org.rs](file:///home/xlr8/code/rig/crates/rig-server/src/routes/org.rs), [routes/members.rs](file:///home/xlr8/code/rig/crates/rig-server/src/routes/members.rs), [routes/mod.rs](file:///home/xlr8/code/rig/crates/rig-server/src/routes/mod.rs) (OpenAPI / Scalar `/api/docs`), [dashboard.rs](file:///home/xlr8/code/rig/crates/rig-server/src/dashboard.rs)
  - **CLI**: [commands/members.rs](file:///home/xlr8/code/rig/crates/rig-cli/src/commands/members.rs), [commands/audit.rs](file:///home/xlr8/code/rig/crates/rig-cli/src/commands/audit.rs), [commands/completions.rs](file:///home/xlr8/code/rig/crates/rig-cli/src/commands/completions.rs)
  - **Shared UI Library**: [packages/ui/src/](file:///home/xlr8/code/rig/packages/ui/src/styles.css) (`app/*`, `components/*`, `hooks/*`, `lib/*`)
  - **Web**: [settings/general.tsx](file:///home/xlr8/code/rig/web/src/routes/_app/settings/general.tsx), [settings/team.tsx](file:///home/xlr8/code/rig/web/src/routes/_app/settings/team.tsx), [settings/audit.tsx](file:///home/xlr8/code/rig/web/src/routes/_app/settings/audit.tsx), [app-sidebar.tsx](file:///home/xlr8/code/rig/web/src/components/app/app-sidebar.tsx), [command-menu.tsx](file:///home/xlr8/code/rig/web/src/components/app/command-menu.tsx), [branding.tsx](file:///home/xlr8/code/rig/web/src/lib/branding.tsx), [preferences.tsx](file:///home/xlr8/code/rig/web/src/lib/preferences.tsx), [nav.ts](file:///home/xlr8/code/rig/web/src/lib/nav.ts)
  - **Desktop**: General, Team, and Audit tabs in [SettingsView.tsx](file:///home/xlr8/code/rig/apps/desktop/src/components/SettingsView.tsx), [CommandPalette.tsx](file:///home/xlr8/code/rig/apps/desktop/src/components/CommandPalette.tsx), [preferences.tsx](file:///home/xlr8/code/rig/apps/desktop/src/lib/preferences.tsx), [ErrorBoundary.tsx](file:///home/xlr8/code/rig/apps/desktop/src/components/ErrorBoundary.tsx)
- **E2E Journeys to Audit**:
  1. Organization branding: updating org name, custom logo upload/URL, accent color, and env badge → verifying propagation to sidebar, tab title/favicon, login page, and Desktop ServerRail.
  2. Team & RBAC: inviting/creating a member (temporary password handoff UX), changing roles, removing members, and verifying `viewer` / `developer` users see clean disabled/hidden states rather than broken 403 clicks.
  3. Audit log: filtering, pagination/search, readability of actor/action/target/timestamps, and coverage of sensitive mutations.
  4. Navigation & Design System polish: `⌘K` / `Ctrl+K` command menu completeness, keyboard focus & `Esc` behavior, light/dark contrast, corner/density/sidebar layout modes, orphan-free grid symmetry, and copy restraint (signal over prose).

---

## Copy-Paste Agent Audit Prompt Template

Point any audit agent at a module by pasting this prompt and swapping `<MXX>`:

```text
Audit Module <MXX> of the Rig platform using the module definition and rubric in:
/home/xlr8/code/rig/docs/audit/platform-audit-modules.md

Instructions:
1. Read every file listed for <MXX> across Server/API, Client/Config, CLI/MCP, Web, and Desktop (plus related migrations/tests).
2. Trace each listed E2E user journey step-by-step from the user's perspective — do not review files in isolation.
3. Also check Rig's architectural invariants in AGENTS.md and PRODUCT.md (scope boundaries, zero HTTP in Desktop webview, signal-only copy, WebKitGTK performance, safety confirmations).
4. Produce a structured audit report with:
   - **Summary Scorecard** (1–5 across: Happy Path, Error/Recovery, Cross-Surface Parity, Safety/Scope, Responsiveness, Polish/A11y)
   - **What's Working Well** (specific strengths worth preserving, with file:line citations)
   - **Issues Found** grouped by severity (`P0 Blocker`, `P1 High UX Friction`, `P2 Polish / Parity`), each with:
     - Surface(s) affected (`Server`, `CLI`, `MCP`, `Web`, `Desktop`)
     - Exact `file:line` references
     - User impact (what the user actually experiences)
     - Concrete recommended fix
   - **Cross-Surface Parity Table** (comparing capabilities & UX across CLI / MCP / Web / Desktop for this module)
5. Do not edit code — audit and report only.
```
