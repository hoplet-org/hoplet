# Sourced by scripts/e2e.sh against its throwaway server, Caddy and nginx app.
echo "== deployment plan"
cli="$PWD/target/debug/hoplet"
token=$(call POST /api/v1/tokens '{"name":"plan-test","role":"owner"}' | jq -r .secret)
HOPLET_CONFIG="$WORK/config.toml" HOPLET_TOKEN="$token" "$cli" --json login "$API" --name strategy >/dev/null
unset token
cat >"$WORK/hoplet.toml" <<'TOML'
version = 2
[project]
name = "Shop"
[services.Web]
image = "nginx:alpine"
port = 80
health = "/"
[services.stateful]
image = "nginx:alpine"
volumes = ["/data", "/cache"]
[services.stack]
compose_path = "compose.yml"
TOML
(cd "$WORK" && HOPLET_CONFIG="$WORK/config.toml" "$cli" plan) >"$WORK/plan" || fail "CLI plan failed"
for phrase in "Stateless switch" "HTTP GET / twice" "exact local image" "Stateful restart" "TCP connect" "No stack rollback" "migrations are never reversed"; do
  grep -Fq "$phrase" "$WORK/plan" && pass "plan includes $phrase" || fail "plan missing $phrase"
done

# Probe throughout the deployment, including the time before the engine starts
# the replacement. A fixed probe count could stop before the actual switch.
traffic_test() {
  local name=$1 cmd=$2 expected=$3 probe dep
  call PATCH "/api/v1/apps/$APP" "$(jq -nc --arg cmd "$cmd" '{start_cmd:$cmd}')" >/dev/null
  check "$name configuration" "$(status)" 200
  touch "$WORK/probe"
  ( while [ -f "$WORK/probe" ]; do via_proxy web.test; echo; sleep 0.1; done ) >"$WORK/requests" &
  probe=$!
  dep=$(call POST "/api/v1/apps/$APP/deploy" | jq -r .id)
  wait_for_deployment 120 "$name deployment" "$dep" "$expected"
  rm -f "$WORK/probe"
  wait "$probe"
  check "$name requests sampled" "$(test -s "$WORK/requests" && echo yes)" yes
  check "$name failed requests" "$(grep -vc '^200$' "$WORK/requests")" 0
  check "$name route after deploy" "$(via_proxy web.test)" 200
}
traffic_test healthy "" running
traffic_test slow "sleep 3; exec nginx -g 'daemon off;'" running
traffic_test failing "sleep 2; exit 42" failed

# Rollback reuses the exact local image with the current configuration.
call PATCH "/api/v1/apps/$APP" '{"start_cmd":""}' >/dev/null
rollback=$(call POST "/api/v1/deployments/$D1/rollback" | jq -r .id)
wait_for_deployment 90 "pinned rollback" "$rollback" running
check "rollback used original image" \
  "$(docker inspect -f '{{.Image}}' "$(docker ps -q -f "label=hoplet.deployment=$rollback")")" \
  "$(docker image inspect -f '{{.Id}}' nginx:alpine)"
wait_for 10 "rollback reachable" proxy_ready web.test

echo "== stateful recovery"
VOL_APP=$(call POST /api/v1/apps "$(jq -nc --arg project "$PROJECT" '{
  project_id:$project,name:"Stateful",source_kind:"image",image:"nginx:alpine",
  port:80,health_path:"/",volumes:["/data","/cache"]
}')" | jq -r .id)
call POST "/api/v1/apps/$VOL_APP/domains" '{"host":"stateful.test","tls_mode":"off"}' >/dev/null
deploy_volume() { call POST "/api/v1/apps/$VOL_APP/deploy" | jq -r .id; }
old=$(deploy_volume)
wait_for_deployment 120 "initial writer" "$old" running
wait_for 10 "initial writer reachable" proxy_ready stateful.test
writer=$(docker ps -q -f "label=hoplet.app=$VOL_APP")
docker exec "$writer" sh -c 'echo kept >/data/marker && echo kept >/cache/marker'
candidate_running() { [ -n "$(docker ps -q -f "label=hoplet.deployment=$1")" ]; }
# Compare engine lifecycle events as well as the steady state. Sampling only
# after startup could miss a brief overlap between two writers.
check_writer_order() {
  local since=$1 dep=$2 events
  events=$(docker events --since "$since" --until "$(date +%s)" --filter type=container \
    --format '{{json .}}' | jq -r --arg old "$old" --arg new "$dep" '
      .Actor.Attributes["hoplet.deployment"] as $id |
      select(($id == $old or $id == $new) and (.Action == "start" or .Action == "die")) |
      (if $id == $old then "old" else "new" end) + "-" + .Action')
  # The engine can restart a crashing candidate before the worker detects
  # failure. Every run must end while the original writer is still stopped.
  local order='^old-die( new-start new-die)+ old-start$'
  if [[ ${events//$'\n'/ } =~ $order ]]; then
    pass "$scenario writer event order"
  else
    fail "$scenario unsafe or incomplete writer events ($events)"
  fi
}
for scenario in release failure cancel; do
  case $scenario in
    release) config='{"release_cmd":"sleep 5; exit 43"}' ;;
    failure) config='{"release_cmd":"","start_cmd":"sleep 5; exit 42"}' ;;
    cancel) config='{"start_cmd":"sleep 60"}' ;;
  esac
  call PATCH "/api/v1/apps/$VOL_APP" "$config" >/dev/null
  check "$scenario configuration" "$(status)" 200
  since=$(date +%s.%N)
  candidate=$(deploy_volume)
  wait_for 90 "$scenario candidate started" candidate_running "$candidate"
  check "$scenario previous writer stopped" "$(docker inspect -f '{{.State.Running}}' "$writer")" false
  call POST "/api/v1/apps/$VOL_APP/deploy" >/dev/null
  check "$scenario concurrent deploy refused" "$(status)" 409
  if [ "$scenario" = cancel ]; then
    call POST "/api/v1/deployments/$candidate/cancel" >/dev/null
    check "cancellation completed" "$(status)" 200
    wait_for_deployment 30 "cancelled deployment" "$candidate" cancelled
  else
    wait_for_deployment 90 "$scenario deployment rejected" "$candidate" failed
  fi
  wait_for 15 "$scenario restored route" proxy_ready stateful.test
  check "$scenario only original writer running" "$(docker ps -q -f "label=hoplet.app=$VOL_APP")" "$writer"
  check "$scenario candidate removed" "$(docker ps -aq -f "label=hoplet.deployment=$candidate")" ""
  if [ "$ENGINE" = docker ]; then
    sleep 1 # --until uses whole seconds
    check_writer_order "$since" "$candidate"
  fi
  check "$scenario data intact" "$(docker exec "$writer" cat /data/marker /cache/marker)" $'kept\nkept'
done
call PATCH "/api/v1/apps/$VOL_APP" '{"start_cmd":"","release_cmd":"test -f /data/marker && test -f /cache/marker"}' >/dev/null
replacement=$(deploy_volume)
wait_for_deployment 120 "successful stateful replacement" "$replacement" running
wait_for 15 "replacement reachable" proxy_ready stateful.test
check "one replacement writer" "$(docker ps -q -f "label=hoplet.app=$VOL_APP" | wc -l)" 1
call DELETE "/api/v1/apps/$VOL_APP" >/dev/null
check "remove test volumes" "$(status)" 204
