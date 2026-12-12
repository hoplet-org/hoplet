# Module M10 Audit Report — Declarative Topology (`rig.toml`), Revisions, Drift & MCP Approvals

**Scope:** `crates/rig-config/src/{lib,parse,schema,detect,canonical,diff,merge,patch,units,quadlet}.rs`, `crates/rig-config/tests/rig_config.rs`, `crates/rig-api/src/spec.rs`, `crates/rig-server/src/{spec_service,budget,databases,adopt}.rs`, `crates/rig-server/src/routes/{spec,apps,databases,projects,system}.rs`, `crates/rig-cli/src/commands/spec.rs`, `crates/rig-cli/src/error.rs`, `crates/rig-cli/src/mcp/tools.rs` (`rig_read_config`, `rig_plan_config`, `rig_check_drift`, `rig_apply_config`), `web/src/components/app/project-config-panels.tsx`, `web/src/routes/_app/projects/$projectId.tsx`, `web/src/routes/_app/settings/general.tsx`, `apps/desktop/src-tauri/src/{spec_sync,commands}.rs`, `apps/desktop/src/components/{TopologyView,ConflictResolverModal,ApprovalInbox,SettingsView}.tsx`, `apps/desktop/src/App.tsx`, `apps/desktop/src/lib/types.ts`.  
**Mode:** Audit & report only (zero project source files modified; multi-agent execution via GPT-6.2 Sol High + Gemini 4 Hydrogen High, independently validated by Gemini 4 Neon High).

---

## 1. Summary Scorecard

| Dimension | Score (1–5) | Verdict |
| --- | :---: | --- |
| **Happy-Path Ergonomics** | **3.5 / 5** | Strong `rig init` auto-detection, format-preserving `toml_edit` patching, Host RAM Budget visual bar, and 3-column `ConflictResolverModal`; undermined by `[databases.*]` silently no-oping on apply, silent unknown TOML keys, and `rig apply` lacking interactive conflict resolution. |
| **Error, Empty & Recovery States** | **2.0 / 5** | Desktop masks offline/API errors as `"No pending plans"`, `"No revisions recorded yet."`, or a blank box (`21-desktop-approvals-offline.png`); `plan_project_spec` flattens 409 conflicts to raw error toasts; `pending_approval` falsely toasts `"Applied"`; approve+apply split-brain traps plans in `approved`; `get_drift` swallows engine errors as `in_sync: true`; `budget.rs` can serialize `f64::INFINITY` as JSON `null`. |
| **Cross-Surface Parity** | **2.5 / 5** | Web's `Partial` status mixes valid local-FS boundaries with avoidable gaps (read-only `rig.toml`, no Host RAM Budget, omitted `c.old` in approval diffs); CLI lacks `plans`/`approve`/`reject`/`revisions`; `diff.rs` & Desktop `ServiceSpec` omit `build_type`/`compose_*`; direct MCP tools bypass `mcp_apply`. |
| **Safety & Scope Boundaries** | **1.5 / 5** | Severe safety gaps: client-spoofable `origin` and 5 non-spec MCP tools bypass `mcp_apply`; `plan_from_row` hardcodes empty `destructive_ops` hiding `Destructive` badges; `decide_plan` approves expired/rejected plans; both UIs hardcode `acknowledge_warnings: true` while hiding budget/warnings; Web & Desktop expose active approval/policy/mutation controls to unauthorized roles; `merge3` drops unchanged fields on delete-vs-modify; read-only `rig plan`/`rig drift` auto-create server projects. |
| **Latency & Feedback** | **2.5 / 5** | Local `2s` `rig.toml` watcher and instant client-side validation are snappy, **but** neither Desktop nor Web subscribes/invalidates on `spec.approval_needed` / `spec.applied` SSE events, 11 imperative mutation routes omit `record_mutation`, and `apply_plan` silently skips `local` services while clearing `secrets_restart_needed`. |
| **UI Layout, Copy & A11y** | **3.0 / 5** | Clean warm-graphite aesthetic, solid Light/Dark contrast, and responsive Web mobile scrolling—marred by Desktop clipping the `Drift` tab to `"Dri"` at `960×640`, double checkmarks on Web & Desktop Drift banners, raw UUID `author_id` in Revisions, raw Rust `Exited(Some(0))` in Drift, missing `aria-pressed` on Web MCP policy & Desktop conflict cards, and mixed deferred/instant controls (`MB` vs `MiB`). |
| **Overall UX Heuristic Score** | **5.0 / 10** | **Band 3–5** — Thoughtful core architecture (`rig-config`, 3-way merge UI, budget bar), held back by **5 P0 blockers** (unimplemented `[databases.*]` apply, broken single write path, bypassable MCP gate, missing `diff.rs` Compose fields, stripped `destructive_ops` badges) and **12 P1** UX, safety, and error-handling defects. |

---

## 2. Live Verification & Test Execution Log

| Check | Command / Action | Result |
| --- | --- | --- |
| Config engine unit + integration tests | `cargo test --locked -p rig-config` | **PASS** (13/13 passed — 5 unit tests + 8 integration tests covering framework detection, 3-way merge, format-preserving `patch_toml`, and previews) |
| Frontend typecheck & Desktop bundle | `pnpm --dir web exec tsc --noEmit` & `pnpm --dir apps/desktop build` (`tsc -b && vite build`) | **PASS** (exit `0` on both) |
| Live ephemeral `rig-server` (`127.0.0.1:17501` & `127.0.0.1:17502`) | Exercised `rig init` across Next.js, Vite, Nest, FastAPI, Flask, Django fixtures; REST `/spec/*`, `/system/mcp-policy`, `/system/budget`; `rig config validate` (typo check `ports = 8080`); `[databases.pg]` plan/apply check; RAM warn/block thresholds; live `rig mcp` stdio JSON-RPC (`rig_read_config`, `rig_plan_config`, `rig_check_drift`, `rig_apply_config`); `mcp_apply = deny` spoofed `origin: "cli"` bypass; RBAC (`owner`/`admin`/`developer`/`viewer`) | **Executed** — reproduced all 5 P0 blockers (`[databases.*]` no-op, missing `record_mutation` on imperative routes, `origin` bypass, `build_type`/`compose_*` 0-change diff, missing `Destructive` badge on `GET /spec/plans`), Web Developer `403` approval click, and Desktop `pending_approval` false `"Applied"` toast |
| Playwright visual layout & interaction audit | Headless Chromium across live Web (`1440×900` Light/Dark, `375×812` Mobile, Owner/Developer RBAC, Drift error) and compiled Desktop bundle (`1440×900` Light/Dark, `960×640` Narrow, Topology, ConflictResolverModal, Revisions, Drift, ApprovalInbox offline, MCP Policy) | **Executed** — 29 screenshots captured under `./m10-shots/` (14 highest-signal verified captures embedded below) |
| Ephemeral cleanup | Killed ephemeral `rig-server` processes and orphaned temp Cargo builds, deleted `/tmp/rig-audit-m10-*` and `/var/tmp/rig-audit-m10-*`, verified ports `17501`/`17502` closed | **PASS** (zero leftover audit processes or temp dirs) |

### Live Screenshots Captured

````carousel
![Web rig.toml Tab 1440x900 Light — clean rendered v2 TOML with Copy/Download, but strictly read-only and carries a redundant panel description](./m10-shots/02-web-toml-download.png)
<!-- slide -->
![Web Approvals as Owner 1440x900 Light — omits old values (c.old) in diffs, hides budget/warnings/expiry, and shows split-brain unapplied approved plan df71df4d](./m10-shots/05-web-approvals-owner.png)
<!-- slide -->
![P1-1: Web Approvals Developer RBAC Bug 1440x900 Light — Developer sees active Reject / Approve & Apply buttons; clicking fails with 403 "Your role does not allow this action"](./m10-shots/06-web-approvals-developer-403.png)
<!-- slide -->
![P0-5 Blocker: Web Approvals Missing Destructive Badge 1440x900 Dark — plan bb0cc464 deletes stateful services.web (with volumes) yet renders zero Destructive badge because plan_from_row hardcodes empty destructive_ops](./m10-shots/h-03-web-approvals-dark.png)
<!-- slide -->
![Web Settings MCP Agent Config Policy 1440x900 Dark — clear placement, but buttons lack aria-pressed and helper copy is inaccurate under Deny all](./m10-shots/09-web-mcp-policy-dark.png)
<!-- slide -->
![Web rig.toml Mobile 375x812 Light — clean horizontal tab scrolling and readable code block overflow with zero layout collapse](./m10-shots/10-web-toml-mobile.png)
<!-- slide -->
![P2-1: Web Drift Mobile 375x812 Dark — duplicate checkmark icons rendered inside the success BannerTitle](./m10-shots/22-web-runtime-drift-mobile.png)
<!-- slide -->
![Web Drift Error State 1440x900 Light — clean ErrorState with actionable Try again button (strong contrast to Desktop's silent error masking)](./m10-shots/23-web-drift-error.png)
<!-- slide -->
![Desktop Topology Services 1440x900 Light — crisp Host RAM Budget bar (MB/GB) and uniform service rows, but mixes deferred Memory slider (MiB) with instant Idle Sleep select](./m10-shots/12-desktop-topology-light.png)
<!-- slide -->
![Desktop 3-Column ConflictResolverModal 1440x900 Light — clear Base / Local / Server diff with origin attribution, though lacking custom value editing](./m10-shots/13-desktop-conflict-light.png)
<!-- slide -->
![P2-2: Desktop Topology Revisions 1440x900 Dark — rich immutable revision log with origin badges, exposing raw UUID author_id](./m10-shots/16-desktop-revisions-dark.png)
<!-- slide -->
![P1-11: Desktop Topology Drift 1440x900 Dark — leaks raw Rust Debug actual Exited(Some(0)) and snake_case container_stopped with zero remediation buttons](./m10-shots/17-desktop-drift-dark.png)
<!-- slide -->
![P1-3: Desktop False Applied Toast 1440x900 Light — pending_approval apply falsely shows green toast "Applied rev 12" while header remains rev 11 and sync pill stays unapplied](./m10-shots/20-desktop-pending-shows-applied.png)
<!-- slide -->
![P1-4 & P1-12: Desktop Approvals Offline & Narrow Tab Clipping 960x640 Dark — masks offline API failure as "No pending plans" and clips Drift tab mid-word to "Dri"](./m10-shots/21-desktop-approvals-offline.png)
````

---

## 3. What's Working Well (Preserve These)

1. **Format- & Comment-Preserving `toml_edit` Patching**: [patch.rs:22-64,306-397](file:///home/xlr8/code/rig/crates/rig-config/src/patch.rs#L22-L64) preserves comments, blank-line section headers, CRLF line endings, inline-table vs sub-table formatting, `[sync] annotate = false`, and byte-unit styles via semantic equality checks (`"512M"` == `536870912`).
2. **Plaintext Secret & Public `build_env` Guardrails**: [canonical.rs:250-308](file:///home/xlr8/code/rig/crates/rig-config/src/canonical.rs#L250-L308) and `rig plan --fix` ([commands/spec.rs:183-218](file:///home/xlr8/code/rig/crates/rig-cli/src/commands/spec.rs#L183-L218)) catch plaintext credentials and `vault:` references inside `NEXT_PUBLIC_*`/`VITE_*` build args and offer one-command migration into the project vault.
3. **Element-Wise Set Merging & 3-Column Conflict Resolver**: [merge.rs:98-155](file:///home/xlr8/code/rig/crates/rig-config/src/merge.rs#L98-L155) auto-merges disjoint `domains`/`volumes`/`cap_add`/`tmpfs` edits without spurious conflicts, and [ConflictResolverModal.tsx:76-215](file:///home/xlr8/code/rig/apps/desktop/src/components/ConflictResolverModal.tsx#L76-L215) presents a legible Base / Local / Server comparison with actor & origin attribution (`13-desktop-conflict-light.png`).
4. **Interactive Auth Gate on Approvals & MCP Policy**: [routes/spec.rs:150,164](file:///home/xlr8/code/rig/crates/rig-server/src/routes/spec.rs#L150) and [routes/system.rs:125](file:///home/xlr8/code/rig/crates/rig-server/src/routes/system.rs#L125) enforce `auth.require_interactive(...)` + `Auth<Admin>`, blocking non-interactive `api` tokens from self-approving plans or weakening `mcp_apply`.
5. **Fast Offline Framework Detection & v1 Migration**: [detect.rs:113-139](file:///home/xlr8/code/rig/crates/rig-config/src/detect.rs#L113-L139) inspects manifests offline without executing untrusted repo code (13/13 `rig-config` tests passing), and [parse.rs:623-734](file:///home/xlr8/code/rig/crates/rig-config/src/parse.rs#L623-L734) migrates legacy v1 `rig.toml` files while retaining key comments.
6. **Desktop Host RAM Budget Bar, Local File Watcher & Scope Discipline**: [TopologyView.tsx:740-831](file:///home/xlr8/code/rig/apps/desktop/src/components/TopologyView.tsx#L740-L831) renders a symmetric 4-column `tabular-nums` budget strip with guaranteed/burst stacked bars (`12-desktop-topology-light.png`), [spec_sync.rs:58-91](file:///home/xlr8/code/rig/apps/desktop/src-tauri/src/spec_sync.rs#L58-L91) automatically tracks local `rig.toml` edits, and [DesktopSettingsView.tsx:1124-1168](file:///home/xlr8/code/rig/apps/desktop/src/components/DesktopSettingsView.tsx#L1124-L1168) keeps MCP policy owned by Server Settings with a clean deep-link.

---

## 4. Issues Found

### P0 — Blockers

#### P0-1. `apply_plan` Completely Ignores `[databases.*]` — Commits Revisions While Provisioning or Deleting Nothing
- **Surfaces:** `Server`, `CLI`, `MCP`, `Desktop`, `Web`
- **Location:** [spec_service.rs:724-728](file:///home/xlr8/code/rig/crates/rig-server/src/spec_service.rs#L724-L728), [spec_service.rs:1014-1341](file:///home/xlr8/code/rig/crates/rig-server/src/spec_service.rs#L1014-L1341)
- **Live Proof:** Applied a `rig.toml` v2 plan declaring `[databases.pg] engine = "postgres" version = "16"`. `POST /spec/plan` showed `+ databases.pg.engine`, `POST /spec/apply` returned `HTTP 200 {"status":"applied","revision":2}`, yet `GET /api/v1/databases` returned `[]`. Removing a `[databases.*]` entry triggers a destructive approval gate (`spec_service.rs:724-728`), gets approved and applied, and leaves the live database and its container running untouched.
- **User Impact:** Declarative database management in `rig.toml` is a silent no-op — operators believe databases were provisioned, updated, or retired while live state never changes.
- **Recommended Fix:** Reconcile `plan.spec.databases` inside `apply_plan` via `databases::provision` / update / `databases::destroy` + `backups::remove_all` after commit (or explicitly reject `[databases.*]` mutations with `HTTP 422` until engine reconciliation is wired).

#### P0-2. Single Write Path Invariant Broken — 11 Imperative Mutation Endpoints Omit `record_mutation`
- **Surfaces:** `Server`, `Web`, `Desktop`, `CLI`, `MCP`
- **Location:** [spec_service.rs:329-331](file:///home/xlr8/code/rig/crates/rig-server/src/spec_service.rs#L329-L331); called ONLY at [routes/apps.rs:881](file:///home/xlr8/code/rig/crates/rig-server/src/routes/apps.rs#L881) (`create_app`) and [routes/apps.rs:1174](file:///home/xlr8/code/rig/crates/rig-server/src/routes/apps.rs#L1174) (`update_app`); omitted in `delete_app` ([routes/apps.rs:1190](file:///home/xlr8/code/rig/crates/rig-server/src/routes/apps.rs#L1190)), `set_env` (`2449`), `set_env_bulk` (`2498`), `delete_env` (`2510`), `add_domain` (`2612`), `delete_domain` (`2743`), `create_database` ([routes/databases.rs:152](file:///home/xlr8/code/rig/crates/rig-server/src/routes/databases.rs#L152)), `delete_database` (`323`), `create_project` ([routes/projects.rs:61](file:///home/xlr8/code/rig/crates/rig-server/src/routes/projects.rs#L61)), `update_project` (`124`), and `execute_adopt` ([adopt.rs:767](file:///home/xlr8/code/rig/crates/rig-server/src/adopt.rs#L767))
- **Live Proof:** After applying rev 2, calling `POST /apps/{id}/domains`, `PUT /apps/{id}/env`, and `POST /databases` all succeeded, while `GET /api/v1/projects/{id}/spec` remained frozen at `revision: 2` with `domains: []` and `env: {}`. Additionally, `create_project` returns `spec_revision: 1` while `spec_revisions` has `0` rows until `get_head` runs.
- **User Impact:** `rig.toml`, Revisions, `rig pull`, and 3-way conflict detection fall silently out of sync after routine Web/Desktop/CLI/adopt operations — and the next `rig apply` silently wipes out-of-band domains, env vars, or apps.
- **Recommended Fix:** Call `spec_service::record_mutation(...)` (with accurate `origin` derived from auth context) after every topology-mutating endpoint and initialize revision 1 inside `create_project`, publishing `spec.applied` SSE events.

#### P0-3. MCP Approval Gate Trusts Client-Supplied `origin` & Is Bypassed by 5 Non-Spec MCP Mutation Tools
- **Surfaces:** `Server`, `MCP`
- **Location:** [spec_service.rs:735-748](file:///home/xlr8/code/rig/crates/rig-server/src/spec_service.rs#L735-L748), [mcp/tools.rs:1119-1143,1205-1236,1426,1576](file:///home/xlr8/code/rig/crates/rig-cli/src/mcp/tools.rs#L1576)
- **Live Proof:** Set server policy to `mcp_apply = "deny"`. Sent `POST /api/v1/projects/{id}/spec/plan` with a `developer` `kind = 'api'` token passing `"origin": "cli"` (or omitting `origin`); server returned `200 OK` with `requires_approval: false`, permitting immediate apply despite `deny`. Separately, MCP tools `set_env`, `add_domain`, `create_database`, `delete_database`, and `adopt_container` mutate topology directly without consulting `mcp_apply`.
- **User Impact:** Server-wide `MCP Agent Config Policy` (`Require approval` / `Deny all`) is bypassable by changing a single JSON field or calling imperative MCP tools directly.
- **Recommended Fix:** Enforce `mcp_apply` server-side based on token kind / dedicated MCP token scope rather than trusting client-supplied `origin` to downgrade policy, and gate mutating MCP tools under the same policy boundary.

#### P0-4. `build_type`, `compose_path`, and `compose_service` Missing From `diff.rs`, Rebuild Detection & Desktop `ServiceSpec`
- **Surfaces:** `Config`, `Server`, `CLI`, `MCP`, `Desktop`
- **Location:** [diff.rs:48-153,403-530](file:///home/xlr8/code/rig/crates/rig-config/src/diff.rs#L48-L153), [spec_service.rs:761-763](file:///home/xlr8/code/rig/crates/rig-server/src/spec_service.rs#L761-L763), [types.ts:951-972](file:///home/xlr8/code/rig/apps/desktop/src/lib/types.ts#L951-L972)
- **Live Proof:** Applied a Compose service (`build_type = "compose"`, `compose_path = "compose.yaml"`, `compose_service = "app"`), then planned changing all three fields to `dockerfile` / `other.yaml` / `worker`. `POST /spec/plan` returned `0` changes (`[]`). Verified still missing in current working tree (`flatten_fields`, `apply_service_patch`, rebuild triggers, and Desktop `ServiceSpec`).
- **User Impact:** Changing `build_type`, `compose_path`, or `compose_service` in `rig.toml` is a silent no-op in `plan`, `apply`, `pull`, `patch_toml`, and `merge3`, fails as an unknown field on MCP `rig_plan_config` patches, and is dropped in Desktop TS edits.
- **Recommended Fix:** Add `build_type`, `compose_path`, and `compose_service` to `flatten_fields`, `apply_service_patch`, `spec_service.rs:761-763` rebuild triggers, and Desktop `ServiceSpec` (`types.ts:951-972`; also sync `PreviewsSpec` at `984-992`), with a round-trip test in `rig_config.rs`.

#### P0-5. `list_spec_plans` (`plan_from_row`) Always Returns Empty `destructive_ops` & `rebuild_services` — Hiding `Destructive` Badges in Approval Inboxes
- **Surfaces:** `Server`, `Web`, `Desktop`
- **Location:** [spec_service.rs:1628-1675](file:///home/xlr8/code/rig/crates/rig-server/src/spec_service.rs#L1628-L1675) (lines `1661`, `1667`), [project-config-panels.tsx:545,563-567](file:///home/xlr8/code/rig/web/src/components/app/project-config-panels.tsx#L545), [ApprovalInbox.tsx:89,119-123](file:///home/xlr8/code/rig/apps/desktop/src/components/ApprovalInbox.tsx#L89)
- **Live Proof:** Screenshot `h-03-web-approvals-dark.png` — pending plan `bb0cc464` deletes stateful `services.web` (with `volumes = ["data:/var/lib/data"]`), yet **no red `Destructive` badge** renders because `plan_from_row` hardcodes `destructive_ops: Vec::new()` and `rebuild_services: Vec::new()`.
- **User Impact:** Admins reviewing queued plans in Web or Desktop see zero destructive-operation warning or confirmation dialog before clicking `Approve & Apply`.
- **Recommended Fix:** Persist `destructive_ops_json` and `rebuild_services_json` on `spec_plans` (or recompute against `head_revision` in `plan_from_row`), display explicit destructive operation descriptions in both inboxes, and require confirmation before approving destructive plans.

---

### P1 — High UX Friction, Parity & Safety Defects

#### P1-1. RBAC Mismatches Across Web Approvals, Desktop Topology/Approvals, and Desktop MCP Policy
- **Surfaces:** `Web`, `Desktop`
- **Location:** [$projectId.tsx:108-109,271](file:///home/xlr8/code/rig/web/src/routes/_app/projects/$projectId.tsx#L271), [App.tsx:1143-1157](file:///home/xlr8/code/rig/apps/desktop/src/App.tsx#L1143-L1157), [TopologyView.tsx:59-67,850-1008,1104-1115](file:///home/xlr8/code/rig/apps/desktop/src/components/TopologyView.tsx#L59-L67), [ApprovalInbox.tsx:163-186](file:///home/xlr8/code/rig/apps/desktop/src/components/ApprovalInbox.tsx#L163-L186), [SettingsView.tsx:252-253,675-708](file:///home/xlr8/code/rig/apps/desktop/src/components/SettingsView.tsx#L675-L708), [routes/spec.rs:147,161](file:///home/xlr8/code/rig/crates/rig-server/src/routes/spec.rs#L147)
- **Live Proof:** Screenshot `06-web-approvals-developer-403.png` — Web passes `canEdit` (`developer`) to `ProjectApprovalsTab`, rendering active `Reject` and `Approve & Apply` buttons that fail with `403 "Your role does not allow this action"`. Desktop `App.tsx` passes no `role` prop to `TopologyView`/`ApprovalInbox` at all (exposing Approvals, memory/sleep edits, Plan & Apply, and Revert to `viewer`/`developer`), and `SettingsView` omits `isAdmin` on the MCP Policy `SegmentedControl`.
- **User Impact:** `viewer` and `developer` users encounter dead-end `403` errors across Web and Desktop controls they cannot execute.
- **Recommended Fix:** Pass `canApprove={canDelete}` (`admin+`) at `$projectId.tsx:271`; pass `role={activeMe?.role}` from Desktop `App.tsx` into `TopologyView` and `ApprovalInbox` (gating edits to `developer+` and approvals to `admin+`); gate Desktop `SettingsView` MCP Policy `SegmentedControl` on `isAdmin`.

#### P1-2. `apply_plan` Silently Skips `local` Services on Config/Resource Edits & Clears `secrets_restart_needed`
- **Surfaces:** `Server`, `CLI`, `Desktop`, `Web`
- **Location:** [spec_service.rs:1107,1293-1295,1358-1381](file:///home/xlr8/code/rig/crates/rig-server/src/spec_service.rs#L1293-L1295), [spec_service.rs:1432-1514](file:///home/xlr8/code/rig/crates/rig-server/src/spec_service.rs#L1432-L1514)
- **Live Proof:** Editing memory, sleep, env, or port on a `source_kind = 'local'` (`rig up`) service commits a new revision, unconditionally resets `secrets_restart_needed = 0` (`1107`), queues 0 deploys (`can_auto_deploy = false`), and `get_drift` still reports `in_sync: true`.
- **User Impact:** Operators dragging the Memory slider or editing env/sleep on `local` apps see `"Applied rev N"` and `"In sync"` while the live container still runs with old limits, env, and secrets.
- **Recommended Fix:** Recreate/update running `local` containers using their existing `current_deployment_id` image (or flag `config_restart_needed` in `get_drift` and `SpecApplyResult.message`), and never clear `secrets_restart_needed` unless a restart/deploy actually occurs.

#### P1-3. False `"Applied"` / `"Reverted"` Success Toasts (and Local File Clobber) When `apply` Returns `pending_approval`
- **Surfaces:** `Desktop`, `Web`
- **Location:** [commands.rs:2888-2902](file:///home/xlr8/code/rig/apps/desktop/src-tauri/src/commands.rs#L2888-L2902), [TopologyView.tsx:309-322,401-415,444-473,1360-1367](file:///home/xlr8/code/rig/apps/desktop/src/components/TopologyView.tsx#L309-L322), [project-config-panels.tsx:146-158](file:///home/xlr8/code/rig/web/src/components/app/project-config-panels.tsx#L146-L158)
- **Live Proof:** Screenshot `20-desktop-pending-shows-applied.png` — submitting a gated/destructive plan displays green toast `"Applied rev 12 (1 change(s))"` while the header stays `rev 11` and sync pill stays `rig.toml: unapplied · Plan`. Worse, `handleResolvedMerge` (`401-412`) enters `outcome.outcome === 'applied'`, fetches the *unapplied* old server head, and overwrites the user's merged local `rig.toml`. Web `Revert` (`project-config-panels.tsx:146-158`) similarly hardcodes `success: 'Reverted project spec'`.
- **User Impact:** Users believe edits were applied (and lose local merge work) when the plan is actually parked awaiting approval.
- **Recommended Fix:** Branch on `outcome.result.status === 'pending_approval'` (or add `SpecApplyOutcome::PendingApproval` in `commands.rs`) across all Desktop apply paths and Web `revert`, display an info toast linking to the `Approvals` tab, and never overwrite local `rig.toml` unless `status === 'applied'`.

#### P1-4. Desktop `ApprovalInbox`, `Revisions`, and `Drift` Silently Mask Offline/API Errors as Empty or Blank States
- **Surfaces:** `Desktop`
- **Location:** [ApprovalInbox.tsx:69-83](file:///home/xlr8/code/rig/apps/desktop/src/components/ApprovalInbox.tsx#L69-L83), [TopologyView.tsx:1065-1073,1141-1172](file:///home/xlr8/code/rig/apps/desktop/src/components/TopologyView.tsx#L1065-L1073)
- **Live Proof:** Screenshot `21-desktop-approvals-offline.png` — when offline or when the IPC query fails, `ApprovalInbox` renders `"No pending plans"`, `Revisions` renders `"No revisions recorded yet."`, and `Drift` renders an empty white bordered card (contrast with Web `23-web-drift-error.png` which renders `ErrorState` + `Try again`).
- **User Impact:** During outages or auth expiry, Desktop operators falsely conclude there are zero pending approvals or zero drift.
- **Recommended Fix:** Check `isError` in `ApprovalInbox`, `Revisions`, and `Drift` and render `<ErrorState>` with a `Retry` button wired to `refetch()`.

#### P1-5. Desktop `plan_project_spec` Flattens HTTP 409 `SpecConflict` Into Raw Error Toast & Bypasses Conflict Detection on Fresh Clones
- **Surfaces:** `Desktop`
- **Location:** [commands.rs:2860-2871](file:///home/xlr8/code/rig/apps/desktop/src-tauri/src/commands.rs#L2860-L2871), [TopologyView.tsx:276-292](file:///home/xlr8/code/rig/apps/desktop/src/components/TopologyView.tsx#L276-L292)
- **Live Proof:** `commands.rs:2867-2870` flattens `ClientError::SpecConflict` via `.map_err(|e| e.to_string())`, surfacing a raw toast instead of opening `ConflictResolverModal`. Meanwhile, `TopologyView.tsx:283` sends `base_revision: localToml.sync_state?.base_revision || head?.revision || 0`, so linking a fresh clone without `.rig/state.json` claims it is based on live `head.revision`, silently clobbering concurrent server changes.
- **User Impact:** Clicking `Plan & Apply` on diverged repos either crashes into an opaque error toast or silently overwrites teammate/server changes instead of launching the 3-way resolver.
- **Recommended Fix:** Return a structured `SpecPlanOutcome::Planned | Conflict` from `commands.rs::plan_project_spec` and open `ConflictResolverModal` on `Conflict`; when `.rig/state.json` is missing, match `localToml.spec_hash` against server revisions (mirroring CLI [commands/spec.rs:979-999](file:///home/xlr8/code/rig/crates/rig-cli/src/commands/spec.rs#L979-L999)) or pass `base_revision: 0`.

#### P1-6. Unknown Keys in `rig.toml` Are Silently Ignored (Contradicting `rig config schema`)
- **Surfaces:** `Config`, `CLI`, `Server`, `Desktop`
- **Location:** [parse.rs:124-468](file:///home/xlr8/code/rig/crates/rig-config/src/parse.rs#L124-L468), [schema.rs:9,18,56,117,123,132,141,155,173](file:///home/xlr8/code/rig/crates/rig-config/src/schema.rs#L117)
- **Live Proof:** Validated a `rig.toml` containing `ports = 8080` (typo for `port`); `rig config validate` exited `0` with `✔ ... is valid (v2)` even though `schema.rs` sets `"additionalProperties": false` on every table.
- **User Impact:** Typos (`ports`, `mem`, `envs`, `sleep`) silently vanish during parse, causing `rig plan` to show `"No configuration changes"` or deploy with wrong defaults.
- **Recommended Fix:** Reject or emit validation errors/warnings with typo suggestions for unrecognized keys at root, `[project]`, `[defaults]`, `[sync]`, `[services.*]`, `[databases.*]`, and `[previews]` inside `parse.rs`.

#### P1-7. Approve-Then-Apply Split-Brain, Unvalidated Stale/Expired Approvals & Blind `acknowledge_warnings: true`
- **Surfaces:** `Server`, `Web`, `Desktop`
- **Location:** [spec_service.rs:871-918](file:///home/xlr8/code/rig/crates/rig-server/src/spec_service.rs#L871-L918), [project-config-panels.tsx:497-516,541-614](file:///home/xlr8/code/rig/web/src/components/app/project-config-panels.tsx#L497-L516), [ApprovalInbox.tsx:32-54,87-189](file:///home/xlr8/code/rig/apps/desktop/src/components/ApprovalInbox.tsx#L32-L54)
- **Live Proof:** `decide_plan` (`880-884`) omits `AND approval_status = 'pending' AND expires_at > ?`, allowing expired or rejected plans to be flipped to `approved`. Both UIs fire `POST /approve` followed by `POST /apply`; if `apply` fails with 409 (stale head) or 422 (budget error), the plan stays stuck `approved` (`05-web-approvals-owner.png`, plan `df71df4d`). Both UIs also hardcode `acknowledge_warnings: true` while never displaying `plan.budget`, `plan.warnings`, `plan.errors`, or `plan.expires_at`.
- **User Impact:** Admins blindly approve RAM-overcommitted or expired plans without seeing warnings or TTL countdowns, and concurrent head moves strand plans in an ambiguous `approved` (unapplied) state.
- **Recommended Fix:** Guard `decide_plan` with `AND approval_status = 'pending' AND expires_at > ?`; provide atomic approve-and-apply (or roll back `approval_status` on failure); render `budget`, `warnings`, `errors`, and `expires_at` on approval cards and gate `acknowledge_warnings` on explicit user confirmation.

#### P1-8. Zero Live SSE Refresh or Notifications for `spec.approval_needed` and `spec.applied`
- **Surfaces:** `Desktop`, `Web`
- **Location:** [spec_service.rs:807-815,1391-1399](file:///home/xlr8/code/rig/crates/rig-server/src/spec_service.rs#L807-L815), [App.tsx:244-290](file:///home/xlr8/code/rig/apps/desktop/src/App.tsx#L244-L290)
- **Live Proof:** Server publishes `spec.approval_needed` and `spec.applied` on `EventBus`, yet Desktop `App.tsx` ignores both in notifications and `scheduleSnapshotInvalidate` (`248`) only invalidates `['desktop', 'snapshot', serverId]` (leaving `project-spec`, `spec-plans`, `spec-revisions`, `project-drift`, and `system-budget` stale). Web has no `/api/v1/events` SSE listener.
- **User Impact:** When an AI agent proposes a plan via MCP or a teammate runs `rig apply`, reviewers see stale revisions and an empty Approvals badge until manually refreshing.
- **Recommended Fix:** In Desktop `App.tsx:275-290`, toast/notify on `spec.approval_needed` (with a `"Review"` deep-link to `Topology → Approvals`) and invalidate `spec-*` / `project-drift` / `system-budget` queries on `spec.*` events; add an SSE listener or focused polling on Web.

#### P1-9. `budget.rs` Undercounts Managed DB RAM 4×, Counts Stopped DBs, and Can Emit `f64::INFINITY` → JSON `null`
- **Surfaces:** `Server`, `CLI`, `Desktop`
- **Location:** [budget.rs:15,110-135,244-250](file:///home/xlr8/code/rig/crates/rig-server/src/budget.rs#L15), [databases.rs:29,289](file:///home/xlr8/code/rig/crates/rig-server/src/databases.rs#L29)
- **Live Proof:** `budget.rs:15` sets `DEFAULT_DB_MEMORY_BYTES = 256 MiB`, whereas `databases.rs:29` launches managed DBs with `DEFAULT_DATABASE_MEMORY_MB = 1024 MiB` (`4×` undercount). Lines `110-114` count stopped DBs (`WHERE d.org_id = ?`). Lines `246-247` assign `f64::INFINITY` when `available_bytes == 0 && worst_case_max_bytes > 0`, which `serde_json` serializes as `null`, crashing `f64`/`number` deserialization in `rig-client` and Web/Desktop `.toFixed(2)`.
- **User Impact:** Misleading RAM budget math and hard JSON deserialization crashes on small hosts.
- **Recommended Fix:** Sync `DEFAULT_DB_MEMORY_BYTES` to `1024 MiB`, exclude `status = 'stopped'` databases, and emit a finite `overcommit_ratio` (or `Option<f64>` + overflow flag) instead of `f64::INFINITY`.

#### P1-10. `merge3` Silently Drops Unchanged Service Fields on Delete-vs-Modify Conflict
- **Surfaces:** `Config`, `Server`, `CLI`, `Desktop`
- **Location:** [merge.rs:86-95,157-166,203-228](file:///home/xlr8/code/rig/crates/rig-config/src/merge.rs#L86-L95)
- **Live Proof:** Code trace verified: if `local` deletes `services.web` while `remote` edits `services.web.port`, every unchanged field (`image`, `env`, `volumes`) satisfies `r == b` and is patched to `None` (`86-88`), while `port` raises a conflict (`157-165`) and prevents `prune_removed_containers` (`216`). Choosing `remote` in `ConflictResolverModal` or CLI produces a corrupted service containing only `port` and zero `image`/`env`/`volumes`.
- **User Impact:** Keeping the modified service during a delete-vs-modify conflict silently destroys its image, environment, and volumes.
- **Recommended Fix:** Detect whole-service/database delete-vs-modify conflicts before per-field flattening, present a single service-level conflict (`Keep deleted` vs `Keep modified service`), and preserve all fields of the surviving side.

#### P1-11. Drift Tab Gaps: Desktop Ignores `base_revision`/`local_drift`, Server Leaks Rust `Debug` & Swallows Engine Errors, Zero Remediation Actions
- **Surfaces:** `Server`, `Desktop`, `Web`
- **Location:** [spec_service.rs:1495,1506-1507,1511](file:///home/xlr8/code/rig/crates/rig-server/src/spec_service.rs#L1495-L1511), [commands.rs:2947-2957](file:///home/xlr8/code/rig/apps/desktop/src-tauri/src/commands.rs#L2947-L2957), [TopologyView.tsx:188-192,1139-1173](file:///home/xlr8/code/rig/apps/desktop/src/components/TopologyView.tsx#L1139-L1173), [project-config-panels.tsx:637-654](file:///home/xlr8/code/rig/web/src/components/app/project-config-panels.tsx#L637-L654)
- **Live Proof:** Screenshot `17-desktop-drift-dark.png` displays `web container_stopped` / `expected running · actual Exited(Some(0))` with no remediation action. `commands.rs:2954` hardcodes `base_revision = None` (Desktop ignores `local_drift`/`remote_drift`, claiming `"No configuration drift"` even when the top bar says `"Conflict · Resolve"`), and `spec_service.rs:1511` (`Err(_) => {}`) turns Docker/Podman outages into `in_sync: true`.
- **User Impact:** Operators see raw Rust Debug formatting (`Exited(Some(0))`, `Some(8080)`), receive false "In sync" verdicts when the container engine is unreachable, miss local/remote drift in Desktop, and have no one-click `Restart` / `Redeploy` / `Open App` action.
- **Recommended Fix:** Format `ContainerState` and ports cleanly, emit a `runtime_unavailable` drift error instead of swallowing `Err(_)`, pass `base_revision` and compute `local_drift` in Desktop `Drift`, and add per-item remediation buttons on Web and Desktop.

#### P1-12. Desktop `TopologyView` Clips the `Drift` Tab at Narrow (`960×640`) Window Widths
- **Surfaces:** `Desktop`
- **Location:** [TopologyView.tsx:699-737](file:///home/xlr8/code/rig/apps/desktop/src/components/TopologyView.tsx#L699-L737)
- **Live Proof:** Screenshots `18-desktop-topology-narrow.png` & `21-desktop-approvals-offline.png` — at `960×640`, the unwrapped `<Tabs>` strip clips `Drift` mid-word to `"Dri"` (or icon-only) with no horizontal scroll container (unlike Web [$projectId.tsx:248](file:///home/xlr8/code/rig/web/src/routes/_app/projects/$projectId.tsx#L248)).
- **User Impact:** Compact/split-screen Desktop users see a cut-off tab bar with no scroll affordance.
- **Recommended Fix:** Wrap `<Tabs>` in `<div className="overflow-x-auto">` (matching Web) or tighten tab padding at narrow widths.

---

### P2 — Polish, Consistency & Parity

#### P2-1. Double Checkmark Icons in Drift Success Banner
- **Surfaces:** `Web`, `Desktop`
- **Location:** [project-config-panels.tsx:624-628](file:///home/xlr8/code/rig/web/src/components/app/project-config-panels.tsx#L624-L628), [TopologyView.tsx:1146-1150](file:///home/xlr8/code/rig/apps/desktop/src/components/TopologyView.tsx#L1146-L1150)
- **Live Proof:** Screenshots `04-web-drift.png`, `22-web-runtime-drift-mobile.png`, `h-04-web-drift-mobile.png` — `<Banner status="success">` already renders a filled check glyph; adding `<Check />` inside `BannerTitle` renders two checkmarks side by side.
- **Recommended Fix:** Remove the duplicate `<Check />` icon inside `BannerTitle` on both surfaces.

#### P2-2. Raw UUID `author_id` Displayed in Revisions
- **Surfaces:** `Server`, `Web`, `Desktop`
- **Location:** [spec_service.rs:480,520,535,557](file:///home/xlr8/code/rig/crates/rig-server/src/spec_service.rs#L480), [project-config-panels.tsx:191](file:///home/xlr8/code/rig/web/src/components/app/project-config-panels.tsx#L191), [TopologyView.tsx:1091](file:///home/xlr8/code/rig/apps/desktop/src/components/TopologyView.tsx#L1091)
- **Live Proof:** Screenshots `03-web-revision-detail.png`, `16-desktop-revisions-dark.png`, `h-02-web-revisions-dark.png` display raw UUIDs (`01a2633b-...`) even though `latest_conflict_origin` (`spec_service.rs:1611-1613`) already joins `users`.
- **Recommended Fix:** `LEFT JOIN users u ON u.id = r.author_id` in revision queries and render `author_name`.

#### P2-3. `detect.rs` Framework Edge Cases
- **Surfaces:** `Config`, `CLI`, `Desktop`
- **Location:** [detect.rs:616-651,783-785,843-845](file:///home/xlr8/code/rig/crates/rig-config/src/detect.rs#L616-L651)
- **User Impact:** `has_dep("vite")` (which scans `devDependencies`) matches before Express/Fastify/Hono (`680-689`), misclassifying full-stack Node+Vite servers as static SPAs (`port: 0`); Django and Flask unconditionally emit `gunicorn` without checking `deps_blob`.
- **Recommended Fix:** Check backend framework dependencies before Vite SPA fallback, and verify `gunicorn` presence (or emit a warning/fallback) for Python apps.

#### P2-4. `patch_toml` Empty Table Residue & `quadlet.rs` Export Gaps
- **Surfaces:** `Config`, `CLI`
- **Location:** [patch.rs:127-172](file:///home/xlr8/code/rig/crates/rig-config/src/patch.rs#L127-L172), [quadlet.rs:122,141-145,153](file:///home/xlr8/code/rig/crates/rig-config/src/quadlet.rs#L122-L153)
- **User Impact:** Deleting a service leaves an empty `[services.<name>]` table in `patch_toml`; `quadlet.rs` omits `[databases.*]`, collides multiple anonymous volumes onto `rig-{proj}-{svc}-data.volume`, leaves `Environment=` unquoted, and hardcodes `curl` in `HealthCmd`.
- **Recommended Fix:** Prune empty service/sub-tables after leaf deletions in `patch_toml`; index/name anonymous volumes uniquely, quote `Environment=`, avoid hardcoding `curl`, and support `[databases.*]` in `quadlet.rs`.

#### P2-5. Desktop `spec_sync.rs` Unguarded File Overwrites & CLI State Loss
- **Surfaces:** `Desktop`
- **Location:** [spec_sync.rs:14-23,189-237,251-261](file:///home/xlr8/code/rig/apps/desktop/src-tauri/src/spec_sync.rs#L189-L237)
- **User Impact:** Unlike CLI's `atomic_write_toml` ([link.rs:269-289](file:///home/xlr8/code/rig/crates/rig-cli/src/link.rs#L269-L289)), Desktop patches `rig.toml` without checking concurrent disk edits (mtime/hash), and `LocalSyncState` omits CLI's per-service `services` hash map — wiping it from `.rig/state.json` on every Desktop write.
- **Recommended Fix:** Add optimistic mtime/hash validation before writing `rig.toml` and preserve unknown/CLI fields (including `services`) in `.rig/state.json`.

#### P2-6. Desktop `TopologyView` & `ConflictResolverModal` Micro-UX
- **Surfaces:** `Desktop`
- **Location:** [TopologyView.tsx:855-861,928-1004](file:///home/xlr8/code/rig/apps/desktop/src/components/TopologyView.tsx#L855-L861), [ConflictResolverModal.tsx:43,173-193](file:///home/xlr8/code/rig/apps/desktop/src/components/ConflictResolverModal.tsx#L173-L193)
- **Live Proof:** Screenshot `12-desktop-topology-light.png` — mixes a deferred Memory slider (`Apply` button, `MiB`) with an instant-mutating Idle Sleep `Select` while the Host RAM Budget bar shows `MB`/`GB`; undeployed service names render as dead hover-styled buttons; `[databases.*]` are omitted from Topology → Services; `ConflictResolverModal` lacks custom value editing (`overrides`) and `aria-pressed` semantics.
- **Recommended Fix:** Unify memory units, clearly separate instant vs deferred controls (or apply both via one Save action), render undeployed service titles as non-interactive text, display `[databases.*]` in Services, and add `aria-pressed` + custom override editing in `ConflictResolverModal`.

#### P2-7. Web M10 Polish, Copy Restraint & Accessibility
- **Surfaces:** `Web`
- **Location:** [$projectId.tsx:117-119](file:///home/xlr8/code/rig/web/src/routes/_app/projects/$projectId.tsx#L117-L119), [settings/general.tsx:297,303-317](file:///home/xlr8/code/rig/web/src/routes/_app/settings/general.tsx#L297-L317), [project-config-panels.tsx:80,171,581-583](file:///home/xlr8/code/rig/web/src/components/app/project-config-panels.tsx#L80)
- **Live Proof:** Screenshots `02-web-toml-download.png`, `05-web-approvals-owner.png`, `09-web-mcp-policy-dark.png` — `sectionTab` lives in `useState` instead of URL search params (breaking deep links & refresh); Web MCP policy uses 3 plain buttons without `aria-pressed` (unlike `@rig/ui`'s `SegmentedControl`) and says `"Destructive operations always require approval regardless of this setting"` (inaccurate under `Deny all`); panel descriptions repeat titles; `ProjectApprovalsTab` omits `c.old` old-value diffs (shown in Desktop).
- **Recommended Fix:** Sync `sectionTab` to URL search params, swap Web MCP policy to `SegmentedControl` (or add `aria-pressed`) with accurate `Deny all` copy, trim redundant subtitles, and render `c.old → c.new` in Web approval cards.

#### P2-8. CLI Gaps, Exit Code Collisions & Unexpected Side Effects on Read-Only Commands
- **Surfaces:** `CLI`
- **Location:** [commands/spec.rs:180,304-316,515,970-976,1058](file:///home/xlr8/code/rig/crates/rig-cli/src/commands/spec.rs#L304-L316), [error.rs:70-78](file:///home/xlr8/code/rig/crates/rig-cli/src/error.rs#L70-L78)
- **User Impact:** `rig apply` does not invoke interactive conflict resolution on `SpecConflict` (unlike `rig plan`); CLI lacks `rig plans` / `approve` / `reject` / `revisions` / `revert` for headless admins; `CliError` exit codes collide (`PlanHasChanges = 2`, `SpecConflict = 3`, `BudgetError = 4` collide with usage/auth/not-found); read-only `rig plan` (`180`) and `rig drift` (`515`) call `resolve_or_create_project_id` (`970-976`), silently creating server projects; conflict prompts print raw Rust `Some(String(...))` Debug output (`1058`).
- **Recommended Fix:** Wire interactive conflict resolution into `rig apply`, add `rig plans`/`approve`/`reject`/`revisions`, separate `CliError` exit codes (e.g. `10`/`11`/`12` or documented Terraform convention), look up projects read-only in `rig plan`/`rig drift`, and format conflict values cleanly.

---

## 5. Cross-Surface Parity Matrix (Web `Partial` Assessment)

### Explicit Web `Partial` Classification
- **Intentional Scope Boundaries (Browser Sandbox — No Local Filesystem):** Local directory linking, `2s` `rig.toml` file watching, offline `rig init` repo scanning, format-preserving local `rig pull` file patching, and local-vs-server 3-way file merging rightly belong to **CLI + Desktop (+ MCP)**.
- **Accidental Parity Gaps on Web (Server APIs Already Exist):**
  1. Web `rig.toml` tab is strictly read-only (`Copy` / `Download`) — lacks an in-browser edit → `POST /spec/plan` diff preview → `POST /spec/apply` workflow.
  2. Web lacks the **Host RAM Budget** visualization (`GET /api/v1/system/budget` already exists on Server & Desktop).
  3. Web `ProjectApprovalsTab` omits `c.old` old-value diffs and hides `budget`/`warnings`/`expires_at`.
  4. Web lacks live SSE invalidation (`spec.approval_needed` / `spec.applied`) and a global cross-project pending approvals badge.

| Capability | Server / API | CLI | MCP | Web (`Partial`) | Desktop | Gap Classification |
| --- | :---: | :---: | :---: | :---: | :---: | --- |
| **Framework detect (`rig init` / `/detect`)** | Yes (`POST /detect`) | Yes (`rig init`) | — | — | Yes (`detect_folder`) | Local FS boundary (**intentional**) |
| **Read rendered `rig.toml` & hash** | Yes | Yes (`pull`, `init --from`) | Yes (`rig_read_config`) | Yes (read-only Copy/Download) | Yes (Server + Local toggle) | Parity |
| **Edit / Plan / Apply `rig.toml`** | Yes *(DBs no-op — `P0-1`)* | Yes *(`apply` skips conflict UI)* | Yes (`rig_plan_config` / `rig_apply_config`) | **Missing** *(only Revert)* | Yes *(false Applied toast — `P1-3`)* | Web gap **accidental** |
| **Format-preserving local `patch_toml`** | Revision text | Yes (`pull`, `plan --fix`) | Yes (`rig_apply_config`) | N/A | Yes *(unguarded write — `P2-5`)* | Web absence **intentional** (local FS) |
| **3-Way Conflict Resolution** | Yes (`POST /spec/merge`) | Partial (`plan`/`pull`, raw Debug) | Partial (returns conflict JSON) | N/A | Yes *(no custom edit; `plan` misses 409)* | Web absence **intentional** (local FS) |
| **Host RAM Budget & Warnings** | Yes *(4× DB bug, `Infinity`)* | Yes (text summary) | Yes (in plan JSON) | **Missing** | Yes (visual bar; hidden on Approvals) | Web gap **accidental** |
| **Revisions Inspect & Revert** | Yes *(raw UUID author)* | **Missing** (`revisions`/`revert`) | — | Yes *(blind Revert toast)* | Yes *(blind Revert toast; masks errors)* | CLI gap **accidental** |
| **Drift Detection (Local / Remote / Runtime)** | Yes *(Debug strings; swallows errors)* | Yes (all 3) | Yes (`rig_check_drift`) | Partial *(Runtime only; clean error UI)* | Partial *(Runtime only; masks errors; clipped tab)* | Desktop missing `local_drift` **accidental** |
| **Approval Inbox (List / Approve / Reject)** | Yes *(empty `destructive_ops`; stale approve)* | **Missing** (`plans`/`approve`/`reject`) | N/A *(human-only)* | Yes *(Dev 403 bug; omits `c.old`)* | Yes *(no RBAC; masks offline as empty)* | MCP **intentional**; CLI gap **accidental** |
| **MCP Agent Config Policy (`allow`/`approval`/`deny`)** | Yes *(bypassable — `P0-3`)* | — | Partial *(`P0-3`)* | Yes *(missing `aria-pressed`)* | Yes *(missing `isAdmin` gate)* | Parity (security & RBAC bugs) |
| **Live SSE Freshness (`spec.*`)** | Yes (publishes events) | N/A | N/A | **Missing** | **Missing** (events ignored) | **Accidental** freshness gap |
| **Quadlet Export (`rig export quadlet`)** | — | Yes *(DB/volume/curl bugs)* | — | — | — | CLI-focused export |

---

## 6. Top 5 Fixes for Maximum UX Impact

1. **Close Core Spec Integrity & Security Gaps (`P0-1`, `P0-2`, `P0-3`)**: Reconcile `[databases.*]` in `apply_plan`, call `spec_service::record_mutation` across all 11 missing imperative mutation endpoints, and enforce `mcp_apply` server-side from token/principal class instead of trusting client-supplied `origin` (covering direct mutating MCP tools as well).
2. **Fix Approval Inbox Safety, RBAC & Atomic Apply (`P0-5`, `P1-1`, `P1-7`)**: Persist/hydrate `destructive_ops` and `rebuild_services` in `plan_from_row`, validate `approval_status = 'pending' AND expires_at > now()` in `decide_plan`, make approve+apply atomic while displaying `budget`/`warnings`/`errors`/`expires_at`, and enforce Admin RBAC on Web Approvals (`canDelete`), Desktop `TopologyView`/`ApprovalInbox`, and Desktop MCP Policy (`isAdmin`).
3. **Fix Desktop Sync, Conflict, Pending-Toast, Offline Errors & Narrow Tabs (`P1-3`, `P1-4`, `P1-5`, `P1-12`)**: Distinguish `pending_approval` from `applied` in `commands.rs` / `TopologyView` / Web `Revert` (stopping false green toasts and local file clobbers), route HTTP 409 `SpecConflict` from `plan_project_spec` into `ConflictResolverModal` with hash-matched base revision on fresh clones, render `ErrorState` + Retry in Desktop `ApprovalInbox`/`Revisions`/`Drift`, and wrap Desktop's Topology tabs in `overflow-x-auto`.
4. **Fix `rig-config` Diff, Validation, Merge & RAM Budget Math (`P0-4`, `P1-6`, `P1-9`, `P1-10`)**: Add `build_type`/`compose_path`/`compose_service` to `diff.rs`, rebuild triggers, and Desktop `types.ts`; flag unknown keys in `parse.rs`; fix delete-vs-modify field loss in `merge3`; and fix `budget.rs` (`1024 MiB` DB default, exclude stopped DBs, finite `overcommit_ratio`).
5. **Make Drift, Local Edits & Real-Time Freshness Trustworthy (`P1-2`, `P1-8`, `P1-11`)**: Wire `spec.approval_needed` / `spec.applied` SSE invalidation and actionable toasts in Desktop (and SSE/polling in Web), handle `local` service config edits without silently clearing `secrets_restart_needed`, format `ContainerState` cleanly instead of `Exited(Some(0))`, report runtime errors instead of returning `in_sync: true`, and add per-item Drift remediation actions.
