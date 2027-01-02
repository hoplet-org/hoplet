# Direct routing on two performance cores

This follow-up compares Hoplet with [direct Docker routing](../../../direct-routing.md) enabled against Dokploy, Coolify and Dokku. The [original report](../README.md) describes the platform versions and the previous, unrestricted CPU setup. Compare platforms within this run only.

## Results

| Metric | Hoplet direct | Dokploy | Coolify | Dokku |
|---|---:|---:|---:|---:|
| Median requests/s | 12,307 | 9,284 | 10,329 | 1,047 |
| Range | 12,023–12,316 | 8,281–9,402 | 10,058–10,426 | 1,041–2,571 |
| Loaded p99, ms | 6.21 | 6.97 | 7.39 | 25.81 |
| Light p50, ms | 0.799 | 0.938 | 0.916 | 2.380 |
| Light p95, ms | 1.146 | 1.398 | 1.327 | 3.576 |
| Light p99, ms | 1.447 | 1.809 | 1.885 | 4.658 |
| Busy CPU, % of one core | 194.7 | 195.5 | 195.8 | 199.7 |
| Idle CPU, % of one core | 0.22 | 0.93 | 7.83 | 0.12 |
| Idle writes, MiB/min | 0.89 | 0.65 | 3.32 | 0.59 |
| Platform and proxy PSS, MiB | 80.3 | 335.2 | 639.8 | 23.2 |
| Including runtime and app, MiB | 266.6 | 600.2 | 963.2 | 206.0 |
| Warm redeploy, seconds | 2.78 | 4.38 | 7.08 | 11.43 |
| Socket or HTTP errors reported | 0 | 0 | 0 | 0 |

Hoplet led on throughput and latency in this single small-page test. Dokku used the least memory and idle CPU. Trial counts are small, particularly for the highly variable Dokku results. These figures do not cover TLS, multiple apps or external clients.

## Setup

We booted disposable overlays of the four saved Debian 12 benchmark disks on the same i5-12450H host. Every measured stack ran alone on two KVM vCPUs with 4 GiB RAM. The VM process was restricted to logical CPUs 2 and 4 on different physical performance cores. The guest load generator shared those vCPUs. No host cores were reserved exclusively. The same plaintext web.test host served the Nginx welcome page on loopback port 80. All samples used the same page SHA-256. Dokku's image was built from the same Nginx base. No production systems were used.

Hoplet ran the release executable with SHA-256 `e0d98dc02b3ac2b2574514ed104b9d886998d52107ca3ddf1b83728e435ad31f` using the original VM's private loader. Caddy 2.11.9 routed to the app's verified static address 10.112.30.2 on port 80. The managed bridge used 10.112.30.0/24 with a 10.112.30.128/25 dynamic pool. The published loopback port remained available. Scale-to-zero was off. This is an explicitly configured Hoplet deployment. Existing installations continue using loopback by default.

## Method

- Run the [memory collector](../idle/pss.py) as root before 125 seconds of guest uptime. It checks the page and stable container IDs around 31 proportional set size samples at uptime 150–180 seconds. The stack total includes the proxy. The broader total adds container runtime helpers and the workload. Both are medians of sums.
- Run the original [runner](../run) and [measurement script](../measure.py) in a scratch directory after memory collection. The guest CPU and disk figures cover one idle minute. Each of three trials uses 500 sequential keep-alive requests 10 ms apart, a two-second warmup and a 15-second wrk burst with two threads and 16 connections. Report medians of burst rates and trial p99 values, plus pooled light percentiles. wrk counts errors but does not verify individual bodies.
- After HTTP measurement, time one cached redeployment per platform from invocation to a matching page, polling roughly every 100 ms. The previous workload was stopped or removed first so it could not answer the probe. Hoplet and Dokploy used their deployment APIs, Coolify used its POST deploy endpoint and Dokku used ps:rebuild because git:from-image skipped unchanged input. These different operations are illustrative and do not establish typical deployment latency. The original first-deploy figures are separate.
- Run `python3 summary.py` here to verify hashes and errors and recompute the table from the archived JSON and deployment timestamps.

## Isolating the routing change

After the main Hoplet run, we used the same executable, VM, workload and published port, switching the environment setting and restarting Hoplet before each trial. We checked the destination in Caddy and the welcome page, warmed for two seconds and ran the same 15-second burst. [Raw output](ab.txt)

| Route | Requests/s in order | Loaded p99 in order |
|---|---|---|
| Loopback | 10,126.58, 7,358.96 | 6.61, 10.09 ms |
| Direct | 11,884.29, 11,505.54 | 5.96, 5.84 ms |

The order was loopback, direct, direct, loopback. Mean throughput was 11,695 versus 8,743 requests/s, a 33.8% gain. Both direct trials exceeded both loopback trials. The slow final loopback trial materially affects this estimate. Two trials per mode are insufficient to predict a production gain.

A separate lifecycle check confirmed that the static route survived a container restart and a stopped Hoplet service. A live deployment moved Caddy from the first to the second reserved address. Removing the setting and restarting Hoplet returned the route to the published loopback port.

## Run history

Order was Dokploy, Coolify, Dokku, Hoplet, Dokploy repeat. The first Dokploy HTTP run overlapped build activity on the host. Its [three bursts](preliminary/dokploy.json) had a median of 10,472 requests/s. We use the post-build repeat for HTTP and the first complete 31-sample window for Dokploy memory because the repeat collector lost its SSH output connection. The first Coolify deploy invocation used an obsolete GET and was rejected. The successful POST was timed from its own invocation. Dokku's unchanged-image command skipped the build. The reported time ends at the first correct page during the subsequent rebuild, before the SSH session closed.
