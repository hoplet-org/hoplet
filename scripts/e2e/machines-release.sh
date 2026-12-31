# shellcheck shell=bash
# Release B checks for `machines.sh full`: a separate builder and runtime
# agent, gateway approval, the edge certificate, the deployed digest, rollback
# and failures. Sourced after the build case, so it shares its helpers and state.
#
# Both agents and the controller share this host's engine. Release containers are
# told apart by the agent's machine label, which is also all cleanup removes.

# A behaviour that is wrong but does not stop later checks. Fails the run.
finding() {
  printf '  BUG   %s\n' "$1" >&2
  FINDINGS=$((FINDINGS + 1))
}

# Before the controller starts: the certificate the edge proxy presents.
edge_identity() {
  mkdir -m 755 "$WORK/edge"
  openssl req -x509 -newkey ec -pkeyopt ec_paramgen_curve:prime256v1 -nodes -days 1 \
    -subj /CN=hoplet-edge -addext extendedKeyUsage=clientAuth \
    -keyout "$WORK/edge/edge.key" -out "$WORK/edge/edge.crt" 2>/dev/null || die "edge certificate"
  CONTROLLER_ENV+=("HOPLET_EDGE_CERT=$WORK/edge/edge.crt" "HOPLET_EDGE_KEY=$WORK/edge/edge.key")
  # The proxy reads the files itself, so it needs them at the same path.
  CADDY_ARGS+=(-v "$WORK/edge:$WORK/edge:ro")
}

release_containers() { # <machine id>
  docker ps -aq -f "label=hoplet.agent.machine=$1"
}

release_cleanup() {
  stop "${RUNNER_PID:-}"
  [ -n "${RUNNER:-}" ] || return 0
  local id network
  for id in $(release_containers "$RUNNER"); do
    network=$(docker inspect -f '{{.HostConfig.NetworkMode}}' "$id")
    docker rm -fv "$id" >/dev/null
    [[ $network == hoplet-* ]] && NETWORKS+=("$network")
  done
  for network in "${NETWORKS[@]}"; do docker network rm "$network" >/dev/null 2>&1; done
  if [[ ${STORE:-} =~ ^[0-9a-f-]{36}$ ]]; then
    docker network rm "hoplet-${STORE: -12}" >/dev/null 2>&1
  fi
  # Only images pulled from this run's registry: the references deployments
  # recorded, then anything else listed under it.
  for id in "${IMAGES[@]}"; do docker image rm -f "$id" >/dev/null 2>&1; done
  docker image ls --digests --format '{{.Repository}}@{{.Digest}}' |
    grep "^$REGISTRY/" | grep -v '<none>' | xargs -r docker image rm -f >/dev/null 2>&1
}

start_runner() {
  "$BIN/hoplet-agent" run --config "$WORK/runner/agent.json" >>"$WORK/runner.log" 2>&1 &
  RUNNER_PID=$!
}
runner_ready() {
  call GET "/api/v1/machines/$RUNNER" | jq -e '.lifecycle == "ready" and .connectivity == "ready"'
}
gateway_status() {
  [ "$(call GET "/api/v1/machines/$RUNNER/gateway" | jq -r .status)" = "$1" ]
}

# site [path]: what a visitor on this machine gets through the edge proxy
site() {
  curl -fsS -m 5 -H "host: $HOST" "http://127.0.0.1:$HTTP_PORT${1:-/version}"
}
site_is() { [ "$(site 2>/dev/null)" = "$1" ]; }
site_down() { ! site >/dev/null 2>&1; }
# within <seconds> <command...>: like wait_for, without ending the run
within() {
  local deadline=$((SECONDS + $1))
  shift
  while ((SECONDS < deadline)); do
    "$@" >/dev/null 2>&1 && return 0
    sleep 1
  done
  return 1
}

commit() { # <message>: commit the store's work tree and publish it
  git -C "$GH/store" add -A
  git -C "$GH/store" -c user.email=e2e@x -c user.name=e2e commit -qm "$1"
  git -C "$GH/store" push -q "$GH/acme/store.git" main
  git -C "$GH/store" rev-parse HEAD
}

builder_free() {
  call GET "/api/v1/machines/$MACHINE" | jq -e '.available_slots > 0'
}
# Nothing is building when this is called, so a busy builder is a stale report.
# A later heartbeat must not mask a capacity-before-result regression.
await_builder() {
  builder_free >/dev/null && return
  die "an idle builder is still reported busy until its next heartbeat; a plan or deploy now fails as if the builder were unavailable"
}

# deploy_store <wanted status>: redeploy, leaving $DEP and $WORK/deployment.json
deploy_store() {
  await_builder
  DEP=$(call POST "/api/v1/apps/$SHOP_APP/deploy" | jq -r .id)
  expect 202 "deployment queued"
  settle "$1"
}
settle() { # <wanted status>
  wait_for 600 "deployment $DEP finished" deployment_done "$DEP"
  call GET "/api/v1/deployments/$DEP" >"$WORK/deployment.json"
  call GET "/api/v1/deployments/$DEP/logs/history" >"$WORK/deploy.log"
  local ref
  ref=$(jq -r '.image_ref // empty' "$WORK/deployment.json")
  [[ $ref == "$REGISTRY"/* ]] && IMAGES+=("$ref")
  local got
  got=$(jq -r .status "$WORK/deployment.json")
  if [ "$got" != "$1" ]; then
    tail -c 1500 "$WORK/deploy.log"
    die "deployment is $got, wanted $1: $(jq -r .error "$WORK/deployment.json")"
  fi
  pass "deployment finished as $1"
}
failed_because() { # <pattern>
  local reason
  reason=$(jq -r .error "$WORK/deployment.json")
  grep -qiE -- "$1" <<<"$reason" || die "failed for another reason: $reason"
  pass "reason: $reason"
}

one_release() { [ "$(release_containers "$RUNNER" | wc -l)" = 1 ]; }

# The one release on the runtime machine runs exactly $1, and nothing else does.
only_release() { # <image ref>
  local ids
  # The old release is removed just after the deployment reads as running.
  within 60 one_release || true
  mapfile -t ids < <(release_containers "$RUNNER")
  check "runtime machine holds one release" "${#ids[@]}" 1
  check "release is running" "$(docker inspect -f '{{.State.Running}}' "${ids[0]}")" true
  check "release is labelled with the deployed digest" \
    "$(docker inspect -f '{{index .Config.Labels "hoplet.agent.image"}}' "${ids[0]}")" "$1"
  docker image inspect "$(docker inspect -f '{{.Image}}' "${ids[0]}")" |
    jq -e --arg ref "$1" '.[0].RepoDigests | index($ref) != null' >/dev/null ||
    die "the container does not run $1"
  pass "release runs the deployed digest"
  check "release is published on loopback only" \
    "$(docker inspect -f '{{range $p := .NetworkSettings.Ports}}{{range $p}}{{.HostIp}}{{end}}{{end}}' "${ids[0]}")" 127.0.0.1
}

# gateway_get [curl args]: connect to the release's gateway as the edge would
gateway_get() {
  curl -fsS -m 5 --cacert "$WORK/gateway.pem" --resolve "$ROUTE:$GATEWAY_PORT:127.0.0.1" \
    "$@" "https://$ROUTE:$GATEWAY_PORT/version"
}

release_checks() {
  echo "== runtime agent"
  call POST /api/v1/machines '{"name":"prod","roles":["run"]}' >/dev/null
  expect 201 "runtime machine added"
  RUNNER=$(jq -r .machine.id "$WORK/body")
  local invitation
  invitation=$(jq -r .invitation "$WORK/body")
  mkdir -m 700 "$WORK/runner" "$WORK/runner/state"
  # A failed preflight must leave this same invitation usable.
  if printf '%s\n' "$invitation" | "$BIN/hoplet-agent" join --controller "https://127.0.0.1:$AGENT_PORT" \
      --runtime --gateway "0.0.0.0:$GATEWAY_PORT" --edge-peer 127.0.0.1 \
      --config "$WORK/runner/agent.json" --state-dir "$WORK/runner/state" >"$WORK/refused.log" 2>&1; then
    die "wildcard gateway accepted"
  fi
  [ ! -e "$WORK/runner/agent.json" ] || die "invalid join left a configuration"
  printf '%s\n' "$invitation" | "$BIN/hoplet-agent" join --controller "https://127.0.0.1:$AGENT_PORT" \
    --runtime --gateway "127.0.0.1:$GATEWAY_PORT" --edge-peer 127.0.0.1 \
    --config "$WORK/runner/agent.json" --state-dir "$WORK/runner/state" >"$WORK/runner.log" 2>&1 ||
    die "runtime agent join"
  jq --argjson free 1073741824 \
    '.min_free_disk_bytes = $free' \
    "$WORK/runner/agent.json" >"$WORK/runner/agent.json.new" || die "runtime agent config"
  cat "$WORK/runner/agent.json.new" >"$WORK/runner/agent.json"
  start_runner
  wait_for 30 "runtime agent ready" runner_ready
  wait_for 30 "gateway advertised" gateway_status pending
  pass "runtime agent connected, gateway waits for approval"
  [ "$RUNNER" != "$MACHINE" ] || die "builder and runtime are one machine"
  check "runtime machine cannot build" "$(call GET "/api/v1/machines/$RUNNER" | jq -c .roles)" '["run"]'
  check "builder cannot run" "$(call GET "/api/v1/machines/$MACHINE" | jq -c .roles)" '["build"]'

  echo "== gateway approval"
  git init -q -b main "$GH/store"
  printf 'FROM httpd:2-alpine\nCOPY version /usr/local/apache2/htdocs/version\n' >"$GH/store/Dockerfile"
  echo v1 >"$GH/store/version"
  git init -q --bare -b main "$GH/acme/store.git"
  local first_commit
  first_commit=$(commit one)
  STORE=$(call POST /api/v1/projects '{"name":"Store"}' | jq -r .id)
  call PUT "/api/v1/machines/$MACHINE/projects/$STORE" >/dev/null
  expect 204 "project granted the builder"
  call PUT "/api/v1/machines/$RUNNER/projects/$STORE" >/dev/null
  expect 204 "project granted the runtime machine"
  local toml plan_body
  toml=$(printf 'version = 2\n\n[project]\nname = "Store"\n\n[services.web]\ngit = { url = "%s", branch = "main" }\nbuild_type = "dockerfile"\nport = 80\nhealth = "/version"\nrelease = "test ! -e /fail-release"\nplacement = { build = "builder", run = "prod" }\n' "${GIT_URL%site.git}store.git")
  plan_body=$(jq -n --arg toml "$toml" '{toml: $toml}')
  call POST "/api/v1/projects/$STORE/spec/plan" "$plan_body" >/dev/null
  expect 409 "remote placement is refused before approval"
  grep -q "approved gateway" "$WORK/body" || die "refused for another reason: $(cat "$WORK/body")"

  call GET "/api/v1/machines/$RUNNER/gateway" >"$WORK/gateway.json"
  grep -Fq "Gateway 127.0.0.1:$GATEWAY_PORT SHA-256 $(jq -r .advertised.certificate_sha256 "$WORK/gateway.json")" "$WORK/runner.log" ||
    die "agent did not print the advertised pin"
  check "unauthenticated gateway withdrawal refused" \
    "$(curl -s -o /dev/null -w '%{http_code}' -X DELETE "$API/api/v1/machines/$RUNNER/gateway")" 401
  jq -r .certificate_pem "$WORK/runner/state/runtime/gateway.json" >"$WORK/gateway.pem"
  check "advertised certificate is the agent's" \
    "$(jq -r .advertised.certificate_sha256 "$WORK/gateway.json")" \
    "$(openssl x509 -in "$WORK/gateway.pem" -outform DER | sha256sum | cut -d' ' -f1)"
  call PUT "/api/v1/machines/$RUNNER/gateway" \
    "$(jq -c '.advertised | .certificate_sha256 = ("0" * 64)' "$WORK/gateway.json")" >/dev/null
  expect 409 "approving another certificate is refused"
  call PUT "/api/v1/machines/$RUNNER/gateway" "$(jq -c .advertised "$WORK/gateway.json")" >/dev/null
  expect 200 "operator approved the advertised gateway"
  check "gateway status" "$(jq -r .status "$WORK/body")" approved

  echo "== remote build, remote run"
  await_builder
  call POST "/api/v1/projects/$STORE/spec/plan" "$plan_body" >"$WORK/plan.json"
  expect 200 "spec planned"
  check "plan keeps the run placement" "$(jq -r .spec.services.web.placement.run "$WORK/plan.json")" prod
  call POST "/api/v1/projects/$STORE/spec/apply" \
    "$(jq -c '{plan_id: .id, expected_head: .head_revision, acknowledge_warnings: true}' "$WORK/plan.json")" >"$WORK/apply.json"
  expect 200 "spec applied"
  SHOP_APP=$(call GET /api/v1/apps | jq -r --arg p "$STORE" '.[] | select(.project_id == $p) | .id')
  [ -n "$SHOP_APP" ] || die "no app for the store"
  DEP=$(jq -r '.deployment_ids[0] // empty' "$WORK/apply.json")
  if [ -z "$DEP" ]; then
    DEP=$(call POST "/api/v1/apps/$SHOP_APP/deploy" | jq -r .id)
    expect 202 "deployment queued"
  fi
  settle running
  local first=$DEP first_image
  first_image=$(jq -r .image_ref "$WORK/deployment.json")
  grep -q "Building on machine $MACHINE" "$WORK/deploy.log" || die "not built on the builder"
  pass "built on the builder"
  check "built the pinned commit" "$(jq -r .commit_sha "$WORK/deployment.json")" "$first_commit"
  [[ $first_image == "$REGISTRY/e2e/$STORE/$SHOP_APP@sha256:"* ]] || die "not pinned by digest: $first_image"
  pass "deployed image is pinned by digest"
  local tag published
  tag=$(registry "http://$REGISTRY/v2/e2e/$STORE/$SHOP_APP/tags/list" | jq -r '.tags[0]')
  published=$(registry -I -H 'accept: application/vnd.oci.image.manifest.v1+json, application/vnd.oci.image.index.v1+json, application/vnd.docker.distribution.manifest.v2+json' \
    "http://$REGISTRY/v2/e2e/$STORE/$SHOP_APP/manifests/$tag" | tr -d '\r' | awk 'tolower($1) == "docker-content-digest:" {print $2}')
  check "published and deployed digests match" "${first_image#*@}" "$published"
  only_release "$first_image"
  check "builder runs no release" "$(release_containers "$MACHINE" | wc -l)" 0
  check "controller runs no container for the app" "$(docker ps -aq -f "label=hoplet.app=$SHOP_APP" | wc -l)" 0

  echo "== edge"
  HOST=store.localhost
  call POST "/api/v1/apps/$SHOP_APP/domains" "{\"host\":\"$HOST\",\"tls_mode\":\"off\",\"access\":\"local\"}" >/dev/null
  [[ $(cat "$WORK/status") == 20* ]] || die "adding the domain: $(cat "$WORK/body")"
  wait_for 30 "site through the edge" site_is v1
  pass "edge proxy serves the release"
  curl -fsS "http://127.0.0.1:$ADMIN_PORT/config/" >"$WORK/proxy.json" || die "reading the proxy config"
  jq '[.. | objects | select(.handler? == "reverse_proxy" and .transport?.tls?)]' "$WORK/proxy.json" >"$WORK/upstream.json"
  check "one private upstream" "$(jq length "$WORK/upstream.json")" 1
  check "upstream is the approved gateway" "$(jq -r '.[0].upstreams[0].dial' "$WORK/upstream.json")" "127.0.0.1:$GATEWAY_PORT"
  check "upstream uses the edge certificate" \
    "$(jq -r '.[0].transport.tls.client_certificate_file' "$WORK/upstream.json")" "$WORK/edge/edge.crt"
  ROUTE=$(jq -r '.[0].transport.tls.server_name' "$WORK/upstream.json")
  check "gateway admits the edge certificate" \
    "$(gateway_get --cert "$WORK/edge/edge.crt" --key "$WORK/edge/edge.key")" v1
  if gateway_get >/dev/null 2>&1; then die "the gateway answered a client with no certificate"; fi
  pass "gateway refuses a client with no certificate"
  openssl req -x509 -newkey ec -pkeyopt ec_paramgen_curve:prime256v1 -nodes -days 1 -subj /CN=hoplet-edge \
    -keyout "$WORK/other.key" -out "$WORK/other.crt" 2>/dev/null || die "certificate"
  if gateway_get --cert "$WORK/other.crt" --key "$WORK/other.key" >/dev/null 2>&1; then
    die "the gateway answered another certificate"
  fi
  pass "gateway refuses another certificate"

  echo "== second release"
  echo v2 >"$GH/store/version"
  commit two >/dev/null
  deploy_store running
  local second_image
  second_image=$(jq -r .image_ref "$WORK/deployment.json")
  [ "$second_image" != "$first_image" ] || die "the digest did not change"
  wait_for 30 "new release served" site_is v2
  pass "traffic moved to the new release"
  check "first deployment is superseded" "$(call GET "/api/v1/deployments/$first" | jq -r .status)" superseded
  only_release "$second_image"

  echo "== rollback"
  call POST "/api/v1/deployments/$first/rollback" >"$WORK/rollback.json"
  expect 202 "rollback queued"
  DEP=$(jq -r .id "$WORK/rollback.json")
  settle running
  check "rollback deploys the first digest" "$(jq -r .image_ref "$WORK/deployment.json")" "$first_image"
  if grep -q "Building on machine" "$WORK/deploy.log"; then die "the rollback rebuilt the image"; fi
  pass "rollback did not rebuild"
  wait_for 30 "first release served again" site_is v1
  pass "traffic is back on the first release"
  only_release "$first_image"

  echo "== failed build"
  printf 'FROM httpd:2-alpine\nRUN false\n' >"$GH/store/Dockerfile"
  commit broken-build >/dev/null
  deploy_store failed
  failed_because 'build|exit|solve'
  check "previous release keeps serving" "$(site)" v1
  only_release "$first_image"

  echo "== failed release command"
  printf 'FROM httpd:2-alpine\nRUN touch /fail-release\nCOPY version /usr/local/apache2/htdocs/version\n' >"$GH/store/Dockerfile"
  commit broken-release >/dev/null
  deploy_store failed
  failed_because 'release command'
  check "failed release command leaves traffic untouched" "$(site)" v1
  only_release "$first_image"

  echo "== unhealthy release (waits out the health timeout)"
  printf 'FROM httpd:2-alpine\n' >"$GH/store/Dockerfile"
  commit unhealthy >/dev/null
  deploy_store failed
  failed_because 'HTTP 404'
  check "previous release keeps serving" "$(site)" v1
  only_release "$first_image"
  printf 'FROM httpd:2-alpine\nCOPY version /usr/local/apache2/htdocs/version\n' >"$GH/store/Dockerfile"
  echo v3 >"$GH/store/version"
  commit three >/dev/null

  echo "== runtime grant removed"
  call DELETE "/api/v1/machines/$RUNNER/projects/$STORE" >/dev/null
  expect 204 "runtime grant removed"
  deploy_store failed
  failed_because 'may no longer run apps'
  check "previous release keeps serving" "$(site)" v1
  call PUT "/api/v1/machines/$RUNNER/projects/$STORE" >/dev/null
  expect 204 "runtime grant restored"

  echo "== controller down"
  stop "$SERVER_PID"
  check "edge and gateway serve without the controller" "$(site)" v1
  start_controller
  wait_for 60 "builder reconnected" machine_ready
  wait_for 60 "runtime agent reconnected" runner_ready
  check "approval survives a controller restart" \
    "$(call GET "/api/v1/machines/$RUNNER/gateway" | jq -r .status)" approved
  wait_for 30 "site after restart" site_is v1
  pass "site serves after the restart"

  echo "== runtime agent down"
  stop "$RUNNER_PID"
  site_down || die "the site answered without its gateway"
  pass "site is down while the agent's gateway is down"
  deploy_store failed
  failed_because 'not connected'
  check "release container is left in place" "$(release_containers "$RUNNER" | wc -l)" 1
  start_runner
  wait_for 60 "runtime agent back" runner_ready
  wait_for 60 "site after agent restart" site_is v1
  pass "site recovers with the agent, same approval"
  deploy_store running
  wait_for 30 "third release served" site_is v3
  pass "deploys work again"
  local third_image
  third_image=$(jq -r .image_ref "$WORK/deployment.json")
  only_release "$third_image"

  echo "== gateway approval withdrawn"
  call DELETE "/api/v1/machines/$RUNNER/gateway" >/dev/null
  expect 204 "approval withdrawn"
  check "gateway status" "$(call GET "/api/v1/machines/$RUNNER/gateway" | jq -r .status)" pending
  if within 45 site_down; then
    pass "edge stopped using the gateway"
  else
    die "withdrawing gateway approval does not resync the proxy: the edge still serves through it 45s later"
  fi
  call PUT "/api/v1/machines/$RUNNER/gateway" "$(jq -c .advertised "$WORK/gateway.json")" >/dev/null
  expect 200 "approved again"
  wait_for 30 "traffic restored after approval" site_is v3

  echo "== remote logs and metrics"
  site "/version?probe=$RUN" >/dev/null || die "log marker request failed"
  call GET "/api/v1/apps/$SHOP_APP/logs?follow=false&timestamps=true&tail=100" >"$WORK/runtime.log"
  expect 200 "runtime logs returned"
  grep -Fq "probe=$RUN" "$WORK/runtime.log" || die "runtime access log missing the marker"
  pass "logs contain the request served on the runtime"
  runtime_sampled() {
    call GET "/api/v1/apps/$SHOP_APP/metrics" | jq -e '.points | length > 0'
  }
  wait_for 75 "remote usage sampled" runtime_sampled
  pass "runtime metrics available"

  echo "== manual lifecycle"
  call POST "/api/v1/apps/$SHOP_APP/stop" >"$WORK/stopped.json"
  expect 200 "stop accepted"
  check "app is stopped" "$(jq -r .status "$WORK/stopped.json")" stopped
  site_down || die "stopped app is still routed"
  stop "$SERVER_PID"
  start_controller
  wait_for 60 "runtime reconnected after manual stop" runner_ready
  check "stopped app survives controller recovery" "$(call GET "/api/v1/apps/$SHOP_APP" | jq -r .status)" stopped
  check "no remote container after stop" "$(release_containers "$RUNNER" | wc -l)" 0
  local action
  for action in start restart; do
    DEP=$(call POST "/api/v1/apps/$SHOP_APP/$action" | jq -r .id)
    expect 202 "$action queued"
    settle running
    check "$action reuses digest" "$(jq -r .image_ref "$WORK/deployment.json")" "$third_image"
    wait_for 30 "serving after $action" site_is v3
    only_release "$third_image"
  done
}
