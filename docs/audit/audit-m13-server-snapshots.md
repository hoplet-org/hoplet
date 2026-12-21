# M13 — Portable Server Snapshots, Reminders & Restore

Audited at `ddc82a5`. Live verification used two disposable loopback Rig servers, a native Desktop session, real CLI and MCP processes, and the embedded Web dashboard. The fixture engine served inert responses. It had no running containers or databases. No production data or services were used.

## 1. Summary scorecard

| Dimension | Score | Rationale |
| --- | ---: | --- |
| First-time and happy-path ergonomics | 4/5 | Desktop has sensible encryption defaults and native save/open dialogs. CLI and MCP can carry the same artifact between servers. |
| Error, empty and recovery states | 3/5 | Wrong passphrase is visible and retryable. Replace can fail after deleting target records, and scheduled database imports can fail after the report is returned. |
| Cross-surface parity and consistency | 3/5 | Client transport is shared. Web lacks a handoff and human-readable conflict details vary by surface. |
| Scope and safety boundaries | 2/5 | Desktop uses workspace settings and explicit typed Replace confirmation. CLI confirmation and MCP descriptions understate the scope of Replace. Merge also has independent branding options. |
| Latency, feedback and freshness | 2/5 | Desktop acknowledges requests and reports byte counts at completion. Export has no actionable progress and scheduled DB work lacks an outcome in the restore view. |
| Code-to-UX integrity | 3/5 | Real round trips worked. Desktop snooze status and displayed due time disagree. |
| **Overall UX heuristic score** | **2.8/5** | Unweighted mean of the six dimensions. |

## 2. Live verification and test execution log

| Journey | Actions and observed result |
| --- | --- |
| Export and file save | Ran `rig snapshot download` with database and alert exclusion for plaintext, then with a synthetic passphrase and GitHub inclusion for encrypted archives. Both saved and inspected. No GitHub App was configured, so the inclusion toggle was sent without exercising credential portability. Native Desktop opened a GTK save dialog, saved a 356-byte plaintext fixture, reported the actual path and bytes, and updated Last backup and Next reminder. Desktop's initial encrypted state and explicit unencrypted archive warning were visible. |
| Reminder setup | In native Desktop **Settings → Backup**, Daily enabled a first-backup reminder. Overview showed **Back up now** and **Snooze 24h**. Snooze hid the due banner and displayed a success toast, but the Backup panel still read **Next reminder: Due now**. Preset and custom controls were visible. Daily and snooze were exercised live. Weekly, biweekly, monthly, custom and 12-hour notification throttling were traced in code. Native notification delivery and click-through were not verified. |
| Dry-run | A wrong synthetic passphrase produced “wrong passphrase or corrupted snapshot file” in CLI and as an inline Desktop alert. Re-entering the correct value showed source org, encryption, version metadata, counts and one existing conflict. An ordinary CLI table showed counts only. CLI JSON and MCP structured output identified `atlas` with `exists_on_target: true`. Desktop inspection was run against the currently paired fixture. |
| Cross-server restore | Created `Atlas` on both servers and a destination-only project on the target. CLI Merge skipped the conflict and kept the destination-only project. CLI Replace removed the destination-only project and recreated `Atlas`. Confirmed on the rebuilt HEAD binaries. A PTY prompt said “REPLACE existing mode?” and accepted cancellation. Non-PTY mode refused to proceed without `--yes`. Desktop's Replace dialog explicitly named all workloads and required typing the target name. The Desktop dialog was cancelled. CLI continued listing target projects using the existing context after Replace. A target owner session remained usable across subsequent Merge operations. Both vault portability unit tests passed. Device-token continuity and live DB imports/app redeployment were not verified. |
| MCP transport | Stdio `initialize`, `tools/list` and `tools/call` with separate source and target contexts. Export returned path, byte count and encryption status. Inspect returned the matching project. Merge returned one skipped project and `branding_restored: true`. The tool list returned `destructiveHint: true` for restore. |
| Web | Used an authenticated owner session in T3 Preview at 1440×900 light/dark and 375×812 light. The settings navigation and General page lacked a snapshot entry or pointer. The Web frontend has no snapshot route. Used explicit loopback IP after the initial localhost session redirected back to login. |

| Check | Result |
| --- | --- |
| `cargo test -p rig-server snapshot -- --nocapture` | 2 passed. Covers cross-server encrypted re-encryption and vault conflict detection. |
| `cargo test` | Shared supervisor run, 236 passed. |
| `cargo test -p rig-desktop` | Shared supervisor run, 20 passed, including reminder due/snooze logic. |
| `pnpm --dir apps/desktop build` | Shared supervisor run passed with a >500 kB chunk warning. |
| `bash -n dist/install.sh` | Shared supervisor run passed. |
| `cargo build --locked -p rig-server -p rig-cli` | Shared supervisor run passed. Key CLI and MCP results rechecked against rebuilt server and client. |

**Screenshots**

````carousel
![Desktop export defaults in dark mode at 1440×900](./m13-shots/desktop-backup-dark.png)

![Desktop Overview due banner at 1440×900](./m13-shots/desktop-due-dark.png)

![Desktop snooze confirmation with Next reminder still labeled Due now](./m13-shots/desktop-snooze-light.png)

![Desktop export completion in light mode at 1440×900](./m13-shots/desktop-export-light.png)

![Desktop inline wrong-passphrase error](./m13-shots/desktop-inspect-error-light.png)

![Desktop encrypted archive preview with one conflict](./m13-shots/desktop-inspect-light.png)

![Desktop Replace confirmation requiring the target name](./m13-shots/desktop-replace-light.png)

![Web owner settings in light mode at 1440×900](./m13-shots/web-settings-light.png)

![Web owner settings in dark mode at 1440×900](./m13-shots/web-settings-dark.png)

![Web owner settings at 375×812](./m13-shots/web-settings-mobile.png)
````

Desktop ran in an isolated Xvfb and D-Bus session against the local Vite frontend and native IPC. The export controls use one balanced three-column row at 1440px and the preview uses six aligned numeric cells. The compact restore entry point leaves space for preview and options, which expand in place when a file is inspected. Review included workspace ownership, layout and copy, visible feedback, field labeling, keyboard focus in the Replace dialog, and error recovery. Screen-reader behavior was not verified. Native cross-server selection/execution, interrupted transfers, concurrent restores, large archives and role-by-role runtime behavior remain unverified. Owner export/restore and Admin inspect were confirmed by route review.

## 3. What’s working well

- Desktop puts snapshot controls in the selected server's settings, alongside other workspace-level actions. Export and restore are visually separate and target selection shows the host URL. The final Replace dialog defaults focus to the server-name confirmation and explicitly describes workload removal. [SettingsView.tsx:395](../../apps/desktop/src/components/SettingsView.tsx#L395), [ServerSnapshotPanel.tsx:897](../../apps/desktop/src/components/ServerSnapshotPanel.tsx#L897)
- Desktop's encrypted export default, confirmation field, and plaintext consequence text help users choose how to save the archive. The native download updates local reminder history only after the client reports a completed file. [ServerSnapshotPanel.tsx:95](../../apps/desktop/src/components/ServerSnapshotPanel.tsx#L95), [commands.rs:2645](../../apps/desktop/src-tauri/src/commands.rs#L2645)
- Inspect performs a dry run with resource metadata and target matches. The API can report Redis and local-source limitations before restore. Snapshot transfer stays in the shared Rust client for CLI, MCP and Desktop, with Desktop invoking it via native IPC. [snapshot.rs:890](../../crates/rig-server/src/snapshot.rs#L890), [snapshot.rs:967](../../crates/rig-server/src/snapshot.rs#L967), [rig-client/lib.rs:1076](../../crates/rig-client/src/lib.rs#L1076), [commands.rs:2677](../../apps/desktop/src-tauri/src/commands.rs#L2677)
- The server builds a portable archive and maps source records onto the target. Tests exercise new-vault encryption and vault conflict behavior. Both restore modes use the target owner's identity and preserve target accounts in the code path. [snapshot.rs:1070](../../crates/rig-server/src/snapshot.rs#L1070), [snapshot.rs:1811](../../crates/rig-server/src/snapshot.rs#L1811), [snapshot.rs:1950](../../crates/rig-server/src/snapshot.rs#L1950)

## 4. Issues found

### P0 — Blocker

No P0 confirmed in the exercised journeys. A full destination replacement is established behavior. How clearly each surface communicates that behavior is the issue.

### P1 — High UX friction

**1. Replace confirmation understates what disappears on CLI and MCP.** **Live, CLI and server.** Make a target-only project, inspect a source archive, then run CLI Restore in Replace mode. The PTY prompt says “REPLACE existing mode?” and names incoming counts. Approving on the test target removed the target-only project. MCP similarly says it overwrites existing projects/apps/databases. The server deletes all target projects and tears down their workloads before reconstructing the archive. Desktop correctly warns about all existing projects and requires the target name. Its warning mentions alert channels even when that option is off. Show target-only resources affected by Replace in inspect, explicitly say the target's workloads are removed before import, and generate the alert clause from the selected options. [commands/snapshot.rs:197](../../crates/rig-cli/src/commands/snapshot.rs#L197), [mcp/tools.rs:818](../../crates/rig-cli/src/mcp/tools.rs#L818), [snapshot.rs:1070](../../crates/rig-server/src/snapshot.rs#L1070), [ServerSnapshotPanel.tsx:910](../../apps/desktop/src/components/ServerSnapshotPanel.tsx#L910)

**2. Human-readable inspect cannot identify most conflicts or explain Merge side effects.** **Live, CLI and Desktop.** CLI’s default table showed one project with no indication that it conflicted. The table already includes an aggregate vault conflict count when applicable, and prints inspect warnings below the counts. Desktop showed one conflict, but named resource rows are limited to databases. MCP and CLI JSON already return named project/app/database matches. Desktop's “Merge safely” copy describes workload conflicts. The server matches projects by slug and may add missing apps, databases or vault entries inside an existing project. Branding and alerts have independent restore options. When alert restore is selected, Merge adds missing channel names and skips existing ones. Selecting GitHub restore with an integration in the archive replaces the target GitHub App entry even in Merge mode. The first restore into the source/target fixtures with distinct names applied source branding despite skipping the project conflict. A subsequent run reported `branding_restored: true` in MCP. List matched resources with the affected project context, say which branding, alert and GitHub changes will be applied, and keep the source and destination names and URLs visible during confirmation. [commands/snapshot.rs:149](../../crates/rig-cli/src/commands/snapshot.rs#L149), [ServerSnapshotPanel.tsx:140](../../apps/desktop/src/components/ServerSnapshotPanel.tsx#L140), [ServerSnapshotPanel.tsx:670](../../apps/desktop/src/components/ServerSnapshotPanel.tsx#L670), [snapshot.rs:1141](../../crates/rig-server/src/snapshot.rs#L1141), [snapshot.rs:1159](../../crates/rig-server/src/snapshot.rs#L1159), [snapshot.rs:1577](../../crates/rig-server/src/snapshot.rs#L1577)

**3. Restore does not show whether each database received its archived data.** **Source-traced, server and all restore clients.** A stopped database may contribute a saved backup to the archive. On restore, its configuration is created in the stopped state and the included dump is never staged or scheduled for import. Disabling database startup also suppresses dump replay for databases that were running at export. For eligible running databases with supported dumps and startup enabled, import is scheduled and the server reports the count immediately. Provisioning can mark the database Running before replay begins. The asynchronous task logs replay failures without updating the report, and Desktop displays “dumps restoring” within a success banner. Show separately which archives contain unscheduled dumps and which scheduled imports succeed or fail. Provide an explicit import path for a stopped database's included dump. Track asynchronous deploy outcomes separately from the correctly labeled queued count. [snapshot.rs:691](../../crates/rig-server/src/snapshot.rs#L691), [snapshot.rs:1277](../../crates/rig-server/src/snapshot.rs#L1277), [snapshot.rs:1603](../../crates/rig-server/src/snapshot.rs#L1603), [ServerSnapshotPanel.tsx:876](../../apps/desktop/src/components/ServerSnapshotPanel.tsx#L876)

**4. Replace can fail after clearing destination projects, leaving no restore summary.** **Source-traced, server and all restore clients.** After unpacking the archive, Replace attempts container, volume and database teardown, discards teardown errors and deletes the destination project records. Later import stages issue separate writes through the pool and can return an error after the deletion has committed. The endpoint returns a validation error on that path and emits a restore summary only on success. A user may have to inspect which workloads and records survived before deciding how to recover. Validate and stage imports before changing the target. Commit related database writes together, and track engine teardown and other external effects so a failure can report which steps completed and what action can resume recovery. [snapshot.rs:1070](../../crates/rig-server/src/snapshot.rs#L1070), [snapshot.rs:1108](../../crates/rig-server/src/snapshot.rs#L1108), [snapshot.rs:1175](../../crates/rig-server/src/snapshot.rs#L1175), [routes/snapshot.rs:190](../../crates/rig-server/src/routes/snapshot.rs#L190)

### P2 — Polish or parity

**5. Snooze leaves the Backup panel's status saying Due now.** **Live, Desktop.** Enable a daily reminder before the first export, snooze it in Overview and return to Backup. The banner is suppressed and the toast confirms 24 hours, but the Next reminder label falls through to a value derived from the last download. Render the effective next date from the snooze timestamp and show “Snoozed until …”. The Desktop ticker emits a notification and an in-app action, but the shown OS notification builder wires no click handler. In-app **Back up** navigation is already implemented. [ServerSnapshotPanel.tsx:301](../../apps/desktop/src/components/ServerSnapshotPanel.tsx#L301), [registry.rs:76](../../apps/desktop/src-tauri/src/registry.rs#L76), [src-tauri/lib.rs:172](../../apps/desktop/src-tauri/src/lib.rs#L172), [App.tsx:348](../../apps/desktop/src/App.tsx#L348)

**6. Web owners have no snapshot entry point or handoff.** **Live, Web.** The owner settings exposed General and other server settings on desktop and mobile, with no snapshot entry or pointer. Per-device file dialogs and reminder state belong in Desktop. Discoverability in Web settings is a parity gap even with Desktop/CLI as the archive handlers. Add a workspace-level handoff with the Desktop navigation path and CLI command. [web/src/lib/nav.ts:45](../../web/src/lib/nav.ts#L45), [SettingsView.tsx:868](../../apps/desktop/src/components/SettingsView.tsx#L868)

**7. Long exports give limited feedback and interrupted file writes are ambiguous.** **Source-traced, shared client, CLI, MCP and Desktop.** Server first stages the archive before serving it. Encrypted export additionally reads the staged archive into memory. The shared client streams chunks to the final destination with no progress callback and opens that destination before the copy finishes. The live tiny archive completed too quickly to assess practical long-export latency. Show archive preparation separately from transfer and stage the file beside its destination before publishing it on success. [snapshot.rs:821](../../crates/rig-server/src/snapshot.rs#L821), [routes/snapshot.rs:59](../../crates/rig-server/src/routes/snapshot.rs#L59), [rig-client/lib.rs:1150](../../crates/rig-client/src/lib.rs#L1150), [ServerSnapshotPanel.tsx:219](../../apps/desktop/src/components/ServerSnapshotPanel.tsx#L219)

**8. Snapshot option names and defaults vary.** **Source-traced, CLI and MCP.** The MCP restore schema describes GitHub restore as default true, but runtime defaults it off, matching the shared options and CLI opt-in. Desktop selects it automatically when inspection finds the integration. Update the schema description and make opt-in consistent where the action moves the source GitHub integration into the target. Rename the Desktop export tab to “Export & Reminders” so the local reminder does not read as automatic export. [mcp/tools.rs:851](../../crates/rig-cli/src/mcp/tools.rs#L851), [mcp/tools.rs:1883](../../crates/rig-cli/src/mcp/tools.rs#L1883), [ServerSnapshotPanel.tsx:247](../../apps/desktop/src/components/ServerSnapshotPanel.tsx#L247), [ServerSnapshotPanel.tsx:324](../../apps/desktop/src/components/ServerSnapshotPanel.tsx#L324)

## 5. Cross-surface parity matrix

| Capability | Server/API | Shared client/config | CLI | MCP | Web | Desktop |
| --- | --- | --- | --- | --- | --- | --- |
| Export portable archive | Owner, plaintext or encrypted | Typed options, streamed file copy. Registry and archive stay outside `rig.toml`. | `snapshot download`, a path or server-suggested name | `export_server_snapshot`, structured result | No UI or handoff | Encrypted default, native save, local history |
| Inspect by target | Admin, resource match flags and warnings | File upload and typed preview | Default aggregate table, structured output names matches | `inspect_server_snapshot` exposes full JSON | No UI | Source and target metadata, aggregate conflicts, named DB badges |
| Restore | Owner, Merge or Replace | File upload and typed outcome | Inspect then confirm in terminal, `--yes` for scripts | `restore_server_snapshot`, destructive annotation | No UI | Target picker, preview and target-name confirmation for Replace |
| Reminder | No schedule endpoint | No transfer scheduling | No reminder | No reminder tool | No reminder | Local per-server history, preset/custom cadence, snooze, Overview and in-app action |
| Import and deploy completion | Work can continue asynchronously after response | Reports scheduled counts | Reports counts | Structured counts | No snapshot UI | Success report and queued/restoring counts |

Desktop device-local reminders are an intentional boundary. Web snapshot execution is absent. The missing Web handoff is a discoverability issue because backup planning belongs to workspace administration. `rig.toml` remains declarative topology and holds no snapshot reminder or transfer state.

## 6. Top five fixes for maximum UX impact

1. Make Replace preview and confirmation account for destination-only resources and selected alert handling.
2. Stage Replace imports before clearing the target and report completed steps if restore fails.
3. Name conflicts in default CLI and Desktop views and preview the settings Merge would apply.
4. Expose per-database dump outcomes after restore, including stopped databases and failed imports.
5. Render the effective snooze expiry as Next reminder and verify OS notification navigation per platform.
