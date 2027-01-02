#!/usr/bin/env bash
# Offline migration fixture validation. Runs the existing scanner, planner, CLI,
# journal and installer-stub tests. Uses recorded fixtures, fakes and stubs only:
# no live host, no Docker or Podman daemon, no registry, no remote service.
# Live gates are not run here; see README.md.
set -euo pipefail

ROOT=$(cd "$(dirname "$0")/../../.." && pwd)
cd "$ROOT"

command -v cargo >/dev/null || { echo "error: cargo is required" >&2; exit 2; }


WORK=$(mktemp -d "${TMPDIR:-/tmp}/hoplet-migration-e2e.XXXXXX")
cleanup() { rm -rf "$WORK"; }
trap cleanup EXIT

# Unsetting DOCKER_HOST alone would fall back to the real local socket.
unset DOCKER_CONTEXT CONTAINER_CONNECTION HOPLET_URL HOPLET_TOKEN HOPLET_CONTEXT HOPLET_BLESS
export DOCKER_HOST="unix://$WORK/no-engine.sock"
export CONTAINER_HOST="$DOCKER_HOST"
export CARGO_BUILD_JOBS="${CARGO_BUILD_JOBS:-4}"

declare -a results=()
failed=0
logn=0

# Run one cargo test invocation. It fails when cargo fails or when the selectors
# ran zero tests, since cargo exits 0 for a filter that matches nothing.
run_cargo() {
  local log="$WORK/cargo-$((++logn)).log"
  cargo test --offline --locked "$@" 2>&1 | tee "$log" || return 1
  awk '/^test result:/ { passed += $4 } END { exit (passed > 0) ? 0 : 1 }' "$log" \
    || { echo "error: selectors matched no tests" >&2; return 1; }
}

run_installer_stubs() {
  local log="$WORK/installer.log"
  bash "$ROOT/scripts/test-install-migration.sh" 2>&1 | tee "$log" || return 1
  grep -qx 'ok: migration installer checks passed' "$log" \
    || { echo "error: installer stub run did not reach its final check" >&2; return 1; }
}

step() { # label, command...
  local label=$1
  shift
  printf '\n==> %s\n' "$label"
  if "$@"; then
    results+=("PASS  $label")
  else
    results+=("FAIL  $label")
    failed=$((failed + 1))
  fi
}

# Mock coverage: scanner fixtures (hoplet-migrate inspect tests), then the
# planner, the CLI scan and journal commands, the server journal/executor, and
# the installer stubs.
step "scanner: platform API mocks and runtime guardrails" run_cargo -p hoplet-migrate --lib
for suite in inspect_canary inspect_missing_fields inspect_runtimes; do
  step "scanner: $suite" run_cargo -p hoplet-migrate --test "$suite"
done
if [[ "$(uname -s)" == Linux ]]; then
  step "CLI: staged file upload" run_cargo -p hoplet-cli --test migration_stage_files
  step "transfer: destination sessions" run_cargo -p hoplet-server --bin hoplet-server routes::transfers::tests
  step "transfer: resumable private staging" run_cargo -p hoplet-migrate --test transfer
fi
step "planner: inventory to plan (hoplet-migrate plan)" \
  run_cargo -p hoplet-migrate --test plan
step "CLI: migrate scan (hoplet-cli migration_scan)" \
  run_cargo -p hoplet-cli --test migration_scan
step "CLI: app drafts" run_cargo -p hoplet-cli --test migration_apps
step "CLI: draft confirmations" run_cargo -p hoplet-cli --lib commands::migrate_journal::apps::tests
step "CLI: PostgreSQL import" run_cargo -p hoplet-cli --test database_import_cli
step "CLI: migrate journal against a fake server (hoplet-cli migration_journal)" \
  run_cargo -p hoplet-cli --test migration_journal
step "server: journal, lifecycle and executor fakes (hoplet-server migration::tests)" \
  run_cargo -p hoplet-server --bin hoplet-server migration::tests
step "server: staged ingress" run_cargo -p hoplet-server --bin hoplet-server proxy::tests::migration_staging
step "server: managed apps and routing recovery" run_cargo -p hoplet-server --bin hoplet-server migration::apps
step "server: PostgreSQL import fixtures" run_cargo -p hoplet-server --bin hoplet-server database_import
step "installer: migration flags against stubbed system commands" \
  run_installer_stubs

printf '\nSummary (mock coverage only; no live gates were run)\n'
printf '  %s\n' "${results[@]}"

if ((failed > 0)); then
  echo "error: $failed step(s) failed" >&2
  exit 1
fi
echo "ok: migration offline fixtures passed"
