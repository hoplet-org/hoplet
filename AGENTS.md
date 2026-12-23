# Hoplet Monorepo — Agent & Developer Guide

## Workspace Layout

- `apps/web` — Embedded single-server React dashboard (`rig-web`) compiled and pre-compressed into `rig-server` (`apps/web/dist`) for `--mode full`. See `apps/web/README.md`.
- `apps/desktop` — Tauri 2 native multi-server desktop app (`rig-desktop`: `src-tauri/` Rust core + `src/` React/Tailwind/TanStack Virtual/xterm.js shell organized by `views/`, `panels/`, `modals/`, `components/`, `lib/`). See `apps/desktop/AGENTS.md`.
- `packages/ui` — Shared `@rig/ui` Fluid Functionalism component library, hooks, app primitives (`Logo`, `Page`, `Panel`, `Status`, `PasswordInput`), shared catalog data, and warm-graphite design tokens used by both `apps/web` and `apps/desktop`.
- `crates/rig-api` — Shared wire types and OpenAPI schemas (`utoipa`), including `hoplet.toml` v2 spec, plan, diff, budget, preview, and secret types (`src/spec.rs`). Single source of truth for REST/SSE payloads.
- `crates/rig-config` — Shared `hoplet.toml` v2 parser/renderer (`toml_edit` format-preserving), framework auto-detector (`detect.rs`), canonical normalizer, 3-way merger/differ/patcher, secret classifier, and Podman Quadlet exporter used by `rig-server`, `rig-cli`, and `apps/desktop`.
- `crates/rig-client` — Shared typed HTTP, resumable SSE, WebSocket, TLS-pinning (with explicit `TlsPinMismatch` detection), and sealed-box client (`src/seal.rs`) used by `rig-cli` (CLI + MCP) and `apps/desktop`.
- `crates/rig-server` — Rust + Axum + SQLite + Caddy control plane (`src/` domain services, `src/routes/` HTTP handlers, `src/runtime/` Docker/Podman driver, `migrations/` SQLite schema). Supports `--mode full|headless`, `--access public|lan|tailscale|local`, 5 build types (`auto`, `dockerfile`, `railpack`, `spa`, `compose`), declarative `SpecService` revisions/plans/approvals, project vault secrets, ephemeral previews, and idle scale-to-zero activation.
- `crates/rig-cli` — `hoplet` CLI (`src/commands/`, `src/ops/`) and `hoplet mcp` stdio MCP server (`src/mcp/`, 48 tools), thin adapter over `rig-client` and `rig-config`.
- `docs` — Standalone Next.js + Fumadocs public website and documentation (`app/`, `components/`, `content/docs/`, `scripts/validate-docs.mjs`, own `pnpm-lock.yaml`). Also houses long-lived public engineering docs (`deploy-on-a-server.md`, `security-audit-2026-11-22.md`, `performance-optimization-2026-11-24.md`), platform UX audits (`docs/audit/`), and design specs (`docs/superpowers/specs/`).
- `packaging` — Linux server installer (`install.sh`) and hardened systemd unit (`rig.service`).
- `scripts` — Top-level dev/test/release entrypoints (`dev.sh`, `e2e.sh`, `package.sh`, `vm-test.sh`), E2E mock helpers (`scripts/e2e/`), and brand asset generator (`scripts/brand/`).
- Root specs & policies — `RIG.md` (architecture & product spec), `PRODUCT.md` (product context), `CONTRIBUTING.md`, `SECURITY.md`, `CHANGELOG.md`, `package.json` (root JS/TS workspace scripts).

## Where to Look (Agent Navigation)

| Task | Primary Paths |
| --- | --- |
| Add/change REST API types or OpenAPI | `crates/rig-api/src/`, `crates/rig-server/src/routes/`, then `pnpm gen:api` → `apps/web/src/api/schema.d.ts` |
| Change `hoplet.toml` schema, diff, merge, or detection | `crates/rig-config/src/`, `crates/rig-api/src/spec.rs`, `crates/rig-server/src/spec_service.rs` |
| Add/change HTTP/SSE/WS client transport or TLS pinning | `crates/rig-client/src/` (shared by `rig-cli` and `apps/desktop/src-tauri/`) |
| Add/change CLI subcommands or MCP tools | `crates/rig-cli/src/commands/`, `crates/rig-cli/src/ops/`, `crates/rig-cli/src/mcp/tools.rs`, then run `node docs/scripts/sync-mcp-reference.mjs` |
| Edit embedded web dashboard screens/routes | `apps/web/src/routes/`, `apps/web/src/components/app/`, `apps/web/src/api/` |
| Edit Hoplet Desktop UI or native Rust IPC | `apps/desktop/src/{views,panels,modals,components,lib}/`, `apps/desktop/src-tauri/src/` |
| Edit shared UI primitives or App Catalog templates | `packages/ui/src/components/`, `packages/ui/src/app/`, `packages/ui/src/lib/catalog.json` |
| Edit Linux installer, systemd unit, or release bundle | `packaging/install.sh`, `packaging/rig.service`, `scripts/package.sh` |
| Edit public site or documentation | `docs/app/`, `docs/components/`, `docs/content/docs/` (sidebar order in `meta.json`). `api/endpoints.mdx` and `mcp/tools-reference.mdx` are generated: run `node docs/scripts/sync-api-reference.mjs` or `sync-mcp-reference.mjs` after changing routes or tools. `docs/scripts/agent-docs.mjs` writes `llms.txt` and the Markdown copy of each page at build time |

## Key Invariants

- **One client transport**: Auth headers, retries, SSE resume (`Last-Event-ID` / `?after=`), TLS certificate pinning (`lan` / `internal`, surfacing `ClientError::TlsPinMismatch` on rotation), and version negotiation (`GET /api/v1/meta`) live exclusively in `crates/rig-client`.
- **Desktop security boundary**: `apps/desktop/src/` never calls `fetch()` or opens browser WebSockets against Hoplet servers and never handles bearer tokens. All networking runs in `apps/desktop/src-tauri/` with tokens in the OS keychain.
- **Local access mode**: `--access local` restricts API/dashboard requests to direct loopback peers (`127.0.0.1` / `::1`, ignoring forwarded headers) and omits the Hoplet dashboard route from Caddy while preserving app domains.
- **Device pairing & interactive actions**: Device tokens live in `api_tokens` with `kind = 'device'`, inheriting existing RBAC ceilings, audit logging, and `verify_still_valid` stream revocation. Interactive user/account/network endpoints (password change, TOTP 2FA enrollment/disable/recovery codes, profile/avatar edits, active session list/revoke, device pairing/revocation, dashboard domain/access changes, MCP approval policy, GitHub App connect/disconnect) use `auth.require_interactive(...)` so paired Desktop/CLI devices work alongside browser sessions while non-interactive `kind = 'api'` tokens remain blocked.
- **Declarative `hoplet.toml` v2 & single write path**: Topology mutations flow through `SpecService` (`crates/rig-server/src/spec_service.rs`) producing numbered `spec_revisions` for 3-way conflict detection, host RAM budget checks, and optional human approval of MCP plans.
- **Portable server snapshots (`server_snapshot` capability)**: `POST /api/v1/system/snapshot/{export,inspect,restore}` stream zstd tarballs (optionally wrapped in the `RIGSNAP1` Argon2id + XChaCha20-Poly1305 envelope) without buffering large archives in browser memory. Export decrypts app/alert/GitHub secrets for cross-server portability; restore re-encrypts them under the target server's `master.key` while preserving target users, sessions, and paired devices.
- **CSP-safe media in Desktop**: Server-uploaded org logos, user avatars (`/api/v1/media/{id}`), and validated external `https://` avatars/logos are fetched through native Rust IPC (`fetch_media_data_url`) so strict Tauri CSP (`img-src 'self' data: blob:`) and pinned LAN TLS certificates are always honored.

## UI & Layout Skills (Web Dashboard & Desktop App)

When designing, building, modifying, or auditing any UI in `apps/web/`, `apps/desktop/`, or `packages/ui/`:

1. **Start with `app-ui-architecture`** (`~/.gemini/config/skills/app-ui-architecture/SKILL.md` / `~/.agents/skills/app-ui-architecture/SKILL.md`):
   - **Scope ownership ("Where does this belong?")**: Strictly respect Hoplet's 5-tier boundary — **Desktop App Preferences** (`DesktopSettingsView`: theme, zoom, density, shortcuts, local CLI, server list) → **Server / Workspace Settings** (`SettingsView` / `/settings`: org branding, team, alerts, MCP policy, snapshots, audit) → **Account** (profile, password, 2FA, personal tokens) → **Project** (services, `hoplet.toml`, project secrets, drift, approvals) → **App / Database** (env, domains, logs, deployments, backups). Never leak a higher-scope setting into a lower-scope view.
   - **Signal-only data & zero fluff**: Omit redundant `<Page description>` / `<Panel description>` prose that restates the title, marketing punchlines, or obvious field descriptions. Replace prose with live metadata (URL, version, counts, status) or concise constraint/consequence notes only.
   - **Symmetry & smart control placement**: Never leave orphan blank cells in fixed grids (e.g., 7 items in a 3-col grid); use vertical divided rows for settings, balanced splits (`1 + 2×3` or `3 + 4`) or dense tables/lists, right-aligned instant `Switch` controls separated from Save-button forms, `tabular-nums` for all live metrics/counts, and isolated `tone="danger"` sections for destructive actions.
2. **Cross-verify for slop, UX, and polish** using the installed UI/UX skill suite:
   - `impeccable` (`Operate` mode, `layout`, `critique`, `scripts/detect.mjs`) — craft floor, rhythm, and mechanical slop scan.
   - `web-design-guidelines` — optical alignment, `min-w-0`/truncation, form ergonomics, keyboard/focus, accessibility, virtualization (`file:line`).
   - `interface-design` — surface layering, token consistency, and cross-session design cohesion.
   - `ux-heuristics` — Nielsen's 10 heuristics & Krug's laws usability audit.
   - `ui-ux-pro-max`, `apple-design` / `emil-design-eng`, `refactoring-ui`, and `ux-writing` — stack/chart patterns, native desktop interaction feel, visual hierarchy, and crisp UI copy.
   - *(Do not use marketing-only skills such as `design-taste-frontend` on Hoplet's authenticated dashboard or desktop views.)*

## Verification Commands

```bash
# Default Rust workspace: rig-api, rig-config, rig-client, rig-server, rig-cli
cargo test

# Embedded web dashboard typecheck + bundle + lint
pnpm build:web && pnpm lint:web

# Hoplet Desktop frontend typecheck + bundle
pnpm build:desktop

# Hoplet Desktop native Rust core unit tests
cargo test -p rig-desktop

# Run Hoplet Desktop in dev mode (Vite HMR + Tauri window)
pnpm dev:desktop

# Docs site validation + typecheck (standalone pnpm project)
pnpm validate:docs && pnpm typecheck:docs

# Installer & shell scripts syntax check
(for script in packaging/install.sh scripts/*.sh; do bash -n "$script" || exit 1; done)
```
