#!/usr/bin/env bash
# Exercise the real builder against a loopback-only disposable registry.
set -euo pipefail
cd "$(dirname "$0")/../.."
work=$(mktemp -d)
registry=""
cleanup() {
  if [[ -n "$registry" ]]; then docker rm -fv "$registry" >/dev/null; fi
  rm -rf -- "$work"
}
trap cleanup EXIT
password=$(openssl rand -hex 24)
printf '%s\n' "$password" | docker run --rm -i httpd:2-alpine htpasswd -niB builder > "$work/htpasswd"
registry=$(docker run -d -p 127.0.0.1::5000 \
  -v "$work/htpasswd:/auth/htpasswd:ro" \
  -e REGISTRY_AUTH=htpasswd -e REGISTRY_AUTH_HTPASSWD_REALM=machines \
  -e REGISTRY_AUTH_HTPASSWD_PATH=/auth/htpasswd registry:2)
port=$(docker port "$registry" 5000/tcp | cut -d: -f2)
export HOPLET_AGENT_E2E="127.0.0.1:$port"
export HOPLET_AGENT_E2E_AUTH="builder:$password"
printf 'user = "%s"\n' "$HOPLET_AGENT_E2E_AUTH" | curl --config - --retry 10 --retry-connrefused --retry-delay 1 -fsS "http://$HOPLET_AGENT_E2E/v2/" >/dev/null
cargo test -p hoplet-agent --test docker_e2e -- --ignored
