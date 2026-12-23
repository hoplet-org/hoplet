# Rig visual UI audit · 22 December 2026

Revision `2167372`. Scope: the visual layer of Rig Web (`apps/web`), Rig Desktop (`apps/desktop`) and the shared library (`packages/ui`). That covers hierarchy, type, color, layout, spacing, icons, surfaces, component states, motion and copy that affects scanning. Flow and permission problems are already covered in [2026-12-21-platform-ux.md](./2026-12-21-platform-ux.md) and are not repeated here.

**Method.** Six Gemini Helium (High) reviewers on Antigravity each took one slice. Their full reports are in [visual-shots/reviews/](./visual-shots/reviews/). They used the Taste skill (`design-taste-frontend`: its Dashboard and Finish rules plus `system.md`, `icons.md`, `cards.md`, `type-elements.md`, `motion.md`, `copy-tells.md`) as the main reference, with `app-ui-architecture` as the repo's layout rule. The Taste skill's marketing-only rules (section quotas, heroes, photography) were left out because this is an operator tool. I then took fresh screenshots of the running dashboard at 1440 px light and dark and at 390 px mobile ([visual-shots/](./visual-shots/)). I checked the high-severity claims against source and dropped one false positive (a sidebar "width jump" that turned out to be a full-page screenshot artifact).

---

## Verdict

Rig's base is better than most self-hosted dashboards. It has a warm-graphite OKLCH palette, a calm grotesk paired with a mono, divided-row settings panels and a status pattern where color is never the only signal. It doesn't read as AI slop at first glance.

It starts to feel hard to use one level down, for four reasons:

1. **There is no enforced type or control contract.** The semantic type scale (`--fs-display … --fs-micro`) is defined and used **0 times**. Instead there are **~870 arbitrary `text-[..px]` values across 19 sizes**, mostly half-pixel steps (11.5, 12.5, 13.5, 14.5). Buttons on web are 28 px while inputs beside them are 36 px, and Desktop buttons are 36 px. Every screen ends up slightly different, which is why the product feels "almost" polished.
2. **Color carries too many meanings.** The brand emerald (hue 158) is nearly the same hue as "healthy" (`--ok`, hue 154). Usage bars and charts reuse the status hues (amber for memory, blue = "busy" for CPU, violet for network). Light-mode amber text fails contrast, and dark-mode panels sit only 1.06:1 off the background.
3. **Boxes inside boxes.** Panel → dashed empty-state box → shadowed icon tile. Tabs wrapped in a bordered pill. Bordered rows inside bordered cards inside dialogs. Each layer adds an edge and nothing to read.
4. **Overview and lists don't start from the task.** Charts and gauges are the focal point while failures and the resource list sit below them. Catalog, Databases and Desktop rows use monograms, badge clusters and repeated per-row buttons where a scannable row would do.

Fixing the shared primitives (tokens → `Page`/`Panel`/`Status`/`EmptyState`/`Button`/`Table`/`Dialog`) will resolve roughly half of the findings below without touching individual screens.

---

## Keep these

- **Warm-graphite neutrals** ([styles.css:178](../../packages/ui/src/styles.css#L178)). `--muted-foreground` clears 6.4:1 on every surface in both themes.
- **`Status` dot + label** ([state.tsx:45](../../packages/ui/src/app/state.tsx#L45)). State is never color-only.
- **Divided-row settings** in Desktop preferences and Web Account security. This is the right pattern; extend it.
- **Global hygiene:** `text-wrap: balance` on headings, mono ligatures off, a full `prefers-reduced-motion` guard, no decorative blobs or gradients in Desktop, and contrast-verified `--primary-foreground` for every accent preset.
- **Real data surfaces:** the virtualized `LogStreamView`, the chart-table toggle in `UsagePanel`, and the `EngineMark` brand marks for databases on web.

---

## Fix these first (highest leverage)

| # | Change | Fixes | Acceptance check |
|---|---|---|---|
| 1 | **Adopt the type scale.** Wire `--fs-*` to Tailwind `text-display/title/subtitle/body/caption/micro`. Migrate `Page`, `Panel`, `Status`, `EmptyState`, `ConfirmDialog` first, then sweep the apps. Ban `text-[..px]` with an oxlint rule. | T1, T2, T3, E-T1, F-T1 | `rg "text-\[\d" apps packages` returns ~0. No reading text under 12 px. |
| 2 | **One control-height ladder.** 36 px default and 28 px compact, shared by `Button`, `Input`, `Select`, `Tabs` and `SegmentedControl` on both apps. Delete the web `Button`/`Empty`/`AlertDialog` forks in `apps/web/src/components/ui/`. | C1, C2, D-S3 | Button, input and select in one row share a height on Web and Desktop. |
| 3 | **Separate brand from status.** Move the brand accent off hue 154–158 (or make the primary action ink-only and use emerald just for focus/brand). Give usage bars and charts a neutral or dedicated data palette that never reuses `ok/busy/warn/fail`, and remove violet (`--chart-4`). | K1, K2, K4 | A "healthy" dot and a brand link are distinguishable side by side. Charts carry no status hue. |
| 4 | **Fix contrast tokens.** Darken light `--warn` and `--ok` for text (or split `--warn` / `--warn-text`). Lift dark `--card` / `--popover` to ≥1.15:1 off the background. Switch thumb uses `--primary-foreground`. Fix the ANSI and terminal light palettes. | K3, K5, K6, K7, W-C1–C3 | Every text role ≥4.5:1 and every control edge ≥3:1 in both themes and on every accent preset. |
| 5 | **Flatten surfaces.** `EmptyState` becomes borderless inside a `Panel`. Tabs lose the outer bordered pill. Dialogs use `bg-popover` in both themes. No `border` + `shadow-2` double hairlines. At most two levels of containment. | S1–S5 | Squint test: each screen shows a single level of panel edges. |
| 6 | **Rebuild Overview around incidents.** Order it as an incident/attention list, then resources (apps + DBs, failures first), then capacity. Collapse the gauges and charts into one capacity block and put charts behind "Usage" or show them only when there is a range to draw. | H1, H2 | At 1440×900 a failed app is visible and clickable without scrolling. |
| 7 | **Real marks, not monograms.** Use `EngineMark` and real app logos (simple-icons/CC0) in Catalog on both apps and in Desktop Databases. Drop the per-card `↗` arrow and the mono/sans chip mix. | I1, I2 | No two-letter monogram tiles remain. |
| 8 | **Make dialogs breathe.** Use a single scroll container (the dialog body). Split `DeployModal` and the new-app dialog into source → configure → review steps or a side sheet. Pin the footer. | L5, F-L1 | No nested scrollbars, and no field cut mid-control above the footer at 1280×720. |

---

## Findings

Severity: **H** = hurts operation or legibility now, **M** = visible inconsistency or friction, **L** = polish. Paths are relative to the repo root. Slice reports hold the full evidence for each ID.

### 1. Typography

| ID | Sev | Problem | Where | Fix |
|---|---|---|---|---|
| T1 | H | Semantic type tokens (`text-display`…`text-micro`) are used **0×**. Instead there are 871 `text-[..px]` values in 19 sizes (top: `text-[12px]` 291, `[13px]` 199, `[12.5px]` 160, `[11.5px]` 94). The shared `Page` and `Panel` hardcode `13.5px`/`14.5px`/`12.5px`. | [page.tsx:24](../../packages/ui/src/app/page.tsx#L24), [page.tsx:74-80](../../packages/ui/src/app/page.tsx#L74), worst: `SettingsView.tsx` (79), `AppsView.tsx` (58), `DeployModal.tsx` (47) | Map roles to tokens (page title 20/28 semibold, section 15/22 medium, body 13/20, caption 12/16, micro 11/14 for kbd/counters only). Codemod, then lint. |
| T2 | H | The scale skips from 16 px (title) to 28 px (display), so the page H1 uses Tailwind `text-xl` outside the scale and panels use 14.5 px. Hierarchy between page, section and row is soft: a panel title looks like a row title (see Account, Project). | [styles.css:249-254](../../packages/ui/src/styles.css#L249) | Add a 20 px step and give section titles a weight/size step (15 px medium) clearly above row labels (13 px medium). |
| T3 | H | `Status` forces `text-[13px]` even when `size="compact"`, so status pills are bigger than the badges beside them. | [state.tsx:64](../../packages/ui/src/app/state.tsx#L64) | Size the text from the `size` prop (caption for compact). |
| T4 | M | `fontWeights` sets `'opsz'`, but Schibsted Grotesk has only `wght`/`ital` axes (checked in fontsource metadata). The inline `fontVariationSettings` also overrides Tailwind weights, locking headings and table heads to 550. | [font-weight.ts:1-5](../../packages/ui/src/lib/font-weight.ts#L1) | Drop `opsz` and the inline styles. Use `font-medium` / `font-semibold`. |
| T5 | M | Mono is overused for values that aren't code: `12.0 GB / 15.3 GB`, axis ticks, `9.0%` totals, IP addresses, catalog `512 MB` chips. JetBrains Mono's wide advance makes numbers look letter-spaced next to the grotesk. | Overview ([01](./visual-shots/01-web-overview-light.png)), Account sessions ([05](./visual-shots/05-web-account-light.png)), Catalog ([04](./visual-shots/04-web-catalog-light.png)) | Reserve mono for identifiers people copy (image refs, hosts:ports, env keys, commands, hashes). Use the grotesk with `tabular-nums` for metrics and times. |
| T6 | M | `FieldLabel` is regular weight and muted gray above inputs, so labels read weaker than placeholder text. | [field.tsx](../../packages/ui/src/components/field.tsx) | `text-caption font-medium text-foreground`. Keep help text muted. |
| T7 | M | Desktop "comfortable" density scales `html { font-size: 17.5px }` while the `--fs-*` tokens stay in px, so controls grow about 9% and text 0–7%. Web body is 14 px while `--fs-body` is 13 px. | [desktop index.css:28-33](../../apps/desktop/src/index.css#L28), [styles.css:449](../../packages/ui/src/styles.css#L449) | Drive density through tokens and control heights, not the root font-size. Set `body { font: var(--fs-body)/var(--lh-body) }` in both apps. |
| T8 | L | 4–5 uppercase tracked eyebrows remain, plus `01/02/03` numbered steps in Setup and GitHub connect. | `AddServerModal.tsx:394`, `VerifyTlsPinModal.tsx:122`, `catalog.tsx:299`, `setup.tsx` | Sentence-case captions. Name the steps instead of numbering them. |
| T9 | L | OTP/2FA inputs stretch to 352–400 px for six digits, without `tabular-nums` or centering. | `account.tsx`, `login.tsx` | Fixed ~200 px, centered, tabular, letter-spaced, or six segmented cells. |

### 2. Color & contrast

| ID | Sev | Problem | Where | Fix |
|---|---|---|---|---|
| K1 | H | **Brand ≈ healthy.** `--primary` (hue 158) and `--ok` (hue 154) are the same green, so the brand accent, focus rings, "Running" dots and the "Owner" badge all say "fine". Meanwhile primary buttons are ink (`bg-foreground`), not emerald, so the identity is split across emerald tokens, ink buttons and a **pink** `#C45D86` logo square. | [styles.css:188-198](../../packages/ui/src/styles.css#L188), [logo.tsx:8-10](../../packages/ui/src/app/logo.tsx#L8), [button.tsx](../../apps/web/src/components/ui/button.tsx#L59) | Pick one: (a) ink primary actions with emerald used *only* for focus and brand mark, and shift `--ok` toward 145/teal-green with a distinct dot treatment; or (b) a non-green brand accent. Make the logo use the brand tokens. |
| K2 | H | **Status hues used as data colors.** CPU and disk bars are blue (`busy` = deploying), memory turns amber at 70%+ (reads as a warning), and network in/out charts are amber and **violet** (`--chart-4`, hue 285, banned by Taste). | Overview ([01](./visual-shots/01-web-overview-light.png), [02](./visual-shots/02-web-overview-dark.png)), [styles.css:205](../../packages/ui/src/styles.css#L205), `usage.tsx`, Desktop `UsagePanel` | Neutral ink bars that turn `warn`/`fail` only past real thresholds (e.g. 85/95%). A data palette from one hue family (graphite + one accent) for series. Drop violet. |
| K3 | H | Light `--warn` text is **2.95:1** on cards (2.54:1 on `bg-warn/15`). Light `--ok` on `bg-ok/10` is 3.99:1. | [styles.css:197-199](../../packages/ui/src/styles.css#L197), `confirm-dialog.tsx:80`, `banner.tsx:100` | Add `--warn-text: oklch(0.50 0.14 62)` / `--ok-text` for text and icons on tints. Keep the brighter values for dots and fills. |
| K4 | H | Raw Tailwind hues bypass tokens: `text-amber-200/95` and `amber-400` in light mode (1.2–1.7:1) in LocalGit/LocalBuildLog; `purple` badges in the app header, framework badges and audit; `emerald-500`/`amber-500` in logs and domains; `Badge` ships 17 raw hexes; 35 leftover `#6B97FF` fallbacks across 19 `packages/ui` files. | [LocalGitPanel.tsx:558-604](../../apps/desktop/src/panels/LocalGitPanel.tsx#L558), [LocalBuildLogPanel.tsx:97](../../apps/desktop/src/panels/LocalBuildLogPanel.tsx#L97), [$appId.tsx:175-195](../../apps/web/src/routes/_app/apps/$appId.tsx#L175), [badge.tsx:25-44](../../packages/ui/src/components/badge.tsx#L25) | Map `Badge` colors to `ok/busy/warn/fail/idle` + `neutral`. Remove `purple`/`violet`/`indigo`/`fuchsia` keys. Delete the `#6B97FF` fallbacks. |
| K5 | H | Dark elevation is flat: `--card` on `--background` is **1.06:1** (desktop `obsidian` 1.04, `oled` 1.03), so panels separate only by faint 1px lines. Dialogs, alert dialogs and sheets go *darker* in dark mode (`dark:bg-background`) with raw rgba shadows. | [styles.css:262-267](../../packages/ui/src/styles.css#L262), [dialog.tsx:285](../../packages/ui/src/components/dialog.tsx#L285), [alert-dialog.tsx:55](../../apps/web/src/components/ui/alert-dialog.tsx#L55), [sheet.tsx:54](../../apps/web/src/components/ui/sheet.tsx#L54) | Background 0.145 → card ~0.20 → popover ~0.24. Overlays use `bg-popover` + `--shadow-6` in both themes. |
| K6 | H | `Switch` thumb is hardcoded `bg-white` on `--fluid-accent`: 2.18:1 on dark emerald and 1.31:1 on the graphite preset. Off tracks and unchecked checkbox borders are ~1.1–1.2:1 against cards. A checked `Checkbox` drops its border and has no fill. | [switch.tsx:305-338](../../packages/ui/src/components/switch.tsx#L305), [checkbox.tsx:69-133](../../packages/ui/src/components/checkbox.tsx#L69) | Thumb `bg-primary-foreground` when on and `bg-background` with a ring when off. Off track `bg-input`. Checked checkbox filled ink. |
| K7 | H | Logs and terminal: the light ANSI palette fails AA (2.8–4.4:1); dark ANSI `black` is 1.9:1; timestamps use `muted-foreground/75` (3.66:1) on web and `zinc-500` (4.05/4.21:1) on Desktop; terminals ignore Desktop surface presets. | [ansi.ts:26-43](../../apps/web/src/lib/ansi.ts#L26), [terminal.tsx:15-26](../../apps/web/src/components/app/terminal.tsx#L15), [log-viewer.tsx:123](../../apps/web/src/components/app/log-viewer.tsx#L123), [LogStreamView.tsx:446](../../apps/desktop/src/panels/LogStreamView.tsx#L446) | Use a contrast-checked ANSI set per theme built from `--terminal-*` tokens, and clamp 256/RGB escapes to a minimum luminance difference. |
| K8 | M | `ServerRail` server tiles use `text-white` on Tailwind-500 accents and fail AA on 8 of 9 presets (amber 2.15:1). | [ServerRail.tsx:123](../../apps/desktop/src/components/ServerRail.tsx#L123) | Use preset-matched foregrounds, as the `--primary-foreground` presets already do. |
| K9 | M | Drift tab paints `expected`/`actual` in pass/fail green/red. The diff/conflict UIs use error red for "old value". | `ProjectDriftTab`, [EnvDiffPanel.tsx](../../apps/desktop/src/panels/EnvDiffPanel.tsx), `ConflictResolverModal.tsx` | Diffs: removed = muted strike / `fail` tint at low chroma, added = `ok` tint, changed = `warn` marker in the gutter only. Not "error". |
| K10 | L | Placeholder text is 4.47:1 in light mode. Focus is a 1px ring on buttons but just a gray border change on inputs. | [input.tsx:19-26](../../packages/ui/src/components/input.tsx#L19), [styles.css:475](../../packages/ui/src/styles.css#L475) | Use the full `muted-foreground` for placeholders. Define one shared `focus-visible:ring-2 ring-[--focus-ring] ring-offset-1` for every control. |

### 3. Surfaces, layout & spacing

| ID | Sev | Problem | Where | Fix |
|---|---|---|---|---|
| S1 | H | **Triple nesting.** `EmptyState` draws its own dashed `rounded-xl` box and a shadowed icon tile, so inside a `Panel` you see three concentric edges (Overview "Nothing deployed yet", app tabs). | [state.tsx:90-95](../../packages/ui/src/app/state.tsx#L90), [01](./visual-shots/01-web-overview-light.png) | Flat by default: icon (no tile), one line, one action, `py-10`. Add `bordered` only for page-level empties. |
| S2 | H | Desktop flows nest 3–4 bordered boxes (ServerSnapshot restore preview, DeployModal, Adopt, ConflictResolver), and web Approvals and Usage nest bordered rows inside `Panel`. | [ServerSnapshotPanel.tsx](../../apps/desktop/src/panels/ServerSnapshotPanel.tsx), [DeployModal.tsx](../../apps/desktop/src/modals/DeployModal.tsx), `project-config-panels.tsx` | Use hairline-divided flush sections inside one surface. |
| S3 | M | Tab bars sit inside a bordered, padded pill container with an icon on every tab (Project, Catalog, Account, General → Logo). Deployments/Previews stack two such bars. | [03](./visual-shots/03-web-project-light.png), [04](./visual-shots/04-web-catalog-light.png), [tabs.tsx](../../packages/ui/src/components/tabs.tsx) | Page-level tabs are underline tabs on the page edge, without icons. Use a segmented control only for 2–4 view options (time range, mode). |
| S4 | M | `border` + `shadow-[var(--shadow-2)]` double hairlines on Overview incident panel and Desktop cards. | Overview, `OverviewView.tsx` | Use one edge, either a border or the shadow ring. |
| S5 | M | `Table` renders every body cell in `muted-foreground` until hover, uses `border-accent/40` dividers and has no numeric alignment. | [table.tsx:500-570](../../packages/ui/src/components/table.tsx#L500) | Foreground ink at rest, `border-border` dividers, and a `numeric` prop (`text-right tabular-nums`). |
| L1 | H | `DiskBanner` is `sticky top-0 z-30` beneath a `sticky top-0 z-20` header, so on scroll it slides over the header. | [banner.tsx:357](../../packages/ui/src/components/banner.tsx#L357), [_app.tsx:177-185](../../apps/web/src/routes/_app.tsx#L177) | Render the banner inside the header stack (one sticky wrapper), or make it non-sticky below the header. |
| L2 | H | Row columns zig-zag: status dots and trailing actions shift between rows (Projects, Overview Apps, Project services) because widths depend on content and `justify-end`. | `projects/index.tsx`, `_app/index.tsx`, `$projectId.tsx` | Fixed column template per list (`grid-cols-[1fr_auto_8rem_6rem_2rem]`). Status always in the same column. |
| L3 | H | Desktop chrome stacks a native titlebar, an `h-11` breadcrumb bar and a `Page` header, while the rail and sidebar take 284 px (30%) of a 960 px window. A 4-row shortcut cheat sheet takes ~115 px of sidebar. A second "Deploy App" button sits in the sidebar. | [App.tsx:876-880](../../apps/desktop/src/App.tsx#L876), `ServerRail.tsx` | Merge the breadcrumb into the title area. Collapse the sidebar to icons below 1100 px. Move shortcuts into the command palette and `?`. Keep one Deploy CTA per view. |
| L4 | M | Content width is `max-w-6xl` for everything, so single-column settings forms stretch to ~1090 px and a 6-character badge input spans the page. | [page.tsx:18](../../packages/ui/src/app/page.tsx#L18), [06](./visual-shots/06-web-general-dark.png) | `Page width="narrow"` (≈720 px) for settings and forms, wide for lists and logs. |
| L5 | H | Creation dialogs double-scroll: `FieldGroup max-h-[min(62vh,560px)] overflow-y-auto` inside a dialog that already scrolls at `90dvh`. Catalog and Adopt use `max-h-[85vh] overflow-y-auto` on top of that. Fields get cut mid-control above the footer. | [new-app-dialog.tsx:249](../../apps/web/src/components/app/new-app-dialog.tsx#L249), [catalog.tsx:434](../../apps/web/src/routes/_app/catalog.tsx#L434), [adopt-container-dialog.tsx:47](../../apps/web/src/components/app/adopt-container-dialog.tsx#L47), [dialog.tsx:286](../../packages/ui/src/components/dialog.tsx#L286) | `Dialog` owns a header/body/footer layout: body scrolls, footer pinned. Remove inner `max-h`. |
| L6 | M | Mobile: the breadcrumb hides the parent link and keeps only the duplicated page title. `DbRow` truncates the port out of `host:port`. Overview stacks four ~170 px charts before Apps. | [_app.tsx:326](../../apps/web/src/routes/_app.tsx#L326), [07](./visual-shots/07-web-overview-mobile.png) | Show a back link `‹ Projects` on mobile. Truncate the host from the middle and keep the port. Put charts after resources on mobile. |
| L7 | M | Hover-only Pin controls leave a 28 px dead gap and can't be reached on touch. The top-bar icon buttons are under 44 px on touch. | `app-sidebar.tsx`, `_app.tsx` | Show pins on row focus and hover with the gap collapsed. Use 44 px hit areas under `pointer: coarse`. |
| L8 | L | Light `--surface-3..8` are identical white, and `--shadow-6..8` stack 6–8 layers (paint cost on WebKitGTK). Header uses `backdrop-blur-md`. | [styles.css:234-239](../../packages/ui/src/styles.css#L234), [_app.tsx:177](../../apps/web/src/routes/_app.tsx#L177) | Keep four surfaces and 2–3-layer shadows. Use an opaque header `bg-background`. |

### 4. Hierarchy & information design

| ID | Sev | Problem | Where | Fix |
|---|---|---|---|---|
| H1 | H | **Overview's focal point is capacity, not incidents.** The gauge strip and 2×2 charts duplicate CPU and memory (with different values: 32% live vs 17% sample) and draw near-empty bands on sparse hosts. "Allocated 0 B (0.00x)" is noise. Apps (the thing you act on) start below 720 px. `Rig v0.1.0` sits in the action slot. | [_app/index.tsx](../../apps/web/src/routes/_app/index.tsx), `usage.tsx`, [01](./visual-shots/01-web-overview-light.png) | Order: attention list (failed, degraded, deploying) → resources table with failures first → one capacity row (CPU, memory, disk, engine, proxy) with sparklines → full charts in a `Usage` disclosure or page. Move the version to the account menu or footer. |
| H2 | M | Desktop Overview repeats failed apps directly under "Needs attention", puts status dots on metric labels instead of values, and pushes Host usage below the fold. | `OverviewView.tsx` | Same structure as H1, and a single list for attention items. |
| H3 | H | App header stacks competing colored badges (blue build type, purple framework) beside the H1. Desktop app rows carry status pill + build badge + mono meta line + 2–3 buttons per row (Deploy/Logs/Shell repeated on every row). | [$appId.tsx:175-195](../../apps/web/src/routes/_app/apps/$appId.tsx#L175), `AppsView.tsx`, [m04/11](./m04-shots/11-desktop-apps-list-1440.png) | Header: name, status dot, URL (link), one primary action, overflow menu. Rows: name, status, source, updated (max four facts). Actions on hover/focus plus a row overflow. Build type as muted text, not a colored badge. |
| H4 | M | Deployments list leads with repeated status pills instead of the commit message, trigger and duration. | `deployments.tsx` | Row = commit subject (primary), short SHA + branch + trigger (muted), duration, relative time, status icon at the end. |
| H5 | M | Empty `Endpoints` panel takes ~260 px above the fold on app Overview, pushing metrics and crash triage down. | `$appId/index.tsx` | Collapse empty panels to a single inline "No domain · Add domain" row. |
| H6 | H | `TopologyView` shows no topology at all (a list of tabs and controls), duplicates "Conflict · Resolve" next to "Resolve conflict" and has an unlabeled stacked RAM bar. | [TopologyView.tsx](../../apps/desktop/src/views/TopologyView.tsx) | Either rename it to "Project config" or draw a simple service → database/domain graph. Add one resolve action and a RAM legend with values. |
| H7 | M | Project page doesn't sort failed apps first. The `rig.toml · rev N` chip uses a green status dot (looks like health). The empty state is a 3-card trio. | [$projectId.tsx](../../apps/web/src/routes/_app/projects/$projectId.tsx), [03](./visual-shots/03-web-project-light.png) | Sort failures first. Show the revision as plain muted text. Use a single-line empty state with "Add app". |
| H8 | M | Desktop `DatabasesView` shows each DB as a floating card with a permanent "Danger zone" strip on every row. | `DatabasesView.tsx` | Table rows. Destructive actions live in the DB detail's danger section. |

### 5. Icons & imagery

| ID | Sev | Problem | Where | Fix |
|---|---|---|---|---|
| I1 | H | Catalog (web *and* Desktop) uses two-letter mono monograms in tinted squares ("UK", "GO", two "ME" collisions), which the Taste skill calls out as an icon-in-tinted-square tell. Desktop Databases uses a generic blue icon although web has `EngineMark`. | [catalog.ts:51-55](../../packages/ui/src/lib/catalog.ts#L51), `CatalogView.tsx`, `DatabasesView.tsx`, [04](./visual-shots/04-web-catalog-light.png) | Ship real one-color marks (simple-icons/CC0) in `catalog.json`. Reuse `EngineMark` on Desktop. Fall back to a neutral app glyph, not initials. |
| I2 | M | Every catalog card has a routine `↗` arrow plus ~40 gray chips mixing mono (`512 MB`) and sans (`1 volume`). Cards repeat 3 colored badges on Desktop. | `catalog.tsx`, `CatalogView.tsx` | Drop the arrow (the whole card is the link). Show one muted meta line ("512 MB · 1 volume · auto-secrets") in the grotesk. |
| I3 | M | Icon sizes mix `size-3/3.5/4/4.5/5`, and strokes vary across eight widths (1.5, 1.6, 1.65, 1.7, 1.75, 2, 2.25, 2.5). `Button` thickens stroke 1.5→2 on hover. | Repo-wide (116× `size-3.5`, 105× `size-4`), [button.tsx:275-330](../../packages/ui/src/components/button.tsx#L275) | 16 px icons in 28–36 px controls and 14 px in dense rows, one stroke (1.75) via a shared `Icon` wrapper. No hover stroke animation. |
| I4 | M | Account settings rows each get a decorative icon tile (lock, shield, key, globe) that appears only on this page. Panel header icons are inconsistent across Desktop settings. | [05](./visual-shots/05-web-account-light.png), `account.tsx`, `SettingsView.tsx` | Remove the tiles. Use icons only where they distinguish items in a list (device type, engine). |
| I5 | L | MySQL mark renders an illegible wordmark at 16 px. The logo uses `crispEdges` on a rounded rect. | `service-icons.tsx`, [logo.tsx](../../packages/ui/src/app/logo.tsx) | Use the dolphin glyph only, and anti-aliased edges. |

### 6. Components & states

| ID | Sev | Problem | Where | Fix |
|---|---|---|---|---|
| C1 | H | Two component stacks: web `Button` default = 28 px (`h-7`) while Desktop `@rig/ui` default = 36 px; `buttonVariants({size:'xs'})` = 24 px vs `<Button size="xs">` = 28 px. There is also `AlertDialog` (web) vs `ConfirmDialog` (Desktop), and two `EmptyState`s. | [web button.tsx:16-74](../../apps/web/src/components/ui/button.tsx#L16), [ui button.tsx:48](../../packages/ui/src/components/button.tsx#L48), [alert-dialog.tsx](../../apps/web/src/components/ui/alert-dialog.tsx), [confirm-dialog.tsx](../../packages/ui/src/components/confirm-dialog.tsx) | Converge on `@rig/ui` and delete the web forks. |
| C2 | M | Raw `<input>`, radios, checkboxes and hand-rolled password toggles bypass `@rig/ui` (Setup, Desktop modals, EnvDiff add form without visible labels). `<Tabs>` is used as a radio control 8× on Account. | `setup.tsx`, `AddServerModal.tsx`, `EnvDiffPanel.tsx`, `account.tsx` | Use `PasswordInput`, `Checkbox`, `SegmentedControl` (a radiogroup) for choices and `Tabs` only for panels. |
| C3 | H | `InputCopy` is `select-none truncate`, so one-time tokens, recovery codes and CLI commands are clipped and can't be selected if the clipboard fails. Three different secret-reveal patterns exist, and recovery-code Copy is a bare icon. | [input-copy.tsx:342](../../packages/ui/src/components/input-copy.tsx#L342), `tokens.tsx:308`, `alerts.tsx:447`, `account.tsx:1486` | Wrap or scroll horizontally, keep it selectable, and use one `SecretReveal` component (mono block, labeled "Copy" button, "Shown once" note). |
| C4 | H | Inline destructive actions (Team remove, Alerts remove, 2FA turn off, Previews trash) have no danger styling and sit 2 px from safe actions. Catalog's non-destructive "Close summary" is styled red. | `team.tsx:236`, `alerts.tsx:215`, `account.tsx:1166`, `previews.tsx`, `catalog.tsx` | Put destructive items in the row overflow menu with danger text and a confirm. Red only for destruction. |
| C5 | M | Instant `Switch` mixed with Save forms (General org identity, Snapshot reminders, Topology slider + instant select). Deferred forms use `Switch` (`Strip path`, `Secret`). | `general.tsx`, `ServerSnapshotPanel.tsx`, `TopologyView.tsx`, `domains.tsx`, `environment.tsx` | `Switch` means instant, `Checkbox` means deferred. Keep each instant group in its own block. |
| C6 | M | `DialogHeader` lacks right padding for the close `×`, and `TokenSecretDialog`/`CodesStep` show a dead `×` that ignores clicks and Esc. | [dialog.tsx](../../packages/ui/src/components/dialog.tsx), `AccountSettingsPanel.tsx`, `account.tsx` | Add `pr-10` to the header. Hide the close button when dismissal is blocked. |
| C7 | M | Loading: Desktop `Suspense` shows a centered spinner. LogViewer stacks up to three chrome bars and truncates status to "B…" on mobile. | `App.tsx`, `log-viewer.tsx` | Skeletons that match the layout, and one toolbar. |
| C8 | L | Audit log wraps every action in a colored `Badge` and shows UUID targets. Tables differ in timestamp alignment and truncation tooltips. | `audit.tsx`, `team.tsx`, `tokens.tsx` | Show the action as plain text with a verb icon and human-readable targets with the UUID in a tooltip. Use one timestamp column style (right, tabular, relative + absolute title). |

### 7. Motion

| ID | Sev | Problem | Where | Fix |
|---|---|---|---|---|
| M1 | M | `spring.slow` has `bounce: 0.12` (all dialogs), and `Banner` pops in from `scale(0.4)`. Incident banners shouldn't bounce. | [springs.ts:20](../../packages/ui/src/lib/springs.ts#L20), [banner.tsx:190](../../packages/ui/src/components/banner.tsx#L190) | `bounce: 0`. Banner fades in with a height expand from 0.98 scale over 160 ms. |
| M2 | L | Perpetual `animate-pulse` dots (rail, sidebar, rows, terminal tab) and a `layoutId` spring on the rail. ~12k LOC of Fluid primitives exist mainly for sliding hover pills and morphing tooltips (`radio-group.tsx` has 0 callers). | `state.tsx:65`, `ServerRail.tsx`, [packages/ui/src/components/](../../packages/ui/src/components/) | Pulse only while an operation is actually in progress, and stop when it settles. Delete dead primitives and replace single-caller mega-components gradually. |

### 8. Copy that slows scanning

| ID | Sev | Problem | Fix |
|---|---|---|---|
| W1 | M | Panel and dialog descriptions often restate the title or explain obvious controls (e.g. "Sidebar & sign-in preview" under the org card, many dialog subtitles). Constraint notes like "Used as favicon and on sign-in" are fine. Overview `Apps` header counts databases. `Usage · 6 samples · 30s steps` is debug info in a header. | Keep only constraint and consequence notes. Rename to "Resources" or split the counts. Move sampling info into the chart tooltip. |
| W2 | L | Stray spacing ("4 expired ."), literal markdown backticks in `BulkImportDialog`, robotic "It {crash.reason}.", routine `→` arrows in buttons ("Manage tokens →", "Settings → Backup" in mono). | Fix strings. Drop arrows unless the button navigates away from the app. |
| W3 | L | Raw enums and UUIDs leak into the command menu, approvals, secrets and audit. | Map them to human labels and keep IDs in tooltips. |

---

## Suggested order of work

```mermaid
flowchart LR
  A["Tokens: type scale, contrast, brand vs status, dark elevation"] --> B["Primitives: Button/Input heights, Dialog layout, EmptyState, Table, Status, Switch/Checkbox, InputCopy"]
  B --> C["Shell: header/banner, Page widths, tabs, Desktop chrome"]
  C --> D["Screens: Overview, app header/rows, Catalog marks, Deploy/New-app dialogs, Topology"]
  D --> E["Polish: icons, motion, copy, lint rule"]
```

1. **Week 1, tokens** (K1–K7, T1–T2, T4, T7, L8). Most of this is CSS-only and touches every screen at once.
2. **Week 2, primitives** (C1–C3, C6, S1, S3, S5, L5, T3, K6, M1). Delete the web forks. Add `text-[..px]`, raw-palette and `#6B97FF` lint rules so drift can't come back.
3. **Week 3, shell and Overview** (L1–L4, L6–L7, H1–H2, H7).
4. **Week 4, screens** (H3–H6, H8, I1–I4, C4–C5, C7–C8, S2, K8–K9).
5. **Ongoing:** W1–W3, M2, I5, T8–T9.

Verify each phase in both themes at 1440×900, 1280×720, 960×640 (Desktop min) and 390×844 with the existing `apps/web/e2e/shots.mjs`, and add a contrast check over the token pairs in K3–K7.

## Evidence

- Fresh captures (revision `2167372`, local dev stack): [visual-shots/](./visual-shots/). Older captures were cross-checked against source before being cited: [m03](./m03-shots/), [m04](./m04-shots/), [m11](./m11-shots/), [m12](./m12-shots/), [m13](./m13-shots/), [m14](./m14-shots/).
- Slice reports with full file:line evidence, computed contrast tables and grep counts: [A foundations](./visual-shots/reviews/audit-A-foundations.md), [B web shell](./visual-shots/reviews/audit-B-web-shell.md), [C web app detail](./visual-shots/reviews/audit-C-web-app-detail.md), [D web settings](./visual-shots/reviews/audit-D-web-settings.md), [E desktop shell](./visual-shots/reviews/audit-E-desktop-shell.md), [F desktop panels](./visual-shots/reviews/audit-F-desktop-panels.md).
- Not covered live: the app-detail pages (the dev data had no apps, so those findings come from source and the m04–m11 captures) and the Desktop app (source and existing captures only; it was not launched).
