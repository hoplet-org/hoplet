#!/usr/bin/env bash
# Run inside the guest in a scratch copy of the parent benchmark directory.
set -eu
label=${1:?supply a unique label}
python3 idle-tracking/profile.py >"$label.cpu" &
pid=$!
trap 'kill "$pid"' EXIT
bash run "$label"
for i in {1..6}; do
  wrk -t2 -c16 --latency -H 'Host: web.test' -d10s http://127.0.0.1/
done >"$label.long"
