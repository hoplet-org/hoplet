# M14 — Team, branding, audit trail, and shared UI

Audit-only review at `ddc82a5`. Runtime evidence comes from the embedded Web dashboard, the API, CLI, and native Tauri Desktop. The review covers normal administration and role-specific navigation.

## 1. Summary scorecard

| Dimension | Score | Evidence |
| --- | ---: | --- |
| First-time and happy path | 4/5 | Owner branding and team setup worked. Two CLI-created users completed Web password handoff. |
| Errors, empty states, and recovery | 3/5 | Web distinguishes audit request errors from an empty log. Desktop’s settings snapshot can collapse individual request errors into empty data. |
| Parity and consistency | 3/5 | CLI and Web agree on core team changes. Desktop exposes a different settings navigation and rail identity. |
| Scope and safety | 4/5 | Web keeps workspace changes in Settings and hides admin entries from lower roles. Native Team offers member actions beyond the current role’s eligibility. |
| Feedback and freshness | 3/5 | Branding updated in place. Search operates on a bounded audit snapshot. Cross-session latency remains unmeasured. |
| Code-to-UX and accessibility | 3/5 | Labeled team controls and keyboard palette support are present. Audit rows depend on hover for some detail. The mobile Team layout clips member actions. Native palette focus returns to the originating tab. |

**Overall UX heuristic score: 3.3/5**, arithmetic mean of the six dimensions. Evidence is strongest for the Web owner and lower-role journeys and CLI member management.

## 2. Live verification and test execution

The server ran with a disposable database at `127.0.0.1:49114`, local access, an inert socket path, loopback Caddy port 0, and background GitHub polling disabled. CLI state lived under the fixture directory. Web ran in a dedicated incognito T3 preview tab. The tab, process, and fixture directory were removed.

| Journey | Observations |
| --- | --- |
| Branding | Changed M14 Workshop to M14 Studio, added Staging, selected Rose, and uploaded a PNG. The name and badge updated in the sidebar and on sign-in. The uploaded mark appeared in the sidebar, and the document title and favicon link pointed to the new identity and uploaded media. `org.update` and `org.logo_upload` appeared in CLI audit. External URL rendering remains unverified. In the fresh fixture, native owner Settings showed the workspace name, Staging and Rose. The rail tooltip showed the local connection alias, health and shortcut. |
| Team | CLI added viewer, developer, and an extra fixture member. Listing showed role and Never for users awaiting first sign-in. Changed the extra member from viewer to admin and removed them with `--yes`. Web rendered owner controls and the Add member form with manual-handoff copy. Viewer and developer used the temporary passwords to set permanent passwords in Web. Their sidebar omitted General, Team, and Audit. The developer palette omitted those entries too. Web mutation completion and native handoff remain unverified. |
| Audit | Web showed actor, action, target, source, and relative time. Entered `member.add` in the Web filter. CLI `audit --action member --actor owner --limit 20` showed add, role change, and removal. Separate queries showed logo upload and both fixture password changes. The fresh fixture verified the 200-event retrieval limit with a known marker followed by 205 branding changes. See finding 1. |
| Navigation and UI | Opened the Web palette using Ctrl+K and dismissed it with Escape. Add member focused Name and dismissed with Escape. Switched themes from the header and captured light and dark desktop layouts. The main Team and Audit lists use linear rows. Native Ctrl+K focused search, and Escape returned focus to Audit. App Settings → General → Icon only immediately collapsed the server sidebar. Theme switched from the rail. Full keyboard traversal, measured contrast, corner and density combinations remain unverified. |
| Other surfaces | Generated Bash CLI completions and checked them with `bash -n`. Scalar remained disabled and was reviewed through route wiring. MCP has no dedicated team, branding, or audit workflow in the module matrix. Scalar interaction and headless runtime remain unverified. |

The recheck used a fresh database on port 49114 and the current `target/debug/rig-server`. A disposable engine stub responded to startup health and inventory requests. Native `target/debug/rig-desktop` ran under Xvfb :214 at 1440×900 with private HOME and XDG paths, a private D-Bus session, and a temporary keyring. The debug executable loaded the existing Desktop frontend bundle from its loopback dev URL. The first launch without that frontend hit “Could not connect to localhost: Connection refused.” An X11 relaunch with software rendering displayed the UI. T3 preview resized successfully to 375×812 in the fresh incognito tab.

### Coverage ledger

| Scope | Runtime evidence | Remaining coverage |
| --- | --- | --- |
| Server routes, dashboard, typed client | Setup, signed-in org updates, team actions, viewer password change and Audit denial, and capped audit reads. Prior Web branding upload verified in browser. | Scalar route wiring only. Logo URL flow and cross-session propagation timing remain open. |
| CLI members, audit and completions | Setup, role mutations, audit filtering and JSON, large requested limit, and Bash completion syntax. | CLI reset documented in help. Reset completion was unverified. |
| Web General, Team, Audit, navigation and shared UI | Owner and lower-role navigation, upload, handoff, filter, theme, palette, and 375×812 Team and Audit. Shared Team table and dialog were exercised through Web. | End-to-end Web role change/removal and full focus traversal remain open. |
| Desktop Settings, palette, preferences and shell | Viewer and Owner role badges, contrasting Audit states on the same server, keyboard palette and Escape, light and dark themes, local sidebar preference, and workspace identity in owner General. Temporary password initially produced an offline-style banner until password change and reconnect. | Native team and logo mutation completion, developer pairing, full disconnect recovery, and error-boundary injection remain open. |
| Config and MCP | Source and matrix review. Workspace identity and membership sit outside project config. MCP has no dedicated workflow for these settings. | No M14 MCP mutation to exercise. |


| Verification | Result |
| --- | --- |
| Targeted `cargo test -p rig-server routes::members::tests -- --quiet` | 1 passed |
| Targeted `cargo test -p rig-server routes::org::tests -- --quiet` | 3 passed |
| Shared supervisor `cargo test` | 236 passed at `ddc82a5` |
| Shared supervisor `cargo test -p rig-desktop` | 20 passed at `ddc82a5` |
| Shared supervisor `pnpm --dir apps/desktop build` | Passed at `ddc82a5` with a >500 kB chunk warning |
| Shared supervisor `bash -n dist/install.sh` | Passed at `ddc82a5` |

### Live screenshots

````carousel
![General settings](./m14-shots/01-general.png)
<!-- slide -->
![Team list](./m14-shots/02-team-desktop.png)
<!-- slide -->
![Add member dialog before submitting](./m14-shots/03-team-add.png)
<!-- slide -->
![Audit log](./m14-shots/04-audit-desktop.png)
<!-- slide -->
![Dark audit with a member filter](./m14-shots/05-audit-dark-filter.png)
<!-- slide -->
![Organization mark uploaded](./m14-shots/06-branding-upload-dark.png)
<!-- slide -->
![Branded sign-in](./m14-shots/07-branded-sign-in.png)
<!-- slide -->
![Viewer navigation](./m14-shots/08-viewer.png)
<!-- slide -->
![Developer navigation](./m14-shots/09-developer.png)
<!-- slide -->
![Web Team at 375×812, with member actions clipped](./m14-shots/10-web-mobile-team.png)
<!-- slide -->
![Web Audit at 375×812, after the marker fell outside the 200-event window](./m14-shots/11-web-mobile-audit.png)
<!-- slide -->
![Native Viewer Audit, dark](./m14-shots/12-native-viewer-audit-dark.png)
<!-- slide -->
![Native Viewer palette advertises Audit](./m14-shots/13-native-viewer-palette-dark.png)
<!-- slide -->
![Native Viewer Audit, light](./m14-shots/14-native-viewer-audit-light.png)
<!-- slide -->
![Native App Settings, light](./m14-shots/15-native-preferences-light.png)
<!-- slide -->
![Native Owner audit search shows zero matches across 200 events](./m14-shots/16-native-owner-audit-light.png)
<!-- slide -->
![Native Owner branding and local ServerRail tooltip](./m14-shots/17-native-owner-branding-light.png)
````

## 3. What’s working well

- The Add member dialog explains that email is a sign-in identifier and Rig sends no email. The CLI explicitly labels the generated value as shown once. Both lower-role users completed the first-sign-in handoff. [Web Team](/home/xlr8/code/rig/web/src/routes/_app/settings/team.tsx), [CLI members](/home/xlr8/code/rig/crates/rig-cli/src/commands/members.rs:122)
- Web sidebar and palette derive entries from role-filtered navigation. Viewer and developer retained workspace navigation and their account controls while the admin sections stayed out of view. [Navigation](/home/xlr8/code/rig/web/src/lib/nav.ts:47), [Web palette](/home/xlr8/code/rig/web/src/components/app/command-menu.tsx:27)
- Branding updates the browser title, favicon, and organization accent through one hook. The observed logo reached the header and favicon without a full refresh. [Branding hook](/home/xlr8/code/rig/web/src/lib/branding.tsx:16)
- Web Audit has distinct loading, retry, empty, and filter-miss states. CLI structured output preserves event fields when an operator needs exact timestamps or machine-readable data. [Web Audit](/home/xlr8/code/rig/web/src/routes/_app/settings/audit.tsx:72), [CLI Audit](/home/xlr8/code/rig/crates/rig-cli/src/commands/audit.rs:34)

## 4. Issues found

### P0 — Blocker

No blocker established in the exercised journeys.

### P1 — High UX friction

1. **Audit search stops at the most recent 200 events** · API, CLI, Web, Desktop. An owner changed the organization name to M14 History Marker and confirmed the marker in the API. After 205 successful PATCH updates, the API returned 200 entries and omitted the marker. CLI `audit --limit 500 --json` returned 200. Web disclosed the limit and showed “No events match” for the marker. Native Owner Audit returned 0 / 200 for the same search. The server caps results before these clients filter. A team looking for a change from earlier in a busy deployment period has no way to continue through history in these surfaces. Add cursor pagination and server-side filters, with a visible date range and a way to load older matches. The exercise verified retrieval behavior. Database retention was outside the test. [API query](/home/xlr8/code/rig/crates/rig-server/src/routes/auth.rs:870), [CLI filter](/home/xlr8/code/rig/crates/rig-cli/src/commands/audit.rs:22), [Web filter](/home/xlr8/code/rig/web/src/routes/_app/settings/audit.tsx:29), [Desktop search](/home/xlr8/code/rig/apps/desktop/src/components/SettingsView.tsx:1561)
2. **Desktop can describe an unavailable audit log as empty** · Desktop, reproduced. Pair a Viewer and Owner to the same fixture, then open Settings → Audit on each. Viewer showed “0 entries” and “No audit entries yet” in both themes while Owner showed 200. The signed-in viewer API returned 403. Searching for Audit with Ctrl+K returned the generic Server Settings entry, whose description mentions Audit and whose action opens General. The native aggregate converts an audit error into an empty vector when identity loads, and the tab renders “No audit entries yet.” A lower-role user or an admin experiencing an individual request failure can read this as an empty history. Carry a per-section result through IPC, gate the Audit tab by role, and offer retry for an eligible user. The viewer case was reproduced. Selective request failure for an eligible admin was inferred from the shared IPC path. [Desktop palette](/home/xlr8/code/rig/apps/desktop/src/components/CommandPalette.tsx:218), [Desktop tab list](/home/xlr8/code/rig/apps/desktop/src/components/SettingsView.tsx:373), [Desktop settings IPC](/home/xlr8/code/rig/apps/desktop/src-tauri/src/commands.rs:1273), [Audit empty state](/home/xlr8/code/rig/apps/desktop/src/components/SettingsView.tsx:1577)

3. **Desktop Team offers member actions the server will reject** · Desktop, source-backed. Each returned member row shows a role selector, Reset Password and Remove, including the signed-in member’s row. The server prevents all users from changing their own membership, and only an owner can manage another admin or owner. An admin can grant viewer, developer or admin on an eligible row. The Desktop selector also offers Owner to an admin, which the server rejects. Reuse the Web eligibility rules for the row actions and limit grant options to the caller’s role. The native owner and viewer sessions did not exercise these denied mutations. [Desktop member controls](../../apps/desktop/src/components/SettingsView.tsx#L1164) · [Server manage and grant rules](../../crates/rig-server/src/routes/members.rs#L78) · [Web row eligibility](../../web/src/routes/_app/settings/team.tsx#L59)

### P2 — Polish and parity

4. **Branding history lacks the changed field** · API and all audit readers. Changed name/badge, then selected the accent. Live CLI and Web showed two `org.update` entries whose target was M14 Studio and whose detail was empty. A reviewer cannot tell which changed the accent. Record changed field names and human-readable values for the display name and preset fields. The dedicated upload event already distinguishes uploads. [Organization audit event](/home/xlr8/code/rig/crates/rig-server/src/routes/org.rs:254), [Logo event](/home/xlr8/code/rig/crates/rig-server/src/routes/org.rs:282)
5. **Long audit targets and exact time are harder to read without hover** · Web, with Desktop timestamp parity. Member rows combine an identifier and explanatory detail. Web truncates target and actor text, exposes the target and full time in tooltips, and the target and timestamp wrappers have no explicit focus affordance in the row. Add a keyboard- and touch-accessible event detail view with full values and copyable exact time. **Challenge:** CLI structured output already provides the fields, and Web’s native time element carries the machine-readable value. The issue is access in the UI. [Web event row](/home/xlr8/code/rig/web/src/routes/_app/settings/audit.tsx:103), [Desktop event row](/home/xlr8/code/rig/apps/desktop/src/components/SettingsView.tsx:1594)
6. **Mobile Team clips password reset and removal actions** · Web. At 375×812, the measured table width was 434 px inside a 343 px panel. The reset and remove buttons began at x=376 and x=406. The table wrappers had visible overflow and the panel clipped it, leaving neither button visible in the initial viewport. Use a responsive member row with a visible actions menu at narrow widths. Keep accessible names tied to the member. [Team table and columns](/home/xlr8/code/rig/web/src/routes/_app/settings/team.tsx:83), [Member actions](/home/xlr8/code/rig/web/src/routes/_app/settings/team.tsx:128)


## 5. Cross-surface parity

| Capability | Server / API | Client / Config | CLI | MCP | Web | Desktop |
| --- | --- | --- | --- | --- | --- | --- |
| Branding | Org update and logo media routes | Typed client operations. Workspace branding sits outside declarative project config. | No dedicated command. CLI coverage is partial within M14. | No dedicated tools. | Name, badge, accent, upload live. URL controls in source. | Native Settings supports edit and media flows in source. Rail uses local display metadata. |
| Team | Member list, add, role, remove, reset | Typed request and response models | Add, list, role, and remove live. Reset available in help/source. | No dedicated tools. | Owner list and dialog live. Viewer and developer handoff and navigation live. | Settings lists team and gates Add to admin or owner. Per-member actions lack equivalent eligibility checks. Native mutations remain unverified. |
| Audit | Admin recent-event endpoint | Typed recent-event list | Local action/actor filters, result limit, structured output | No dedicated tools. | Local text filtering, visible cap, loading/error/empty states | Local text filter and count. Partial failures can look empty. |
| Navigation and appearance | Branding data and optional Scalar reference | Transport and wire types | Commands and generated completion. GUI preferences are a surface boundary. | Tool discovery is protocol-specific. | Role-aware navigation and theme controls. | Native palette, preferences, error boundary, and server switching. |

MCP’s blank cell is consistent with its workload and configuration scope. CLI’s missing branding write command is a parity gap if headless CLI branding is a supported administration requirement. The module documentation does not establish that requirement. Desktop’s local preferences are a scope boundary. Native Settings displayed the server’s workspace identity while the rail identified the saved connection. This matched the rail’s connection-switching role, including when two aliases pointed to the same workspace. [ServerRail](/home/xlr8/code/rig/apps/desktop/src/components/ServerRail.tsx:64)

## 6. Top five fixes

1. Add cursor-based audit history and filtering to the API and expose it consistently.
2. Surface Desktop per-section failures and gate Audit by the current role.
3. Apply member and grant eligibility to Desktop Team controls.
4. Keep reset and removal reachable from each mobile Team row.
5. Give audit rows keyboard and touch access to the full target, actor, and timestamp.
