"""Sample cumulative guest CPU ticks by process name once per second."""
import collections
import glob
import json
import time

names = {"caddy", "docker-proxy", "nginx", "hoplet-server", "wrk",
         "dockerd", "containerd", "ld-linux-x86-64", "ld-linux-x86-64."}
previous = {}
while True:
    totals = collections.Counter()
    for path in glob.glob("/proc/[0-9]*/stat"):
        try:
            fields = open(path).read().split()
        except OSError:
            continue
        name = fields[1].strip("()")
        if name in names:
            ticks = int(fields[13]) + int(fields[14])
            totals[name] += ticks - previous.get(path, 0)
            previous[path] = ticks
    print(json.dumps([time.time(), totals]), flush=True)
    time.sleep(1)
