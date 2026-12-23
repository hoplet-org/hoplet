# Audit Slice E — Rig Desktop Shell & Main Views

Rig Desktop has a strong warm-graphite OKLCH foundation, clean keyboard reachability, and solid functional coverage, but its visual layer feels more like a styled web app wrapped in a standard OS window than a single cohesive native desktop control plane. The single biggest problem is **systemic token & primitive drift**: views bypass `@rig/ui` shared primitives (`Card`, `Table`, `SegmentedControl`, `Page`, `EngineMark`, `--fs-*` type tokens) with 178 hardcoded pixel font sizes, hand-rolled duplicate tab bars, generic icons/monograms where the web dashboard already uses real brand marks, and uncalibrated contrast on active server tiles.

*(Stale-screenshot notes verified against current source: `m04-shots/14` & `15` show 10 Compose tabs, whereas `AppsView.tsx:841-875` now consolidates to 6–7 top-level tabs; `m07-shots/08` shows 17 catalog templates with 1 orphan, whereas `packages/ui/src/lib/catalog.json` now has 18 templates across 4 categories with orphan-free `catalogGridColsClass`; `m12-shots/05` shows a trash icon beside Stop, whereas `DatabasesView.tsx:860-885` now renders a per-card danger footer strip; `m10-shots/12` shows `MiB`, whereas `TopologyView.tsx:1084` now renders `MB`.)*

---

### [High] COLOR — Hardcoded white text on bright ServerRail accent tiles fails WCAG AA contrast
- **Where:** `/home/xlr8/code/rig/apps/desktop/src/components/ServerRail.tsx:122-133`, `/home/xlr8/code/rig/apps/desktop/src/lib/format.ts:123-139` (screenshot: `/home/xlr8/code/rig/docs/audit/m03-shots/05-desktop-shell-multi-server-1440-dark.png`)
- **Problem:** Active server tiles always render `text-white` over raw Tailwind 500 hexes (`#10b981`, `#f59e0b`, `#0ea5e9`, `#06b6d4`, `#14b8a6`, `#f43f5e`, `#8b5cf6`, `#6366f1`). Calculated contrast ratios fail 4.5:1 AA on 8 of 9 presets: amber **2.15:1**, cyan **2.43:1**, teal **2.49:1**, emerald **2.54:1** (visible directly on the active `PE` tile in `m03-shots/05`), sky **2.77:1**, rose **3.67:1**, violet **4.23:1**, and indigo **4.47:1**.
- **Taste/rule:** Taste `system.md` ("Every text role needs at least 4.5:1"; "Never violet or lavender") and `PRODUCT.md` WCAG AA commitment.
- **Fix:** Replace `ACCENT_COLORS` with contrast-paired OKLCH tokens matching `packages/ui/src/styles.css` (`--primary` / `--primary-foreground` per accent, removing `violet` or mapping it away from 270–330°), or compute luminance-aware ink (dark `#18181b` yields 6.39–8.25:1 on emerald/amber/cyan/teal/sky and 4.83:1 on rose). Replace inline `rgba(255,255,255,0.2)` / `rgba(0,0,0,0.28)` shadows with `shadow-[var(--shadow-2)]`.

### [High] TYPE — `Status` overrides `size="compact"` with hardcoded `text-[13px]` inside a 20px pill
- **Where:** `/home/xlr8/code/rig/packages/ui/src/app/state.tsx:58-70` (used across `OverviewView.tsx:249,287,308,452,542`, `AppsView.tsx:931,1380,1574,3338`, `DatabasesView.tsx:495,747`, `TopologyView.tsx:1076`) (screenshots: `/home/xlr8/code/rig/docs/audit/m04-shots/11-desktop-apps-list-1440.png`, `/home/xlr8/code/rig/docs/audit/m12-shots/05-desktop-databases-1440-dark.png`)
- **Problem:** `Status` wraps `Badge` and appends `'text-[13px] font-normal'` unconditionally, overriding `Badge`'s compact type token (`--fs-caption-compact: 11px` inside `h-5` / 20px). Compact status pills (`failed`, `running`, `creating`) render visibly oversized next to 11.5–12px sibling badges (`Dockerfile`, `Compose`, `m12-audit`) with cramped vertical padding.
- **Taste/rule:** Taste `system.md` ("Use one type size per role") and `craft-checklist.json` (`consistency`, `type`).
- **Fix:** Remove `text-[13px]` from `Status` in `/home/xlr8/code/rig/packages/ui/src/app/state.tsx:64` so it inherits `Badge`'s canonical `--fs-caption` / `--fs-caption-compact` scale on both web and desktop.

### [High] LAYOUT — Desktop shell feels like a web frame inside a window and consumes 284px of chrome at 960px min-width
- **Where:** `/home/xlr8/code/rig/apps/desktop/src-tauri/tauri.conf.json:13-22`, `/home/xlr8/code/rig/apps/desktop/src/App.tsx:646-700,898-1015` (screenshots: `/home/xlr8/code/rig/docs/audit/m03-shots/05-desktop-shell-multi-server-1440-dark.png`, `/home/xlr8/code/rig/docs/audit/m05-shots/03-desktop-local-repos-960x640.png`, `/home/xlr8/code/rig/docs/audit/m10-shots/18-desktop-topology-narrow.png`)
- **Problem:** Native OS titlebar (`decorations: true`) stacks above a 44px web breadcrumb bar (`header.h-11`), which stacks above `<Page>`'s `<h1>` header — three vertical header layers before content. Horizontally, `ServerRail` (`w-[60px]`) + expanded `Sidebar` (`w-56` = 224px) permanently consume 284px (29.6% of the 960px minimum window width), forcing Local Repos toolbars, repo metadata, and Topology tabs to wrap or clip sharply at 960×640.
- **Taste/rule:** `app-ui-architecture` Gate 4 (density, focal point above the fold) and Taste `craft-checklist.json` (`size`, `density`).
- **Fix:** Auto-collapse the sidebar to compact (`56px`) below `~1080px` viewport width (with user override). Tightly integrate the breadcrumb bar as a compact native-feeling toolbar (consider unified overlay titlebar where supported on macOS/Windows) and tighten `<Page>` top padding (`py-5` instead of `md:py-8`) when inside the fixed desktop shell.

### [High] CONSISTENCY — Desktop `DatabasesView` and `CatalogView` drop real brand logos for generic icons and monograms
- **Where:** `/home/xlr8/code/rig/apps/desktop/src/views/DatabasesView.tsx:488-492`, `/home/xlr8/code/rig/apps/desktop/src/views/CatalogView.tsx:163-166` (compare `/home/xlr8/code/rig/docs/audit/m12-shots/01-web-databases-1440-light.png` vs `05-desktop-databases-1440-dark.png`, and `/home/xlr8/code/rig/docs/audit/m07-shots/08-desktop-catalog-1440-light.png`)
- **Problem:** `DatabasesView` renders the same blue-tinted generic `Database` Lucide icon (`size-4.5 strokeWidth={1.7}`) for PostgreSQL, MySQL, MariaDB, Redis, and MongoDB even though the web dashboard already ships CC0 Simple Icons `EngineMark` in `/home/xlr8/code/rig/apps/web/src/components/app/service-icons.tsx`. `CatalogView` renders 2-letter monospace initials (`UK`, `GO`, `VA`, `N8`, `GI`, `CS`) in square boxes for well-known self-hosted apps, stripping instant visual recognition while scanning 18 templates.
- **Taste/rule:** Taste `icons.md` ("never put a letter in a circle or a generic page glyph where a real icon exists"; "Colour belongs to real logos only").
- **Fix:** Move `BrandMark` / `EngineMark` from `apps/web/src/components/app/service-icons.tsx` into `packages/ui/src/app/` and reuse it in `DatabasesView` (neutral ink, `size-4` or `size-5`, no tinted box) and `TopologyView`'s database list. Bundle local SVGs for the 18 catalog apps in `@rig/ui` rather than monograms.

### [High] HIERARCHY — `TopologyView` displays no topology graph, and mixes conflicting sync and RAM controls
- **Where:** `/home/xlr8/code/rig/apps/desktop/src/views/TopologyView.tsx:279,712-835,961-1010,1115-1190` (screenshots: `/home/xlr8/code/rig/docs/audit/m10-shots/12-desktop-topology-light.png`, `15-desktop-topology-dark.png`)
- **Problem:** Despite being named "Topology" (with a `Layers` icon), the view has zero visual nodes or edges showing how Caddy ingress, services, and databases connect — it is a declarative spec/RAM slider form. Its sync bar prints a dot badge `"Conflict · Resolve"` directly beside a `"Resolve conflict"` button (duplicate label), and its Host RAM Budget bar renders green + amber/red segments with no legend distinguishing Guaranteed vs Burst.
- **Taste/rule:** `app-ui-architecture` Gate 4 (one focal point, mental model) and Taste `craft-checklist.json` (`focal`, `alignment`).
- **Fix:** Either add a compact, legible SVG/HTML dependency strip on the Services tab (Ingress/Domain → Services → Databases with one-color edges and status dots) or rename the section to reflect what it actually is (`Project Spec` / `Stack`). Remove the action word from the status badge (`Conflict` instead of `Conflict · Resolve`), and add an inline swatch legend directly under the Host RAM Budget bar (`Guaranteed` / `Burst`).

### [High] LAYOUT — `DatabasesView` uses stacked floating cards with a permanent "Danger zone" strip on every row
- **Where:** `/home/xlr8/code/rig/apps/desktop/src/views/DatabasesView.tsx:467-885` (compare `/home/xlr8/code/rig/docs/audit/m12-shots/01-web-databases-1440-light.png` vs `07-desktop-databases-1440-light.png`)
- **Problem:** While the web dashboard presents databases in one crisp, scannable `<Table>`, Desktop wraps each database in its own floating `<Panel flush>` separated by `space-y-4`, and current source adds a full-width `"Danger zone · removes container, volume, and backups"` footer bar with a Delete button under *every single card*. For 5+ databases, destructive chrome repeats 5 times and doubles vertical height, making scanning and comparing ports/engines/states much slower.
- **Taste/rule:** `app-ui-architecture` Gate 3 (dynamic collections belong in a dense table/uniform row list; isolate destructive actions) and `cards.md` (no unnecessary boxed repeats).
- **Fix:** Align Desktop with web's unified `<Panel flush>` table or divided list, keeping one row per database (`Engine + Name`, `Status`, `Project`, `Address`, `Actions` overflow/expanders). Move `Delete database` into the row's overflow menu (`⋯`) or expanded detail footer so destructive text does not repeat across every resting row.

### [High] CONSISTENCY — 178 hardcoded pixel font sizes bypass `--fs-*` tokens, and `data-density="comfortable"` breaks `rem` geometry
- **Where:** `/home/xlr8/code/rig/apps/desktop/src/index.css:28-33,94-102,118`; across `App.tsx`, `components/*.tsx`, and `views/{Overview,Apps,Topology,Databases,Catalog,LocalRepos}View.tsx`
- **Problem:** `apps/desktop/src/index.css` overrides `@rig/ui`'s type tokens (`--fs-body: 14px` vs `13px`, `--fs-title: 17px` vs `16px`, `body: 0.9375rem` vs `0.875rem`), yet views ignore those tokens in favor of **178** arbitrary `text-[...px]` declarations spanning **13 sizes** (`10`, `10.5`, `11`, `11.5`, `12`, `12.5`, `13`, `13.5`, `14`, `14.5`, `15.5`, `20`, `26`). Worse, `:root[data-density="comfortable"] { font-size: 17.5px; }` globally inflates every Tailwind `rem` spacing utility, icon, border-radius, and sidebar width by 1.094×, competing directly with `prefs.zoom`.
- **Taste/rule:** Taste `system.md` ("Use one type size per role"; "Nothing under 13px" / platform scale discipline) and `app-ui-architecture` Step 0 (honor shared tokens).
- **Fix:** Remove `font-size: 17.5px` from `:root[data-density="comfortable"]` (scale `--fs-*` tokens and explicit density padding variables instead, leaving `prefs.zoom` to handle proportional scaling). Replace arbitrary `text-[...px]` classes with semantic `@rig/ui` utilities (`text-title`, `text-subtitle`, `text-body`, `text-caption`, `text-micro`).

### [Medium] CONTROL — `TopologyView` mixes deferred slider commits and instant-apply selects on one row with 10.5px helper copy
- **Where:** `/home/xlr8/code/rig/apps/desktop/src/views/TopologyView.tsx:1118-1190` (screenshot: `/home/xlr8/code/rig/docs/audit/m10-shots/12-desktop-topology-light.png`)
- **Problem:** Each service row pairs a deferred **Memory limit** native `<input type="range">` (which only commits when a hidden `Apply` button appears) beside an instant-apply **Idle sleep** `<Select>` labeled `"Saves immediately"` in `text-[10.5px] text-muted-foreground/75` (low-contrast micro-text). The native range slider also renders inconsistently across Linux WebKitGTK, macOS, and Windows.
- **Taste/rule:** `app-ui-architecture` Gate 3 ("Never mix instant-apply switches/controls and Save-button fields inside the same ambiguous block") and Taste `system.md` contrast/size floor.
- **Fix:** Give Memory limit and Idle sleep the same commit model (explicit `Apply` or discrete `Select`/number field with immediate confirm) and separate them clearly with consistent label size (`text-caption text-muted-foreground`, no `10.5px` `/75` opacity). Replace the bare `<input type="range">` with a styled accessible control or numeric stepper + preset buttons.

### [Medium] LAYOUT — `AppsView` list rows exceed info budget and wrap awkwardly at narrower widths
- **Where:** `/home/xlr8/code/rig/apps/desktop/src/views/AppsView.tsx:3320-3460` (screenshots: `/home/xlr8/code/rig/docs/audit/m04-shots/11-desktop-apps-list-1440.png`, `17-desktop-apps-list-1440-light.png`)
- **Problem:** Each app row can render up to 3 badges (`status`, `framework`, `buildType`), 4 metadata segments (`project · source · :port · branch`), a crash line, AND up to 5 trailing actions (`domain link`, `Deploy`/`Local`, `Logs`, `Shell`, `>`). Using `flex-wrap` causes actions to drop inconsistently beneath identities at narrow widths, breaking vertical column scanning.
- **Taste/rule:** `app-ui-architecture` Gate 4 (limit rows to 3–5 scannable data points; push secondary actions to detail/overflow).
- **Fix:** Keep row metadata to identity, status, project/source, and crash alert (when present); show `Deploy`/`Local` + `Logs` + overflow menu (`Shell`, `Open domain`, details chevron), and drop redundant `framework` / `buildType` badges from the list row into the detail header.

### [Medium] CONSISTENCY — `AppsView` stacks two horizontal tab bars and hand-rolls three pill styles instead of `<SegmentedControl>`
- **Where:** `/home/xlr8/code/rig/apps/desktop/src/views/AppsView.tsx:1154-1255,1767-1801`
- **Problem:** After consolidating 10 Compose tabs down to 6–7, `AppsView` added secondary horizontal pill bars (`History | Local | Previews` under `Deploys`, and `Live Logs | Metrics` under `Logs`) using hand-rolled `<button>` markup (`bg-card/70 border border-border/80 rounded-lg p-1`) instead of `@rig/ui` `<Tabs>` / shared `<SegmentedControl>` (`bg-surface p-0.5`). Compose service log filters at line 1767 introduce a third custom pill style (`border-primary/70 bg-primary/12`).
- **Taste/rule:** `app-ui-architecture` Step 0 (never invent parallel controls when shared primitives exist) and Gate 1 (navigation clarity).
- **Fix:** Replace both `AppsView` sub-tab strips with the shared `<SegmentedControl>` component (or move `History`/`Local`/`Previews` and `Live Logs`/`Metrics` into a single consistent secondary control pattern), and replace the custom Compose log filter buttons with `<Tabs size="compact">` or `Badge`/chip filter primitives.

### [Medium] COLOR — Domain links use three conflicting colors across `AppsView` and `TopologyView`, and framework badges use banned `purple`
- **Where:** `/home/xlr8/code/rig/apps/desktop/src/views/AppsView.tsx:969` (`text-primary`), `AppsView.tsx:1413` (`bg-ok/15 text-ok`), `AppsView.tsx:2203` (`color="purple"`), `AppsView.tsx:3346` (`color="purple"`), `AppsView.tsx:3394` (`text-ok`), `/home/xlr8/code/rig/apps/desktop/src/views/TopologyView.tsx:1050` (`color="purple"`), `TopologyView.tsx:1058` (`text-primary`)
- **Problem:** Clicking a domain uses `text-primary` in the app detail header and Topology, `text-ok` (semantic green reserved for running/healthy state!) in the Apps list, and an `ok`-tinted pill in Compose services. Meanwhile framework tags (`AppsView`, `TopologyView`) and `Strip path` badges use `color="purple"`, clashing with the warm-graphite + emerald system.
- **Taste/rule:** Taste `system.md` ("Never violet or lavender"; "One accent at most") and `packages/ui/src/styles.css` ("`ok/busy/warn/fail/idle` are reserved for resource state").
- **Fix:** Standardize all clickable domain links on `text-primary` (or neutral `text-foreground` with `ExternalLink` icon on hover) and remove `bg-ok` / `text-ok` from non-status URLs. Change all `color="purple"` badges to neutral `color="gray"` (`variant="solid"`).

### [Medium] LAYOUT — `LocalReposView` piles up to 4 colored badges per repo row and breaks row alignment at 960px
- **Where:** `/home/xlr8/code/rig/apps/desktop/src/views/LocalReposView.tsx:136-184,293-325` (screenshots: `/home/xlr8/code/rig/docs/audit/m05-shots/01-desktop-local-repos-1440-dark.png`, `03-desktop-local-repos-960x640.png`)
- **Problem:** A single repo row can stack `Deployed: api-service` (blue) + `Docker` (emerald) + `Rust` (emerald) + `3 dirty · 2 unpushed` (amber) as solid colored pills next to the title. At 960×640 (`m05-shots/03`), the amber pill wraps to line 2, the path truncates mid-segment, and the commit SHA drops to line 3 — producing uneven 4–5 line rows. Also `SearchInput` uses `size="default"` here while every other view (`Apps`, `Catalog`, `Databases`) uses `size="compact"`.
- **Taste/rule:** Taste Finish ("skip badges-everywhere"), `app-ui-architecture` Gate 4 (info budget per row), and cross-view consistency.
- **Fix:** Limit colored badges on repo rows to actual warning/status (`dirty / unpushed` amber dot text and `Deployed` link). Render stacks (`Docker · Rust`) as plain muted mono text inline with branch/path, and switch `SearchInput` to `size="compact"` to match the rest of Desktop.

### [Medium] HIERARCHY — `OverviewView` duplicates failed apps immediately underneath `Needs Attention` and hides `Host Usage` charts below the fold
- **Where:** `/home/xlr8/code/rig/apps/desktop/src/views/OverviewView.tsx:206-310,415-485,575` (compare `/home/xlr8/code/rig/docs/audit/m04-shots/01-web-overview-1440-light.png` vs `10-desktop-overview-1440-dark.png`)
- **Problem:** When apps fail, `Needs Attention` lists every failed app right above the gauges, and then the `Apps` panel repeats those exact same failed apps at the top of its list. Meanwhile `Host Usage` charts sit below both `Apps` and `Databases`, pushed well below the fold on 860px-tall windows (unlike web Overview, which shows gauges → charts → apps).
- **Taste/rule:** `app-ui-architecture` Gate 4 (avoid duplicate signals; focal point above the fold) and Taste Dashboard ("Pair answers with evidence").
- **Fix:** Keep `Needs Attention` as a tight, linked incident strip above the gauges (no duplicate full-height list if it's already 1–2 rows), show the remaining healthy/idle apps or cap `Apps` preview to 6 rows, and keep `Host Usage` positioned consistently with web Overview (directly beneath the telemetry strip when healthy, or right under the compact incident banner). Also promote `running` apps with `last_crash` to rank `1.5` in `OverviewView`'s sort just like `apps/web/src/routes/_app/index.tsx:41`.

### [Medium] CONSISTENCY — `OverviewView` places status dots on metric labels rather than values, and adds an uppercase mono access badge
- **Where:** `/home/xlr8/code/rig/apps/desktop/src/views/OverviewView.tsx:106,343-358,691-699` (screenshot: `/home/xlr8/code/rig/docs/audit/m03-shots/05-desktop-shell-multi-server-1440-dark.png`)
- **Problem:** The `Health` cell renders `● Engine   docker 29.10.1` and `● Proxy   Offline`, putting the colored semantic dot on the *static label* instead of the *state value* (`Offline`). In the `Page` header description, `PUBLIC` / `LAN` renders as `font-mono uppercase`, violating sentence-case / anti-uppercase-mono discipline.
- **Taste/rule:** Taste Finish ("skip uppercase mono labels") and `system.md` ("Sentence case everywhere; labels 13px at 500, never tracked capitals").
- **Fix:** Move the dot next to the value (`Engine` left muted, `● docker 29.10.1` / `● Offline` right) using `Status variant="ghost" size="compact"`, and render the access mode as sentence-case (`Public`, `LAN`, `Tailscale`, `Local`) in normal sans font.

### [Medium] SURFACE — Double-hairline borders (`border` + `shadow-[var(--shadow-2/3)]`) and nested card boxes inside `Panel`
- **Where:** `/home/xlr8/code/rig/apps/desktop/src/views/AppsView.tsx:1688` (Metrics summary), `/home/xlr8/code/rig/apps/desktop/src/components/ErrorBoundary.tsx:39`, `/home/xlr8/code/rig/apps/desktop/src/views/AppsView.tsx:2415-2480` (Persistent Volumes), `/home/xlr8/code/rig/apps/desktop/src/views/AppsView.tsx:2690-2745` (Build Type cards inside `Panel`), `/home/xlr8/code/rig/apps/desktop/src/views/TopologyView.tsx:712`
- **Problem:** Fluid's `--shadow-2` and `--shadow-3` already draw a 1px ring outline; stacking `border border-border/80` on the same element (e.g., `AppsView` Metrics `<dl>` and `ErrorBoundary`) creates a muddy double-thick border. In `AppsView` Settings, `Persistent Volumes` (`rounded-xl border bg-surface/60`) and 5 `Build Type` radio tiles (`rounded-xl border`) sit nested inside a `Panel` card — violating card-in-card restraint.
- **Taste/rule:** Taste `cards.md` ("Never a card inside a card for text"; "Two levels, never three") and `craft-checklist.json` (`edges`).
- **Fix:** Remove `border border-border/80` whenever `shadow-[var(--shadow-*)]` is present. Inside `AppsView` Settings' `Panel`, flatten `Persistent Volumes` to a hairline-divided section (`border-t border-border/80 pt-4`) and render `Build Type` options as a compact divided list or subtle segmented selector instead of 5 nested rounded-xl boxes.

### [Medium] COPY — Permanent 4-row keyboard shortcut cheat sheet occupies ~115px of the sidebar bottom
- **Where:** `/home/xlr8/code/rig/apps/desktop/src/App.tsx:871-891` (note: hidden in older audit shots where `showShortcutHints` defaulted off or clipped, always rendered when enabled)
- **Problem:** Rendering 4 keycap rows (`Command menu`, `Switch server`, `App settings`, `Zoom UI`) at the bottom of the 224px sidebar crowds navigation on shorter 640px-tall windows and repeats hints already shown inside tooltips and the `CommandPalette` footer.
- **Taste/rule:** `app-ui-architecture` Gate 2 (signal-only chrome) and Gate 4 (density, uncluttered navigation).
- **Fix:** Remove the static sidebar shortcut block or move it strictly behind a `?` keyboard-shortcuts popover/modal triggered from the top bar or App Settings, keeping the sidebar height dedicated to servers, navigation, and account.

### [Medium] CONTROL — Sidebar `Deploy App` button duplicates active page CTAs across non-overview views
- **Where:** `/home/xlr8/code/rig/apps/desktop/src/App.tsx:680-690,729-740` (screenshots: `/home/xlr8/code/rig/docs/audit/m05-shots/01-desktop-local-repos-1440-dark.png`, `/home/xlr8/code/rig/docs/audit/m07-shots/08-desktop-catalog-1440-light.png`, `/home/xlr8/code/rig/docs/audit/m12-shots/05-desktop-databases-1440-dark.png`)
- **Problem:** `App.tsx` correctly hides the sidebar `Deploy App` button on `Overview` and the `Apps` list, but keeps it visible on `Local Repos`, `Catalog`, `Databases`, `Topology`, and `Settings` — where it visually competes with each page's own primary CTA (`Browse Folder…`, `Create Database`, `Change folder`).
- **Taste/rule:** `app-ui-architecture` Gate 3 ("Max 1 primary CTA per view") and Taste `system.md` ("one screen shows one action once").
- **Fix:** Keep `Deploy App` inside `Overview` / `Apps` / Command Palette (`Ctrl+K`) and remove the persistent full-width sidebar button (or demote it to a compact `+` icon beside the `Apps` nav row).

### [Medium] LAYOUT — `TopologyView` tabs clip without fade or hidden scrollbar, and `Databases` sub-list lacks row interactivity
- **Where:** `/home/xlr8/code/rig/apps/desktop/src/views/TopologyView.tsx:862-887,1195-1225` (screenshot: `/home/xlr8/code/rig/docs/audit/m10-shots/18-desktop-topology-narrow.png`)
- **Problem:** Unlike `AppsView.tsx:1155` (which uses `scroll-fade-x overflow-x-auto scrollbar-hide`), `TopologyView`'s tab wrapper uses plain `overflow-x-auto`. At 960px width (`m10-shots/18`), the `Drift` tab truncates awkwardly to a bare pulse icon with no fade cue or label. Below Services, the `Databases` panel lists specs without linking to `DatabasesView` or showing live running/stopped status.
- **Taste/rule:** Taste `craft-checklist.json` (`edges`, `consistency`) and `app-ui-architecture` Gate 4 (overflow discipline, act where the signal lives).
- **Fix:** Apply `scroll-fade-x overflow-x-auto scrollbar-hide` on `TopologyView`'s tab container (or shorten `"Revisions"`/`"Approvals"` labels so all 6 fit cleanly at 960px). Make each database row in Topology clickable to open that database (`onOpenDatabase`) and show its live `Status` dot.

### [Medium] CONSISTENCY — `AppsView` detail header bypasses `<Page>` and `CatalogView` hand-rolls cards instead of `@rig/ui/card`
- **Where:** `/home/xlr8/code/rig/apps/desktop/src/views/AppsView.tsx:906-940`, `/home/xlr8/code/rig/apps/desktop/src/views/CatalogView.tsx:157-227` (compare `/home/xlr8/code/rig/apps/web/src/routes/_app/catalog.tsx:31`)
- **Problem:** `AppsView` detail renders its own frame (`gap-5`, `text-[20px]` h1) instead of `<Page>` (`gap-6`, `text-xl`), creating subtle spacing/heading jumps when navigating from `Apps` list to detail. `CatalogView` hand-rolls `<article className="rounded-xl bg-card shadow-[var(--shadow-2)]">` rather than `<Card>` / `<CardGroup>` from `@rig/ui/card`, missing the shared fluid hover highlight and structural contract used by web Catalog.
- **Taste/rule:** `app-ui-architecture` Step 0 (never invent parallel containers when shared primitives exist).
- **Fix:** Wrap `AppsView` detail header in a shared `<Page>` (or `PageHeader` variant supporting a leading back button) and refactor `CatalogView` template cards onto `@rig/ui/card` `CardGroup` + `Card`.

### [Medium] STATE — `Suspense` fallback renders a centered spinner instead of a layout-matched skeleton
- **Where:** `/home/xlr8/code/rig/apps/desktop/src/App.tsx:1100-1108`
- **Problem:** Switching lazily loaded views (`Catalog`, `Databases`, `Topology`, `Local Repos`, `Settings`) flashes a centered `<Loader2 className="size-4 animate-spin" /> Loading…` box even though Desktop already ships `SkeletonRows` in `src/components/SkeletonRows.tsx`.
- **Taste/rule:** `app-ui-architecture` Gate 4 ("Handle `loading` with layout-matched skeletons, not centered spinners").
- **Fix:** Replace the `Suspense` fallback with a lightweight page-header + `SkeletonRows` shell aligned to `<Page>` padding so view switches feel instant and calm.

### [Low] ICONS — Mixed Lucide stroke widths and non-standard `size-4.5` icon sizing
- **Where:** `/home/xlr8/code/rig/apps/desktop/src/App.tsx:138,830,860` (`1.65` / `2`, `size={17}` / `16`), `/home/xlr8/code/rig/apps/desktop/src/components/ServerRail.tsx:160,180,182,208` (`1.75` / `1.65` / `2`), `/home/xlr8/code/rig/apps/desktop/src/views/DatabasesView.tsx:490` (`size-4.5 strokeWidth={1.7}`), `/home/xlr8/code/rig/packages/ui/src/app/state.tsx:96` (`strokeWidth={1.6}`)
- **Problem:** Desktop mixes 6 different icon stroke widths (`1.5` in `button.tsx`, `1.6`, `1.65`, `1.7`, `1.75`, `2`) and non-standard sizes (`17px`, `size-4.5` = `18px`), causing subtle visual unevenness across rail, sidebar, and list rows.
- **Taste/rule:** Taste `icons.md` ("one set (`ui`, lucide) at one stroke width (1.5 to 2 px at 24)") and `craft-checklist.json` (`consistency`).
- **Fix:** Standardize resting UI icons on `strokeWidth={1.75}` (with `2` only for active nav if desired) and stick to `size-4` (16px) / `size-3.5` (14px) / `size-5` (20px) tokens.

### [Low] LAYOUT — Compose service rows push ports onto a third line inside bordered pill boxes
- **Where:** `/home/xlr8/code/rig/apps/desktop/src/views/AppsView.tsx:1399-1425` (screenshot: `/home/xlr8/code/rig/docs/audit/m04-shots/14-desktop-compose-10-tabs-1440.png`)
- **Problem:** Each Compose service row displays `web` + badges on line 1, `nginx:alpine` on line 2, and a standalone bordered box `:3000` on line 3. That adds an unnecessary row of height and visual clutter for one short port token.
- **Taste/rule:** `app-ui-architecture` Gate 4 (compact density, info budget) and Taste `cards.md` (no unnecessary boxes).
- **Fix:** Inline ports right next to the image metadata (`nginx:alpine · :3000`) on line 2, reserving pill tags only for actively routed domains.

### [Low] STATE — `CommandPalette` splits one server across 10 groups and floods results with 3–5 entries per app
- **Where:** `/home/xlr8/code/rig/apps/desktop/src/components/CommandPalette.tsx:110-320` (screenshot: `/home/xlr8/code/rig/docs/audit/m14-shots/13-native-viewer-palette-dark.png`)
- **Problem:** For every primary app, `CommandPalette` pushes separate entries for `app`, `Logs:`, `Env:`, `Open <domain>`, and `Terminal:` across separate groups (`Quick Actions`, `{server}`, `Applications`, `App Shortcuts`, `Terminals`, `Databases`, `Switch Server`, `Servers`, `Interface`, `App Settings`). With 8+ apps, the palette list fills with repetitive rows and verbose parenthetical descriptions.
- **Taste/rule:** `app-ui-architecture` Gate 2 (terse scannable labels) and Gate 4 (fast keyboard reachability).
- **Fix:** Keep default/empty-query groups tight (`Quick Actions`, `Navigation`, `Apps`, `Databases`, `Switch Server`), shorten descriptions to 2–5 words, and surface `Logs:` / `Env:` / `Terminal:` secondary shortcuts only once the user types a query (or as sub-actions).

### [Low] MOTION — Perpetual `animate-pulse` dots on rail/sidebar/rows and `layoutId` spring indicator on ServerRail
- **Where:** `/home/xlr8/code/rig/apps/desktop/src/components/ServerRail.tsx:100-108,140`, `/home/xlr8/code/rig/apps/desktop/src/lib/format.ts:201`, `/home/xlr8/code/rig/packages/ui/src/app/state.tsx:65`
- **Problem:** Every `busy` / `connecting` / `creating` dot runs an infinite CSS `animate-pulse`, and `ServerRail` uses a shared `layoutId` spring animation to slide a 3px indicator bar between servers and App Settings. On Linux WebKitGTK (where `apps/desktop/AGENTS.md` specifically warns to keep CSS animations minimal), pulsing dots inside dense tables add background repaint churn and visual noise.
- **Taste/rule:** Taste `cards.md` ("a spinner, caret or pulse running on in a still picture") and `apps/desktop/AGENTS.md` WebKitGTK discipline.
- **Fix:** Limit pulsing indicators to the single active live build/deploy indicator in the top bar (or use a static `bg-busy` dot + `"Deploying"` text in list rows), and switch `ServerRail`'s active bar to a crisp `150ms` opacity/transform transition matching the sidebar nav.

### [Low] COPY — `CatalogView` cards repeat 3 colored badges on top of image ref, category, and description
- **Where:** `/home/xlr8/code/rig/apps/desktop/src/views/CatalogView.tsx:182-206` (screenshot: `/home/xlr8/code/rig/docs/audit/m07-shots/08-desktop-catalog-1440-light.png`)
- **Problem:** Each catalog card displays `512 MB` (gray), `1 volume` (emerald), and `Auto-secrets` (amber) as solid colored pills, giving 36–54 competing chips across the 18-template grid. `1 volume` and `512 MB` are neutral technical specs, not statuses.
- **Taste/rule:** Taste Finish ("skip badges-everywhere"; semantic status colors reserved for state).
- **Fix:** Render `512 MB · 1 volume` as plain muted `tabular-nums` mono metadata in the card footer or subtitle, keeping at most one quiet neutral badge (`Auto-secrets`) when relevant.

### [Low] SPACING — `Button` shortcut `KeyCaps` sits tight against `"Jump to…"` label inside the compact header button
- **Where:** `/home/xlr8/code/rig/apps/desktop/src/App.tsx:1004-1012`, `/home/xlr8/code/rig/packages/ui/src/components/button.tsx:241-271` (screenshot: `/home/xlr8/code/rig/docs/audit/m03-shots/05-desktop-shell-multi-server-1440-dark.png`)
- **Problem:** In the top-right header bar, `Jump to…` sits only `gap-1.5` (6px) away from the `Ctrl K` keycaps, making the search trigger read cramped compared to the web dashboard's wider pill search trigger (`/home/xlr8/code/rig/docs/audit/m04-shots/01-web-overview-1440-light.png`).
- **Taste/rule:** Taste `system.md` (consistent rhythm/spacing) and visual parity with web.
- **Fix:** Add `ml-2` to `shortcutCaps` in `packages/ui/src/components/button.tsx:244` (or give the header search trigger in `App.tsx` a subtle `w-52 justify-between` layout matching web's command trigger).

---

## Things that are already good (keep these)

1. **Warm-graphite OKLCH token foundation & surface presets** (`packages/ui/src/styles.css`, `apps/desktop/src/index.css`): Subtle warm hue `70/75` avoids sterile blue-gray SaaS look, `obsidian`/`oled`/`slate` dark presets harmonize terminal backgrounds, and `prefers-reduced-motion` is respected globally.
2. **Orphan-free `Catalog` grid math & consolidated `AppsView` tabs**: `catalogGridColsClass` (`packages/ui/src/lib/catalog.ts:79-83`) handles 1, 2, 4, and 3-column groups cleanly across the 18 current templates with zero dangling holes, and `AppsView.tsx:841-875` reduced the old 10-tab overflow down to 6–7 top-level tabs.
3. **Overview 4-column telemetry strip**: `OverviewView.tsx:327-358` balances 4 equal cells (`CPU`, `Memory`, `Disk`, `Health`) with `tabular-nums`, accessible `role="meter"`, single-level `shadow-[var(--shadow-2)]` (no double border), and zero orphans.
4. **Role-gated, platform-native `CommandPalette`**: `CommandPalette.tsx` builds directly on `@rig/ui/command-menu`, uses `MOD_KEY` (`⌘`/`Ctrl`), gates deploy/admin actions by role, and shows a crisp keyboard footer (`m14-shots/13`).
5. **Performance-conscious lists and charts**: `LocalReposView` uses `@tanstack/react-virtual` past 20 rows alongside `SkeletonRows`, and `UsagePanel.tsx` ships clean zero-dependency SVG charts with an accessible tabular data-view toggle — well tuned for WebKitGTK.
