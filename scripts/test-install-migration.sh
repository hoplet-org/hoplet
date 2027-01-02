#!/usr/bin/env bash
# Runs packaging/install.sh against stubbed system commands and temporary paths.
# Nothing outside the temporary directory is written and no real service is touched.
set -euo pipefail
ROOT=$(cd "$(dirname "$0")/.." && pwd)
T=$(mktemp -d)
trap 'rm -rf "$T"' EXIT
fail() { echo "FAIL: $*" >&2; cat "$T/out" "$T/calls" >&2 2>/dev/null || true; exit 1; }

reset() {
  rm -rf "$T/root" "$T/bundle" "$T/stubs" "$T/calls" "$T/out"
  mkdir -p "$T/root/bin" "$T/root/etc" "$T/root/systemd" "$T/bundle" "$T/stubs"
  : > "$T/calls"
  sed -e "s#^BIN_DIR=.*#BIN_DIR=$T/root/bin#" \
      -e "s#^DATA_DIR=.*#DATA_DIR=$T/root/data#" \
      -e "s#^CONF_DIR=.*#CONF_DIR=$T/root/etc#" \
      -e "s#^UNIT=.*#UNIT=$T/root/systemd/hoplet.service#" \
      -e "s#^DROPIN_DIR=.*#DROPIN_DIR=$T/root/systemd/hoplet.service.d#" \
      -e "s#^SYSCTL_FILE=.*#SYSCTL_FILE=$T/root/sysctl.conf#" \
      -e "s#/etc/subuid#$T/root/subuid#g; s#/etc/subgid#$T/root/subgid#g" \
      -e "s#/run/user/#$T/root/run/user/#g; s#/var/lib/cni#$T/root/cni#g" \
      "$ROOT/packaging/install.sh" > "$T/bundle/install.sh"
  : > "$T/bundle/hoplet.service"
  : > "$T/bundle/hoplet"
  cat > "$T/bundle/hoplet-server" <<STUB
#!/usr/bin/env bash
echo "hoplet-server \$*" >> "$T/calls"
case "\$*" in
  --help) echo "      --migration" ;;
  *setup-token) echo TOKEN ;;
esac
STUB
  chmod +x "$T/bundle/hoplet-server"
  for c in systemctl docker ss id useradd usermod runuser curl git chown install sleep podman loginctl newuidmap newgidmap sysctl; do
    cat > "$T/stubs/$c" <<STUB
#!/usr/bin/env bash
echo "$c \$*" >> "$T/calls"
STUB
    chmod +x "$T/stubs/$c"
  done
  cat >> "$T/stubs/id" <<'STUB'
case "$*" in -u) echo 0 ;; "-u hoplet") echo 999 ;; esac
STUB
  cat >> "$T/stubs/ss" <<'STUB'
for p in $OCCUPIED; do
  case "$*" in *":$p") echo "LISTEN 0 1 0.0.0.0:$p users:((\"proxy\"))" ;; esac
done
STUB
  cat >> "$T/stubs/runuser" <<'STUB'
while [ "$1" != -- ]; do shift; done
shift
exec "$@"
STUB
  # Real install(1) without ownership changes.
  cat >> "$T/stubs/install" <<'STUB'
args=()
while [ $# -gt 0 ]; do
  case "$1" in -o | -g) shift 2 ;; *) args+=("$1"); shift ;; esac
done
exec /usr/bin/install "${args[@]}"
STUB
  # Without an existing proxy container, `docker inspect` fails.
  cat >> "$T/stubs/docker" <<'STUB'
case "$1" in inspect) exit 1 ;; esac
STUB
}

run() { OCCUPIED="${OCCUPIED:-}" PATH="$T/stubs:$PATH" bash "$T/bundle/install.sh" "$@" > "$T/out" 2>&1; }
env_has() { grep -qx "$1" "$T/root/etc/hoplet.env" || fail "env is missing $1"; }
no_call() { if grep -Eq "$1" "$T/calls"; then fail "unexpected call matching $1"; fi; }
untouched() { no_call '^(useradd|usermod|install |systemctl (enable|restart|stop|disable))'; [ ! -e "$T/root/data" ] || fail "data directory was created"; }

# A sidecar install leaves the live proxy and its ports alone.
reset
OCCUPIED="80 443 2019 7460" run --migration --docker || fail "migration install failed"
env_has HOPLET_MIGRATION=true
env_has HOPLET_LISTEN=127.0.0.1:7461
env_has HOPLET_PUBLIC_URL=http://127.0.0.1:7461
env_has HOPLET_PROXY_DASHBOARD=false
env_has HOPLET_CADDY_ADMIN=http://127.0.0.1:2020
no_call '^docker (run|pull|stop|rm|start|restart)'
no_call '^docker buildx install|127\.0\.0\.1:2019'
grep -q 'ssh -L 7461:127.0.0.1:7461' "$T/out" || fail "no tunnel instructions"
grep -q 'dashboard-access local' "$T/calls" || fail "access was not set to local"

# An upgrade without the flag stays a sidecar on the recorded port.
: > "$T/calls"
OCCUPIED="80 443 7461" run || fail "upgrade failed"
env_has HOPLET_MIGRATION=true
env_has HOPLET_LISTEN=127.0.0.1:7461
no_call '^docker (run|pull|stop|rm|start|restart)'
grep -q '127.0.0.1:7461/api/v1/setup' "$T/calls" || fail "health check used the wrong port"

# Removing the sidecar never talks to any proxy.
: > "$T/calls"
run --uninstall || fail "uninstall failed"
no_call 'proxy-detach-dashboard'
no_call '^docker (run|pull|stop|rm|start|restart)'
if grep -q 'rm -f hoplet-caddy' "$T/out"; then fail "uninstall suggests removing a proxy"; fi

# Conflicts stop the installer before it changes anything.
for flags in "--migration" "--migration --podman" "--migration --docker --domain a.example" \
             "--migration --docker --tls auto" "--migration --docker --access public"; do
  reset
  # shellcheck disable=SC2086
  if run $flags --yes; then fail "accepted $flags"; fi
  untouched
done

# Explicit rootless target beside the running Docker source.
reset
mkdir -p "$T/root/run/user/999"
echo 'echo 5.1.0' >> "$T/stubs/podman"
OCCUPIED="80 443 18080 18443" run --migration --podman || fail "rootless migration failed"
env_has HOPLET_ENGINE=podman
env_has HOPLET_HTTP_PORT=18081
env_has HOPLET_HTTPS_PORT=18444
env_has HOPLET_PROXY_DASHBOARD=false
no_call '^(sysctl|usermod|docker (run|pull|stop|rm|start|restart)|podman (system migrate|run|pull))'
[ ! -e "$T/root/sysctl.conf" ] || fail "migration changed privileged port policy"

# An existing regular install cannot be switched into migration mode.
reset
echo HOPLET_ENGINE=docker > "$T/root/etc/hoplet.env"
if run --migration --docker; then fail "converted a regular install"; fi
untouched

# A blocked regular install never tells the user to stop a live proxy.
reset
if OCCUPIED=80 run --docker --yes; then fail "regular install ignored a busy port 80"; fi
grep -q -- '--migration' "$T/out" || fail "busy port does not mention --migration"
if grep -q 'stop that service' "$T/out"; then fail "told the user to stop a live proxy"; fi

# A regular install still starts the proxy.
reset
run --docker --yes || true
grep -q '^docker run -d --name hoplet-caddy' "$T/calls" || fail "regular install skipped the proxy"
grep -Fq "$T/root/data/machine-edge:$T/root/data/machine-edge:ro" "$T/calls" || fail "missing edge mount"

# A pre.1 proxy has no edge mount. Keep serving traffic until an explicit restart.
reset
sed -i '/^case .*inspect) exit 1/d' "$T/stubs/docker"
cat >> "$T/stubs/docker" <<'STUB'
case "$*" in
  *Config.Image*) echo docker.io/library/caddy:2.11.9-alpine ;;
  *State.Running*) echo true ;;
  *Mounts*) echo "/data /config" ;;
esac
STUB
run --docker --yes || true
grep -q 'HOPLET_MOUNT_MACHINE_EDGE=1' "$T/out" || fail "missing legacy proxy warning"
no_call '^docker (stop|rm|run|restart) '
: > "$T/calls"
HOPLET_MOUNT_MACHINE_EDGE=1 run --docker --yes || true
grep -q '^docker stop -t 10 hoplet-caddy' "$T/calls" || fail "explicit replacement skipped"
grep -Fq "$T/root/data/machine-edge:$T/root/data/machine-edge:ro" "$T/calls" || fail "replacement missing edge mount"
echo "ok: migration installer checks passed"
