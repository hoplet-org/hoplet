# Idle memory after matched reboots

**Hoplet and Caddy used 77 MiB together.** That is 77% below Dokploy and 88% below Coolify. Dokku used 20.7 MiB with its event listener and Nginx, a saving of 56.3 MiB over Hoplet. Dokku had no dashboard running.

[Chart](memory.html) · [Component results](results.txt) · [Original workload and versions](../README.md)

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

Each platform ran alone in a fresh boot of its own disk overlay on the same laptop with 2 vCPUs, 4 GiB RAM and the original Debian 12 VM base. Order was Coolify, Hoplet, Dokploy, Dokku. Prior services were stopped before measurement. Setup and startup times varied. The Nginx response hash matched before and after each window, and container IDs stayed stable.

The [collector](pss.py) read Linux smaps_rollup once per second at guest uptime 150–180 seconds. PSS divides shared pages across processes. Totals are medians of 31 per-sample sums, so rounded components may not add exactly. The [summary](summary.py) groups the verified systemd Dokku listener by its truncated process name. Platform services include bundled databases, Redis, monitoring and error-page helpers where present. Runtime includes the engine, containerd, shims and port forwarding. The app is distinct from Dokku's host Nginx proxy.

Whole-guest memory uses MemTotal minus MemAvailable. It includes OS activity and kernel allocations and handles reclaimable pages differently from PSS. Do not subtract PSS from it to estimate OS overhead. The 6 MiB guest difference between Hoplet and Dokku is too small to rank them reliably. This single short window per platform cannot establish long-term usage or memory growth per app.

Run python3 summary.py from this directory to inspect the samples for [Hoplet](hoplet-pss.json), [Dokploy](dokploy-pss.json), [Coolify](coolify-pss.json) and [Dokku](dokku-pss.json).
