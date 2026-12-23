# Changelog

All notable changes to this project are documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

First release (0.0.1). Not yet tagged.

### Changed

- Rig is now called Hoplet, with a new grasshopper logo and a black, white and grey look. The command is `hoplet` and the project file is `hoplet.toml`. The old `rig` command, `rig.toml`, `.rigignore`, `RIG_*` client variables, saved sign-ins and `rig_*` MCP tool names still work. `rig-server`, its service and its data folder keep their names, so existing servers need no migration.
- Removed accent colors.

### Added

#### Server (`rig-server`)

- Self-hosted deploy platform as a single Rust binary (Axum + SQLite) with an embedded React dashboard and Caddy for domains and automatic HTTPS.
- Run modes `--mode full|headless` and access modes `--access public|lan|tailscale|local`; `local` restricts API and dashboard requests to loopback peers.
- Docker and rootless Podman runtimes.
- Five build types: `auto`, `dockerfile`, `railpack`, `spa` (pre-compressed static files served directly by Caddy), and `compose` (multi-service stacks with service-targeted domain routing).
- Git and GitHub App deploys, deploy webhooks, health-checked zero-downtime deployments with rollback, and scale-to-zero for idle apps.
- Ephemeral preview environments.
- Managed databases (PostgreSQL, MySQL, MariaDB, Redis, MongoDB) with local backups and restore. `backups = { schedule, keep }` in `hoplet.toml` takes backups on a schedule and prunes old ones.
- Project vault secrets, per-app environment variables, domains, persistent volumes, CPU and RAM limits, alerts, and metrics history.
- Local-folder and binary deploys (`hoplet up`) and one-click adoption of running containers (`hoplet adopt`) with Podman Quadlet export.
- Data in paths an image declares with `VOLUME`, and in unnamed volumes of adopted containers, survives deploys, stops and restarts.
- Portable server snapshots (export, inspect, restore) with passphrase encryption. `hoplet snapshot download` and the MCP export refuse to save without one unless told to (`--unencrypted`, `allow_unencrypted`).
- Users, roles (`Viewer`, `Developer`, `Admin`, `Owner`), TOTP 2FA, API tokens, paired device tokens, and an audit log that names the token or device behind each action.
- Organization branding and per-user workspace preferences.

#### Declarative config (`rig-config`)

- `hoplet.toml` v2 for projects, services, databases, RAM budgets, scale-to-zero rules, previews, and `vault:` secret references.
- Format-preserving parser, framework auto-detection, 3-way merge, diff, and drift detection.
- Plan and apply through a single server write path with numbered revisions and optional human approval of MCP plans.

#### CLI and MCP (`rig-cli`)

- `hoplet` CLI covering setup, apps, databases, deployments, domains, env, backups, snapshots, and network and GitHub settings, plus `hoplet init|plan|apply|pull|drift|secrets|previews|config|export`.
- `hoplet mcp` stdio MCP server with 48 tools and a configurable apply-approval policy.

#### Hoplet Desktop (`apps/desktop`)

- Tauri 2 multi-server desktop app for Linux, macOS, and Windows.
- OS keychain token storage, native Rust networking (no direct HTTP from the webview), and pinned TLS certificates with in-place re-pinning.
- Topology view with 3-way conflict resolution, MCP approval inbox, previews, vault secrets, app catalog, local repository discovery, cancellable local builds, metrics charts, interactive terminal, and snapshot backup with periodic reminders.

#### Shared libraries and docs

- `rig-api` wire types and OpenAPI schemas, `rig-client` typed HTTP/SSE/WebSocket client, and `@rig/ui` component library.
- Fumadocs documentation site, an installer (`install.sh`) with an interactive wizard and flags, and a release-bundle script (`scripts/package.sh`).

#### Licensing

- Source-available under FSL-1.1-ALv2 (Functional Source License 1.1, Apache 2.0 future license).

### Known limitations

- S3-compatible remote backups are **not implemented**. Backups and snapshots are stored locally or downloaded.
