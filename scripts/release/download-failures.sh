#!/usr/bin/env bash
# Run as root only in the disposable gate guest. Keep the installer intact.
set -euo pipefail
installer=$(realpath "$1")
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
cd "$work"
mkdir downloads
cat > curl <<'SH'
#!/bin/sh
set -eu
test "$2" = -o
case "$4" in
  *.sha256)
    test "$FAULT" != missing || exit 22
    printf '%064d  %s\n' 0 "$(basename "$3" .sha256)" > "$3" ;;
  *)
    echo partial > "$3"
    test "$FAULT" != interrupted || exit 18 ;;
esac
SH
chmod +x curl
for fault in interrupted missing corrupt; do
  if FAULT=$fault PATH="$work:$PATH" TMPDIR="$work/downloads" bash -s -- --version 0.0.1-pre.1 < "$installer" >log 2>&1; then
    echo "unexpected download success: $fault" >&2
    exit 1
  fi
  case "$fault" in
    interrupted) grep -q 'failed to download .*tar.gz$' log ;;
    missing) grep -q 'failed to download .*tar.gz.sha256$' log ;;
    corrupt) grep -q 'SHA-256 verification failed' log ;;
  esac
  test -z "$(ls -A downloads)"
  echo "rejected $fault download and cleaned staging"
done
