# Migration offline fixture validation

`run.sh` runs the existing migration tests with recorded fixtures, fakes and installer stubs. It needs no live host, Docker or Podman daemon, registry or remote service.

```bash
scripts/e2e/migration/run.sh
```

Cargo runs with `--offline --locked`. Populate the dependency cache first with `cargo fetch --locked` if needed.

It exits non-zero if any step fails or if a selector runs no tests.

## Mock coverage (run by `run.sh`)

| Step | Covers | Command |
| --- | --- | --- |
| Platform APIs | Coolify and Dokploy mock responses, authentication and redaction | `cargo test -p hoplet-migrate --lib` |
| Scanner | Synthetic container fixtures, missing-field handling, canary redaction, runtime classification | `cargo test -p hoplet-migrate --test inspect_canary --test inspect_missing_fields --test inspect_runtimes` |
| Transfer (Linux) | Local staging, resume, quotas, corruption and final delta | `cargo test -p hoplet-migrate --test transfer` |
| Planner | Inventory to plan, digests, blocking rules, TOML export | `cargo test -p hoplet-migrate --test plan` |
| CLI scan | `hoplet migrate` scan output against a fake platform | `cargo test -p hoplet-cli --test migration_scan` |
| CLI drafts | Preview, confirmation and rollback | `cargo test -p hoplet-cli --test migration_apps` and `cargo test -p hoplet-cli --lib commands::migrate_journal::apps::tests` |
| CLI staging (Linux) | Upload confirmation, interruption and resume | `cargo test -p hoplet-cli --test migration_stage_files` |
| CLI import | PostgreSQL uploads and interrupted responses | `cargo test -p hoplet-cli --test database_import_cli` |
| CLI journal | `hoplet migrate` list, status and events against a fake server | `cargo test -p hoplet-cli --test migration_journal` |
| Server journal | Lifecycle, locks, approvals and rollback with fake executors | `cargo test -p hoplet-server --bin hoplet-server migration::tests` |
| Destination sessions (Linux) | Owner access, expiry, session closure and verified staging | `cargo test -p hoplet-server --bin hoplet-server routes::transfers::tests` |
| App preparation | Private drafts, recovery and rollback | `cargo test -p hoplet-server --bin hoplet-server migration::apps` |
| Database import | Mock PostgreSQL restore, validation and cleanup | `cargo test -p hoplet-server --bin hoplet-server database_import` |
| Installer stubs | `--migration` flags and conflicts with stubbed `docker`, `systemctl`, `ss` and friends | `bash scripts/test-install-migration.sh` |

## Not covered here (future live gates)

These need a real host or engine and are not implemented yet. Adding one should not change `run.sh`:

- Scanning a live Docker, Podman, Coolify or Dokploy host.
- A real migration of a disposable server, including cutover and rollback.
- Installing `--migration` on a real VM.

Keep live gates in their own scripts, opt-in, and out of `run.sh`.
