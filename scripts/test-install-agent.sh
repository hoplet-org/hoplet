#!/bin/bash
# Offline behaviour tests for packaging/install-agent.sh.
set -uo pipefail

cd "$(dirname "$0")/.." || exit 1
INSTALLER=$PWD/packaging/install-agent.sh
UNIT_SRC=$PWD/packaging/hoplet-agent.service
W=$(mktemp -d) || exit 1
trap 'rm -rf "$W"' EXIT

pass=0; fail=0
ok()   { pass=$((pass+1)); echo "PASS: $1"; }
bad()  { fail=$((fail+1)); echo "FAIL: $1"; [ -n "${2:-}" ] && echo "      $2"; }
expect_rc() { # name want_rc got_rc
  if [ "$2" = "$3" ]; then ok "$1"; else bad "$1" "exit $3, want $2"; fi
}

# ---- fake release: archive + unit + SHA256SUMS -------------------------------
arch=x64
case "$(uname -m)" in aarch64|arm64) arch=arm64 ;; esac
REL="$W/rel"; mkdir -p "$REL/payload"
printf '#!/bin/sh\necho hoplet-agent fake\n' > "$REL/payload/hoplet-agent"
chmod 0755 "$REL/payload/hoplet-agent"
tar -czf "$REL/hoplet-agent-linux-$arch.tar.gz" -C "$REL/payload" hoplet-agent
cp "$UNIT_SRC" "$REL/hoplet-agent.service"
( cd "$REL" && sha256sum hoplet-agent-linux-$arch.tar.gz hoplet-agent.service > SHA256SUMS )
BASE="file://$REL"

# ---- fake systemctl: logs argv; `is-active` reports inactive ------------------
FAKE="$W/bin"; mkdir -p "$FAKE"
cat > "$FAKE/systemctl" <<EOF
#!/bin/sh
echo "\$*" >> "$W/systemctl.log"
case "\$1" in is-active) exit 3 ;; esac
exit 0
EOF
chmod +x "$FAKE/systemctl"
SYS="$FAKE/systemctl"

reset_log() { : > "$W/systemctl.log"; }
has_call()  { grep -qx -- "$1" "$W/systemctl.log"; }
new_root()  { local r="$W/root.$1"; rm -rf "$r"; mkdir -p "$r/etc"; printf 'root:x:0:\ndocker:x:999:\n' > "$r/etc/group"; echo "$r"; }
new_root_nodocker() { local r="$W/root.$1"; rm -rf "$r"; mkdir -p "$r/etc"; printf 'root:x:0:\n' > "$r/etc/group"; echo "$r"; }
run_inst() { # root args...
  local r=$1; shift
  HOPLET_AGENT_ROOT="$r" HOPLET_DOWNLOAD_BASE="$BASE" HOPLET_AGENT_SYSTEMCTL="$SYS" \
    sh "$INSTALLER" "$@"
}

# 1. Plain install (no --start): files placed, nothing enabled or started.
R=$(new_root plain); reset_log
out=$(run_inst "$R" 2>&1); rc=$?
expect_rc "plain install exits 0" 0 $rc
[ -x "$R/usr/local/bin/hoplet-agent" ] && ok "binary installed executable" || bad "binary installed executable" "$out"
[ "$(stat -c %a "$R/etc/systemd/system/hoplet-agent.service")" = 644 ] && ok "unit mode 0644" || bad "unit mode 0644"
cmp -s "$UNIT_SRC" "$R/etc/systemd/system/hoplet-agent.service" && ok "unit content matches packaging/hoplet-agent.service" || bad "unit content matches"
[ "$(stat -c %a "$R/etc/hoplet-agent")" = 750 ] && ok "config dir mode 0750" || bad "config dir mode 0750"
[ "$(stat -c %a "$R/var/lib/hoplet-agent")" = 700 ] && ok "state dir mode 0700" || bad "state dir mode 0700"
[ ! -e "$R/etc/hoplet-agent/agent.json" ] && ok "installer never creates agent.json" || bad "installer never creates agent.json"
has_call "daemon-reload" && ok "daemon-reload called" || bad "daemon-reload called" "$(cat "$W/systemctl.log")"
has_call "enable --now hoplet-agent.service" && bad "no enable without --start" || ok "no enable/start without --start"
grep -q "not started" <<<"$out" && ok "output says service not started" || bad "output says service not started" "$out"

# 2. Re-install keeps an existing agent.json byte-for-byte.
R=$(new_root keep); reset_log
mkdir -p "$R/etc/hoplet-agent"; printf '{"controller_url":"https://x"}' > "$R/etc/hoplet-agent/agent.json"
before=$(sha256sum "$R/etc/hoplet-agent/agent.json" | cut -d' ' -f1)
run_inst "$R" >/dev/null 2>&1; rc=$?
after=$(sha256sum "$R/etc/hoplet-agent/agent.json" | cut -d' ' -f1)
expect_rc "reinstall with config exits 0" 0 $rc
[ "$before" = "$after" ] && ok "existing agent.json untouched" || bad "existing agent.json untouched"

# 3. --start refused without enrollment; nothing installed, nothing started.
R=$(new_root noenroll); reset_log
out=$(run_inst "$R" --start 2>&1); rc=$?
expect_rc "--start without enrollment exits nonzero" 1 $rc
grep -q "not enrolled" <<<"$out" && ok "refusal names enrollment" || bad "refusal names enrollment" "$out"
[ ! -e "$R/usr/local/bin/hoplet-agent" ] && ok "refused start installs nothing" || bad "refused start installs nothing"
[ ! -s "$W/systemctl.log" ] && ok "refused start calls no systemctl" || bad "refused start calls no systemctl" "$(cat "$W/systemctl.log")"

# 4. Empty agent.json counts as not enrolled.
R=$(new_root empty); reset_log
mkdir -p "$R/etc/hoplet-agent"; : > "$R/etc/hoplet-agent/agent.json"
run_inst "$R" --start >/dev/null 2>&1; rc=$?
expect_rc "--start with empty agent.json refused" 1 $rc

# 5. --start refused when docker group is missing.
R=$(new_root_nodocker nodocker); reset_log
mkdir -p "$R/etc/hoplet-agent"; echo '{}' > "$R/etc/hoplet-agent/agent.json"
out=$(run_inst "$R" --start 2>&1); rc=$?
expect_rc "--start without docker group exits nonzero" 1 $rc
grep -q "docker group" <<<"$out" && ok "refusal names docker group" || bad "refusal names docker group" "$out"
[ ! -s "$W/systemctl.log" ] && ok "no systemctl when docker group missing" || bad "no systemctl when docker group missing"

R=$(new_root_nodocker podman); reset_log
mkdir -p "$R/etc/hoplet-agent"; echo '{}' > "$R/etc/hoplet-agent/agent.json"
out=$(run_inst "$R" --podman --start 2>&1); rc=$?
expect_rc "Podman starts without a docker group" 0 $rc
if grep -q '^SupplementaryGroups=docker' "$R/etc/systemd/system/hoplet-agent.service"; then
  bad "Podman unit requested Docker access"
else
  ok "Podman unit has no Docker group"
fi

# 6. --start with enrollment and docker group enables and starts.
R=$(new_root start); reset_log
mkdir -p "$R/etc/hoplet-agent"; echo '{}' > "$R/etc/hoplet-agent/agent.json"
out=$(run_inst "$R" --start 2>&1); rc=$?
expect_rc "--start after enrollment exits 0" 0 $rc
has_call "enable --now hoplet-agent.service" && ok "enable --now issued after enrollment" || bad "enable --now issued after enrollment" "$(cat "$W/systemctl.log")"

# 7. --start is refused when systemctl fails to start the unit.
R=$(new_root startfail); reset_log
mkdir -p "$R/etc/hoplet-agent"; echo '{}' > "$R/etc/hoplet-agent/agent.json"
cat > "$FAKE/systemctl-fail" <<'EOF'
#!/bin/sh
case "$1" in enable) exit 1 ;; esac
exit 0
EOF
chmod +x "$FAKE/systemctl-fail"
HOPLET_AGENT_ROOT="$R" HOPLET_DOWNLOAD_BASE="$BASE" HOPLET_AGENT_SYSTEMCTL="$FAKE/systemctl-fail" \
  sh "$INSTALLER" --start >/dev/null 2>&1; rc=$?
expect_rc "failed enable is reported as failure" 1 $rc

# 8. Tampered archive is rejected and nothing is installed.
R=$(new_root tamper); reset_log
TAMP="$W/tamper"; rm -rf "$TAMP"; cp -r "$REL" "$TAMP"
echo junk >> "$TAMP/hoplet-agent-linux-$arch.tar.gz"
out=$(HOPLET_AGENT_ROOT="$R" HOPLET_DOWNLOAD_BASE="file://$TAMP" HOPLET_AGENT_SYSTEMCTL="$SYS" sh "$INSTALLER" 2>&1); rc=$?
expect_rc "tampered archive exits nonzero" 1 $rc
grep -q "SHA-256 verification failed" <<<"$out" && ok "tampered archive reports checksum failure" || bad "tampered archive reports checksum failure" "$out"
[ ! -e "$R/usr/local/bin/hoplet-agent" ] && ok "tampered archive installs nothing" || bad "tampered archive installs nothing"

# 9. Tampered unit is rejected.
R=$(new_root tamperunit)
TAMP2="$W/tamper2"; rm -rf "$TAMP2"; cp -r "$REL" "$TAMP2"
echo '# injected' >> "$TAMP2/hoplet-agent.service"
out=$(HOPLET_AGENT_ROOT="$R" HOPLET_DOWNLOAD_BASE="file://$TAMP2" HOPLET_AGENT_SYSTEMCTL="$SYS" sh "$INSTALLER" 2>&1); rc=$?
expect_rc "tampered unit exits nonzero" 1 $rc
[ ! -e "$R/etc/systemd/system/hoplet-agent.service" ] && ok "tampered unit is not installed" || bad "tampered unit is not installed"

# 10. Missing release asset fails clearly.
R=$(new_root missing)
MISS="$W/missing"; rm -rf "$MISS"; mkdir -p "$MISS"; cp "$REL/SHA256SUMS" "$MISS/"
out=$(HOPLET_AGENT_ROOT="$R" HOPLET_DOWNLOAD_BASE="file://$MISS" HOPLET_AGENT_SYSTEMCTL="$SYS" sh "$INSTALLER" 2>&1); rc=$?
expect_rc "missing asset exits nonzero" 1 $rc

# 11. Uninstall keeps config and state; purge removes them.
R=$(new_root un); reset_log
run_inst "$R" >/dev/null 2>&1
mkdir -p "$R/etc/hoplet-agent" "$R/var/lib/hoplet-agent/journal"; echo '{}' > "$R/etc/hoplet-agent/agent.json"; echo k > "$R/var/lib/hoplet-agent/journal/x"
HOPLET_AGENT_ROOT="$R" HOPLET_AGENT_SYSTEMCTL="$SYS" sh "$INSTALLER" --uninstall >/dev/null 2>&1; rc=$?
expect_rc "uninstall exits 0" 0 $rc
[ ! -e "$R/usr/local/bin/hoplet-agent" ] && [ ! -e "$R/etc/systemd/system/hoplet-agent.service" ] && ok "uninstall removes binary and unit" || bad "uninstall removes binary and unit"
[ -e "$R/etc/hoplet-agent/agent.json" ] && [ -e "$R/var/lib/hoplet-agent/journal/x" ] && ok "uninstall keeps config and state" || bad "uninstall keeps config and state"
has_call "disable --now hoplet-agent.service" && ok "uninstall disables and stops the unit" || bad "uninstall disables and stops the unit" "$(cat "$W/systemctl.log")"
HOPLET_AGENT_ROOT="$R" HOPLET_AGENT_SYSTEMCTL="$SYS" sh "$INSTALLER" --uninstall --purge >/dev/null 2>&1; rc=$?
expect_rc "purge exits 0" 0 $rc
[ ! -e "$R/etc/hoplet-agent" ] && [ ! -e "$R/var/lib/hoplet-agent" ] && ok "purge removes config and state" || bad "purge removes config and state"

# 12. Flag validation.
R=$(new_root flags)
HOPLET_AGENT_ROOT="$R" sh "$INSTALLER" --purge >/dev/null 2>&1; expect_rc "--purge without --uninstall refused" 1 $?
HOPLET_AGENT_ROOT="$R" sh "$INSTALLER" --uninstall --start >/dev/null 2>&1; expect_rc "--start with --uninstall refused" 1 $?
HOPLET_AGENT_ROOT="$R" sh "$INSTALLER" --bogus >/dev/null 2>&1; expect_rc "unknown option refused" 1 $?
HOPLET_AGENT_ROOT="$R" sh "$INSTALLER" --version >/dev/null 2>&1; expect_rc "--version without value refused" 1 $?
sh "$INSTALLER" --help | grep -q -- "--start" && ok "--help documents --start" || bad "--help documents --start"

# 13. Without a staging root, a non-root run refuses before touching the host.
if [ "$(id -u)" -ne 0 ]; then
  out=$(HOPLET_DOWNLOAD_BASE="$BASE" sh "$INSTALLER" 2>&1); rc=$?
  expect_rc "non-root run refused" 1 $rc
  grep -q "must run as root" <<<"$out" && ok "non-root refusal message" || bad "non-root refusal message" "$out"
fi

# 14. A non-Linux OS is refused (simulated by shadowing uname).
UNAME="$W/uname-bin"; mkdir -p "$UNAME"
printf '#!/bin/sh\nif [ "$1" = -s ]; then echo Darwin; else echo arm64; fi\n' > "$UNAME/uname"; chmod +x "$UNAME/uname"
R=$(new_root darwin)
out=$(PATH="$UNAME:$PATH" HOPLET_AGENT_ROOT="$R" HOPLET_DOWNLOAD_BASE="$BASE" HOPLET_AGENT_SYSTEMCTL="$SYS" sh "$INSTALLER" 2>&1); rc=$?
expect_rc "non-Linux refused" 1 $rc
grep -q "Linux only" <<<"$out" && ok "non-Linux refusal message" || bad "non-Linux refusal message" "$out"

echo
echo "passed=$pass failed=$fail"
[ "$fail" = 0 ]
