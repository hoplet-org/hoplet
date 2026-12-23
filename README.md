<p>
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/public/brand/hoplet-lockup-inverse.svg">
    <img src="docs/public/brand/hoplet-lockup.svg" alt="Hoplet" height="48">
  </picture>
</p>

# Hoplet

A self-hosted platform for deploying apps and databases on your own server.
It's one Rust binary with an embedded dashboard, a CLI (`hoplet`) and an MCP
server, with Caddy in front for domains and HTTPS. The full spec is in
[HOPLET.md](HOPLET.md).

## Put it on a server

Prebuilt GitHub release archives are not published yet. Build a release bundle from source on your laptop and install it on a supported `x86_64` Linux server (`systemd`, 1 GB host RAM recommended, 10 GB free disk).

**On your laptop** (requires `git`, Node.js with `pnpm`, and Docker or Podman with `ENGINE=podman`):

```sh
git clone https://github.com/ksaurav24/hoplet.git
cd hoplet
scripts/package.sh                      # -> dist/hoplet-0.0.1-x86_64-linux.tar.gz
scp dist/hoplet-0.0.1-x86_64-linux.tar.gz dist/hoplet-0.0.1-x86_64-linux.tar.gz.sha256 you@your-server:
```

Connect with `ssh you@your-server`, then run these commands on the server.

```sh
sha256sum -c hoplet-0.0.1-x86_64-linux.tar.gz.sha256 &&
  tar xzf hoplet-0.0.1-x86_64-linux.tar.gz &&
  cd hoplet-0.0.1-x86_64-linux &&
  sudo ./install.sh
```

Or pass unattended flags directly to `sudo ./install.sh` (e.g. `--podman`, `--docker`, `--mode full|headless`, `--domain hoplet.example.com`, `--tls auto|tailscale|internal|off`, `--access public|lan|tailscale|local`, `--yes`).

**Claim your server (within 30 minutes):** `install.sh` prints your dashboard HTTPS URL and a one-time setup token valid for 30 minutes. Open that URL in your browser (or run `hoplet setup <url>` for headless/local installs) and create your owner account before the token expires. See the [Build and install from source guide](https://hoplet.sauravcodes.in/docs/installation/#build-and-install-from-source) ([docs/content/docs/installation.mdx](docs/content/docs/installation.mdx)), the [Claim your server quickstart](https://hoplet.sauravcodes.in/docs/quickstart/#claim-the-server-and-create-the-owner-account) ([docs/content/docs/quickstart.mdx](docs/content/docs/quickstart.mdx)), and the full server walkthrough in [docs/deploy-on-a-server.md](docs/deploy-on-a-server.md).

## Source deploys, declarative `hoplet.toml` v2, local deploys & snapshots

- **Zero-config source deploys & 5 build strategies:** Deploy apps via `auto` detection, `Dockerfile`/`Containerfile`, pinned [Railpack](https://railpack.com), **Static / SPA** (exported and pre-compressed `.br`/`.zst`/`.gz` served directly by Caddy with 0 MB idle RAM and atomic ~50 ms symlink rollbacks), or multi-service **Docker Compose** stacks with service-targeted domain routing.
- **Declarative topology (`hoplet.toml` v2) & MCP approvals:** Describe projects, services, managed databases, RAM budgets, idle scale-to-zero sleep rules, previews, and `vault:` project secret references in `hoplet.toml` (`crates/hoplet-config`). Plan, apply, pull, and detect drift via `hoplet init|plan|apply|pull|drift|secrets|previews|config|export|cache`, Hoplet Desktop's **Topology** view (with 3-way conflict resolution and AI/MCP plan approval inbox), or MCP (`hoplet_read_config`, `hoplet_plan_config`, `hoplet_check_drift`, `hoplet_apply_config` — 48 tools total).
- **Deploy without Git (`hoplet up`):** Deploy a local project directory or a pre-compiled Linux ELF binary straight from your laptop with zero Git push required. Respects `.gitignore` and `.dockerignore`, deduplicates unchanged files and OCI layers via a content-addressed blob cache, validates ELF host architecture before upload, streams `zstd`-compressed deltas over Hoplet's API, wraps static/dynamic binaries automatically into `scratch`/`distroless` OCI images, and performs a health-checked zero-downtime swap.
- **One-click adopt (`hoplet adopt`):** Discover running Docker/Podman containers, Docker Compose stacks, or Coolify/Dokploy workloads, preview the generated `hoplet.toml` and Podman Quadlet (`.container` / `.network`) units before touching anything, encrypt detected secrets into Hoplet's vault, preserve exact host bind mounts and volumes in-place, and hand off traffic with automatic rollback on health-check failure.
- **Full portable server snapshots (`hoplet snapshot` & MCP):** Download a single portable `zstd` snapshot archive of an entire Hoplet server (organization branding & media, projects, apps, decrypted-for-portability env secrets, domains, volumes, alerts, live database dumps, and optional GitHub App) with optional Argon2id + XChaCha20-Poly1305 passphrase encryption. Inspect and restore snapshots onto **any** Hoplet server (`merge` or `replace` mode) — all secrets are automatically re-encrypted under the target server's `master.key` while preserving target users, sessions, and paired devices. Exposed via CLI (`hoplet snapshot download|inspect|restore`), Hoplet Desktop, and MCP (`export_server_snapshot`, `inspect_server_snapshot`, `restore_server_snapshot`).

## Hoplet Desktop (`apps/desktop`)

A native Tauri 2 multi-server desktop application (Linux, macOS, Windows) backed by `hoplet-client` with OS keychain token storage, pinned TLS certificates (with in-place certificate-rotation verification) for LAN servers, zero direct HTTP in the webview, and native Rust log/terminal streaming:

- **Multi-server switcher & live health rail:** Switch between paired servers in `< 100 ms` via cached read-only snapshots, live SSE event feeds, inline re-authentication if a device token is revoked, and native OS notifications.
- **Declarative Topology, Vault Secrets, Previews & MCP Approval Inbox:** Inspect and reconcile local `hoplet.toml` files against server revisions with 3-way conflict resolution, manage project-scoped `vault:` secrets, manage ephemeral preview environments, and approve or reject AI agent `hoplet.toml` plans.
- **App Catalog, Local Repos & full app lifecycle:** One-click deployment for 18 self-hosted Docker templates (auto-generated secrets & persistent volumes), GitHub App connect + repo/branch deploy, local folder discovery & cancellable local/remote builds, `.env` secret diffing, interactive xterm.js container shell, deploy webhook reveal/rotate, CPU core limits (`cpu_millis`), persistent volumes, role-aware RBAC controls, and project edit/delete dialogs (with safe database migration).
- **Historical metrics charts (`1h` / `6h` / `24h`):** Lightweight SVG area charts for CPU, memory, and network throughput across the host, individual apps, and managed databases.
- **Managed databases & local backup downloads:** Provision PostgreSQL, MySQL, MariaDB, Redis, and MongoDB, inspect usage metrics, and stream database backups directly to local disk via native save dialogs.
- **Server Snapshot Backup, Periodic Reminders & Cross-Server Restore (`Settings → Backup & Restore`):** Download encrypted or plaintext full-server snapshots, configure per-server periodic backup reminders (daily/weekly/biweekly/monthly/custom with 24h snooze, overview banner, and native OS notifications), dry-run inspect archives with conflict detection, and restore onto any paired Hoplet server.
- **Account, Sessions, 2FA, Network & Organization Branding:** Manage profile display name and avatar (12 presets, upload, URL, reset), active browser sessions, personal API tokens, password & TOTP 2FA enrollment/recovery codes, dashboard domain & access modes (`public`/`lan`/`tailscale`/`local`), organization logos, and environment badge colors.

## Dashboard & customization

- **Organization branding (`Settings → General`):** Set your organization name, upload a custom logo (PNG, JPEG, WebP, or GIF) or paste an HTTPS image link, choose a workspace brand accent color, and optionally add an environment badge (e.g. `Production`, `Staging`, `Homelab`). Branding automatically applies to the sidebar, browser tab title, favicon, and split-screen sign-in page.
- **Account profiles (`Account`):** Edit your display name and pick an avatar from 12 built-in presets, upload a photo (auto-cropped and resized), or paste an image URL.
- **Personal workspace preferences (`Account`):** Customize theme (`Light` / `Dark` / `System`), personal accent color override, UI density (`Default` / `Compact`), corner style (`Rounded` / `Sharp` / `Pill`), sidebar layout (`Classic` / `Floating` / `Inset`) with persisted collapse and hover-peek, pinned projects in the sidebar, default home page, timestamp format (relative vs. exact, local vs. UTC, 12h/24h), and log/terminal font size and line wrapping.

## Develop

| Command | What it does |
| --- | --- |
| `scripts/dev.sh` | Hoplet, a Caddy container and the Vite dev server, with hot reload (`ENGINE=podman` uses Podman) |
| `scripts/e2e.sh` | End-to-end API checks against local Docker (`OFFLINE=1` skips the network, `ENGINE=podman` uses Podman) |
| `pnpm test:web` | Browser flows with Playwright against a built dashboard (`apps/web`) |
| `scripts/vm-test.sh` | Installs the release bundle on a throwaway systemd "VM" and deploys an app (`VM_ENGINE=podman` tests Podman) |
| `pnpm gen:api` | Regenerates the TypeScript API types from the server's OpenAPI document |
| `pnpm dev:desktop` | Run Hoplet Desktop in dev mode (Vite HMR + native Tauri window) |
| `pnpm build:desktop && cargo test -p hoplet-desktop` | Typecheck/bundle Hoplet Desktop UI and run native Rust core unit tests |

Requirements: Rust (stable), Node with pnpm, Docker or Podman (4.9+), `curl` and `jq`.
Build the dashboard (`pnpm build:web`) before `cargo build`, because
the server embeds and pre-compresses `apps/web/dist` at build time.

## Project docs

- [CONTRIBUTING.md](CONTRIBUTING.md) — development setup, tests, and pull request guidelines
- [SECURITY.md](SECURITY.md) — vulnerability reporting and security properties
- [CODE_OF_CONDUCT.md](CODE_OF_CONDUCT.md) — community expectations
- [CHANGELOG.md](CHANGELOG.md) — release notes and unreleased changes
