# Hoplet, Dokploy, Coolify and Dokku on a 4 GiB VM

[Optimization report and website figures](report.md) · [Controlled four-platform rerun](direct-routing/README.md)

1 January 2027 · Hoplet team benchmark · Debian 12, 2 vCPUs, one Nginx app

**Hoplet and Caddy used 77 MiB at idle** with the dashboard enabled. Counting each platform’s services and reverse proxy, that was **77% less memory than Dokploy and 88% less than Coolify**. Dokku used the least at 20.7 MiB with its CLI workflow.

Hoplet served the first page in 2.31 seconds in one deployment with the image cached. Under load, Coolify and Dokploy served more requests per second. Dokploy had the lowest p99 latency at 16 concurrent connections.

## Idle memory

| Median MiB | Hoplet | Dokploy | Coolify | Dokku |
|---|---:|---:|---:|---:|
| Platform services | 30.1 | 222.5 | 532.5 | 16.3 |
| Reverse proxy | 46.9 | 112.4 | 114.8 | 4.3 |
| **Platform plus proxy** | **77.0** | **334.8** | **647.3** | **20.7** |
| Observed range | 76.9–77.1 | 334.3–335.7 | 622.9–838.0 | 20.7–20.7 |
| Container runtime and helpers | 186.1 | 252.1 | 305.8 | 181.6 |
| Nginx workload | 7.0 | 7.1 | 6.5 | 7.6 |
| **All above processes** | **270.2** | **594.0** | **959.5** | **209.9** |
| Whole guest, separate measure | 429.5 | 686.3 | 1,018.0 | 435.8 |

Use platform plus proxy to compare service footprints. Include the runtime and app for deployment planning because more containers can require additional runtime helpers. Hoplet's largest process group was the runtime. Caddy accounted for 61% of the platform-plus-proxy footprint.

The headline compares the median of each platform’s services plus proxy. Using the measured medians in MiB, the savings are 1 − 76.99 / 334.84 and 1 − 76.99 / 647.32. **77 MiB is not a server sizing recommendation.** Including the container runtime and app, Hoplet’s processes used 270.2 MiB. The whole guest used 429.5 MiB.

Each platform ran alone in a fresh boot of its own disk overlay on the same laptop with 2 vCPUs, 4 GiB RAM and the original Debian 12 VM base. Order was Coolify, Hoplet, Dokploy, Dokku. Prior services were stopped before measurement. Setup and startup times varied. The Nginx response hash matched before and after each window, and container IDs stayed stable.

The collector read Linux smaps_rollup once per second at guest uptime 150–180 seconds. Proportional set size (PSS) divides shared pages across processes. Totals are medians of 31 per-sample sums, so rounded components may not add exactly. The analysis groups the verified systemd Dokku listener by its truncated process name. Platform services include bundled databases, Redis, monitoring and error-page helpers where present. Runtime includes the engine, containerd, shims and port forwarding. The app is distinct from Dokku's host Nginx proxy.

Whole-guest memory uses MemTotal minus MemAvailable. It includes OS activity and kernel allocations and handles reclaimable pages differently from PSS. Do not subtract PSS from it to estimate OS overhead. The 6 MiB guest difference between Hoplet and Dokku is too small to rank them reliably. This single short window per platform cannot establish long-term usage or memory growth per app.

## Deployment and HTTP performance

100% CPU represents one fully busy vCPU. The following results came from a separate round on the same laptop and VM configuration. CPU and disk activity cover the whole guest during one idle minute. Background jobs can affect both.

| Metric | Hoplet | Dokploy | Coolify | Dokku |
|---|---:|---:|---:|---:|
| Idle CPU, % of one vCPU | 0.32 | 0.88 | 12.03 | 0.93 |
| Idle disk writes, MiB in 60 s | 1.28 | 1.75 | 4.32 | 2.40 |
| Deploy to first correct page, seconds¹ | 2.31 | 5.22 | 8.38 | 26.00 |
| Light traffic p50, ms | 0.922 | 0.778 | 0.803 | 1.931 |
| Light traffic p95, ms | 1.172 | 1.047 | 1.018 | 2.411 |
| Light traffic p99, ms | 1.365 | 1.222 | 1.259 | 2.593 |
| Median requests/s | 3,802 | 6,151 | 7,160 | 1,455 |
| Range, requests/s | 3,550–5,467 | 5,684–6,951 | 4,924–8,810 | 1,158–3,195 |
| Median trial p99 under load, ms | 13.14 | 8.64 | 10.88 | 17.69 |
| Median busy CPU, % of one vCPU | 197.6 | 198.0 | 196.1 | 199.9 |
| Completed burst requests | 192,842 | 281,850 | 314,304 | 87,157 |
| Socket errors or non-2xx/3xx | 0 | 0 | 0 | 0 |

¹ One warm-image deployment per platform. Timing began at the deploy POST or Dokku CLI invocation and ended when the proxy returned the expected welcome text, polling roughly every 100 ms. Queueing, image checks and platform-specific preparation count. Installation, project creation and domain configuration were excluded. These observations do not establish typical deploy times.

Dokploy served 1.62× Hoplet’s median request rate and had the lowest loaded p99. The test did not isolate proxy configuration or access logging costs. Coolify’s throughput range overlapped Dokploy’s. All four saturated the two vCPUs shared with the load generator. Short trials, host scheduling and different proxy defaults limit generalization.

## Test environment and versions

Intel Core i5-12450H laptop, QEMU/KVM host CPU mode, 2 vCPUs, 4 GiB RAM, 32 GiB virtio disk, Debian 12, kernel 6.1.0-59-cloud-amd64 and container engine 29.10.2. Coolify and Hoplet ran sequentially in the original VM for the HTTP tests. Dokploy and Dokku ran sequentially on separate disk overlays of that powered-down VM, with previous services stopped. Boot state, filesystem cache and host activity were not controlled across runs.

- Dokploy 0.32.2 used its application API, Traefik 3.8.3 and PostgreSQL 16. Swarm used 172.20.0.0/16 to avoid an address collision.
- Dokku 0.38.34 used git:from-image and Nginx 1.22.1. Its generated image had a different ID with identical ordered filesystem layers.
- Coolify 4.7.13 used its local server, API image deployment, Traefik v3.8, PostgreSQL 15, Redis 7, Sentinel 1.1.5 and error-page container. The temporary deploy helper exited before idle sampling.
- Hoplet 0.0.1-pre.1 ran as a systemd service in full mode with Caddy 2.11.9. The dashboard setup, project, image app, HTTP domain and deployment used Hoplet's REST API. No Hoplet warnings appeared in the measured deployment window.
- All four used nginx:alpine as the source image with SHA-256 `25a0ee122bb000ec1286aa01f6dd34c8e01fb1a2c730e723398c513093cdc2c8`. All four initial body hashes matched. Light probes checked HTTP 200 and the Nginx welcome text. wrk counted status and socket errors without checking each body.

The tested worktree was based on `abf821d5524570b72241f81b0c8d01030bd6715b`. Build commands were `pnpm build:web` and `cargo build --release -j4 -p hoplet-server`. The release executable SHA-256 matched on host and guest at `f440e1aecf18d89073dab38dbe78f6cb52c84018b100cb54e725c78107c0a68d`. The commit alone does not reproduce uncommitted changes.

**Compatibility findings.** The laptop binary required GLIBC_2.38 and GLIBC_2.39, unavailable in Debian 12's glibc 2.36. A private loader and libraries from the laptop ran the unchanged binary. Debian's Caddy 2.6.2 rejected the net log writer's soft_start field with HTTP 400 and domain setup returned 422. Replacing Caddy with 2.11.9 from the local official Caddy image resolved it. Test release artifacts on the oldest supported distro and check Caddy compatibility before installation. This was not a stock Debian installation test.

## How we tested HTTP

Each platform served the same small static page over local HTTP. We checked 1,500 sequential responses per platform, with 10 ms between requests. For each of three rounds, wrk 4.1.0 warmed up for two seconds and ran for 15 seconds with two threads and 16 connections. The load generator shared the two vCPUs with the server. A p95 of 1.172 ms means 95% of the measured requests finished within that time.

These results cover one app over plaintext HTTP. They do not predict TLS performance, source builds, long-term resource use, multi-app scaling or database workloads.

## Verification

[Memory chart and raw samples](idle/README.md) · [HTTP results](hoplet.json) · [Dokploy](dokploy.json) · [Coolify](coolify.json) · [Dokku](dokku.json)

With one stack serving HTTP at 127.0.0.1 port 80 for Host web.test, run `bash run hoplet` in the guest alongside [measure.py](measure.py), substituting dokploy, coolify or dokku for the other stacks. This overwrites the corresponding JSON, so use a scratch directory. The [runner](run) assumes the container CLI, Python 3, wrk 4.1.0 and disk vda. It records containers, waits 15 seconds, then samples guest memory every second for 60 seconds. Memory is median MemTotal minus MemAvailable. CPU is the change in non-idle, non-iowait ticks from /proc/stat divided by elapsed seconds at 100 ticks/s, with 200% representing two fully busy vCPUs. Disk writes use the change in vda sectors written. A single minute can include periodic jobs and delayed writes.

Each of three trials issued 500 sequential keep-alive GETs with a 10 ms pause, warmed wrk for 2 seconds, then measured 15 seconds with two threads and 16 connections followed by a 3 second pause. Light percentiles pool 1,500 samples per stack. Burst results use medians of three runs. Run `python3 summary.py hoplet.json dokploy.json coolify.json dokku.json` to inspect [individual results](summary.py). Raw JSON includes the wrk transcripts.
