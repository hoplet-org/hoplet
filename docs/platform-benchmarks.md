# Small VPS and upload benchmarks

The allocator comparison is still pending.
The thresholds below come from issues #47 and #50. Keep the system allocator
until repeatable measurements and the release matrix justify a change.

## Server allocator (#50)

Use disposable Linux VMs with 1 and 2 GiB of physical memory, two identical
vCPUs, swap off, the same disk class and kernel, and no unrelated workloads.
Run on the VM itself. The driver reads host RAM from procfs, so a container limit
alone is insufficient. Use Python 3.11+, glibc, Docker, Caddy, and the distro
mimalloc and jemalloc shared libraries. Record their versions, the VM image,
commit, server flags, and Docker version alongside each JSON result.

Build once on a matching GNU Linux build host and copy the same executable to
each VM. Build the dashboard first if using full mode.

```sh
pnpm build:web
cargo build --locked --release -p hoplet-server
python3 -m unittest discover -s scripts/bench
```

Prepare an isolated Hoplet data directory and a running **disposable** single
container Git app with a fixed commit. For a repeatable fixture, commit this
Dockerfile in a test repo, pin the Alpine base to the same image digest for
all runs, select port 8080, disable automatic deploys, and warm the build cache
with one successful deployment.

```dockerfile
FROM alpine:3.22
RUN mkdir /www && echo ok >/www/index.html
EXPOSE 8080
CMD ["sh", "-c", "while true; do echo tick; sleep 1; done & exec httpd -f -p 8080 -h /www"]
```

Create a developer API token for the fixture, stop Hoplet cleanly and snapshot
the VM including Docker state. Restore that baseline before each trial.
The driver performs a **real redeploy** at second 60. Never point it at a
production installation. Keep the token in the driver shell only.

In one terminal start the server with ALLOCATOR set to glibc, mimalloc or jemalloc.
Set SERVER and DATA to absolute paths and MIMALLOC and JEMALLOC to the absolute
library paths reported by `ldconfig -p`. Leave the parent shell free of
LD_PRELOAD. Use the same configuration as during fixture preparation.

```sh
case "$ALLOCATOR" in
  glibc) preload="" ;;
  mimalloc) preload="${MIMALLOC:?}" ;;
  jemalloc) preload="${JEMALLOC:?}" ;;
  *) exit 1 ;;
esac
LD_PRELOAD="$preload" "$SERVER" --data-dir "$DATA" --listen 127.0.0.1:7460 &
echo "$!"
```

Record `$!` immediately after the selected launch. After 60 seconds of warmup,
run in a second terminal as the same user, setting PID, ALLOCATOR
(glibc, mimalloc or jemalloc), GIB (1 or 2), APP_ID and TRIAL.

```bash
read -rsp 'Fixture token ' HOPLET_BENCH_TOKEN
export HOPLET_BENCH_TOKEN
python3 scripts/bench/vps.py --pid "$PID" --allocator "$ALLOCATOR" --gib "$GIB" \
  --seconds 360 --deploy-disposable-app "$APP_ID" > "$GIB-$ALLOCATOR-$TRIAL.json"
unset HOPLET_BENCH_TOKEN
```

The driver checks the loopback listener and loaded libraries, then runs four
workers at up to five requests per second each against app details, system and
app metrics, and deployment history. One SSE reader reconnects across deployment.
Results include pooled nearest-rank p50/p95/p99 in ms, completed request count,
log events, time to running from trial start, process CPU (100% per core),
one-second sampled peak RSS and median RSS over the last minute under load.
A missing log stream, failed request or less than 60 seconds after convergence
invalidates the trial. Check exit status before consuming JSON. CPU excludes
Docker and the local driver. A saturated VM may miss the target request rate.
Compare counts and reject comparisons with materially different throughput.

Rotate trial order across at least three repetitions per VM size. Compare
medians against glibc as `100 * (baseline - candidate) / baseline`. Report
all trials, including failures and OOMs. Record library sizes separately.
Preloading keeps the executable hash and size fixed, may affect subprocesses,
and measures dynamically linked GNU Linux only. Loaded mappings alone cannot
prove every allocation was intercepted. A future compiled allocator needs a
fresh size and performance comparison and release checks on both Linux
architectures and all shipping CLI/Desktop targets including musl, macOS and
Windows. Look for at least 15% lower steady RSS or 10% lower p99 with no
release regressions. This experiment changes no release configuration.

## Warm upload staging (#47)

On Btrfs with the Cargo CI profile, five warm runs of the 256 MiB fixture
gave median staging times of 16.41 ms for legacy hardlinks and 20.15 ms for
automatic staging. Automatic staging was slower in this run and missed the
5× target. It keeps staged files on separate inodes so build-time writes
cannot modify cached blobs.

Use Linux with procfs and at least 1 GiB free per scratch volume. Repeat on
ext4 and reflink-enabled XFS or Btrfs, and on overlayfs if used in production.
Set TMPDIR to a writable absolute path on the filesystem being measured.
Record `findmnt -T "$TMPDIR"`, kernel, device and mount options.

```sh
cargo test --locked -p hoplet-server uploads::tests
TMPDIR="$TMPDIR" cargo test --locked --release -p hoplet-server benchmark_warm_staging -- \
  --ignored --nocapture --test-threads=1
```

The ignored test seeds 1,024 distinct files totaling 256 MiB, one eighth
executable. It reports legacy hardlinks (including mode mismatches and link
errors), automatic FICLONE plus fallback, and forced fallback. Discard round
zero and compare median elapsed times and process write_bytes deltas over
the next five rounds. The legacy path runs first and only touches private
fixtures. Automatic and forced copy alternate order. Kernel-assisted copying
can itself share extents. Process write accounting excludes some metadata
and does not measure durable media writes. Report both legacy/auto and
copy/auto ratios. The issue asks for 5x faster staging on capable volumes.
Ext4 may regress against hardlinks because builders now receive independent
inodes. Do not infer a speedup from the number of clones.

For a real cross-device check on the disposable VM, place uploads/contexts
on another mount from uploads/blobs before starting the server. Deploy the
same local directory twice with `hoplet up` and enable debug tracing for
hoplet_server::uploads. Expect copied files and Linux errno 18 (EXDEV).
The debug summary counts cloned and copied files, logical bytes copied and
fallback errno frequencies. None denotes a platform without the clone path
or the benchmark's forced fallback. No file paths or digests are reported.
