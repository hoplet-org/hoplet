# Rig public website review

13 December 2026 · Repository snapshot `8213442` · Marketing site and onboarding docs

**Lead with a deployment someone can inspect.** Rig has a good story for people wondering whether to trust it with their server. The old release can stay up during a failed stateless deploy, the operator can see the logs, and there is a documented way to leave. Today the site gives more prominence to an illustration of hardware than to those decisions.

## Fix before directing visitors to install

**The advertised installer returned HTTP 404.** I checked the [installer URL](https://github.com/ksaurav24/rig/releases/latest/download/install.sh) without executing it. The repository returned 200, the [public releases list](https://api.github.com/repos/ksaurav24/rig/releases) returned an empty array, and the [latest release endpoint](https://api.github.com/repos/ksaurav24/rig/releases/latest) returned 404. The [changelog](../../CHANGELOG.md) correctly says the first release is untagged. The hero and download page present v0.1.0 as available. A visitor can successfully copy a command that cannot deliver the product.

- **Before release**, use “Build from source” as the primary action. Link directly to `/docs/installation/#build-and-install-from-source`, add checkout instructions ahead of the packaging step, and make “View on GitHub” a plain link. Keep the version in the changelog as “Unreleased”. Change “Download” to “Get Rig” in the header and footer.
- **After release**, switch to “Install on Linux” and expose the command only after a release check confirms the installer, archive and checksum exist. Generate release status once and reuse it in the [site configuration](../lib/site.ts), [homepage close](../components/site/home/closing.tsx), [download page](../app/%28home%29/download/page.tsx), [docs introduction](../content/docs/index.mdx) and [installation guide](../content/docs/installation.mdx). Include the README in the same check.
- **Make the next step obvious.** Label each instruction “On your laptop” or “On the server over SSH”. After setup, link to “Claim your server” with the 30-minute token deadline. The [quickstart](../content/docs/quickstart.mdx) assumes an installed server. Offer it after installation.

## What the screenshots change

**Keep the custom illustration.** The [desktop hero](public-website-shots/01-desktop-home-top.png) has a clear silhouette and a recognizable Rig mark. Gradients are restrained. The bigger issue is how much of the first screen is spent on hardware, an unrelated four-item strip and the gallery toolbar. On the [phone](public-website-shots/11-mobile-home-top.png), the server takes the remaining screen after the buttons, while the actual software is still out of sight. Keep a smaller, static version beside requirements. Move the deployment example up. Keep `rig up` together on one line.

**Preserve the parts that already work.** The [mobile menu](public-website-shots/12-mobile-home-menu.png) has clear, separated destinations. The [documentation drawer](public-website-shots/19-mobile-docs-sidebar.png) makes the active page obvious. Keep the uncluttered download rows and bring the same active-page cue to marketing navigation. The browser run confirmed navigation, menu toggling, source changes, copy confirmation, keyboard search, theme switching and the docs drawer. Copy confirmation only verifies the clipboard action.

### Reproduced issues

| Priority | Observed result | Proposed fix and verification |
| --- | --- | --- |
| High | The [desktop homepage](public-website-shots/06-desktop-home-footer.png) leaves 677px for 734px of command text, cutting off the end of the privileged command. [Download](public-website-shots/07-desktop-download-top.png) leaves 515px. On [mobile](public-website-shots/16-mobile-home-install-footer.png), just 231px of 752px fits. | Put the copy action above the code at narrow widths, wrap long tokens and verify the copied string remains exact. Show the entire command, including the privilege escalation, without scrolling. |
| High | The [mobile changelog](public-website-shots/20-mobile-changelog.png) is 505px wide in a 390px viewport. Long flag values push the grid beyond the screen and crop ordinary prose. | Use minmax(0, 1fr) and min-width: 0 for the content column, with overflow-wrap: anywhere on inline code. Verify page width equals viewport width. The blank heading in this frame may be an entrance-animation artifact. Retest after the 560ms fade before treating it as missing content. |
| High | Searching for “mcp” exposes MDX card attributes in results. The exported search index contains literal Card markup in the section-guide entry. | Index the human-readable title and description, keep href as navigation metadata and test that snippets contain no JSX properties. |
| Medium | The [homepage](public-website-shots/03-desktop-home-cli-mcp.png) says 47 MCP tools. The [overview](public-website-shots/10-desktop-docs-mcp.png) and [reference](../content/docs/mcp/tools-reference.mdx) say 39. The [CLI registry](../../crates/rig-cli/src/mcp/tools.rs#L95) declares **47**. | Generate the reference from the registry and compare documented tool names with registered names in CI. Drop the count from the marketing badge if it cannot stay synchronized. |
| Medium | [Mobile code examples](public-website-shots/14-mobile-home-cli.png) put Copy on its own row and cut through output mid-word. The [source strip](public-website-shots/15-mobile-home-deploy.png) needs 956px in a 348px container. | Keep one example selector and a persistent Copy control. Wrap output separately from input. Verify the seventh option is discoverable without guessing a horizontal gesture. |

### Capture index

Neon Second at High captured 01–14 from the local Next development server and 15–20 from the existing static export after preview automation stopped producing frames. The Next development badge is excluded from the design findings. These captures describe the local project. The release URL was checked separately against public GitHub.

| Desktop · 1440 × 900 | Mobile · 390 × 844 |
| --- | --- |
| [01 · Home top](public-website-shots/01-desktop-home-top.png) | [11 · Home top](public-website-shots/11-mobile-home-top.png) |
| [02 · Home showcase](public-website-shots/02-desktop-home-showcase.png) | [12 · Home menu](public-website-shots/12-mobile-home-menu.png) |
| [03 · Home cli mcp](public-website-shots/03-desktop-home-cli-mcp.png) | [13 · Home showcase](public-website-shots/13-mobile-home-showcase.png) |
| [04 · Home ram deploy](public-website-shots/04-desktop-home-ram-deploy.png) | [14 · Home cli](public-website-shots/14-mobile-home-cli.png) |
| [05 · Home after deploy](public-website-shots/05-desktop-home-after-deploy.png) | [15 · Home deploy](public-website-shots/15-mobile-home-deploy.png) |
| [06 · Home footer](public-website-shots/06-desktop-home-footer.png) | [16 · Home install footer](public-website-shots/16-mobile-home-install-footer.png) |
| [07 · Download top](public-website-shots/07-desktop-download-top.png) | [17 · Download top](public-website-shots/17-mobile-download-top.png) |
| [08 · Download below](public-website-shots/08-desktop-download-below.png) | [18 · Docs installation](public-website-shots/18-mobile-docs-installation.png) |
| [09 · Docs installation](public-website-shots/09-desktop-docs-installation.png) | [19 · Docs sidebar](public-website-shots/19-mobile-docs-sidebar.png) |
| [10 · Docs mcp](public-website-shots/10-desktop-docs-mcp.png) | [20 · Changelog](public-website-shots/20-mobile-changelog.png) |

## Proposed first screen

> **Deploy apps on your own Linux server.**
>
> Push to Git or run `rig up` from your laptop. Rig builds your app, checks its health and routes traffic over HTTPS. Manage apps and databases in your browser.
>
> **Build from source** · See a deployment

Keep “Linux box” if the more casual voice is important. Remove the two fixed line breaks so the headline can balance naturally. Give the right side slightly more width than the copy. Show a legible crop of a real deployment from a sample project with a release ID, health check and active version. Use the existing [overview](../public/product/overview.webp) until there is a verified deployment capture. Never present a sample as live telemetry.

**One interaction worth building** — “What happens if the health check fails?” Use the same app and release throughout. Start with the current version serving traffic. Let the reader choose a passing or failing check. Change the routing line, active version and one log excerpt together. For failure, show the previous release still serving and link to the logs guide. Label this a stateless example and keep the persistent-volume exception visible. Make both outcomes readable without animation or hover. On mobile, stack the excerpt below the outcome and provide a separate full screenshot link.

## What to change, in order

| Priority | Evidence and user cost | Design decision |
| --- | --- | --- |
| High | [Hero](../components/site/home/hero.tsx) offers two links into docs. A second navigation strip mixes two local jumps, two documentation links, three interfaces and a memory figure. Visitors have to guess what each item does. | One setup route and one product demonstration. Move CLI and MCP under the demo. Put memory beside server requirements. Use the same setup destination in the header and the closing section. |
| High | [Desktop](../components/site/home/servers.tsx) gets the first dedicated product section. Only the download page explains that installers are unavailable. The browser dashboard comes with the server. | Show the browser workflow first. Move Desktop under “Managing several servers?” with a paired-server screenshot and “Build Desktop from source”. Make it clear that a single-server user needs no desktop app. |
| High | [Copy command](../components/site/copy-command.tsx) hides the horizontal scrollbar on a long command ending in `sudo bash`. A failed copy is announced only to screen readers. [Code examples](../components/site/home/ways-in.tsx) silently swallow clipboard errors and sometimes copy just the first of several commands. | Wrap the complete command visually without changing what gets copied. Give each action a visible scope such as “Copy logs command”. Show “Copied” or a persistent “Copy failed. Select the command manually.” Keep the live announcement. |
| High | [Gallery](../components/site/home/product-gallery.tsx) shrinks a 1360px dashboard to phone width. The [expanded image](../components/site/home/landing.css) has a 1000px minimum width. Seven [source choices](../components/site/home/sources.tsx) occupy another horizontal strip. | Show a task-specific crop and caption first. Open the full capture at fit width with explicit zoom. Replace the mobile source strip with a labeled select or seven vertically listed disclosure rows. Keep all choices reachable at 320px. |
| Medium | [Crash diagnosis](../components/site/home/handled.tsx) describes a memory kill above a CPU figure of 24.8%. A static imitation of a chart undermines the incident story. | Use a real, anonymized memory trace with limit and restart time, or show a short example log line naming the cause. Remove hover effects from static feature tiles and the architecture icons. |
| Medium | [RAM](../components/site/home/light.tsx) uses a valid [benchmark](../performance-optimization-2026-11-24.md), but 16.9 MiB idle RSS and 1 GB host guidance appear far apart. The docs intro uses another range and unit. | Put “1 GB host RAM recommended” alongside “16.9 MiB measured for rig-server at idle”. State what is excluded. Link the benchmark once. Distinguish supported x86_64 builds from generic 64-bit Linux. |
| Medium | [Exit options](../components/site/home/yours.tsx) mixes importing, leaving, migration and licensing. “Read the source” displays a repository address as inert code. | Put adoption in the source picker. Give “What keeps running if I uninstall?” a short answer and link the export instructions. Turn the repository address into a real link. |
| Medium | [Header](../components/site/site-header.tsx) has no current-page indicator. Escape closes the mobile menu without explicitly returning focus. | Use an underline and aria-current for the active route. Return focus to the trigger on Escape. Give the menu, pause and expand controls a 44px hit area. |

## Visual direction

Keep the wordmark, near-black canvas, high-contrast type, real UI captures and candid limitations. Use the existing display family for headings, the reading face for prose and mono for literal commands, paths and measurements. Let one mulberry accent indicate the selected control or an important change.

1. **Remove the status costume.** A glowing pink dot implies live status beside a static version. The GitHub capsule competes with setup. Put the version in release notes and use a plain icon-and-text repository link.
2. **Keep the custom server drawing as an explanation.** Move it next to the resource requirements, label the layers with actual responsibilities, and make expansion reveal useful information. If it only spreads the blades, keep it still. Stop the idle drift, blinking and traveling lights. Keep the subtle shading that makes the hardware legible.
3. **Simplify the screenshot frame.** Remove perspective on scroll, the outer halo and double frame. Use a single quiet edge and an active underline. The dashboard already contains panels and controls.
4. **Break the repeated grids.** The dashboard selector, three code panels with eight tabs, seven source choices, four illustrated feature cards, five capability summaries and four ownership tiles make the page feel assembled. Put one project through one workflow. Move advanced examples to their guides.
5. **Use a shorter reading order.** Product and setup → sample deployment → supported sources → server requirements and ownership → optional clients → setup. Keep the uninstallation answer visible. It addresses a real objection to installing server software.

## Components worth borrowing

| Reference | Application in Rig | Leave out |
| --- | --- | --- |
| [Aceternity Code Block](https://ui.aceternity.com/components/code-block) | Highlight the exact health-check or routing line that changes in the example. Use the Shiki dependency already in the site. | Another syntax engine and extra editor chrome. |
| [21st.dev Code Block by Edwin Vakayil](https://21st.dev/%40edwinvakayil/components/code-block) | Borrow the filename and scoped copy feedback for a short rig.toml example. Use this as an alternative reference for the same component. | Spring animation, line counts and a status bar on one-line commands. |
| [Radix Tabs](https://www.radix-ui.com/primitives/docs/components/tabs) | Use one keyboard convention for panels, with a visible active state, arrow navigation and associated labels. The existing source picker already handles arrow keys. | Restyling every link as a pill or adding a library just to change appearance. |
| [Fumadocs Steps](https://www.fumadocs.dev/docs/ui/components/steps) | Reuse the existing installation pattern for package, transfer, install and claim. | Another onboarding component or a scroll-driven progress animation. |
| [shadcn/ui Accordion](https://ui.shadcn.com/docs/components/radix/accordion) | Consider it for optional mobile source details if native disclosures are insufficient. | Hiding prerequisites, release availability or the primary action. |

Skip the [Aceternity Timeline](https://ui.aceternity.com/components/timeline) scroll beam, animated backgrounds, rotating headlines, floating docks and auto-playing terminal text. A deployment state change earns attention. Continuous decoration competes with the logs a developer is reading.

## Acceptance checks

- On a fresh visit, someone can say what runs on Linux, which client is optional and what they can actually install today.
- Check 320, 390, 768 and 1440px, plus 200% zoom. A phone user can read the relevant outcome without panning and inspect the entire command before copying it.
- Use only the keyboard to select a view, open and dismiss the screenshot, and close the mobile menu. Focus returns to the opener. Deny clipboard access and check visible recovery.
- With reduced motion enabled, both deployment outcomes remain understandable. No static illustration responds as if it were a link.
- Before displaying a release CTA, test the exact public URLs from an anonymous session. Never run the installer during that check.

## Review evidence

Design Taste lint examined 23 source files and flagged 26 divider patterns, 14 monospace uses, nine shadows and seven gradients. These are matches, not distinct UX defects. Keep code monospaced and keep rules that help people follow a requirements table. Impeccable scanned the exported home, download, changelog and installation pages. Its glow and nested-panel warnings support simplifying the release link and gallery. Its padding warnings include structural wrappers, so they do not justify increasing spacing everywhere. The static scans do not certify contrast, focus order or touch behavior.
