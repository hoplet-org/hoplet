# Slice A — Design System Foundations & Shared Primitives

Rig's warm-graphite OKLCH base palette (`packages/ui/src/styles.css`) and two-step size ladder (`36px` / `28px`) give the product a calm, distinctive foundation — both light (`d_-light.png`) and dark (`d_-dark.png`) modes feel much closer to a real developer tool than generic SaaS. However, the foundation is undermined by **split ownership between Fluid Functionalism's vendored defaults (~20,000 LOC in `packages/ui/src/components/`), Rig's own app primitives (`packages/ui/src/app/`), and `apps/web/src/components/ui/`**, producing broken contrast in real controls, 19 competing ad-hoc `text-[..px]` sizes (871 occurrences), inconsistent focus rings and button heights, and a split primary-accent identity (emerald `--primary` vs ink `Button` vs pink `Logo`). **Single biggest problem:** the typography and control primitives do not enforce one coherent contract — half-pixel `text-[12.5px]`/`text-[11.5px]` overrides bypass `--fs-*` tokens across 69 files while duplicate `Button`, `EmptyState`, and confirmation dialog wrappers diverge between web and desktop.

---

## Findings

### [High] COLOR — Light-mode `--warn` fails WCAG AA text and UI contrast everywhere it renders
- **Where:** [styles.css:197-199](file:///home/xlr8/code/rig/packages/ui/src/styles.css#L197-L199), [confirm-dialog.tsx:80](file:///home/xlr8/code/rig/packages/ui/src/components/confirm-dialog.tsx#L80), [banner.tsx:100-115](file:///home/xlr8/code/rig/packages/ui/src/components/banner.tsx#L100-L115)
- **Problem:** Light `--warn` (`oklch(0.68 0.145 72)` ≈ `#ce8703`) yields **2.95:1** on `--card` (`#fffffe`), **2.67:1** on `bg-warn/10`, and **2.54:1** on `bg-warn/15` (used by `ConfirmDialog`'s warning icon tile). In `Banner`, the light-mode warning glyph's `stroke-background` mark over `--warn` is **2.78:1**, failing both text (4.5:1) and non-text UI (3:1) thresholds.
- **Taste/rule:** `system.md` (Colour: every text role ≥ 4.5:1; UI/icon contrast ≥ 3:1); `PRODUCT.md` (WCAG AA contrast across light and dark modes).
- **Fix:** Darken light `--warn` to `oklch(0.56 0.145 64)` (or split `--warn` fill vs `--warn-text` at `oklch(0.49 0.14 60)` ≈ ≥ 4.8:1 on card and tinted fills). Similarly darken light `--ok` (`oklch(0.55 0.135 154)` = 4.54:1 on card, **3.99:1** on `bg-ok/10`, **4.27:1** banner checkmark) to `oklch(0.50 0.135 154)`.

### [High] COLOR — `Switch` thumb is hardcoded `bg-white`, becoming nearly invisible in dark mode presets
- **Where:** [switch.tsx:308-309](file:///home/xlr8/code/rig/packages/ui/src/components/switch.tsx#L308-L309), [switch.tsx:338](file:///home/xlr8/code/rig/packages/ui/src/components/switch.tsx#L338) (screenshot: [08-app-settings-general-1440.png](file:///home/xlr8/code/rig/docs/audit/m03-shots/08-app-settings-general-1440.png))
- **Problem:** The checked `Switch` track uses `var(--fluid-accent)` (light in dark mode) behind a hardcoded `bg-white` thumb. Contrast between thumb and track collapses to **2.18:1** on default emerald (`oklch(0.74 0.135 158)`), **1.98:1** on `amber` (`oklch(0.79 0.14 70)`), and **1.31:1** on `graphite` (`oklch(0.91 0.006 75)` — white on near-white). In `08-app-settings-general-1440.png`, the unchecked white thumb also competes visually with checked switches.
- **Taste/rule:** `system.md` (Colour / UI contrast ≥ 3:1); `app-ui-architecture` Gate 3 (instant-apply Switch legibility).
- **Fix:** Replace `bg-white` on `SwitchPrimitive.Thumb` with `bg-primary-foreground` when checked (every accent preset already ships a contrast-verified `--primary-foreground`: 8.58:1 emerald, 9.53:1 amber, ~15:1 graphite) and `bg-muted-foreground` (or `bg-foreground/80`) when unchecked. Remove the stale `#6B97FF` fallback.

### [High] TYPE — Ad-hoc half-pixel `text-[..px]` soup bypasses the `--fs-*` type scale (871 occurrences, 19 sizes)
- **Where:** [page.tsx:24](file:///home/xlr8/code/rig/packages/ui/src/app/page.tsx#L24), [page.tsx:74](file:///home/xlr8/code/rig/packages/ui/src/app/page.tsx#L74), [page.tsx:80](file:///home/xlr8/code/rig/packages/ui/src/app/page.tsx#L80), [state.tsx:62](file:///home/xlr8/code/rig/packages/ui/src/app/state.tsx#L62), [state.tsx:96-98](file:///home/xlr8/code/rig/packages/ui/src/app/state.tsx#L96-L98), [confirm-dialog.tsx:99](file:///home/xlr8/code/rig/packages/ui/src/components/confirm-dialog.tsx#L99), [confirm-dialog.tsx:108](file:///home/xlr8/code/rig/packages/ui/src/components/confirm-dialog.tsx#L108), plus **333 hits in 39 `apps/web/src` files** and **529 hits in 30 `apps/desktop/src` files**. Worst offenders: `apps/desktop/src/views/SettingsView.tsx` (79), `AppsView.tsx` (58), `DeployModal.tsx` (47), `DesktopSettingsView.tsx` (46), `apps/web/src/components/app/new-app-dialog.tsx` (34), `settings/account.tsx` (28), `settings/audit.tsx` (21).
- **Problem:** Even Rig's own shared `Page`, `Panel`, `Status`, `EmptyState`, and `ConfirmDialog` ignore the `--fs-*` / `--text-*` scale defined in `styles.css:249-254` and hardcode `text-[13.5px]`, `text-[14.5px]`, `text-[12.5px]`, `text-[15px]`. Across the repo, **19 distinct arbitrary pixel sizes** exist (`10`, `10.5`, `11`, `11.5`, `12`, `12.5`, `13`, `13.5`, `14`, `14.5`, `15`, `15.5`, `16`, `18`, `20`, `22`, `26`, `28`, `30px`) — including **129 hits ≤ 11.5px** and **7 hits ≤ 10.5px**. Hardcoded `px` values also bypass desktop `data-density` scaling.
- **Taste/rule:** `system.md` (Type: "One calm scale... one type size per role; nothing under 13px for reading copy"); `type-elements.md`.
- **Fix:** Collapse typography onto Rig's 6 named roles (`display`, `title`, `subtitle`, `body`, `caption`, `micro`) via Tailwind v4 `--text-*` tokens or `typeClass(...)` from `@rig/ui/lib/type-scale`, migrate `Page`/`Panel`/`Status`/`EmptyState`/`ConfirmDialog` first, and keep body/secondary reading text at ≥ 12px (`11px` only for kbd caps/counters).

### [High] CONSISTENCY — Duplicate `Button`, `EmptyState`, and confirmation dialog primitives diverge between web and desktop
- **Where:** [button.tsx:16-35](file:///home/xlr8/code/rig/apps/web/src/components/ui/button.tsx#L16-L35) & [button.tsx:66-74](file:///home/xlr8/code/rig/apps/web/src/components/ui/button.tsx#L66-L74) (40 web callers) vs [button.tsx:48-51](file:///home/xlr8/code/rig/packages/ui/src/components/button.tsx#L48-L51) (29 desktop callers); [empty.tsx:1-103](file:///home/xlr8/code/rig/apps/web/src/components/ui/empty.tsx#L1-L103) + [state.tsx:16-38](file:///home/xlr8/code/rig/apps/web/src/components/app/state.tsx#L16-L38) vs [state.tsx:74-108](file:///home/xlr8/code/rig/packages/ui/src/app/state.tsx#L74-L108); [alert-dialog.tsx:1-187](file:///home/xlr8/code/rig/apps/web/src/components/ui/alert-dialog.tsx#L1-L187) (15 web callers) vs [confirm-dialog.tsx:1-147](file:///home/xlr8/code/rig/packages/ui/src/components/confirm-dialog.tsx#L1-L147) (10 desktop callers).
- **Problem:** Two parallel component stacks produce measurably different controls on web vs desktop:
  - **Button heights contradict each other:** web's `<Button size="default">` resolves to Fluid's `compact` (**28px** `h-7`), while desktop's `@rig/ui/button` `size="default"` is **36px** (`h-9`). Worse, web's `buttonVariants({ size: 'xs' })` renders **24px** (`h-6`) while `<Button size="xs">` renders **28px** (`h-7`) — and web's default 28px button doesn't match web's default 36px `<Input>` (`d_settings_tokens-light.png` shows the smaller 28px `+ New token`).
  - **Confirmation dialogs diverge:** web uses `AlertDialog` (custom dark bg/border/shadow, footer strip, no typed-target helper), while desktop uses `ConfirmDialog` (built on `Dialog`, icon tile, mono target pill, typed-target confirmation).
  - **Empty states diverge:** `packages/ui/src/app/state.tsx` wraps an icon in `size-11 rounded-xl bg-hover shadow-[var(--shadow-1)]` with `text-[15px]`/`text-[13.5px]`, while web wraps shadcn `Empty` with `size-8 rounded-lg bg-muted` and `text-[15px]`/`text-[13px]`.
- **Taste/rule:** `app-ui-architecture` Step 0 ("Never invent parallel styles or one-off containers when shared primitives exist"); `AGENTS.md` (shared `@rig/ui`).
- **Fix:** Retire `apps/web/src/components/ui/empty.tsx`, unify `buttonVariants` and `<Button>` sizes (`default` = 36px or `compact` = 28px explicitly, never mismatched between `Button` and `buttonVariants`), and converge `AlertDialog` onto `@rig/ui/confirm-dialog`.

### [High] SURFACE — Dark-mode card/popover elevation fails panel-separation contrast (1.03–1.13:1)
- **Where:** [styles.css:262-267](file:///home/xlr8/code/rig/packages/ui/src/styles.css#L262-L267), [index.css:43-90](file:///home/xlr8/code/rig/apps/desktop/src/index.css#L43-L90) (screenshots: [d_-dark.png](file:///home/xlr8/code/rig/apps/web/e2e/shots/d_-dark.png), [05-desktop-shell-multi-server-1440-dark.png](file:///home/xlr8/code/rig/docs/audit/m03-shots/05-desktop-shell-multi-server-1440-dark.png))
- **Problem:** Dark `--card` (`oklch(0.186 0.0045 70)` ≈ `#141311`) on `--background` (`oklch(0.148 0.004 70)` ≈ `#0c0a09`) has only **1.06:1** contrast; `--popover` on `--background` is **1.13:1**. Desktop presets are equally flat: `obsidian` **1.04:1**, `slate` **1.06:1**, `oled` **1.03:1**. `--border` on `--card` is **1.34:1** dark (**1.38:1** light), and `--input` is **1.75:1** dark (**1.60:1** light). In `d_-dark.png` and `05-desktop-shell-multi-server-1440-dark.png`, panels read as near-black slabs held apart only by faint 1px lines.
- **Taste/rule:** `system.md` (Colour: "Panels on a dark ground stand a clear step off it: 1.3:1 or more... Never grey on grey").
- **Fix:** Raise dark `--card` / `--surface-3` luminance by ~+0.05–0.06 OKLCH (e.g., `--background: 0.145`, `--card: 0.225`, `--popover: 0.265`, and lift `obsidian`/`oled`/`slate` proportionally) and boost `--input` contrast so form fields remain clearly bounded without relying on shadows.

### [High] SURFACE — Dark-mode `DialogContent`, `AlertDialogContent`, and `SheetContent` invert elevation (`dark:bg-background`)
- **Where:** [dialog.tsx:284-285](file:///home/xlr8/code/rig/packages/ui/src/components/dialog.tsx#L284-L285), [alert-dialog.tsx:55](file:///home/xlr8/code/rig/apps/web/src/components/ui/alert-dialog.tsx#L55), [sheet.tsx:54](file:///home/xlr8/code/rig/apps/web/src/components/ui/sheet.tsx#L54)
- **Problem:** All three modal/drawer primitives use `bg-card` in light mode, then flip to `dark:bg-background` (**darker** than `--card` and `--popover`!) in dark mode, with hardcoded `dark:border-white/12` and a raw `dark:shadow-[0_24px_64px_-12px_rgba(0,0,0,0.85),inset_0_1px_0_0_rgba(255,255,255,0.06)]` (bypassing `--shadow-6`). Elevated overlays sink *behind* the luminance of the cards they cover.
- **Taste/rule:** `interface-design` (surface layering); `system.md` (one shadow/token system, elevated surfaces step lighter in dark mode).
- **Fix:** Change all three to `bg-popover text-popover-foreground border border-border shadow-[var(--shadow-6)]` in both themes, removing `dark:bg-background`, `dark:border-white/12`, and hardcoded `rgba(...)` shadow overrides.

### [Medium] COLOR — Focus indicator contract splits between emerald ring (`Button`/`Select`/`Switch`) and neutral hairline (`Input`/`Textarea`)
- **Where:** [input.tsx:19](file:///home/xlr8/code/rig/packages/ui/src/components/input.tsx#L19), [input.tsx:26](file:///home/xlr8/code/rig/packages/ui/src/components/input.tsx#L26), [textarea.tsx:33](file:///home/xlr8/code/rig/packages/ui/src/components/textarea.tsx#L33), [textarea.tsx:41](file:///home/xlr8/code/rig/packages/ui/src/components/textarea.tsx#L41), vs [button.tsx:30](file:///home/xlr8/code/rig/packages/ui/src/components/button.tsx#L30), [select.tsx:239](file:///home/xlr8/code/rig/packages/ui/src/components/select.tsx#L239), [switch.tsx:297](file:///home/xlr8/code/rig/packages/ui/src/components/switch.tsx#L297), [styles.css:475-478](file:///home/xlr8/code/rig/packages/ui/src/styles.css#L475-L478)
- **Problem:** `Input` and `Textarea` explicitly use `outline-none` and `focus:border-foreground/45` — completely omitting `--focus-ring` — while `Button`, `Select`, `Checkbox`, `Switch`, `Tabs`, and `PasswordInput`'s eye toggle draw `focus-visible:ring-1 focus-visible:ring-[color:var(--focus-ring)]`. Tabbing down a form jumps abruptly between a subtle gray border change and a colored 1px ring (which is also thinner than the recommended `2px`).
- **Taste/rule:** `system.md` (Access: "Focus shows at once: `:focus-visible`, 2px in `--action`, 3:1 on the ground"); `PRODUCT.md` (keyboard-first operation, visible `:focus-visible` rings).
- **Fix:** Define one shared focus utility/constant in `packages/ui/src/lib/` (e.g., `focus-visible:ring-2 focus-visible:ring-[color:var(--focus-ring)]`) and apply it uniformly to `Input`, `Textarea`, `Select`, `Button`, `Checkbox`, `Switch`, `Tabs`, and `InputCopy`.

### [Medium] COLOR — Split brand/accent identity: `--primary` is emerald, `Button` is ink, `Logo` is pink, and `Badge` uses 17 raw hexes
- **Where:** [styles.css:161-185](file:///home/xlr8/code/rig/packages/ui/src/styles.css#L161-L185), [button.tsx:43](file:///home/xlr8/code/rig/packages/ui/src/components/button.tsx#L43), [button.tsx:131](file:///home/xlr8/code/rig/packages/ui/src/components/button.tsx#L131), [logo.tsx:8-10](file:///home/xlr8/code/rig/packages/ui/src/app/logo.tsx#L8-L10), [badge.tsx:25-44](file:///home/xlr8/code/rig/packages/ui/src/components/badge.tsx#L25-L44) (screenshots: [05-desktop-shell-multi-server-1440-dark.png](file:///home/xlr8/code/rig/docs/audit/m03-shots/05-desktop-shell-multi-server-1440-dark.png), [d_-dark.png](file:///home/xlr8/code/rig/apps/web/e2e/shots/d_-dark.png))
- **Problem:** Four separate color systems fight for "brand/primary": (1) `styles.css` defines `--primary` as emerald, so `AvatarBadge`, `EmptyDescription a:hover`, and desktop's active rail icon are emerald; (2) `Button variant="primary"` ignores `--primary` and fills with `--foreground` (ink), while `Button variant="destructive"` uses Tailwind `--color-red-500`/`red-700`/`red-400` fallbacks instead of `--destructive`/`--fail`; (3) `Logo` hardcodes `#12151C`, `#EDF1F6`, and a **pink** `#C45D86` square unrelated to emerald; (4) `Badge` hardcodes 17 raw Tailwind hexes (`#10b981`, `#ef4444`, etc.) mixed with `color-mix(in srgb, ...)` instead of Rig's OKLCH `--ok`/`--busy`/`--warn`/`--fail`/`--idle` tokens.
- **Taste/rule:** `system.md` (Colour: "One accent at most... 90–95% neutral"); `app-ui-architecture` Step 0 (single token source of truth).
- **Fix:** Align the comment and tokens explicitly: keep `Button` ink and reserve `--primary` (or rename to `--focus-ring` / `--brand`) intentionally, wire `Button variant="destructive"` to `var(--fail)` / `var(--destructive-light)`, and map `Badge`'s 5 status hues (`emerald`, `blue`, `amber`, `red`, `gray`) to `var(--ok)`, `var(--busy)`, `var(--warn)`, `var(--fail)`, `var(--idle)` using `color-mix(in oklab, ...)`.

### [Medium] COLOR — Violet, indigo, and purple violate the palette rule in tokens, presets, and `chart-4`
- **Where:** [styles.css:205](file:///home/xlr8/code/rig/packages/ui/src/styles.css#L205), [styles.css:289](file:///home/xlr8/code/rig/packages/ui/src/styles.css#L289) (`--chart-4` hue `285°`), [styles.css:337-352](file:///home/xlr8/code/rig/packages/ui/src/styles.css#L337-L352), [styles.css:371-386](file:///home/xlr8/code/rig/packages/ui/src/styles.css#L371-L386) (`indigo` hue `264°`, `violet` hue `295°`), [badge.tsx:37-41](file:///home/xlr8/code/rig/packages/ui/src/components/badge.tsx#L37-L41), [preferences.tsx:5-33](file:///home/xlr8/code/rig/apps/web/src/lib/preferences.tsx#L5-L33) (screenshot: [d_-dark.png](file:///home/xlr8/code/rig/apps/web/e2e/shots/d_-dark.png) — Network out chart is violet)
- **Problem:** The fourth chart series (`--chart-4`, visibly violet on Overview's "Network out" graph in both light and dark screenshots), two built-in accent presets (`indigo` and `violet`), four `Badge` color keys (`indigo`, `violet`, `purple`, `fuchsia`), and the `purple` env badge option all sit in the 264–310° violet/purple band. Grep found 20 hits in `apps/web/src`, 17 in `apps/desktop/src`, and 8 in `packages/ui/src` (including preset avatars `indigo-prism` and `violet-ring`).
- **Taste/rule:** `system.md` (Colour: "Never violet or lavender: a token whose OKLCH hue falls between about 270 and 330 degrees is turned to 255 (blue) or 345 (rose)").
- **Fix:** Retune `--chart-4` to hue `220°` (slate blue) or `195°` (teal) so Overview charts harmonize with emerald/blue/amber. Replace `violet`/`indigo` accent presets with `cobalt` (`252°`) / `teal` (`185°`) and drop `purple`/`fuchsia` from `ENV_COLORS` and `Badge` (or map legacy aliases to blue/teal/rose).

### [Medium] TYPE — `fontWeights` passes a nonexistent `opsz` axis to Schibsted Grotesk and overrides Tailwind weights inline
- **Where:** [font-weight.ts:1-5](file:///home/xlr8/code/rig/packages/ui/src/lib/font-weight.ts#L1-L5), used in 13+ primitives (`dialog.tsx:368`, `table.tsx:510`, `banner.tsx:568`, `field.tsx:73,246`, `input.tsx:107`, `textarea.tsx:57`, `tooltip.tsx:464`, `card.tsx:595,608,852,892,995,1008`)
- **Problem:** `@fontsource-variable/schibsted-grotesk` only defines a `wght` axis (`400 900`) — there is **no `opsz` axis** in the loaded `.woff2` file. Setting inline `style={{ fontVariationSettings: "'wght' 550, 'opsz' 18" }}` wastes the `opsz` setting **and** overrides Tailwind `font-medium` (500) / `font-semibold` (600) / `font-bold` (700) classes via inline style specificity, locking headings and table headers to `550`.
- **Taste/rule:** `type-elements.md` (Optical size only on faces with an `opsz` axis; clean weight system).
- **Fix:** Replace `fontVariationSettings` with standard Tailwind `font-normal` (400), `font-medium` (500), and `font-semibold` (600) classes (or drop `'opsz'` from `fontWeights` and stop setting inline styles on headings/cells).

### [Medium] TYPE — Desktop `data-density="comfortable"` scales root `font-size: 17.5px` while `--fs-*` tokens stay in `px`
- **Where:** [index.css:28-33](file:///home/xlr8/code/rig/apps/desktop/src/index.css#L28-L33), [index.css:92-99](file:///home/xlr8/code/rig/apps/desktop/src/index.css#L92-L99), [index.css:121-123](file:///home/xlr8/code/rig/apps/desktop/src/index.css#L121-L123), [styles.css:449-452](file:///home/xlr8/code/rig/packages/ui/src/styles.css#L449-L452)
- **Problem:** Switching desktop density to `comfortable` sets `:root { font-size: 17.5px }`, inflating every `rem`-based spacing, radius, icon, control height (`h-9` becomes `39.4px`), and Tailwind `text-sm` utility by **+9.4%**, while `--fs-*` tokens are hardcoded in `px` and grow inconsistently (`--fs-body` +3.6%, `--fs-display` +7.1%, `--fs-micro` +0%). Meanwhile `body { font-size: 0.9375rem }` in desktop (15px default, 16.4px comfortable) and `0.875rem` (14px) in web disagree with `--fs-body` (14px desktop, 13px web).
- **Taste/rule:** `system.md` (Type & Spacing: single predictable rhythm across densities).
- **Fix:** Stop scaling `html { font-size }` for `comfortable` density — drive control heights via `SizeProvider` / CSS custom properties and `--fs-*` tokens on one coherent scale, and set `body { font-size: var(--fs-body); line-height: var(--lh-body); }` in both apps.

### [Medium] MOTION — `spring.slow` introduces bounce (`0.12`) and `Banner` zooms in from 40% scale
- **Where:** [springs.ts:17-22](file:///home/xlr8/code/rig/packages/ui/src/lib/springs.ts#L17-L22), [banner.tsx:168-175](file:///home/xlr8/code/rig/packages/ui/src/components/banner.tsx#L168-L175), [dialog.tsx:274](file:///home/xlr8/code/rig/packages/ui/src/components/dialog.tsx#L274), [dialog.tsx:296](file:///home/xlr8/code/rig/packages/ui/src/components/dialog.tsx#L296)
- **Problem:** `spring.slow` uses `bounce: 0.12` (overshoot), affecting every `Dialog` open/close and every `Banner` appearance. Worse, `BannerMotion` sets `fromScale: 0.4`, popping operational alert banners in from 40% of their size with bounce — decorative choreography that feels jarring on incident/error banners (`Caddy proxy unreachable`).
- **Taste/rule:** `motion.md` ("Never: a bounce or an overshoot... dialogs and sheets `--m-sheet` 280ms"); `app-ui-architecture` Gate 4 (7: "fast state transitions 150–250ms, zero decorative choreography").
- **Fix:** Set `bounce: 0` on `spring.slow` (matching `fast` and `moderate`), and change `Banner`'s `fromScale` from `0.4` to `0.98` (or pure opacity + grid-row expand over 160ms ease-out).

### [Medium] CONSISTENCY — 35 leftover Fluid Functionalism `#6B97FF` (blue) fallbacks remain across 19 `packages/ui` files
- **Where:** [styles.css:470-476](file:///home/xlr8/code/rig/packages/ui/src/styles.css#L470-L476), [button.tsx:30](file:///home/xlr8/code/rig/packages/ui/src/components/button.tsx#L30), [badge.tsx:26](file:///home/xlr8/code/rig/packages/ui/src/components/badge.tsx#L26), [switch.tsx:297](file:///home/xlr8/code/rig/packages/ui/src/components/switch.tsx#L297), [switch.tsx:308-309](file:///home/xlr8/code/rig/packages/ui/src/components/switch.tsx#L308-L309), [checkbox.tsx:86](file:///home/xlr8/code/rig/packages/ui/src/components/checkbox.tsx#L86), [select.tsx:239](file:///home/xlr8/code/rig/packages/ui/src/components/select.tsx#L239), [tabs.tsx:250](file:///home/xlr8/code/rig/packages/ui/src/components/tabs.tsx#L250), [field.tsx:242](file:///home/xlr8/code/rig/packages/ui/src/components/field.tsx#L242), [banner.tsx:520](file:///home/xlr8/code/rig/packages/ui/src/components/banner.tsx#L520), plus `card.tsx`, `combobox.tsx`, `dropdown.tsx`, `accordion.tsx`, `breadcrumb.tsx`, `input-copy.tsx`, `radio-group.tsx`, `sidebar-core.tsx`, `sidebar-menu.tsx` (35 hits total).
- **Problem:** Outside the root stylesheet or inside isolated tests/portals, focus rings, selection highlights, badges, and switches silently revert to Fluid's default `#6B97FF` blue instead of Rig's emerald `--primary` / `--ring` token.
- **Taste/rule:** `system.md` (single palette & token source); `AGENTS.md` (warm-graphite design system).
- **Fix:** Remove `#6B97FF` fallbacks across all 19 files and reference `var(--focus-ring)` / `var(--ring)` / `var(--primary)` directly.

### [Medium] CONSISTENCY — Heavy, decorative, and unused vendored primitives bloat `packages/ui/src/components/` (~20,000 LOC)
- **Where:**
  - `sidebar-core.tsx` (1,737 LOC) + `sidebar-menu.tsx` (1,567 LOC) + `sidebar.tsx` (363 LOC) = **3,667 LOC** (web only, 2 files)
  - `command-menu.tsx`: **1,620 LOC** (1 desktop caller)
  - `combobox.tsx`: **1,335 LOC** (1 web + 2 desktop)
  - `card.tsx`: **1,036 LOC** (1 web caller, 0 desktop; also contains `backdrop-blur-sm` at line 499)
  - `accordion.tsx`: **1,011 LOC** (1 web caller, 0 desktop)
  - `dropdown.tsx` (994) + `dropdown-search.tsx` (473) + `dropdown-sub.tsx` (191) = **1,658 LOC** (0 desktop)
  - `tooltip.tsx`: **767 LOC** (morphing Motion bubble choreography)
  - `breadcrumb.tsx`: **727 LOC** (1 web caller, 0 desktop)
  - `radio-group.tsx`: **498 LOC** (**0 callers anywhere in the repo**)
  - `fluid-hover-highlight.tsx`: **168 LOC** (spring-sliding pointer highlight in 11 internal primitives)
- **Problem:** Roughly 12,000+ LOC of Fluid Functionalism code exists to power sliding hover pills, morphing tooltip shapes, and multi-mode card layouts that Rig barely uses (or never uses). [card.tsx:499](file:///home/xlr8/code/rig/packages/ui/src/components/card.tsx#L499) also includes `backdrop-blur-sm`, conflicting with Rig's Linux WebKitGTK perf constraint (`PRODUCT.md`).
- **Taste/rule:** `PRODUCT.md` (zero-bloat operational speed, WebKitGTK perf: no `backdrop-filter` blur); `karpathy-guidelines` / `ponytail` (smallest surface that solves the task).
- **Fix:** Delete dead `radio-group.tsx`; replace `card.tsx:499` `backdrop-blur-sm` with opaque `bg-card/95`; progressively replace single-caller mega-primitives (`accordion`, `breadcrumb`, `card`) with lean `@rig/ui` components using standard CSS hover states.

### [Medium] SURFACE — `Checkbox` drops its border completely when checked, making selection hard to scan
- **Where:** [checkbox.tsx:78-83](file:///home/xlr8/code/rig/packages/ui/src/components/checkbox.tsx#L78-L83), [checkbox.tsx:115-133](file:///home/xlr8/code/rig/packages/ui/src/components/checkbox.tsx#L115-L133)
- **Problem:** A checked `Checkbox` switches to `data-checked:border-transparent` with no background fill — leaving only an 18px stroked check glyph floating on blank surface. In dense tables or multi-option forms, checked vs unchecked boxes lack the quick figure-ground pop of a filled control.
- **Taste/rule:** `system.md` (UI control clarity & contrast); `craft-checklist.json` (`contrast`).
- **Fix:** Fill checked/indeterminate `Checkbox` with `data-checked:bg-foreground data-checked:border-foreground data-checked:text-background` (matching Rig's high-contrast ink primary buttons), keeping the animated check path inside the solid box.

### [Medium] TYPE — `Table` dims all body cell text to `muted-foreground` and omits `tabular-nums`
- **Where:** [table.tsx:502](file:///home/xlr8/code/rig/packages/ui/src/components/table.tsx#L502), [table.tsx:570](file:///home/xlr8/code/rig/packages/ui/src/components/table.tsx#L570)
- **Problem:** `TableCell` forces `text-muted-foreground` at rest and only flips to `text-foreground` on row hover, making primary operational data (names, URLs, ports, timestamps) read as greyed-out/inactive until pointed at. Meanwhile row dividers use `border-accent/40` (a surface hover token, not `--border`), and `Table` does not expose numeric right-align / `tabular-nums` ergonomics (only `sidebar-menu.tsx:1295` uses `tabular-nums` in all of `packages/ui/src/components/`).
- **Taste/rule:** `system.md` (Tables: readable ink at rest; `type-elements.md`: `tabular-nums` in columns of figures/times); `app-ui-architecture` Gate 3 (left-align labels, right-align numbers with `tabular-nums`).
- **Fix:** Set `TableCell` base ink to `text-foreground` (let callers opt into `text-muted-foreground` for secondary columns), switch dividers from `border-accent/40` to `border-border/70`, and add an optional `numeric` prop on `TableHead`/`TableCell` that applies `text-right tabular-nums`.

### [Medium] SURFACE — `EmptyState` inside `Panel` creates 3 nested rounded borders
- **Where:** [state.tsx:90-95](file:///home/xlr8/code/rig/packages/ui/src/app/state.tsx#L90-L95) (screenshot: [05-desktop-shell-multi-server-1440-dark.png](file:///home/xlr8/code/rig/docs/audit/m03-shots/05-desktop-shell-multi-server-1440-dark.png))
- **Problem:** `EmptyState` always renders its own `rounded-xl border border-dashed border-border/90 bg-card/50` box with a nested `rounded-xl bg-hover shadow-[var(--shadow-1)]` icon box. When placed inside `Panel` (`rounded-xl bg-card shadow-[var(--shadow-2)]`), users see **three nested rounded borders** (solid panel → dashed empty box → shadowed icon tile).
- **Taste/rule:** `cards.md` ("Two levels, never three... never a card inside a card"); `app-ui-architecture` Gate 4 (3: "Proximity before boxes. Never nest cards inside cards").
- **Fix:** Make `EmptyState` borderless/flat by default (`py-10`, no outer `border-dashed`/`bg-card/50`) when rendered inside a `Panel`, exposing a `bordered` prop only for standalone page-level empty states.

### [Medium] ICONS — Seven competing `strokeWidth` weights inside `packages/ui`, plus hover stroke-thickening
- **Where:** [button.tsx:275-330](file:///home/xlr8/code/rig/packages/ui/src/components/button.tsx#L275-L330) (`1.5` → **`2`** on hover), [input.tsx:126](file:///home/xlr8/code/rig/packages/ui/src/components/input.tsx#L126) (`1.5`), [state.tsx:95](file:///home/xlr8/code/rig/packages/ui/src/app/state.tsx#L95) (`1.6`), [password-input.tsx:47-49](file:///home/xlr8/code/rig/packages/ui/src/components/password-input.tsx#L47-L49) (`1.65`), [badge.tsx:166](file:///home/xlr8/code/rig/packages/ui/src/components/badge.tsx#L166) (`1.75`), [confirm-dialog.tsx:85-87](file:///home/xlr8/code/rig/packages/ui/src/components/confirm-dialog.tsx#L85-L87) (`1.75`), [checkbox.tsx:119](file:///home/xlr8/code/rig/packages/ui/src/components/checkbox.tsx#L119) (`2`), [banner.tsx:115](file:///home/xlr8/code/rig/packages/ui/src/components/banner.tsx#L115) (`2.25`), `apps/web/src/components/ui/*` (lucide default `2`).
- **Problem:** Icons across the same toolbar or dialog render at `1.5`, `1.6`, `1.65`, `1.75`, `2`, and `2.25` stroke widths, and `Button` animates `stroke-width` from `1.5` to `2` on hover (causing shimmer on small 14px icons).
- **Taste/rule:** `icons.md` ("from one set (lucide) at one stroke width (1.5 to 2 px at 24)").
- **Fix:** Standardize on one stroke width across `@rig/ui` (`1.75` for 14–16px UI icons via `IconContext`) and remove the `group-hover:stroke-[2]` transition in `button.tsx`.

### [Low] COLOR — Raw Tailwind palette classes and `white/10` bypass tokens in primitives & preferences
- **Where:** [input-copy.tsx:380](file:///home/xlr8/code/rig/packages/ui/src/components/input-copy.tsx#L380) (`dark:border-white/10 dark:hover:border-white/20`), `checkbox-group.tsx`, `radio-group.tsx`, [preferences.tsx:26-33](file:///home/xlr8/code/rig/apps/web/src/lib/preferences.tsx#L26-L33) (`bg-emerald-500`, `bg-amber-500`, `bg-red-500`, `bg-blue-500`, `bg-purple-500`, `bg-zinc-400`)
- **Problem:** Hardcoded `dark:border-white/10` / `bg-emerald-500` ignore surface theme overrides (`oled`, `slate`, `obsidian`). Across `apps/web/src` there are 67 Tailwind palette status hits (54 in `lib/ansi.ts`, acceptable for ANSI terminal colors, 13 outside); across `apps/desktop/src` there are 24 hits in log/git panels.
- **Taste/rule:** `system.md` (use semantic tokens for chrome and UI states).
- **Fix:** Replace `dark:border-white/10` in `input-copy.tsx` with `border-border` / `border-input`; map `ENV_COLORS` dots to `var(--ok)`, `var(--warn)`, `var(--fail)`, `var(--busy)`, `var(--idle)`.

### [Low] COLOR — Light-mode `Input`/`Textarea` placeholder text dips just under WCAG AA (4.47:1)
- **Where:** [input.tsx:21](file:///home/xlr8/code/rig/packages/ui/src/components/input.tsx#L21), [textarea.tsx:36](file:///home/xlr8/code/rig/packages/ui/src/components/textarea.tsx#L36)
- **Problem:** `placeholder:text-muted-foreground/80` blended over light `--card` (`#fffffe`) yields **4.47:1** — right beneath the 4.5:1 AA floor (dark mode is 5.27:1).
- **Taste/rule:** `system.md` (every text role ≥ 4.5:1).
- **Fix:** Use `placeholder:text-muted-foreground/85` (or full `placeholder:text-muted-foreground`) to clear 4.5:1 comfortably in light mode.

### [Low] SURFACE — Light-mode elevation tokens `--surface-3` through `--surface-8` are identical white
- **Where:** [styles.css:234-239](file:///home/xlr8/code/rig/packages/ui/src/styles.css#L234-L239)
- **Problem:** `--surface-3` through `--surface-8` all resolve to `oklch(0.999 0.001 75)`. Meanwhile `--shadow-6`/`--shadow-7`/`--shadow-8` stack 6–8 separate CSS `box-shadow` layers in both light and dark mode (extra paint cost on Linux WebKitGTK).
- **Taste/rule:** `system.md` (clean, intentional surface steps); `PRODUCT.md` (WebKitGTK performance).
- **Fix:** Collapse unused levels down to the 4 Rig actually uses (`--background`, `--surface`, `--card`, `--popover`), and simplify `--shadow-4`/`--shadow-6` to 2–3 layers max.

### [Low] CONSISTENCY — Uppercase + tracked eyebrow labels & raw radius outlier in modals
- **Where:** [AddServerModal.tsx:394](file:///home/xlr8/code/rig/apps/desktop/src/modals/AddServerModal.tsx#L394), [AddServerModal.tsx:513](file:///home/xlr8/code/rig/apps/desktop/src/modals/AddServerModal.tsx#L513), [VerifyTlsPinModal.tsx:122](file:///home/xlr8/code/rig/apps/desktop/src/modals/VerifyTlsPinModal.tsx#L122), [catalog.tsx:299](file:///home/xlr8/code/rig/apps/web/src/routes/_app/catalog.tsx#L299), [logo.tsx:45](file:///home/xlr8/code/rig/packages/ui/src/app/logo.tsx#L45) (`rounded-[7px]`)
- **Problem:** Four small `text-[11.5px] font-medium tracking-wider uppercase` eyebrow/section labels remain in desktop modals (plus 1 in web catalog), and `OrgMark` uses a bespoke `rounded-[7px]` instead of `rounded-md`/`rounded-lg`.
- **Taste/rule:** `system.md` ("Sentence case everywhere; never tracked capitals or small caps"); `copy-tells.md` (`copy-eyebrows`).
- **Fix:** Switch those 4 labels to sentence case (`text-caption font-medium text-muted-foreground`, no `uppercase`/`tracking-wider`), keeping `tracking-[0.25em]` only on the OTP/pairing code input (`AddServerModal.tsx:513`). Use `rounded-lg` on `OrgMark`.

### [Low] CONSISTENCY — `[text-box:trim-both_cap_alphabetic]` applied unevenly across primitives
- **Where:** [button.tsx:326](file:///home/xlr8/code/rig/packages/ui/src/components/button.tsx#L326), [badge.tsx:177](file:///home/xlr8/code/rig/packages/ui/src/components/badge.tsx#L177), [switch.tsx:365](file:///home/xlr8/code/rig/packages/ui/src/components/switch.tsx#L365), [card.tsx:571](file:///home/xlr8/code/rig/packages/ui/src/components/card.tsx#L571), [combobox.tsx:1222](file:///home/xlr8/code/rig/packages/ui/src/components/combobox.tsx#L1222), [command-menu.tsx:1346](file:///home/xlr8/code/rig/packages/ui/src/components/command-menu.tsx#L1346), [tooltip.tsx:150](file:///home/xlr8/code/rig/packages/ui/src/components/tooltip.tsx#L150)
- **Problem:** CSS `text-box: trim-both cap alphabetic` is supported inconsistently across WebKitGTK versions compared to Chromium/Safari, risking 1–2px vertical baseline shifts between `apps/desktop` (Linux WebKitGTK) and `apps/web` (Chrome/Firefox).
- **Taste/rule:** `PRODUCT.md` (visual parity on Linux WebKitGTK); `craft-checklist.json` (`alignment`).
- **Fix:** Verify vertical centering in WebKitGTK before relying on `text-box: trim-both`, or use standard flex centering with matched line-heights (already aligned to the 36px/28px ladder).

---

## Codebase-Wide Grep Audit Summary

| Pattern | `apps/web/src` | `apps/desktop/src` | `packages/ui/src` | Top offenders / notes |
| --- | --- | --- | --- | --- |
| **Raw hex colors** (`#xxx`) | 89 (3 files) | 86 (6 files) | 63 (20 files) | `user-avatar.tsx` (47), `terminal.tsx` (40), `MediaImage.tsx` (47), `badge.tsx` (19), `LogStreamView.tsx` (16), `lib/format.ts` (11), `styles.css` (11) |
| **Arbitrary `text-[..px]`** | **333 (39 files)** | **529 (30 files)** | 9 (4 files) | **871 total, 19 distinct values (`10px`–`30px`)**; top: `SettingsView.tsx` (79), `AppsView.tsx` (58), `DeployModal.tsx` (47), `DesktopSettingsView.tsx` (46), `new-app-dialog.tsx` (34) |
| **Arbitrary `tracking-[..]`** | 4 (3 files) | 2 (2 files) | 0 | `auth-layout.tsx` (2), `login.tsx`, `account.tsx`, `SettingsView.tsx`, `AddServerModal.tsx` |
| **Arbitrary `h/min-h/max-h-[..]`** | 8 (7 files) | 10 (7 files) | 13 (6 files) | `TopologyView.tsx` (4), `radio-group.tsx` (4), `textarea.tsx` (4), `project-config-panels.tsx` (2) |
| **`uppercase` + `tracking-`** | 1 (1 file) | 4 (2 files) | 0 | `AddServerModal.tsx` (2), `VerifyTlsPinModal.tsx` (2), `catalog.tsx` (1) |
| **Gradients** | 5 (2 files) | 0 | 6 (3 files) | Mostly CSS scroll masks (`styles.css:568-576`) & `auth-layout.tsx:47-50` grid mask |
| **Glow / blur / custom `rgba` shadows** | 27 (11 files) | 2 (1 file) | 23 (3 files) | `button.tsx` (21 — ring-spread press effect), `alert-dialog.tsx:55` & `dialog.tsx:285` (raw dark `rgba` shadow), `card.tsx:499` (`backdrop-blur-sm`) |
| **Purple / violet / indigo / fuchsia** | 20 (6 files) | 17 (8 files) | 8 (2 files) | `styles.css` (`--chart-4`, `indigo`/`violet`), `badge.tsx` (4), `preferences.tsx` (web & desktop), `user-avatar.tsx` / `MediaImage.tsx` |
| **Raw Tailwind status palette classes** | 67 (6 files) | 24 (4 files) | 4 (2 files) | `ansi.ts` (54 — terminal ok), `LocalBuildLogPanel.tsx` (8), `LogStreamView.tsx` (6), `SettingsView.tsx` (5), `LocalGitPanel.tsx` (5) |
| **Fluid `#6B97FF` blue fallback** | 0 | 0 | **35 (19 files)** | Leftover across `packages/ui/src/components/` & `styles.css` |
| **Arbitrary `rounded-[..px]`** | 0 | 2 (2 files) | 24 (9 files) | Mostly `shape-context.tsx` (13) + `logo.tsx` (`rounded-[7px]`) |

### Computed WCAG 2.1 Contrast Ratios (Key Tokens)

| Pair | Light | Dark | Status |
| --- | --- | --- | --- |
| `--foreground` on `--background` / `--card` | 17.34 / 18.42:1 | 16.79 / 15.84:1 | AAA |
| `--muted-foreground` on `--card` | 7.43:1 | 7.23:1 | AAA |
| `--muted-foreground` on `--muted` | 6.40:1 | 6.59:1 | AA+ |
| `--muted-foreground/80` placeholder on `--card` / `--surface` | **4.47:1** | 5.27:1 | Fail (light) |
| `--primary-foreground` on `--primary` | 5.44:1 | 8.58:1 | AA+ |
| `--ok` on `--card` / `bg-ok/10` | 4.54 / **3.99:1** | 8.55:1 | Marginal / Fail (light tint) |
| `--busy` on `--card` | 4.60:1 | 7.86:1 | AA |
| `--warn` on `--card` / `bg-warn/15` | **2.95 / 2.54:1** | 9.80:1 | **Fail (light)** |
| `--fail` on `--card` / `--destructive-light` | 5.34 / 4.78:1 | 5.97 / 5.09:1 | AA |
| `Switch` white thumb on `--primary` / `amber` / `graphite` | 5.66:1 (primary) | **2.18 / 1.98 / 1.31:1** | **Fail (dark)** |
| `--card` on `--background` (panel step) | 1.06:1 (hairline ok) | **1.06:1** (`obsidian` 1.04, `oled` 1.03) | **Flat (dark)** |
| `--border` / `--input` on `--card` | 1.38 / 1.60:1 | 1.34 / 1.75:1 | Low (subtle) |

---

## Things Already Good (Keep)

1. **Warm-graphite OKLCH base neutrals ([styles.css:178-295](file:///home/xlr8/code/rig/packages/ui/src/styles.css#L178-L295)):** The faint hue 70–75 warm cast reads noticeably better and calmer than cold blue-gray SaaS (`d_-light.png`), and `--muted-foreground` clears **>6.4:1** on every surface in both themes.
2. **Coherent `--radius` & `ShapeProvider` system ([shape-context.tsx](file:///home/xlr8/code/rig/packages/ui/src/lib/shape-context.tsx)):** Concentric `nestedRadius` calculations and `pill` / `rounded` / `sharp` variants keep popups, inputs, buttons, and keycaps harmoniously curved with zero `rounded-[..]` chaos in `apps/web/src`.
3. **Clean CSS fundamentals ([styles.css:453-488](file:///home/xlr8/code/rig/packages/ui/src/styles.css#L453-L488)):** `text-wrap: balance` on headings, `font-variant-ligatures: none` on mono/code, full `prefers-reduced-motion: reduce` guard, `pointer-coarse:text-[16px]` iOS zoom prevention in `type-scale.ts:98`, and zero decorative gradients/blobs in `apps/desktop/src`.
4. **Thoughtful `Status` dot + label pattern ([state.tsx:45-72](file:///home/xlr8/code/rig/packages/ui/src/app/state.tsx#L45-L72)):** Color never carries operational state alone; `ghost` variant aligns cleanly inside rows and tables without rainbow pill bloat (`10-desktop-overview-1440-dark.png`).
5. **High-contrast accent preset pairs ([styles.css:337-437](file:///home/xlr8/code/rig/packages/ui/src/styles.css#L337-L437)):** Every preset's `--primary-foreground` on `--primary` already passes WCAG AA in both light (4.70–6.21:1) and dark (7.07–9.53:1) — only the hardcoded `bg-white` `Switch` thumb breaks them.
