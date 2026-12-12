# Module M09 Audit Report — Environment Variables, Vault Secrets & `.env` Diffing

**Scope:** `crates/rig-server/src/routes/secrets.rs`, env endpoints in `crates/rig-server/src/routes/apps.rs`, `crates/rig-server/src/crypto.rs`, `crates/rig-server/src/spec_service.rs`, `crates/rig-server/src/deploy.rs`, `crates/rig-server/src/snapshot.rs`, `crates/rig-server/src/compose.rs`, `crates/rig-server/migrations/0001_init.sql` & `0017_source_deploys_and_spec.sql`, `crates/rig-client/src/seal.rs`, `crates/rig-client/src/lib.rs`, `crates/rig-config/src/secrets.rs`, `crates/rig-config/src/canonical.rs`, `crates/rig-cli/src/commands/env.rs`, `crates/rig-cli/src/ops/env.rs`, `crates/rig-cli/src/commands/spec.rs` (`secrets`), `crates/rig-cli/src/mcp/tools.rs` (`list_env`, `set_env`), `web/src/routes/_app/apps/$appId/environment.tsx`, `web/src/components/app/project-config-panels.tsx`, `web/src/routes/_app/projects/$projectId.tsx`, `web/src/api/schema.d.ts`, `web/src/api/queries.ts`, `apps/desktop/src-tauri/src/env_diff.rs`, `apps/desktop/src-tauri/src/commands.rs`, `apps/desktop/src/components/EnvDiffPanel.tsx`, `apps/desktop/src/components/SecretsPanel.tsx`, `apps/desktop/src/components/AppsView.tsx` (Env tab & restart banner), `apps/desktop/src/components/TopologyView.tsx`.  
**Mode:** Audit & report only (zero project source files modified; multi-agent execution via GPT-6.2 Sol High + Gemini 4 Hydrogen High, independently validated by Gemini 4 Neon High).

---

## 1. Summary Scorecard

| Dimension | Score (1–5) | Verdict |
| --- | :---: | --- |
| **Happy-Path Ergonomics** | **3.0 / 5** | App env CRUD, CLI `rig env` (`import`/`pull`/`diff`), CLI `rig secrets` masked prompts, and Desktop drag-and-drop `.env` diffing work cleanly; however, Web Project Vault CRUD is 100% broken (`HTTP 422`), `POST /spec/plan` fails immediately whenever an app has a secret env var (unbacked synthesized `vault:prod/*`), and Web lacks bulk `.env` import. |
| **Error, Empty & Recovery States** | **2.0 / 5** | Web `ErrorState` + Retry (`06-web-env-load-error-light.png`) and server validation messages are crisp, **but** Desktop `SecretsPanel` disguises failed fetches as `"No project vault secrets yet"`, Desktop inline secret edit risks overwriting secrets with `""` when reveal fails, Desktop drops `skipped_lines` silently, and Server Snapshots completely omit `project_secrets` (breaking disaster recovery). |
| **Cross-Surface Parity** | **2.5 / 5** | CLI is the only surface with full `.env` import, diff (incl. server-only keys), and export; Desktop has `.env` diff/paste but omits server-only rows and `.env` export; Web lacks bulk `.env` import and has a broken Vault UI; MCP intentionally omits reveal/vault tools (`list_env`/`set_env` only) but lacks secret-downgrade protection; secret defaults diverge (`true` on Web/CLI/MCP vs `false` on Desktop). |
| **Safety & Scope Boundaries** | **2.0 / 5** | Strong cryptographic primitives (`XChaCha20-Poly1305`, `0600` `master.key`, X25519 sealed-box, strict MCP `list_env` masking, audit-before-reveal) are undermined by severe leaks/gaps: `${`-containing secrets leak in plaintext via `rig.toml` to Viewers & MCP, `spec/apply` silently deletes console-only env vars, app `reveal_env` accepts non-interactive `developer` API tokens, Desktop ignores RBAC and leaks revealed secrets across Cancel/project/app switches, and Desktop `.env` diff preselects secret overwrites. |
| **Latency & Feedback** | **2.5 / 5** | Local Rust `.env` parsing/diffing and CRUD responses are snappy, **but** env/vault writes publish zero SSE events (leaving open Web/Desktop views stale), concurrent vault rotations suffer lost version increments, `secrets_restart_needed` is unreliable across server/Web/Desktop, and `rig-client` fetches `/api/v1/meta` uncached on every vault write. |
| **UI Layout, Copy & A11y** | **3.0 / 5** | Desktop (`1440×900`) and Web desktop Light/Dark views have clean hierarchy, monospace alignment, and clear `Secret` badges; **however**, mobile Web (`375px`) pushes row actions offscreen with no scroll cue, Vault rows display raw user UUIDs, Web types secrets into visible `<Textarea>`, Web Vault copy lacks `aria-label`, and Desktop diff has singular/plural grammar bugs and conflicting placeholders. |
| **Overall UX Heuristic Score** | **4.8 / 10** | **High-risk band** — solid cryptographic design and CLI/Desktop `.env` ergonomics, held back by **4 P0 blockers** (100% broken Web Vault, plaintext `${` secret leak to Viewers/MCP, missing `project_secrets` in server snapshots, and spec/env desync with silent deletion + unbacked `vault:prod/*` synthesis) and **12 P1** security, RBAC, and sync defects. |

---

## 2. Live Verification & Test Execution Log

| Check | Command / Action | Result |
| --- | --- | --- |
| Frontend typecheck & Desktop bundle | `pnpm --dir web exec tsc --noEmit` & `pnpm --dir apps/desktop build` (`tsc -b && vite build`) | **PASS** (exit `0` on both) |
| Server & workspace Rust unit/integration tests | `cargo test --locked -p rig-server env` (3/3), `rig-server crypto` (5/5), `rig-client` (6/6), `rig-config` unit + integration (13/13), `rig-cli env` (3/3), `rig-cli secrets` (3/3), `rig-desktop env_diff` (1/1) | **PASS** *(Note: `rig-server secrets` had 2 passed, 1 failed in unrelated preview `image_ref` check at `routes/spec.rs:495` due to concurrent M06 workspace edits)* |
| Live ephemeral `rig-server` (`127.0.0.1:17491` & `127.0.0.1:17492`) | Exercised REST app env (single, bulk, invalid/duplicate/257-row `422`, reveal), CLI (`rig env set/ls/get/rm/import/diff/pull`, `rig secrets ls/set/rm`), live `rig mcp` stdio JSON-RPC (`list_env`, `set_env`), `vault:` plan/deploy resolution, 8× concurrent vault rotations, snapshot export inspection, and full RBAC matrix (`viewer`/`developer`/`admin`/`owner` + `api` vs `device`/cookie) | **Executed** — reproduced all 4 P0 blockers, concurrent version lost updates (`5,4,3,3,3,2,2,3`), `${` plaintext leak to Viewer & MCP, silent `CONSOLE_ONLY` deletion on `spec/apply`, unbacked `vault:prod/*` plan failure, and `reveal_env` accepting `developer` API tokens |
| Verified Live RBAC Matrix | **App Env** (`list`/`set`/`bulk`/`reveal`/`delete`): Viewer `200/403/403/403/403`; Developer `200/200/200/200/204`; Admin/Owner `200/200/200/200/204`. **Project Vault** (`list`/`set`/`reveal`/`delete`): Viewer `200/403/403/403`; Developer `200/200/403/204`; Admin/Owner `200/200/200*/204` (`*` interactive required) | **Verified** against both live server and Axum extractors (`routes/apps.rs`, `routes/secrets.rs`) |
| Playwright visual layout & interaction audit | Headless Chromium across live Web (`1440×900` Light/Dark, `375×812` Mobile, Viewer RBAC, Vault 422, load error/retry) and compiled Desktop bundle (`1440×900` Light/Dark, `960×640` Narrow, Viewer RBAC, Diff preview, Vault error-as-empty, Project switch) | **Executed** — 27 screenshots captured under `./m09-shots/` (14 high-signal captures embedded below) |
| Ephemeral cleanup | Killed both ephemeral `rig-server` instances, closed Chromium, deleted `/tmp/rig-audit-m09-sol` & `/tmp/rig-audit-m09-hydro`, verified ports `17491`/`17492` closed | **PASS** (zero leftover audit processes or temp dirs) |

### Live Screenshots Captured

````carousel
![Web Add Variable Dialog 1440x900 Light — Secret toggle defaults ON, yet secret value renders in plaintext inside a visible Textarea](./m09-shots/02-web-env-add-light.png)
<!-- slide -->
![Web App Environment 1440x900 Light — crisp key/value layout, Secret badges, and next-deploy note, but no bulk .env import action](./m09-shots/05-web-env-populated-light.png)
<!-- slide -->
![Web App Environment 1440x900 Dark — strong warm-graphite dark contrast and readable masked values](./m09-shots/08-web-env-populated-dark.png)
<!-- slide -->
![Web App Environment Mobile 375x812 — row actions (Reveal/Copy/Edit/Delete) overflow completely offscreen to the right with no scroll cue](./m09-shots/09-web-env-mobile-light.png)
<!-- slide -->
![Web App Environment Mobile 375x812 Scrolled — scrolling right to reach row actions pushes the Key column offscreen](./m09-shots/25-web-env-mobile-row-actions-light.png)
<!-- slide -->
![Web App Environment Viewer RBAC 1440x900 Light — cleanly hides Add, Reveal, Edit, and Delete controls for Viewer](./m09-shots/10-web-env-viewer-light.png)
<!-- slide -->
![P0-1 Blocker: Web Project Vault 422 Failure — saving valid path web_fixture sends literal %7B*path%7D and fails with misleading path syntax error; also exposes raw UUID created_by](./m09-shots/24-web-vault-save-error-light.png)
<!-- slide -->
![P1-1: Desktop Inline Secret Edit 1440x900 Light — clicking Edit on SERVICE_TOKEN immediately auto-reveals plaintext inside an unmasked Input type="text"](./m09-shots/14-desktop-env-edit-revealed-light.png)
<!-- slide -->
![P1-1/P1-3/P1-4: Desktop .env Diff Preview Light — SERVICE_TOKEN stays revealed after Cancel; diff preselects SECRET overwrite and omits REMOTE_ONLY and skipped_lines](./m09-shots/15-desktop-diff-light.png)
<!-- slide -->
![Desktop .env Diff Preview 1440x900 Dark — clean dark contrast; same preselected secret overwrite and missing remote-only / skipped-line counts](./m09-shots/16-desktop-diff-dark.png)
<!-- slide -->
![P1-2: Desktop Env Viewer RBAC Gap — header hides Deploy for Viewer, yet EnvDiffPanel still exposes Add Variable, Reveal, Edit, and Delete](./m09-shots/20-desktop-env-viewer-light.png)
<!-- slide -->
![P1-2: Desktop Vault Viewer RBAC Gap — SecretsPanel offers Set Secret, Rotate, Reveal, and Delete to Viewer, failing with raw 403 Forbidden toast and displaying raw UUID created_by](./m09-shots/21-desktop-vault-viewer-light.png)
<!-- slide -->
![P1-9: Desktop Vault Error-as-Empty Dark — failed listProjectSecrets IPC renders "No project vault secrets yet" with no error message or Retry action](./m09-shots/23-desktop-vault-error-as-empty-dark.png)
<!-- slide -->
![P1-8: Desktop Vault Cross-Project Plaintext Leak — switching to M09 Project B displays Project A's revealed secret value beside Project B's v7 metadata](./m09-shots/27-desktop-vault-project-switch-light.png)
````

---

## 3. What's Working Well (Preserve These)

1. **Authenticated Encryption at Rest & Strict Key Hygiene**: `Vault` encrypts every app env var (both plaintext and secret classifications) and every project vault secret with `XChaCha20-Poly1305` and fresh 24-byte nonces ([crypto.rs:188-215](file:///home/xlr8/code/rig/crates/rig-server/src/crypto.rs#L188-L215)), wraps key material with `Zeroize`, and refuses to start if `master.key` has group/other permissions (`mode & 0o077 != 0`, [crypto.rs:70-80](file:///home/xlr8/code/rig/crates/rig-server/src/crypto.rs#L70-L80)).
2. **End-to-End X25519 Sealed-Box Transport for Vault Secrets**: Client-side ephemeral X25519 + XChaCha20-Poly1305 sealing ([seal.rs:23-68](file:///home/xlr8/code/rig/crates/rig-client/src/seal.rs#L23-L68)) matches server `Vault::unseal_box` ([crypto.rs:145-174](file:///home/xlr8/code/rig/crates/rig-server/src/crypto.rs#L145-L174)) byte-for-byte, keeping vault values opaque to TLS-terminating intermediaries whenever `/api/v1/meta` advertises the server public key.
3. **Strict MCP Secret Masking Boundary & Classifier**: `list_env` strictly omits secret values (`value: None` at [routes/apps.rs:2352-2356](file:///home/xlr8/code/rig/crates/rig-server/src/routes/apps.rs#L2352-L2356)), MCP intentionally exposes zero reveal or vault-read tools (guarded by unit test at [mcp/tools.rs:1757-1760](file:///home/xlr8/code/rig/crates/rig-cli/src/mcp/tools.rs#L1757-L1760)), and [rig-config/src/secrets.rs:8-136](file:///home/xlr8/code/rig/crates/rig-config/src/secrets.rs#L8-L136) catches suspicious keys, credential-bearing URLs, known token prefixes, high-entropy strings, and `vault:` refs in `NEXT_PUBLIC_*`/`VITE_*` build vars.
4. **Audit-Before-Reveal & Non-Argv CLI Vault Input**: Both `reveal_env` ([routes/apps.rs:2548-2550](file:///home/xlr8/code/rig/crates/rig-server/src/routes/apps.rs#L2548-L2550)) and `reveal_secret` ([routes/secrets.rs:268-269](file:///home/xlr8/code/rig/crates/rig-server/src/routes/secrets.rs#L268-L269)) commit an audit row *before* returning plaintext (live `GET /api/v1/audit` confirmed zero secret values logged). `rig secrets set` reads values only from stdin or a masked password prompt, never CLI argv ([commands/spec.rs:597-605](file:///home/xlr8/code/rig/crates/rig-cli/src/commands/spec.rs#L597-L605)), and `rig env set` supports `KEY=-` stdin reading ([ops/env.rs:29-39](file:///home/xlr8/code/rig/crates/rig-cli/src/ops/env.rs#L29-L39)).
5. **Atomic Bulk App Env Transactions & Clean Web RBAC/Error UX**: `apply_bulk_env` validates all keys, values, duplicates, and the `MAX_BULK_ENV = 256` cap before opening a single SQLite transaction ([routes/apps.rs:2370-2442](file:///home/xlr8/code/rig/crates/rig-server/src/routes/apps.rs#L2370-L2442)); Compose `.rig.env` is written `0600` and removed on teardown ([compose.rs:381-386](file:///home/xlr8/code/rig/crates/rig-server/src/compose.rs#L381-L386)); Web `AppEnvironment` and `ProjectSecretsTab` cleanly gate controls by role (`10-web-env-viewer-light.png`, `11-web-project-vault-viewer-light.png`) and render explicit `ErrorState` + Retry (`06-web-env-load-error-light.png`).
6. **Desktop Security Boundary**: All Tauri env and vault IPC commands ([commands.rs:2059-2141](file:///home/xlr8/code/rig/apps/desktop/src-tauri/src/commands.rs#L2059-L2141), [commands.rs:3020-3074](file:///home/xlr8/code/rig/apps/desktop/src-tauri/src/commands.rs#L3020-L3074)) route exclusively through `rig-client` in Rust with zero direct HTTP calls or bearer tokens in the webview.

---

## 4. Issues Found

### P0 — Blockers

#### P0-1. All Web Project Vault Write, Reveal, and Delete Actions Fail With `HTTP 422` (`{*path}` → `%7B*path%7D`)
- **Surfaces:** `Web`, `Server` (OpenAPI schema)
- **Location:** [project-config-panels.tsx:277,299,321](file:///home/xlr8/code/rig/web/src/components/app/project-config-panels.tsx#L277-L321), [schema.d.ts:1568,1585](file:///home/xlr8/code/rig/web/src/api/schema.d.ts#L1568-L1585), [routes/secrets.rs:115,220,245](file:///home/xlr8/code/rig/crates/rig-server/src/routes/secrets.rs#L115-L245)
- **Live Proof:** Screenshot `24-web-vault-save-error-light.png` + direct `openapi-fetch` verification — saving valid path `web_fixture`, revealing `audit_key`, and confirming deletion all transmit literal `/api/v1/projects/{id}/secrets/%7B*path%7D`. The server rejects `%7B*path%7D` with `HTTP 422: "Secret path must look like prod/stripe_key (letters, digits, _, -, ., /)"`. Because `utoipa` exports Axum 0.8's leading-star wildcard `{*path}`, `openapi-fetch`'s `defaultPathSerializer` (which only recognizes OpenAPI trailing-star `{path*}`) looks up `pathParams["*path"]`, skips substitution, and leaves `{*path}` unreplaced.
- **User Impact:** Web Dashboard operators cannot create, rotate, reveal, or delete **any** project vault secret, and the error toast misdirects them into thinking their valid secret path syntax is wrong.
- **Recommended Fix:** Configure a custom `pathSerializer` on Web's `openapi-fetch` client ([web/src/api/client.ts](file:///home/xlr8/code/rig/web/src/api/client.ts)) that recognizes `{*name}` wildcards and encodes each `/` segment individually (matching `rig-client`), or switch the OpenAPI path parameter representation so both simple (`audit_key`) and nested (`prod/stripe_key`) paths serialize cleanly. Add a browser E2E test covering Web Vault PUT, Reveal, and DELETE.

#### P0-2. `synthesize_spec_from_db` Leaks `is_secret = 1` Env Vars Containing `${` in Plaintext to `Viewer` and MCP `rig_read_config`
- **Surfaces:** `Server`, `CLI` (`rig pull` / `rig init --from`), `MCP` (`rig_read_config`), `Web`, `Desktop`
- **Location:** [spec_service.rs:212-221](file:///home/xlr8/code/rig/crates/rig-server/src/spec_service.rs#L212-L221), [routes/spec.rs:58-68](file:///home/xlr8/code/rig/crates/rig-server/src/routes/spec.rs#L58-L68), [mcp/tools.rs:1510-1542](file:///home/xlr8/code/rig/crates/rig-cli/src/mcp/tools.rs#L1510-L1542)
- **Live Proof:** Created an app with `WEBHOOK_SECRET="whsec_${leak_me_123}"` (`is_secret: true`). Calling `GET /api/v1/projects/{pid}/spec` as a **`viewer`** returned `WEBHOOK_SECRET = "whsec_${leak_me_123}"` verbatim in `source_text`, and MCP `rig_read_config` returned the plaintext value inside `canonical_spec.services.api.env`. The cause at [spec_service.rs:212](file:///home/xlr8/code/rig/crates/rig-server/src/spec_service.rs#L212) is `if is_sec != 0 && !plain.starts_with("vault:") && !plain.contains("${")` — any secret containing `${` (common in passwords, regexes, or tokens) falls straight through into `env.insert(k, plain)` and is persisted unencrypted in `spec_revisions`.
- **User Impact:** Direct privilege escalation and secret disclosure to read-only `Viewer` accounts and AI agents over MCP, plus unencrypted secret storage inside `spec_revisions`.
- **Recommended Fix:** Replace `!plain.contains("${")` with `rig_config::secrets::is_reference_value(&plain)` (matching only genuine `${services.*.url}` / `${databases.*.url}` / `vault:*` references) and never emit raw `is_secret = 1` values unless the entire string is a validated reference.

#### P0-3. Portable Server Snapshots Completely Omit `project_secrets`, Breaking `vault:`-Backed Apps on Restore
- **Surfaces:** `Server`, `CLI` (`rig snapshot`), `MCP` (`*_server_snapshot`), `Desktop` (`ServerSnapshotPanel`)
- **Location:** [snapshot.rs:51-68,444-575,977-1345](file:///home/xlr8/code/rig/crates/rig-server/src/snapshot.rs#L51-L68), [deploy.rs:1673-1686](file:///home/xlr8/code/rig/crates/rig-server/src/deploy.rs#L1673-L1686)
- **Live Proof:** Live `POST /api/v1/system/snapshot/export` tarball `manifest.json` contains strictly `['format_version', 'created_at', 'rig_version', 'org', 'media', 'projects', 'apps', 'databases', 'alert_channels', 'github_app']`. `project_secrets` is never queried, exported, inspected, or restored — and `replace` mode ([snapshot.rs:1016](file:///home/xlr8/code/rig/crates/rig-server/src/snapshot.rs#L1016)) CASCADE-deletes target vault secrets when deleting projects.
- **User Impact:** Silent disaster-recovery and migration data loss — restored apps retain `vault:prod/...` env pointers whose backing `project_secrets` rows are gone, failing deploy with ``env X references `vault:...` which does not exist`` and zero warning during `inspect_snapshot`.
- **Recommended Fix:** Add `SnapshotProjectSecret` (`project_slug`, `path`, decrypted `value`, `version`, `updated_at`) to `SnapshotManifest`, export decrypted rows from `project_secrets`, surface vault secret counts/conflicts in `inspect_snapshot`, and re-encrypt under the target server's `Vault` in `restore_snapshot` with a round-trip test.

#### P0-4. App Env CRUD & Declarative Spec Desync — Silent Env Deletion on `spec/apply` & Unbacked `vault:prod/*` Synthesis Breaking `spec/plan`
- **Surfaces:** `Server`, `CLI`, `MCP`, `Web`, `Desktop`
- **Location:** [routes/apps.rs:2370-2528](file:///home/xlr8/code/rig/crates/rig-server/src/routes/apps.rs#L2370-L2528), [spec_service.rs:212-221,676-700,702,1232-1267](file:///home/xlr8/code/rig/crates/rig-server/src/spec_service.rs#L1232-L1267)
- **Live Proof:**
  1. Adding `CONSOLE_ONLY` via `PUT /api/v1/apps/{id}/env` (or bulk/delete) never calls `spec_service::record_mutation`, leaving `spec_revisions` head unchanged. A subsequent `POST /spec/plan` adding `DECLARED_SETTING` shows zero mention of `CONSOLE_ONLY` in its diff, then `POST /spec/apply` ([spec_service.rs:1232-1247](file:///home/xlr8/code/rig/crates/rig-server/src/spec_service.rs#L1232-L1247)) silently deletes `CONSOLE_ONLY` from `env_vars`.
  2. Conversely, whenever `synthesize_spec_from_db` runs on an app with a post-bootstrap `is_secret = 1` env var (`PLAIN_SECRET`), [spec_service.rs:214-216](file:///home/xlr8/code/rig/crates/rig-server/src/spec_service.rs#L214-L216) fabricates `vault:prod/plain_secret` without creating a `project_secrets` row — causing `POST /spec/plan` on that exact synthesized `rig.toml` to fail immediately with `vault:prod/plain_secret referenced by api does not exist` ([spec_service.rs:677-700](file:///home/xlr8/code/rig/crates/rig-server/src/spec_service.rs#L677-L700)).
  3. In `apply_plan`, `let is_sec = i64::from(v.starts_with("vault:"))` ([spec_service.rs:1250](file:///home/xlr8/code/rig/crates/rig-server/src/spec_service.rs#L1250)) omits `.trim()`, storing leading-whitespace `" vault:..."` with `is_secret = 0` even though [deploy.rs:1673](file:///home/xlr8/code/rig/crates/rig-server/src/deploy.rs#L1673) resolves trimmed `vault:` references.
- **User Impact:** Routine `rig apply` operations silently delete live console/CLI env vars absent from the reviewed diff, while round-tripping `rig pull` → `rig plan` fails out of the box for any project with app-level secrets.
- **Recommended Fix:** Call `spec_service::record_mutation` on `set_env`, `apply_bulk_env`, and `delete_env` (and include live `env_vars` in the plan baseline so any removal is explicitly shown in the diff), stop synthesizing phantom `vault:prod/*` pointers that lack backing `project_secrets` rows (either promote atomically or track app-local secrets distinctly), and `.trim()` before checking `starts_with("vault:")` at [spec_service.rs:1250](file:///home/xlr8/code/rig/crates/rig-server/src/spec_service.rs#L1250).

---

### P1 — High UX & Security Friction

#### P1-1. Desktop Inline Secret Edit Auto-Reveals Plaintext, Leaks After Cancel/Save, and Risks Silent `""` Overwrite on Reveal Failure
- **Surfaces:** `Desktop`
- **Location:** [EnvDiffPanel.tsx:86-129,280-324](file:///home/xlr8/code/rig/apps/desktop/src/components/EnvDiffPanel.tsx#L86-L129)
- **Live Proof:** Screenshot `14-desktop-env-edit-revealed-light.png` & `15-desktop-diff-light.png` — clicking Edit on masked `SERVICE_TOKEN` calls `revealEnvVar`, stores plaintext in `revealed`, and renders an unmasked `<Input type="text">`. Clicking Cancel leaves `desktop-fixture-current` exposed in the table, and clicking Save writes the new secret into `revealed`. Worse, `setEditingKey(v.key)` and `setEditValue('')` execute *before* `await desktopApi.revealEnvVar(...)`; if reveal fails (403/network error), the `catch` block shows a toast but leaves the edit row open with `editValue === ""`, so clicking Save wipes the production secret to an empty string.
- **User Impact:** Shoulder-surfing disclosure during routine edits and accidental secret destruction on transient reveal errors.
- **Recommended Fix:** Match Web's replace-without-reveal pattern (open an empty masked `<PasswordInput>` with placeholder `"Enter new value to replace"`), never populate `revealed` on Edit/Save, and exit edit mode (`setEditingKey(null)`) if any explicit reveal fails.

#### P1-2. Desktop Env & Vault Panels Ignore User RBAC Roles (Expose Write, Reveal & Restart Actions to Viewers and Vault Reveal to Developers)
- **Surfaces:** `Desktop`
- **Location:** [AppsView.tsx:936-951,1589-1594](file:///home/xlr8/code/rig/apps/desktop/src/components/AppsView.tsx#L1589-L1594), [EnvDiffPanel.tsx:28-35](file:///home/xlr8/code/rig/apps/desktop/src/components/EnvDiffPanel.tsx#L28-L35), [TopologyView.tsx:1126](file:///home/xlr8/code/rig/apps/desktop/src/components/TopologyView.tsx#L1126), [SecretsPanel.tsx:17-20,84-213](file:///home/xlr8/code/rig/apps/desktop/src/components/SecretsPanel.tsx#L84-L213)
- **Live Proof:** Screenshots `20-desktop-env-viewer-light.png` & `21-desktop-vault-viewer-light.png` — while `AppsView` hides the top-right `Deploy` button for Viewers, `EnvDiffPanel` and `SecretsPanel` render Add Variable, Reveal, Edit, Delete, `.env` Import, Set Secret, Rotate, and Vault Delete unconditionally (producing raw `403 Forbidden` toasts), Developers see Vault Reveal (`Auth<Admin>`), and `AppsView.tsx:936-951` renders `"Restart Now"` to Viewers. *(Note: Web `ProjectSecretsTab` delete is correctly gated on `canEdit`/`Developer+`, matching `routes/secrets.rs:225` `Auth<Developer>`.)*
- **User Impact:** Dead-end `403` errors after typing values or confirming dialogs, breaking role-boundary parity with Web (`10-web-env-viewer-light.png`, `11-web-project-vault-viewer-light.png`).
- **Recommended Fix:** Pass `canEdit` (`developer+`) to `EnvDiffPanel`, `canEdit`/`canReveal` (`admin+`) to `SecretsPanel`, and gate `AppsView.tsx:943`'s `"Restart Now"` button on `canDeploy`.

#### P1-3. Desktop `.env` Diff Preselects Masked Secret Overwrites & Misclassifies Changed Secret-Looking Plaintext Keys
- **Surfaces:** `Desktop`
- **Location:** [EnvDiffPanel.tsx:175-177](file:///home/xlr8/code/rig/apps/desktop/src/components/EnvDiffPanel.tsx#L175-L177), [env_diff.rs:211-236](file:///home/xlr8/code/rig/apps/desktop/src-tauri/src/env_diff.rs#L211-L236)
- **Live Proof:** Screenshot `15-desktop-diff-light.png` — `SECRET SERVICE_TOKEN` is pre-checked by default (`Apply 3 changes`) even though Rig cannot compare its incoming value against the masked remote secret. Additionally, [env_diff.rs:221,232](file:///home/xlr8/code/rig/apps/desktop/src-tauri/src/env_diff.rs#L221-L232) hardcodes `incoming_is_secret: false` and exposes raw `incoming_preview` when updating an existing plaintext key, ignoring `entry.is_secret` (`looks_like_secret`).
- **User Impact:** One click on `Apply` can overwrite production credentials with local placeholder strings from `.env` / `.env.example`, or leave newly sensitive values stored as plaintext.
- **Recommended Fix:** Exclude `secret_overwrite` rows from initial `selectedKeys` (require explicit opt-in), honor `entry.is_secret` when updating existing plaintext keys, and add a per-row `Secret` toggle in the preview.

#### P1-4. Cross-Surface `.env` Parity Gaps — Web Lacks Bulk Import; Desktop Omits Server-Only Rows, `skipped_lines`, and `.env` Export
- **Surfaces:** `Web`, `Desktop`
- **Location:** [environment.tsx:97-102](file:///home/xlr8/code/rig/web/src/routes/_app/apps/$appId/environment.tsx#L97-L102), [routes/apps.rs:2495-2505](file:///home/xlr8/code/rig/crates/rig-server/src/routes/apps.rs#L2495-L2505), [env_diff.rs:47,178-247](file:///home/xlr8/code/rig/apps/desktop/src-tauri/src/env_diff.rs#L178-L247), [EnvDiffPanel.tsx:495-521](file:///home/xlr8/code/rig/apps/desktop/src/components/EnvDiffPanel.tsx#L495-L521)
- **Live Proof:** Web offers only single-variable `+ Add variable` (`05-web-env-populated-light.png`) despite `PUT /api/v1/apps/{id}/env/bulk` existing; Desktop `.env Diff Preview` (`15-desktop-diff-light.png`) omits `REMOTE_ONLY` server-only keys, drops `preview.skipped_lines` with zero UI notice, and provides no `.env` export/download (unlike CLI `rig env diff`/`pull`).
- **User Impact:** Web operators must enter dozens of env vars one by one; Desktop operators miss remote-only drift, never learn that malformed `.env` lines were skipped, and cannot export `.env` files.
- **Recommended Fix:** Add a Paste/Upload `.env` dialog with preview on Web backed by `/env/bulk`; render `server_only` rows, a `skipped_lines` warning badge, and an `Export .env` (masked by default) button in Desktop `EnvDiffPanel`.

#### P1-5. Vault Rotation Race Condition (Lost Version Updates) & Unreliable `referenced_by` / `needs_restart` Metadata
- **Surfaces:** `Server`, `CLI`, `Web`, `Desktop`
- **Location:** [routes/secrets.rs:70-75,148-195,215](file:///home/xlr8/code/rig/crates/rig-server/src/routes/secrets.rs#L148-L215)
- **Live Proof:** Launching 8 simultaneous rotations against a v1 vault secret returned `200` with versions `5, 4, 3, 3, 3, 2, 2, 3` (final version `5` instead of `9`) because `put_secret` reads `prev_ver` outside a transaction and upserts `excluded.version`. Meanwhile, both `list_secrets` (`:70-75`) and `put_secret` (`:178-195`) only scan `spec_revisions` head (returning `referenced_by: []` for apps wired directly via `env_vars`), while `put_secret` unconditionally returns `needs_restart: prev_ver.is_some()` (`:215`) even when 0 services reference the secret.
- **User Impact:** Non-monotonic version numbers under concurrency, false `"referencing services marked for restart"` feedback on unused secrets, and missed restart flags for apps referencing `vault:` via direct app env.
- **Recommended Fix:** Increment atomically via `ON CONFLICT DO UPDATE SET version = project_secrets.version + 1 RETURNING version`, union `extract_vault_refs` with live `env_vars` `vault:` references per project, and compute `needs_restart: marked_running_apps > 0`.

#### P1-6. App `reveal_env` Lacks `require_interactive` and `Admin` Security Parity Enforced on Vault `reveal_secret`
- **Surfaces:** `Server`, `CLI`, API Tokens
- **Location:** [routes/apps.rs:2534-2555](file:///home/xlr8/code/rig/crates/rig-server/src/routes/apps.rs#L2534-L2555) vs [routes/secrets.rs:248-253](file:///home/xlr8/code/rig/crates/rig-server/src/routes/secrets.rs#L248-L253)
- **Live Proof:** Live `POST /api/v1/projects/{pid}/secrets/reveal/...` rejected a headless `kind = 'api'` token with `403`, whereas `POST /api/v1/apps/{aid}/env/{key}/reveal` accepted a headless `developer` `kind = 'api'` token with `200` and returned plaintext.
- **User Impact:** Any compromised CI/automation `developer` API token can silently dump all app-level `env_vars` secrets in plaintext, undermining Rig's interactive-only secret reveal boundary.
- **Recommended Fix:** Require `auth.require_interactive(...)` on `reveal_env` (allowing browser sessions and paired Desktop/CLI `kind = 'device'` tokens while blocking non-interactive `kind = 'api'` tokens), and align minimum role policy (`Admin` or explicitly documented separation) with `reveal_secret`.

#### P1-7. External Env & Vault Mutations Leave Open Web and Desktop Views Stale (No SSE Events)
- **Surfaces:** `Server`, `Web`, `Desktop`
- **Location:** [routes/apps.rs:2370-2528](file:///home/xlr8/code/rig/crates/rig-server/src/routes/apps.rs#L2370-L2528), [routes/secrets.rs:119-242](file:///home/xlr8/code/rig/crates/rig-server/src/routes/secrets.rs#L119-L242), [queries.ts:97-101,139-143](file:///home/xlr8/code/rig/web/src/api/queries.ts#L97-L143), [SecretsPanel.tsx:31-34](file:///home/xlr8/code/rig/apps/desktop/src/components/SecretsPanel.tsx#L31-L34)
- **Live Proof:** Updating `PUBLIC_MODE` from a second client left an open Web tab showing the stale value until manual reload; env and vault handlers only call `auth.audit(...)`, never `state.events.publish(...)`, and Desktop's SSE listener does not invalidate env/vault queries.
- **User Impact:** Operators inspecting an open tab during CLI/MCP/teammate updates act on obsolete values and can overwrite concurrent changes.
- **Recommended Fix:** Publish `env.updated` and `secret.updated` events on `state.events` (carrying only IDs/keys/paths, never values) and invalidate env/secret caches (plus clear changed `revealed` entries) in Desktop and Web.

#### P1-8. Stale `revealed` Plaintext State Persists Across Project and App Switches on Desktop and Web
- **Surfaces:** `Desktop`, `Web`
- **Location:** [SecretsPanel.tsx:27](file:///home/xlr8/code/rig/apps/desktop/src/components/SecretsPanel.tsx#L27), [TopologyView.tsx:1126](file:///home/xlr8/code/rig/apps/desktop/src/components/TopologyView.tsx#L1126), [EnvDiffPanel.tsx:45](file:///home/xlr8/code/rig/apps/desktop/src/components/EnvDiffPanel.tsx#L45), [AppsView.tsx:1589-1594](file:///home/xlr8/code/rig/apps/desktop/src/components/AppsView.tsx#L1589-L1594), [environment.tsx:51-61](file:///home/xlr8/code/rig/web/src/routes/_app/apps/$appId/environment.tsx#L51-L61), [project-config-panels.tsx:263-271](file:///home/xlr8/code/rig/web/src/components/app/project-config-panels.tsx#L263-L271), [$projectId.tsx:269](file:///home/xlr8/code/rig/web/src/routes/_app/projects/$projectId.tsx#L269)
- **Live Proof:** Screenshot `27-desktop-vault-project-switch-light.png` — revealing `vault:audit_key` in Project A and switching to Project B immediately displays Project A's `desktop-vault-fixture` beside Project B's v7 metadata with zero reveal request in Project B. The same unkeyed/unreset `useState` map exists in Desktop `EnvDiffPanel` and Web `AppEnvironment` & `ProjectSecretsTab`.
- **User Impact:** Cross-project/cross-app secret misattribution — operators copy or debug with the wrong project's or app's credential.
- **Recommended Fix:** Key `SecretsPanel`, `EnvDiffPanel`, `ProjectSecretsTab`, and `AppEnvironment` by `${serverId}:${projectId}` / `${serverId}:${appId}` (and reset `revealed`, `editingKey`, and `preview` inside a `useEffect` on scope change, discarding in-flight reveals from prior scopes).

#### P1-9. Desktop Vault Disguises Fetch Errors as an Empty Vault (`"No project vault secrets yet"`)
- **Surfaces:** `Desktop`
- **Location:** [SecretsPanel.tsx:31-36,116-124](file:///home/xlr8/code/rig/apps/desktop/src/components/SecretsPanel.tsx#L116-L124)
- **Live Proof:** Screenshot `23-desktop-vault-error-as-empty-dark.png` — rejecting `listProjectSecrets` with `Fixture connection lost` causes `secretsQuery.data ?? []` to fall through to `secrets.length === 0`, rendering `"No project vault secrets yet"` with no error alert or Retry button.
- **User Impact:** Operators experiencing a transient connection/auth error believe their project vault was wiped and may attempt to recreate/overwrite production secrets.
- **Recommended Fix:** Check `secretsQuery.isError` before `secrets.length === 0` and render `<ErrorState error={secretsQuery.error} onRetry={() => void secretsQuery.refetch()} />`.

#### P1-10. `.env` Parsers Corrupt Quoted Values With Trailing `#` Comments & Break Multiline Quoted Values (PEM Keys)
- **Surfaces:** `CLI`, `Desktop`
- **Location:** [ops/env.rs:51-115](file:///home/xlr8/code/rig/crates/rig-cli/src/ops/env.rs#L51-L115), [env_diff.rs:85-158](file:///home/xlr8/code/rig/apps/desktop/src-tauri/src/env_diff.rs#L85-L158)
- **Live Proof:** Live `rig env import` and `rig env diff` confirmed `export QUOTED_WITH_COMMENT="secret_val" # trailing comment` kept literal surrounding quotes (`"secret_val"`) because `ends_with('"')` is false before `#` stripping, `FOO="a # b" # c` truncated at the interior ` #`, and line-by-line `.lines()` iteration broke multiline quoted values such as PEM private keys or JSON certs. *(Unquoted `FOO=abc # note` comment stripping is intentional standard dotenv behavior.)*
- **User Impact:** Importing real-world `.env` files silently corrupts secrets and triggers false diffs.
- **Recommended Fix:** Replace both duplicate line-by-line parsers with a single shared quote-aware character-stream `.env` parser in `rig-config` supporting multiline quoted values, `\\n` unescaping, and trailing `#` comments only outside quotes.

#### P1-11. `secrets_restart_needed` Lifecycle & Surface Gaps Across Static/SPA Deploys, Desktop, and Web
- **Surfaces:** `Server`, `Web`, `Desktop`
- **Location:** [deploy.rs:1326-1328](file:///home/xlr8/code/rig/crates/rig-server/src/deploy.rs#L1326-L1328), [routes/apps.rs:1534-1536,1790-1796](file:///home/xlr8/code/rig/crates/rig-server/src/routes/apps.rs#L1534-L1536), [AppsView.tsx:936-951](file:///home/xlr8/code/rig/apps/desktop/src/components/AppsView.tsx#L936-L951), [web/.../apps/$appId.tsx](file:///home/xlr8/code/rig/web/src/routes/_app/apps/$appId.tsx), [environment.tsx:97-101](file:///home/xlr8/code/rig/web/src/routes/_app/apps/$appId/environment.tsx#L97-L101)
- **Live Proof:** Static/SPA deploys ([deploy.rs:1326-1328](file:///home/xlr8/code/rig/crates/rig-server/src/deploy.rs#L1326-L1328)) and static start/rollback (`activate_existing_static_release`, [routes/apps.rs:1534-1536](file:///home/xlr8/code/rig/crates/rig-server/src/routes/apps.rs#L1534-L1536)) never clear `secrets_restart_needed = 0` (unlike container/compose deploys at `deploy.rs:1031,1517`). Desktop `AppsView.tsx:936-951` renders `"Restart Now"` even for stopped or Static/SPA apps (where `POST /restart` returns `HTTP 422` at `routes/apps.rs:1790-1796`). Meanwhile, Web `$appId.tsx` and `environment.tsx` never render `secrets_restart_needed` at all, and direct app env edits don't flag running apps as needing a redeploy.
- **User Impact:** Permanent un-dismissable restart banners on static apps, broken `422` `"Restart Now"` clicks on Desktop, and zero restart warning on Web after rotating a vault secret.
- **Recommended Fix:** Clear `secrets_restart_needed = 0` on static deploy/start/rollback, offer `Redeploy` instead of `Restart Now` for static/stopped apps in Desktop, render the `secrets_restart_needed` banner on Web `$appId.tsx` / `environment.tsx`, and track pending-redeploy state after direct app env edits on running apps.

#### P1-12. MCP `set_env` Allows Silent Overwrite & Downgrade of Existing Secrets to Plaintext (`is_secret: false`)
- **Surfaces:** `MCP`
- **Location:** [mcp/tools.rs:220-245,1119-1128](file:///home/xlr8/code/rig/crates/rig-cli/src/mcp/tools.rs#L220-L245), [routes/apps.rs:2461-2472](file:///home/xlr8/code/rig/crates/rig-server/src/routes/apps.rs#L2461-L2472)
- **Live Proof:** Live `rig mcp` `tools/call set_env` with `{"app": aid, "key": "PLAIN_SECRET", "value": "overwritten_by_mcp", "secret": false}` succeeded (`isError: false`), flipped `is_secret` from `1` to `0`, and made subsequent `list_env` return `"value": "overwritten_by_mcp"`. `set_env` also advertises `destructiveHint: false` (`write(..., false)`).
- **User Impact:** An AI agent can silently overwrite critical credentials (`DATABASE_URL`, API secrets) or downgrade `is_secret` to `false` without destructive-tool confirmation.
- **Recommended Fix:** Mark `set_env` `destructive: true` (or reject `is_secret: true -> false` downgrades via MCP and require explicit confirmation when overwriting existing secrets).

---

### P2 — Polish & Parity

#### P2-1. Mobile Web Environment Table (`375px`) Pushes Row Actions Completely Offscreen
- **Surfaces:** `Web`
- **Location:** [environment.tsx:119-195](file:///home/xlr8/code/rig/web/src/routes/_app/apps/$appId/environment.tsx#L119-L195)
- **Live Proof:** Screenshots `09-web-env-mobile-light.png` & `25-web-env-mobile-row-actions-light.png` — at `375×812`, the `480px` table inside a `343px` container places Reveal/Copy/Edit/Delete starting at `x=392` offscreen with no scroll cue; scrolling right hides the `Key` column.
- **Recommended Fix:** Render a stacked mobile row layout below `sm:` (Key + `Secret` badge + action menu on the top line, truncated monospace value underneath).

#### P2-2. Inconsistent Secret Defaults & Visible Plaintext Secret Typing Across Surfaces
- **Surfaces:** `Web`, `Desktop`, `CLI`, `MCP`
- **Location:** [environment.tsx:244,303-315](file:///home/xlr8/code/rig/web/src/routes/_app/apps/$appId/environment.tsx#L244-L315), [EnvDiffPanel.tsx:38,231](file:///home/xlr8/code/rig/apps/desktop/src/components/EnvDiffPanel.tsx#L38)
- **Live Proof:** Screenshot `02-web-env-add-light.png` & `13-desktop-env-light.png` — Web defaults `Secret = true` but renders a visible `<Textarea>`; Desktop defaults `Secret = false`; CLI and MCP default `Secret = true`.
- **Recommended Fix:** Standardize on `Secret = true` by default across all surfaces, use a masked `<PasswordInput>` (with explicit reveal/multiline toggle for PEM keys) on Web when `Secret` is enabled, and explain that the toggle controls visibility since all values are encrypted at rest.

#### P2-3. `rig-client` Silently Falls Back to Plaintext & Fetches Uncached `/api/v1/meta` While Desktop Always Claims `"sealed end-to-end"`
- **Surfaces:** `Client` (`rig-client`), `Desktop`, `CLI`
- **Location:** [rig-client/src/lib.rs:2154-2188](file:///home/xlr8/code/rig/crates/rig-client/src/lib.rs#L2154-L2188), [SecretsPanel.tsx:48,101](file:///home/xlr8/code/rig/apps/desktop/src/components/SecretsPanel.tsx#L48)
- **User Impact:** `.meta().await.ok()` silently swallows transient transport failures and downgrades vault uploads to plaintext while Desktop still toasts `"sealed end-to-end"`, plus adds an uncached round-trip per vault write.
- **Recommended Fix:** Cache `sealed_box_public_key` per `Client` (refresh on unseal failure), fail closed on transient `/api/v1/meta` errors rather than falling back silently, and report whether sealing actually occurred.

#### P2-4. Raw User UUIDs Displayed as `created_by` in Vault Secrets
- **Surfaces:** `Server`, `Web`, `Desktop`
- **Location:** [routes/secrets.rs:85,103,212](file:///home/xlr8/code/rig/crates/rig-server/src/routes/secrets.rs#L85-L103), [SecretsPanel.tsx:156](file:///home/xlr8/code/rig/apps/desktop/src/components/SecretsPanel.tsx#L156), [project-config-panels.tsx:418](file:///home/xlr8/code/rig/web/src/components/app/project-config-panels.tsx#L418)
- **Live Proof:** Screenshots `07`, `11`, `17`, `21`, `24`, `27` render `Updated 4m ago by 01a2633b-e568-73f5-84e4-0a1b0f45e79f`.
- **Recommended Fix:** `LEFT JOIN users u ON u.id = ps.created_by` in `list_secrets` (and return actor display name/email in `put_secret`) so UIs show human names instead of UUIDs.

#### P2-5. Vault Path Case-Sensitivity, Placeholder Drift & Minor UI/A11y/CLI Polish
- **Surfaces:** `Server`, `Web`, `Desktop`, `CLI`
- **Location:** [0017_source_deploys_and_spec.sql:44-52](file:///home/xlr8/code/rig/crates/rig-server/migrations/0017_source_deploys_and_spec.sql#L44-L52), [routes/secrets.rs:28-48](file:///home/xlr8/code/rig/crates/rig-server/src/routes/secrets.rs#L28-L48), [project-config-panels.tsx:351,423-433](file:///home/xlr8/code/rig/web/src/components/app/project-config-panels.tsx#L351), [SecretsPanel.tsx:94](file:///home/xlr8/code/rig/apps/desktop/src/components/SecretsPanel.tsx#L94), [EnvDiffPanel.tsx:226,514,541](file:///home/xlr8/code/rig/apps/desktop/src/components/EnvDiffPanel.tsx#L226), [commands/env.rs:27-84](file:///home/xlr8/code/rig/crates/rig-cli/src/commands/env.rs#L27-L84)
- **User Impact:**
  - Vault paths are case-sensitive (`prod/stripe_key` ≠ `PROD/STRIPE_KEY`), while UI placeholders show `STRIPE_SECRET_KEY` instead of the `prod/stripe_key` convention enforced in server errors and spec synthesis.
  - Web Vault revealed-secret copy button omits `aria-label` ([project-config-panels.tsx:423-433](file:///home/xlr8/code/rig/web/src/components/app/project-config-panels.tsx#L423-L433)).
  - Desktop diff grammar bugs: `"2 secret overwrite"` ([EnvDiffPanel.tsx:514](file:///home/xlr8/code/rig/apps/desktop/src/components/EnvDiffPanel.tsx#L514)) and `"Apply 1 changes"` ([EnvDiffPanel.tsx:541](file:///home/xlr8/code/rig/apps/desktop/src/components/EnvDiffPanel.tsx#L541)).
  - Desktop single-var input forces uppercase and permits leading digits ([EnvDiffPanel.tsx:226](file:///home/xlr8/code/rig/apps/desktop/src/components/EnvDiffPanel.tsx#L226)), diverging from server `validate_env_key` (`[A-Za-z_][A-Za-z0-9_]*`, [routes/apps.rs:149-163](file:///home/xlr8/code/rig/crates/rig-server/src/routes/apps.rs#L149-L163)).
  - CLI `rig env ls` and `rig env pull` infer the app from `rig.toml`, while `set`/`get`/`rm`/`import`/`diff` require an explicit positional `<APP>` argument.
- **Recommended Fix:** Align placeholders to `prod/stripe_key`, add `aria-label` on Web Vault copy, pluralize Desktop diff labels, align Desktop key validation with server regex, and support `rig.toml` app inference consistently across all `rig env` subcommands.

---

## 5. Cross-Surface Parity Matrix

| Capability | Server / API | CLI (`rig env` / `rig secrets`) | MCP (`rig mcp`) | Web Dashboard | Rig Desktop | Gap Classification |
| --- | --- | --- | --- | --- | --- | --- |
| **List app env (secrets masked)** | `GET /apps/{id}/env` (`Viewer`) | `rig env ls [app]` (infers `rig.toml`) | `list_env` (strictly masked) | Yes (clean RBAC) | Yes (RBAC missing for writes) | Accidental Desktop RBAC gap |
| **Add / edit single app env** | `PUT /apps/{id}/env` (`Developer`) | `rig env set <app> K=V` (`--plain`, `K=-`) | `set_env` (downgrade risk) | Yes (default Secret `true`, visible `<Textarea>`) | Yes (default Secret `false`, edit auto-reveals plaintext) | Accidental UX/safety drift |
| **Delete app env** | `DELETE /apps/{id}/env/{key}` (`Developer`) | `rig env rm <app> <key>` | Omitted | Yes (`AlertDialog`) | Yes (`ConfirmDialog`, shown to Viewer) | MCP omission **intentional**; Desktop RBAC **accidental** |
| **Reveal app secret (audited)** | `POST /apps/{id}/env/{key}/reveal` (`Developer`, missing `require_interactive`) | `rig env get <app> <key>` | Omitted | Yes (`Developer+`, stale across app switch) | Yes (shown to Viewer; auto-triggered on Edit) | MCP omission **intentional**; server/Desktop gaps **accidental** |
| **Bulk `.env` import** | `PUT /apps/{id}/env/bulk` (`replace` supported) | `rig env import <app> <file>` (`--replace`, `--plain`, `-`) | Omitted | **Missing** | Yes (drag/drop + paste, no `replace`, hides `skipped_lines`) | MCP **intentional**; Web/Desktop gaps **accidental** |
| **`.env` diff preview** | Client-computed over `list_env` | `rig env diff <app> <file>` (shows server-only + `--reveal`) | Omitted | **Missing** | Partial (omits server-only rows; preselects secret overwrites) | **Accidental** parity gap |
| **Export `.env` (`pull`)** | Via `GET /env` (+ optional reveal) | `rig env pull [app]` (`-f`, `--reveal`) | Omitted | **Missing** | **Missing** | **Accidental** parity gap |
| **Project Vault CRUD** | `GET`/`PUT`/`DELETE .../secrets/{*path}` (`Viewer`/`Developer`/`Developer`) | `rig secrets ls/set/rm` (X25519 sealed, stdin/prompt) | Omitted | **Broken (`P0-1`: 422 `{*path}`)** | Yes (RBAC missing, error shown as empty) | MCP **intentional**; Web/Desktop **accidental** |
| **Project Vault audited reveal** | `POST .../secrets/reveal/{*path}` (`Admin` + interactive) | Omitted | Omitted | **Broken (`P0-1`: 422 `{*path}`)** + stale across project switch | Yes (shown to Viewer/Developer + leaks across project switch) | CLI/MCP **intentional**; Web/Desktop **accidental** |
| **`secrets_restart_needed` banner** | `App.secrets_restart_needed` (not cleared on static deploy/rollback) | Printed on `rig secrets set` (unconditional `true` on rotate) | Returned in `get_app` JSON | **Missing** (never rendered) | Shown on all apps incl. stopped/static/Viewer | **Accidental** parity & lifecycle gap |
| **Live real-time sync (SSE)** | **Missing** (zero events published) | N/A | N/A | **Stale** | **Stale** | **Accidental** freshness gap |
| **Vault secrets in Server Snapshots** | **Missing** (`P0-3`) | **Missing** | **Missing** | N/A | **Missing** | **Accidental P0** disaster-recovery gap |

---

## 6. Top 5 Fixes for Maximum UX Impact

1. **Fix Web Project Vault `{*path}` Serialization (`P0-1`)**: Teach Web's `openapi-fetch` `pathSerializer` to handle `{*path}` wildcards with segment-wise encoding so Create, Rotate, Reveal, and Delete stop returning `HTTP 422` for every vault path.
2. **Eliminate Plaintext `${` Secret Leaks & Spec-vs-Env Desync (`P0-2`, `P0-4`)**: Guard `synthesize_spec_from_db` with `is_reference_value` (never persisting raw `is_secret = 1` values into `spec_revisions`), stop synthesizing phantom `vault:prod/*` refs without backing `project_secrets` rows, wire app env CRUD into `spec_service` (so `spec/apply` never silently deletes console-only vars), and `.trim()` vault checks in `apply_plan`.
3. **Include `project_secrets` in Portable Server Snapshots (`P0-3`)**: Export decrypted vault secrets, show counts/conflicts in `inspect_snapshot`, and re-encrypt under the target server's `Vault` during `restore_snapshot` so `vault:`-backed apps survive server migration.
4. **Harden Desktop/Web Secret Handling, RBAC & Reveal Parity (`P1-1`, `P1-2`, `P1-3`, `P1-6`, `P1-8`, `P1-9`)**: Replace Desktop's auto-reveal inline secret edit with replace-without-reveal (closing edit mode on reveal error); wire `canEdit`/`canReveal`/`canDeploy` into Desktop `EnvDiffPanel`, `SecretsPanel`, and `AppsView`; key/reset `revealed` state on scope change across Desktop and Web; uncheck `secret_overwrite` by default in `.env` diff; render `secretsQuery.isError` in `SecretsPanel`; and enforce `require_interactive` on `reveal_env`.
5. **Fix Vault Atomicity, Restart Lifecycle, SSE Freshness & `.env` Parsing (`P1-5`, `P1-7`, `P1-10`, `P1-11`, `P1-12`, `P1-4`)**: Make vault version increments atomic in SQLite, union `env_vars` `vault:` refs into `referenced_by`/`needs_restart`, clear `secrets_restart_needed` on static deploys/rollbacks and surface it on Web, emit `env.updated`/`secret.updated` SSE events, unify CLI/Desktop on a shared multiline + trailing-comment-safe `.env` parser, guard MCP `set_env` against secret downgrades, and add Web bulk `.env` import.
