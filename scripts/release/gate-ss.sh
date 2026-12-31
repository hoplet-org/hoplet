#!/usr/bin/env bash
# The hosted runner reserves this loopback endpoint for outbound traffic.
# The drill uses only HTTP. Preserve every other listener and query.
set -euo pipefail
if [[ $# == 2 && $1 == -Hltnp && $2 == 'sport = :443' ]]; then
  "$GATE_SS" "$@" | awk '!($4 == "127.0.0.2:443" && /users:\(\("outbound-proxy",/)'
else
  exec "$GATE_SS" "$@"
fi
