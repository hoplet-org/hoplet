#!/usr/bin/env bash
# Interactive, disposable lab only. Never called by run.sh or CI.
set -euo pipefail
umask 077
[[ ${HOPLET_MIGRATION_LAB:-} == disposable && -t 0 ]] || {
  echo "Use a disposable lab and an interactive terminal, see README.md" >&2
  exit 2
}
case ${1:-} in coolify|dokploy) platform=$1 ;; *) exit 2 ;; esac
case ${2:-} in rollback|failure|finalize) scenario=$2 ;; *) exit 2 ;; esac
: "${SOURCE_URL:?}" "${SOURCE_ID:?}" "${PROJECT:?}" "${TARGET_PORT:?}" "${INGRESS_PORT:?}"
for port in "$TARGET_PORT" "$INGRESS_PORT"; do
  [[ $port =~ ^[1-9][0-9]{3,4}$ && $port -ge 1024 && $port -le 65535 ]] || exit 2
done
[[ $TARGET_PORT != "$INGRESS_PORT" ]] || exit 2
work=$(mktemp -d)
echo "Private evidence directory $work"
target() { hoplet --server "http://127.0.0.1:$TARGET_PORT" migrate "$@"; }
jq -n --arg id "$SOURCE_ID" '{ports:{($id):80}}' > "$work/inputs.json"
hoplet migrate export --source "$platform" --url "$SOURCE_URL" --select "$SOURCE_ID" \
  --inputs "$work/inputs.json" --dir "$work/export"
input=$work/export/apps.json
jq -e --arg id "$SOURCE_ID" '(.apps | length) == 1 and .apps[0].native_id == $id
  and .apps[0].route_host == "fixture.example.com" and .apps[0].port == 80' "$input" >/dev/null
jq -e --slurpfile report "$work/export/report.json" \
  '.source_fingerprint == $report[0].source_fingerprint' "$input" >/dev/null
route() {
  curl --noproxy '*' -fsS --max-time 5 -H 'Host: fixture.example.com' "http://127.0.0.1:$INGRESS_PORT/"
}
[[ $(route) == source-fixture ]]
args=(--input "$input" --project "$PROJECT")
target apps preview "${args[@]}" --json > "$work/preview.json"
digest=$(jq -er .digest "$work/preview.json")
if target apps prepare "${args[@]}" --digest invalid; then exit 1; fi
target apps prepare "${args[@]}" --digest "$digest" --json > "$work/prepared.json"
id=$(jq -er '.run.id' "$work/prepared.json")
echo "Run $id. To back out before finalization use target server port $TARGET_PORT and migrate apps rollback $id."
target apps verify "$id"
[[ $(route) == source-fixture ]]
target apps cutover "$id" --digest "$digest"
[[ $(route) == hoplet-migration-fixture ]]
if [[ $scenario == failure ]]; then
  read -r -p "Stop only the target fixture container in this disposable lab, then press Enter. "
  if target apps verify "$id"; then echo "unhealthy post-check succeeded" >&2; exit 1; fi
else
  target apps verify "$id"
  target apps "$scenario" "$id"
fi
target status "$id" --json > "$work/result.json"
if [[ $scenario == finalize ]]; then
  jq -e '.run.state == "finalized" and (.run.busy | not)' "$work/result.json" >/dev/null
  [[ $(route) == hoplet-migration-fixture ]]
else
  jq -e '.run.state == "rolled_back" and (.run.busy | not)' "$work/result.json" >/dev/null
  [[ $(route) == source-fixture ]]
fi
echo "PASS $platform $scenario"
