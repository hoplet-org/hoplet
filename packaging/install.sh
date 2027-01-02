#!/usr/bin/env bash
# Installs (or upgrades) Hoplet on this server — either from an unpacked release
# bundle or directly via `curl -fsSL <release-url>/install.sh | sudo bash`.
#
#   sudo ./install.sh                      interactive wizard (or upgrade in place)
#   sudo ./install.sh --podman --domain hoplet.example.com
#   sudo ./install.sh --docker --yes       non-interactive install with defaults
#   sudo ./install.sh --migration --docker private install beside a running platform
#   sudo ./install.sh --uninstall          stop and remove Hoplet (keeps /var/lib/hoplet)
#   ./install.sh --help                    show all flags and environment variables
#
# Supported: Debian 12+, Ubuntu 24.04+, Fedora 40+ / RHEL 9+ (x86_64, aarch64).
# Wrapped in main() so nothing runs if a piped download is truncated.
main() {
set -euo pipefail

BIN_DIR=/usr/local/bin
DATA_DIR=/var/lib/hoplet
CONF_DIR=/etc/hoplet
ENV_FILE=$CONF_DIR/hoplet.env
UNIT=/etc/systemd/system/hoplet.service
DROPIN_DIR=/etc/systemd/system/hoplet.service.d
SYSCTL_FILE=/etc/sysctl.d/60-hoplet-ports.conf
CADDY_NAME=hoplet-caddy
# Pinned so an upgrade never pulls a different proxy by surprise.
# Spelled out in full: Podman refuses short image names.
CADDY_IMAGE=${HOPLET_CADDY_IMAGE:-docker.io/library/caddy:2.11.9-alpine}
LISTEN=127.0.0.1:7460
DEFAULT_REPO=hoplet-org/hoplet

say()  { printf '\033[1m==>\033[0m %s\n' "$*"; }
warn() { printf '\033[33mwarning:\033[0m %s\n' "$*" >&2; }
die()  { printf '\033[31merror:\033[0m %s\n' "$*" >&2; exit 1; }

usage() {
  cat <<'EOF'
Hoplet installer — installs or upgrades Hoplet on a Linux server.

Usage:
  sudo ./install.sh [options]
  curl -fsSL https://github.com/hoplet-org/hoplet/releases/latest/download/install.sh | sudo bash
  curl -fsSL https://github.com/hoplet-org/hoplet/releases/latest/download/install.sh | sudo bash -s -- [options]

Options:
  --podman                         Use rootless Podman as the container engine
  --docker                         Use Docker as the container engine
  --engine <podman|docker>         Explicit container engine (env: HOPLET_ENGINE)
  --mode <full|headless>           Install mode: full (default) or headless (API only)
  --headless                       Shorthand for --mode headless
  --migration                      Install privately beside a running platform (--docker or --podman):
                                   loopback dashboard over SSH, no proxy, no ports 80/443,
                                   no app routes or certificates (env: HOPLET_MIGRATION=true)
  --domain <host>                  Dashboard domain or IP (env: HOPLET_DOMAIN)
  --tls <auto|internal|tailscale|off>
                                   Dashboard HTTPS mode (env: HOPLET_TLS)
                                     auto      Let's Encrypt (requires domain DNS)
                                     tailscale Tailscale cert (requires Tailscale)
                                     internal  Self-signed Private CA (IP or LAN host)
                                     off       Plain HTTP (not recommended)
  --access <public|lan|tailscale|local>
                                   Who may reach the API/dashboard (env: HOPLET_ACCESS)
  -y, --yes, --non-interactive     Skip interactive wizard; use flags & defaults (env: HOPLET_YES=1)
  --version <ver>                  Release version to download, e.g. 0.0.1 (env: HOPLET_VERSION)
  --repo <owner/repo>              GitHub repo for releases (default: hoplet-org/hoplet, env: HOPLET_REPO)
  --uninstall                      Stop and remove Hoplet (keeps /var/lib/hoplet and /etc/hoplet)
  --no-telemetry                   Never send anonymous usage reports (env: HOPLET_TELEMETRY=off
                                   or DO_NOT_TRACK=1)
  -h, --help                       Show this help and exit

Supported platforms: Debian 12+, Ubuntu 24.04+, Fedora 40+ / RHEL 9+ (x86_64, aarch64).

Recovery commands (after install):
  sudo -u hoplet hoplet-server --data-dir /var/lib/hoplet setup-token
  sudo -u hoplet hoplet-server --data-dir /var/lib/hoplet reset-password <email>
  sudo -u hoplet hoplet-server --data-dir /var/lib/hoplet reset2fa <email>
  sudo -u hoplet hoplet-server --data-dir /var/lib/hoplet dashboard-domain --clear
  sudo -u hoplet hoplet-server --data-dir /var/lib/hoplet dashboard-access public
EOF
}

# --- parse CLI arguments -----------------------------------------------------
OPT_ENGINE=""
OPT_MODE=""
OPT_DOMAIN=""
OPT_TLS=""
OPT_ACCESS=""
OPT_VERSION=""
OPT_REPO=""
NON_INTERACTIVE=0
NO_TELEMETRY=0
DO_UNINSTALL=0
MIGRATION=0

set_engine_opt() {
  local want=$1
  case "$want" in docker | podman) ;; *) die "invalid engine '$want' (expected podman or docker)" ;; esac
  if [ -n "$OPT_ENGINE" ] && [ "$OPT_ENGINE" != "$want" ]; then
    die "conflicting engine options: both '$OPT_ENGINE' and '$want' were specified"
  fi
  OPT_ENGINE=$want
}

need_val() {
  [ $# -ge 2 ] && [ -n "$2" ] || die "option $1 requires a value"
}

while [ $# -gt 0 ]; do
  case "$1" in
    -h | --help) usage; exit 0 ;;
    --uninstall) DO_UNINSTALL=1; shift ;;
    -y | --yes | --non-interactive) NON_INTERACTIVE=1; shift ;;
    --no-telemetry) NO_TELEMETRY=1; shift ;;
    --migration) MIGRATION=1; shift ;;
    --podman) set_engine_opt podman; shift ;;
    --docker) set_engine_opt docker; shift ;;
    --engine) need_val "$@"; set_engine_opt "$2"; shift 2 ;;
    --engine=*) set_engine_opt "${1#*=}"; shift ;;
    --headless) OPT_MODE=headless; shift ;;
    --mode) need_val "$@"; OPT_MODE=$2; shift 2 ;;
    --mode=*) OPT_MODE=${1#*=}; shift ;;
    --domain) need_val "$@"; OPT_DOMAIN=$2; shift 2 ;;
    --domain=*) OPT_DOMAIN=${1#*=}; shift ;;
    --tls) need_val "$@"; OPT_TLS=$2; shift 2 ;;
    --tls=*) OPT_TLS=${1#*=}; shift ;;
    --access) need_val "$@"; OPT_ACCESS=$2; shift 2 ;;
    --access=*) OPT_ACCESS=${1#*=}; shift ;;
    --version) need_val "$@"; OPT_VERSION=$2; shift 2 ;;
    --version=*) OPT_VERSION=${1#*=}; shift ;;
    --repo) need_val "$@"; OPT_REPO=$2; shift 2 ;;
    --repo=*) OPT_REPO=${1#*=}; shift ;;
    *) die "unknown option '$1' (run with --help for usage)" ;;
  esac
done

# Environment fallbacks (explicit CLI flags win).
OPT_ENGINE=${OPT_ENGINE:-${HOPLET_ENGINE:-}}
OPT_MODE=${OPT_MODE:-${HOPLET_MODE:-}}
OPT_DOMAIN=${OPT_DOMAIN:-${HOPLET_DOMAIN:-}}
OPT_TLS=${OPT_TLS:-${HOPLET_TLS:-}}
OPT_ACCESS=${OPT_ACCESS:-${HOPLET_ACCESS:-}}
OPT_VERSION=${OPT_VERSION:-${HOPLET_VERSION:-}}
OPT_REPO=${OPT_REPO:-${HOPLET_REPO:-$DEFAULT_REPO}}
[ "${HOPLET_YES:-0}" = 1 ] && NON_INTERACTIVE=1
case "${HOPLET_MIGRATION:-}" in true | 1) MIGRATION=1 ;; esac
case "${HOPLET_TELEMETRY:-}" in off | OFF | 0 | false | no | disabled) NO_TELEMETRY=1 ;; esac
case "${DO_NOT_TRACK:-}" in "" | 0 | false) ;; *) NO_TELEMETRY=1 ;; esac

if [ -n "$OPT_MODE" ]; then
  case "$OPT_MODE" in
    full | headless) ;;
    *) die "invalid mode '$OPT_MODE' (expected full or headless)" ;;
  esac
fi
if [ -n "$OPT_ENGINE" ]; then
  case "$OPT_ENGINE" in docker | podman) ;; *) die "HOPLET_ENGINE / --engine must be docker or podman, not '$OPT_ENGINE'" ;; esac
fi
if [ -n "$OPT_TLS" ]; then
  case "$OPT_TLS" in auto | internal | tailscale | off) ;; *) die "invalid --tls '$OPT_TLS' (expected auto, internal, tailscale or off)" ;; esac
fi
if [ -n "$OPT_ACCESS" ]; then
  case "$OPT_ACCESS" in public | lan | tailscale | local) ;; *) die "invalid --access '$OPT_ACCESS' (expected public, lan, tailscale or local)" ;; esac
fi

# Temp resource cleanup.
TMP_CLEANUP=()
cleanup_tmp() {
  local p
  for p in "${TMP_CLEANUP[@]:-}"; do
    if [ -n "$p" ]; then
      rm -rf "$p"
    fi
  done
}
trap cleanup_tmp EXIT

[ "$(id -u)" -eq 0 ] || die "run this as root (sudo $0)"
command -v systemctl >/dev/null || die "systemd is required"

# The engine an earlier install recorded, if any.
recorded_engine() {
  [ -f "$ENV_FILE" ] || return 0
  sed -n 's/^HOPLET_ENGINE=//p' "$ENV_FILE" | tail -1
}

recorded_migration() {
  [ -f "$ENV_FILE" ] && grep -qx 'HOPLET_MIGRATION=true' "$ENV_FILE"
}

# Runs the engine's CLI the way Hoplet uses it: Docker as root, Podman as the
# hoplet user against its own rootless storage.
engine() {
  if [ "$ENGINE" = podman ]; then
    (cd / && runuser -u hoplet -- env XDG_RUNTIME_DIR="/run/user/$(id -u hoplet)" podman "$@")
  else
    docker "$@"
  fi
}
user_systemctl() {
  (cd / && runuser -u hoplet -- env XDG_RUNTIME_DIR="/run/user/$(id -u hoplet)" systemctl --user "$@")
}

uninstall() {
  say "stopping Hoplet"
  systemctl disable --now hoplet.service 2>/dev/null || true
  # A migration sidecar never published anything, so there is no proxy to talk to.
  if ! recorded_migration && [ -x "$BIN_DIR/hoplet-server" ] && [ -f "$DATA_DIR/hoplet.db" ] && id hoplet >/dev/null 2>&1; then
    if [ -f "$ENV_FILE" ]; then
      (set -a; . "$ENV_FILE" 2>/dev/null || true; set +a; runuser -u hoplet -- "$BIN_DIR/hoplet-server" --data-dir "$DATA_DIR" proxy-detach-dashboard >/dev/null 2>&1 || true)
    else
      runuser -u hoplet -- "$BIN_DIR/hoplet-server" --data-dir "$DATA_DIR" proxy-detach-dashboard >/dev/null 2>&1 || true
    fi
  fi
  rm -f "$UNIT"
  rm -rf "$DROPIN_DIR"
  systemctl daemon-reload
  if recorded_migration; then
    rm -f "$BIN_DIR/hoplet-server" "$BIN_DIR/hoplet"
    say "removed the migration sidecar. The existing proxy, containers and volumes were not touched."
    say "Hoplet's data is still in $DATA_DIR and $CONF_DIR"
    return
  fi
  ENGINE=$(recorded_engine)
  if [ -z "$ENGINE" ]; then
    ENGINE=docker
    command -v docker >/dev/null || ENGINE=podman
  fi
  rm -f "$BIN_DIR/hoplet-server" "$BIN_DIR/hoplet"
  say "removed. Your data is still in $DATA_DIR and $CONF_DIR; apps, databases, and the $CADDY_NAME proxy were left running with zero downtime."
  if [ "$ENGINE" = podman ]; then
    say "to tear down running workloads too: sudo -u hoplet XDG_RUNTIME_DIR=/run/user/\$(id -u hoplet) podman ps -a --filter label=hoplet.managed"
    say "to remove the proxy: sudo -u hoplet XDG_RUNTIME_DIR=/run/user/\$(id -u hoplet) podman rm -f $CADDY_NAME"
    say "then: loginctl disable-linger hoplet && rm -rf $DATA_DIR $CONF_DIR $SYSCTL_FILE"
  else
    say "to tear down running workloads too: docker ps -a --filter label=hoplet.managed"
    say "to remove the proxy: docker rm -f $CADDY_NAME && rm -rf $DATA_DIR $CONF_DIR"
  fi
}
if [ "$DO_UNINSTALL" = 1 ]; then uninstall; exit 0; fi

# --- preflight & package helpers ---------------------------------------------
# shellcheck disable=SC1091
. /etc/os-release

install_pkgs() {
  case "${ID:-} ${ID_LIKE:-}" in
    *debian* | *ubuntu*)
      DEBIAN_FRONTEND=noninteractive apt-get update -qq
      DEBIAN_FRONTEND=noninteractive apt-get install -y -qq "$@" >/dev/null ;;
    *fedora* | *rhel* | *centos*)
      dnf install -y -q "$@" ;;
    *) die "unsupported distribution (${PRETTY_NAME:-unknown}); install $* yourself and re-run" ;;
  esac
}

# Version of a package the distribution would install, or nothing.
candidate_version() {
  case "${ID:-} ${ID_LIKE:-}" in
    *debian* | *ubuntu*)
      apt-get update -qq >/dev/null 2>&1 || true
      apt-cache policy "$1" 2>/dev/null | awk '/Candidate:/ { print $2 }' | grep -v '(none)' ;;
    *fedora* | *rhel* | *centos*)
      dnf -q repoquery --latest-limit 1 --qf '%{version}' "$1" 2>/dev/null | tail -1 ;;
  esac
}

# True when version $1 (Debian/RPM style, e.g. 4.9.3+ds1-1) is 4.9 or later.
podman_new_enough() {
  [ -n "${1:-}" ] || return 1
  local v=${1#*:}
  v=${v%%[-+~]*}
  [ "$(printf '%s\n4.9\n' "$v" | sort -V | head -1)" = 4.9 ]
}

docker_is_installable() {
  case "${ID:-} ${ID_LIKE:-}" in
    *debian* | *ubuntu* | *fedora*) echo true ;;
    *) echo false ;;
  esac
}

public_ip() {
  ip -4 route get 1.1.1.1 2>/dev/null | awk '{ for (i = 1; i < NF; i++) if ($i == "src") { print $(i + 1); exit } }'
}

# Extract Tailscale MagicDNS hostname without requiring jq.
tailscale_dns_name() {
  command -v tailscale >/dev/null 2>&1 || return 0
  local raw
  raw=$(tailscale status --json --peers=false 2>/dev/null) || return 0
  printf '%s' "$raw" | grep -q '"BackendState"[[:space:]]*:[[:space:]]*"Running"' || return 0
  printf '%s' "$raw" \
    | sed -n 's/.*"DNSName"[[:space:]]*:[[:space:]]*"\([^"]*\)".*/\1/p' \
    | head -1 \
    | sed 's/\.$//'
}

# --- migration conflicts, checked before anything changes ---------------------
port_free() {
  [ -z "$(ss -Hltn "sport = :$1")" ] \
    && ! docker ps --format '{{.Ports}}' | grep -q ":$1->"
}
free_port() {
  local p
  for p in $(seq "$1" $(($1 + 99))); do
    if port_free "$p"; then echo "$p"; return; fi
  done
  die "no free loopback port between $1 and $(($1 + 99))"
}

if recorded_migration; then
  MIGRATION=1
elif [ "$MIGRATION" = 1 ] && [ -f "$ENV_FILE" ]; then
  die "Hoplet is already installed as a regular server; --migration only applies to a new install"
fi
if [ "$MIGRATION" = 1 ]; then
  [ -z "$OPT_DOMAIN$OPT_TLS" ] || die "--migration keeps the dashboard private; --domain and --tls are not allowed"
  [ -z "$OPT_ACCESS" ] || [ "$OPT_ACCESS" = local ] || die "--migration only supports --access local"
  if recorded_migration; then
    OPT_ENGINE=${OPT_ENGINE:-$(recorded_engine)}
    OPT_ACCESS=""
  else
    OPT_ACCESS=local
  fi
  case "$OPT_ENGINE" in
    docker) ;;
    podman)
      command -v podman >/dev/null || die "--migration --podman needs preinstalled Podman 4.9+"
      version=$(podman version --format '{{.Client.Version}}' 2>/dev/null || true)
      podman_new_enough "$version" || die "--migration needs Podman 4.9+"
      for tool in loginctl newuidmap newgidmap; do
        command -v "$tool" >/dev/null || die "rootless Podman needs $tool"
      done
      ;;
    *) die "--migration requires --docker or --podman" ;;
  esac
  command -v docker >/dev/null || die "--migration needs Docker to be installed already"
  docker info >/dev/null 2>&1 || die "--migration needs a running Docker engine (docker info failed)"
  command -v ss >/dev/null || die "--migration needs 'ss' (package iproute2) to find free ports"
  NON_INTERACTIVE=1
  if recorded_migration; then
    listen=$(sed -n 's/^HOPLET_LISTEN=//p' "$ENV_FILE" | tail -1)
    LISTEN=${listen:-$LISTEN}
  else
    LISTEN=127.0.0.1:$(free_port 7460)
    CADDY_ADMIN_PORT=$(free_port 2019)
    MIGRATION_HTTP=$(free_port 18080)
    MIGRATION_HTTPS=$(free_port 18443)
  fi
fi

# --- locate or download release bundle ---------------------------------------
HERE=""
if [ -n "${BASH_SOURCE[0]:-}" ] && [ -f "${BASH_SOURCE[0]}" ]; then
  candidate_dir=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
  if [ -f "$candidate_dir/hoplet-server" ] && [ -f "$candidate_dir/hoplet" ] && [ -f "$candidate_dir/hoplet.service" ]; then
    HERE=$candidate_dir
  fi
fi

if [ -z "$HERE" ]; then
  machine=$(uname -m)
  case "$machine" in
    x86_64 | amd64) arch=x86_64 ;;
    aarch64 | arm64) arch=aarch64 ;;
    *) die "GitHub release bundles are built for x86_64 and aarch64, not $machine (run from a locally built bundle for $machine)" ;;
  esac
  for tool in curl tar; do
    command -v "$tool" >/dev/null || { say "installing $tool"; install_pkgs "$tool" ca-certificates; }
  done
  if [ -n "$OPT_VERSION" ]; then
    ver=${OPT_VERSION#v}
    tag="v$ver"
  else
    say "finding latest Hoplet release from github.com/$OPT_REPO"
    meta=$(curl -sSL -o /dev/null -w '%{http_code} %{url_effective}' "https://github.com/$OPT_REPO/releases/latest") \
      || die "could not look up latest release from https://github.com/$OPT_REPO/releases/latest"
    http_code=${meta%% *}
    effective=${meta#* }
    tag=${effective##*/}
    if [ "$http_code" = 404 ] || [ -z "$tag" ] || [ "$tag" = "latest" ] || [ "$tag" = "releases" ]; then
      die "no published Hoplet release exists yet in $OPT_REPO. To build from source, see https://github.com/hoplet-org/hoplet/blob/main/docs/content/docs/installation.mdx"
    fi
    if [ "$http_code" != 200 ]; then
      die "could not look up latest release from https://github.com/$OPT_REPO/releases/latest (HTTP $http_code)"
    fi
    ver=${tag#v}
  fi
  tarball="hoplet-${ver}-${arch}-linux.tar.gz"
  base_url="https://github.com/$OPT_REPO/releases/download/$tag"
  dl_dir=$(mktemp -d)
  TMP_CLEANUP+=("$dl_dir")
  say "downloading $tarball ($tag)"
  curl -fsSL -o "$dl_dir/$tarball" "$base_url/$tarball" \
    || die "failed to download $base_url/$tarball"
  curl -fsSL -o "$dl_dir/$tarball.sha256" "$base_url/$tarball.sha256" \
    || die "failed to download $base_url/$tarball.sha256"
  (cd "$dl_dir" && sha256sum -c "$tarball.sha256" >/dev/null) \
    || die "SHA-256 verification failed for $tarball"
  tar -xzf "$dl_dir/$tarball" -C "$dl_dir"
  HERE="$dl_dir/hoplet-${ver}-${arch}-linux"
fi

for f in hoplet-server hoplet hoplet.service; do
  [ -f "$HERE/$f" ] || die "missing $f in bundle ($HERE)"
done

# An older release would ignore the setting and publish routes.
if [ "$MIGRATION" = 1 ] && ! "$HERE/hoplet-server" --help | grep -q -- '--migration'; then
  die "this Hoplet release does not support --migration; choose a newer --version"
fi

mem_mb=$(awk '/MemTotal/ { print int($2 / 1024) }' /proc/meminfo)
mkdir -p "$DATA_DIR"
disk_gb=$(df -Pk "$DATA_DIR" | awk 'NR == 2 { print int($4 / 1048576) }')

# --- upgrade vs. fresh install planning --------------------------------------
existing_install=0
[ -f "$ENV_FILE" ] && existing_install=1

PLAN_ENGINE=""
PLAN_MODE="full"
PLAN_DOMAIN=""
PLAN_TLS="off"
PLAN_ACCESS="public"
PLAN_PUBLIC_URL=""
PLAN_SECURE_COOKIES="false"

if [ "$existing_install" = 1 ]; then
  [ "$MIGRATION" = 1 ] && PLAN_ACCESS=local
  if [ -n "$OPT_DOMAIN" ] || [ -n "$OPT_TLS" ] || [ -n "$OPT_ACCESS" ]; then
    die "Hoplet is already installed; change dashboard domain or access with 'sudo -u hoplet hoplet-server --data-dir $DATA_DIR dashboard-domain ...' or 'dashboard-access ...'"
  fi
  previous=$(recorded_engine)
  if [ -n "$OPT_ENGINE" ] && [ -n "$previous" ] && [ "$OPT_ENGINE" != "$previous" ]; then
    die "Hoplet was installed on $previous; switching engines in place is not supported (--engine=$OPT_ENGINE)"
  fi
  PLAN_ENGINE=${OPT_ENGINE:-$previous}
  if [ -z "$PLAN_ENGINE" ]; then
    if command -v docker >/dev/null; then
      PLAN_ENGINE=docker
    elif command -v podman >/dev/null; then
      PLAN_ENGINE=podman
    else
      PLAN_ENGINE=docker
    fi
  fi
else
  # Probe installed and candidate engines before deciding whether to run the TUI.
  docker_ver=""
  if command -v docker >/dev/null 2>&1; then
    docker_ver=$(docker version --format '{{.Server.Version}}' 2>/dev/null || docker --version 2>/dev/null | awk '{print $3}' | tr -d ',' || echo installed)
  fi
  docker_can=$(docker_is_installable)
  podman_ver=""
  podman_cand=""
  if command -v podman >/dev/null 2>&1; then
    podman_ver=$(podman version --format '{{.Client.Version}}' 2>/dev/null || echo unknown)
    if ! podman_new_enough "$podman_ver"; then
      podman_cand=$(candidate_version podman || true)
    fi
  else
    podman_cand=$(candidate_version podman || true)
  fi

  has_tty=0
  if ( : </dev/tty >/dev/tty ) 2>/dev/null; then
    has_tty=1
  fi
  all_specified=0
  if [ -n "$OPT_ENGINE" ] && { [ "$OPT_ACCESS" = local ] || [ -n "$OPT_DOMAIN" ] || [ -n "$OPT_TLS" ]; } && [ -n "$OPT_ACCESS" ]; then
    all_specified=1
  fi

  if [ "$NON_INTERACTIVE" != 1 ] && [ "$has_tty" = 1 ] && [ "$all_specified" != 1 ]; then
    plan_file=$(mktemp)
    TMP_CLEANUP+=("$plan_file")
    wizard_args=(
      --output "$plan_file"
      --distro-name "${PRETTY_NAME:-Linux}"
      --ram-mb "$mem_mb"
      --disk-gb "$disk_gb"
      --docker-installed "$docker_ver"
      --docker-installable "$docker_can"
      --podman-installed "$podman_ver"
      --podman-candidate "$podman_cand"
    )
    [ -n "$OPT_ENGINE" ] && wizard_args+=(--engine "$OPT_ENGINE")
    [ -n "$OPT_MODE" ] && wizard_args+=(--mode "$OPT_MODE")
    [ -n "$OPT_DOMAIN" ] && wizard_args+=(--domain "$OPT_DOMAIN")
    [ -n "$OPT_TLS" ] && wizard_args+=(--tls "$OPT_TLS")
    [ -n "$OPT_ACCESS" ] && wizard_args+=(--access "$OPT_ACCESS")

    set +e
    "$HERE/hoplet-server" install-wizard "${wizard_args[@]}" </dev/tty >/dev/tty 2>/dev/tty
    rc=$?
    set -e
    if [ "$rc" -eq 130 ]; then
      exit 130
    elif [ "$rc" -ne 0 ]; then
      exit "$rc"
    fi
    # shellcheck disable=SC1090
    . "$plan_file"
  else
    # Non-interactive fresh install (CI, vm-test.sh, --yes, or all flags passed).
    [ "$mem_mb" -ge 900 ] || warn "only ${mem_mb} MB of memory; Hoplet and a couple of apps want 1 GB or more"
    [ "$disk_gb" -ge 5 ] || warn "only ${disk_gb} GB free for $DATA_DIR; images and builds need room"

    if [ -n "$OPT_ENGINE" ]; then
      PLAN_ENGINE=$OPT_ENGINE
    elif [ -n "$docker_ver" ]; then
      PLAN_ENGINE=docker
    elif [ -n "$podman_ver" ] && podman_new_enough "$podman_ver"; then
      PLAN_ENGINE=podman
    elif podman_new_enough "$podman_cand"; then
      PLAN_ENGINE=podman
    else
      [ -n "$podman_cand" ] && say "${PRETTY_NAME:-This OS}'s Podman is older than 4.9; using Docker instead"
      PLAN_ENGINE=docker
    fi

    if [ -n "$OPT_TLS" ]; then
      PLAN_TLS=$OPT_TLS
    elif [ -n "$OPT_DOMAIN" ]; then
      PLAN_TLS=auto
    else
      PLAN_TLS=off
    fi

    PLAN_MODE=${OPT_MODE:-full}
    PLAN_DOMAIN=$OPT_DOMAIN
    case "$PLAN_TLS" in
      auto)
        [ -n "$PLAN_DOMAIN" ] || die "--tls auto requires --domain <hostname>"
        if printf '%s' "$PLAN_DOMAIN" | grep -Eq '(^[0-9]+(\.[0-9]+){3}$)|:'; then
          die "--tls auto requires a domain name, not an IP address (use --tls internal for an IP)"
        fi
        ;;
      tailscale)
        if [ -z "$PLAN_DOMAIN" ]; then
          PLAN_DOMAIN=$(tailscale_dns_name)
          [ -n "$PLAN_DOMAIN" ] || die "--tls tailscale requires Tailscale to be running with MagicDNS enabled (or pass --domain <name>.ts.net)"
        fi
        ;;
      internal)
        if [ -z "$PLAN_DOMAIN" ]; then
          PLAN_DOMAIN=${HOPLET_PUBLIC_ADDRESS:-$(public_ip)}
          [ -n "$PLAN_DOMAIN" ] || die "--tls internal requires --domain <host-or-ip> when no IP could be detected"
        fi
        ;;
      off) ;;
    esac

    if [ -n "$OPT_ACCESS" ]; then
      PLAN_ACCESS=$OPT_ACCESS
    elif [ "$PLAN_TLS" = tailscale ]; then
      PLAN_ACCESS=tailscale
    else
      PLAN_ACCESS=public
    fi
    if [ "$PLAN_ACCESS" = tailscale ] && [ -z "$(tailscale_dns_name)" ]; then
      command -v tailscale >/dev/null 2>&1 || die "--access tailscale requires Tailscale to be installed and running"
    fi

    if [ "$PLAN_ACCESS" = local ]; then
      PLAN_DOMAIN=""
      PLAN_TLS=off
      PLAN_PUBLIC_URL="http://$LISTEN"
      PLAN_SECURE_COOKIES=false
    elif [ "$PLAN_TLS" != off ]; then
      PLAN_PUBLIC_URL="https://$PLAN_DOMAIN"
      PLAN_SECURE_COOKIES=true
    elif [ -n "$PLAN_DOMAIN" ]; then
      PLAN_PUBLIC_URL="http://$PLAN_DOMAIN"
      PLAN_SECURE_COOKIES=false
    else
      addr=${HOPLET_PUBLIC_ADDRESS:-$(public_ip)}
      PLAN_PUBLIC_URL="http://${addr:-<this-server>}"
      PLAN_SECURE_COOKIES=false
    fi
  fi
fi

ENGINE=$PLAN_ENGINE
case "$ENGINE" in docker | podman) ;; *) die "engine must be docker or podman, not '$ENGINE'" ;; esac
say "container engine: $ENGINE"

# --- packages & engine -------------------------------------------------------
for tool in curl git; do
  command -v "$tool" >/dev/null || { say "installing $tool"; install_pkgs "$tool" ca-certificates; }
done

if [ "$ENGINE" = docker ]; then
  if ! command -v docker >/dev/null; then
    say "installing Docker from ${PRETTY_NAME:-the distribution}'s packages"
    case "${ID:-} ${ID_LIKE:-}" in
      *debian* | *ubuntu*) install_pkgs docker.io ;;
      *fedora*) install_pkgs moby-engine ;;
      *) die "install Docker Engine first (https://docs.docker.com/engine/install/), then re-run" ;;
    esac
  fi
  # buildx is only needed for Railpack builds (repositories without a Dockerfile).
  # Installing packages could restart a production engine, so migration only warns.
  if [ "$MIGRATION" = 1 ]; then
    docker buildx version >/dev/null 2>&1 \
      || warn "docker buildx is not available; repositories without a Dockerfile will not build"
  elif ! docker buildx version >/dev/null 2>&1; then
    case "${ID:-} ${ID_LIKE:-}" in
      *debian* | *ubuntu*) install_pkgs docker-buildx 2>/dev/null || true ;;
      *fedora*) install_pkgs docker-buildx 2>/dev/null || true ;;
    esac
    docker buildx version >/dev/null 2>&1 \
      || warn "docker buildx is not available; repositories without a Dockerfile will not build"
  fi
  [ "$MIGRATION" = 1 ] || systemctl enable --now docker >/dev/null 2>&1 || true
  docker info >/dev/null 2>&1 || die "Docker is installed but not running (systemctl status docker)"
else
  # Railpack builds run in a throwaway BuildKit container; no extra tools.
  have=""
  if command -v podman >/dev/null; then
    have=$(podman version --format '{{.Client.Version}}' 2>/dev/null || true)
  fi
  if [ -z "$have" ] || ! podman_new_enough "$have"; then
    if [ -n "$have" ]; then
      say "upgrading Podman ($have -> 4.9+) from ${PRETTY_NAME:-the distribution}'s packages"
    else
      say "installing Podman from ${PRETTY_NAME:-the distribution}'s packages"
    fi
    case "${ID:-} ${ID_LIKE:-}" in
      *debian* | *ubuntu*)
        install_pkgs podman uidmap dbus-user-session
        install_pkgs passt 2>/dev/null || install_pkgs slirp4netns 2>/dev/null || true ;;
      *fedora* | *rhel* | *centos*) install_pkgs podman ;;
      *) die "install or upgrade to Podman 4.9 or later first, then re-run" ;;
    esac
  fi
  have=$(podman version --format '{{.Client.Version}}' 2>/dev/null || true)
  podman_new_enough "$have" || die "Hoplet needs Podman 4.9 or later; this server has ${have:-an unknown version} (upgrade Podman or re-run with --docker)"
  command -v loginctl >/dev/null || die "rootless Podman needs systemd-logind (loginctl)"
fi

# --- user, files -------------------------------------------------------------
if ! id hoplet >/dev/null 2>&1; then
  say "creating the hoplet system user"
  useradd --system --home-dir "$DATA_DIR" --shell /usr/sbin/nologin hoplet
fi
if [ "$ENGINE" = docker ]; then
  # The docker group is root-equivalent; Hoplet needs it to run containers. Apps
  # never get the engine socket.
  usermod -aG docker hoplet
fi

install -d -m 0700 -o hoplet -g hoplet "$DATA_DIR"
install -d -m 0750 -o root -g hoplet "$CONF_DIR"

if [ "$ENGINE" = podman ]; then
  # Rootless Podman maps each container's users onto a private ID range.
  # System users get none by default.
  new_ids=0
  for f in /etc/subuid /etc/subgid; do
    touch "$f"
    if ! grep -q '^hoplet:' "$f"; then
      new_ids=1
      start=$(awk -F: '{ e = $2 + $3; if (e > m) m = e } END { print (m > 100000 ? m : 100000) }' "$f")
      echo "hoplet:$start:65536" >> "$f"
    fi
  done
  # Podman 4.x's rootless-netns bind-mounts an empty directory over the first
  # existing parent of /var/lib/cni. Before the first reboot creates
  # /var/lib/cni/networks via tmpfiles.d, that parent is /var/lib, which hides
  # /var/lib/hoplet and breaks custom networks.
  install -d -m 0755 /var/lib/cni/networks
  if [ "$MIGRATION" != 1 ]; then
    echo 'net.ipv4.ip_unprivileged_port_start=80' > "$SYSCTL_FILE"
    sysctl -q -w net.ipv4.ip_unprivileged_port_start=80
  fi
  # Lingering starts hoplet's user manager at boot, which starts the Podman
  # socket and brings back containers (podman-restart.service).
  loginctl enable-linger hoplet
  hoplet_uid=$(id -u hoplet)
  for _ in $(seq 1 30); do
    [ -d "/run/user/$hoplet_uid" ] && user_systemctl is-system-running >/dev/null 2>&1 && break
    user_systemctl is-system-running 2>/dev/null | grep -Eq 'running|degraded' && break
    sleep 1
  done
  [ -d "/run/user/$hoplet_uid" ] || die "the hoplet user's session did not start (loginctl user-status hoplet)"
  # Picks up new ID ranges. It stops every container, so only after adding them.
  [ "$MIGRATION" != 1 ] && [ "$new_ids" = 1 ] && { engine system migrate >/dev/null 2>&1 || true; }
  user_systemctl enable --now podman.socket >/dev/null 2>&1 \
    || die "could not start the Podman socket for hoplet (journalctl --user-unit podman.socket)"
  user_systemctl enable podman-restart.service >/dev/null 2>&1 \
    || warn "podman-restart.service is missing; containers will not come back after a reboot"
  engine info >/dev/null 2>&1 || die "rootless Podman does not work for the hoplet user (sudo -u hoplet podman info)"
  SOCKET=/run/user/$hoplet_uid/podman/podman.sock

  if [ "$PLAN_TLS" = tailscale ] && command -v tailscale >/dev/null 2>&1; then
    say "granting the hoplet user permission to request Tailscale certificates"
    if ! tailscale set --operator=hoplet >/dev/null 2>&1; then
      warn "could not run 'tailscale set --operator=hoplet'; if Tailscale HTTPS fails, set TS_PERMIT_CERT_UID=$hoplet_uid for tailscaled"
    fi
  fi
else
  SOCKET=/var/run/docker.sock
fi

port_owner() { ss -Hltnp "sport = :$1" 2>/dev/null | grep -v "$CADDY_NAME" | head -1; }
if [ "$MIGRATION" != 1 ] && ! engine inspect "$CADDY_NAME" >/dev/null 2>&1; then
  for p in 80 443; do
    if [ -n "$(port_owner "$p")" ]; then
      die "port $p is already in use ($(port_owner "$p")). Do not stop a proxy that is serving your sites: install beside it with --migration --docker. On a server with nothing to keep, free the port and re-run."
    fi
  done
fi

upgrading=0
systemctl is-active --quiet hoplet.service && upgrading=1

say "installing binaries to $BIN_DIR"
install -m 0755 "$HERE/hoplet-server" "$BIN_DIR/hoplet-server"
install -m 0755 "$HERE/hoplet" "$BIN_DIR/hoplet"

if [ ! -f "$ENV_FILE" ]; then
  secure_line='# HOPLET_SECURE_COOKIES=true'
  [ "$PLAN_SECURE_COOKIES" = true ] && secure_line='HOPLET_SECURE_COOKIES=true'
  cat > "$ENV_FILE" <<EOF
# Hoplet settings. Restart after editing: systemctl restart hoplet
HOPLET_DATA_DIR=$DATA_DIR
HOPLET_LISTEN=$LISTEN
HOPLET_MODE=${PLAN_MODE:-full}
HOPLET_CADDY_ADMIN=http://127.0.0.1:${CADDY_ADMIN_PORT:-2019}
HOPLET_PROXY_DASHBOARD=$([ "$MIGRATION" = 1 ] && echo false || echo true)
HOPLET_PUBLIC_URL=$PLAN_PUBLIC_URL
$secure_line
EOF
  if [ "$MIGRATION" = 1 ]; then
    printf 'HOPLET_MIGRATION=true\nHOPLET_HTTP_PORT=%s\nHOPLET_HTTPS_PORT=%s\n' \
      "$MIGRATION_HTTP" "$MIGRATION_HTTPS" >> "$ENV_FILE"
  fi
  chown root:hoplet "$ENV_FILE"
  chmod 0640 "$ENV_FILE"
fi
# Name the engine outright, so a second engine installed later never takes
# over. Older installs predate these lines; fill them in.
grep -q '^HOPLET_ENGINE=' "$ENV_FILE" || echo "HOPLET_ENGINE=$ENGINE" >> "$ENV_FILE"
grep -q '^HOPLET_ENGINE_SOCKET=' "$ENV_FILE" || echo "HOPLET_ENGINE_SOCKET=unix://$SOCKET" >> "$ENV_FILE"

# Before the first start, so an opted-out server never counts anything.
if [ "$NO_TELEMETRY" = 1 ]; then
  sed -i '/^HOPLET_TELEMETRY=/d' "$ENV_FILE"
  echo "HOPLET_TELEMETRY=off" >> "$ENV_FILE"
fi

# Apply fresh-install domain/TLS and access preferences directly to Hoplet's DB
# before starting the service, so Caddy serves HTTPS from the very first request.
if [ "$existing_install" = 0 ]; then
  if [ -n "$PLAN_DOMAIN" ]; then
    say "configuring dashboard domain ($PLAN_DOMAIN, TLS: $PLAN_TLS)"
    runuser -u hoplet -- "$BIN_DIR/hoplet-server" --data-dir "$DATA_DIR" \
      dashboard-domain "$PLAN_DOMAIN" --tls "$PLAN_TLS" >/dev/null
  fi
  if [ "$PLAN_ACCESS" != public ]; then
    say "configuring dashboard access ($PLAN_ACCESS)"
    runuser -u hoplet -- "$BIN_DIR/hoplet-server" --data-dir "$DATA_DIR" \
      dashboard-access "$PLAN_ACCESS" >/dev/null
  fi
fi

# --- proxy -------------------------------------------------------------------
# A migration sidecar leaves the server's ports to whatever is serving them.
start_proxy() {
# Podman has no daemon to honour unless-stopped across reboots;
# podman-restart.service starts `always` containers.
restart=unless-stopped
[ "$ENGINE" = podman ] && restart=always
ts_mount=()
need_ts_mount=0
if [ -d /run/tailscale ] && { [ "$PLAN_TLS" = tailscale ] || [ "$PLAN_ACCESS" = tailscale ]; }; then
  ts_mount=(-v /run/tailscale:/run/tailscale)
  need_ts_mount=1
fi
# Only the gateway client identity is shared with Caddy. Never mount the machine CA.
edge_dir="$DATA_DIR/machine-edge"
install -d -m 700 -o hoplet -g hoplet "$edge_dir"
recreate_caddy=0
if [ "$(engine inspect -f '{{.Config.Image}}' "$CADDY_NAME" 2>/dev/null)" != "$CADDY_IMAGE" ]; then
  recreate_caddy=1
elif [ "$need_ts_mount" = 1 ] && ! engine inspect -f '{{range .Mounts}}{{.Destination}} {{end}}' "$CADDY_NAME" 2>/dev/null | grep -qw '/run/tailscale'; then
  recreate_caddy=1
elif ! engine inspect -f '{{range .Mounts}}{{.Destination}} {{end}}' "$CADDY_NAME" 2>/dev/null | grep -Fwq "$edge_dir"; then
  # Adding a bind mount requires replacing the proxy, interrupting live apps.
  if [ "${HOPLET_MOUNT_MACHINE_EDGE:-0}" = 1 ]; then
    recreate_caddy=1
  else
    warn "Keeping the existing proxy online. Before using remote run machines, rerun the installer with HOPLET_MOUNT_MACHINE_EDGE=1 during maintenance. This briefly interrupts app traffic."
  fi
fi
if [ "$recreate_caddy" = 1 ]; then
  say "starting the proxy ($CADDY_IMAGE)"
  # Pull the new image before stopping an existing proxy container so running
  # apps never lose ingress during a download or a failed pull.
  if ! engine image inspect "$CADDY_IMAGE" >/dev/null 2>&1; then
    engine pull "$CADDY_IMAGE" >/dev/null
  fi
  if engine inspect "$CADDY_NAME" >/dev/null 2>&1; then
    engine stop -t 10 "$CADDY_NAME" >/dev/null 2>&1 || true
    engine rm -f "$CADDY_NAME" >/dev/null 2>&1 || true
  fi
  # Host networking so Caddy sees each visitor's real address. Its config is
  # pushed by Hoplet; --resume restores the last one across restarts.
  engine run -d --name "$CADDY_NAME" --restart "$restart" --network host \
    --label hoplet.managed=true --label hoplet.system=proxy \
    -v "$edge_dir:$edge_dir:ro" -v hoplet-caddy-data:/data -v hoplet-caddy-config:/config "${ts_mount[@]}" \
    "$CADDY_IMAGE" caddy run --resume >/dev/null
elif [ "$(engine inspect -f '{{.State.Running}}' "$CADDY_NAME" 2>/dev/null)" != true ]; then
  engine start "$CADDY_NAME" >/dev/null
fi
for _ in $(seq 1 30); do
  curl -fsS -o /dev/null http://127.0.0.1:2019/config/ 2>/dev/null && break
  sleep 1
done
curl -fsS -o /dev/null http://127.0.0.1:2019/config/ || die "the proxy did not start ($( [ "$ENGINE" = podman ] && echo "sudo -u hoplet podman" || echo docker) logs $CADDY_NAME)"
}
[ "$MIGRATION" = 1 ] || start_proxy

# --- service -----------------------------------------------------------------
say "installing the hoplet service"
install -m 0644 "$HERE/hoplet.service" "$UNIT"
install -d -m 0755 "$DROPIN_DIR"
if [ "$ENGINE" = podman ]; then
  cat > "$DROPIN_DIR/engine.conf" <<EOF
# Written by install.sh: Hoplet talks to the hoplet user's rootless Podman.
[Unit]
After=user@$hoplet_uid.service
Wants=user@$hoplet_uid.service

[Service]
# ProtectHome hides /run/user; let the Podman socket through.
ProtectHome=tmpfs
BindReadOnlyPaths=/run/user/$hoplet_uid/podman
EOF
else
  cat > "$DROPIN_DIR/engine.conf" <<EOF
# Written by install.sh: Hoplet talks to Docker through the docker group.
[Unit]
After=docker.service
Requires=docker.service

[Service]
SupplementaryGroups=docker
EOF
fi
systemctl daemon-reload
if [ "$upgrading" = 1 ]; then
  say "backing up the database before upgrading"
  stamp=$(date +%Y%m%d-%H%M%S)
  systemctl stop hoplet.service
  [ -f "$DATA_DIR/hoplet.db" ] && install -m 0600 -o hoplet -g hoplet "$DATA_DIR/hoplet.db" "$DATA_DIR/hoplet.db.pre-upgrade-$stamp"
fi
systemctl enable --now hoplet.service >/dev/null 2>&1
systemctl restart hoplet.service

for _ in $(seq 1 30); do
  curl -fsS -o /dev/null "http://$LISTEN/api/v1/setup" 2>/dev/null && break
  sleep 1
done
curl -fsS -o /dev/null "http://$LISTEN/api/v1/setup" \
  || die "Hoplet did not start; see: journalctl -u hoplet -n 50"

# Wait briefly for Hoplet's proxy supervisor to push the initial route to Caddy
# (skipped in local mode where Caddy intentionally publishes no dashboard route).
if [ "$PLAN_ACCESS" != local ]; then
  for _ in $(seq 1 15); do
    curl -fsS http://127.0.0.1:2019/config/apps/http/servers 2>/dev/null | grep -q 'hoplet_' && break
    sleep 1
  done
fi

# shellcheck disable=SC1090
url=$(. "$ENV_FILE"; echo "${HOPLET_PUBLIC_URL:-http://$LISTEN}")
# shellcheck disable=SC1090
installed_mode=$(. "$ENV_FILE"; echo "${HOPLET_MODE:-full}")
if token=$(runuser -u hoplet -- "$BIN_DIR/hoplet-server" --data-dir "$DATA_DIR" setup-token 2>/dev/null); then
  if [ "$existing_install" = 0 ] && [ "$PLAN_ACCESS" = local ]; then
    addr=${HOPLET_PUBLIC_ADDRESS:-$(public_ip)}
    addr=${addr%%:*}
    cat <<EOF

  Hoplet is running in local-only mode ($url — loopback only, no Caddy route).

  One-time setup token (valid 30 minutes):

      $token

  Forward port ${LISTEN##*:} from your workstation over SSH:
      ssh -L ${LISTEN##*:}:$LISTEN <user>@${addr:-<server-ip>}
EOF
    if [ "$installed_mode" = headless ]; then
      cat <<EOF

  Then initialize with hoplet CLI or Hoplet Desktop:
      hoplet setup http://$LISTEN
EOF
    else
      cat <<EOF

  Then open http://$LISTEN in your browser (or run: hoplet setup http://$LISTEN).
EOF
    fi
  elif [ "$installed_mode" = headless ]; then
    cat <<EOF

  Hoplet is running in headless mode (API only at $url).

  One-time setup token (valid 30 minutes):

      $token

  Initialize from your workstation using hoplet CLI or Hoplet Desktop:
      hoplet setup $url
EOF
    if [ "$existing_install" = 0 ] && [ "$PLAN_TLS" = tailscale ]; then
      cat <<'EOF'

  Note: make sure HTTPS Certificates are enabled in your Tailscale admin console.
EOF
    elif [ "$existing_install" = 0 ] && [ "$PLAN_TLS" = internal ]; then
      cat <<'EOF'

  Note: hoplet setup and Hoplet Desktop will prompt you to verify and pin the self-signed TLS fingerprint.
EOF
    fi
  else
    cat <<EOF

  Hoplet is running.

  Open $url and enter this one-time setup token (valid 30 minutes):

      $token
EOF
    if [ "$existing_install" = 0 ] && [ "$PLAN_TLS" = tailscale ]; then
      cat <<'EOF'

  Note: make sure HTTPS Certificates are enabled in your Tailscale admin console.
EOF
    elif [ "$existing_install" = 0 ] && [ "$PLAN_TLS" = internal ]; then
      cat <<'EOF'

  Note: your browser will show a one-time certificate warning for the self-signed cert;
        traffic and your setup password are still encrypted.
EOF
    elif [ "$existing_install" = 0 ] && [ "$PLAN_TLS" = off ]; then
      addr=${HOPLET_PUBLIC_ADDRESS:-$(public_ip)}
      addr=${addr%%:*}
      cat <<EOF

  Tip: to avoid sending your setup password over plain HTTP, tunnel over SSH:
       ssh -L 7460:127.0.0.1:7460 <user>@${addr:-<server-ip>}  then open http://localhost:7460
EOF
    fi
  fi
else
  say "Hoplet is $( [ "$upgrading" = 1 ] && echo upgraded || echo running ) at $url"
fi
if [ "$MIGRATION" = 1 ]; then
  cat <<EOF

  Migration mode: the installer left the existing proxy, ports 80/443 and DNS alone.
  Reach the dashboard with:
      ssh -L ${LISTEN##*:}:$LISTEN <user>@<server-ip>   then open http://$LISTEN
EOF
fi
cat <<EOF

  Logs:            journalctl -u hoplet -f
  Settings:        $ENV_FILE
  Data:            $DATA_DIR (back it up; master.key decrypts your secrets)

  Recovery commands:
    New setup token:   sudo -u hoplet hoplet-server --data-dir $DATA_DIR setup-token
    Reset password:    sudo -u hoplet hoplet-server --data-dir $DATA_DIR reset-password <email>
    Clear domain:      sudo -u hoplet hoplet-server --data-dir $DATA_DIR dashboard-domain --clear
    Reset access:      sudo -u hoplet hoplet-server --data-dir $DATA_DIR dashboard-access public

EOF

telemetry() {
  runuser -u hoplet -- env "HOPLET_TELEMETRY=$(sed -n 's/^HOPLET_TELEMETRY=//p' "$ENV_FILE" | tail -1)" \
    "DO_NOT_TRACK=$(sed -n 's/^DO_NOT_TRACK=//p' "$ENV_FILE" | tail -1)" \
    "$BIN_DIR/hoplet-server" --data-dir "$DATA_DIR" telemetry "$@" 2>/dev/null
}
case "$(telemetry status || true)" in
  "Telemetry is on."*)
    cat <<EOF
  Hoplet sends anonymous usage counts and error codes to help improve it.
  Turn off: HOPLET_TELEMETRY=off in $ENV_FILE  ·  What's sent: https://github.com/hoplet-org/hoplet/blob/main/docs/content/docs/operations/telemetry.mdx

EOF
    # Reports start a day after someone could read this. In an unattended install nobody did, so
    # the dashboard or CLI shows it later.
    if [ "$NON_INTERACTIVE" = 0 ] && [ -t 1 ]; then telemetry notice-shown || true; fi
    ;;
esac
}

main "$@"
