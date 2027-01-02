# HTTP activity tracking

This follow-up uses a disposable overlay of the [original Debian 12 VM](../README.md). Both runs used the same Nginx container, Caddy 2.11.9, published loopback port, loader and two virtual CPUs. The guest ran only Hoplet's application stack. The HTTP load generator shared both vCPUs. The original measurements in the parent directory remain unchanged.

The baseline executable matched the published SHA-256. The optimized executable came from the working tree with the activity-tracking changes and existing unrelated setup changes. Both used release mode.

| Build | SHA-256 |
|---|---|
| Before | `f440e1aecf18d89073dab38dbe78f6cb52c84018b100cb54e725c78107c0a68d` |
| After | `2eb48820a1eab248403185a53c60bd83033023513bfd03f6e28545f8f55247b1` |

## Reproduction

In a scratch copy of the parent directory in the guest, serve the Nginx welcome page at web.test on loopback port 80. Run `bash idle-tracking/repeat.sh before`, replace the server binary and restart Hoplet, verify the page and repeat with `after`. Run `python3 idle-tracking/compare.py before after` from that directory. For the archived results, run `python3 compare.py before after` here.

The original runner measures one idle minute, 1,500 light requests and three 15-second bursts at 16 connections. Six additional 10-second bursts follow without a cooldown. Each restarts wrk. The CPU sampler sums user and system ticks per process name about once per second. The private loader appears as `ld-linux-x86-64` for Hoplet. We discard the initial cumulative sample and select busy intervals with wrk activity and at least five Nginx ticks. These samples include warmups and the extra bursts. They omit uncharged kernel work. At 100 ticks per second, one tick per interval is roughly 1% of a vCPU.

## Original protocol rerun

| Metric | Before | After |
|---|---:|---:|
| Median requests/s | 3,697 | 5,639 |
| Range | 3,679–5,532 | 5,237–5,689 |
| Median loaded p99, ms | 18.11 | 10.70 |
| Light p50 / p95 / p99, ms | 0.942 / 1.407 / 1.954 | 0.901 / 1.362 / 1.706 |
| Guest busy CPU, one core = 100% | 196.7% | 193.4% |
| Median Hoplet ticks per busy interval | 14 | 0 |
| Median docker-proxy ticks per busy interval | 24 | 34 |
| Idle guest CPU | 0.58% | 0.72% |
| Idle guest memory, MiB | 463.7 | 503.4 |
| Idle guest writes, MiB | 0.58 | 1.38 |
| HTTP or socket errors | 0 | 0 |

Throughput rose 52.5% with the original CPU scheduling, and loaded p99 fell 40.9%. The same-page hash matched. The guest stayed near CPU saturation. Hoplet's own CPU fell below the median sample resolution while the proxy, workload and Docker handled more requests. Guest-wide idle readings increased in the second window. These are sequential windows in a shared boot with different cache history, not measurements of process PSS.

The additional bursts ranged from 3,003 to 5,688 before and 5,105 to 9,111 after. The baseline recovered mid-run. The optimized build also slowed in later bursts. This establishes variability but does not identify a single cause or show a steady leak.

## CPU placement control

We then restricted the QEMU container to host CPUs 2 and 4, different physical performance cores, with two guest vCPUs. This is a separate experiment. The server was restarted between trials, with three seconds for startup, a check of Caddy's active logging configuration and the welcome page, then two seconds of warmup. Each trial used the same 15-second wrk command. The order was old, optimized, tracked, tracked, optimized, old, optimized. Tracked used the new executable with a 3,600-second sleep setting. The old executable logged all traffic even though sleep was disabled.

| Configuration | Requests/s by trial | Median requests/s | Median p99, ms |
|---|---|---:|---:|
| Old | 8,001 / 7,423 | 7,712 | 8.79 |
| Optimized, always on | 11,683 / 11,661 / 11,756 | 11,683 | 6.53 |
| Optimized, tracking enabled | 7,670 / 8,476 | 8,073 | 8.42 |

The always-on gain was 51.5% here. The narrow spread suggests host placement contributed to the earlier variability. More trials are needed to attribute the fluctuations. With tracking enabled the two samples overlap the old range, so the small throughput difference is inconclusive. Median Hoplet CPU ticks per full interval within each burst fell from 16 and 15 to 10.5 and 11 with tracking, and to zero without it.

Finally, we bypassed Caddy and measured Nginx through the published port and directly via the bridge address, twice each in reverse order, with 10-second bursts and no warmup. The medians were 29,977 and 38,308 requests/s respectively. This isolates a potential forwarding cost. It does not predict an equivalent gain through Caddy. Production routing is unchanged.

See [raw control runs](control.txt) and [process ticks](control.cpu). No competitors were retested. Never compare the CPU-restricted rates against the earlier unrestricted competitor results.

## Final binary verification

The paired measurements above preceded a fix for the trailing slash in Caddy's root wake URL. The final release executable (`48f99b149d5e4e555e231b376e98d290b83912fde7d8ea6fcbf7508e6b22596b`) passed a live sleep cycle with an eight-second threshold. Requests every two seconds kept Nginx awake through a sweep. It slept after traffic stopped and a root request woke it successfully.

After disabling sleep and verifying logging was absent, a [continuous 60-second run](final.txt) on the same restricted cores served 690,194 requests at 11,503 requests/s with 8.62 ms p99 and no reported errors. This was a single confirmation run, not a second paired comparison.
