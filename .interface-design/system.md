# Rig Interface Design System

## Direction & Feel
- **Mode:** Operate — workbench-grade self-hosted control plane (Linear / Vercel / Raycast craft floor). The interface disappears into operational tasks: spotting unhealthy workloads, deploying apps/repos, editing env diffs, inspecting live logs/terminals, and managing multi-server state.
- **Visual World:** Crisp warm graphite (`hue 70–75` neutrals reading as tactile ink and paper rather than cold blue-gray SaaS). Emerald is the single default brand/focus accent; semantic state hues (`ok`, `busy`, `warn`, `fail`, `idle`) are reserved strictly for live resource status.
- **Font Family:** `Schibsted Grotesk Variable` for UI headings, labels, and body; `JetBrains Mono Variable` strictly for code, URLs, ports, hashes, memory/CPU measurements, logs, and terminal panes (`tabular-nums` on all live metrics, counts, ports, and timestamps).

## Depth, Surfaces & Tokens
- **Depth Strategy:** Shadow-hairline elevation (`--shadow-1` through `--shadow-4`) with whisper-quiet surface stepping (`--rail` → `--sidebar` / `--surface` → `--background` → `--card` → `--popover`). Never nest bordered cards inside cards; use hairline dividers (`divide-y divide-border/80`) or subtle surface fills (`bg-surface/55`) for expandable drawers.
- **Dark Surface Presets (Desktop):** `graphite` (default, matches web dashboard), `obsidian`, `oled`, `slate`.
- **Semantic Terminal Tokens (`apps/desktop/src/index.css`):** `--terminal-bg`, `--terminal-fg`, `--terminal-muted` — adapted per surface preset and used across `LogStreamView`, `TerminalTabs`, `LocalBuildLogPanel`, compose file viewer, `rig.toml` preview, and MCP snippets (never hardcode `#121110` or `text-zinc-*`).
- **Spacing Base Unit:** 4px grid. Page frame: `max-w-6xl px-4 py-6 md:px-8 md:py-8 gap-6`. Panel header: `px-4 py-3.5`, row padding: `px-5 py-3` to `px-5 py-3.5`, internal gaps `gap-2` to `gap-3.5`, section separation `space-y-5`.
- **WebKitGTK Discipline:** Avoid `backdrop-filter: blur(...)` on scrolling log/table panes. Animate only explicit properties (`transition-colors`, `transition-[width]`, `transition-[transform,opacity]`) at 80–200ms; never `transition-all`.

## Scope & Layout Architecture
- **5-Tier Scope Ownership:**
  1. **Desktop App Local** (`DesktopSettingsView`): theme, dark surface, accent, zoom, density, corner shape, sidebar layout, shortcut hints, log font/wrap, timestamp style/TZ, notifications, paired server registry, local CLI & MCP setup, app updates.
  2. **Server / Workspace** (`SettingsView` → **Server** group): organization branding, MCP apply policy, network addresses, GitHub App, team & RBAC, paired devices & API tokens, alert channels, portable snapshots, audit log.
  3. **Personal Account** (`SettingsView` → **Personal** group): display name, avatar, password, TOTP 2FA & recovery codes.
  4. **Project** (`TopologyView`): services, host RAM budget, bidirectional `rig.toml` sync, revisions, vault secrets, MCP approvals, drift.
  5. **Resource / Entity** (`AppsView` detail, `DatabasesView`): deployments, compose services, live logs, env vars & `.env` diff, domains/routes, local folder deploy, previews, metrics, container shell, app settings.
- **Shell Proportions (`apps/desktop`):**
  - `ServerRail`: `60px` wide, `40×40px` server tiles with `3px` left active indicator bar, bottom theme toggle + App Settings button.
  - Active Server Sidebar: `224px` (`w-56`) expanded / `56px` compact, grouped into **Workloads** (`Overview`, `Apps`, `Databases`, `Topology`), **Sources** (`Local Repos`, `Catalog`), and **Settings**. Sidebar `Deploy App` uses `variant="secondary"` so active views hold the single primary CTA.
  - Top Header Bar: `44px` (`h-11`), interactive `<nav aria-label="Breadcrumb">`, active local build status pill, zoom-reset pill (shown only when `zoom !== 1`), and `Jump to…` (`MOD_KEY+K`) command palette trigger.
- **Orphan-Free Topology Rules:**
  - Dynamic collections (`Apps`, `Local Repos`, `Overview Databases`, `Topology Services`) render as uniform flush divided lists inside `<Panel flush>`, sorted by `WORKLOAD_STATUS_ORDER` (crashed/failed/degraded/deploying first).
  - Fixed 5-item radio selectors (`Build Type` in `DeployModal` & `AppsView`) use a full-width lead option (`Auto-detect` + `Recommended` badge) above a balanced `2×2` grid.
  - Horizontal tab bars stay compact and within budget; `SettingsView` (8 sections) uses a sticky 2-column vertical sub-nav (`196px` rail + content).

## Key Desktop Component Patterns
- **`SegmentedControl<T>`** (`apps/desktop/src/components/SegmentedControl.tsx`) — shared `@rig/ui/tabs` compact wrapper inside `rounded-lg border border-border/80 bg-surface p-0.5`; used for every 2–5 choice selector across the app.
- **`SearchInput`** (`apps/desktop/src/components/SearchInput.tsx`) — consistent search icon, `spellCheck={false}`, `autoComplete="off"`, and accessible clear (`X`) button.
- **`SkeletonRows`** (`apps/desktop/src/components/SkeletonRows.tsx`) — layout-matched loading rows inside `<Panel flush>` replacing centered `"Loading…"` strings.
- **Controls Discipline:** Right-aligned `Switch` = instant apply (one setting per row); `Checkbox` = deferred form submit (inside Save/Add/Export forms). Destructive actions sit isolated in `Panel tone="danger"` or guarded by `ConfirmDialog`.
- **Copy Discipline:** Page and panel headers lead with live metadata (URL, version, counts, revision, role) rather than prose restating the title. Helper text is reserved for non-obvious constraints, consequences, or live previews.
