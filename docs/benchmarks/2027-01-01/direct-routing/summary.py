"""Run from this directory to recompute the matched HTTP and memory table."""
import json
import re
import statistics as st
from pathlib import Path


def load(name):
    return json.loads(Path(name).read_text())


def pss(row, groups):
    return sum(value for key, value in row["kib"].items()
               if key.split("/")[0] in groups or key == "other/dokku-event-lis") / 1024


print("Stack | RPS | range | p99 ms | light p50/p95/p99 ms | CPU busy/idle | disk MiB | PSS stack/all MiB | redeploy s")
for name in ["hoplet", "dokploy", "coolify", "dokku"]:
    http = load(name + ".json")
    mem = load(name + "-pss.json")
    assert http["hash"] == mem["hash"] == "201cd1bf3d32e7f5fd8aa22c6de5370852fe03fb654ee22d345dd82f16a246a0"
    assert len(mem["rows"]) == 31 and len(http["runs"]) == 3
    rates, tails, busy, light = [], [], [], []
    for run in http["runs"]:
        raw = run["wrk"]
        assert "Socket errors" not in raw and "Non-2xx" not in raw
        rates.append(float(re.search(r"Requests/sec:\s+([\d.]+)", raw)[1]))
        tails.append(float(re.search(r"99%\s+([\d.]+)ms", raw)[1]))
        busy.append(run["cpu"])
        light.extend(run["latency"])
    assert len(light) == 1500
    light.sort()
    idle = http["idle"]
    writes = idle["samples"][-1][3] - idle["samples"][0][3]
    groups = {"platform", "proxy"}
    stack = st.median(pss(r, groups) for r in mem["rows"])
    total = st.median(pss(r, groups | {"runtime", "app"}) for r in mem["rows"])
    start, end = map(float, Path(name + "-deploy.txt").read_text().split())
    print(name, round(st.median(rates)), (round(min(rates)), round(max(rates))),
          st.median(tails), [round(light[i-1], 3) for i in (750,1425,1485)],
          round(st.median(busy),1), round(idle["cpu"],2), round(writes,2),
          round(stack,1), round(total,1), round(end-start,2), sep=" | ")
