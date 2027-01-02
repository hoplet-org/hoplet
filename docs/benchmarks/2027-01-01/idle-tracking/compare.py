"""Compare recorded guest runs. Pass labels without extensions."""
import json
import re
import statistics
import sys
from pathlib import Path

for label in sys.argv[1:]:
    data = json.loads(Path(label + ".json").read_text())
    runs = data["runs"]
    light = sorted(t for r in runs for t in r["latency"])
    samples = [json.loads(line)[1] for line in Path(label + ".cpu").read_text().splitlines()[1:]]
    busy = [s for s in samples if s.get("wrk", 0) > 0 and s.get("nginx", 0) >= 5]
    extra = Path(label + ".long").read_text()
    print(label, data["hash"][:8], "light", [light[i-1] for i in (750, 1425, 1485)])
    for run in runs:
        print(re.search(r"Requests/sec:\s+([\d.]+)", run["wrk"])[1],
              re.search(r"99%\s+(\S+)", run["wrk"])[1], round(run["cpu"], 1))
    print("back-to-back", re.findall(r"Requests/sec:\s+([\d.]+)", extra))
    print("busy samples", len(busy), {k: statistics.median(s.get(k, 0) for s in busy)
          for k in sorted(set().union(*busy))})
    for result in [extra, *(r["wrk"] for r in runs)]:
        assert "Socket errors" not in result and "Non-2xx" not in result
