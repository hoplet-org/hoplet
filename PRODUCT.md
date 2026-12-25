# Product

<!-- impeccable:product-schema 1 -->

## Platform

web

## Users

- **Solo developers and indie builders** deploying web apps, workers, static sites, Compose stacks, and managed databases on their own VPS or homelab.
- **Small engineering teams** operating multiple Hoplet servers across environments (production, staging, homelab) with role-based access control (`viewer`, `developer`, `admin`, `owner`), audit logs, and shared organization branding.
- **AI-assisted developers** driving deployments and infrastructure changes through the `hoplet` CLI, `hoplet mcp`, and chat apps connected over remote MCP, while reviewing and approving `hoplet.toml` config plans in Hoplet Desktop or the web dashboard.

## Product Purpose

Hoplet is a self-hosted control plane for deploying and operating applications and managed databases on your own Linux servers. It ships as one Rust server binary (`hoplet-server`) with SQLite and Caddy for automatic domains and TLS, alongside an embedded single-server web dashboard (`apps/web`), a Tauri 2 native multi-server desktop app (`apps/desktop`), and a unified CLI + MCP server (`hoplet-cli`).

Success means a developer can deploy from GitHub, a local folder (`hoplet up`), a pre-compiled binary, a container image, or a Docker Compose file with zero downtime, diagnose live container logs and shells without latency, and move or recover an entire server cleanly across machines.

## Positioning

- **Single-binary Rust control plane with native desktop ergonomics:** Minimal control-plane footprint on the server (`hoplet-server` + SQLite + Caddy) paired with a fast Tauri 2 multi-server desktop app (`< 1s` cold start, `< 150MB` idle RAM, `< 100ms` cached server switching, `>= 5,000 lines/s` virtualized log streaming).
- **Security and cross-server portability built into the core:** All client transport lives in `hoplet-client`; Hoplet Desktop never makes direct HTTP/WebSocket calls from the webview, persists device tokens only in the OS keychain and uses native session memory when it is unavailable, supports leaf TLS SHA-256 pinning for LAN/internal CA servers, gates AI agent `hoplet.toml` changes through configurable MCP approval policies, and exports passphrase-encrypted portable server snapshots (`HOPSNAP1` Argon2id + XChaCha20-Poly1305) restorable onto any Hoplet server.
- **Zero-downtime container ops and one-click adoption:** Supports both Docker and Podman (including Quadlet units) with health-checked swaps, zero workload downtime across Hoplet upgrades/reboots, and non-destructive `hoplet adopt` migration for existing Docker/Podman containers, Compose stacks, and Coolify/Dokploy workloads with automatic rollback on health-check failure.

## Operating Context

- **Multi-surface workflow:** Developers move seamlessly between terminal (`hoplet up`, `hoplet deploy`, `hoplet logs`, `hoplet snapshot`), AI coding agents (`hoplet mcp`), the embedded server web dashboard (`--mode full`), and Hoplet Desktop managing multiple paired servers (`public`, `lan`, `tailscale`, or `local` loopback access modes).
- **Declarative and live topology:** Projects reconcile between local `hoplet.toml` files and live server revisions with 3-way conflict resolution, vault secret references (`vault:SECRET_NAME`), host RAM budget tracking, scale-to-zero idle sleep, and runtime drift detection.
- **Data lifecycle:** Managed databases (`PostgreSQL`, `MySQL`, `MariaDB`, `Redis`, `MongoDB`) support on-demand backups, streaming local downloads, restores, and periodic full-server snapshot reminders with native desktop notifications.

## Capabilities and Constraints

- **Confirmed architecture invariants:**
  - Shared wire types in `crates/hoplet-api` and shared client transport in `crates/hoplet-client`.
  - Desktop webview (`apps/desktop/src/`) never calls `fetch()`, never opens browser WebSockets to Hoplet servers, and never handles bearer tokens; all network/log/terminal/Git/env-diff work runs in native Rust (`apps/desktop/src-tauri/`).
  - Heavy UI lists and logs must stay smooth on Linux WebKitGTK (virtualized logs via `@tanstack/react-virtual`, lightweight SVG charts, minimal CSS animations, no `backdrop-filter` blur on scrolling panes).
  - Strict 5-tier scope boundaries across Desktop App Local, Server/Workspace, Personal Account, Project, and Resource (App/Database) settings.
- **Terminology:** Consistent user-facing labels across surfaces: `Overview`, `Apps`, `Databases`, `Topology`, `Local Repos`, `Catalog`, `Settings`, `App Settings`.
- **Undecided product facts:** Pricing/commercial licensing tiers, hosted cloud offerings, and mobile companion apps are not established and must not be assumed or fabricated.

## Brand Commitments

- **Name:** Hoplet (`Hoplet Desktop`, `hoplet` CLI, `hoplet-server`).
- **Voice:** Direct, technical, signal-only operational language. Explain non-obvious constraints, consequences, and recovery steps plainly; avoid marketing fluff, hype, or filler prose.
- **Shared primitives:** Web dashboard and Hoplet Desktop share `@hoplet/ui` (`packages/ui`) and workspace branding (organization name, custom logo, environment badge).

## Evidence on Hand

- Product specification and developer guides: `README.md`, `HOPLET.md`, `AGENTS.md`, `apps/desktop/AGENTS.md`, `docs/deploy-on-a-server.md`.
- Working production codebase covering server, CLI, MCP, embedded web dashboard, shared UI library, and Tauri 2 desktop app (`crates/`, `apps/web/`, `packages/ui/`, `apps/desktop/`).
- **Absences (do not fabricate):** No external customer testimonials, case studies, third-party press quotes, or public marketing benchmarks exist in this repository.

## Product Principles

1. **Zero-bloat operational speed:** Every surface prioritizes instant feedback, keyboard efficiency, and low resource overhead over decorative complexity.
2. **Scope clarity builds trust:** Controls live strictly at their true blast radius (local machine vs. server vs. personal account vs. project vs. single workload) with explicit separation between instant toggles, saved forms, and destructive actions.
3. **Safety without friction:** High-risk changes (deletions, snapshot replacements, destructive MCP plans, TLS self-signed certificates) require explicit review or confirmation, while routine workflows stay one click or one shortcut away.
4. **Local-first and portable:** Users own their servers, code, secrets, and backups; nothing locks workloads into a single host or Git hosting provider.
5. **Signal over prose:** Surfaces lead with live health, counts, errors, and next actions; broken or degraded workloads always surface first.

## Accessibility & Inclusion

- Keyboard-first desktop and web operation: visible `:focus-visible` rings, platform-native shortcut labels (`⌘` on macOS, `Ctrl` on Linux/Windows), `Esc` dismisses overlays, semantic `<button>`/`<nav>`/`role="tab"` elements, and `aria-label` on all icon-only controls.
- WCAG AA text contrast across light and dark modes, `prefers-reduced-motion` compliance, and status indicators that never rely on color alone (dot + text label).
