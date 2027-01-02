#!/bin/sh
# Installs (or uninstalls) the Hoplet machine agent on a Linux host with systemd
# and Docker. Requires root.
#
#   curl -fsSL https://github.com/hoplet-org/hoplet/releases/latest/download/install-agent.sh | sudo sh
#   curl -fsSL https://github.com/hoplet-org/hoplet/releases/latest/download/install-agent.sh | sudo sh -s -- --version 0.0.1
#
# The install lays down the binary, the unit and the directories. It never writes
# agent.json. The service starts only with --start, and --start refuses to run
# until enrollment has created /etc/hoplet-agent/agent.json.
#
# Environment variables:
#   HOPLET_VERSION          Version to install (e.g. 0.0.1 or v0.0.1; default: latest)
#   HOPLET_REPO             GitHub repository (default: hoplet-org/hoplet)
#   HOPLET_DOWNLOAD_BASE    Override release download base URL (mirrors; file:// allowed)
#   HOPLET_AGENT_ROOT       Install under this directory instead of /. Skips the root,
#                           account and ownership steps. For tests only.
#   HOPLET_AGENT_SYSTEMCTL  systemctl command to use (default: systemctl)
#
# Everything is wrapped in functions with a final `main "$@"` so nothing runs
# if a piped download is truncated.

ia_say() {
  printf '==> %s\n' "$*"
}

ia_warn() {
  printf 'warning: %s\n' "$*" >&2
}

ia_die() {
  printf 'error: %s\n' "$*" >&2
  exit 1
}

ia_usage() {
  cat <<'EOF'
Hoplet machine agent installer (Linux with systemd and Docker; requires root).

Usage:
  curl -fsSL https://github.com/hoplet-org/hoplet/releases/latest/download/install-agent.sh | sudo sh
  curl -fsSL https://github.com/hoplet-org/hoplet/releases/latest/download/install-agent.sh | sudo sh -s -- [options]

By default the agent is installed but not started. Enroll the machine first so
that /etc/hoplet-agent/agent.json exists, then run this installer again with --start.

Options:
  --version <ver>   Install a specific release (e.g. 0.0.1 or v0.0.1)
  --podman          Install without Docker group access. Configure the Podman socket at join.
  --start           Enable and start hoplet-agent.service now. Refused until
                    /etc/hoplet-agent/agent.json exists and the docker group exists.
  --uninstall       Stop and remove the service and binary. Keeps the config, keys
                    and state. Build containers are never removed.
  --purge           With --uninstall: also remove /etc/hoplet-agent,
                    /var/lib/hoplet-agent and the hoplet-agent account. Irreversible.
  -h, --help        Show this help and exit

Environment variables:
  HOPLET_VERSION          Same as --version
  HOPLET_REPO             GitHub repository (default: hoplet-org/hoplet)
  HOPLET_DOWNLOAD_BASE    Override base URL for the archive, unit and SHA256SUMS
EOF
}

ia_cleanup() {
  if [ -n "${ia_stage:-}" ] && [ -f "$ia_stage" ]; then
    rm -f "$ia_stage"
  fi
  if [ -n "${ia_tmp:-}" ] && [ -d "$ia_tmp" ]; then
    rm -rf "$ia_tmp"
  fi
}

ia_set_paths() {
  if [ -n "${HOPLET_AGENT_ROOT:-}" ]; then
    ia_staged=1
  else
    ia_staged=0
  fi
  ia_root=${HOPLET_AGENT_ROOT:-}
  ia_root=${ia_root%/}
  if [ "$ia_staged" = 1 ]; then
    [ -d "$ia_root" ] && [ "$(cd "$ia_root" && pwd -P)" != / ] || ia_die "staging root must be an existing directory other than /"
  fi
  ia_bin="$ia_root/usr/local/bin/hoplet-agent"
  ia_unit="$ia_root/etc/systemd/system/hoplet-agent.service"
  ia_conf_dir="$ia_root/etc/hoplet-agent"
  ia_config="$ia_conf_dir/agent.json"
  ia_state_dir="$ia_root/var/lib/hoplet-agent"
  ia_systemctl=${HOPLET_AGENT_SYSTEMCTL:-systemctl}
  if [ "$ia_staged" = 1 ] && [ -z "${HOPLET_AGENT_SYSTEMCTL:-}" ]; then ia_systemctl=""; fi
}

ia_detect_arch() {
  ia_raw_os=$(uname -s 2>/dev/null || echo unknown)
  [ "$ia_raw_os" = Linux ] || ia_die "hoplet-agent runs on Linux only (found: $ia_raw_os)"

  ia_raw_arch=$(uname -m 2>/dev/null || echo unknown)
  case "$ia_raw_arch" in
    x86_64 | amd64) ia_arch=x64 ;;
    aarch64 | arm64) ia_arch=arm64 ;;
    *) ia_die "unsupported architecture: $ia_raw_arch (supported: x86_64, arm64)" ;;
  esac
}

ia_find_downloader() {
  if command -v curl >/dev/null 2>&1; then
    ia_dl=curl
  elif command -v wget >/dev/null 2>&1; then
    ia_dl=wget
  else
    ia_die "curl or wget is required to download Hoplet"
  fi
}

ia_find_hasher() {
  if command -v sha256sum >/dev/null 2>&1; then
    ia_hasher=sha256sum
  elif command -v shasum >/dev/null 2>&1; then
    ia_hasher=shasum
  else
    ia_die "sha256sum or shasum is required to verify the download"
  fi
}

ia_download() {
  ia_url=$1
  ia_dest=$2
  ia_kind=$3

  # file:// URLs come from a local mirror (HOPLET_DOWNLOAD_BASE), used by tests.
  case "$ia_url" in
    file://*)
      cp "${ia_url#file://}" "$ia_dest" 2>/dev/null || ia_die "failed to read $ia_url"
      return 0
      ;;
  esac

  if [ "$ia_dl" = curl ]; then
    ia_http_code=$(curl -sSL -o "$ia_dest" -w '%{http_code}' "$ia_url") || {
      ia_die "failed to download $ia_url"
    }
    if [ "$ia_http_code" = "404" ]; then
      if [ "$ia_kind" = "latest" ]; then
        ia_die "no published Hoplet release exists yet. Build from source instead: https://github.com/hoplet-org/hoplet/blob/main/docs/content/docs/installation.mdx"
      fi
      ia_die "file not found (HTTP 404): $ia_url"
    fi
    case "$ia_http_code" in
      2??) ;;
      *) ia_die "download failed with HTTP $ia_http_code: $ia_url" ;;
    esac
  else
    if ! wget -qO "$ia_dest" "$ia_url"; then
      if [ "$ia_kind" = "latest" ]; then
        ia_die "failed to download $ia_url (if no release exists yet, see https://github.com/hoplet-org/hoplet/blob/main/docs/content/docs/installation.mdx)"
      fi
      ia_die "failed to download $ia_url"
    fi
  fi
}

ia_sha256_file() {
  if [ "$ia_hasher" = sha256sum ]; then
    sha256sum "$1" | awk '{ print tolower($1) }'
  else
    shasum -a 256 "$1" | awk '{ print tolower($1) }'
  fi
}

ia_verify_checksum() {
  ia_file=$1
  ia_sums=$2
  ia_name=$3

  ia_expected=$(awk -v target="$ia_name" '
    NF >= 2 {
      name = $2
      sub(/^\*/, "", name)
      sub(/^\.\//, "", name)
      if (name == target) {
        print tolower($1)
        exit
      }
    }
  ' "$ia_sums")

  [ -n "$ia_expected" ] || ia_die "no checksum entry for $ia_name in SHA256SUMS"
  case "$ia_expected" in
    *[!0-9a-f]*) ia_die "invalid checksum format for $ia_name in SHA256SUMS" ;;
  esac
  [ "${#ia_expected}" -eq 64 ] || ia_die "invalid checksum length for $ia_name in SHA256SUMS"

  ia_actual=$(ia_sha256_file "$ia_file")
  if [ "$ia_actual" != "$ia_expected" ]; then
    ia_die "SHA-256 verification failed for $ia_name (expected $ia_expected, got $ia_actual)"
  fi
}

ia_systemd_ready() {
  command -v "$ia_systemctl" >/dev/null 2>&1
}

ia_has_group() {
  grep -q "^$1:" "$ia_root/etc/group" 2>/dev/null
}

ia_has_user() {
  grep -q "^$1:" "$ia_root/etc/passwd" 2>/dev/null
}

# Ownership changes need the real system, so staged installs skip them.
ia_own() {
  if [ "$ia_staged" = 0 ]; then
    chown "$@"
  fi
}

ia_ensure_account() {
  if [ "$ia_staged" = 1 ]; then
    return 0
  fi
  if ! ia_has_group hoplet-agent; then
    groupadd --system hoplet-agent || ia_die "could not create group hoplet-agent"
  fi
  if ! ia_has_user hoplet-agent; then
    useradd --system --gid hoplet-agent --home-dir /var/lib/hoplet-agent \
      --no-create-home --shell /usr/sbin/nologin hoplet-agent \
      || ia_die "could not create user hoplet-agent"
  fi
}

# Refuse --start until enrollment and the Docker group exist. Runs before any
# change to the host, so a refused start leaves nothing behind.
ia_check_start_ready() {
  if [ ! -s "$ia_config" ]; then
    ia_die "not enrolled: $ia_config is missing or empty. Enroll this machine, then run with --start. Nothing was installed or started."
  fi
  if [ "$ia_podman" = 0 ] && ! ia_has_group docker; then
    ia_die "the docker group does not exist. Install Docker, then run with --start. Nothing was installed or started."
  fi
}

ia_place() {
  ia_src=$1
  ia_dest=$2
  ia_mode=$3
  ia_dest_dir=$(dirname "$ia_dest")
  mkdir -p "$ia_dest_dir"
  ia_stage="$ia_dest_dir/.hoplet-agent.tmp.$$"
  cp "$ia_src" "$ia_stage"
  chmod "$ia_mode" "$ia_stage"
  mv -f "$ia_stage" "$ia_dest"
  ia_stage=""
}

ia_start() {
  ia_say "enabling and starting hoplet-agent.service"
  if [ "$ia_podman" = 0 ]; then
    ia_warn "the agent joins the docker group at start; Docker access is root-equivalent on this host"
  fi
  "$ia_systemctl" enable --now hoplet-agent.service \
    || ia_die "systemctl could not start hoplet-agent.service. Check: journalctl -u hoplet-agent"
}

ia_uninstall() {
  ia_purge=$1
  if ia_systemd_ready; then
    "$ia_systemctl" disable --now hoplet-agent.service >/dev/null 2>&1 || true
  fi
  rm -f "$ia_bin" "$ia_unit"
  ia_say "removed $ia_bin and $ia_unit"
  if ia_systemd_ready; then
    "$ia_systemctl" daemon-reload >/dev/null 2>&1 || ia_warn "systemctl daemon-reload failed; run it manually"
  fi

  if [ "$ia_purge" = 1 ]; then
    rm -rf "$ia_conf_dir" "$ia_state_dir"
    ia_say "removed $ia_conf_dir and $ia_state_dir (config, keys and journal)"
    if [ "$ia_staged" = 0 ]; then
      userdel hoplet-agent >/dev/null 2>&1 || true
      groupdel hoplet-agent >/dev/null 2>&1 || true
    fi
  else
    ia_say "kept $ia_conf_dir and $ia_state_dir. Use --purge to remove them."
  fi
}

main() {
  set -eu

  ia_version=${HOPLET_VERSION:-}
  ia_repo=${HOPLET_REPO:-hoplet-org/hoplet}
  ia_base=${HOPLET_DOWNLOAD_BASE:-}
  ia_do_start=0
  ia_podman=0
  ia_do_uninstall=0
  ia_do_purge=0
  ia_tmp=""
  ia_stage=""

  while [ $# -gt 0 ]; do
    case "$1" in
      -h | --help)
        ia_usage
        exit 0
        ;;
      --podman)
        ia_podman=1
        shift
        ;;
      --start)
        ia_do_start=1
        shift
        ;;
      --uninstall)
        ia_do_uninstall=1
        shift
        ;;
      --purge)
        ia_do_purge=1
        shift
        ;;
      --version)
        [ $# -ge 2 ] && [ -n "$2" ] || ia_die "option --version requires a value"
        ia_version=$2
        shift 2
        ;;
      --version=*)
        ia_version=${1#*=}
        [ -n "$ia_version" ] || ia_die "option --version requires a value"
        shift
        ;;
      *)
        ia_die "unknown option: $1 (run with --help for usage)"
        ;;
    esac
  done

  [ "$ia_do_purge" = 0 ] || [ "$ia_do_uninstall" = 1 ] || ia_die "--purge requires --uninstall"
  [ "$ia_do_uninstall" = 0 ] || [ "$ia_do_start" = 0 ] || ia_die "--start cannot be combined with --uninstall"

  ia_set_paths
  if [ "$ia_staged" = 0 ] && [ "$(id -u)" -ne 0 ]; then
    ia_die "must run as root; use sudo"
  fi

  if [ "$ia_do_uninstall" = 1 ]; then
    ia_uninstall "$ia_do_purge"
    exit 0
  fi

  ia_detect_arch
  ia_find_downloader
  ia_find_hasher
  command -v tar >/dev/null 2>&1 || ia_die "tar is required to unpack the download"
  command -v awk >/dev/null 2>&1 || ia_die "awk is required to verify the download"

  if [ "$ia_do_start" = 1 ]; then
    ia_check_start_ready
  fi

  if [ "$ia_podman" = 1 ]; then
    command -v podman >/dev/null 2>&1 || ia_warn "Podman CLI missing. Runtime needs a private Podman socket."
  elif ! command -v docker >/dev/null 2>&1; then
    ia_warn "docker is not installed; builds need Docker with buildx"
  fi

  ia_archive="hoplet-agent-linux-${ia_arch}.tar.gz"
  ia_kind="pinned"
  if [ -n "$ia_base" ]; then
    ia_base=${ia_base%/}
    ia_label="custom mirror"
  elif [ -n "$ia_version" ]; then
    ia_tag="v${ia_version#v}"
    ia_base="https://github.com/${ia_repo}/releases/download/${ia_tag}"
    ia_label="$ia_tag"
  else
    ia_base="https://github.com/${ia_repo}/releases/latest/download"
    ia_label="latest"
    ia_kind="latest"
  fi

  trap ia_cleanup EXIT INT TERM HUP
  ia_tmp=$(mktemp -d 2>/dev/null || mktemp -d -t hoplet-agent)

  ia_say "downloading $ia_archive ($ia_label)"
  ia_download "${ia_base}/SHA256SUMS" "${ia_tmp}/SHA256SUMS" "$ia_kind"
  ia_download "${ia_base}/${ia_archive}" "${ia_tmp}/${ia_archive}" "asset"
  ia_download "${ia_base}/hoplet-agent.service" "${ia_tmp}/hoplet-agent.service" "asset"

  ia_verify_checksum "${ia_tmp}/${ia_archive}" "${ia_tmp}/SHA256SUMS" "$ia_archive"
  ia_verify_checksum "${ia_tmp}/hoplet-agent.service" "${ia_tmp}/SHA256SUMS" "hoplet-agent.service"

  tar -xzf "${ia_tmp}/${ia_archive}" -C "$ia_tmp"
  [ -f "${ia_tmp}/hoplet-agent" ] || ia_die "archive $ia_archive did not contain a hoplet-agent binary at root"

  ia_ensure_account

  ia_place "${ia_tmp}/hoplet-agent" "$ia_bin" 0755
  if [ "$ia_podman" = 1 ]; then
    sed '/^SupplementaryGroups=docker$/d' "${ia_tmp}/hoplet-agent.service" >"${ia_tmp}/runtime.service"
    ia_place "${ia_tmp}/runtime.service" "$ia_unit" 0644
  else
    ia_place "${ia_tmp}/hoplet-agent.service" "$ia_unit" 0644
  fi

  # Enrollment writes agent.json and its keys here. The installer never touches them.
  mkdir -p "$ia_conf_dir"
  chmod 0750 "$ia_conf_dir"
  ia_own root:hoplet-agent "$ia_conf_dir"

  mkdir -p "$ia_state_dir"
  chmod 0700 "$ia_state_dir"
  ia_own hoplet-agent:hoplet-agent "$ia_state_dir"

  if ia_systemd_ready; then
    "$ia_systemctl" daemon-reload >/dev/null 2>&1 || ia_warn "systemctl daemon-reload failed; run it manually"
  else
    ia_warn "systemctl not found; the unit is installed but this host cannot manage it"
  fi

  ia_say "installed hoplet-agent ($ia_label) to $ia_bin"

  if [ "$ia_do_start" = 1 ]; then
    ia_start
    ia_say "hoplet-agent is running"
    return 0
  fi

  if ia_systemd_ready && "$ia_systemctl" is-active --quiet hoplet-agent.service 2>/dev/null; then
    ia_warn "hoplet-agent is still running the previous binary. Drain this machine, then run: systemctl restart hoplet-agent"
  fi

  printf '\nThe service is installed but not started. Next steps:\n'
  printf '  1. Enroll this machine so that %s exists.\n' "$ia_config"
  printf '  2. Re-run this installer with --start to enable and start hoplet-agent.\n'
}

main "$@"
