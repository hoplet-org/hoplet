# M12 — Managed Databases & Database Backups

**Audit base** `ddc82a5` · **Date** 2026-12-12 · **Scope** Managed database provisioning, connection, lifecycle, resource metrics and on-demand database dumps across Server/API, shared client, CLI, MCP, Web and native Desktop. Server snapshots are M13.

## 1. Summary Scorecard

| Rubric dimension | Score | Evidence |
| --- | :---: | --- |
| First-time & happy-path ergonomics | 4/5 | All five engines reached Running. A second container on the project's network queried PostgreSQL through the generated URL. |
| Error, empty & recovery states | 3/5 | Invalid versions and naming conflicts explain what to change. A stopped database rejects backups with a next step. Image pulls can hold Starting for minutes with no visible phase. |
| Cross-surface parity & consistency | 3/5 | Manual lifecycle and backup management are broadly available. Desktop hides Redis downloads. MCP covers metadata and operations and lacks direct binary download. |
| Scope & safety boundaries | 3/5 | Resource-scoped actions and project-scoped names are consistent. Restore confirmations overstate what gets replaced. |
| Latency, feedback & real-time freshness | 3/5 | Web polls accountably during startup and dumps. Desktop can offer Start during provisioning. |
| Code-to-UX integrity | 3/5 | The Web list adapts cleanly to narrow screens. The Desktop Redis backup is marked successful and offers only Delete. |
| **Overall UX heuristic score** | **3.2/5** | Arithmetic mean, rounded to one decimal. |

## 2. Live Verification & Test Execution Log

The audit used a disposable Rig organization, one project, a temporary data directory and CLI config, and five uniquely owned Docker containers/volumes. Rig listened on `127.0.0.1:49112`. The current-build phase used Local dashboard access and an unused Caddy admin port. No external database or proxy was required. Initial discovery and the first Web layout captures used a pre-existing development binary and an isolated headless browser, before the T3 preview session. The rebuilt server and CLI were used for the subsequent lifecycle, restore checks, T3 preview, and native Desktop session. The Desktop frontend build and Rust checks ran separately under the audit supervisor.

| Journey or check | Execution and result |
| --- | --- |
| Workspace checks | Supervisor ran `cargo test` (236 passed), `cargo test -p rig-desktop` (20 passed), `pnpm --dir apps/desktop build` (passed with a >500 kB chunk warning), `bash -n dist/install.sh` (passed), and `cargo build --locked -p rig-server -p rig-cli` (passed). Relevant default-workspace tests cover engine tooling, database startup recovery and encrypted backup round-trip. |
| Provisioning and recovery | `rig db engines` returned all five engines. PostgreSQL 17, MySQL 8.4, MariaDB 11.4, Redis 7.4 and MongoDB 8.0 reached Running. PostgreSQL 99 was rejected with the offered versions. A duplicate database name within the project was rejected with an instruction to choose another database name. On audit server restart, Redis remained Running and interrupted creates surfaced Failed. Retrying those fixtures led to Running. |
| Connection | Piped `rig db url audit-pg` privately into a separate one-shot PostgreSQL client container on the project's Docker network. The client resolved the database alias, authenticated, and read the expected value 17. CLI printed a separate loopback address in `db show`. App environment injection and outside-host connection were source-reviewed only. |
| Start / stop | Stopped the PostgreSQL fixture, attempted a dump, and got “Start it to take a backup”. Volume persistence was verified by reading the original tables after database and audit server restart. Deleted the Redis dump and confirmed the backup list was empty, then removed the Redis database and verified it could no longer be resolved. |
| PostgreSQL backup | Created a 1.2 KB dump with `rig backup create audit-pg --wait`, downloaded it using the server-suggested filename, and verified a PostgreSQL custom archive. On the rebuilt server, restore changed `public.m12_marker` from 99 back to 17 and retained `public.m12_after` with value 71. Both tables were in the same schema. |
| MySQL, MariaDB and MongoDB | Independently inserted a marker, created an `ok` dump, changed the marker, added a table or collection in the same database, and restored. MySQL 8.4, MariaDB 11.4 and MongoDB 8.0 each returned 17 for the backed-up object and 71 for the post-backup object. |
| Redis | Created an `ok` 212-byte backup. CLI download wrote an RDB file and the restore command returned “this backup cannot be restored”. T3 preview downloaded the same 212-byte RDB. Native Desktop displayed status `ok` and Delete only. |
| MCP | Initialized a fresh stdio session, checked the nine database and backup tools in `tools/list`, and called `list_databases` and `list_backups` against the same database and backup rows. Also created, restored and deleted a separate PostgreSQL dump via MCP. MCP lacks a DB engine listing, connection URL/reveal, and binary download tool. MCP database lifecycle mutations were traced through dispatch source. |
| Web and Desktop | Web list captured in Light/Dark and at 375×812. T3 preview confirmed the Redis backup and browser download. Native Tauri paired using a disposable account with a separate Xvfb, home, XDG data and D-Bus session. Inspected both themes and expanded Redis backups. The PostgreSQL native save dialog and UI copy-to-clipboard were source-reviewed. |
| Remaining coverage | Podman, actual browser/desktop offline transitions, permissions by role at runtime, concurrent request stress, and large or interrupted downloads were source-reviewed or left untested. CLI database metrics returned a typed series response. The report identifies source-derived findings separately. |

All five databases and the project network were removed. The dedicated Rig server, Xvfb and browser session were stopped, and the fixture files and test download were deleted.

### Screenshot carousel

````carousel
![Web databases, 1440×900 light](./m12-shots/01-web-databases-1440-light.png)

![Web databases, 1440×900 dark](./m12-shots/02-web-databases-1440-dark.png)

![Web databases, 375×812](./m12-shots/03-web-databases-375-light.png)

![Web Redis backup exposes Download and explains the restore limitation](./m12-shots/04-web-redis-backup.png)

![Native Desktop databases, 1440×900 dark](./m12-shots/05-desktop-databases-1440-dark.png)

![Native Desktop successful Redis backup with only Delete](./m12-shots/06-desktop-redis-backup-dark.png)

![Native Desktop databases and expanded Redis backup, 1440×900 light](./m12-shots/07-desktop-databases-1440-light.png)
````

## 3. What's Working Well

- The engine catalog supplies valid versions and ports. The Web create form consumes that catalog, and server validation rejects unsupported versions with the available choices. [Server catalog](../../crates/rig-server/src/databases.rs#L42) · [Create route](../../crates/rig-server/src/routes/databases.rs#L152) · [Web create form](../../web/src/components/app/new-database-dialog.tsx#L27)
- The project is the DNS boundary. Managed containers use a project network and a slug alias. Web labels the copied address “Internal address”. Connection disclosure returns credentials separately from a normal list response. [Provisioning](../../crates/rig-server/src/databases.rs#L268) · [Web list](../../web/src/routes/_app/databases/index.tsx#L113) · [Reveal route](../../crates/rig-server/src/routes/databases.rs#L402)
- Web delete requires typing the database name and explicitly includes all backups. The server refuses deletion while provisioning or dumping and preserves the database volume on ordinary Stop. [Web delete](../../web/src/routes/_app/databases/index.tsx#L324) · [Server stop](../../crates/rig-server/src/routes/databases.rs#L299) · [Server delete](../../crates/rig-server/src/routes/databases.rs#L336)
- The Web backup sheet keeps the action beside the resource and separates Download from Restore. The native Desktop file-save path routes through Rust and the shared streaming client. [Web backup row](../../web/src/components/app/backups-sheet.tsx#L149) · [Desktop save handler](../../apps/desktop/src/components/DatabasesView.tsx#L280) · [Native command](../../apps/desktop/src-tauri/src/commands.rs#L2422) · [Shared client](../../crates/rig-client/src/lib.rs#L678)
- The 375×812 table keeps the name, status and row actions visible with no orphan cells or horizontal scrolling in the captured layout. Desktop sorts the resource list by workload state and keeps the running count near the heading. [Web table](../../web/src/routes/_app/databases/index.tsx#L113) · [Desktop sorting](../../apps/desktop/src/components/DatabasesView.tsx#L207)

## 4. Issues Found

### P0 Blocker

None observed under the exercised conditions.

### P1 High UX Friction

**1. Desktop prevents users from downloading successful Redis dumps** · Desktop

- **Evidence and reproduction** Create a Redis dump, wait for `ok`, then expand Backups in Desktop. The row displayed a 212-byte dump and offered Delete. Web downloaded the same dump, and CLI verified it as an RDB. The server exposes `status=ok` and `restorable=false` for this case. Desktop places both Download and Restore inside the `restorable` branch.
- **Impact** Desktop users cannot complete the only supported retrieval workflow for Redis and may assume the backup is unusable.
- **Fix** Show Download for a successful backup, gate Restore separately on `restorable`, and add “Redis backups are download-only” as in Web. Verify native save success and the action matrix with a successful Redis dump. [Desktop backup row](../../apps/desktop/src/components/DatabasesView.tsx#L678) · [Web backup row](../../web/src/components/app/backups-sheet.tsx#L149) · [Server backup capabilities](../../crates/rig-server/src/routes/databases.rs#L433)

**2. Restore wording overstates what gets replaced** · Server/API, Web, Desktop, CLI

- **Evidence and reproduction** Back up a database containing a marker, change it, add another object and restore. The marker reverted and the new table or collection remained in PostgreSQL 17, MySQL 8.4, MariaDB 11.4 and MongoDB 8.0. PostgreSQL uses archive-scoped `pg_restore --clean`. MySQL and MariaDB replay dump SQL. MongoDB uses `mongorestore --drop` with the archive. The API handler describes restore as “replacing the current data”. The Web warns “Everything … will be replaced”, the CLI says “REPLACE all current data”, and Desktop says “Any data written since this backup was created will be lost.”
- **Impact** Operators can believe they recovered an exact pre-incident database state even when later schema objects and their data remain.
- **Fix** Describe what each engine applies from the dump and warn that database objects created later can remain. Use the same wording in API documentation and user-facing confirmations. If Rig introduces a clean-target restore, give it a separate preview and confirmation. [Engine commands](../../crates/rig-server/src/backups.rs#L31) · [API handler](../../crates/rig-server/src/routes/databases.rs#L628) · [Web confirmation](../../web/src/components/app/backups-sheet.tsx#L224) · [Desktop confirmation](../../apps/desktop/src/components/DatabasesView.tsx#L697) · [CLI confirmation](../../crates/rig-cli/src/commands/backup.rs#L139)

### P2 Polish / Parity

**3. Desktop offers Start during a start already in progress** · Desktop, Server status

- **Evidence and reproduction** While the fixture pulled images, the Desktop list showed `creating` and rendered Start on the same three rows. Desktop treats every state other than `running` as startable. The API start transition admits `stopped` and `failed`. The Web action explicitly disables Start during `creating`. The screenshot records the enabled control. No duplicate Start was required to prove the contradictory cue.
- **Impact** The interface invites a redundant action during the longest provisioning phase. The Desktop start toast also reads “Started” immediately after a request is accepted.
- **Fix** Render a disabled “Starting…” state, change the acceptance toast to “Starting”, and show Ready only on transition to Running. Exposing pull and initialization phases would make waits easier to interpret. [Desktop action branch](../../apps/desktop/src/components/DatabasesView.tsx#L476) · [Desktop toast](../../apps/desktop/src/components/DatabasesView.tsx#L225) · [Web action](../../web/src/routes/_app/databases/index.tsx#L196) · [Server transition](../../crates/rig-server/src/routes/databases.rs#L265) · [Pull sink](../../crates/rig-server/src/databases.rs#L280)

**4. Desktop's database-delete prompt omits backups from the blast radius** · Desktop

- **Evidence** The prompt names the container, volume and records. The API also removes stored dumps and cascades their rows. Web already spells out the backup loss and requires the database name. This finding comes from source review.
- **Impact** A Desktop operator can confirm expecting that historical backups remain available on the same server.
- **Fix** Include locally stored backups in the warning and apply the typed-name guard used in Web. [Desktop prompt](../../apps/desktop/src/components/DatabasesView.tsx#L510) · [Server destroy route](../../crates/rig-server/src/routes/databases.rs#L336) · [Web typed confirmation](../../web/src/routes/_app/databases/index.tsx#L344)

**5. An interrupted CLI or Desktop download can leave the final path looking complete** · Shared client, CLI, Desktop

- **Evidence** Shared streaming download creates the selected final path before receiving all chunks and returns an error if transfer fails. No temporary destination or failure cleanup is present in this path. Native Desktop invokes the same method. This is source-derived. No transport interruption was induced.
- **Impact** A partial dump can be mistaken for a valid copy later. An existing file at the selected location can be truncated before the new transfer finishes.
- **Fix** Write to a sibling temporary file and atomically finalize only after EOF and any known length check. Preserve an existing destination on failure. [Shared download](../../crates/rig-client/src/lib.rs#L678) · [Native call](../../apps/desktop/src-tauri/src/commands.rs#L2422)

## 5. Cross-Surface Parity Matrix

| Capability | Server/API and shared client | CLI | MCP | Web | Native Desktop |
| --- | --- | --- | --- | --- | --- |
| List and provision | Version catalog, project validation and async Create | `db engines`, `db create --wait` | List and create, with no engine/version discovery tool | Project/engine/version dialog | Project/engine/version dialog with local fallback |
| Address and app wiring | Project DNS alias, host loopback port, audited reveal | `db url`, `db connect` | Address metadata from List, no credential reveal | Internal address copy and Connection details | Credentials and quick command copy, inline host port |
| Start, stop and delete | Server status guards, role checks and persisted volume on Stop | Explicit commands and delete prompt | Individual tools | Row menu, typed Delete | Inline controls and confirmation |
| Backup create and list | Async engine-native dump, newest 100. Create requires a running database with no active dump, restore, or delete. | `backup create --wait`, `backup ls` | Create/List tools | Sheet with status polling | Expand rows with polling and manual refresh |
| Download | Ready dump streams with attachment metadata and filename | Default filename or `-f` | No DB dump download tool | Browser download including Redis | Native save via shared client. Redis Download missing |
| Restore and delete dump | Restore for PostgreSQL, MySQL, MariaDB and MongoDB. Redis download-only | Confirmation and engine error | Restore/Delete tools | Confirmation and engine-aware actions | Confirmation and engine-aware Restore |
| Resource metrics | Shared database metrics endpoint | `metrics db:<target>` | `get_metrics` for database | No dedicated database metrics control on this list | Inline resource metrics |

The intended boundary is a project-scoped address and a resource-scoped database operation. Restoring a Redis RDB in place is an intentional backend limitation. Losing Redis download in Desktop is accidental. The MCP tool list omits DB dump download and credential disclosure. The audited docs leave the intent of these boundaries unspecified. MCP catalog discovery is a practical gap because callers otherwise guess supported versions. Web's absence of a dedicated database metrics control at its database list is a discoverability and parity gap against Desktop and CLI.

Roles in the server routes permit viewing lists at Viewer, creating, stopping, starting, revealing credentials, and taking dumps at Developer, and destructive deletion and backup download/restore at Admin. Web uses those distinctions for actions. Desktop's DB view receives no per-action role prop. The exercise used an owner and relied on source for role claims and MCP mutation policies. [Server routes](../../crates/rig-server/src/routes/databases.rs#L101) · [Web page actions](../../web/src/routes/_app/databases/index.tsx#L60) · [Desktop props](../../apps/desktop/src/components/DatabasesView.tsx#L53) · [MCP dispatch](../../crates/rig-cli/src/mcp/tools.rs#L1536)

The source trace covered the DB/backup routes and workers, engine list and runtime adapter, database and backup wire types, shared client, CLI resolution and wait loops, MCP schemas and dispatch, Web route and dialogs, and Desktop renderer plus IPC command. Migration lineage includes initial database/backup tables, project DNS and host ports, MongoDB engine support, operation locking and database memory limits. [Initial schema](../../crates/rig-server/migrations/0001_init.sql#L173) · [DNS/port migration](../../crates/rig-server/migrations/0002_databases.sql) · [MongoDB migration](../../crates/rig-server/migrations/0005_mongodb.sql) · [Operation lock migration](../../crates/rig-server/migrations/0013_security_hardening.sql#L24) · [Memory limit migration](../../crates/rig-server/migrations/0023_spec_plan_metadata_and_restart_markers.sql#L6)

## 6. Top 5 Fixes for Maximum UX Impact

1. Expose Desktop Download for every successful dump, including Redis.
2. Align restore confirmations with the engine's object-level behavior.
3. Show a non-actionable Starting state and distinguish request acceptance from readiness.
4. Name backup loss in the Desktop database-delete confirmation.
5. Finalize streamed downloads atomically so a failed transfer preserves the user's prior copy.
