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

## Opt-in Coolify and Dokploy labs

Use fresh disposable VMs for each platform and scenario. Never point this at an existing control plane. Use a private network with no public access to the lab ports. The script requires Bash, curl, jq, a terminal and the built CLI. It prompts for the source token and every destination change. Keep the CLI paired as Owner on the selected loopback destination. API automation tokens cannot approve a change.

1. Publish the contents of [fixture](fixture/) at the root of a disposable HTTPS Git repository with a Dockerfile build. For the image case, build that same directory and publish it to a disposable registry under a unique tag. Use a public read-only fixture without credentials.
2. In Coolify create a Git application from that repository. In Dokploy create a Docker image application using the tagged image. Repeat with the source types exchanged. Use one replica, port 80, a single HTTP domain `fixture.example.com`, no mounts, jobs, custom commands or environment variables. Deploy and check that the source serves `hoplet-migration-fixture`. Keep the original platform proxy running. Record the native application ID and create a read-only platform token with complete inventory access.
3. Install a fresh Hoplet target using `--migration --docker` or `--migration --podman`. Pair the CLI, create an empty project and read its spec once. Use the actual ports from the installed environment file. Start a dedicated Caddy process on the target using the following Caddyfile, substituting the admin and HTTP ports. The baseline response identifies the original ingress independently of the application body. Use the same host network as Hoplet. Never use the source platform's admin API.

```caddyfile
{
    admin 127.0.0.1:2019
    auto_https off
}
http://fixture.example.com:18080 {
    respond "source-fixture"
}
```

4. Run the gate on the target for each scenario on a fresh installation. Replace the example URL, app ID, project and ports. The source must have a trusted HTTPS certificate. Inspect the printed plan before confirming. For the failure scenario, stop only the target fixture container when prompted and leave the source serving. The gate expects the second check to fail, the original ingress to return and the run to settle.

```bash
export HOPLET_MIGRATION_LAB=disposable SOURCE_URL=https://coolify.lab.example.com
export SOURCE_ID=app-id PROJECT=empty TARGET_PORT=7460 INGRESS_PORT=18080
scripts/e2e/migration/live.sh coolify rollback
# Repeat on separate labs with failure and finalize, then with Dokploy.
scripts/e2e/migration/live.sh dokploy failure
```

5. Check the source URL independently throughout, inspect the journal evidence in the printed private directory and record platform versions. If interrupted, inspect the run and roll back before tearing down the disposable lab. A finalized run requires independent recovery. Destroy the lab and revoke temporary credentials. These gates do not change DNS or test production TLS, volume promotion or database replication.
