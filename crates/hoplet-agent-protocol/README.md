# Agent protocol: integration contract

The private interface between the Hoplet controller and `hoplet-agent`
(protocol major 1; [machines plan](../../docs/superpowers/plans/2026-12-27-machines.md)
tasks 3, 4 and 6). This crate holds the types and rules. It does no I/O.

## Controller endpoints (to build in `hoplet-server`)

All live on the agent listener (`--agent-listen`, `--agent-url`; off unless
set), separate from the dashboard. Everything but `join` requires a client
certificate from the machine CA. The controller takes the machine ID from the
certificate, checks revocation on each connection and dispatch, and rejects
device, OAuth and API credentials.

| Endpoint | Contract |
| --- | --- |
| `POST /agent/v1/join` | `{secret, csr_pem}`: redeem a single-use, 10 minute invitation. |
| `POST /agent/v1/renew` | `{csr_pem}`: a successor to the presented certificate, which stays valid until the new one opens a session. |
| `GET /agent/v1/stream` | WebSocket, one JSON frame per text message, at most `MAX_FRAME_BYTES`. Answer pings. |
| `GET /agent/v1/jobs/{job_id}/source` | The job's archive. Serve only to the machine the job is assigned to. No redirects. |

## Session

1. Agent sends `hello` with envelope `epoch` 0.
2. Controller calls `Sessions::open` and sends `welcome`. The **envelope
   `epoch`** assigns the session: persist it, and make it larger than every
   earlier one for that machine, including across restarts.
3. Agent sends `inventory`, then heartbeats every `heartbeat_interval_ms`.
4. Every later frame in both directions carries that epoch. Drop others.

Each frame is `{"epoch": N, "type": "...", ...fields}`. Unknown fields are
ignored. Skip a frame that fails to decode; a newer minor may add types.
`Sessions` handles version negotiation, fencing, grants and liveness (stale at
30 s, offline at 60 s on the controller's clock). On revocation call `revoke`
and close the socket. Revocation never removes containers.

| Controller sends | Agent answers |
| --- | --- |
| `offer {job, credential?}` | `accept`, or `reject {code}` without journaling |
| `cancel {job_id}` | `result` with `canceled`, unless the job already finished |
| `ack {job_id}` | stops resending that job |

`progress {job_id, gap, lines}` follows `accept`. `result` follows the last
log line.

## Controller obligations

- Persist the job before offering it. Reserve the slot in the same
  transaction. `(deployment_id, operation, attempt)` is unique.
- Set `payload_hash = build.hash()` and check `JobSpec::validate` first. A
  retry is a **new `job_id` and `attempt`**; its tag is `JobSpec::image_tag`.
- Re-offering an identical job is safe: the agent replays `accept` and the
  result without running again. A changed body is rejected.
- Route every `result` through `judge_result`. Always `ack` once it is
  recorded, but promote only on `Disposition::Apply`. On cancel, mark the job
  `canceled` immediately so a late image is superseded.
- Do not `ack` before the result is durable.
- Deduplicate log lines by `(job_id, seq)`. Put the next wanted sequence of
  unacked jobs in `welcome.log_cursors`, or the whole retained log is resent.
  `gap` means older lines were dropped (the agent keeps 2000 per job).
- When a session is lost or a lease expires, move the job to `reconciling`.
  `heartbeat.active_jobs` renews leases. `failed/interrupted` means the
  outcome is unknown and a new attempt is safe for a build.
- A `reject` of `no_slot` or `low_disk` is temporary: queue again.

## Artifacts

**Source archive:** zstd-compressed tar of the resolved commit's tree with the
Dockerfile path relative to its root. Plain files and directories only: the
agent fails the job on symlinks, hard links, special files, absolute paths or
`..`, and skips `.git`. Exclude VCS credentials when packing.
`archive_bytes` and `archive_sha256` describe the compressed bytes.

**Credential:** `offer.credential.registry` must equal the host part of
`build.repository`. Scope it to that repository and keep its lifetime short.
It is held in memory, written to a per-job private Docker config for the push,
and never journaled. Without one the agent uses its own Docker login.

**Secrets:** there is no secret field. `build_args` end up in image history, so
refuse at planning time any build that needs secret inputs.

**Verification:** before recording a winner, check independently that
`artifact.repository` is the one you asked for, that the registry has
`artifact.digest` there, and that its platform matches. Deploy by digest.

## Enrollment

An owner creates the machine (`POST /api/v1/machines`) and gets an invitation,
`hopm1.<CA SHA-256>.<secret>`. On the machine:

```bash
sudo hoplet-agent join --controller https://controller.internal:7443
```

It reads the invitation from a prompt or stdin, refuses any server whose chain
does not end at that CA, generates the key locally and writes `agent.json`, with
the key and certificates under `<state_dir>/identity`. Certificates last 30
days; the running agent renews them from 10 days before the end, without a
restart. After expiry, join again with a new invitation
(`POST /api/v1/machines/{id}/invitation`).

## Agent host

`hoplet-agent run --config /etc/hoplet-agent/agent.json` (fields in
`hoplet-agent/src/config.rs`):

```json
{
  "controller_url": "https://controller.internal:7443",
  "machine_id": "build-1",
  "ca_file": "/etc/hoplet-agent/ca.pem",
  "cert_file": "/etc/hoplet-agent/cert.pem",
  "key_file": "/etc/hoplet-agent/key.pem",
  "state_dir": "/var/lib/hoplet-agent",
  "slots": 1
}
```

Needs Linux, Docker and a system-wide `buildx` plugin. Each project gets a
`docker-container` builder carrying the CPU and memory limits; jobs of one
project that run together share them. The engine socket and registry
credential are not visible to build steps. Build steps do have network access,
so firewall the builder away from anything they must not reach.

## Limits and what is not here

- The CA key is `<data-dir>/machines/ca.pem`. Losing it means every machine
  must join again.
- There is no hard cap on build disk. The agent refuses offers below
  `min_free_disk_bytes`, bounds the unpacked source, and prunes each project's
  cache to `max_cache_bytes` after a job (the total grows with projects).
- Source packing, registry
  verification and packaging belong to the integration work.

## Tests

```bash
cargo test -p hoplet-agent-protocol -p hoplet-agent
# Real build and push against a disposable registry:
HOPLET_AGENT_E2E=localhost:5599 cargo test -p hoplet-agent --test docker_e2e -- --ignored
```
