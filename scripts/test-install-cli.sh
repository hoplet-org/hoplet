#!/usr/bin/env bash
# Tests packaging/install-cli.sh against a local HTTP server serving fake
# release assets. Uses a temporary HOME so nothing on the host is modified.
set -euo pipefail

cd "$(dirname "$0")/.."
INSTALLER="$PWD/packaging/install-cli.sh"
[ -f "$INSTALLER" ] || { echo "error: missing $INSTALLER" >&2; exit 1; }

tmp=$(mktemp -d)
server_pid=""
cleanup() {
  if [ -n "$server_pid" ]; then
    kill "$server_pid" >/dev/null 2>&1 || true
    wait "$server_pid" >/dev/null 2>&1 || true
  fi
  rm -rf "$tmp"
}
trap cleanup EXIT

# Detect host platform name the same way install-cli.sh does.
case "$(uname -s)" in
  Linux) os=linux ;;
  Darwin) os=macos ;;
  *) echo "error: unsupported test OS $(uname -s)" >&2; exit 1 ;;
esac
case "$(uname -m)" in
  x86_64 | amd64) arch=x64 ;;
  aarch64 | arm64) arch=arm64 ;;
  *) echo "error: unsupported test arch $(uname -m)" >&2; exit 1 ;;
esac
archive="hoplet-cli-${os}-${arch}.tar.gz"

hash_file() {
  if command -v sha256sum >/dev/null 2>&1; then
    sha256sum "$1" | awk '{ print $1 }'
  else
    shasum -a 256 "$1" | awk '{ print $1 }'
  fi
}

make_archive() { # dest_dir version
  local dest=$1 ver=$2
  local stage="$tmp/stage-$ver"
  rm -rf "$stage"
  mkdir -p "$stage" "$dest"
  cat > "$stage/hoplet" <<EOF
#!/bin/sh
echo "hoplet $ver"
EOF
  chmod 0755 "$stage/hoplet"
  echo "test license" > "$stage/LICENSE"
  tar -C "$stage" -czf "$dest/$archive" hoplet LICENSE
  local h
  h=$(hash_file "$dest/$archive")
  printf '%s  %s\n' "$h" "$archive" > "$dest/SHA256SUMS"
}

serve_root="$tmp/www"
make_archive "$serve_root/good" "1.0.0"
make_archive "$serve_root/reinstall" "1.2.3"
make_archive "$serve_root/bad" "9.9.9"
printf '%s  %s\n' "0000000000000000000000000000000000000000000000000000000000000000" "$archive" > "$serve_root/bad/SHA256SUMS"

make_archive "$serve_root/missing-entry" "2.0.0"
printf '%s  %s\n' "1111111111111111111111111111111111111111111111111111111111111111" "hoplet-cli-other-arch.tar.gz" > "$serve_root/missing-entry/SHA256SUMS"

# Start local HTTP server on an ephemeral port using Python.
port_file="$tmp/port"
python3 - "$serve_root" "$port_file" <<'PY' &
import functools, http.server, socketserver, sys
root, port_file = sys.argv[1], sys.argv[2]
handler = functools.partial(http.server.SimpleHTTPRequestHandler, directory=root)
class QuietHandler(http.server.SimpleHTTPRequestHandler):
    def log_message(self, format, *args):
        pass
handler = functools.partial(QuietHandler, directory=root)
with socketserver.TCPServer(("127.0.0.1", 0), handler) as httpd:
    with open(port_file, "w") as f:
        f.write(str(httpd.server_address[1]))
    httpd.serve_forever()
PY
server_pid=$!

for _ in $(seq 1 50); do
  [ -s "$port_file" ] && break
  sleep 0.1
done
[ -s "$port_file" ] || { echo "error: local HTTP server did not start" >&2; exit 1; }
port=$(cat "$port_file")
base="http://127.0.0.1:$port"

fake_home="$tmp/home"
mkdir -p "$fake_home"
bin_dir="$fake_home/.local/bin"

pass() { printf '  ok    %s\n' "$1"; }
fail() { printf '  FAIL  %s\n' "$1"; exit 1; }

echo "== install-cli.sh tests ($base)"

# 1. Fresh install via piped sh
out=$(HOME="$fake_home" SHELL=/bin/zsh HOPLET_DOWNLOAD_BASE="$base/good" sh < "$INSTALLER" 2>&1)
[ -x "$bin_dir/hoplet" ] || fail "fresh install binary missing"
got=$("$bin_dir/hoplet")
[ "$got" = "hoplet 1.0.0" ] || fail "fresh install version mismatch (got '$got')"
printf '%s' "$out" | grep -q 'hoplet login https://your-server' || fail "missing login next step"
printf '%s' "$out" | grep -q 'hoplet mcp' || fail "missing mcp next step"
printf '%s' "$out" | grep -q '.zshrc' || fail "missing zsh PATH hint"
pass "fresh install (piped sh) and next steps / PATH hint"

# 2. Checksum mismatch refuses and leaves old binary intact
if err=$(HOME="$fake_home" HOPLET_DOWNLOAD_BASE="$base/bad" sh "$INSTALLER" 2>&1); then
  fail "checksum mismatch unexpectedly succeeded"
fi
printf '%s' "$err" | grep -qi 'SHA-256' || fail "checksum error did not mention SHA-256 (got: $err)"
got=$("$bin_dir/hoplet")
[ "$got" = "hoplet 1.0.0" ] || fail "old binary was modified after checksum failure (got '$got')"
pass "checksum mismatch rejected and existing binary preserved"

# 3. Missing checksum entry refuses and leaves old binary intact
if err=$(HOME="$fake_home" HOPLET_DOWNLOAD_BASE="$base/missing-entry" sh "$INSTALLER" 2>&1); then
  fail "missing checksum entry unexpectedly succeeded"
fi
got=$("$bin_dir/hoplet")
[ "$got" = "hoplet 1.0.0" ] || fail "old binary was modified after missing checksum entry"
pass "missing SHA256SUMS entry rejected and existing binary preserved"

# 4. Reinstall replaces existing binary cleanly (and warns about earlier PATH binary)
shadow_dir="$tmp/shadow"
mkdir -p "$shadow_dir"
printf '#!/bin/sh\necho shadow\n' > "$shadow_dir/hoplet"
chmod 0755 "$shadow_dir/hoplet"
out=$(HOME="$fake_home" PATH="$shadow_dir:$PATH" HOPLET_DOWNLOAD_BASE="$base/reinstall" sh "$INSTALLER" 2>&1)
got=$("$bin_dir/hoplet")
[ "$got" = "hoplet 1.2.3" ] || fail "reinstall version mismatch (got '$got')"
printf '%s' "$out" | grep -qi 'earlier on PATH' || fail "missing shadow PATH warning (got: $out)"
pass "reinstall updated binary and warned about shadowed binary on PATH"

# 5. Unsupported architecture fails clearly
shim_dir="$tmp/shim-arch"
mkdir -p "$shim_dir"
cat > "$shim_dir/uname" <<'EOF'
#!/bin/sh
if [ "${1:-}" = "-s" ]; then echo Linux; else echo mips64; fi
EOF
chmod 0755 "$shim_dir/uname"
if err=$(HOME="$fake_home" PATH="$shim_dir:$PATH" HOPLET_DOWNLOAD_BASE="$base/good" sh "$INSTALLER" 2>&1); then
  fail "unsupported arch unexpectedly succeeded"
fi
printf '%s' "$err" | grep -qi 'unsupported architecture' || fail "unexpected arch error: $err"
pass "unsupported architecture rejected clearly"

# 6. Uninstall removes binary
HOME="$fake_home" sh "$INSTALLER" --uninstall >/dev/null
[ ! -e "$bin_dir/hoplet" ] || fail "uninstall did not remove binary"
HOME="$fake_home" sh "$INSTALLER" --uninstall >/dev/null
pass "uninstall removes binary cleanly and is idempotent"

echo "all install-cli.sh tests passed"
