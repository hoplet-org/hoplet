#!/usr/bin/env bash
# Destructive drill. Only the dedicated ephemeral hosted runner may run it.
set -euo pipefail
trap 'echo "Recovery gate failed at line $LINENO" >&2' ERR
umask 077
export LC_ALL=C
if [[ $EUID != 0 || ${RUNNER_ENVIRONMENT:-} != github-hosted || $(cat /proc/1/comm) != systemd ]]; then
  echo "requires disposable GitHub-hosted systemd VM as root" >&2
  exit 2
fi
data=/var/lib/hoplet
bin=/usr/local/bin
unit=/etc/systemd/system/hoplet.service
for path in "$data" /etc/hoplet "$unit" "$unit.d" "$bin/hoplet" "$bin/hoplet-server"; do
  if [[ -e $path || -L $path ]]; then echo "occupied: $path" >&2; exit 2; fi
done
scripts=$(realpath "$(dirname "$0")")
candidate=$(realpath "$1")
work=$(mktemp -d /root/gate.XXXXXXXX)
cd "$work"
mkdir next
if [[ $2 == upgrade ]]; then
  old=hoplet-0.0.1-pre.1-x86_64-linux
  curl -fsSL --retry 3 "https://github.com/hoplet-org/hoplet/releases/download/v0.0.1-pre.1/$old.tar.gz" -o old.tar.gz
  echo '921daabc9184942d77f19cf4bd304b5d797ad7d935099e9c05a3b6a05aacd834  old.tar.gz' | sha256sum -c -
  mkdir prior
  tar xzf old.tar.gz -C prior --strip-components=1
fi
tar xzf "$candidate" -C next --strip-components=1

base=http://localhost
api() {
  curl -fsS --max-time 120 -b jar -H 'content-type: application/json' -H "origin: $base" \
    -H "x-hoplet-csrf: $csrf" -X "$1" "$base/api/v1/$2" ${3:+-d "$3"}
}
until_ok() {
  for _ in {1..180}; do
    if "$@" >/dev/null 2>&1; then return 0; fi
    sleep 1
  done
  echo "timeout: $1" >&2
  return 1
}
ready() { curl -fsS --max-time 2 "$base/api/v1/setup" | jq -e ".setup_complete == $1"; }
app_live() { curl -fsS --max-time 2 -H 'host: hello.vm.test' "$base/" | grep -q 'Welcome to nginx'; }
db_live() { api GET "databases/$db" | jq -e '.status == "running"'; }
backup_ready() {
  api GET "databases/$db/backups" | jq -e --arg id "$backup" '.[] | select(.id == $id and .status == "ok" and .restorable)'
}
sql() {
  docker exec "$pg" sh -c 'psql -v ON_ERROR_STOP=1 -U "$POSTGRES_USER" -d "$POSTGRES_DB" -Atc "$1"' sh "$1"
}
intact() {
  ready true >/dev/null
  api GET auth/me | jq -e '.user.email == "owner@example.com"' >/dev/null
  api GET "apps/$app" | jq -e --arg id "$project" '.project_id == $id' >/dev/null
  backup_ready >/dev/null
  app_live
}
elapsed() { echo "$1 $(( $(date +%s%3N) - start )) ms"; }
case "$2" in
  cached|uncached)
    source_dir=next
    image=$(sed -n 's/^CADDY_IMAGE=.*:-\([^}]*\)}$/\1/p' next/install.sh)
    test -n "$image"
    if [[ $2 == cached ]]; then
      docker pull "$image" >/dev/null
    elif docker image inspect "$image" >/dev/null 2>&1; then
      echo "expected an empty proxy image cache" >&2
      exit 1
    fi ;;
  upgrade) source_dir=prior ;;
  *) exit 2 ;;
esac
# Scope the HTTP-only fixture to the fresh installer, including pre.1.
export GATE_SS
GATE_SS=$(command -v ss)
mkdir fixture
install -m 0700 "$scripts/gate-ss.sh" fixture/ss
# Keep the private log and setup credentials inside the root-only workdir.
# Run the installer with the normal system umask for system-wide files.
install_bundle() {
  local log=$1
  shift
  (umask 022; "$@") >"$log" 2>&1 || {
    echo "Installer failed ($log)" >&2
    grep -E 'error:|^Failed to |^Error response from daemon:' "$log" | grep -viE 'token|password|secret' >&2 || true
    systemctl show hoplet -p ActiveState -p Result -p ExecMainStatus >&2 || true
    return 1
  }
}
start=$(date +%s%3N)
PATH="$work/fixture:$PATH" HOPLET_PUBLIC_ADDRESS=localhost install_bundle fresh.log "$source_dir/install.sh" --docker --yes --no-telemetry
until_ok ready false
elapsed "$source_dir fresh install through readiness ($2)"
systemctl is-active --quiet hoplet
token=$(awk '/[Oo]ne-time setup token/{found=1;next} found && NF==1 {print;exit}' fresh.log)
test -n "$token"
csrf=$(curl -fsS -c jar -H 'content-type: application/json' -H "origin: $base" "$base/api/v1/setup" \
  -d "{\"token\":\"$token\",\"email\":\"owner@example.com\",\"name\":\"Owner\",\"password\":\"correct horse battery staple\",\"org_name\":\"VM\"}" | jq -er .csrf_token)
if [[ $2 != upgrade ]]; then
  ready true >/dev/null
  exit 0
fi
project=$(api POST projects '{"name":"Demo"}' | jq -er .id)
app=$(api POST apps "$(jq -nc --arg p "$project" '{project_id:$p,name:"Hello",source_kind:"image",image:"nginx:alpine",port:80}')" | jq -er .id)
api POST "apps/$app/domains" '{"host":"hello.vm.test","tls_mode":"off"}' >/dev/null
api POST "apps/$app/deploy" >/dev/null
until_ok app_live
db=$(api POST databases "$(jq -nc --arg p "$project" '{project_id:$p,name:"Main DB",engine:"postgres"}')" | jq -er .id)
until_ok db_live
pg=$(docker ps -q -f "label=hoplet.database=$db")
sql 'create table marker(v int); insert into marker values (1)'
backup=$(api POST "databases/$db/backups" | jq -er .id)
until_ok backup_ready
intact

# Observe both the routed app and any transient return to owner setup.
observe() {
  while [[ ! -e finished ]]; do
    app_live || return 1
    if curl -fs --max-time 1 "$base/api/v1/setup" >setup.json; then
      jq -e '.setup_complete == true' setup.json >/dev/null || return 1
    fi
    echo ok >>samples
    sleep 0.1
  done
}
observe &
observer=$!
trap 'touch finished' EXIT
until_ok test -s samples
echo "== download failures"
bash "$scripts/download-failures.sh" next/install.sh
# Real ENOSPC in a private mount namespace, never fill the runner disk.
echo "== binary filesystem full"
if unshare --mount --propagation private bash -ec '
  mount -t tmpfs -o size=64k tmpfs /usr/local/bin
  next/install.sh
' >disk.log 2>&1; then exit 1; fi
grep -q 'No space left on device' disk.log
cmp prior/hoplet-server "$bin/hoplet-server"
intact

# No writers in this workload after the PostgreSQL dump.
systemctl stop hoplet
app_live
tar -cpf recovery.tar -C / var/lib/hoplet etc/hoplet etc/systemd/system/hoplet.service{,.d} usr/local/bin/hoplet{,-server}
sha256sum recovery.tar >recovery.sha256
# A mismatched migration checksum must fail closed, even on installer retry.
runuser -u hoplet -- sqlite3 "$data/hoplet.db" "update _sqlx_migrations set checksum=x'00' where version=(select min(version) from _sqlx_migrations); select changes();" | grep -qx 1
echo "== migration failure"
since=$(date --iso-8601=seconds)
if next/install.sh >migration.log 2>&1; then exit 1; fi
grep -q 'Hoplet did not start' migration.log
journalctl -u hoplet --since "$since" --no-pager >journal
grep -Ei 'running migrations|migration .*modified' journal >/dev/null
systemctl stop hoplet
app_live
sql 'delete from marker'
test "$(sql 'select count(*) from marker')" = 0
echo "== matched restore"
sha256sum -c recovery.sha256
mv "$data" "$data.failed"
mv /etc/hoplet /etc/hoplet.failed
mv "$unit.d" "$unit.d.failed"
tar -xpf recovery.tar -C /
systemctl daemon-reload
systemctl reset-failed hoplet
systemctl start hoplet
until_ok ready true
intact
api POST "backups/$backup/restore" >/dev/null
test "$(sql 'select v from marker')" = 1
echo "pre.1 recovery passed"

start=$(date +%s%3N)
echo "== upgrade"
install_bundle upgrade.log next/install.sh
until_ok ready true
elapsed "candidate upgrade through readiness"
grep -q 'Hoplet is upgraded' upgrade.log
cmp next/hoplet-server "$bin/hoplet-server"
intact
for cache in uncached cached; do
  systemctl stop hoplet
  app_live
  if [[ $cache == uncached ]]; then sync; echo 1 >/proc/sys/vm/drop_caches; fi
  start=$(date +%s%3N)
  systemctl start hoplet
  for _ in {1..600}; do
    if ready true >/dev/null 2>&1; then break; fi
    sleep 0.05
  done
  ready true >/dev/null
  elapsed "candidate startup ($cache page cache)"
  intact
done
touch finished
wait "$observer"
echo "continuous app checks passed: $(wc -l <samples)"
