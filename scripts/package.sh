#!/usr/bin/env bash
# Builds a release bundle for Linux servers:
#
#   scripts/package.sh   ->  dist/hoplet-<version>-<arch>-linux.tar.gz
#
# The binaries are built inside Debian 12 so they link against an old glibc
# and run on every supported distribution (Debian 12+, Ubuntu 24.04+,
# Fedora/RHEL 9+), whatever this machine runs. Needs docker (or podman, with
# ENGINE=podman) and pnpm.
#
# On the server:  tar xzf hoplet-*.tar.gz && cd hoplet-*/ && sudo ./install.sh
set -euo pipefail
cd "$(dirname "$0")/.."

machine=$(uname -m)
case "$machine" in
  x86_64 | amd64) arch=x86_64 ;;
  aarch64 | arm64) arch=aarch64 ;;
  *)
    echo "error: unsupported architecture '$machine' (expected x86_64 or aarch64)" >&2
    exit 1
    ;;
esac

version=$(awk '/^\[workspace\.package\]/{s=1;next} /^\[/{s=0} s && /^version *=/{sub(/^[^"]*"/,""); sub(/".*$/,""); print; exit}' Cargo.toml)
name=hoplet-$version-$arch-linux
RUST_IMAGE="${RUST_IMAGE:-docker.io/library/rust:1.95-bookworm}"
ENGINE=${ENGINE:-docker}
# Rootless Podman maps the container's users onto subordinate IDs; keep-id
# makes the build write files as this user, as -u does on Docker.
user_flags=(-u "$(id -u):$(id -g)")
[ "$ENGINE" = podman ] && user_flags=(--userns=keep-id "${user_flags[@]}")

echo "==> building the dashboard"
pnpm install --frozen-lockfile --silent
pnpm build:web >/dev/null

echo "==> building the binaries in $RUST_IMAGE"
mkdir -p target/bookworm/cargo-home
"$ENGINE" run --rm \
  "${user_flags[@]}" \
  -e CARGO_HOME=/cargo -e HOME=/tmp \
  -e HOPLET_TELEMETRY_URL="${HOPLET_TELEMETRY_URL:-}" \
  -v "$PWD:/src" -w /src \
  -v "$PWD/target/bookworm/cargo-home:/cargo" \
  "$RUST_IMAGE" \
  cargo build --release --locked --target-dir target/bookworm -p hoplet-server -p hoplet-cli -p hoplet-agent

out=dist/$name
rm -rf "$out"
mkdir -p "$out"
agent_arch=x64
if [[ "$arch" == aarch64 ]]; then agent_arch=arm64; fi
tar -czf "dist/hoplet-agent-linux-$agent_arch.tar.gz" LICENSE -C target/bookworm/release hoplet-agent
cp target/bookworm/release/hoplet-server target/bookworm/release/hoplet "$out/"
cp packaging/install.sh packaging/hoplet.service "$out/"
cp docs/deploy-on-a-server.md "$out/README.md"
chmod 0755 "$out/install.sh"
cp packaging/install.sh dist/install.sh
chmod 0755 dist/install.sh
tar -C dist -czf "dist/$name.tar.gz" "$name"
(cd dist && sha256sum "$name.tar.gz" > "$name.tar.gz.sha256")
echo "==> dist/$name.tar.gz ($(du -h "dist/$name.tar.gz" | cut -f1))"
echo "==> dist/install.sh"
