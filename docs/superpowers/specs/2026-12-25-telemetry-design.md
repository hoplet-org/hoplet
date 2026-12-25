# Telemetry

Status: approved and built on `feat/telemetry` (2026-12-25). Not deployed: see "Before release".

## Goal
Learn how Hoplet is used, where new users get stuck, and what breaks, from every part of Hoplet, for
free. On by default, with a plain notice before anything is sent and a switch that really stops it.

## Non-goals
Session replay, click tracking, following one server or person over time, marketing use, live alerts.

## Failure even if it works
- Something is sent before a person could have seen the notice.
- A name, domain, email, IP, URL, path, env var, commit, log line or raw error message is sent.
- Telemetry slows, blocks or fails a command, a deploy or a server start.
- "Off" still sends something, including an "opted out" event.
- The public field list and the code disagree.

## Notice
Same words everywhere, normal text size and colour, in the flow rather than in a footnote:

> Hoplet sends anonymous usage counts and error codes to help improve it.
> Turn off: `HOPLET_TELEMETRY=off` · What's sent: <docs link>

| Where | Form |
| --- | --- |
| Interactive installer | Printed in the final summary |
| Dashboard | Dismissible bar for owners and admins, on `/setup` completion and after upgrading: **Turn off** · **What's sent** · **OK** |
| Desktop | Same bar on first run |
| CLI | Printed to stderr once, only on a terminal |

The 24-hour wait starts when one of these is actually displayed, separately for the server, CLI and
Desktop. An unattended install or a CI run displays nothing to anyone, so it does not start the wait;
the first dashboard or CLI visit does. `CI=true` turns CLI telemetry off. Adding a new kind of data
raises `NOTICE_VERSION`, which shows the notice again and restarts the wait.

## Turning it off
First match wins:
1. `DO_NOT_TRACK=1`, or `HOPLET_TELEMETRY=off|0|false`: off, and the UI switch shows it is locked.
2. The saved choice: Settings switch (server: `require_interactive`, admin or owner; Desktop: App
   Settings) or `hoplet telemetry off`.
3. On, once the wait has passed.

Off stops counting as well as sending, and deletes unsent counts. `install.sh` accepts
`--no-telemetry`, `HOPLET_TELEMETRY` and `DO_NOT_TRACK`, and writes the choice to
`/etc/hoplet/hoplet.env` before the first start. `hoplet telemetry status|on|off|show`: `show` prints
the exact next report. The server's setting covers the server only; CLI and Desktop have their own.

## What is sent
No install ID. Each server, CLI and Desktop sends at most one report a day, with a random `report_id`
made for that report and never stored. Inventory uses bands (`0, 1, 2-5, 6-20, 21-50, 50+`); daily
activity is counted and capped at 1,000. Every string comes from a fixed list in the code.

### Server
| Group | Fields | Source |
| --- | --- | --- |
| Host | version, OS family, arch, engine and major version, CPU, RAM and disk bands | config, `SystemSnapshot` |
| Setup | mode, access mode, TLS mode, has a dashboard domain, remote MCP on | `settings`, `Config` |
| Age | install month, version upgraded from | `settings` |
| Milestones | done or not, plus time band from setup: first app, successful deploy, domain, database, backup, second member, GitHub, device, off-site storage | table `created_at` columns |
| Size | bands: projects, apps, databases, domains, members, devices, previews | row counts |
| App mix | counts by source, build type, service kind, detected framework, replicas > 1, sleep on, health check set | `apps` |
| Database mix | counts by engine and major version | `databases` |
| Catalog | template IDs deployed, only if in Hoplet's own catalog | new counter |
| Deploys | counts by result, trigger and build type; duration bands for queue, build and start | `deployments` |
| Deploy failures | stage (`prepare`, `clone`, `detect`, `pull`, `build`, `release_command`, `start`, `health_check`, `route`) and reason (`timeout`, `oom`, `exit_nonzero`, `auth`, `not_found`, `network`, `no_space`, `config`, `other`) | new typed tag in `deploy.rs` |
| Actions | count per audit action, split by dashboard, Desktop, CLI token, OAuth, console | `audit_log.action`, `token_kind` |
| Screens | dashboard views opened, by route ID | new counter |
| MCP | calls and failures per tool name; client from a known list, else `other` | `mcp_http.rs` |
| Backups | result, scheduled or manual, size band, off-site result and `s3::ErrorKind` | `backups` |
| App health | crash and out-of-memory counts | `watch.rs` |
| Server errors | HTTP method, route template, error kind, count | new middleware |
| Background errors | module and line of each logged warning or error, count | a `tracing` layer that reads no message |
| Speed | response-time bands per route group, start-up time band | new middleware |
| Crashes | source file and line, version | panic hook |

### CLI
Version, OS, arch, install method; per command: runs, exit code, duration band, output is a terminal;
flag names used (never values); local MCP tool counts; panic location.

### Desktop
Version, OS, arch, package type; paired-server band; views opened; update result; connection failures
by kind (`offline`, `tls_pin_mismatch`, `unauthorized`); IPC command failures by name and kind;
UI errors as error class, view, and file:line:column within Hoplet's own bundle; panic location.

### Country
The Worker reads Cloudflare's country code and records it as a separate event with its own random ID,
so it is never joined to a server's other fields. The IP is not logged or forwarded.

### Never sent
Names, slugs, domains, emails, IPs, repository or image names, paths, env keys or values, commit
data, logs, hostnames, raw error or panic messages, user agents, flag or argument values.

## Without an ID, what can still be answered
Reports per day = active servers. Install month against that count over time = retention by cohort.
Milestones by install month = setup funnel. Unique reports carrying an error = servers affected.
Lost: whether one particular server came back or fixed its error.

## Delivery
`server / CLI / Desktop → Cloudflare Worker → PostHog (EU)`

- **Client:** one HTTPS POST a day after the last (so spread by when each notice was seen), 5 s timeout, retried on later hours, and dropped
  after 30 days, so occasional CLI use is not lost. Failures log at debug level only. The CLI sends from a separate background process,
  so no command waits for it.
- **Worker** (private `hoplet-org/telemetry` repository, TypeScript): `POST /v1/report`, 32 KB limit. Validates against the
  allowlist and rejects unknown fields and values; per-IP rate limit held in memory only; request
  logging off. Splits a report into one summary event plus one event per error, using `report_id` as
  `distinct_id`, with `$process_person_profile: false` and GeoIP disabled. The PostHog key is a
  Worker secret, so the provider can change without a Hoplet release.
- **Free limits:** Worker 100K requests/day; PostHog 1M events/month. At four events per server per
  day that is roughly 8,000 active servers before CLI and Desktop. Error events are capped at 20 per
  report. If volume grows, the Worker samples and records the sampling rate.
- Reports can be forged, since the endpoint is public. Treat the numbers as estimates.

## Code
| Part | Change |
| --- | --- |
| `crates/hoplet-telemetry` (new) | Report types, fixed lists, bands, on/off rules, sender, panic hook. Generates the Worker's JSON Schema and the docs table; CI fails if either is stale |
| `crates/hoplet-server` | `src/telemetry.rs` worker, `telemetry.json` in the data directory (no migration, so snapshots never carry it), error middleware, deploy stage tags, `GET/PUT /api/v1/system/telemetry`, `GET …/preview` |
| `crates/hoplet-cli` | `telemetry` command, per-command counter, notice |
| `apps/desktop` | Rust sender and settings; the UI reports through IPC only, so CSP is unchanged |
| `apps/web` | Notice bar; switch and "View data" in Settings → General |
| `packaging/install.sh` | Flag, env persistence, notice |
| `docs` | "Telemetry and privacy" page: every field, retention, contact, how to turn it off |

- Release builds use `panic = "abort"`, so the panic hook writes the location to disk and the next
  start reports it.
- `ApiError::Internal` does not know its route: it marks the response, and a middleware pairs that
  mark with axum's `MatchedPath`.
- Portable snapshots leave out telemetry settings and counters.
- `HOPLET_TELEMETRY_URL` is set when a release is compiled. Without it there is no telemetry and no
  notice, so source builds and forks never report, and this can merge before the Worker is live.

## Smaller than first designed
- Deploy queue and build time are one duration. Response times are per server, with slow requests by
  API area. Backups have no size range and no storage error kind.
- MCP clients, CLI install method and Desktop update results are not collected.
- Milestones come from rows that still exist, so deleting the first app moves that milestone.
- A paired headless server's notice shows in `hoplet setup` and `hoplet status`, not in Desktop.

## Tests
A report built from a database seeded with marker strings in every text column contains none of them.
Also: no request before the wait ends or when off; env beats the saved choice; an unreachable endpoint
changes no exit code or timing; the Worker rejects unknown fields; schema and docs match the types.

## Dashboards in PostHog
Active servers and versions · setup funnel by install month · deploy success rate by build type and
failing stage · feature use · top errors by servers affected · CLI and Desktop health.

## Before release
- PostHog (EU) and Cloudflare accounts; the telemetry hostname's DNS zone must be on Cloudflare.
- Confirm PostHog's retention and set it to 12 months or less.
- Privacy lawyer reviews the notice, field list and data flow. On by default still carries some risk
  under EU device-access consent rules, even without an ID.

## Build order
1. Shared crate, server, Worker, docs page. 2. Installer, dashboard notice and switch. 3. CLI.
4. Desktop. Built on a separate branch: `feat/auto-update` has unfinished Desktop changes.
