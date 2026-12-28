#!/usr/bin/env bash
# Verifies that a release staging directory contains every expected asset (and
# nothing else), verifies server tarball sidecar hashes, and writes SHA256SUMS.
#
# Usage: scripts/release/check-assets.sh <dir> <version>
set -euo pipefail

if [ $# -ne 2 ]; then
  echo "usage: $0 <assets-dir> <version>" >&2
  exit 2
fi

dir=$1
version=${2#v}

[ -d "$dir" ] || { echo "error: directory does not exist: $dir" >&2; exit 1; }
[ -n "$version" ] || { echo "error: version is empty" >&2; exit 1; }

expected=(
  "hoplet-${version}-x86_64-linux.tar.gz"
  "hoplet-${version}-x86_64-linux.tar.gz.sha256"
  "hoplet-${version}-aarch64-linux.tar.gz"
  "hoplet-${version}-aarch64-linux.tar.gz.sha256"
  "hoplet-cli-linux-x64.tar.gz"
  "hoplet-cli-linux-arm64.tar.gz"
  "hoplet-cli-macos-x64.tar.gz"
  "hoplet-cli-macos-arm64.tar.gz"
  "hoplet-cli-windows-x64.zip"
  "hoplet-cli-windows-arm64.zip"
  "hoplet-desktop-macos-arm64.dmg"
  "hoplet-desktop-macos-x64.dmg"
  "hoplet-desktop-macos-arm64.app.tar.gz"
  "hoplet-desktop-macos-x64.app.tar.gz"
  "hoplet-desktop-windows-x64-setup.exe"
  "hoplet-desktop-windows-arm64-setup.exe"
  "hoplet-desktop-linux-x64.AppImage"
  "hoplet-desktop-linux-x64.deb"
  "hoplet-desktop-linux-x64.rpm"
  "hoplet-desktop-linux-arm64.AppImage"
  "hoplet-desktop-linux-arm64.deb"
  "hoplet-desktop-linux-arm64.rpm"
  "latest.json"
  "install.sh"
  "install-agent.sh"
  "hoplet-agent.service"
  "hoplet-agent-linux-x64.tar.gz"
  "hoplet-agent-linux-arm64.tar.gz"
  "install-cli.sh"
  "install-cli.ps1"
)

missing=0
for f in "${expected[@]}"; do
  if [ ! -f "$dir/$f" ]; then
    echo "error: missing expected asset: $f" >&2
    missing=1
  elif [ ! -s "$dir/$f" ]; then
    echo "error: expected asset is empty: $f" >&2
    missing=1
  fi
done

# Check for unexpected files (ignore SHA256SUMS if re-run).
unexpected=0
expected_list=$(printf '%s\n' "${expected[@]}" "SHA256SUMS" | LC_ALL=C sort)
actual_list=$(find "$dir" -maxdepth 1 -mindepth 1 -printf '%f\n' | LC_ALL=C sort)
while IFS= read -r f; do
  [ -n "$f" ] || continue
  if ! printf '%s\n' "$expected_list" | grep -Fxq "$f"; then
    echo "error: unexpected asset in $dir: $f" >&2
    unexpected=1
  fi
done <<< "$actual_list"

if [ "$missing" -ne 0 ] || [ "$unexpected" -ne 0 ]; then
  exit 1
fi

# Verify server .sha256 sidecars match their tarballs.
for arch in x86_64 aarch64; do
  sidecar="hoplet-${version}-${arch}-linux.tar.gz.sha256"
  (cd "$dir" && sha256sum -c "$sidecar")
done

# Write SHA256SUMS covering every other asset in deterministic sorted order.
sorted_expected=$(printf '%s\n' "${expected[@]}" | LC_ALL=C sort)
(
  cd "$dir"
  rm -f SHA256SUMS
  while IFS= read -r f; do
    sha256sum "$f"
  done <<< "$sorted_expected" > SHA256SUMS
  sha256sum -c SHA256SUMS >/dev/null
)

echo "ok: verified ${#expected[@]} assets and wrote SHA256SUMS"
