#!/usr/bin/env bash
# Generates GitHub Release notes listing each asset by OS/architecture and
# stating signing status plainly.
#
# Usage: scripts/release/notes.sh <version> <macos_signed: true|false> > release-notes.md
set -euo pipefail

if [ $# -ne 2 ]; then
  echo "usage: $0 <version> <macos_signed:true|false>" >&2
  exit 2
fi

version=${1#v}
macos_signed=$2

# GitHub's "latest" links skip pre-releases, so those need links and flags for this exact version.
base=https://github.com/hoplet-org/hoplet/releases/latest/download
server_args="" cli_args="" ps_env="" intro=""
case "$version" in
  *-*)
    base=https://github.com/hoplet-org/hoplet/releases/download/v$version
    server_args=" -s -- --version $version"
    cli_args=" -s -- --version $version"
    ps_env="\$env:HOPLET_VERSION=\"$version\"; "
    intro="**This is a pre-release for testing.** Expect rough edges, and don't rely on it for anything important yet."
    ;;
esac

[ -z "$intro" ] || printf '%s\n\n' "$intro"

cat <<EOF
## Quick install

- **Server (Linux, systemd):**
  \`\`\`sh
  curl -fsSL $base/install.sh | sudo bash$server_args
  \`\`\`
- **CLI (macOS and Linux, no root):**
  \`\`\`sh
  curl -fsSL $base/install-cli.sh | sh$cli_args
  \`\`\`
- **CLI (Windows, PowerShell):**
  \`\`\`powershell
  ${ps_env}irm $base/install-cli.ps1 | iex
  \`\`\`

## Downloads

| Component | Platform | File |
| --- | --- | --- |
| Server | Linux x86_64 | \`hoplet-${version}-x86_64-linux.tar.gz\` (+ \`.sha256\`) |
| Server | Linux aarch64 | \`hoplet-${version}-aarch64-linux.tar.gz\` (+ \`.sha256\`) |
| CLI | Linux x64 (static musl) | \`hoplet-cli-linux-x64.tar.gz\` |
| CLI | Linux arm64 (static musl) | \`hoplet-cli-linux-arm64.tar.gz\` |
| CLI | macOS x64 | \`hoplet-cli-macos-x64.tar.gz\` |
| CLI | macOS arm64 | \`hoplet-cli-macos-arm64.tar.gz\` |
| CLI | Windows x64 | \`hoplet-cli-windows-x64.zip\` |
| CLI | Windows arm64 | \`hoplet-cli-windows-arm64.zip\` |
| Desktop | macOS arm64 (Apple Silicon) | \`hoplet-desktop-macos-arm64.dmg\` |
| Desktop | macOS x64 (Intel) | \`hoplet-desktop-macos-x64.dmg\` |
| Desktop | Windows x64 | \`hoplet-desktop-windows-x64-setup.exe\` |
| Desktop | Windows arm64 | \`hoplet-desktop-windows-arm64-setup.exe\` |
| Desktop | Linux x64 | \`hoplet-desktop-linux-x64.{AppImage,deb,rpm}\` |
| Desktop | Linux arm64 | \`hoplet-desktop-linux-arm64.{AppImage,deb,rpm}\` |
| Desktop updates | Used by the app, not for installing | \`hoplet-desktop-macos-{arm64,x64}.app.tar.gz\`, \`latest.json\` |
| Scripts | Linux / macOS / Windows | \`install.sh\`, \`install-cli.sh\`, \`install-cli.ps1\` |
| Checksums | All assets above | \`SHA256SUMS\` |

## Code signing

EOF

if [ "$macos_signed" = "true" ]; then
  echo "- **macOS:** Desktop builds are signed and notarized with Apple."
else
  cat <<'EOF'
- **macOS:** Builds are **not signed with an Apple Developer certificate** (the desktop app is ad-hoc signed and not notarized). When macOS blocks the first launch, open **System Settings → Privacy & Security** and choose **Open Anyway**.
EOF
fi

cat <<'EOF'
- **Windows:** CLI and desktop builds are **not code-signed**. Windows SmartScreen may show a warning on first launch.

## Verification

Verify any downloaded file against `SHA256SUMS` (also attested with GitHub build provenance):

```sh
sha256sum -c SHA256SUMS --ignore-missing
```
EOF
