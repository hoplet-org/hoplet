# Module M06 Audit Report — GitHub Integration, Auto-Deploy & PR Previews

**Scope:** `crates/rig-server/src/{github,previews,watch,deploy,proxy,access,events,routes/github,routes/previews,routes/apps,routes/hooks}.rs`, `crates/rig-server/migrations/{0011_github,0015_local_and_adopt,0017_source_deploys_and_spec}.sql`, `crates/rig-api/src/{lib,spec}.rs`, `crates/rig-client/src/lib.rs`, `crates/rig-cli/src/commands/{github,spec,deploy,up,apps}.rs`, `crates/rig-cli/src/mcp/tools.rs`, `scripts/github-mock.py`, `web/src/routes/_app/settings/github/{index,callback}.tsx`, `web/src/routes/_app/apps/$appId/{previews,deployments,settings}.tsx`, `web/src/routes/_app/index.tsx`, `web/src/components/app/new-app-dialog.tsx`, `apps/desktop/src-tauri/src/{github_oauth,commands,local_git}.rs`, `apps/desktop/src/components/{GithubConnectPanel,PreviewsPanel,SettingsView,DeployModal,AppsView}.tsx`, `packages/ui/src/components/banner.tsx`.  
**Mode:** Audit & report only (zero project files modified).

> **Note on module map paths:** `docs/audit/platform-audit-modules.md` lists `watch.rs` as the GitHub polling fallback and `crates/rig-cli/src/commands/previews.rs` for CLI previews. In the current codebase, `watch.rs` is the container crash/OOM watcher, while GitHub branch polling lives in `crates/rig-server/src/github.rs` (`poller`, `poll_once`, `remote_head`) and `rig previews` lives inside `crates/rig-cli/src/commands/spec.rs`. Both actual implementations were audited in full.

---

## 1. Summary Scorecard

| Dimension | Score (1–5) | Verdict |
| --- | :---: | --- |
| **Happy-Path Ergonomics** | **3.0 / 5** | GitHub App manifest connect (both Web redirect and Desktop loopback OAuth), repo combobox search, and manual branch/local preview creation work smoothly. However, automatic PR preview creation/cleanup from GitHub webhooks does not exist at all (`previews.auto` and `pr_number` are dead fields), and newly created previews immediately return `status: "idle"` with no URL or hint explaining `[previews].domain`. |
| **Error, Empty & Recovery States** | **2.5 / 5** | Web `/apps/$appId/previews` renders a Git branch form on `local` apps that guarantees a 422 failure; `poll_once` can infinitely redeploy an app whose first deploy failed before recording `commit_sha`; `installed_repos` fails with 503 if any single installation errors; Desktop `SettingsView` triggers a 403 error banner for Viewers on the GitHub tab; `/settings/github/callback` wraps an `<ErrorState>` card inside a `<Panel>` with generic `"This did not load"` copy. |
| **Cross-Surface Parity** | **2.5 / 5** | Desktop supports inspecting preview logs, filtering/refreshing installed repos, and handling local-app previews cleanly; Web lacks preview Logs/Redeploy links, repo search/refresh/count, and local-app detection. CLI lacks `--branch` on `rig deploy --preview`, leaks preview apps in `rig apps ls`, and fails `rig previews open` on unsanitized names. MCP has zero GitHub discovery or Preview tools. |
| **Safety & Scope Boundaries** | **3.0 / 5** | Strong core security: vault-encrypted App keys/webhook secret, short-lived in-memory installation tokens injected via `GIT_CONFIG_*` (never logged or passed in argv), strict HMAC-SHA256 webhook verification, loopback-only `redirect_url` & `/api/v1/internal/tls/ask`, and `auth.require_interactive` blocking API tokens. Undermined by missing RBAC guards in Desktop (`SettingsView` GitHub tab & `PreviewsPanel` expose Connect/Disconnect/Create/Delete to Viewers/Developers) and Web placing `Disconnect` directly beside `Install on repositories` instead of a Danger zone. |
| **Latency & Feedback** | **3.0 / 5** | `refetchOnWindowFocus` in Web's repo picker and instant `auto_deploy` switch on Web are crisp. However, `create_or_update_preview` never sets `apps.status = 'deploying'`, neither GitHub nor Previews emits SSE events, neither Web nor Desktop polls preview status during deploys, and `/branches` 503s stall the branch field on a blank skeleton across retries. |
| **UI Layout, Copy & A11y** | **2.0 / 5** | Severe mobile layout breakage on Web `/settings/github` connected view (`scrollWidth: 576 > 375`, +201px overflow) where a raw `<div>` inside `<Banner>` crushes `"Private network fallback"` into a **1-character-wide vertical text column** over 1,500px tall. Ephemeral preview apps also pollute Web Overview (`/`), and Web's delete-preview dialog omits `variant="destructive"`. |
| **Overall UX Heuristic Score** | **4.5 / 10** | **Band 3–5** — solid GitHub App manifest & token-hygiene foundation, but 4 P0 blockers (unimplemented PR webhook lifecycle despite `previews.auto` schema, severe mobile banner layout collapse, Desktop Viewer/Developer RBAC leaks, and poller infinite-retry loop) plus 11 P1 defects create major usability and parity breaks. |

---

## 2. Live Verification & Test Execution Log

| Check | Command / Action | Result |
| --- | --- | --- |
| Server M06 unit & integration tests | `cargo test -p rig-server github` (6), `cargo test -p rig-server preview` (1), `cargo test -p rig-server watch` (6) | **PASS** (13/13 passed) |
| Desktop frontend build & Rust core tests | `pnpm --dir apps/desktop build` + `cargo test -p rig-desktop` (16, incl. `github_oauth` & `parse_github_owner_repo`) | **PASS** (16/16 passed; Vite bundle built in 841ms) |
| CLI & MCP workspace tests | `cargo test -p rig-cli` (30 unit + 16 integration tests) | **PASS** (46/46 passed) |
| Live ephemeral `rig-server` (`127.0.0.1:17660`, `--mode full --poll-interval 15 --allow-private-git`) + `scripts/github-mock.py` (`17661`/`17662`) | Setup owner + Developer/Viewer tokens + paired device token; manifest auth matrix (`api` 403, `device` 200, non-loopback 422, `-bad` org 422); manifest complete; `rig github status/repos/branches`; `push` & `pull_request` webhooks; previews without/with `[previews].domain`; `tls/ask`; `rig previews ls/open`; `rig apps ls`; `rig mcp` `tools/list` | **Executed** — reproduced 10 live API/CLI/webhook/preview bugs |
| Playwright visual layout inspection (`1440×900` Light/Dark + `375×812` Mobile) | `/settings/github` (connected + disconnected + invalid org), `/settings/github/callback` (error), New App GitHub picker, `/apps/$id/previews` (Git + Local app error), `/` Overview | **Executed** — reproduced severe mobile layout collapse (`576px` overflow on `375px`), local-app 422 form, and Overview preview pollution |
| Ephemeral cleanup | Cancelled background `rig-server` + `github-mock.py` daemon and removed all `/tmp/rig-m06-audit` temp files | **PASS** (verified zero lingering processes) |

### Live Screenshots Captured

````carousel
![GitHub Connected Desktop 1440x900 Light — Banner splits InputCopy into side column with awkward vertical gap; Disconnect sits inline beside Install; Repos panel lacks Refresh/Filter/Count](./m06-shots/01-github-connected-desktop-1440.png)
<!-- slide -->
![GitHub Connected Desktop 1440x900 Dark — dark-mode contrast is clean, but the same split-Banner gap and inline Disconnect action persist](./m06-shots/02-github-connected-dark.png)
<!-- slide -->
![GitHub Connected Mobile 375x812 — SEVERE LAYOUT BREAKAGE: raw div inside Banner crushes title and description into a 1-character-wide vertical text column while InputCopy overflows +201px horizontally (scrollWidth=576)](./m06-shots/03-github-connected-mobile-375.png)
<!-- slide -->
![New App Dialog GitHub Picker 1440x900 — Repo combobox & Deploy on push checkbox work cleanly, while missing /branches endpoint in github-mock.py leaves Branch stuck on blank skeleton during 503 retries](./m06-shots/04-new-app-github-picker-1440.png)
<!-- slide -->
![App Previews Desktop 1440x900 — pr-101 shows URL while pr-42/pr-99-checkout show no URL or explanation of [previews].domain; rows lack git branch, Logs link, and Redeploy button](./m06-shots/05-app-previews-desktop-1440.png)
<!-- slide -->
![App Previews Mobile 375x812 — zero horizontal overflow, but long URL on pr-101 forces Delete icon onto a left-aligned new line while other rows keep it right-aligned](./m06-shots/06-app-previews-mobile-375.png)
<!-- slide -->
![Local App Previews Error 1440x900 — Web renders the Git branch Create Preview form for a local-upload app, causing a guaranteed 422 error toast on submit](./m06-shots/07-local-app-previews-error.png)
<!-- slide -->
![Web Overview Preview Leak 1440x900 — Ephemeral previews (web-app--pr-42, web-app--pr-101, web-app--pr-99-checkout, redis-proxy--img-test) pollute primary Overview list and inflate app count to 0/7](./m06-shots/08-overview-preview-leak.png)
<!-- slide -->
![GitHub Disconnected Desktop 1440x900 — clean 3-step onboarding strip and single CTA, though Private network fallback banner appears before any GitHub App is connected](./m06-shots/09-github-disconnected-desktop-1440.png)
<!-- slide -->
![GitHub Invalid Org Validation 1440x900 — submitting "-bad" emits only a bottom-right floating toast with no inline field error on #gh-org](./m06-shots/10-github-disconnected-invalid-org.png)
<!-- slide -->
![GitHub Callback Error 1440x900 — dashed ErrorState card nested inside Panel with generic "This did not load" heading and secondary recovery button outside the error box](./m06-shots/11-github-callback-error.png)
````

---

## 3. What's Working Well (Preserve These)

1. **Zero-Leak GitHub Credential & Token Hygiene**: [github.rs:5-8](file:///home/xlr8/code/rig/crates/rig-server/src/github.rs#L5-L8) and [github.rs:250-265](file:///home/xlr8/code/rig/crates/rig-server/src/github.rs#L250-L265) vault-encrypt `private_key`, `webhook_secret`, and `client_secret` in SQLite, mint short-lived repository-scoped read-only installation tokens (`50m` memory cache), and pass them exclusively via `GIT_CONFIG_*` environment variables (`http.<github_web>/.extraheader`) so tokens never touch argv, `.git/config`, or build logs.
2. **Hardened Webhook, State & TLS-Ask Boundaries**: [routes/github.rs:369-389](file:///home/xlr8/code/rig/crates/rig-server/src/routes/github.rs#L369-L389) enforces constant-time HMAC-SHA256 (`verify_hmac`, refusing plain `X-Gitlab-Token`), returns uniform `401` for unknown orgs vs. bad signatures, and deduplicates `X-GitHub-Delivery` IDs in SQLite with 7-day pruning ([github.rs:559-572](file:///home/xlr8/code/rig/crates/rig-server/src/github.rs#L559-L572)). [github.rs:386-416](file:///home/xlr8/code/rig/crates/rig-server/src/github.rs#L386-L416) bounds pending manifest states to 64 single-use user+org-bound entries with 10-minute TTL. [routes/previews.rs:112-124](file:///home/xlr8/code/rig/crates/rig-server/src/routes/previews.rs#L112-L124) restricts Caddy's `/api/v1/internal/tls/ask` gate strictly to direct loopback peers.
3. **Interactive Auth Parity for Rig Desktop Loopback OAuth**: [routes/github.rs:104-119](file:///home/xlr8/code/rig/crates/rig-server/src/routes/github.rs#L104-L119), [routes/github.rs:178](file:///home/xlr8/code/rig/crates/rig-server/src/routes/github.rs#L178), and [github_oauth.rs:50-150](file:///home/xlr8/code/rig/apps/desktop/src-tauri/src/github_oauth.rs#L50-L150) let paired Desktop devices complete the full GitHub App manifest flow cleanly via an ephemeral `127.0.0.1:<port>` listener (with cancellation, timeout, HTML escaping, and an immediate post-connect `"Choose Repositories on GitHub"` link) while blocking non-interactive `kind = 'api'` tokens (`403`, confirmed live) and rejecting non-loopback `redirect_url`s (`422`, confirmed live).
4. **Thoughtful Legacy-Server Fallback in Desktop `GithubConnectPanel`**: [GithubConnectPanel.tsx:19-21](file:///home/xlr8/code/rig/apps/desktop/src/components/GithubConnectPanel.tsx#L19-L21) and [GithubConnectPanel.tsx:95-115](file:///home/xlr8/code/rig/apps/desktop/src/components/GithubConnectPanel.tsx#L95-L115) detect older `rig-server` builds that reject device tokens for GitHub connect and offer an actionable `"Open Web Dashboard"` CTA.
5. **Clean Preview Inspection & Isolation on Desktop**: [AppsView.tsx:630-738](file:///home/xlr8/code/rig/apps/desktop/src/components/AppsView.tsx#L630-L738) and [PreviewsPanel.tsx:71-92](file:///home/xlr8/code/rig/apps/desktop/src/components/PreviewsPanel.tsx#L71-L92) distinguish local vs. Git apps, hide preview apps from primary app lists (`OverviewView.tsx:81`, `AppsView.tsx:2662`, `CommandPalette.tsx:225`), and let users jump into a preview's deployments/logs with a `"Preview of <parent>"` badge and back-button returning straight to the parent's Previews tab.
6. **Future-Aware Expiry Formatting**: Both [web/src/lib/format.ts:70-73](file:///home/xlr8/code/rig/web/src/lib/format.ts#L70-L73) (`Intl.RelativeTimeFormat`) and [apps/desktop/src/lib/format.ts:42-51](file:///home/xlr8/code/rig/apps/desktop/src/lib/format.ts#L42-L51) render future `preview_expires_at` timestamps cleanly (`"Expires in 7 days"` / `"Expires in 7d"`).

---

## 4. Issues Found

### P0 — Blockers

#### P0-1. Automatic PR Previews & PR-Close Cleanup Are Unimplemented Despite Schema (`previews.auto`, `pr_number`) and Webhook Plumbing
- **Surfaces:** Server API (`github` webhook + `previews`), Config (`rig.toml`)
- **Location:** [routes/github.rs:215-217](file:///home/xlr8/code/rig/crates/rig-server/src/routes/github.rs#L215-L217), [routes/github.rs:390-392](file:///home/xlr8/code/rig/crates/rig-server/src/routes/github.rs#L390-L392), [rig-api/src/spec.rs:839](file:///home/xlr8/code/rig/crates/rig-api/src/spec.rs#L839), [rig-config/src/diff.rs:180](file:///home/xlr8/code/rig/crates/rig-config/src/diff.rs#L180), [previews.rs:123-382](file:///home/xlr8/code/rig/crates/rig-server/src/previews.rs#L123-L382)
- **Live Proof:** Applied `rig.toml` with `[previews] domain = "preview.acme.test" auto = true` (`revision: 4`), then sent signed `x-github-event: pull_request` (`action: "opened"` and `action: "closed"`) to `POST /api/v1/hooks/github/{org_id}`. Both returned `HTTP 200 {"deployment_ids":[],"skipped":"not a push event"}`. Grep across `crates/rig-server/` confirms neither `previews.auto` nor `CreatePreviewRequest.pr_number` is read anywhere in the server.
- **User Impact:** Users who configure `[previews] auto = true` in `rig.toml` (which `rig plan` accepts and applies cleanly) expect GitHub pull requests to automatically spin up preview environments on open/synchronize and tear them down when closed/merged. Instead, GitHub Apps created by Rig only subscribe to `default_events: ["push"]`, `push_hook` discards all `pull_request` events, and previews only ever happen manually via CLI/UI or expire after the 7-day TTL.
- **Recommended Fix:**
  1. Add `"pull_request"` to `default_events` in `routes/github.rs:216` (with `"pull_requests": "read"` if needed, or webhook-only PR metadata).
  2. Handle `x-github-event: pull_request` in `push_hook` for matching apps whose project spec has `previews.auto == true`: on `opened`/`reopened`/`synchronize`, call `previews::create_or_update_preview` with `preview_name: format!("pr-{number}")` and `git_branch: head.ref` (skipping untrusted fork PRs unless explicitly opted in); on `closed`, call `previews::delete_preview`.
  3. Surface a clear UI indicator on Apps → Previews showing whether automatic PR previews are enabled (`[previews] auto = true`) and whether the connected GitHub App has the `pull_request` webhook event enabled.

#### P0-2. Severe Mobile Layout Collapse (+201px Horizontal Overflow & 1-Character Vertical Text Column) on Web `/settings/github`
- **Surfaces:** Web Dashboard (`settings/github/index.tsx` + `@rig/ui` `Banner`)
- **Location:** [web/src/routes/_app/settings/github/index.tsx:235-251](file:///home/xlr8/code/rig/web/src/routes/_app/settings/github/index.tsx#L235-L251), [packages/ui/src/components/banner.tsx:48-50](file:///home/xlr8/code/rig/packages/ui/src/components/banner.tsx#L48-L50)
- **Live Proof:** Screenshot `03-github-connected-mobile-375.png` (`innerW=375`, `scrollW=576`, `overflowX=true`) and `01-github-connected-desktop-1440.png` / `02-github-connected-dark.png`.
- **User Impact:** Placing `<div className="mt-2.5 max-w-lg"><InputCopy ... /></div>` as a **direct child** of `<Banner>` instead of inside `<BannerDescription>` causes CSS Grid to assign the raw `<div>` to a separate side column next to `<BannerTitle>`. On desktop (`1440px`), this creates a large dead gap between the title and description; on mobile (`375px`), `InputCopy` refuses to shrink and crushes `"Private network fallback"` and its description into a **1-character-wide vertical ribbon stretching >1,500px tall** while overflowing 201px off-screen.
- **Recommended Fix:** Move the `InputCopy` block inside `<BannerDescription>` (with `w-full min-w-0 max-w-lg`) — matching Desktop `SettingsView.tsx:1032-1041` — and add a concise label (`Webhook URL`) above `InputCopy`. Also check `@rig/ui/banner` so unexpected children never collapse the text track below `minmax(0, 1fr)`.

#### P0-3. Missing Role/RBAC Guards in Desktop GitHub Settings & Previews Expose Destructive/Admin Actions and Trigger 403 Errors for Viewers & Developers
- **Surfaces:** Rig Desktop (`SettingsView.tsx`, `PreviewsPanel.tsx`)
- **Location:** [SettingsView.tsx:236-240](file:///home/xlr8/code/rig/apps/desktop/src/components/SettingsView.tsx#L236-L240), [SettingsView.tsx:872-1089](file:///home/xlr8/code/rig/apps/desktop/src/components/SettingsView.tsx#L872-L1089), [PreviewsPanel.tsx:24-255](file:///home/xlr8/code/rig/apps/desktop/src/components/PreviewsPanel.tsx#L24-L255), [AppsView.tsx:1918-1932](file:///home/xlr8/code/rig/apps/desktop/src/components/AppsView.tsx#L1918-L1932)
- **Live Proof:** Live API RBAC checks confirmed `Viewer GET /api/v1/github/repos` returns `403 {"error":{"code":"forbidden","message":"your role does not allow this action"}}` and `Viewer POST /api/v1/apps/{id}/previews` returns `403`. Yet in Desktop:
  1. `SettingsView.tsx:239` unconditionally runs `listGithubRepos` when `tab === 'github' && Boolean(ghApp)` without checking role — every Viewer opening Settings → GitHub hits a red 403 error banner.
  2. `SettingsView.tsx:874-888` and `1045-1089` render `GithubConnectPanel` and the red **`Disconnect GitHub App`** danger panel without checking `isAdmin` — Viewers and Developers can click Connect/Disconnect only to fail with 403.
  3. `PreviewsPanel.tsx` receives no `canDeploy` prop at all — Viewers see the `Create preview` form, `Wake` button, and red `Trash2` delete buttons, every one of which fails with 403 on click.
- **Recommended Fix:** Gate `githubReposQuery` on `myRole !== 'viewer'`, gate `GithubConnectPanel`, `Install on Repositories`, and `Disconnect GitHub App` on `isAdmin` (showing a clean read-only status summary for Developers/Viewers), and pass `canDeploy` into `PreviewsPanel` to hide Create/Wake/Delete controls for Viewers (matching Web `previews.tsx:38,106,183,195`).

#### P0-4. Branch Poller Enters an Infinite Redeploy Loop When a Deployment Fails Before Recording `commit_sha`
- **Surfaces:** Server (`github::poller`)
- **Location:** [github.rs:597-634](file:///home/xlr8/code/rig/crates/rig-server/src/github.rs#L597-L634), [github.rs:462-481](file:///home/xlr8/code/rig/crates/rig-server/src/github.rs#L462-L481), [deploy.rs:2053-2071](file:///home/xlr8/code/rig/crates/rig-server/src/deploy.rs#L2053-L2071)
- **User Impact:** `deploy.rs:2065` writes `deployments.commit_sha` only *after* `git clone` and `verify_no_symlinks` succeed. If an auto-deploy app's latest deployment fails during clone (e.g., transient network failure, symlink check error, or cancelled mid-clone), `commit_sha` stays `NULL`. On every subsequent `poll_interval` tick (default 60s), `poll_once` fetches `remote_head` (which succeeds if the branch exists) and compares `last.as_deref().is_some_and(|l| l.eq_ignore_ascii_case(&head))` — which evaluates to `false` when `last` is `None`. `deploy_commit` also skips deduplication when `last_sha` is `None` (`github.rs:473`), so Rig **infinitely queues a new failing deployment every 60 seconds**, burning CPU/bandwidth, filling deployment history, and firing `deploy_failed` alerts every minute.
- **Recommended Fix:** Pass the polled/webhook target `sha` into `NewDeployment` (or store `target_sha` / `commit_sha` at enqueue time in `deploy_commit`) so failed or cancelled attempts for the same commit are deduplicated and never re-triggered on subsequent poll ticks.

---

### P1 — High UX Friction & Layout Defects

#### P1-1. Web `/apps/$appId/previews` Ignores `source_kind === 'local'` and Renders a Broken Git Form That Always Fails with 422
- **Surfaces:** Web Dashboard
- **Location:** [web/src/routes/_app/apps/$appId/previews.tsx:34-136](file:///home/xlr8/code/rig/web/src/routes/_app/apps/$appId/previews.tsx#L34-L136) vs. [apps/desktop/src/components/PreviewsPanel.tsx:71-92](file:///home/xlr8/code/rig/apps/desktop/src/components/PreviewsPanel.tsx#L71-L92)
- **Live Proof:** Screenshot `07-local-app-previews-error.png` — on `local-api` (`source_kind: "local"`), Web displays `"New preview environment"` with `"Preview name"` + `"Git branch (optional)"` inputs. Submitting `"local-bug"` returns `422` toast: `"Local apps require a local build or source upload to deploy a preview"`.
- **User Impact:** Users with `rig up` local apps see an inviting form on Web that is guaranteed to fail on every submit, instead of instructions to run `rig up --preview <name>` or deploy from Rig Desktop.
- **Recommended Fix:** Query `appQuery(appId)` inside `PreviewsPage`: when `app.source_kind === 'local'`, replace the Git form with a concise copyable `rig up --preview <name>` banner (and disable/redirect `/previews` on `source_kind === 'image'` or child preview apps).

#### P1-2. Ephemeral Preview Apps Pollute Web Overview (`/`) and CLI `rig apps ls`
- **Surfaces:** Web Dashboard, CLI, Server API (`GET /api/v1/apps`)
- **Location:** [web/src/routes/_app/index.tsx:36-39](file:///home/xlr8/code/rig/web/src/routes/_app/index.tsx#L36-L39), [routes/apps.rs:445-470](file:///home/xlr8/code/rig/crates/rig-server/src/routes/apps.rs#L445-L470), [commands/apps.rs](file:///home/xlr8/code/rig/crates/rig-cli/src/commands/apps.rs)
- **Live Proof:** Screenshot `08-overview-preview-leak.png` shows Web Overview reporting `0/7 running` and listing `web-app--pr-42`, `web-app--pr-101`, `web-app--pr-99-checkout`, and `redis-proxy--img-test` with no `"Preview"` badge alongside the 3 real apps. Live `rig apps ls` likewise printed all 4 preview rows mixed into the primary table. Meanwhile, Desktop (`OverviewView.tsx:81`, `AppsView.tsx:2662`) and Web `projects/$projectId.tsx:126` filter `!a.parent_app_id`.
- **User Impact:** Active or failed ephemeral previews crowd out real production apps on the primary Overview triage screen (which slices to 8 items!) and clutter `rig apps ls`.
- **Recommended Fix:** Filter `!a.parent_app_id` in Web Overview (`web/src/routes/_app/index.tsx:36`) and `rig apps ls` (with an optional `--include-previews` flag, or add `?include_previews=false` default on `GET /api/v1/apps` if Desktop doesn't rely on `GET /api/v1/apps` to inspect preview apps — note Desktop uses `snapshot.apps` to look up `selectedApp` when inspecting a preview, so filtering cleanly at the presentation/query layer avoids breaking Desktop preview inspection).

#### P1-3. Newly Created Previews Return `status: "idle"` Immediately and Never Update Live Without Manual Refresh
- **Surfaces:** Server API (`previews.rs`), Web Dashboard, Rig Desktop
- **Location:** [previews.rs:347-381](file:///home/xlr8/code/rig/crates/rig-server/src/previews.rs#L347-L381), [routes/previews.rs:47-83](file:///home/xlr8/code/rig/crates/rig-server/src/routes/previews.rs#L47-L83), [web/src/routes/_app/apps/$appId/previews.tsx:39](file:///home/xlr8/code/rig/web/src/routes/_app/apps/$appId/previews.tsx#L39), [apps/desktop/src/components/PreviewsPanel.tsx:38-41](file:///home/xlr8/code/rig/apps/desktop/src/components/PreviewsPanel.tsx#L38-L41)
- **Live Proof:** `POST /api/v1/apps/{id}/previews` with `defer_deploy: false` returned `HTTP 201` with `"status":"idle"` even though a deployment was just enqueued (confirmed in `/tmp/p1.json`). Compare with [github.rs:503](file:///home/xlr8/code/rig/crates/rig-server/src/github.rs#L503), which explicitly runs `UPDATE apps SET status = 'deploying'`. Furthermore, `previews.rs` never emits `state.events.publish(...)`, and neither Web nor Desktop polls `appPreviewsQuery` while a preview is deploying.
- **User Impact:** Immediately after clicking `"Create preview"`, the new row appears as `"Not deployed"` / `"idle"` and stays stale even after the build finishes or fails until the user manually reloads.
- **Recommended Fix:** Set `apps.status = 'deploying'` inside `create_or_update_preview` whenever `!req.defer_deploy`; publish `preview.created` / `preview.deleted` events on `state.events`; and add a conditional `refetchInterval` (`3_000ms` while any preview has `status === 'deploying' || status === 'building'`) in both Web and Desktop.

#### P1-4. Re-Creating/Updating an Existing Preview Never Attaches `[previews].domain` or Syncs Updated Parent Env Vars
- **Surfaces:** Server (`previews.rs`)
- **Location:** [previews.rs:202-216](file:///home/xlr8/code/rig/crates/rig-server/src/previews.rs#L202-L216) vs. [previews.rs:279-344](file:///home/xlr8/code/rig/crates/rig-server/src/previews.rs#L279-L344)
- **Live Proof:** Created `pr-42` before configuring `[previews].domain`, then applied `[previews] domain = "preview.acme.test"`, then re-posted `pr-42`: `sleep_after_secs` updated from `600` to `900`, but `domains` stayed `[]` and `url` stayed `null` permanently.
- **User Impact:** Any preview created before `[previews].domain` was added (or before a new secret/env var was added to the parent app or `[previews.env]`) can never receive a preview domain or updated env vars unless manually deleted and recreated.
- **Recommended Fix:** Run the idempotent `INSERT OR IGNORE INTO domains` (for `[previews].domain`) and parent + `[previews.env]` upsert after the `if let Some(id) = existing_id` branch so both create and update converge on the same state.

#### P1-5. Zero Visibility Into Preview URLs (When Unconfigured), Git Branch, Build Logs (Web), or Redeploy Across Preview UIs
- **Surfaces:** Server API (`PreviewInfo`), Web Dashboard (`previews.tsx`), Rig Desktop (`PreviewsPanel.tsx`)
- **Location:** [rig-api/src/spec.rs:800-825](file:///home/xlr8/code/rig/crates/rig-api/src/spec.rs#L800-L825), [web/src/routes/_app/apps/$appId/previews.tsx:155-210](file:///home/xlr8/code/rig/web/src/routes/_app/apps/$appId/previews.tsx#L155-L210), [apps/desktop/src/components/PreviewsPanel.tsx:152-227](file:///home/xlr8/code/rig/apps/desktop/src/components/PreviewsPanel.tsx#L152-L227)
- **Live Proof:** Screenshot `05-app-previews-desktop-1440.png` — `pr-42` (`Failed`) and `pr-99-checkout` (`Not deployed`) show no URL, no explanation of why there is no URL, no Git branch name, no way to open logs/deployments on Web, and no `Redeploy` button on either Web or Desktop.
- **User Impact:** When a preview fails on Web (like `pr-42` in `05`), the user is stranded on a red `"Failed"` dot with **zero path to see build logs** (unlike Desktop's `Logs` button). And when `[previews].domain` isn't configured in `rig.toml`, previews appear without URLs and users have no idea how to make them reachable.
- **Recommended Fix:**
  1. Include `git_branch: Option<String>` in `PreviewInfo` and display it as a monospace badge on every preview row.
  2. Add a `"Logs"` link to `/apps/${p.id}/deployments` and a `"Redeploy"` action button on Web `previews.tsx` (and `"Redeploy"` on Desktop `PreviewsPanel.tsx`).
  3. Show an inline hint banner on Previews when no `[previews].domain` is configured in the project's `rig.toml` (e.g., *"Configure `[previews] domain = "preview.example.com"` in `rig.toml` to assign automatic HTTPS URLs"*).

#### P1-6. Preview Domains Hardcode `tls_mode = 'auto', access = 'public'` — Breaking LAN / Private-CA / Tailscale Servers
- **Surfaces:** Server (`previews.rs`, `proxy.rs`)
- **Location:** [previews.rs:332-335](file:///home/xlr8/code/rig/crates/rig-server/src/previews.rs#L332-L335), [proxy.rs:350-378](file:///home/xlr8/code/rig/crates/rig-server/src/proxy.rs#L350-L378)
- **User Impact:** On homelab/LAN/Tailscale servers where Let's Encrypt ACME (`tls_mode = 'auto'`) cannot validate DNS/HTTP-01, every generated preview domain is forced to `tls_mode = 'auto'` and `access = 'public'`. Furthermore, `proxy.rs:375` configures Caddy's on-demand TLS `ask` endpoint as `http://127.0.0.1:{ask_port}/api/v1/internal/tls/ask` — which only works if Caddy shares the host network namespace (true for `--network host`, broken if Caddy ever runs in a bridged container).
- **Recommended Fix:** Allow optional `tls_mode` (`auto` | `internal` | `off`) and `access` (`public` | `lan` | `tailscale`) fields under `[previews]` in `rig.toml` (defaulting to the server's dashboard TLS/access mode when unset).

#### P1-7. `github::installed_repos` Silently Truncates at 100 Repos/Installation and Fails Entirely (503) If Any Installation Errors
- **Surfaces:** Server (`github.rs`), Web & Desktop repo pickers, CLI (`rig github repos`)
- **Location:** [github.rs:296-323](file:///home/xlr8/code/rig/crates/rig-server/src/github.rs#L296-L323)
- **User Impact:** Unlike `branches()` ([github.rs:350-366](file:///home/xlr8/code/rig/crates/rig-server/src/github.rs#L350-L366)) which paginates up to 500 items, `installed_repos` fetches only page 1 (`per_page=100`) per installation — organizations with >100 repos silently lose repositories #101+ with no warning. Worse, because the `for inst in installs` loop uses `?` on `api_post` and `api_get`, a single suspended or revoked GitHub installation aborts the entire list with HTTP 503 for all other healthy installations.
- **Recommended Fix:** Paginate `/installation/repositories?per_page=100&page={page}` (up to a safe cap like 5 pages / 500 repos per installation) and log+continue if a single installation's token exchange fails, returning the healthy installations' repos.

#### P1-8. Web `Settings → GitHub` Misaligns RBAC (`admin` vs. `developer`), Places `Disconnect` Beside Primary Action, and Lacks Repo Search/Refresh
- **Surfaces:** Web Dashboard (`settings/github/index.tsx`, `lib/nav.ts`)
- **Location:** [web/src/lib/nav.ts:52](file:///home/xlr8/code/rig/web/src/lib/nav.ts#L52), [web/src/routes/_app/settings/github/index.tsx:145,165-174,184-212](file:///home/xlr8/code/rig/web/src/routes/_app/settings/github/index.tsx#L145)
- **Live Proof:** Screenshot `01-github-connected-desktop-1440.png` shows `Disconnect` sitting directly beside `Install on repositories` inside the top Panel header (violating `app-ui-architecture` Gate 3: destructive actions must be isolated in a Danger section, as Desktop `SettingsView.tsx:1045-1089` does). Also:
  - Developers can call `GET /api/v1/github/repos` (`200`, verified live) and need to see which repos are installed, yet `nav.ts:52` (`minRole: 'admin'`) and `index.tsx:145,184` hide GitHub settings & repos from Developers.
  - Conversely, `Install on repositories` (`index.tsx:165`) is NOT gated by `admin`, so a Viewer visiting `/settings/github` directly sees an external install link they cannot use.
  - The Repositories panel has no repo count, no search filter, and no Refresh button (all present in Desktop `SettingsView.tsx:926-950`).
- **Recommended Fix:** Move `Disconnect` into a separated `tone="danger"` Panel at the bottom (matching Desktop), allow Developers read-only access to `/settings/github` + Repositories (with count, search input, and Refresh button), and gate `Install on repositories` + `Disconnect` on `admin`.

#### P1-9. CLI Preview Friction: No `--branch` Flag on `rig deploy --preview`, Unsanitized Lookup Failure in `rig previews open`, and Misleading `rig apps set --auto-deploy` Hint
- **Surfaces:** CLI (`rig deploy`, `rig previews`, `rig apps set`, `rig github`)
- **Location:** [commands/deploy.rs:132-167](file:///home/xlr8/code/rig/crates/rig-cli/src/commands/deploy.rs#L132-L167), [commands/spec.rs:719-739](file:///home/xlr8/code/rig/crates/rig-cli/src/commands/spec.rs#L719-L739), [commands/apps.rs:373-380](file:///home/xlr8/code/rig/crates/rig-cli/src/commands/apps.rs#L373-L380), [commands/github.rs:48-50](file:///home/xlr8/code/rig/crates/rig-cli/src/commands/github.rs#L48-L50)
- **Live Proof:**
  1. `rig previews open "PR/99_Checkout" --app web-app` failed with `rig: preview 'PR/99_Checkout' not found` (even though `rig previews rm "PR/99_Checkout"` sanitizes server-side and succeeds!).
  2. `rig deploy <app> --preview pr-42` hardcodes `git_branch: current_branch` from the local CWD's `.git` with no `--branch <name>` override — running it outside a checkout or from `main` silently deploys `main` into `pr-42`.
  3. `rig apps set web-app --auto-deploy true` printed `Changes apply on the next deploy: rig deploy web-app`, even though `auto_deploy` takes effect immediately!
  4. `rig github status` (disconnected) prints `"Connect one in the Rig dashboard"` — ignoring Rig Desktop and headless servers where no web dashboard exists.
- **Recommended Fix:** Sanitize/normalize `name` in `rig previews open` (or match sanitized form); add `--branch <branch>` to `rig deploy --preview`; omit `"Changes apply on the next deploy"` when only `auto_deploy` changed; and update `rig github status` to say `"Connect one in the Rig dashboard or Rig Desktop"`.

#### P1-10. Two-Step `auto_deploy` Hack Silently Swallows Failures on App Creation (Web & Desktop)
- **Surfaces:** Server API (`CreateAppRequest`), Web (`new-app-dialog.tsx`), Desktop (`DeployModal.tsx`)
- **Location:** [web/src/components/app/new-app-dialog.tsx:94-99](file:///home/xlr8/code/rig/web/src/components/app/new-app-dialog.tsx#L94-L99), [apps/desktop/src/components/DeployModal.tsx:604-609](file:///home/xlr8/code/rig/apps/desktop/src/components/DeployModal.tsx#L604-L609)
- **User Impact:** Because `CreateAppRequest` has no `auto_deploy` field, both Web and Desktop create the app first (`POST /api/v1/apps`) and then fire a second `PATCH /api/v1/apps/{id} { auto_deploy: true }` wrapped in `.catch(() => app)`! If that second request fails (transient error/timeout), the user checked `"Deploy on push"` and gets a success toast, yet auto-deploy is silently OFF.
- **Recommended Fix:** Add `pub auto_deploy: Option<bool>` directly to `CreateAppRequest` in `rig-api` and persist it atomically in `create_app` (validating `source_kind == Git`), removing the best-effort follow-up `PATCH` from Web and Desktop.

#### P1-11. Desktop Hardcodes `https://github.com/` in App Settings Branch Picker & Local-Build Clone Token Helper
- **Surfaces:** Rig Desktop (`AppsView.tsx`, `local_git.rs`)
- **Location:** [AppsView.tsx:274-278](file:///home/xlr8/code/rig/apps/desktop/src/components/AppsView.tsx#L274-L278), [local_git.rs:1471-1482](file:///home/xlr8/code/rig/apps/desktop/src-tauri/src/local_git.rs#L1471-L1482)
- **User Impact:** Unlike the server (`github::parse_repo(&state.config.github_web, url)`) and Web (`SourceField` matching against `repos.data`), Desktop hardcodes `^https://github\.com/` when deciding whether to fetch branches in App Settings or mint a clone token for local builds. On GitHub Enterprise / custom `--github-web` instances, branch picking and local-build private cloning silently stop working. Also, Desktop App Settings (`AppsView.tsx:2163-2175`) only provides a raw Git URL text input (no GitHub Repo combobox like Web `settings.tsx:788-800`), and `editAutoDeploy` is a deferred checkbox buried at the bottom of the Save form (`AppsView.tsx:2468-2479`, labeled `"Auto-deploy on Git push webhook"` — omitting polling fallback) instead of a dedicated instant-apply `Switch` panel like Web `settings.tsx:99-133`.
- **Recommended Fix:** Expose `github_web` on `GithubStatus` (or derive repo matching from `listGithubRepos`), add a GitHub repo picker to Desktop App Settings, and promote `Deploy on push` in Desktop App Settings to an instant-apply `Switch` panel matching Web.

---

### P2 — Polish, Parity & Maintenance Drift

#### P2-1. `scripts/github-mock.py` Missing `/repos/{owner}/{repo}` and `/branches` Endpoints — Branch Picker Untested in E2E
- **Surfaces:** E2E Test Harness (`scripts/github-mock.py`)
- **Location:** [scripts/github-mock.py:60-86](file:///home/xlr8/code/rig/scripts/github-mock.py#L60-L86)
- **Live Proof:** `rig github branches acme/site` against `scripts/github-mock.py` returned `rig: GitHub answered 404 Not Found for /repos/acme/site`, and Web's `BranchField` (`04-new-app-github-picker-1440.png`) stalled on a loading skeleton during TanStack Query retries before falling back to a raw input with a 503 error.
- **Recommended Fix:** Add `GET /repos/{owner}/{repo}` and `GET /repos/{owner}/{repo}/branches` handlers to `scripts/github-mock.py` (reading refs from the bare repo or returning `main` + feature branches) and add branch-list assertions to `scripts/e2e.sh`.

#### P2-2. Web Validation & Recovery Polish: Toast-Only Invalid Org Error, Nested Card on `/settings/github/callback`, and Non-Destructive Delete Button on Previews
- **Surfaces:** Web Dashboard (`settings/github/index.tsx`, `settings/github/callback.tsx`, `apps/$appId/previews.tsx`)
- **Location:** [settings/github/index.tsx:71-84](file:///home/xlr8/code/rig/web/src/routes/_app/settings/github/index.tsx#L71-L84), [settings/github/callback.tsx:49-65](file:///home/xlr8/code/rig/web/src/routes/_app/settings/github/callback.tsx#L49-L65), [apps/$appId/previews.tsx:159,225-231](file:///home/xlr8/code/rig/web/src/routes/_app/apps/$appId/previews.tsx#L225-L231)
- **Live Proof:**
  - Screenshot `10-github-disconnected-invalid-org.png`: Invalid org `-bad` only shows a bottom-right toast with no inline `<FieldError>` on `#gh-org`.
  - Screenshot `11-github-callback-error.png`: `<ErrorState>` (dashed inner card with generic `"This did not load"`) is nested inside `<Panel>`, with `"Back to GitHub settings"` floating below as an outline button.
  - Screenshot `06-app-previews-mobile-375.png`: Long preview URL wraps the delete trash icon to the left edge on row 1 (`pr-101`) while rows 2–3 stay right-aligned (`flex-nowrap` with `min-w-0 flex-1` + `truncate` on the URL fixes it).
  - `apps/$appId/previews.tsx:225`: `AlertDialogAction` omits `variant="destructive"` (renders dark primary instead of destructive red).
- **Recommended Fix:** Add inline `<FieldError>` on `#gh-org` (`meta: { quietError: true }`), flatten `/settings/github/callback` error state into a single `<Banner status="error">` with `"Back to GitHub settings"` as the primary CTA, add `variant="destructive"` to `previews.tsx:225`, and prevent mobile delete-button wrapping by constraining the URL link with `min-w-0 truncate`.

#### P2-3. API Permits Creating Previews on `source_kind: "image"` Apps Even Though Both UIs Hide Previews for Image Apps
- **Surfaces:** Server API (`previews.rs`)
- **Location:** [previews.rs:148-157](file:///home/xlr8/code/rig/crates/rig-server/src/previews.rs#L148-L157) vs. [deployments.tsx:68](file:///home/xlr8/code/rig/web/src/routes/_app/apps/$appId/deployments.tsx#L68), [AppsView.tsx:350](file:///home/xlr8/code/rig/apps/desktop/src/components/AppsView.tsx#L350)
- **Live Proof:** `POST /api/v1/apps/{IMG_APP_ID}/previews` returned `HTTP 201`, creating `redis-proxy--img-test`, which is then invisible in both Web and Desktop under `redis-proxy` (since both hide the Previews tab for image apps) while leaking into Web Overview and `rig apps ls`!
- **Recommended Fix:** Either reject `source_kind == "image"` without an explicit `image_ref` override with `422` in `create_or_update_preview`, or surface Previews for image apps consistently across UIs.

#### P2-4. MCP Parity Gap: Zero Read-Only GitHub Discovery or Preview Management Tools
- **Surfaces:** MCP (`rig mcp` — `crates/rig-cli/src/mcp/tools.rs`)
- **Location:** [crates/rig-cli/src/mcp/tools.rs](file:///home/xlr8/code/rig/crates/rig-cli/src/mcp/tools.rs)
- **Live Proof:** Live `tools/list` over `rig mcp` returned 39 tools and zero GitHub or Preview tools.
- **Assessment:** Keeping GitHub App connect/disconnect/clone-token out of MCP is an **intentional security boundary** (enforced by `auth.require_interactive`). However, omitting `list_previews`, `create_preview`, `delete_preview`, and read-only `github_status` / `list_github_repos` / `list_github_branches` is an **accidental parity gap** — AI coding agents using `rig mcp` cannot spin up or clean up ephemeral previews for branches they push.
- **Recommended Fix:** Expose `list_previews`, `create_preview`, `delete_preview` (respecting existing RBAC), and optionally read-only `github_status` / `list_github_repos` in `rig mcp`.

#### P2-5. Web `/settings/github` Shows `"Private network fallback"` Banner Even When Disconnected & Uses `window.location.origin` Instead of Server Dashboard Domain
- **Surfaces:** Web Dashboard (`settings/github/index.tsx`), Server (`routes/github.rs`)
- **Location:** [web/src/routes/_app/settings/github/index.tsx:59,235-251](file:///home/xlr8/code/rig/web/src/routes/_app/settings/github/index.tsx#L59), [routes/github.rs:121-140](file:///home/xlr8/code/rig/crates/rig-server/src/routes/github.rs#L121-L140)
- **Impact:**
  1. `resolve_server_origin` ([routes/github.rs:126-140](file:///home/xlr8/code/rig/crates/rig-server/src/routes/github.rs#L126-L140)) prioritizes the HTTP `Origin` header over `proxy::dashboard_domain`. If an admin connects GitHub while accessing the server via an SSH tunnel (`http://127.0.0.1:7460`) or LAN IP even though a public `dashboard_domain` is configured, the GitHub App manifest registers `http://127.0.0.1:7460/api/v1/hooks/github/...` as the webhook URL instead of the public `https://<dashboard_domain>/...`!
  2. Screenshot `09-github-disconnected-desktop-1440.png` shows the `"Private network fallback"` info banner even before GitHub is connected, adding noise to the first-time connect view.
- **Recommended Fix:** Prefer `proxy::dashboard_domain` over `Origin` when building `hook_attributes.url` (while still using `Origin` for the browser's `redirect_url` so the admin returns to the tab they started from), and warn clearly if the resolved webhook URL is loopback/private-LAN so the user knows polling fallback will be used.

#### P2-6. `platform-audit-modules.md` Documentation Drift for M06 File Paths
- **Surfaces:** Documentation (`docs/audit/platform-audit-modules.md`)
- **Location:** [platform-audit-modules.md:173-180](file:///home/xlr8/code/rig/docs/audit/platform-audit-modules.md#L173-L180)
- **Impact:** Lists `watch.rs` for GitHub polling fallback (actually in `github.rs`) and `crates/rig-cli/src/commands/previews.rs` (actually in `crates/rig-cli/src/commands/spec.rs`).

---

## 5. Cross-Surface Parity Matrix (M06)

| Capability | Server / API | `rig` CLI | `rig mcp` | Web Dashboard | Rig Desktop |
| --- | :---: | :---: | :---: | :---: | :---: |
| Connect GitHub App (Manifest flow) | Yes (`require_interactive`, Admin) | N/A (browser flow; hint omits Desktop) | N/A (intentional security boundary) | Yes (`/settings/github` + callback) | Yes (loopback OAuth; **missing Admin guard P0-3**) |
| Disconnect GitHub App | Yes (`require_interactive`, Admin) | Missing | N/A (intentional security boundary) | Yes (**inline beside Install P1-8**) | Yes (Danger panel; **missing Admin guard P0-3**) |
| View GitHub App status & webhook/poll info | Yes (Viewer+) | `rig github status` | **Missing (P2-4)** | Yes (**Mobile Banner broken P0-2**; hidden from Dev) | Yes (all roles) |
| List / filter / refresh installed repos | Yes (Developer+; **100-cap + 503 on 1 bad install P1-7**) | `rig github repos` | **Missing (P2-4)** | List only (**no search/refresh/count; hidden from Dev P1-8**) | Yes (search + refresh + count; **403 for Viewer P0-3**) |
| Pick repo & branch when creating app | Yes | `rig apps create --git` (manual URL/branch) | — | Yes (repo + branch combobox) | Yes (repo + branch combobox) |
| Edit app GitHub repo / branch in Settings | Yes (`PATCH /api/v1/apps/{id}`) | `rig apps set --git --branch` | — | Yes (repo + branch combobox) | Branch picker only (**hardcoded `github.com` P1-11**; raw URL input) |
| Toggle Deploy on push (`auto_deploy`) | Yes (`PATCH`; **missing on `POST` P1-10**) | `rig apps set --auto-deploy` (**misleading next-deploy msg P1-9**) | — | Instant `Switch` panel | Deferred `Checkbox` in Save form (**P1-11**) |
| Push webhook + polling fallback | Yes (**poller infinite-retry on null SHA P0-4**) | N/A | N/A | Status banner | Status banner |
| Automatic PR previews (`pull_request` webhook + `previews.auto`) | **Unimplemented (P0-1)** | N/A | N/A | N/A | N/A |
| List / Create / Wake / Delete manual previews | Yes (**returns `idle` on create P1-3**; **update skips domain/env P1-4**) | `rig previews ls/open/rm`, `rig deploy/up --preview` (**no `--branch`, unsanitized `open` bug P1-9**) | **Missing (P2-4)** | Yes (**broken on local apps P1-1**; **no Logs/Redeploy/Branch P1-5**) | Yes (local + Git + Logs; **missing Viewer RBAC P0-3**; no Redeploy/Branch) |
| Preview isolation from primary app lists | Mixed in `GET /api/v1/apps` | **Leaks in `rig apps ls` (P1-2)** | Leaks in `list_apps` | **Leaks in Overview `/` (P1-2)**; filtered in Projects | Filtered everywhere |

---

## 6. Top 5 Fixes for Maximum UX Impact (Recommended Order)

1. **Fix Web `/settings/github` mobile Banner collapse (`P0-2`) and Desktop RBAC leaks (`P0-3`)** — Move `InputCopy` inside `<BannerDescription>` to eliminate the 1-char vertical text collapse (+201px overflow), move Web's `Disconnect` to a Danger panel, and add `isAdmin`/`canDeploy` role guards in Desktop `SettingsView` (GitHub tab) and `PreviewsPanel`.
2. **Implement end-to-end `pull_request` webhook handling for `previews.auto` (`P0-1`) & fix `poll_once` null-SHA infinite loop (`P0-4`)** — Subscribe GitHub App manifests to `pull_request` events to auto-create/update/delete PR previews when `[previews] auto = true`, and record target `commit_sha` on deploy enqueue so failed clones don't spin infinitely every 60s.
3. **Fix Preview lifecycle integrity & visibility across API, Web, Desktop, and CLI (`P1-1`, `P1-2`, `P1-3`, `P1-4`, `P1-5`)** — Set `status = 'deploying'` on preview create, sync `[previews].domain` & parent env on preview update, emit SSE events + poll active preview builds, include `git_branch` on `PreviewInfo`, add Logs/Redeploy/domain-hint on Web, handle `source_kind === 'local'` on Web, and filter `parent_app_id` out of Web Overview and `rig apps ls`.
4. **Harden GitHub repo/branch discovery & atomic `auto_deploy` (`P1-7`, `P1-10`, `P1-11`, `P2-1`)** — Paginate and isolate per-installation errors in `installed_repos`, accept `auto_deploy` directly on `CreateAppRequest`, remove hardcoded `https://github.com/` in Desktop, and add `/repos/{owner}/{repo}/branches` to `scripts/github-mock.py`.
5. **Close CLI & MCP parity gaps (`P1-9`, `P2-4`)** — Sanitize preview names in `rig previews open`, add `--branch` to `rig deploy --preview`, fix the misleading `rig apps set --auto-deploy` output, and expose `list_previews`/`create_preview`/`delete_preview` in `rig mcp`.
