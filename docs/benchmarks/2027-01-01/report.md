# Hoplet HTTP performance report

## Website copy

> Hoplet served **12,307 requests per second** with **6.21 ms p99 latency** in our two-vCPU Nginx benchmark with direct Docker routing enabled.

> Hoplet and Caddy used **80.3 MiB at idle** with the dashboard enabled. That was **76% less memory than Dokploy** and **87% less than Coolify** in the same benchmark.

Keep this qualification next to the numbers and link to the [test results and method](direct-routing/README.md).

> Hoplet team test, 1 January 2027. Debian 12, 4 GiB RAM, one Nginx app over local HTTP, 16 connections, three 15-second trials. Direct routing is opt-in. Memory counts platform services and proxy, excluding Docker, the app and OS.

For a release note about the default path, use this separate result from the [activity tracking comparison](idle-tracking/README.md).

> Skipping unnecessary access logs increased median throughput by **52.5%** for an always-on Nginx app in our before-and-after VM test.

## What changed

Caddy previously sent a JSON record to Hoplet for every request. Always-on apps now skip that work. For apps with idle sleep enabled, Hoplet parses only the request fields it uses and coalesces activity updates. A second optimization lets local Caddy reach a verified static Docker address, saving a trip through the published port. [Configuration and fallback](../../direct-routing.md)

| Measurement | Baseline | Optimized | Change |
|---|---:|---:|---:|
| Always-on throughput, original scheduling | 3,696.54 req/s | 5,638.90 req/s | +52.5% |
| Loaded p99, original scheduling | 18.11 ms | 10.70 ms | −40.9% |
| Always-on throughput, restricted cores | 7,712 req/s | 11,683 req/s | +51.5% |
| Same binary, loopback vs direct, two trials each | 8,743 req/s | 11,695 req/s | +33.8% |

The first three rows measure the logging changes. The last row compares means in a separate alternating test. The last loopback trial was unusually slow. Treat the routing gain as exploratory and do not add the percentages. The [original four-platform results](README.md) used different CPU scheduling. Do not compare their 3,802 req/s with the new 12,307 req/s as a speedup.

## Four-platform rerun

| Stack | Median req/s | Median trial p99 | Idle services and proxy | With runtime and app |
|---|---:|---:|---:|---:|
| Hoplet with direct routing | 12,307 | 6.21 ms | 80.3 MiB | 266.6 MiB |
| Coolify | 10,329 | 7.39 ms | 639.8 MiB | 963.2 MiB |
| Dokploy | 9,284 | 6.97 ms | 335.2 MiB | 600.2 MiB |
| Dokku | 1,047 | 25.81 ms | 23.2 MiB | 206.0 MiB |

Hoplet served 19% more requests per second than Coolify and 33% more than Dokploy in the reported runs. Dokploy's earlier run reached 10,472 req/s, narrowing that lead to 18%. Use the absolute throughput figure for the headline. Dokku used the least idle memory. All four reported zero socket or HTTP errors. The load generator shared the guest CPUs. These samples cannot establish production capacity, long-term stability, TLS performance or a general ranking.

The measurements predate integration with newer migration and remote-machine changes on main. They describe the recorded local builds, identified by executable hashes in each report. No remote runtime was benchmarked. Verify the numbers with the [comparison script](direct-routing/summary.py) and [before-and-after script](idle-tracking/compare.py).
