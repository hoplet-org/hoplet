# Rig UX audit · 21 December 2026

Revision de19a78. Four Gemini Helium High reviews on Antigravity Second plus local CLI and source checks. Priorities reflect consequences for a user. Taste and App UI Architecture informed the review of task flow, hierarchy, scope, legibility and feedback.

## First fixes

| Journey and evidence | Change | Acceptance check |
|---|---|---|
| Diagnose an outage. Overview puts failures below charts. Projects showed Healthy for a running app, an idle app and a stopped database. A failure also masked an active deployment. | Put a compact linked incident summary before charts. Show failed, stopped and deploying counts independently. Preserve intentional stops as a distinct state. | At phone and laptop widths, identify the failed resource without scrolling and reach its diagnostics in one action. |
| Inspect a failed web app. Logs checks running status before making any request. A retained container may still have output. | Try available deployment logs, show last crash details and link to the relevant build. Distinguish missing containers from stream errors. | Exercise failed with retained logs, no container, stopped and Compose cases. Each gets output or an actionable explanation. |
| Complete a catalog deployment. Escape dismissed the generated Gotify password and left the user in Catalog. | Confirm dismissal while credentials are displayed and retain an explicit route to the created app. Explain how to recover or rotate credentials. | Test Escape, outside click and Continue. Users can cancel dismissal and keep the result. Permanent loss was not established. |
| Navigate on mobile. At 390×844 selecting Team changed the URL behind the open sidebar. | Close the drawer upon navigation and move focus to the new page heading. | Test touch and keyboard, including a pinned project and the current route. |
| Work as a viewer. Web General and Desktop branding present editable forms. Desktop also offers alert changes and palette actions for deployments and databases. | Use the same permission checks for routes, controls and search. Keep useful values readable. Organization updates and alert creation require admin on the server. | Compare viewer, developer, admin and owner across direct links, sidebar and Ctrl+K. No invitation to complete a forbidden form. |
| Schedule Desktop reminders. The 64px input spends its width on padding and steppers. Presets save instantly while custom days require Save. | Reserve room for digits and use one explicit commit model for interval edits. | Type a valid multi-digit value, reopen settings and verify the displayed schedule matches. |
| Review access on a phone. Expired status disappears with the expiry column. Common iPhone user agents match Mac OS before iPhone. | Keep status next to the token name and match mobile identifiers first. Give each revoke action a unique accessible name. | At 390px distinguish active and expired tokens and identify the right device before revoking. |
| Get started and export. Quickstart assumes a laptop CLI, gives conflicting token labels and the site advertises an invalid flag. | Link CLI installation before login, use Access tokens and replace --out-dir with --out on the home page and in CLI docs. Label repeated installation instructions as alternatives. | Follow from a clean machine. Check rig status after login. Verify rig export quadlet --out ./quadlets against a sample project. |

## Next improvements

- **Web creation and recovery.** Reveal Name and Port after GitHub source selection and explain disabled submission. Collapse duplicate Redeploy actions when environment edits are pending. Keep domain setup warnings discoverable through a recheck. The server returns no warning on list, so a client-only row badge cannot restore it.
- **Monitoring.** Use account time preferences in chart tables, distinguish repeated minute labels and show units and scale. Label actual memory use separately from allocation. Put warnings beside the affected metric.
- **Navigation and accessibility.** Both web passes found negative tab margins causing collisions or vertical scrolling. On Domains the wrapper measured 38px with 42px of content. Preserve focus rings and horizontal access at 390px. Use one main landmark, name Desktop tab lists and remove decorative buttons from the interaction model.
- **Desktop scope and safety.** Remove the active server from the local preferences breadcrumb. Keep server policy in server settings. Separate database deletion from Start and Stop. The existing confirmation reduces accidental deletion risk. Wrap long verification commands and fingerprints.
- **Everyday operations.** Lead deployment history with commit messages and readable triggers. Keep action labels readable at 960px. Link database rows to projects. Make app and project names searchable in the web command menu. Preserve selected settings tabs and audit filters across reload.
- **Public site.** Preserve role names in MCP search snippets, reconcile current tool counts and engine lists, keep historical release counts dated. At 390px wrap download commands without splitting filenames and keep the copy action visible. Shorten the sticky contents label and narrow long prose lines.
- **CLI.** In an empty directory rig init --yes reported an unknown framework and rig config validate then passed. Clarify that a valid configuration still needs a runnable build. Preserve the useful missing-file and sign-in recovery commands.

## Evidence and limits

The web reviews ran built React screens with disposable API fixtures at 390×844, 1280×800 and 1683×1052. Desktop ran in Chromium with simulated Tauri IPC at 960×640 and 1360×860. The docs review used Next development mode at 390×844 and 1440×900. Local CLI checks covered help, unauthenticated errors, init, validation and rejection of --out-dir. Acceptance checks above are proposed regression tests.

No production deployments, native keychain, WebKitGTK, actual backup restoration, live proxy or container failure, physical phone or screen reader was tested. Secondary project tabs, terminal sessions, adoption, 2FA and all documentation pages did not receive full walkthroughs. The domain warning fixture supplied data absent from real list responses. No production outage or authorization bypass was demonstrated.

## Implementation references

- Web operations — [logs](../../apps/web/src/routes/_app/apps/$appId/logs.tsx#L31), [server lookup](../../crates/rig-server/src/routes/apps.rs#L2475), [catalog](../../apps/web/src/routes/_app/catalog.tsx#L309), [domain list](../../crates/rig-server/src/routes/apps.rs#L3000)
- Administration — [sidebar](../../apps/web/src/components/app/app-sidebar.tsx#L93), [sessions](../../apps/web/src/routes/_app/settings/account.tsx#L712), [tokens](../../apps/web/src/routes/_app/settings/tokens.tsx#L102), [tabs](../../packages/ui/src/components/tabs.tsx#L194)
- Desktop — [backup](../../apps/desktop/src/panels/ServerSnapshotPanel.tsx#L794), [number input](../../packages/ui/src/components/input.tsx#L106), [palette](../../apps/desktop/src/components/CommandPalette.tsx#L101), [organization](../../apps/desktop/src/views/SettingsView.tsx#L573)
- Onboarding — [quickstart](../content/docs/quickstart.mdx#L78), [homepage](../components/site/home/yours.tsx#L10), [CLI reference](../content/docs/cli/auth-and-contexts.mdx#L160)
