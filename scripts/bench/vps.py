"""Opt-in load driver for a disposable local Linux Hoplet server."""
import argparse
import hashlib
import http.client
import json
import math
import os
import platform
import statistics
import threading
import time
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path
from urllib.parse import quote


def percentile(values, p):
    return sorted(values)[math.ceil(len(values) * p / 100) - 1]


def allocator(maps):
    names = [name for name in ("mimalloc", "jemalloc") if f"/lib{name}" in maps]
    if len(names) > 1 or "/libc.so.6" not in maps:
        raise ValueError("expected glibc and at most one alternative allocator")
    return names[0] if names else "glibc"


def sample(proc):
    fields = (proc / "stat").read_text().rsplit(")", 1)[1].split()
    cpu = (int(fields[11]) + int(fields[12])) / os.sysconf("SC_CLK_TCK")
    status = (proc / "status").read_text().splitlines()
    rss = next(int(row.split()[1]) for row in status if row.startswith("VmRSS:"))
    return time.monotonic(), cpu, rss, fields[19]


def summarize(samples, latencies, deployed):
    start, end = samples[0], samples[-1]
    if start[3] != end[3]:
        raise ValueError("server restarted")
    if end[0] - deployed < 60:
        raise ValueError("need 60 seconds of post-deploy samples")
    steady = [s[2] for s in samples if s[0] >= end[0] - 60]
    return {
        "cpu_percent_one_core": 100 * (end[1] - start[1]) / (end[0] - start[0]),
        "rss_peak_sampled_kib": max(s[2] for s in samples),
        "rss_final_minute_median_kib": statistics.median(steady),
        "requests": len(latencies),
        "latency_ms": {f"p{p}": percentile(latencies, p) for p in (50, 95, 99)},
    }


def binary_hash(path):
    with path.open("rb") as binary:
        return hashlib.file_digest(binary, "sha256").hexdigest()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--pid", type=int, required=True)
    parser.add_argument("--port", type=int, default=7460)
    parser.add_argument("--allocator", choices=["glibc", "mimalloc", "jemalloc"], required=True)
    parser.add_argument("--gib", type=int, choices=[1, 2], required=True)
    parser.add_argument("--seconds", type=int, choices=range(300, 601), metavar="300..600", default=360)
    parser.add_argument("--deploy-disposable-app", required=True)
    args = parser.parse_args()
    proc = Path("/proc") / str(args.pid)
    maps = (proc / "maps").read_text()
    if allocator(maps) != args.allocator:
        parser.error("allocator does not match process maps")
    memory = int(Path("/proc/meminfo").read_text().splitlines()[0].split()[1])
    if not 0.8 <= memory / (args.gib * 1024**2) <= 1.05:
        parser.error("run inside a VM with the requested physical RAM")
    sockets = set()
    for fd in (proc / "fd").iterdir():
        try:
            sockets.add(os.readlink(fd))
        except FileNotFoundError:
            pass  # the server closed a descriptor during enumeration
    if not any(
        cols[1] == f"0100007F:{args.port:04X}" and cols[3] == "0A"
        and f"socket:[{cols[9]}]" in sockets
        for cols in map(str.split, (proc / "net/tcp").read_text().splitlines()[1:])
    ):
        parser.error("PID must listen on the specified IPv4 loopback port")
    app = "/apps/" + quote(args.deploy_disposable_app, safe="")
    headers = {"Authorization": "Bearer " + os.environ["HOPLET_BENCH_TOKEN"]}
    stop = threading.Event()

    def request(path, method="GET", stream=False):
        conn = http.client.HTTPConnection("127.0.0.1", args.port, timeout=20)
        try:
            conn.request(method, "/api/v1" + path, headers=headers)
            response = conn.getresponse()
            if response.status not in (200, 202):
                raise RuntimeError(f"{method} {path} returned {response.status}")
            if stream:
                if response.headers.get_content_type() != "text/event-stream":
                    raise RuntimeError("expected SSE")
                count = 0
                while not stop.is_set() and (line := response.readline()):
                    if line.startswith(b"event:"):
                        event = line.partition(b":")[2].strip()
                        if event == b"log":
                            count += 1
                        elif event == b"stream_error":
                            raise RuntimeError("log source failed")
                return count
            return json.loads(response.read())
        finally:
            conn.close()

    def logs():
        events = 0
        while not stop.is_set():
            events += request(app + "/logs?tail=10&follow=true", stream=True)
            stop.wait(1)
        return events

    def load(worker):
        paths = [app, "/system/metrics", app + "/metrics", app + "/deployments"]
        latencies = []
        while not stop.is_set():
            before = time.monotonic()
            request(paths[(worker + len(latencies)) % len(paths)])
            elapsed = time.monotonic() - before
            latencies.append(elapsed * 1000)
            stop.wait(max(0, 0.2 - elapsed))
        return latencies

    request(app)
    samples = [sample(proc)]
    start = samples[0][0]
    deploy_id = deployed = None
    with ThreadPoolExecutor(max_workers=5) as pool:
        stream = pool.submit(logs)
        workers = [pool.submit(load, i) for i in range(4)]
        try:
            while (elapsed := time.monotonic() - start) < args.seconds:
                for task in [stream, *workers]:
                    if task.done():
                        task.result()
                        raise RuntimeError("load worker exited early")
                if elapsed >= 60 and deploy_id is None:
                    deploy_id = request(app + "/deploy", "POST")["id"]
                if deploy_id and deployed is None:
                    status = request("/deployments/" + quote(deploy_id, safe=""))["status"]
                    if status == "running":
                        deployed = time.monotonic()
                    elif status not in ("queued", "building", "deploying"):
                        raise RuntimeError(f"deployment {status}")
                time.sleep(1)
                samples.append(sample(proc))
        finally:
            stop.set()
    events = stream.result()
    if not events or deployed is None:
        raise RuntimeError("missing SSE data or successful deployment")
    latencies = [ms for worker in workers for ms in worker.result()]
    binary = proc / "exe"
    print(json.dumps({
        "allocator": args.allocator, "ram_gib": args.gib, "mem_total_kib": memory,
        "kernel": platform.release(), "arch": platform.machine(), "cpus": os.cpu_count(),
        "binary_bytes": binary.stat().st_size, "sha256": binary_hash(binary),
        "elapsed_s": samples[-1][0] - start, "deploy_running_s": deployed - start,
        "sse_events": events, **summarize(samples, latencies, deployed),
    }, sort_keys=True))


if __name__ == "__main__":
    main()
