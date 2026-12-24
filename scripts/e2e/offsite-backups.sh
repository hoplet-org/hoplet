#!/usr/bin/env bash
# Off-site backups against a real S3 server (SeaweedFS) and a real PostgreSQL.
#
# Backs up on one Hoplet, wipes it, and recovers the data on a second Hoplet that only has the
# bucket and the recovery key. Needs docker, curl and jq. Takes about a minute.
set -uo pipefail
cd "$(dirname "$0")/../.."
for tool in docker curl jq; do command -v "$tool" >/dev/null || { echo "missing: $tool"; exit 2; }; done

WORK=$(mktemp -d "${TMPDIR:-/tmp}/hoplet-offsite.XXXXXX")
S3_NAME=hoplet-offsite-s3-$$
S3_PORT=28333
fails=0
pids=()
created=()
check() { if [ "$2" = "$3" ]; then printf '  ok    %s\n' "$1"; else printf "  FAIL  %s (got '%s', wanted '%s')\n" "$1" "$2" "$3"; fails=$((fails + 1)); fi; }
wait_for() {
  local deadline=$((SECONDS + $1)) what=$2; shift 2
  while (( SECONDS < deadline )); do "$@" >/dev/null 2>&1 && return 0; sleep 0.5; done
  check "$what" "timed out" ok; return 1
}
cleanup() {
  local pid db
  for pid in "${pids[@]}"; do kill "$pid" 2>/dev/null; done
  for db in "${created[@]}"; do
    docker ps -aq -f "label=hoplet.database=$db" | xargs -r docker rm -f -v >/dev/null
    [ -n "$db" ] && docker volume rm "hoplet-db-${db: -12}" >/dev/null
  done
  docker rm -f -v "$S3_NAME" >/dev/null 2>&1
  for net in "${nets[@]}"; do docker network rm "$net" >/dev/null 2>&1; done
  rm -rf "$WORK"
}
nets=()
trap cleanup EXIT

cat >"$WORK/s3.json" <<'JSON'
{"identities":[{"name":"hoplet","credentials":[{"accessKey":"hopletkey","secretKey":"hopletsecret"}],"actions":["Admin","Read","Write","List"]}]}
JSON
chmod 755 "$WORK"
docker run -d --name "$S3_NAME" -p 127.0.0.1:$S3_PORT:8333 -v "$WORK/s3.json:/s3.json:ro" \
  chrislusf/seaweedfs:latest server -s3 -s3.config=/s3.json -dir=/tmp >/dev/null || exit 2

# start <name> <port>: a Hoplet with its own data and its own CLI config, with one database.
start() {
  local dir=$WORK/$1 api=http://127.0.0.1:$2 token
  mkdir -p "$dir"
  ./target/debug/hoplet-server --data-dir "$dir/data" --listen "127.0.0.1:$2" --mode headless \
    --caddy-admin http://127.0.0.1:1 --allow-local-storage >"$dir/log" 2>&1 &
  pids+=($!)
  wait_for 20 "$1 is up" curl -sf "$api/api/v1/setup" || { tail "$dir/log"; exit 1; }
  token=$(./target/debug/hoplet-server --data-dir "$dir/data" setup-token 2>/dev/null | tail -1 | tr -d ' ')
  h "$1" setup "$api" --token "$token" --name E2E --email e2e@example.test --password "correct horse 1" --org E2E >/dev/null || exit 1
  h "$1" projects create shop >/dev/null || exit 1
  created+=("$(h "$1" db create main --project shop --engine postgres --output json | jq -r .id)")
  nets+=("hoplet-$(h "$1" projects ls --output json | jq -r '.[0].id' | tail -c 13)")
}
h() { local who=$1; shift; env -u HOPLET_TOKEN HOPLET_CONFIG="$WORK/$who/cli.toml" ./target/debug/hoplet "$@"; }
db_running() { [ "$(h "$1" db ls --output json | jq -r '.[0].status')" = running ]; }
psql_in() { local c; c=$(docker ps -q -f "label=hoplet.database=$1"); docker exec -i "$c" sh -c 'psql -qtAX -U "$POSTGRES_USER" "$POSTGRES_DB"'; }
offsite_is() { [ "$(h old backup ls main --output json | jq -r --arg id "$1" '.[] | select(.id == $id) | .offsite.status')" = "$2" ]; }

cargo build -q -p hoplet-server -p hoplet-cli || exit 2
start old 7471
start new 7472
wait_for 60 "databases run" db_running old
wait_for 60 "databases run" db_running new
OLD_DB=${created[0]} NEW_DB=${created[1]}

echo "== connect"
wait_for 30 "storage is up" curl -s "http://127.0.0.1:$S3_PORT"
curl -s -o /dev/null --retry 10 --retry-all-errors --aws-sigv4 aws:amz:us-east-1:s3 -u hopletkey:hopletsecret -X PUT "http://127.0.0.1:$S3_PORT/backups"
export HOPLET_S3_ACCESS_KEY_ID=hopletkey
connect() { h "$1" storage connect --endpoint "http://127.0.0.1:$S3_PORT" --bucket "${BUCKET:-backups}" --prefix prod "${@:2}" 2>&1; }
check "a wrong secret is explained" "$(HOPLET_S3_SECRET_ACCESS_KEY=nope connect old | grep -c 'secret access key')" 1
export HOPLET_S3_SECRET_ACCESS_KEY=hopletsecret
check "a missing bucket is explained" "$(BUCKET=nothere connect old | grep -c 'bucket does not exist')" 1
KEY=$(connect old --output json | jq -r .recovery_key)
check "connecting returns a recovery key" "${KEY:0:10}" hoplet_rk_
check "it can be shown again" "$(h old storage key)" "$KEY"

echo "== copy"
# Random text does not compress, so the dump is large enough for a multipart upload.
echo "CREATE TABLE t AS SELECT g.i, (SELECT string_agg(md5(s || ' ' || g.i || random()), '') FROM generate_series(1, 32) s) AS v FROM generate_series(1, 40000) g(i);" | psql_in "$OLD_DB"
SUM_SQL="SELECT count(*) || ' ' || md5(string_agg(md5(v), '' ORDER BY i)) FROM t;"
WANT=$(echo "$SUM_SQL" | psql_in "$OLD_DB")
check "the table is filled" "${WANT%% *}" 40000
BIG=$(h old backup create main --wait --output json | jq -r .id)
wait_for 30 "a large backup is copied" offsite_is "$BIG" stored
check "it is large enough for several parts" "$(h old storage ls --output json | jq '.[0].size_bytes > 17000000')" true
check "the listed size is the real one" "$(h old storage ls --output json | jq '.[0].size_bytes')" "$(h old backup ls main --output json | jq '.[0].size_bytes')"

echo "== outage"
docker stop -t 1 "$S3_NAME" >/dev/null
SMALL=$(h old backup create main --wait --output json | jq -r .id)
check "a backup succeeds without storage" "$(h old backup ls main --output json | jq -r '.[0].status')" ok
failing() { [ "$(h old storage status --output json | jq -r '.storage.last_error != null')" = true ]; }
wait_for 30 "the problem is reported" failing
check "the copy waits" "$(h old backup ls main --output json | jq -r '.[0].offsite.status')" pending
docker start "$S3_NAME" >/dev/null
wait_for 40 "storage is back" h old storage check
wait_for 30 "the copy catches up" offsite_is "$SMALL" stored
check "health is clean again" "$(h old storage status --output json | jq -r .storage.last_error)" null

echo "== a lost local file"
rm "$WORK"/old/data/backups/"$OLD_DB"/"$BIG".dump
echo "DROP TABLE t;" | psql_in "$OLD_DB"
h old backup restore "$BIG" --yes >/dev/null; check "restore uses the copy" "$?" 0
check "the data is back" "$(echo "$SUM_SQL" | psql_in "$OLD_DB")" "$WANT"

echo "== a lost server"
kill "${pids[0]}"
check "the new server needs the key" "$(connect new | grep -c 'recovery key')" 1
export HOPLET_RECOVERY_KEY=$KEY
connect new --existing >/dev/null; check "it connects with the key" "$?" 0
OBJECT=$(h new storage ls --orphans --output json | jq -r --arg id "$BIG" '.[] | select(.backup_id == $id) | .key')
GOT=$(h new backup import main "$OBJECT" --output json)
check "the copy is imported" "$(jq -r .status <<<"$GOT")" ok
h new backup restore "$(jq -r .id <<<"$GOT")" --yes >/dev/null; check "and restored" "$?" 0
check "every row survived" "$(echo "$SUM_SQL" | psql_in "$NEW_DB")" "$WANT"

echo "== secrets"
check "logs hold no secrets" "$(cat "$WORK"/*/log | grep -cE 'hopletsecret|hoplet_rk_|X-Amz-Signature')" 0

[ "$fails" = 0 ] && echo "all good" || { echo "$fails failed"; for f in "$WORK"/*/log; do tail -n 8 "$f"; done; exit 1; }
