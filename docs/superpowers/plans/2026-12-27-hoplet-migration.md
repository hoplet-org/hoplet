# Coolify and Dokploy migration implementation plan

> **For agentic workers:** Use `superpowers:executing-plans` inline. Use `superpowers:subagent-driven-development` only on explicit request. Track steps with checkboxes.

**Goal:** Let an operator assess an existing installation without disruption, move selected projects, prove they can operate independently and retire the old platform deliberately.

**Architecture:** Normalize source API and runtime observations into one inventory. Compile an immutable plan with configuration changes through SpecService and separate durable steps for data, ownership and routing. Keep execution on the server so disconnecting a client never interrupts a transfer.

**Tech stack:** Rust, Axum, SQLite, Docker and Podman, Caddy, Clap, React, Tauri and the existing Hoplet clients.

**Spec:** The product contract below captures the proposed migration roadmap. Follow [repository invariants](../../../AGENTS.md) and [current adoption behavior](../../content/docs/platform/adopt-containers.mdx). All new names and commands below are proposed.

## Product contract

Start with one Docker VPS and a project containing a Git web app, worker, PostgreSQL, uploads and two domains. The user can scan before installing, map resources, resolve missing inputs, rehearse privately, approve a maintenance window, switch and recover. Success requires a fresh deployment from source, a successful backup restore to a disposable target, a reboot and public route checks with the old platform disabled. Keep originals until separate cleanup approval.

Support selective moves. A project can stay on its old database or proxy with a documented dependency. Mark that move **Dependent** until an isolation test passes. Report every resource as migrated, retained, excluded, blocked or awaiting input. Keep unsupported objects visible. Never infer that a successful HTTP response means all data moved.

## Global constraints

- Reuse existing adoption for eligible standalone containers. Today CLI stack selection loops over containers. It provides no project transaction. The installer currently requires ports 80 and 443. Hoplet snapshots only accept Hoplet archives.
- Scan performs no infrastructure writes. Never start, pull, stop, export secret values or trigger builds during scan. Treat partial access as unknown. Never adopt platform internals, proxy controllers or orchestrated tasks individually.
- Keep Hoplet transport in hoplet-client, Desktop networking in native Rust and topology changes in SpecService. Store source credentials separately from imported application secrets. No raw values in plans, logs, telemetry, MCP, errors or browser storage.
- Default to private preparation, no public DNS edits, no source deletion and no automatic release of production writes. Record irreversible boundaries. A retained container cannot undo writes.
- Use disposable fixtures only. Pin tested platform and engine versions in the compatibility matrix. Do not advertise support based solely on mock responses.

## Review focus

1. A blocked installer must never tell a migrating user to stop a live proxy before preparation (03).
2. A controller recreates a stopped task or a worker has no writable mount (02, 10).
3. Two environments share names or a masked secret looks like a literal value (04–06).
4. The server crashes after an external action but before recording success (07, 12).
5. New traffic has already written data when verification fails (12, 16).

## Ownership and contracts

Paths below are relative to the repository root. Under crates, module paths are relative to each crate's src directory.

| Location | Responsibility |
|---|---|
| Cargo.toml, crates/hoplet-migrate | New workspace library for source adapters, normalized observations, compatibility and pure planning |
| hoplet-api/migration.rs | Versioned wire DTOs, capability flags, structured reasons, progress and redacted reports |
| hoplet-server/migration/, routes/migration.rs, migrations/ | Job journal, source sessions, locks, executors and authenticated routes |
| hoplet-server/adopt.rs, proxy.rs, deploy.rs, databases.rs, backups.rs | Reusable runtime operations and safeguards shared with existing entry points |
| hoplet-client, hoplet-cli/commands/migrate.rs | Typed APIs, event resume, interactive commands and local scan |
| packages/ui/src, apps/web/src, apps/desktop/src and src-tauri/src | Shared workflow components, platform adapters and native IPC |
| scripts/e2e/migration/, docs/content/docs/platform/ | Disposable integration lab, compatibility evidence and operator guides |

Use stable identity (source instance, server, environment, kind, native ID). Container names and image tags are observations. Persist evidence origin and confidence for every mapping. Keep availability (ready, input required, manual, unsupported) independent from outage requirements. Each finding has a code, affected IDs, consequence, remedy and recheck action.

```text
scan(source, capabilities) -> InventoryV1 + coverage gaps
plan(inventory, selection, overrides, target_snapshot) -> PlanV1
PlanV1 = source fingerprint + target revision + dependency graph
       + spec diff + secret references + storage mapping + route diff
       + ordered steps + approval requirements + recovery boundaries
execute(run_id, step_id, idempotency_key) -> observed result + checkpoint
```

Use one test cycle per numbered change. Start with the named failing case, confirm the expected failure, implement, rerun the focused suite and commit only that change after the acceptance check. Each release depends on the previous gate unless stated otherwise.

## Release 1 — Assess without disruption

### 01. Build the inventory and fixture lab

- [ ] Add scripts/e2e/migration/ fixtures for standalone Docker, rootless Podman, Compose, Coolify and Dokploy. Seed duplicate names across environments, a stopped app, shared uploads, workers, private images, database rows and a secret canary. Record sanitized API responses and runtime inspections with versions.
- [ ] Add inventory.rs and compatibility.rs in hoplet-migrate. Register workspace dependencies and DTOs. Reconcile observations by stable ID, require explicit mapping for ambiguous matches and report inaccessible servers.
- [ ] Test that shuffled observations produce identical output, duplicate names remain distinct, controller services are excluded and unknown fields survive as warnings without storing raw payloads.

### 02. Ship standalone discovery and protect existing adoption (01)

- [ ] Add source/runtime.rs and CLI migrate scan with JSON and terminal output. Inspect the selected local engine without requiring Hoplet login. Reuse label, port, network and mount parsing from adopt.rs. Report unavailable disk estimates, RAM, host ports, proxy owners, restart policies, writable layers and missing source metadata.
- [ ] Apply the same ownership checks in server adoption preview and execution. Reject direct takeover of Swarm tasks and control-plane containers. Require an explicit handover for possible workers, scheduled jobs and external writers even without mounts. Reinspect on execution.
- [ ] Record engine requests in tests. Assert read-only operations, no secret canary in stdout or stderr and zero stop calls for a directly submitted Swarm task. Preserve standalone adoption regression coverage.

### 03. Install beside production (02)

- [ ] Add --migration to packaging/install.sh. Check conflicts before mutations, use the existing Docker engine when explicitly selected, allocate a free loopback dashboard port, set local access and print SSH tunnel instructions. Skip Caddy launch, public port checks and proxy-specific host changes in this mode.
- [ ] Persist migration mode across restarts and upgrades. Gate proxy sync, automatic route activation and certificate requests in server startup and proxy.rs. Stage route intents separately. Provide an explicit activation operation used by task 12.
- [ ] In a disposable VM keep a fixture proxy serving 80/443 and occupy the default dashboard port. Install, reboot, upgrade and remove the sidecar installation. Verify original routes, owner IDs, volumes and proxy config remain intact. Retest regular installation.

### 04. Coolify connector (01)

- [ ] Implement source/coolify.rs against [applications](https://coolify.io/docs/api/endpoints/applications/list-applications) and [shared variables](https://coolify.io/docs/api/endpoints/shared-environment-variables/list-project-shared-envs). Probe capabilities, enumerate teams in scope, projects, environments, servers, services, apps and databases. Capture build/runtime scope, references, domains and automation where available.
- [ ] Accept a token via secure prompt. Bind requests to the approved instance and verified TLS endpoint. Reject cross-origin redirects, unapproved address changes and cloud metadata destinations. Support explicitly configured private networks. Limit time, response size and retries. Discard sensitive response bodies after extracting allowlisted fields.
- [ ] Test pagination, expired token, 403 on one project, rate limiting, masked values and API-only discovery with no runtime access. Report partial coverage. Verify against a pinned live fixture.

### 05. Dokploy connector (01, reuse 04 transport)

- [ ] Implement source/dokploy.rs against the [project](https://docs.dokploy.com/docs/api/project) and [application](https://docs.dokploy.com/docs/api/application) APIs. Map environments, remote servers, applications, databases, mounts, domains, Compose definitions, Stack services, desired replicas and scheduled jobs where exposed.
- [ ] Reconcile runtime tasks to service IDs. Distinguish ordinary Compose, replicated services, global services and multi-node placement. Require manual mapping for unsupported placement, external configs and unavailable Swarm secrets.
- [ ] Repeat 04 transport tests. Replace a task between scans and assert one logical service remains. Test an inaccessible remote node and a stack with several replicas against pinned fixtures.

### 06. Select, plan and export (02, 04, 05)

- [ ] Implement dependencies.rs, mapping.rs and plan.rs. Resolve service aliases, shared storage, variable references and route ownership. For each unselected dependency offer include, retain externally or replace. Group cycles for coordinated startup. Block unresolved dependencies, capacity shortfalls and conflicting domains.
- [ ] Map environments to distinct Hoplet projects by default. Show proposed names, existing target conflicts, disk headroom including backups and staging, memory peaks and outage reasons. Require explicit overrides. Invalidate approval on source drift, target revision changes or selection edits.
- [ ] Add migrate plan and migrate export. Render with hoplet-config, emit redacted report, variable key template and reviewed Compose content. Omit unsafe inline credentials, commands or embedded files when redaction cannot be guaranteed. Mark incomplete exports.
- [ ] Round-trip generated TOML through the parser. Test cycles, shared DB, path collisions, missing secrets, disk exhaustion and a token embedded in a Git URL. Scan the entire export for canaries.

**Gate 1.** Publish separate Coolify and Dokploy assessment guides. Demonstrate scan and export without a Hoplet server, then install privately without interrupting a continuously requested domain. No apply commands advertised yet.

## Release 2 — Move one server safely

### 07. Durable coordinator and API (06)

- [ ] Add SQLite migration_runs, migration_resources, migration_steps, migration_checkpoints and migration_events with foreign keys, unique step keys, monotonic event IDs, lease expiry and optimistic run version. Store encrypted source session handles with expiry. Never persist raw inspection payloads.
- [ ] Implement journal.rs and executor.rs. Persist intent before effects, reconcile actual state after crashes and pause ambiguous steps. Lock affected projects, mounts, services and routes across competing operations. Revalidate permissions, drift and disk before changes. Cancel at safe boundaries.
- [ ] Expose /api/v1/migrations with create, inspect, events and explicit plan, prepare, verify, cutover, rollback and finalize actions. Require Admin for inspection and Owner plus interactive confirmation for host-wide handover, credential access and cleanup. Bind approval to plan digest and target revision. Audit actor, operation and result.
- [ ] Add migration capability negotiation, typed hoplet-client calls, resumable SSE and CLI status. Test duplicate requests, stale approvals, revoked access, concurrent runs, event reconnect and process death on both sides of each effect.

Run states progress from draft to planned, preparing, prepared, switching, verifying, active and finalized. Paused, failed, rolling_back, rolled_back and reconciliation_required retain evidence. A failed verification before switch leaves the source in charge. A failed step after switch follows task 12.

### 08. Recreate deployable apps and stacks (07)

- [ ] Build migration/apps.rs. Preserve Git URL, ref, commit, root, build context, Dockerfile, commands, limits and health checks. Reauthorize Git and registry access. Keep auto-deploy disabled until ownership changes. Preserve a local image by immutable ID for fallback.
- [ ] Preserve compatible Dockerfile, image, Railpack and static settings. Test Nixpacks conversion in isolation. Offer image-only adoption if rebuild fails and display the remaining source dependency.
- [ ] Import original Compose files with service names, aliases, external volumes and environment precedence. Inspect overrides, relative files, privileged options and generated platform variables. Block unsupported semantics. Never silently flatten a stack. Import secret values only on approved preparation into the vault.
- [ ] Verify with a private monorepo, an offline image, a failed conversion and a multi-service Compose stack. Deploy a second commit and confirm a single webhook delivery produces one deployment.

### 09. Managed databases and external dump import (07)

- [ ] Start with PostgreSQL in migration/database.rs. Probe version, roles, grants, extensions, locale, space and consistency requirements. Stream a logical dump into an isolated managed target. Handle globals separately with explicit privilege mapping. Treat uploaded dumps as untrusted and restore without host or production privileges.
- [ ] Add distinct tested adapters for MySQL, MariaDB, MongoDB and Redis. Check collations, routines, events, users, authentication databases and persistence modes as applicable. Keep Redis import disabled until version-specific RDB/AOF recovery tests pass. Expose external file import independently of migration.
- [ ] Offer same-host volume reuse only for verified image, engine version, layout, UID, permissions and shutdown compatibility after proving a separate recovery copy restores. Refuse automatic upgrades or concurrent writers. Keep external DB connections as an explicit alternative.
- [ ] Validate schema, counts at a consistent checkpoint, representative checksums, sequences, indexes, grants and app login. Exercise corrupt dump, incompatible extension, insufficient disk and interrupted restore. Restore a fresh Hoplet backup to another target for every supported engine.

### 10. Transfer ownership and resolve connections (07–09)

- [ ] Implement migration/ownership.rs. Record desired replica counts, restart policies, webhooks, schedules and platform automation. Pause through the owning controller, verify no replacement tasks and drain workers before writers stop. Block unsupported controller operations. Preserve unrelated workloads.
- [ ] Map aliases and parse connection URLs structurally. Preview masked host and credential changes. Preserve escaping, TLS options and database paths. Require confirmation for ambiguous matches. Update vault references and app specs through SpecService.
- [ ] Test a replaced Swarm task, a portless worker, a shared Redis instance and encoded passwords. Assert exactly one active scheduler and no duplicate queue consumption after handover or reversal.

### 11. Rehearse privately (08–10)

- [ ] Add migration/verification.rs. Use isolated networks, copied storage and disposable databases. Default deny outbound traffic, production credentials, host mounts, workers, mail, payments, webhooks and cron. If isolation cannot be established, skip execution and report the gap.
- [ ] Provide private preview endpoints with expiry. Compare status, expected content, redirects, host headers, health and dependency connectivity. Test WebSocket upgrade where configured. Track skipped checks independently from passes.
- [ ] Seed a fixture that attempts outbound email and database writes. Assert no external effect, no public exposure and complete cleanup after expiry or cancellation.

### 12. Switch routing and recover (03, 10, 11)

- [ ] Implement migration/proxy.rs and recovery.rs. Inventory every hostname, path, wildcard, middleware, access rule, header, redirect and certificate requirement including unselected sites. Validate a staged Caddy configuration on private ports. Keep existing proxy forwarding selected routes when supported. Block whole-host switch if any unrelated route would break.
- [ ] Save previous route config and controller state. Freeze writes, drain jobs, complete final data sync, verify consistency and start candidates in dependency order. Switch routing under a host lock, verify DNS, TLS, authentication and application content from outside, then explicitly release writes and enable each automation once.
- [ ] Before writes, restore old routing and ownership after stopping candidates and confirming source data remains valid. After possible writes or schema changes, fence writers, retain both copies and require reconciliation. Record the boundary before releasing writes. Never automatically restore a stale dump.
- [ ] Inject proxy bind failure, certificate failure, missing middleware, task recreation, crash during activation and failure after a destination write. Verify recovery decisions, unrelated sites and data preservation. Finalization revokes source credentials and removes temporary resources only. Source deletion is a separate action.

### 13. Deliver the guided workflow (07–12)

- [ ] Implement interactive hoplet migrate plus scan, plan, export, prepare, verify, cutover, status, rollback and finalize subcommands. Support source selection, run IDs, structured output and resume. Return actionable errors for unmet approvals.
- [ ] Add a server-scoped migration view to web and Desktop with onboarding entry points. Share source selection, inventory tree, dependency decisions, route diff, outage summary, progress and history. Use shared Stepper, JobChip, KeyReveal, FileUpload and ConfirmDialog. Follow app-ui-architecture and repository UI checks. Keep Desktop tokens in native storage.
- [ ] Test keyboard completion, screen-reader status, narrow layouts, old-server capability fallback, reconnect, partial selection and cancelled approval. Confirm the same run resumes across CLI, web and Desktop without repeating effects.

**Gate 2.** Run the product contract on both platforms. Reboot with the old controller disabled in a disposable VM. Confirm deploy, backup, restore, worker uniqueness, HTTPS and a representative upload. Publish engine-specific support only for passing combinations. Include rollback drills before and after writes.

## Release 3 — Move to another host

### 14. Pair endpoints and transfer files (07, 09)

- [ ] Add migration/transfer.rs. Use an operator-authorized source helper with a short-lived destination-bound session. For remote Linux discovery support verified SSH host keys and explicitly scoped paths. Keep transfer bytes off the Desktop and web processes.
- [ ] Precopy named volumes and bind mounts into staging. Preserve numeric ownership, permissions, links and required metadata. Reject escaping paths, special files and unsupported ownership mappings. Use authenticated encrypted streams, bounded chunks, resumable manifests, destination quotas and integrity checks. Exclude live database directories.
- [ ] Run final delta under a write freeze including deletions within staging. Verify hashes and atomic promotion. Test changed files, sparse files, interrupted transfers, hostile archive paths, disk exhaustion and expired pairing. Verify original data remains untouched.
- [ ] Add optional encrypted portable bundles for offline moves with versioned manifests and separate inspection. Reuse reviewed snapshot encryption primitives without changing Hoplet snapshot or off-site backup formats. Test wrong passphrase, truncation and restoration on a clean server.

### 15. Coordinate remote cutover (12–14)

- [ ] Map source hosts to paired Hoplet targets in Desktop. Validate architecture, registry access, private networking, reachable dependencies and destination capacity. Use one child run per destination with a shared barrier for dependent services.
- [ ] Rehearse on destination, show exact DNS changes and prior records, allow operator-managed DNS and verify external resolution. Keep old endpoints fenced or forwarding during cache expiry. Document rollback limits while clients reach both addresses.
- [ ] Simulate stale DNS, one offline destination, interrupted final sync and slow clients. Verify only one writable origin and no premature source cleanup.

**Gate 3.** Move a two-host fixture with uploads, private images and a database. Interrupt and resume it. Compare rows, file hashes and routing after source isolation. Record observed transfer time and write outage separately.

## Release 4 — Advanced features, independently gated

### 16. Replication-assisted databases (09, 15)

- [ ] Pilot PostgreSQL only. Validate replication permissions, supported objects, WAL retention budget, DDL freeze and sequence synchronization. Monitor lag and abort before exhausting disk. Fence source writes, capture final position and verify target catch-up before promotion.
- [ ] Test stalled replication, missing tables, sequence drift and post-promotion failure. Require reconciliation after new writes. Add other engines only with equivalent engine-specific drills.

### 17. Complex infrastructure and remaining settings (05, 15)

- [ ] Extend mapping for multi-node Swarm placement, overlays, replicas, configs and secrets. Produce an explicit per-host conversion plan. Keep unsupported availability semantics blocked. Add adapter contract fixtures before expanding to Portainer, CapRover or Easypanel. Keep Kubernetes a separate design.
- [ ] Recreate compatible backup schedules, cron, alerts, registry and object storage connections after reauthorization. Offer reviewed team invitations and least-privilege role mapping. Never import sessions, hashes or platform keys. Archive optional redacted historical logs separately with access controls and retention.
- [ ] Test unsupported placement, identity collisions, role escalation, missing credentials, duplicate schedules and historical secret canaries.

### 18. MCP and repeatable rehearsals (13, 15)

- [ ] Add migration_scan, migration_inspect, migration_plan, migration_export, migration_prepare, migration_validate, migration_execute, migration_verify and migration_rollback in hoplet-mcp/tools.rs and ops. Declare min_role, local paths and remote-required parameters. Keep host-wide approvals interactive. Return opaque IDs for pending approvals.
- [ ] Reuse the same executor and support repeatable isolated rehearsal from a saved plan after drift checks. Test remote OAuth role ceilings, local path rejection, approval replay, untrusted source text and secret exclusion. Regenerate MCP reference.

### 19. Publish evidence and migration guides (each gate)

- [ ] Add docs/content/docs/platform migration guides and sidebar entries. Cover prerequisites, exact supported versions, operator permissions, token revocation, residual dependencies, downtime, troubleshooting, recovery and cleanup.
- [ ] Add /migrate and source pages for Coolify, Dokploy and Docker Compose as their gates pass. Add Portainer only once validated. Use GitHub release installer URLs. Test links, CLI examples and a clean-machine walkthrough.
- [ ] Record a sanitized release report with discovered versus accounted resources, manual interventions, recovery outcomes, measured outage and first successful redeploy. Keep reports local. Any new telemetry needs separate schema and notice review.

## Verification checklist

Run the applicable suites for each change. Capture real exit codes. Keep the migration fixture suite opt-in and refuse non-disposable targets.

```bash
cargo test -p hoplet-migrate
cargo test -p hoplet-server
cargo test -p hoplet-cli -p hoplet-client -p hoplet-mcp
cargo test -p hoplet-desktop
cargo test
bash -n packaging/install.sh
pnpm gen:api
node docs/scripts/sync-api-reference.mjs
node docs/scripts/sync-mcp-reference.mjs
pnpm --filter @hoplet/ui typecheck
pnpm build:web && pnpm lint:web
pnpm build:desktop
pnpm validate:docs && pnpm typecheck:docs
```

- [ ] Add scripts/e2e/migration/run.sh in 01 with explicit disposable target checks and source, scenario and fault selectors. Run each gate on pinned versions and archive sanitized results.
- [ ] Require zero unaccounted resources, zero secret canaries in artifacts, zero duplicate side effects and zero silent route or data losses. Unknown verification results block independent status.
- [ ] Review generated diffs and confirm regular install, adoption, snapshots and off-site recovery still pass. Publish known gaps beside each supported scenario.
