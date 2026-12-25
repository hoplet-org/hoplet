# Hoplet release security review · 25 December 2026

**Release status — local remediation completed for the credential, publication and dependency security findings.** Five Rust maintenance advisories remain. Require a successful hosted run for the intended tag before sign-off.

The original review used revision `20433516`. Remediation is based on updated `main` at `8ed5e374941e6ae3db084b3273b267fdae1d021d` on `security/pre-release-fixes`. That base splits server and Desktop releases and has a different dashboard test inventory. Three Gemini Helium High agents contributed changes. The controller reviewed their diffs and ran independent checks. The November [audit](security-audit-2026-11-22.md) remains historical evidence.

## Remediation status

| Original concern | Change and evidence |
| --- | --- |
| Desktop plaintext storage | **Fixed for new credentials.** [Native storage](../apps/desktop/src-tauri/src/keychain.rs) uses the OS keychain or process memory. No token content is read from or written to the legacy fallback. Settings reports the session count and any legacy file. [Upgrade instructions](content/docs/platform/dashboard-and-rbac.mdx#desktop-token-storage) cover revocation and removal. |
| Older credentials after re-pairing | [Client cache](../apps/desktop/src-tauri/src/connection.rs) rejects stale in-flight inserts. If saving and deleting an older keychain entry both fail, an empty marker prevents reuse after restart. Successful persistence or deletion clears the marker. Tests use a simulated backend, including failure and recovery. |
| Release checks | Both [server](../.github/workflows/release-server.yml) and [Desktop](../.github/workflows/release-desktop.yml) call [CI](../.github/workflows/ci.yml) and [security](../.github/workflows/security.yml) at the caller revision. Build and publication depend on both. Only publication gets repository write access. The publishing job verifies provenance against the repository, workflow, ref and SHA. Server publication additionally checks the archive checksum. |
| Two moderate minimatch advisories | **Removed.** The dashboard only needed the CSS. The [vendored stylesheet and license](../apps/web/src/vendor/shadcn/) match shadcn 4.23.0. Removing the CLI removed the affected [glob](https://github.com/advisories/GHSA-g3hv-75wg-m249) and [escaping](https://github.com/advisories/GHSA-c859-jr93-m5j4) dependency path. Both pnpm audits cover development and production dependencies and block at moderate severity. |
| GLib iterator unsoundness | **Backported.** GTK 3 requires glib 0.18. The [local patch](../vendor/glib/HOPLET.md) applies the upstream mutable output pointer fix for [RUSTSEC-2024-0429](https://rustsec.org/advisories/RUSTSEC-2024-0429.html). The vendored sources were compared against the checksum-verified crate. A [Linux test](../apps/desktop/src-tauri/tests/glib_compat.rs) covers both iterator directions. A path dependency needs manual upstream monitoring even when cargo-audit does not report it. |
| Four yanked versions | **Updated.** serde, serde_core and serde_derive now resolve to 1.0.230 and pin-project-lite to 0.2.19. The release audit rejects unsound and yanked dependencies. |
| Chrono | **Direct usage removed.** Shared [timestamp functions](../crates/hoplet-api/src/lib.rs) use time with fixed millisecond UTC output. Tests cover offset normalization, lexical ordering, out-of-range conversion and historical off-site backup names. The lockfile still records the optional serde_with dependency. The locked all-target workspace tree reports no active Chrono path. |

### Remaining work and ownership

- **Desktop maintainers** should remove the GLib patch once the GTK dependency tree supports glib 0.20 or newer. Review [proc-macro-error](https://rustsec.org/advisories/RUSTSEC-2024-0370.html) 1.0.4 with that upgrade. It is a build dependency of GTK and GLib macros.
- **Desktop maintainers** should track the Tauri notification and opener plugins through their zbus 6 migration. The zbus 5 tree still uses [zbus_names](https://rustsec.org/advisories/RUSTSEC-2026-0371.html) 4.3.5, [zvariant](https://rustsec.org/advisories/RUSTSEC-2026-0370.html) 5.15.1 and [zvariant_derive](https://rustsec.org/advisories/RUSTSEC-2026-0372.html) 5.15.1. Forcing zbus 6 would require plugin API changes.
- **Release maintainers** should recheck the optional [chrono](https://rustsec.org/advisories/RUSTSEC-2026-0543.html) entry on each lockfile update. No RustSec warning was suppressed. Record acceptance or resolution of outstanding maintenance risk before tagging.
- **Operators upgrading Desktop** must revoke old device tokens and remove any legacy file. The app deliberately leaves pre-existing user files untouched. A locked keychain can still contain a previous credential even when local reuse is blocked.

## Local verification

The implementation tested was committed as `be4c322`. The previous commit `52032eb` isolates the vendored dependencies for review.

| Check | Result |
| --- | --- |
| Rust | `cargo test --locked` passed 329 tests. `cargo test --locked -p hoplet-desktop` passed 31, including the Linux iterator test. A combined `cargo test --locked --workspace` rerun passed all 360 with zero ignored. |
| Frontends | Both production builds and dashboard lint passed. All 26 dashboard tests and three Desktop storage presentation tests passed. |
| Dependencies | cargo-audit 0.23.0 checked 693 locked dependencies against RustSec bc59f0e1a. Zero vulnerabilities, unsoundness warnings or yanked versions. Five unmaintained entries as detailed above. Root and docs pnpm audits reported zero known vulnerabilities. |
| Release checks | Actionlint passed. All 11 external action pins matched upstream refs. Local fixtures exercised missing, empty, duplicate and valid artifact sets, plus successful and rejected attestation commands with a mock CLI. No GitHub Release was created. |
| Code quality | Rust formatting and workspace Clippy correctness checks passed with nonblocking compiler and lint warnings. Bash syntax checks passed for the installer, top-level and E2E scripts. |
| Public docs | Production build, typecheck and validation passed. The validator checked 34 pages and 108 internal links and anchors. |
| Docker integration | `scripts/e2e.sh` passed 254 checks, including authentication, deployment, rollback, network access, databases, backups, CLI and MCP. |
| Recovery | `scripts/e2e/offsite-backups.sh` passed 18 checks with disposable PostgreSQL and SeaweedFS containers, including an outage, loss of a local backup and restoration on a second server. Every row matched. |

The container runs used Docker. Rootless Podman and external cloud buckets were not exercised.

Hosted publication, external repository protection settings and signed macOS and Windows packages were not exercised. The local checks do not establish ASVS compliance or replace validation on each supported OS. Keep sensitive evidence in the [private reporting process](../SECURITY.md).

## Original control evidence

The following source line references and test observations belong to the original review revision `20433516`. Use the remediation table above for the current status.

Paths in this table start at `crates/hoplet-server/src/` unless prefixed with the repository root marker `/`. “Passed” refers to existing regression tests run locally. “Source” means a configuration or call was inspected.

| Boundary | Evidence | Remaining release check |
| --- | --- | --- |
| Browser and proxy | Passed forwarded IP and origin scheme checks in `auth.rs:855,868`, LAN bridge exclusions in `access.rs:488` and restricted proxy routes in `proxy.rs:1225`. | Confirm the actual Caddy configuration and peer addresses for public, LAN, Tailscale and local installations. |
| Account and devices | Passed reset, session clearing and audit checks in `main.rs:712`. Pairing test in `routes/devices.rs:543,871–911` checks revocation on an open event stream and denied subsequent access. | Confirm the same lifecycle for active terminals and app logs. Source shows role rechecks in `routes/terminal.rs:226`, `routes/apps.rs:2437,2672` and `routes/events.rs:96`. |
| Remote MCP and OAuth | Passed PKCE, replay, refresh and revocation tests in `routes/oauth.rs:890`, redirect matching in `oauth.rs:1396`, disabled/headless handling, role changes and policy checks in `routes/mcp_http.rs:1298,1493,1919`. | Confirm registered client behavior, role changes and audit records with the intended HTTPS domain and client versions. |
| Configuration and tools | Passed secret reference checks in `/crates/hoplet-config/src/secrets.rs:213`, environment overwrite protection in `/crates/hoplet-mcp/src/tools.rs:2073` and snapshot consent in `/crates/hoplet-cli/src/mcp/local.rs:309`. | Verify approval and conflict handling for the same project mutation through dashboard, CLI and MCP with synthetic data. |
| Builds and runtime | Passed build context checks in `runtime/docker.rs:1977,2007` and Compose file selection in `compose.rs:1156`. Source sets PID limits, NET_RAW removal and no-new-privileges in `runtime/docker.rs:765–767,862–866`. | Inspect effective Docker and Podman settings on disposable hosts. Check Compose separately. Do not infer its settings from the Docker host configuration. |
| Host service | Source in `/packaging/hoplet.service:10–39` declares a dedicated account, restrictive umask, filesystem protections and empty capability sets. | Capture the effective unit including engine drop-ins. Review engine access separately from service capabilities. |
| Backups and snapshots | Passed command-line secret handling in `backups.rs:708`, independent recovery and API protection in `offsite_tests.rs:323,632`, rollback and re-encryption in `snapshot.rs:3094,3144`. Interactive checks in `routes/backup_storage.rs:59,83,111`. | Exercise the real storage provider with disposable data, restore onto a clean host, compare data and confirm target identities are preserved. |
| Native trust | Passed pin mismatch tracking in `/crates/hoplet-client/src/tls.rs:370`. Source in `/apps/desktop/src-tauri/tauri.conf.json:27` limits connections to IPC and scripts to self. | Verify packaged webview policy, certificate rotation and credential persistence on Linux, Windows and macOS. |

## Review references

Use [OWASP ASVS 5.0.0](https://asvs.owasp.org/) for control coverage and [NIST SSDF 1.1](https://csrc.nist.gov/pubs/sp/800/218/final) for release evidence. Compare OAuth behavior with [RFC 9700](https://www.rfc-editor.org/rfc/rfc9700.html) and [MCP authorization](https://modelcontextprotocol.io/specification/2026-07-28/basic/authorization). Consult the [OWASP Docker guide](https://cheatsheetseries.owasp.org/cheatsheets/Docker_Security_Cheat_Sheet.html) and [Tauri CSP guide](https://v2.tauri.app/security/csp/) when checking installed configurations. The [OpenAI security best practices skill](https://github.com/openai/skills/blob/main/skills/.curated/security-best-practices/SKILL.md) was consulted as an external reference. No external skill was installed.
