# M11 audit · Logs, metrics, alerts, and container shell

Revision `ddc82a5` · 2026-12-12 · Audit only

## 1. Summary scorecard

| Dimension | Score | Basis |
| --- | :---: | --- |
| First-time and happy path | 4/5 | App tabs, host overview, and workspace alert settings match the operator's starting points. CLI errors explain how to reach a running state. |
| Error, empty, and recovery | 3/5 | Useful stopped and empty states. CLI shell exit can stall, runtime follow can obscure a broken engine stream, and alert delivery status mixes attempts and successes. |
| Cross-surface parity | 3/5 | CLI and MCP preserve operational access to historical data. Alert editing and log history differ materially. |
| Scope and safety | 4/5 | App and workspace actions have distinct homes. Server route role boundaries are clear in source. |
| Latency and freshness | 3/5 | Build SSE replay was fast locally. Runtime reconnect and native render performance remain open. |
| Code-to-UX integrity | 3/5 | Retained log history and ANSI handling differ between clients. Chart inspection is pointer-led. |
| **Overall UX heuristic score** | **3.3/5** | Mean of the six ratings, with live coverage limits below. |

## 2. Live verification and test execution

Full-mode loopback server on port `49111`, temporary SQLite and CLI context, two disposable apps, seeded deployment logs, and a loopback HTTP receiver. The first pass used an unavailable engine socket to exercise degraded mode. The second used a fresh, network-disabled Docker container from the installed nginx Alpine image, plus a new CLI-created project and app. To exercise runtime telemetry without an image pull, the fixture deployment and running status were seeded in the temporary SQLite database. The runtime then used the real engine. External destinations and Caddy were outside the fixture. Important behavior was rechecked after the workspace supervisor rebuilt the server and CLI at the audit revision.

| Journey | Executed and observed | Remaining coverage |
| --- | --- | --- |
| Runtime and build logs | `rig logs telemetry --tail 4` and MCP `app_logs` returned a stopped-app message. Web Logs showed an empty state with the build log location. Seeded a finished failed deployment with 10,000 ANSI-bearing stdout/stderr lines. `rig deployments logs m11-build-fixture --no-follow` printed 9,000 stdout and 1,000 stderr lines. A same-origin HTTP request received IDs 1–10,000 and the terminal event in 127 ms. A new request with `Last-Event-ID: 9997` returned 9998–10000. Adding `?after=9998` returned 9999–10000. MCP `deployment_logs` returned an actionable missing-deployment error, and the same tool returned lines 9997–10000 when called with a tail of four against the fixture. The running container continuously emitted ANSI-bearing stdout and stderr. Web showed incoming lines, and CLI `--no-follow --tail 8 --grep error` returned four matching stderr rows. Web retained 5,000 lines in the large replay and had literal escape characters in its row DOM. | Header-based API replay verifies the cursor contract. Mid-stream reconnect, Compose services, sustained high-rate ingestion, native full render throughput, and Desktop pause/follow recovery remain unverified. |
| Usage | Ran host metrics at 1h and 24h, app metrics at 6h, `rig top --once`, and MCP `get_metrics` at 24h. Host returned samples and app reported no samples. `rig top --interval 1` with redirected output returned one snapshot. T3 preview rendered host Usage, and native Desktop paired and displayed host charts in both themes. The running app later returned measured CPU and memory and two-counter network throughput. Its zero network rate is expected for a network-disabled container. | Real DB sample collection, keyboard chart inspection, live TUI interaction, and 24h retention in real elapsed time remain unverified. |
| Terminal | `rig exec telemetry` reported that the app was not running. T3 preview showed the stopped-app Terminal at 375×812 and a connected shell prompt from the runtime fixture at 1440×900. In a local Python PTY, `rig exec telemetry-live` reported `25 90` from `stty size`, then `35 110` after an input-side resize and SIGWINCH. A follow-up controlling-PTY test reproduced the exit stall three times. Each trial returned a marker immediately before the shell exited, kept the CLI alive after 3.03 seconds, and exited with status 0 within 20 ms of an extra Enter. | Compose service selection, GUI resize and reconnect, native multi-tab interaction, and role-session changes remain unverified. |
| Alerts and disk | CLI created two loopback channels with all five event types. Test sent a structured JSON POST with a signature header. Receiver 204 succeeded and 503 produced `endpoint returned HTTP 503`. CLI disabled a channel and Test still sent. Web displayed test failure history and the disabled channel. CLI changed a channel's name and subscribed events, removed both fixtures, and returned to the empty state. Native disk space stayed healthy. | Actual event producer delivery, Slack/Discord rendering, low-disk warning rendering, non-owner role behavior, and credentials expiring in flight remain unverified. |
| Desktop burst diagnostic | Native WebKitGTK session under Xvfb with a 1440×900 display and a 1360×860 application window. App Settings → Versions & Updates → Run Log Benchmark produced **15,000 synthetic lines in 3,009 ms**, displayed as **4,985 lines/s · Below 5k/s**. | This benchmark measures native generation/IPC timing. App log row painting, virtualizer response, input latency, and frame pacing still require a paired end-to-end benchmark. The paired Desktop window later reported a localhost frontend connection refusal when relaunched for live workload checks. |
| Workspace checks | Supervisor at `ddc82a5`: `cargo test` **236 passed**, `cargo test -p rig-desktop` **20 passed**, `pnpm --dir apps/desktop build` **passed** with a bundle warning for chunks over 500 kB, `bash -n dist/install.sh` **passed**, and `cargo build --locked -p rig-server -p rig-cli` **passed**. These suites include parser, retention, alert, terminal limit, and MCP input coverage. | Shared build and unit checks complement the live fixture and have different acceptance conditions. |

T3 preview opened a dedicated tab. The accessibility/metrics snapshot for the 5,000-row view timed out after 10 seconds, and a subsequent attempt to interact with the loaded view timed out. A normal reload with a reduced 30-line fixture completed. That timeout is tooling evidence under this fixture, with no browser frame timings from the same run.

### Live Screenshots Captured

````carousel
![Stopped app logs in dark Web, 1440×900](./m11-shots/01-logs-empty-dark.png)
<!-- slide -->
![Stopped app logs in light Web, 1440×900](./m11-shots/02-logs-empty-light.png)
<!-- slide -->
![Stopped app terminal in light Web, 1440×900](./m11-shots/03-terminal-stopped-light.png)
<!-- slide -->
![Stopped app terminal in light mobile Web, 375×812](./m11-shots/04-terminal-stopped-mobile.png)
<!-- slide -->
![Alert delivery error and latest status in mobile Web, 375×812](./m11-shots/05-alerts-mobile.png)
<!-- slide -->
![Completed fixture deployment with raw ANSI escapes in Web, 1440×900](./m11-shots/06-build-ansi-light.png)
<!-- slide -->
![Native Desktop log and terminal preferences](./m11-shots/07-desktop-log-preferences-dark.png)
<!-- slide -->
![Native Desktop synthetic throughput result](./m11-shots/08-desktop-log-benchmark-dark.png)
<!-- slide -->
![Host usage charts in Web, 1440×900](./m11-shots/09-host-usage-light.png)
<!-- slide -->
![Connected native Desktop host charts, dark](./m11-shots/10-desktop-host-usage-dark.png)
<!-- slide -->
![Connected native Desktop host charts, light](./m11-shots/11-desktop-host-usage-light.png)
<!-- slide -->
![Runtime fixture logs arriving in Web](./m11-shots/12-web-runtime-logs.png)
<!-- slide -->
![Connected Web shell in runtime fixture](./m11-shots/13-web-open-terminal.png)
````

### Journey traces

1. **Logs.** Open an app → Logs for runtime output, or Deployments → select a build. Runtime supports service filters and follows the container engine, while deployment log sequence IDs come from SQLite. CLI adds tail, since, and grep for runtime. MCP returns bounded, finite results. Web uses EventSource, an animation-frame batch, and sticky bottom scrolling. Desktop processes stream frames in native Rust, parses ANSI, retains a searchable ring, and virtualizes rows. Desktop pause freezes incoming UI batches, with the native buffer available for history search. Returning to Follow may still require an explicit latest-history view to reconstruct the span. [Server logs](../../crates/rig-server/src/routes/apps.rs#L2036) · [Client replay](../../crates/rig-client/src/lib.rs#L1854) · [CLI logs](../../crates/rig-cli/src/commands/logs.rs#L35) · [MCP tools](../../crates/rig-cli/src/mcp/tools.rs#L1309) · [Desktop buffer](../../apps/desktop/src-tauri/src/log_engine.rs#L190) · [Desktop UI](../../apps/desktop/src/components/LogStreamView.tsx#L115)
2. **Metrics.** Open the workspace overview, a deployed Web app's Usage panel, or an app/DB's Usage view in Desktop → choose range → inspect a point. Server samples host and running workloads, stores coarse series with 24h retention, and returns 30s, 180s, or 720s buckets. Network needs consecutive counter samples and resets can produce gaps. CLI has charts in text and a separate live top overview, while MCP exposes structured historical samples. [Sampler and range](../../crates/rig-server/src/metrics.rs#L245) · [Series routes](../../crates/rig-server/src/routes/metrics.rs#L33) · [CLI](../../crates/rig-cli/src/commands/metrics.rs#L60) · [Web Usage](../../web/src/components/app/usage.tsx#L183) · [Desktop Usage](../../apps/desktop/src/components/UsagePanel.tsx#L184)
3. **Shell.** Open Terminal on the app → select service for Compose → use the existing PTY session → reconnect after closure. Server clamps dimensions, has idle/session limits, and applies the developer role. Web uses a single xterm view and service navigation. Desktop manages multiple native sessions, indicates errors or closure, and can reconnect individual tabs. CLI uses the shared client WebSocket and restores local terminal state on exit. [Server](../../crates/rig-server/src/routes/terminal.rs#L124) · [CLI](../../crates/rig-cli/src/commands/exec.rs#L27) · [Web route](../../web/src/routes/_app/apps/$appId/terminal.tsx#L26) · [Web xterm](../../web/src/components/app/terminal.tsx#L97) · [Desktop IPC](../../apps/desktop/src-tauri/src/terminal.rs#L72) · [Desktop tabs](../../apps/desktop/src/components/TerminalTabs.tsx#L186)
4. **Alerts.** Open workspace Settings → Alerts → name destination and choose events → create and copy the one-time signing value → run Test → enable, disable, or remove. CLI supports editing name/events. Delivery records return a transport outcome and organization fan-out selects by event, with cooldown per target. The disk warning applies when free space is below 5 GiB or 10%, and Web explains the 1 GiB write threshold. [Server routes](../../crates/rig-server/src/routes/alerts.rs#L75) · [Delivery](../../crates/rig-server/src/alerts.rs#L220) · [CLI](../../crates/rig-cli/src/commands/alerts.rs#L103) · [Web](../../web/src/routes/_app/settings/alerts.tsx#L55) · [Desktop](../../apps/desktop/src/components/SettingsView.tsx#L1450) · [Disk banner](../../web/src/components/app/disk-banner.tsx#L14)

The associated persistence definitions are `0001_init.sql` (build logs and metrics), `0007_network_metrics.sql`, `0008_alerts.sql`, and `0014_performance_indexes.sql`. Transport contracts live in `rig-api/src/lib.rs` (`LogLine`, `MetricSeries`, `AlertChannel`) and `rig-client/src/lib.rs`; `rig-config` has no runtime observability UI or transport role.

## 3. What's working well

- The **stopped app** paths get the diagnosis right. Web Logs identifies Deployments as the build-output location. CLI distinguishes missing logs from missing shell, and MCP returns a short tool error. [Web](../../web/src/routes/_app/apps/$appId/logs.tsx#L40) · [CLI logs](../../crates/rig-cli/src/commands/logs.rs#L35) · [CLI shell](../../crates/rig-cli/src/commands/exec.rs#L27)
- **Deployment replay** uses ordered sequence IDs and persistent history, and returns a distinct end event with the real deployment outcome. The live cursor test found no repeated or skipped IDs in the tested suffixes. [Server](../../crates/rig-server/src/routes/apps.rs#L2067)
- **Scope follows operator intent.** Terminal and Logs are app controls. Alerts and disk health are workspace-wide. Native log font, wrap, and time settings live in App Settings. The alert list keeps diagnostics near the channel and destructive removal has a confirmation. Metrics present four balanced charts with tabular readings. [Web Alerts](../../web/src/routes/_app/settings/alerts.tsx#L72) · [Web Usage](../../web/src/components/app/usage.tsx#L224)
- The **disabled channel test** is useful during setup and maintenance because it allows validation before automatic delivery is enabled. The receiver confirmed this behavior through the CLI. [Server Test](../../crates/rig-server/src/routes/alerts.rs#L204)
- The **native parser, batching, and virtualizer** provide a sensible foundation for dense logs. The timed benchmark exercised native generation with a real WebKitGTK window and delivered a readable summary. [Native benchmark](../../apps/desktop/src-tauri/src/log_engine.rs#L382) · [Desktop renderer](../../apps/desktop/src/components/LogStreamView.tsx#L115)

## 4. Issues found

### P0 · Blocker

No blocker confirmed within the exercised scope.

### P1 · High UX friction

**P1-1. Web silently limits search and copy to the newest 5,000 lines.** Web retained 5,000 rows after the server returned 10,000 in the live fixture. The header showed “5,000 lines” without communicating what was removed. Search and Copy operate on the retained slice, so an operator can miss an early failure while the CLI still receives it. Clarify the retained range and add a way to fetch and search older pages. Virtualize the visible rows. The preview timeout supports investigating cost, while native frame rate and the contributors to this timeout require independent measurement. [Buffer](../../web/src/hooks/use-log-stream.ts#L35) · [Search and copy](../../web/src/components/app/log-viewer.tsx#L77) · [Render loop](../../web/src/components/app/log-viewer.tsx#L171)

**P1-2. Runtime log source failures can look like an idle stream.** Source evidence. The runtime SSE handler discards individual source errors and exits when all sources end, without a reason event. The Web hook treats a retryable EventSource error as Connecting, and the Web app offers no retry or reason next to its generic status. An engine failure can leave users unsure whether the service simply stopped writing. Surface one structured error/end cause per failing source, distinguish reconnecting from definitively stopped, and retain prior logs with a gap marker on replay. A clean idle connection can still remain open normally. [Server](../../crates/rig-server/src/routes/apps.rs#L2326) · [Web hook](../../web/src/hooks/use-log-stream.ts#L67) · [Web state](../../web/src/routes/_app/apps/$appId/logs.tsx#L94)

**P1-3. CLI shell exit waits for an extra Enter.** Live, three out of three trials in a Linux controlling PTY using a disposable Docker container and the current CLI. Run `rig exec shell-check`, wait for the prompt, type `echo M11_REMOTE_CLOSED; exit`, and leave input idle. The marker returned and the process still owned the terminal after 3.03 seconds. Pressing Enter released the process with status 0 within 20 ms in all trials. Tokio 1.54.1 documents that its stdin adapter uses an uncancellable blocking read and can hold runtime shutdown until Enter. The CLI starts that read while waiting for socket frames, then relies on the `tokio::main` runtime to shut down. The evidence points to the pending input read and fits the extra-Enter behavior. Use an interactive input reader that can stop promptly on remote EOF, and add a PTY regression test that asserts exit and restoration of terminal settings without another keystroke. [CLI input](../../crates/rig-cli/src/commands/exec.rs#L61) · [Socket and input selection](../../crates/rig-cli/src/commands/exec.rs#L90) · [Runtime entry point](../../crates/rig-cli/src/main.rs#L6)

### P2 · Polish and parity

**P2-1. A failed delivery is timestamped as “last sent.”** Live. The receiver returned HTTP 503, but the Web row showed both “last sent just now” and “Last delivery failed.” Server updates `last_sent_at` on every attempt, and CLI presents it in LAST SENT without the row's error. Rename this signal to Last attempt or separately persist last successful delivery and display the last attempt outcome. Keep a clear cue that the Test action can run while automatic delivery is disabled. [Server](../../crates/rig-server/src/alerts.rs#L300) · [Web](../../web/src/routes/_app/settings/alerts.tsx#L150) · [CLI](../../crates/rig-cli/src/commands/alerts.rs#L125)

**P2-2. Web and Desktop lack alert name/event editing.** The Web channel row exposes a switch, Test, and Remove. Desktop source shows Test and Remove alongside the channel and its prior error. CLI and API support rename and event updates. Users otherwise need to change tools or recreate the channel and update downstream signing configuration. Add a focused Edit action using the existing update route, keeping destination replacement explicit because the update contract has no URL field. [Web](../../web/src/routes/_app/settings/alerts.tsx#L165) · [Desktop](../../apps/desktop/src/components/SettingsView.tsx#L1512) · [API](../../crates/rig-server/src/routes/alerts.rs#L146)

**P2-3. Web deployment logs render raw ANSI payloads.** Live DOM inspection found ANSI escape characters in a plain span, and the reduced fixture screenshot captures the presentation. The shell views render ANSI through xterm. Implement a limited ANSI styling parser for Web logs, preserving plain searchable/copyable text and escaping unsupported controls. [Web row](../../web/src/components/app/log-viewer.tsx#L15) · [Native ANSI model](../../apps/desktop/src-tauri/src/log_engine.rs#L115)

**P2-4. Native throughput badge treats timer overhead as a target miss.** Live, all 15,000 scheduled lines were generated. Elapsed time was 9 ms over the fixed 3 s goal and the UI displayed “Below 5k/s.” The arithmetic is accurate for that wall-clock window. The badge gives little context for regression triage because the generator is itself paced at 5,000/s, the tick may overshoot, and the preferences pane consumes the summary without rendering log rows. Compare produced with scheduled lines (15,000 of 15,000), show clock overrun separately from throughput, and measure UI paint separately if the badge is intended to represent responsiveness. [Generator and summary](../../apps/desktop/src-tauri/src/log_engine.rs#L389) · [Desktop benchmark handling](../../apps/desktop/src/components/DesktopSettingsView.tsx#L195) · [Badge](../../apps/desktop/src/components/DesktopSettingsView.tsx#L1331)

**P2-5. Historical chart values depend on pointer movement.** Source evidence. Both Usage components implement pointer-driven sample selection and expose the latest value, but lack a keyboard path to step across prior samples. Add keyboard-operable sample inspection or a small accessible data table for the selected series. Existing numeric alignment and balanced grids can stay. [Web chart](../../web/src/components/app/usage.tsx#L83) · [Desktop chart](../../apps/desktop/src/components/UsagePanel.tsx#L83)

**P2-6. Web database operations lack historical usage.** Source evidence. Web's database route is an operations list with connection, backup, and lifecycle controls. The shared Web metrics query supports database targets but only host and app views mount the usage component. Desktop already places Usage in the database detail. An on-call user with only the browser cannot inspect historical CPU, memory, and network for a database alongside its operational state. Mount the existing Usage component in a database detail or expandable section. [Web database route](../../web/src/routes/_app/databases/index.tsx#L97) · [Web metrics query](../../web/src/api/queries.ts#L190) · [Desktop database Usage](../../apps/desktop/src/components/DatabasesView.tsx#L615)

## 5. Cross-surface parity

| Capability | Server / shared client | CLI | MCP | Web | Desktop |
| --- | --- | --- | --- | --- | --- |
| Runtime logs | SSE with engine tail, follow, since, grep, service; per-connection sequence | Tail, follow, since, grep | Bounded tail/filter | Local filter, wrap/font, sticky follow, Compose service | ANSI, virtualized, pause, follow, buffer query |
| Deployment logs | Persistent sequence replay and end status | Stream / current | Bounded collection | Deployment list and detail, 5,000-row retained slice | Native log batching and history buffer |
| Host, app, DB metrics | Shared series/range types | Metrics and `top` | `get_metrics` | Host and deployed app charts; database chart absent | Host, app, and database charts |
| Interactive container shell | WebSocket and PTY controls, developer role | Native terminal | Absent, consistent with diagnostic tool scope | Single session per view | Native IPC, multiple tabs |
| Alert configuration | CRUD/test routes, admin role | Create, update name/events/state, Test, remove | Absent, consistent with workspace administration scope | Create, enable/disable, Test, remove | Create, Test, remove; name/events editing gap across GUIs |
| Disk warning | Host sampler, deploy/backup constraints and alert event | System usage in `top`, explicit workload errors | System data and workload errors | Workspace banner | Host usage and configured alerts |

The module map marks all five surfaces active at module level. MCP's bounded diagnostic shape is intentional given its request/response tools. There is no reason to mirror a continuously interactive shell into that shape. Web and Desktop have meaningful differences around retaining and searching logs, plus the shared alert editing gap.

## 6. Top five fixes

1. Make Web deployment log retention visible and provide a path to earlier lines and search results.
2. Let `rig exec` return automatically when the remote shell closes.
3. Give runtime log disconnects an actionable cause, retry state, and continuity notice.
4. Distinguish delivery attempts from successful sends across API, CLI, and GUI.
5. Add an alert name/events editor to both GUIs.
