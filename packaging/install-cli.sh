#!/bin/sh
# Installs (or uninstalls) the Hoplet CLI on macOS or Linux without root.
#
#   curl -fsSL https://github.com/hoplet-org/hoplet/releases/latest/download/install-cli.sh | sh
#   curl -fsSL https://github.com/hoplet-org/hoplet/releases/latest/download/install-cli.sh | sh -s -- --version 0.0.1
#
# Environment variables:
#   HOPLET_VERSION        Version to install (e.g. 0.0.1 or v0.0.1; default: latest)
#   HOPLET_INSTALL_DIR    Install directory (default: $HOME/.local/bin)
#   HOPLET_REPO           GitHub repository (default: hoplet-org/hoplet)
#   HOPLET_DOWNLOAD_BASE  Override release download base URL (for testing/mirrors)
#
# Everything is wrapped in functions with a final `main "$@"` so nothing runs
# if a piped download is truncated.

ic_say() {
  printf '==> %s\n' "$*"
}

ic_warn() {
  printf 'warning: %s\n' "$*" >&2
}

ic_die() {
  printf 'error: %s\n' "$*" >&2
  exit 1
}

ic_usage() {
  cat <<'EOF'
Hoplet CLI installer (macOS and Linux, x64 and arm64; no root required).

Usage:
  curl -fsSL https://github.com/hoplet-org/hoplet/releases/latest/download/install-cli.sh | sh
  curl -fsSL https://github.com/hoplet-org/hoplet/releases/latest/download/install-cli.sh | sh -s -- [options]

Options:
  --version <ver>   Install a specific release (e.g. 0.0.1 or v0.0.1)
  --dir <path>      Install directory (default: $HOME/.local/bin)
  --uninstall       Remove hoplet from the install directory
  -h, --help        Show this help and exit

Environment variables:
  HOPLET_VERSION        Same as --version
  HOPLET_INSTALL_DIR    Same as --dir
  HOPLET_REPO           GitHub repository (default: hoplet-org/hoplet)
  HOPLET_DOWNLOAD_BASE  Override base URL for archive and SHA256SUMS
EOF
}

ic_cleanup() {
  if [ -n "${ic_stage:-}" ] && [ -f "$ic_stage" ]; then
    rm -f "$ic_stage"
  fi
  if [ -n "${ic_tmp:-}" ] && [ -d "$ic_tmp" ]; then
    rm -rf "$ic_tmp"
  fi
}

ic_detect_platform() {
  ic_raw_os=$(uname -s 2>/dev/null || echo unknown)
  case "$ic_raw_os" in
    Linux) ic_os=linux ;;
    Darwin) ic_os=macos ;;
    *) ic_die "unsupported operating system: $ic_raw_os (supported: Linux, macOS)" ;;
  esac

  ic_raw_arch=$(uname -m 2>/dev/null || echo unknown)
  case "$ic_raw_arch" in
    x86_64 | amd64) ic_arch=x64 ;;
    aarch64 | arm64) ic_arch=arm64 ;;
    *) ic_die "unsupported architecture: $ic_raw_arch (supported: x86_64, arm64)" ;;
  esac

  # On Apple Silicon running inside Rosetta, uname -m reports x86_64; prefer native arm64.
  if [ "$ic_os" = macos ] && [ "$ic_arch" = x64 ]; then
    if [ "$(sysctl -n sysctl.proc_translated 2>/dev/null || true)" = "1" ]; then
      ic_arch=arm64
    elif [ "$(sysctl -n hw.optional.arm64 2>/dev/null || true)" = "1" ]; then
      ic_arch=arm64
    fi
  fi
}

ic_find_downloader() {
  if command -v curl >/dev/null 2>&1; then
    ic_dl=curl
  elif command -v wget >/dev/null 2>&1; then
    ic_dl=wget
  else
    ic_die "curl or wget is required to download Hoplet"
  fi
}

ic_find_hasher() {
  if command -v sha256sum >/dev/null 2>&1; then
    ic_hasher=sha256sum
  elif command -v shasum >/dev/null 2>&1; then
    ic_hasher=shasum
  else
    ic_die "sha256sum or shasum is required to verify the download"
  fi
}

ic_download() {
  ic_url=$1
  ic_dest=$2
  ic_kind=$3

  if [ "$ic_dl" = curl ]; then
    ic_http_code=$(curl -sSL -o "$ic_dest" -w '%{http_code}' "$ic_url") || {
      ic_die "failed to download $ic_url"
    }
    if [ "$ic_http_code" = "404" ]; then
      if [ "$ic_kind" = "latest" ]; then
        ic_die "no published Hoplet release exists yet. To build from source, see https://github.com/hoplet-org/hoplet/blob/main/docs/content/docs/installation.mdx"
      fi
      ic_die "file not found (HTTP 404): $ic_url"
    fi
    case "$ic_http_code" in
      2??) ;;
      *) ic_die "download failed with HTTP $ic_http_code: $ic_url" ;;
    esac
  else
    if ! wget -qO "$ic_dest" "$ic_url"; then
      if [ "$ic_kind" = "latest" ]; then
        ic_die "failed to download $ic_url (if no release exists yet, see https://github.com/hoplet-org/hoplet/blob/main/docs/content/docs/installation.mdx)"
      fi
      ic_die "failed to download $ic_url"
    fi
  fi
}

ic_sha256_file() {
  if [ "$ic_hasher" = sha256sum ]; then
    sha256sum "$1" | awk '{ print tolower($1) }'
  else
    shasum -a 256 "$1" | awk '{ print tolower($1) }'
  fi
}

ic_verify_checksum() {
  ic_file=$1
  ic_sums=$2
  ic_name=$3

  ic_expected=$(awk -v target="$ic_name" '
    NF >= 2 {
      name = $2
      sub(/^\*/, "", name)
      sub(/^\.\//, "", name)
      if (name == target) {
        print tolower($1)
        exit
      }
    }
  ' "$ic_sums")

  [ -n "$ic_expected" ] || ic_die "no checksum entry for $ic_name in SHA256SUMS"
  case "$ic_expected" in
    *[!0-9a-f]*) ic_die "invalid checksum format for $ic_name in SHA256SUMS" ;;
  esac
  [ "${#ic_expected}" -eq 64 ] || ic_die "invalid checksum length for $ic_name in SHA256SUMS"

  ic_actual=$(ic_sha256_file "$ic_file")
  if [ "$ic_actual" != "$ic_expected" ]; then
    ic_die "SHA-256 verification failed for $ic_name (expected $ic_expected, got $ic_actual)"
  fi
}

ic_path_contains() {
  ic_target=${1%/}
  ic_old_ifs=${IFS}
  IFS=':'
  for ic_entry in ${PATH:-}; do
    IFS=${ic_old_ifs}
    if [ "${ic_entry%/}" = "$ic_target" ]; then
      return 0
    fi
    IFS=':'
  done
  IFS=${ic_old_ifs}
  return 1
}

ic_print_path_hint() {
  ic_target=$1
  ic_shell_name=$(basename "${SHELL:-sh}")
  printf '\n%s is not on your PATH. Add it with:\n' "$ic_target"
  case "$ic_shell_name" in
    fish)
      printf "  fish_add_path '%s'\n" "$ic_target"
      ;;
    zsh)
      printf "  echo 'export PATH=\"%s:\$PATH\"' >> ~/.zshrc && . ~/.zshrc\n" "$ic_target"
      ;;
    bash)
      printf "  echo 'export PATH=\"%s:\$PATH\"' >> ~/.bashrc && . ~/.bashrc\n" "$ic_target"
      ;;
    *)
      # shellcheck disable=SC2016
      printf '  export PATH="%s:$PATH"\n' "$ic_target"
      ;;
  esac
}

ic_warn_shadowed() {
  ic_installed="$1/hoplet"
  ic_existing=$(command -v hoplet 2>/dev/null || true)
  if [ -n "$ic_existing" ] && [ "$ic_existing" != "$ic_installed" ]; then
    ic_warn "another hoplet binary is earlier on PATH: $ic_existing"
  fi
}

ic_uninstall() {
  ic_target="$1/hoplet"
  if [ -e "$ic_target" ] || [ -L "$ic_target" ]; then
    rm -f "$ic_target"
    ic_say "removed $ic_target"
  else
    ic_say "hoplet is not installed at $ic_target"
  fi
}

main() {
  set -eu

  ic_version=${HOPLET_VERSION:-}
  ic_dir=${HOPLET_INSTALL_DIR:-}
  ic_repo=${HOPLET_REPO:-hoplet-org/hoplet}
  ic_base=${HOPLET_DOWNLOAD_BASE:-}
  ic_do_uninstall=0
  ic_tmp=""
  ic_stage=""

  while [ $# -gt 0 ]; do
    case "$1" in
      -h | --help)
        ic_usage
        exit 0
        ;;
      --uninstall)
        ic_do_uninstall=1
        shift
        ;;
      --version)
        [ $# -ge 2 ] && [ -n "$2" ] || ic_die "option --version requires a value"
        ic_version=$2
        shift 2
        ;;
      --version=*)
        ic_version=${1#*=}
        [ -n "$ic_version" ] || ic_die "option --version requires a value"
        shift
        ;;
      --dir)
        [ $# -ge 2 ] && [ -n "$2" ] || ic_die "option --dir requires a value"
        ic_dir=$2
        shift 2
        ;;
      --dir=*)
        ic_dir=${1#*=}
        [ -n "$ic_dir" ] || ic_die "option --dir requires a value"
        shift
        ;;
      *)
        ic_die "unknown option: $1 (run with --help for usage)"
        ;;
    esac
  done

  if [ -z "$ic_dir" ]; then
    [ -n "${HOME:-}" ] || ic_die "HOME is not set; pass --dir or set HOPLET_INSTALL_DIR"
    ic_dir="$HOME/.local/bin"
  fi
  ic_dir=${ic_dir%/}
  [ -n "$ic_dir" ] || ic_dir=/

  if [ "$ic_do_uninstall" = 1 ]; then
    ic_uninstall "$ic_dir"
    exit 0
  fi

  ic_detect_platform
  ic_find_downloader
  ic_find_hasher
  command -v tar >/dev/null 2>&1 || ic_die "tar is required to unpack the download"
  command -v awk >/dev/null 2>&1 || ic_die "awk is required to verify the download"

  ic_archive="hoplet-cli-${ic_os}-${ic_arch}.tar.gz"
  ic_kind="pinned"
  if [ -n "$ic_base" ]; then
    ic_base=${ic_base%/}
    ic_label="custom mirror"
  elif [ -n "$ic_version" ]; then
    ic_ver=${ic_version#v}
    ic_tag="v${ic_ver}"
    ic_base="https://github.com/${ic_repo}/releases/download/${ic_tag}"
    ic_label="$ic_tag"
  else
    ic_base="https://github.com/${ic_repo}/releases/latest/download"
    ic_label="latest"
    ic_kind="latest"
  fi

  trap ic_cleanup EXIT INT TERM HUP
  ic_tmp=$(mktemp -d 2>/dev/null || mktemp -d -t hoplet-cli)

  ic_say "downloading $ic_archive ($ic_label)"
  ic_download "${ic_base}/SHA256SUMS" "${ic_tmp}/SHA256SUMS" "$ic_kind"
  ic_download "${ic_base}/${ic_archive}" "${ic_tmp}/${ic_archive}" "asset"

  ic_verify_checksum "${ic_tmp}/${ic_archive}" "${ic_tmp}/SHA256SUMS" "$ic_archive"

  tar -xzf "${ic_tmp}/${ic_archive}" -C "$ic_tmp"
  [ -f "${ic_tmp}/hoplet" ] || ic_die "archive $ic_archive did not contain a hoplet binary at root"

  mkdir -p "$ic_dir"
  ic_stage="${ic_dir}/.hoplet.tmp.$$"
  cp "${ic_tmp}/hoplet" "$ic_stage"
  chmod 0755 "$ic_stage"
  mv -f "$ic_stage" "${ic_dir}/hoplet"
  ic_stage=""

  ic_say "installed hoplet to ${ic_dir}/hoplet"
  ic_warn_shadowed "$ic_dir"

  if ! ic_path_contains "$ic_dir"; then
    ic_print_path_hint "$ic_dir"
  fi

  printf '\nNext steps:\n'
  printf '  hoplet login https://your-server\n'
  printf '  hoplet mcp\n'
}

main "$@"
