# Module M05 Audit Report — Local-First Deploys (`rig up`) & Local Git Workspace

**Scope:** `crates/rig-server/src/{uploads,routes/uploads,deploy,routes/apps}.rs`, `crates/rig-server/migrations/0015_local_and_adopt.sql`, `crates/rig-client/src/lib.rs` (upload/local deploy transport), `crates/rig-cli/src/{lib,link,commands/up,commands/link,commands/deploy,ops/up,ops/apps,mcp/server,mcp/tools}.rs`, `crates/rig-cli/tests/up_and_adopt.rs`, `apps/desktop/src-tauri/src/{local_git,commands}.rs`, `apps/desktop/src/{App,lib/ipc,lib/localBuilds,components/LocalReposView,components/LocalGitPanel,components/DeployModal,components/LocalBuildLogPanel,components/AppsView}.tsx`, and Web Dashboard parity check (`web/src/routes/_app/apps/{$appId,$appId/index}.tsx`).  
**Mode:** Audit & report only (zero project source or configuration files modified).

---

## 1. Summary Scorecard

| Dimension | Score (1–5) | Verdict |
| --- | :---: | --- |
| **Happy-Path Ergonomics** | **3.0 / 5** | Remote delta builds (`rig up --remote-build`), direct static `amd64` ELF wrapping (`383ms` swap, `0 B` re-deploy cache hit), Docker Buildx local builds, and Desktop `Local Repos` discovery feel fast and intuitive—until a developer has Podman installed (100% failure against Docker servers), uses `rig up --preview` after deploying main (false `noop`), or runs `rig link` in a v2 `rig.toml` repo (destructive overwrite). |
| **Error, Empty & Recovery States** | **2.0 / 5** | Wrong-arch ELF binaries (`arm64` on `amd64`) upload megabytes before crash-looping with `exec format error`; Desktop has **zero cancellation** for running local builds/uploads; `AppsView` throws React Error `#300`/`#310` on `Local Repos → Deploy Update → Back`; `Add Scan Root` silently wipes default scan roots; `rig.toml` `binary` paths break from subdirectories. |
| **Cross-Surface Parity** | **2.5 / 5** | CLI prefers Podman before Docker while Desktop prefers Docker before Podman; CLI defaults to local builds while Desktop `DeployModal` defaults to remote builds; Direct ELF binary mode and `rig link` are absent from Desktop; Desktop ignores `rig.toml` when matching repos; MCP `deploy_local` corrupts stdout on local builds and omits `force`/`local_build`/`binary_args`/`preview`; Web's lack of local filesystem browsing is an intentional scope boundary, but its empty state contradicts its own header (`"Use Deploy above"` with no Deploy button). |
| **Safety & Scope Boundaries** | **3.0 / 5** | Strong server-side invariants: strict 64-hex SHA-256 blob validation, `..`/`.git`/symlink path traversal checks, `Auth<Developer>` (`403` verified live for Viewers), and zero HTTP in Desktop webview. Gaps: Desktop fails to guard `Local Repos` / `LocalGitPanel` / `DeployModal` for `viewer` roles; `rig link` silently destroys v2 `rig.toml` files; Desktop `collect_source_entries` follows file symlinks (`path.is_file()`); `deploy_binary`/`deploy_local_source` mutate DB rows before validating uploads. |
| **Latency & Feedback** | **3.0 / 5** | Parallel SHA-256 hashing, zstd blob deduplication (`209 B` 1-file delta), streaming tar-to-engine image reassembly (`ChannelWriter`), and persistent off-tree Desktop `LocalBuildStore` are genuinely impressive. Gaps: synchronous `load_image` / `wrap_binary_into_image` drain logs into a black hole before returning `202`; CLI shows no upload progress bar for large binaries/layers; Desktop `LocalBuildLogPanel` is pushed below the fold at `1440×900` with quadruple status duplication. |
| **UI Layout, Copy & A11y** | **3.0 / 5** | Zero horizontal overflow across `1440×900`, `960×640`, and Web `375×812`, crisp dark/light contrast, and clean Fluid Functionalism surfaces. Visual/UX flaws: broken vertical stacking/clipping on the running-build header button (`AppsView.tsx:808`), single-letter crushed badges (`L...`, `G.`) in `DeployModal` Step 2 on long paths, contradictory copy beside `no local Docker / Podman detected`, competing primary white CTAs, missing `aria-label` on path inputs, and failure toast overlapping `LocalBuildLogPanel`. |
| **Overall UX Heuristic Score** | **5.4 / 10** | **Strong underlying upload/dedup engine**, held back by **4 P0 blockers** (Podman `localhost/` tag failure, MCP stdout JSON-RPC corruption, unscoped `.rig/cache.json` false `noop`, and `AppsView` React Rules-of-Hooks crash) plus **11 P1 UX/safety/layout defects**. |

---

## 2. Live Verification & Test Execution Log

| Check | Command / Action | Result |
| --- | --- | --- |
| Server M05 unit & E2E tests | `cargo test -p rig-server --bin rig-server uploads` | **PASS** (8/8 passed: ELF static/dynamic inspection, zstd blob dedup & checksum verification, batch delta & context materialization, scratch binary tar, streaming reassembled image load, cache pruning, E2E upload route test) |
| CLI M05 unit & integration tests | `cargo test -p rig-cli up && cargo test -p rig-cli link && cargo test -p rig-cli --test up_and_adopt` | **PASS** (all unit + mock-server integration tests passed: `.gitignore`/`.dockerignore` scan, ELF magic check, upward `rig.toml` discovery, Git URL normalization, remote dedup & direct binary mode) |
| Desktop Rust `local_git` unit tests | `cargo test -p rig-desktop local_git` | **PASS** (7/7 passed: Dockerfile detection, tar blob dedup, pnpm v10 Railpack plan patch, sidecar `.dockerignore`, compressed magic detection, `.git/config` origin parsing, GitHub owner/repo parsing) |
| Desktop frontend typecheck + bundle | `pnpm --dir apps/desktop build` (`tsc -b && vite build`) | **PASS** (built cleanly in `896ms`) |
| Zero-HTTP Webview invariant check | `rg -n "\bfetch\(\|new WebSocket" apps/desktop/src/` | **PASS** (0 runtime occurrences; comment-only match in `ipc.ts:4`) |
| Live `rig-server` + CLI + Binary + MCP (`127.0.0.1:17465` & `17466`, Docker 29.10.1 + Podman 6.2.1) | Ephemeral setup, `rig up --remote-build` (unlinked auto-create, `.gitignore`/`.dockerignore`/nested `src/target/` check, unchanged `noop`, cross-target `--preview` false `noop`, 1-file `209 B` delta), missing-engine remote fallback, Docker Buildx local build (`380ms` swap), Podman local build (`localhost/` mismatch), static `amd64` ELF (`383ms` swap + `HTTP 200` + `0 B` re-deploy cache hit), non-ELF rejection, wrong-arch `arm64` ELF (`exec format error`), `rig link`, subdir `rig.toml` relative `binary`, `POST /apps/{id}/deploy` on local app (`202` → async fail), `rig mcp` `deploy_local` local build (**18 corrupted stdout lines**) & `noop`, Viewer device token RBAC (`403` on all 3 upload endpoints) | **Executed** — reproduced `P0-1`, `P0-2`, `P0-3`, `P1-4`, `P1-5`, `P1-6`, `P1-7` live |
| Playwright Desktop & Web visual/layout audit (`127.0.0.1:17467–17469`) | Rendered compiled `apps/desktop/dist` backed by live `rig-server` at `1440×900` (Dark & Light) and `960×640` minimum window width, plus live Web Dashboard at `1440×900` and `375×812` mobile; captured 14 screenshots and verified overflow & console errors | **Executed** — zero horizontal overflow on all viewports; reproduced `P0-4` (`React Error #300/#310`), `P1-1`, `P1-3`, `P1-8`, `P1-9`, `P1-10`, `P1-11`, `P2-4` live |

### Live Screenshots Captured

````carousel
![Desktop Local Repos 1440x900 Dark — clean list layout, Deployed/stack/dirty/unpushed badges, custom scan root chip; competing primary white CTAs across Browse Folder and every Deploy Update row](./m05-shots/01-desktop-local-repos-1440-dark.png)
<!-- slide -->
![Desktop Local Repos 1440x900 Light — crisp warm-graphite light mode contrast and scanability](./m05-shots/02-desktop-local-repos-1440-light.png)
<!-- slide -->
![Desktop Local Repos 960x640 minimum window width — zero horizontal overflow (960 === 960), clean path truncation on long repo paths](./m05-shots/03-desktop-local-repos-960x640.png)
<!-- slide -->
![Desktop Local Repos empty state — terse action-first empty state with Browse Folder CTA](./m05-shots/04-desktop-local-repos-empty-1440.png)
<!-- slide -->
![Desktop LocalGitPanel unlinked (Git app) — manual path input lacks label/aria-label; shallow-clone local build fallback is clear](./m05-shots/05-desktop-local-git-unlinked-1440.png)
<!-- slide -->
![Desktop LocalGitPanel linked with dirty/unpushed warning and Preview target — two competing primary white buttons (Local Deploy no-op in header + Upload -> Preview below); Local builder row clipped at viewport bottom](./m05-shots/06-desktop-local-git-linked-preview-1440.png)
<!-- slide -->
![Desktop LocalGitPanel with no local Docker/Podman — amber "no local Docker / Podman detected" badge immediately contradicted by "Builds on this machine and uploads only changed layers to the server."](./m05-shots/07-desktop-local-git-no-engine-1440.png)
<!-- slide -->
![Desktop LocalBuildLogPanel running — broken vertical spinner/text stacking & clipping on header button ("Preparing build plan..."), quadruple status duplication, ZERO Cancel button, and live log output pushed to bottom fold (only 1 line visible)](./m05-shots/08-desktop-local-build-running-1440.png)
<!-- slide -->
![Desktop LocalBuildLogPanel failed — floating bottom-right error toast duplicates and obscures the inline error banner inside LocalBuildLogPanel](./m05-shots/09-desktop-local-build-failed-1440.png)
<!-- slide -->
![Desktop DeployModal Step 1 (Local Folder) — clean 2x2 source cards, live stack detection badges, and scrollable discovered repos list](./m05-shots/10-desktop-deploy-modal-local-step1-1440.png)
<!-- slide -->
![Desktop DeployModal Step 2 (Configure & Deploy) — long local path crushes sibling badges to single letters ("L...", "G."); defaults to Build on Server despite Docker+Buildx present; Where to build clipped at modal fold](./m05-shots/11-desktop-deploy-modal-local-step2-1440.png)
<!-- slide -->
![Desktop Viewer RBAC on Local Repos — Deploy App is hidden in sidebar for Read Only Viewer, yet Local Repos and all Browse Folder / Deploy / Deploy Update buttons remain active and clickable until server 403](./m05-shots/12-desktop-viewer-rbac-local-repos-1440.png)
<!-- slide -->
![Web Dashboard Local App 1440x900 Dark — non-copyable "Deploy with rig up" pill paired with contradictory "Use Deploy above to build and start this app." empty state](./m05-shots/13-web-local-app-1440-dark.png)
<!-- slide -->
![Web Dashboard Local App 375x812 Mobile — zero horizontal overflow (375 === 375), same contradictory "Use Deploy above" copy](./m05-shots/14-web-local-app-mobile-375.png)
````

---

## 3. What's Working Well (Preserve These)

1. **Content-Addressed Blob Deduplication & Streaming Image Reassembly**: [uploads.rs:83-147](file:///home/xlr8/code/rig/crates/rig-server/src/uploads.rs#L83-L147) verifies SHA-256 digests during streaming decompression and persists blobs atomically (`persist_noclobber`), while [uploads.rs:318-380](file:///home/xlr8/code/rig/crates/rig-server/src/uploads.rs#L318-L380) streams reassembled OCI tarballs directly into Docker/Podman via a bounded `ChannelWriter` (`256 KiB` chunks) with zero intermediate tar file on disk. Live re-deploys uploaded `209 B` for a 1-file edit and `0 B` for an unchanged binary.
2. **Pure-Rust Zero-Dockerfile Static ELF Wrapping (`FROM scratch`)**: [uploads.rs:536-626](file:///home/xlr8/code/rig/crates/rig-server/src/uploads.rs#L536-L626) packages statically linked Linux ELF binaries directly into valid Docker/OCI tarballs with zero base-image pull and zero Dockerfile. Verified live: an `8.2 MB` Go static binary compressed to `4.7 MB`, wrapped, swapped, passed `/health`, and served HTTP `200` in `383ms`!
3. **Zero-Subprocess Git Metadata Reading & Parallel Discovery**: [link.rs:277-321](file:///home/xlr8/code/rig/crates/rig-cli/src/link.rs#L277-L321) and [local_git.rs:142-193,277-379](file:///home/xlr8/code/rig/apps/desktop/src-tauri/src/local_git.rs#L142-L193) read `.git/config` and `.git/HEAD` directly (handling linked worktrees and `commondir`) and inspect repos across up to 8 worker threads.
4. **Thoughtful Build-Pipeline Optimizations**: Skipping redundant zstd compression on already-compressed gzip/zstd/xz/bzip2 layers ([ops/up.rs:812-824](file:///home/xlr8/code/rig/crates/rig-cli/src/ops/up.rs#L812-L824), [local_git.rs:1151-1163](file:///home/xlr8/code/rig/apps/desktop/src-tauri/src/local_git.rs#L1151-L1163)), streaming direct export via `docker buildx --output type=docker,dest=...` without daemon round-trips, auto-patching pnpm v10+ Railpack plans without mutating the user's working tree ([local_git.rs:873-990](file:///home/xlr8/code/rig/apps/desktop/src-tauri/src/local_git.rs#L873-L990)), and passing short-lived GitHub clone tokens strictly via `GIT_CONFIG_*` env vars ([local_git.rs:1571-1575](file:///home/xlr8/code/rig/apps/desktop/src-tauri/src/local_git.rs#L1571-L1575)).
5. **Persistent Off-Tree Desktop Build Store**: [localBuilds.ts:213-257](file:///home/xlr8/code/rig/apps/desktop/src/lib/localBuilds.ts#L213-L257) keeps running builds and their logs alive across tab switches and modal dismissals, preventing duplicate concurrent jobs per `(serverId, appId)` and surfacing an active progress pill in the top bar ([App.tsx:886-918](file:///home/xlr8/code/rig/apps/desktop/src/App.tsx#L886-L918)).
6. **Clean Missing-Engine Remote Fallback in CLI & Strict Server RBAC**: Verified live when Docker/Podman are absent from `PATH`, `rig up` prints `"No local Docker/Podman CLI detected — falling back to remote delta build"` and completes cleanly (`4.3s`). All upload endpoints enforce `Auth<Developer>` (`403` confirmed live for Viewer tokens) and strict zero-HTTP webview discipline holds in Desktop.

---

## 4. Issues Found

### P0 — Blockers

#### P0-1. Local Podman Builds Fail 100% Against Docker Rig Servers (`localhost/` Tag Prefix Mismatch), and CLI Prefers Podman Over Docker
- **Surfaces:** CLI (`rig up`, `rig deploy --local-build`), MCP (`deploy_local`), Server (`routes/uploads.rs`), Desktop (`local_git.rs` when Podman-only)
- **Location:** [ops/up.rs:306-320](file:///home/xlr8/code/rig/crates/rig-cli/src/ops/up.rs#L306-L320), [ops/up.rs:908,960-994](file:///home/xlr8/code/rig/crates/rig-cli/src/ops/up.rs#L908-L994), [routes/uploads.rs:153-185](file:///home/xlr8/code/rig/crates/rig-server/src/routes/uploads.rs#L153-L185), [local_git.rs:736-750,1212,1251-1262](file:///home/xlr8/code/rig/apps/desktop/src-tauri/src/local_git.rs#L1251-L1262)
- **Live Proof:** Executed `rig up` on `127.0.0.1:17465` (workstation with both Docker 29.10.1 and Podman 6.2.1). `detect_local_engine()` checked `["podman", "docker"]` and picked Podman first. Podman built and exported `Successfully tagged localhost/rig/hello-local:up-1796211042`, writing `RepoTags: ["localhost/rig/hello-local:up-1796211042"]` into `manifest.json`. CLI then sent `image_ref: "rig/hello-local:up-1796211042"`. Docker loaded the image as `localhost/rig/hello-local:up-1796211042` (verified via `docker images`), `state.runtime.image_id("rig/hello-local:up-1796211042")` returned `None`, `deploy_local_image` STILL returned `HTTP 202`, and the deployment failed `42ms` later:
  ```text
  Deployment failed: the image rig/hello-local:up-1796211042 is not available after pulling or building it
  ```
  When Podman was hidden via `PATH`, Docker Buildx succeeded cleanly (`380ms` swap).
- **User Impact:** Every default `rig up` fails out-of-the-box on any Linux/Fedora/Arch workstation that has Podman installed—even when Docker is also installed and running—against a Docker-backed Rig server.
- **Recommended Fix:**
  1. In `routes/uploads.rs:deploy_local_image`, resolve the loaded image ID by checking `image_ref`, `localhost/{image_ref}`, and `docker.io/{image_ref}` (or extract the loaded `RepoTags[0]` from `manifest.json` during `load_reassembled_image`), pass the *matched* tag into `start_deployment_with`, and fail synchronously with `HTTP 422` if `image_id` is still `None`.
  2. In `ops/up.rs:detect_local_engine`, prefer `docker` (with Buildx direct export) ahead of `podman`, matching Desktop's `detect_local_build_env` (`local_git.rs:737-749`).

#### P0-2. MCP `deploy_local` Corrupts the Stdio JSON-RPC Stream During Local Builds
- **Surfaces:** MCP (`rig mcp` → `deploy_local`), CLI (`ops/up.rs`)
- **Location:** [ops/up.rs:855,883,936,972,987](file:///home/xlr8/code/rig/crates/rig-cli/src/ops/up.rs#L855-L987), [mcp/tools.rs:1251-1257](file:///home/xlr8/code/rig/crates/rig-cli/src/mcp/tools.rs#L1251-L1257), [mcp/mod.rs:3-4](file:///home/xlr8/code/rig/crates/rig-cli/src/mcp/mod.rs#L3-L4)
- **Live Proof:** Sent `initialize` + `tools/call` (`deploy_local`, `remote_build: false`, `wait: false`) to `rig mcp` over stdio. Out of 20 stdout lines, **18 lines were raw non-JSON build output** (`STEP 1/5: FROM alpine:3.20`, `--> Using cache ...`, `COMMIT ...`) printed directly onto the JSON-RPC stdout pipe.
- **User Impact:** Calling `deploy_local` with its default (`remote_build: false`) from any MCP host (Claude Desktop, Cursor, VS Code, Windsurf) immediately breaks JSON-RPC framing and crashes or disconnects the MCP server session.
- **Recommended Fix:** Never spawn `railpack`, `docker`, or `podman` with inherited stdout in `ops/up.rs`. Pipe stdout+stderr (or redirect `.stdout(Stdio::stderr())` when invoked non-interactively / stream lines through `on_status`, which MCP safely forwards as `notifications/progress` and CLI prints to stderr).

#### P0-3. `.rig/cache.json` Is Unscoped Across Apps, Previews & Servers — Silently Skipping Real Deploys While `rig up --preview` and MCP Report `"Queued"`
- **Surfaces:** CLI (`rig up`, `rig up --preview`, `rig deploy --remote-build`), MCP (`deploy_local`)
- **Location:** [link.rs:147-152](file:///home/xlr8/code/rig/crates/rig-cli/src/link.rs#L147-L152), [ops/up.rs:1207-1224,1293-1300](file:///home/xlr8/code/rig/crates/rig-cli/src/ops/up.rs#L1207-L1300), [commands/up.rs:110-146](file:///home/xlr8/code/rig/crates/rig-cli/src/commands/up.rs#L110-L146), [mcp/tools.rs:1239-1281](file:///home/xlr8/code/rig/crates/rig-cli/src/mcp/tools.rs#L1239-L1281)
- **Live Proof:**
  1. Deployed `hello-local` v1 → created preview `feat-a` v1 (`8503a183`) → edited `server.sh` to v2 → deployed `hello-local` v2 (updating `.rig/cache.json` to v2 `tree_sha`) → ran `rig up --remote-build --app hello-local --preview feat-a --no-follow` to update `feat-a` (still on v1). Because `.rig/cache.json` only stores `{ tree_sha, spec_hash, updated_at }` (no `server` or `app_id`), `execute_up` falsely returned `mode: "noop"` with the stale v1 deployment `8503a183`, and `commands/up.rs:134` (which omits the `if summary.mode == "noop"` check!) printed `Queued deployment 8503a183 for hello-local--feat-a` — never deploying v2!
  2. Live MCP `deploy_local` (`remote_build: true`, `wait: false`) on an unchanged tree returned `{"mode": "noop", "status": "queued", "deployment_id": "01a236a2-..."}` — misreporting a no-op as a newly queued deploy, and MCP hardcodes `force: false` (`tools.rs:1240`) with no `force` parameter so agents cannot bypass a stale cache.
  3. `ops/up.rs:1293` writes `.rig/cache.json` *before* the remote build finishes; if a remote build fails on an app with a prior `current_deployment_id`, the next retry falsely hits `noop`.
- **User Impact:** Developers deploying the same directory to staging/production (`--node`), a second app (`--app`), or a preview (`--preview`) silently deploy nothing while being told a deployment was queued; retries after transient server build failures are skipped until `--force` is discovered.
- **Recommended Fix:** Store cache entries in `.rig/cache.json` keyed by `"{server_base}::{app_id}"`, write the entry only after deployment succeeds (when following) or compare against the last *succeeded* deployment ID, add the `summary.mode == "noop"` guard to `commands/up.rs` (`--preview`) and `mcp/tools.rs` (returning `"status": "noop"` without `follow()`), and expose `force: bool` on MCP `deploy_local`.

#### P0-4. `AppsView` Violates React Rules of Hooks (`Error #300 / #310`), Crashing When Navigating Between `Local Repos → Deploy Update` and `Apps` List
- **Surfaces:** Rig Desktop (`LocalReposView` → `AppsView` → `LocalGitPanel`)
- **Location:** [AppsView.tsx:450,699,2662-2668](file:///home/xlr8/code/rig/apps/desktop/src/components/AppsView.tsx#L2662-L2668), [App.tsx:1160-1161,1200-1204](file:///home/xlr8/code/rig/apps/desktop/src/App.tsx#L1200-L1204)
- **Live Proof:** Reproduced live in Playwright against compiled `apps/desktop/dist`: clicking `Deploy Update` on `api-service` in `Local Repos` opens `AppsView` with `selectedAppId` set (returning early at line 699). Clicking the Back button (`onSelectApp(null)`) immediately threw `Minified React error #310` (`Rendered more hooks than during the previous render`) in `AppsView` (`iS`), and navigating from `Apps` list into an app threw `Minified React error #300` (`Rendered fewer hooks than expected`), because `primaryApps`, `runningPrimaryCount`, and `filteredApps` (`useMemo` at lines 2662–2668) sit below the `if (selectedAppId)` early return.
- **User Impact:** Core M05 desktop workflow (`Local Repos → Deploy Update → Back`, or `Apps → Select App → Local`) triggers React's unrecoverable hook-order error and drops the user into the `ErrorBoundary` fallback screen.
- **Recommended Fix:** Move the three `useMemo` hooks (`AppsView.tsx:2662-2684`) above `if (selectedAppId)` (before line 450), or extract `AppListView` and `AppDetailView` into separate child components.

---

### P1 — High UX Friction, Safety & Layout Defects

#### P1-1. Zero Cancellation Support for Running Local Builds & Uploads in Rig Desktop
- **Surfaces:** Rig Desktop (`commands.rs`, `local_git.rs`, `localBuilds.ts`, `LocalBuildLogPanel.tsx`, `DeployModal.tsx`)
- **Location:** [commands.rs:2150-2210](file:///home/xlr8/code/rig/apps/desktop/src-tauri/src/commands.rs#L2150-L2210), [localBuilds.ts:259-264](file:///home/xlr8/code/rig/apps/desktop/src/lib/localBuilds.ts#L259-L264), [LocalBuildLogPanel.tsx:94-156](file:///home/xlr8/code/rig/apps/desktop/src/components/LocalBuildLogPanel.tsx#L94-L156), [DeployModal.tsx:697,707,1954-1995](file:///home/xlr8/code/rig/apps/desktop/src/components/DeployModal.tsx#L1954-L1995)
- **Live Proof:** Screenshot `08-desktop-local-build-running-1440.png` — while a local build runs, `LocalBuildLogPanel` renders only a Copy icon (no Cancel/Stop button), all controls in `LocalGitPanel` are disabled, and `DeployModal` disables dismiss/close/Back (`dismissible={!busy}`). Because `commands.rs` never registers a cancellation token/abort handle for local builds, a developer who picked the wrong branch or folder has no way to abort a multi-minute Docker build without force-quitting Rig Desktop.
- **Recommended Fix:** Track an `AbortHandle` (keyed by `job_id`) in `DesktopState` for `deploy_local_git`, `build_and_deploy_local_git`, and `build_and_deploy_git_local_cmd` (`run_streaming_cmd` already sets `.kill_on_drop(true)`), add a `cancel_local_build` IPC command, and render a `Cancel` button in `LocalBuildLogPanel` and `DeployModal`.

#### P1-2. `Add Scan Root` in Desktop `Local Repos` Replaces All Default Scan Roots Instead of Appending, and Is Ignored by `LocalGitPanel` & `DeployModal`
- **Surfaces:** Rig Desktop (`local_git.rs`, `LocalReposView.tsx`, `LocalGitPanel.tsx`, `DeployModal.tsx`)
- **Location:** [local_git.rs:97-127](file:///home/xlr8/code/rig/apps/desktop/src-tauri/src/local_git.rs#L97-L127), [LocalReposView.tsx:74-98](file:///home/xlr8/code/rig/apps/desktop/src/components/LocalReposView.tsx#L74-L98), [LocalGitPanel.tsx:90-91](file:///home/xlr8/code/rig/apps/desktop/src/components/LocalGitPanel.tsx#L90-L91), [DeployModal.tsx:232-233](file:///home/xlr8/code/rig/apps/desktop/src/components/DeployModal.tsx#L232-L233)
- **User Impact:** Clicking **"Add Scan Root"** saves `extraRoots` and calls `discover_local_repos(extraRoots)`. In `local_git.rs:107`, default home roots (`~/code`, `~/projects`, `~/src`, etc.) are ONLY added `if roots.is_empty()` — so adding a single extra folder **silently wipes out every repo discovered in `~/code` and `~/projects`**. Furthermore, `LocalGitPanel` and `DeployModal` call `discoverLocalRepos()` with no arguments, ignoring any custom scan roots saved in `LocalReposView`.
- **Recommended Fix:** Always scan default roots *in addition to* `extra_roots` (or explicitly list/toggle default roots in the UI), and pass `loadExtraRoots()` from a shared helper into `LocalReposView`, `LocalGitPanel`, and `DeployModal`.

#### P1-3. Viewer Role Sees Unlocked Local Deploy Controls Across Rig Desktop
- **Surfaces:** Rig Desktop (`App.tsx`, `LocalReposView.tsx`, `AppsView.tsx`, `LocalGitPanel.tsx`)
- **Location:** [App.tsx:544,1191-1205](file:///home/xlr8/code/rig/apps/desktop/src/App.tsx#L1191-L1205), [LocalReposView.tsx:135-145,291-327](file:///home/xlr8/code/rig/apps/desktop/src/components/LocalReposView.tsx#L291-L327), [AppsView.tsx:966-977,1575-1588](file:///home/xlr8/code/rig/apps/desktop/src/components/AppsView.tsx#L1575-L1588)
- **Live Proof:** Screenshot `12-desktop-viewer-rbac-local-repos-1440.png` + live RBAC test (`HTTP 403` on `/uploads/blobs/check`, `/deploy/local-source`, `/deploy/binary`). For a `viewer` user (`Read Only Viewer`), `App.tsx` hides the sidebar `Deploy App` button (`canDeploy = false`), yet keeps `Local Repos` in the sidebar with active `Browse Folder…`, `Deploy…`, and `Deploy Update` buttons, and leaves `Apps → Deploys → Local` (`LocalGitPanel`) completely unlocked—letting a Viewer run a full local Docker build before failing with `403`.
- **Recommended Fix:** Pass `canDeploy` to `LocalReposView` and `LocalGitPanel`: disable or hide `Browse Folder…` / `Deploy…` / `Deploy Update` and the `Local` deploy buttons for `viewer` roles with a clear read-only explanation (or hide `Local Repos` and the `Local` sub-tab when `!canDeploy`).

#### P1-4. Wrong-Architecture ELF Binaries (`arm64` on `amd64`) Pass Validation, Upload Megabytes, Wrap, and Crash-Loop With `exec format error`
- **Surfaces:** Server (`uploads.rs`, `routes/uploads.rs`), CLI (`ops/up.rs`)
- **Location:** [uploads.rs:472-532,654-663](file:///home/xlr8/code/rig/crates/rig-server/src/uploads.rs#L654-L663), [routes/uploads.rs:277-357](file:///home/xlr8/code/rig/crates/rig-server/src/routes/uploads.rs#L277-L357), [ops/up.rs:292-303](file:///home/xlr8/code/rig/crates/rig-cli/src/ops/up.rs#L292-L303)
- **Live Proof:** Deployed a `7.7 MB` (`4.3 MB` zstd) `linux/arm64` static Go binary via `rig up --binary` to an `amd64` server. `inspect_elf()` already decoded `elf.arch = "arm64"`, yet never checked it against the host architecture; the server wrapped and started the container, failing after `830ms` with `exec /app: exec format error` and `container exited with code 255`.
- **User Impact:** macOS Apple Silicon (`arm64`) developers who forget `GOARCH=amd64` or `--target x86_64-unknown-linux-musl` waste bandwidth uploading megabytes only to get a cryptic runtime exit 255.
- **Recommended Fix:** Compare `elf.arch` against the server's OCI architecture in `wrap_binary_into_image` (and optionally inspect the ELF header locally in `ops/up.rs` against server arch before uploading) and reject mismatches immediately with `HTTP 422` + exact cross-compile hint (e.g. `linux/arm64 binary cannot run on this linux/amd64 server`).

#### P1-5. Implicit Ignore Filter Silently Drops Nested Directories Named `target`/`dist`/`node_modules`, and Desktop Source Scan Diverges From CLI
- **Surfaces:** CLI (`ops/up.rs`), Rig Desktop (`local_git.rs`)
- **Location:** [ops/up.rs:125-140,156-196](file:///home/xlr8/code/rig/crates/rig-cli/src/ops/up.rs#L125-L196), [local_git.rs:542-590](file:///home/xlr8/code/rig/apps/desktop/src-tauri/src/local_git.rs#L542-L590)
- **Live Proof:** Verified live on `127.0.0.1:17465`: a Git-tracked file at `src/target/helper.txt` was silently omitted from `rig up --remote-build` (`src/target/helper.txt cached: NO`) with zero log notice, because `filter_entry` matches bare `entry.file_name()` (`"target"`, `"dist"`, etc.) at **any depth** whenever `.rigignore` does not exist. In addition, Desktop's `collect_source_entries` diverges from CLI's `scan_context` in two dangerous ways: (1) it uses `path.is_file()` ([local_git.rs:577](file:///home/xlr8/code/rig/apps/desktop/src-tauri/src/local_git.rs#L577)) which **follows symlinks** (potentially exfiltrating symlinked host files outside the repo!), whereas CLI uses `symlink_metadata` to skip symlinks; (2) Desktop lacks CLI's `must_keep` safeguard for `Dockerfile`/`Containerfile`/explicit `dockerfile_path`.
- **Recommended Fix:** Scope implicit artifact exclusions (`target`, `dist`, `.next`, `.venv`) to top-level depth (or exclude only untracked build dirs) and emit a brief summary if implicit exclusions skipped anything; share one context scanner between CLI and Desktop that always uses `symlink_metadata` and preserves explicit Dockerfiles.

#### P1-6. `rig.toml` `binary = "./..."` Fails From Subdirectories, and `--port` / `--health-path` Are Silently Ignored on Existing Source Apps
- **Surfaces:** CLI (`ops/up.rs`), MCP (`deploy_local`)
- **Location:** [ops/up.rs:559-579](file:///home/xlr8/code/rig/crates/rig-cli/src/ops/up.rs#L559-L579), [ops/up.rs:440-455](file:///home/xlr8/code/rig/crates/rig-cli/src/ops/up.rs#L440-L455)
- **Live Proof:** With `rig.toml` containing `binary = "./mybin"` in the repo root, running `rig up` from `sub/` discovered `../rig.toml` via upward walk, then resolved `PathBuf::from("./mybin")` against `cwd` (`sub/`) and failed: `rig: binary './mybin' does not exist or is not a file`. Separately, passing `--port 9000` or `--health-path /ready` on subsequent `rig up` runs of an existing source app silently discards both flags (`resolve_or_create_app` returns early on existing apps at line 361), whereas `deploy_binary` DOES apply `--port`!
- **Recommended Fix:** Retain `rig_toml_path` from `link::discover_from` and resolve relative `link_cfg.binary` against `rig_toml_path.parent()`; apply or warn clearly when `--port` / `--health-path` are passed to an existing app.

#### P1-7. `POST /api/v1/apps/{id}/deploy` (and MCP `deploy_app`) Accepts `SourceKind::Local` Apps With `HTTP 202` and Fails Asynchronously
- **Surfaces:** Server API (`routes/apps.rs`), MCP (`deploy_app`)
- **Location:** [routes/apps.rs:1412-1427](file:///home/xlr8/code/rig/crates/rig-server/src/routes/apps.rs#L1412-L1427), [deploy.rs:815-817](file:///home/xlr8/code/rig/crates/rig-server/src/deploy.rs#L815-L817)
- **Live Proof:** `POST /api/v1/apps/{id}/deploy` on `hello-local` returned `HTTP 202 Accepted`, created deployment `40da40a8`, flipped app status to `deploying`, and failed asynchronously in the worker (firing a `DeployFailed` alert!).
- **Recommended Fix:** Load the app in `deploy_app` and reject `SourceKind::Local` synchronously with `HTTP 422`: `"Local apps must be deployed from your workstation via 'rig up' or Rig Desktop."`

#### P1-8. Broken Running-Build Header Button Layout, Quadruple Status Duplication, Below-the-Fold Logs, and Toast Overlap in Desktop
- **Surfaces:** Rig Desktop (`AppsView.tsx`, `LocalGitPanel.tsx`, `LocalBuildLogPanel.tsx`, `localBuilds.ts`)
- **Location:** [AppsView.tsx:807-826](file:///home/xlr8/code/rig/apps/desktop/src/components/AppsView.tsx#L807-L826), [LocalGitPanel.tsx:606-651](file:///home/xlr8/code/rig/apps/desktop/src/components/LocalGitPanel.tsx#L606-L651), [localBuilds.ts:467](file:///home/xlr8/code/rig/apps/desktop/src/lib/localBuilds.ts#L467)
- **Live Proof:** Screenshots `06`, `08`, and `09`:
  1. In `08`, the top-right header button (`AppsView.tsx:808-815`) renders `<Loader2>` stacked vertically *above* `"Preparing build plan…"`, clipping the bottom edge of the text inside the fixed-height button.
  2. `"Preparing build plan…"` repeats **4 times** across the same viewport (top bar pill, app header button, button spinner, and `LocalBuildLogPanel` badge).
  3. On `activeTab === 'local-git'` (`06`, `07`), the header's primary white `Local Deploy` button is a no-op (`onSelectTab('local-git')`) competing with the primary white `Upload & Build on Server` button below (violating `app-ui-architecture` Gate 3: max 1 primary CTA per view).
  4. `LocalBuildLogPanel` is pushed to the bottom edge of `1440×900` (only 1 log line visible without scrolling), and on failure (`09`), `toast.error(msg)` covers the panel's inline error banner with duplicate raw multi-line compiler stderr.
- **Recommended Fix:** Hide the header `Local Deploy` / stage button when already on `activeTab === 'local-git'`, use `Button`'s `loading` / flex-row layout when shown on other tabs, tighten `LocalGitPanel` vertical spacing and auto-scroll `LocalBuildLogPanel` into view when a job starts, and emit a single-line toast (`"Local build failed for <app>"`) instead of raw stderr.

#### P1-9. `DeployModal` Step 2 Crushes Source & Framework Badges to Single Letters (`L...`, `G.`) and Defaults to Remote Build
- **Surfaces:** Rig Desktop (`DeployModal.tsx`)
- **Location:** [DeployModal.tsx:209](file:///home/xlr8/code/rig/apps/desktop/src/components/DeployModal.tsx#L209), [DeployModal.tsx:1264-1281](file:///home/xlr8/code/rig/apps/desktop/src/components/DeployModal.tsx#L1264-L1281), [DeployModal.tsx:1527-1602](file:///home/xlr8/code/rig/apps/desktop/src/components/DeployModal.tsx#L1527-L1602)
- **Live Proof:** Screenshot `11-desktop-deploy-modal-local-step2-1440.png` — when a repo has a long path, the two `<Badge>` siblings in the Step 2 summary bar lack `shrink-0`, squashing `Local` to **`L...`** and `Go` to **`G.`**. Meanwhile `buildLocally` defaults to `false` (`Build on Server`) even when `docker + buildx` is detected (contradicting CLI `rig up`), and `Where to build` is clipped at the bottom of the modal on `1440×900`.
- **Recommended Fix:** Add `shrink-0` to both `<Badge>` components at lines `1266` and `1277`, add `title={sourceSummaryLabel}` on the truncated path, default `buildLocally` to match CLI when local Docker+Buildx is available (or clearly mark the default), and tighten Step 2 padding so `Where to build` fits without clipping.

#### P1-10. `LocalGitPanel` Shows Contradictory Copy When No Local Docker/Podman Engine Is Detected
- **Surfaces:** Rig Desktop (`LocalGitPanel.tsx`)
- **Location:** [LocalGitPanel.tsx:655-672](file:///home/xlr8/code/rig/apps/desktop/src/components/LocalGitPanel.tsx#L655-L672)
- **Live Proof:** Screenshot `07-desktop-local-git-no-engine-1440.png` — renders `Local builder:` + amber badge `no local Docker / Podman detected` immediately followed by the static string `"Builds on this machine and uploads only changed layers to the server."`
- **Recommended Fix:** Render conditional guidance when `!buildEnv.engine`: `"Install Docker or Podman to build locally, or use Upload & Build on Server."`

#### P1-11. Web Dashboard Shows Contradictory `"Use Deploy above"` Empty State & Non-Copyable `rig up` Pill for Local Apps
- **Surfaces:** Web Dashboard (`web/src/routes/_app/apps/$appId.tsx`, `web/src/routes/_app/apps/$appId/index.tsx`)
- **Location:** [web/.../apps/$appId.tsx:238-254](file:///home/xlr8/code/rig/web/src/routes/_app/apps/$appId.tsx#L238-L254), [web/.../apps/$appId/index.tsx](file:///home/xlr8/code/rig/web/src/routes/_app/apps/$appId/index.tsx)
- **Live Proof:** Screenshots `13-web-local-app-1440-dark.png` & `14-web-local-app-mobile-375.png` — while Web lacking local folder browsing/Docker builds is an **intentional scope boundary** (browsers cannot access arbitrary local directories or container daemons), the Web detail view for a `local` app shows a static bordered `Deploy with rig up` box that looks like a disabled button (no copyable command) while `Recent deployments` directly below instructs *"Use Deploy above to build and start this app."*—despite there being no Deploy button.
- **Recommended Fix:** For `source_kind === 'local'` apps on Web, render a `<CopyButton>` with `rig up --app <project>/<slug>` in both the header/empty state and replace *"Use Deploy above..."* with *"Run `rig up --app <project>/<slug>` from your project folder, or deploy via Rig Desktop → Local Repos."*

---

### P2 — Polish, Parity & Edge-Case Hardening

#### P2-1. Upload Routes Mutate `apps` Before Validation, Mislabel Custom Binary `base_image`, and Black-Hole Synchronous Load/Wrap Logs
- **Surfaces:** Server (`routes/uploads.rs`)
- **Location:** [routes/uploads.rs:150-162,212-231,296-342](file:///home/xlr8/code/rig/crates/rig-server/src/routes/uploads.rs#L296-L342)
- **Impact:** `deploy_binary` persists `apps.port` before verifying the blob exists or is valid ELF; `deploy_local_source` persists `apps.dockerfile_path` before `materialize_context` succeeds; `deploy_binary`'s commit message prints `distroless` even when a custom `--base-image` (e.g. `debian:bookworm-slim`) was supplied; and both `deploy_local_image` and `deploy_binary` spawn a drain task that discards `LogSink` output during synchronous `docker load` / `distroless` base-image pulls.
- **Recommended Fix:** Validate inputs/blobs/ELF before writing `apps` columns; show `req.base_image.as_deref().unwrap_or(if elf.is_static { "scratch" } else { "distroless" })` in `commit_msg`; consider moving image loading/wrapping into the async deploy worker so users get live log output.

#### P2-2. Staged Source Directories (`uploads/contexts/ctx-*`) Leak on Failed Static Builds, Cancelled Deploys & Restarts
- **Surfaces:** Server (`deploy.rs`, `uploads.rs`)
- **Location:** [deploy.rs:216-243,1240-1244](file:///home/xlr8/code/rig/crates/rig-server/src/deploy.rs#L1240-L1244), [uploads.rs:389-411](file:///home/xlr8/code/rig/crates/rig-server/src/uploads.rs#L389-L411)
- **Impact:** In `run_static_pipeline`, `build_static_export(...).await?` returns early on failure before line 1243 removes `preset.source_dir`, and `prune_blob_cache` only cleans `uploads/blobs/`, never `uploads/contexts/`.
- **Recommended Fix:** Clean `preset.source_dir` unconditionally in `run_static_pipeline` (matching line 790–792 in `pipeline`) and prune `uploads/contexts/ctx-*` older than 24 hours in `prune_blob_cache`.

#### P2-3. `rig link` Silently Overwrites Declarative v2 `rig.toml` Files With Legacy v1 Format
- **Surfaces:** CLI (`commands/link.rs`, `link.rs`)
- **Location:** [commands/link.rs:48-56](file:///home/xlr8/code/rig/crates/rig-cli/src/commands/link.rs#L48-L56), [link.rs:93-97,233-238](file:///home/xlr8/code/rig/crates/rig-cli/src/link.rs#L93-L97)
- **Impact:** Running `rig link <app>` in a repo that already has a declarative v2 `rig.toml` (`[project]`, `[services.*]`, `[databases.*]`) overwrites the entire file with 4 lines of v1 TOML, destroying the user's topology spec. Additionally, `discover_from` on a multi-service v2 `rig.toml` silently picks the alphabetically first service (`services.iter().next()`).
- **Recommended Fix:** Detect an existing v2 `rig.toml` in `rig link` and refuse to clobber it (pointing the user to `rig.toml` `[project]` / `rig pull` or `--force`), and require explicit `--app` when a v2 `rig.toml` defines multiple services.

#### P2-4. Desktop `LocalReposView` Competing Primary CTAs & `LocalGitPanel` Nested Containers / Missing Diff Preview
- **Surfaces:** Rig Desktop (`LocalReposView.tsx`, `LocalGitPanel.tsx`)
- **Location:** [LocalReposView.tsx:137,305](file:///home/xlr8/code/rig/apps/desktop/src/components/LocalReposView.tsx#L305), [LocalGitPanel.tsx:281-296,441-586](file:///home/xlr8/code/rig/apps/desktop/src/components/LocalGitPanel.tsx#L281-L296)
- **Live Proof:** Screenshots `01` and `06` — `LocalReposView` styles `Browse Folder…` AND every row's `Deploy Update` as bright solid `primary` buttons; `LocalGitPanel` repeats a verbose subtitle under `Local Folder for <app>`, nests 3 bordered cards inside `<Panel>`, and reports dirty file counts (`3 uncommitted files`) without offering an expandable file list or `git diff` preview.
- **Recommended Fix:** Downgrade row `Deploy Update` buttons to `variant="secondary"` so `Browse Folder…` remains the sole primary header CTA; remove redundant `<Panel description>` prose; flatten nested borders using hairline dividers (`divide-y`), and add a collapsible dirty-files/diff disclosure in `LocalGitPanel`.

#### P2-5. Cross-Surface Parity Gaps: Binary Mode, `rig.toml` Sync, and MCP `deploy_local` Flags
- **Surfaces:** Rig Desktop, MCP (`rig mcp`), CLI (`rig up`)
- **Location:** [localBuilds.ts:133-159](file:///home/xlr8/code/rig/apps/desktop/src/lib/localBuilds.ts#L133-L159), [DeployModal.tsx:94-124](file:///home/xlr8/code/rig/apps/desktop/src/components/DeployModal.tsx#L94-L124), [mcp/tools.rs:408-474](file:///home/xlr8/code/rig/crates/rig-cli/src/mcp/tools.rs#L408-L474)
- **Impact:**
  1. Desktop `LocalReposView` matches repos via `localStorage`, Git origin, and folder name only—ignoring `rig.toml` written by CLI `rig link`!
  2. Desktop has no Direct ELF Binary deploy option (`deploy_binary` is CLI/MCP-only).
  3. MCP `deploy_local` omits `force`, `local_build`, `binary_args`, and `preview`.
- **Recommended Fix:** Parse `rig.toml` during `discover_repos`/`inspect_repo` so CLI `rig link` and Desktop stay aligned; add `force`, `local_build`, `binary_args`, and `preview` parameters to MCP `deploy_local`; consider adding a Binary file deploy flow in Desktop.

#### P2-6. CLI & Desktop Buffer Full Delta Tarballs / Binaries in Memory Without Upload Progress Indicators
- **Surfaces:** CLI (`ops/up.rs`), Rig Desktop (`local_git.rs`)
- **Location:** [ops/up.rs:711-715,1245-1268](file:///home/xlr8/code/rig/crates/rig-cli/src/ops/up.rs#L711-L715), [local_git.rs:468-488](file:///home/xlr8/code/rig/apps/desktop/src-tauri/src/local_git.rs#L468-L488)
- **Impact:** Direct binary uploads (`std::fs::read`) and delta source tarballs (`Vec<u8>`) buffer full uncompressed + compressed payloads in RAM (up to 512+ MiB) and emit zero byte-level progress during slow transfers.
- **Recommended Fix:** Stream zstd compression into a temp file and upload via `upload_blob_file` (matching layer uploads), and show an `indicatif` progress bar on TTY / percentage updates in Desktop.

#### P2-7. Accessibility & Form Polish Gaps in `LocalGitPanel`, `DeployModal`, and `LocalBuildLogPanel`
- **Surfaces:** Rig Desktop (`LocalGitPanel.tsx`, `DeployModal.tsx`, `LocalBuildLogPanel.tsx`)
- **Location:** [LocalGitPanel.tsx:347-354](file:///home/xlr8/code/rig/apps/desktop/src/components/LocalGitPanel.tsx#L347-L354), [DeployModal.tsx:460-469,1080-1089](file:///home/xlr8/code/rig/apps/desktop/src/components/DeployModal.tsx#L1080-L1089), [LocalBuildLogPanel.tsx:171-206](file:///home/xlr8/code/rig/apps/desktop/src/components/LocalBuildLogPanel.tsx#L171-L206)
- **Impact:** Unlinked path `<Input>` (`LocalGitPanel.tsx:347`) and Project directory `<Input>` (`DeployModal.tsx:1080`) lack `<label>`/`aria-label` (violating Web Interface Guidelines); `DeployModal.pickFolder()` races `setDockerfilePath` against the `detectLocalFolder` `useEffect`; `LocalBuildLogPanel` lacks `aria-live="polite"` stage announcements and a "Resume auto-scroll" pill when the user scrolls up.
- **Recommended Fix:** Add explicit `aria-label` / `<FieldLabel htmlFor>` to both path inputs, drop the redundant `setDockerfilePath` inside `pickFolder()`, and add a `Follow` pill + `aria-live="polite"` status region to `LocalBuildLogPanel`.

#### P2-8. `LocalReposView` Unvirtualized List & Missing Explicit Scan-Root Disclosure
- **Surfaces:** Rig Desktop (`LocalReposView.tsx`)
- **Location:** [LocalReposView.tsx:176-196,230-331](file:///home/xlr8/code/rig/apps/desktop/src/components/LocalReposView.tsx#L176-L196)
- **Impact:** When `extraRoots` is empty, users have no visibility into which default directories (`~/code`, `~/projects`, `~/src`, etc.) Rig scanned (helpful when empty state says *"No local repositories found"*). Lists up to the 80-repo cap render unvirtualized.
- **Recommended Fix:** Show a compact muted indicator of scanned default roots (or inside the empty state), and note the 80-repo cap if hit.

---

## 5. Cross-Surface Parity Matrix (M05)

| Capability | Server API | CLI (`rig up` / `link`) | MCP (`deploy_local`) | Web Dashboard | Rig Desktop |
| --- | :---: | :---: | :---: | :---: | :---: |
| Local build (Dockerfile/Containerfile → layer dedup) | Yes (`/deploy/local-image`) | **Broken on Podman → Docker (P0-1)** | **Corrupts stdout (P0-2)** | N/A *(intentional scope)* | Yes (Docker Buildx first; Podman hits P0-1) |
| Local Railpack build (no Dockerfile) | Yes (`/deploy/local-image`) | Yes (`--local-build` / <2 GiB auto) | Missing `local_build` | N/A *(intentional scope)* | Yes (auto-fetches pinned Railpack on Linux) |
| Remote delta source build (`.gitignore`/`.dockerignore` + zstd) | Yes (`/deploy/local-source`) | Yes (`--remote-build`; drops nested `target`/`dist`) | Yes (drops nested `target`/`dist`) | N/A *(intentional scope)* | Yes (follows symlinks; misses `must_keep` Dockerfile) |
| Default build location when Docker available | N/A | Local build | Local build | N/A | **Remote (`Build on Server`) in `DeployModal` (P1-9)** |
| Pre-compiled Linux ELF binary deploy (`scratch`/`distroless`) | Yes (`/deploy/binary`; **no arch check P1-4**) | Yes (`--binary` / positional) | Yes (missing `binary_args`) | N/A *(intentional scope)* | **Missing (P2-5)** |
| Ephemeral preview deploy from local folder | Yes (`defer_deploy: true`) | **Broken `noop` guard (`--preview`, P0-3)** | **Missing `preview` (P2-5)** | Hint only (`rig up --preview`) | Yes (`LocalGitPanel` Preview target) |
| Unchanged-tree fast `noop` cache (`.rig/cache.json`) | N/A | **Unscoped false `noop` (P0-3)** | **Reports `"queued"`, no `force` (P0-3)** | N/A | Not implemented |
| Cancel running local build/upload | Server deploy cancel only | `Ctrl+C` | `notifications/cancelled` | N/A | **Missing (P1-1)** |
| Link local folder (`rig.toml` vs Desktop link) | N/A | `rig link` (**clobbers v2 `rig.toml`, P2-3**) | N/A | N/A | `localStorage` only (**ignores `rig.toml`, P2-5**) |
| Local Git inspection (branch, dirty, unpushed, diff) | N/A | Branch + dirty helper | N/A | N/A | Branch/HEAD/dirty/unpushed (**no diff viewer, P2-4**) |
| Local app visibility & guidance on Web | Yes (`SourceKind::Local`) | Yes | Yes | **Contradictory `"Use Deploy above"` (P1-11)** | Yes |
| Viewer RBAC enforcement | **Yes (`403` verified live)** | Yes (`403`) | Yes (`403`) | Hides Deploy | **Missing in `LocalReposView` & `LocalGitPanel` (P1-3)** |

---

## 6. Top 5 Fixes for Maximum UX Impact (Recommended Order)

1. **Fix `localhost/` tag normalization in `deploy_local_image` + prefer Docker over Podman in CLI, and redirect subprocess stdout in `ops/up.rs`** (`P0-1`, `P0-2`) — immediately restores `rig up` on every Linux workstation with Podman installed and stops `rig mcp` `deploy_local` from corrupting MCP client sessions.
2. **Scope `.rig/cache.json` by `(server, app_id)`, save only after deploy success, fix `--preview` & MCP `noop` handling, and add `force` to MCP** (`P0-3`) — stops silent skipped deploys across previews/servers/apps and eliminates stale-cache traps.
3. **Fix `AppsView` conditional `useMemo` hooks (`P0-4`) and add local build cancellation + `canDeploy` RBAC guards in Desktop** (`P1-1`, `P1-3`) — eliminates the live React `#300`/`#310` crash on `Local Repos → Deploy Update → Back`, gives developers an emergency stop for local Docker builds, and prevents Viewers from wasting minutes on doomed builds.
4. **Fix `Add Scan Root` replacing default roots (`P1-2`), share a safe non-symlink-following scanner with root-only artifact ignores (`P1-5`), and enforce server arch validation on ELF binary deploys (`P1-4`)** — eliminates surprising repo disappearances, silent missing source files, and wasted multi-megabyte wrong-arch binary uploads.
5. **Polish Desktop & Web local-deploy UI (`P1-8`, `P1-9`, `P1-10`, `P1-11`)** — fix the clipped running-build header button, add `shrink-0` to `DeployModal` Step 2 badges (`L...`/`G.`), fix contradictory no-Docker copy in `LocalGitPanel`, and replace Web's broken `"Use Deploy above"` empty state with a one-click copyable `rig up` command.
