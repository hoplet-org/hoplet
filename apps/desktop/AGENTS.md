# Hoplet Desktop (`apps/desktop`) — Agent & Developer Guide

Hoplet Desktop is a Tauri 2 native multi-server control app for Hoplet (Linux, macOS, Windows), backed by `crates/hoplet-client` and `crates/hoplet-api`.

## Architectural Rules (Do Not Violate)

1. **Zero HTTP in the Webview**: `src/` NEVER calls `fetch()` or opens browser `WebSocket`s directly against Hoplet servers, and NEVER touches bearer tokens. All network calls (including authenticated `/api/v1/media/*` image fetches via `fetch_media_data_url`, streaming backup downloads, and full server snapshot export/inspect/restore) go through `src/lib/ipc.ts` -> `src-tauri/src/commands.rs` -> `crates/hoplet-client`.
2. **Tokens Stay in the OS Keychain**: Device tokens live in `src-tauri/src/keychain.rs` (Keychain / Credential Manager / Secret Service). `servers.json` (`src-tauri/src/registry.rs`) stores only non-secret metadata, TLS pins, per-server `BackupReminder` schedules/history, and cached read-only snapshots.
3. **Heavy Work Stays in Native Rust**:
   - Log ring buffers (50k lines/stream), zero-regex ANSI SGR parsing, and search live in `src-tauri/src/log_engine.rs`.
   - Frames are pushed to the UI via Tauri `Channel` at most once per animation frame (`16ms` / 60Hz).
   - `.env` parsing & masked secret diffing live in `src-tauri/src/env_diff.rs`.
   - Local Git inspection & zstd deduplicated source uploads live in `src-tauri/src/local_git.rs`.
   - Container terminal WebSockets live in `src-tauri/src/terminal.rs`.
   - Streaming database backup downloads and full-server snapshot export/inspect/restore run directly over `hoplet-client` file streams (`src-tauri/src/commands.rs`).
4. **Connection & Reminder Lifecycle**:
   - Every paired server maintains one lightweight `GET /api/v1/events` SSE loop (`src-tauri/src/connection.rs`) driving left-rail health dots and OS notifications.
   - A background ticker in `src-tauri/src/lib.rs` checks `BackupReminder` schedules every 15 minutes (throttled to 12h per server), emitting native OS notifications and `hoplet://backup-reminder-due` events.
   - Switching servers immediately cancels view-level streams (log SSEs + terminals) and switches via cached snapshots for `< 100ms` latency.
5. **WebKitGTK Discipline**: Keep CSS animations minimal and avoid `backdrop-filter: blur(...)` on scrolling log/table panes. Use `@tanstack/react-virtual` for logs and long lists, and lightweight zero-dependency SVG charts (`src/panels/UsagePanel.tsx`) for historical `1h`/`6h`/`24h` metrics.
6. **Signed Self-Update**: `src-tauri/src/updater.rs` checks GitHub's latest release, then installs the file listed in its `latest.json` only if it is signed by the update key for that exact version (`plugins.updater` in `tauri.conf.json`: keep `requireSignedVersion`, never add `allowDowngrades`). Downloading and restarting are separate user actions. AppImage, NSIS, MSI and macOS app copies update themselves; `.deb`, `.rpm` and source builds link to the release. The public key cannot be changed without cutting off installed copies.
7. **UI & Layout Discipline**: Follow the `app-ui-architecture` skill (strict Desktop vs Server vs Account vs Project vs App scope boundaries, zero-fluff signal-only copy, orphan-free grid/row symmetry, smart control placement) and cross-verify UI edits with `impeccable` (Operate mode), `web-design-guidelines`, `interface-design`, `ux-heuristics`, `apple-design` / `emil-design-eng`, `refactoring-ui`, `ui-ux-pro-max`, and `ux-writing` (see root `AGENTS.md`).

## Frontend Folder Layout (`src/`)

- `src/views/` — Top-level sidebar navigation views (`OverviewView`, `AppsView`, `DatabasesView`, `TopologyView`, `LocalReposView`, `CatalogView`, `SettingsView`, `DesktopSettingsView`).
- `src/panels/` — Domain feature panels mounted inside views and detail tabs (`LogStreamView`, `TerminalTabs`, `EnvDiffPanel`, `UsagePanel`, `LocalGitPanel`, `LocalBuildLogPanel`, `PreviewsPanel`, `SecretsPanel`, `ApprovalInbox`, `GithubConnectPanel`, `AccountSettingsPanel`, `ServerSnapshotPanel`).
- `src/modals/` — Modal & dialog flows (`AddServerModal`, `DeployModal`, `AdoptContainerDialog`, `ConflictResolverModal`, `ProjectDialogs`, `VerifyTlsPinModal`).
- `src/components/` — Reusable shell and UI building blocks (`ServerRail`, `CommandPalette`, `ErrorBoundary`, `SearchInput`, `SegmentedControl`, `SkeletonRows`, `ImagePicker`, `MediaImage`).
- `src/lib/` — Typed Tauri IPC bridge (`ipc.ts`), shared types (`types.ts`), preferences, local build tracking, catalog, and formatting helpers.

## Commands

```bash
# Typecheck + build frontend bundle (or `pnpm build:desktop` from repo root)
pnpm --dir apps/desktop build

# Run Rust desktop unit tests (registry, ANSI parser, ring buffer, .env diff)
cargo test -p hoplet-desktop

# Launch desktop app in dev mode (Vite HMR + native Tauri window; or `pnpm dev:desktop` from repo root)
pnpm --dir apps/desktop tauri:dev

# Standalone release binary (embeds ../dist via custom-protocol)
pnpm --dir apps/desktop build && cargo build --release -p hoplet-desktop --features custom-protocol

# Run server + client + CLI workspace tests
cargo test
```

## Performance Budgets (§7 of spec)

- Cold start: `< 1 s`
- Idle RAM: `< 150 MB`
- Log tail throughput: `>= 5,000 lines/s` smooth (test via the built-in **Perf Benchmark** view or `start_log_benchmark` IPC command)
- Server switch: `< 100 ms` (measured live in Settings → Desktop Performance Diagnostics)
