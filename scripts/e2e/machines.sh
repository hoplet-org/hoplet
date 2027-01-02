#!/usr/bin/env bash
# Opt-in end-to-end check for remote machines.
#
#   scripts/e2e/machines.sh build   release A: dedicated Dockerfile builds
#   scripts/e2e/machines.sh full    build, then release B: remote hosting
#                                   (machines-release.sh)
#   KEEP=1 ...                      keep the work directory (logs) afterwards
#
# Runs a throwaway controller, agent, Caddy, authenticated registry and HTTPS
# Git host on free loopback ports against the local Docker engine. Cleanup only
# removes what this run created. Needs docker with buildx, curl, jq, git,
# openssl and python3; pulls public base images if they are missing.
set -uo pipefail
cd "$(dirname "$0")/../.."

MODE=${1:-}
if [ "$MODE" != build ] && [ "$MODE" != full ]; then
  echo "usage: scripts/e2e/machines.sh build|full" >&2
  exit 2
fi
for tool in docker curl jq git openssl python3; do
  command -v "$tool" >/dev/null || { echo "missing: $tool"; exit 2; }
done
docker buildx version >/dev/null || exit 2
# Nothing from the caller's Hoplet setup may reach the throwaway one.
for var in $(compgen -e | grep '^HOPLET_'); do unset "$var"; done

WORK=$(mktemp -d "${TMPDIR:-/tmp}/hoplet-machines.XXXXXX")
RUN=hoplet-machines-e2e-${WORK##*.}
JAR=$WORK/jar
CSRF=
FINDINGS=0
NETWORKS=()
IMAGES=()
CONTROLLER_ENV=()
CADDY_ARGS=()
# shellcheck source=scripts/e2e/machines-release.sh
. scripts/e2e/machines-release.sh

die() {
  printf '  FAIL  %s\n' "$1" >&2
  local f
  for f in controller agent runner; do
    [ -s "$WORK/$f.log" ] && { echo "--- $f log (tail)"; tail -n 25 "$WORK/$f.log"; }
  done
  exit 1
}
pass() { printf '  ok    %s\n' "$1"; }
check() { [ "$2" = "$3" ] || die "$1 (got '$2', wanted '$3')"; pass "$1"; }

stop() { [ -n "$1" ] && kill "$1" 2>/dev/null && wait "$1" 2>/dev/null; }
cleanup() {
  release_cleanup
  stop "${AGENT_PID:-}"
  stop "${SERVER_PID:-}"
  stop "${GIT_PID:-}"
  if [ -n "${APP:-}" ]; then
    docker ps -aq -f "label=hoplet.app=$APP" | xargs -r docker rm -f >/dev/null
  fi
  if [[ ${PROJECT:-} =~ ^[0-9a-f-]{36}$ ]]; then
    docker network rm "hoplet-${PROJECT: -12}" >/dev/null 2>&1
  fi
  # Builders live in this run's BUILDX_CONFIG, so no other builder is listed here.
  local name
  for name in $(BUILDX_CONFIG="$WORK/agent/state/buildx" docker buildx ls --format '{{.Name}}' 2>/dev/null | grep '^hoplet-agent-' | tr -d '*'); do
    BUILDX_CONFIG="$WORK/agent/state/buildx" docker buildx rm --force "$name" >/dev/null 2>&1
  done
  [ -n "${IMAGE:-}" ] && docker image rm -f "$IMAGE" >/dev/null 2>&1
  docker rm -fv "$RUN-caddy" "$RUN-registry" >/dev/null 2>&1
  if [ -n "${KEEP:-}" ]; then echo "kept $WORK"; else rm -rf -- "$WORK"; fi
}
trap cleanup EXIT
trap 'exit 130' INT
trap 'exit 143' TERM

# call <method> <path> [json]: body in $WORK/body and on stdout, status in $WORK/status
call() {
  local args=(-s -o "$WORK/body" -w '%{http_code}' -X "$1" -b "$JAR" -c "$JAR"
    -H "origin: $API" -H "x-hoplet-csrf: $CSRF")
  [ -n "${3:-}" ] && args+=(-H 'content-type: application/json' -d "$3")
  curl "${args[@]}" "$API$2" >"$WORK/status"
  cat "$WORK/body"
}
# expect <status> <what>: of the last call
expect() {
  local got
  got=$(cat "$WORK/status")
  [ "$got" = "$1" ] || die "$2 (HTTP $got: $(head -c 400 "$WORK/body"))"
  pass "$2"
}
wait_for() {
  local deadline=$((SECONDS + $1)) what=$2
  shift 2
  while ((SECONDS < deadline)); do
    "$@" >/dev/null 2>&1 && return 0
    sleep 1
  done
  die "timed out: $what"
}
deployment_done() {
  call GET "/api/v1/deployments/$1" | jq -e '.status | IN("running", "failed", "cancelled")'
}

echo "== build binaries"
cargo build -q -p hoplet-server -p hoplet-agent || die "cargo build"
BIN=${CARGO_TARGET_DIR:-target}/debug

read -r API_PORT AGENT_PORT ADMIN_PORT HTTP_PORT HTTPS_PORT GIT_PORT MOCK_API_PORT GATEWAY_PORT < <(python3 -I -c '
import socket
s = [socket.socket() for _ in range(8)]
for x in s: x.bind(("127.0.0.1", 0))
print(*[x.getsockname()[1] for x in s])')
API=http://127.0.0.1:$API_PORT

echo "== registry"
PASSWORD=$(openssl rand -hex 24)
printf '%s\n' "$PASSWORD" | docker run --rm -i httpd:2-alpine htpasswd -niB builder >"$WORK/htpasswd" || die "htpasswd"
docker run -d --name "$RUN-registry" -p 127.0.0.1::5000 -v "$WORK/htpasswd:/auth/htpasswd:ro" \
  -e REGISTRY_AUTH=htpasswd -e REGISTRY_AUTH_HTPASSWD_REALM=machines \
  -e REGISTRY_AUTH_HTPASSWD_PATH=/auth/htpasswd registry:2 >/dev/null || die "starting the registry"
REGISTRY=127.0.0.1:$(docker port "$RUN-registry" 5000/tcp | cut -d: -f2)
# Credentials go through files, not process arguments.
printf 'user = "builder:%s"\n' "$PASSWORD" >"$WORK/curl-registry"
AUTH=$(printf 'builder:%s' "$PASSWORD" | base64 -w0)
for side in controller-docker agent-docker; do
  mkdir -m 700 "$WORK/$side"
  printf '{"auths":{"%s":{"auth":"%s"}}}' "$REGISTRY" "$AUTH" >"$WORK/$side/config.json"
done
registry() { curl --config "$WORK/curl-registry" -fsS "$@"; }
wait_for 20 "registry" registry "http://$REGISTRY/v2/"

echo "== git host"
GH=$WORK/gh
mkdir -p "$GH/acme"
openssl req -x509 -newkey rsa:2048 -nodes -days 1 -subj /CN=127.0.0.1 -addext subjectAltName=IP:127.0.0.1 \
  -keyout "$GH/tls.key" -out "$GH/tls.crt" 2>/dev/null || die "certificate"
git init -q -b main "$GH/work"
printf 'FROM httpd:2-alpine\nCOPY version /usr/local/apache2/htdocs/version\n' >"$GH/work/Dockerfile"
echo "$RUN" >"$GH/work/version"
git -C "$GH/work" add -A
git -C "$GH/work" -c user.email=e2e@x -c user.name=e2e commit -qm one
git clone -q --bare "$GH/work" "$GH/acme/site.git"
COMMIT=$(git -C "$GH/work" rev-parse HEAD)
python3 -I -B scripts/e2e/github-mock.py "$MOCK_API_PORT" "$GIT_PORT" "$GH" "$GH/tls.crt" "$GH/tls.key" /dev/null 2>"$WORK/git.log" &
GIT_PID=$!
for ca in /etc/ssl/certs/ca-certificates.crt /etc/pki/tls/certs/ca-bundle.crt /etc/ssl/cert.pem; do
  [ -f "$ca" ] && { cat "$ca" >"$GH/ca.pem"; break; }
done
cat "$GH/tls.crt" >>"$GH/ca.pem"
# The mock's fixed, fake installation token.
GIT_URL=https://x-access-token:ghs_mocktoken0123456789@127.0.0.1:$GIT_PORT/acme/site.git

echo "== controller"
printf '{"admin":{"listen":"127.0.0.1:%s"}}' "$ADMIN_PORT" >"$WORK/caddy.json"
[ "$MODE" = full ] && edge_identity
docker run -d --name "$RUN-caddy" --network host -v "$WORK/caddy.json:/etc/caddy/caddy.json:ro" \
  "${CADDY_ARGS[@]}" \
  caddy:2-alpine caddy run --config /etc/caddy/caddy.json >/dev/null || die "starting caddy"
start_controller() {
  env DOCKER_CONFIG="$WORK/controller-docker" GIT_SSL_CAINFO="$GH/ca.pem" \
    HOPLET_BUILD_REGISTRY="$REGISTRY/e2e" "${CONTROLLER_ENV[@]}" \
    "$BIN/hoplet-server" --data-dir "$WORK/data" --listen "127.0.0.1:$API_PORT" \
    --caddy-admin "http://127.0.0.1:$ADMIN_PORT" --http-port "$HTTP_PORT" --https-port "$HTTPS_PORT" \
    --agent-listen "127.0.0.1:$AGENT_PORT" --agent-url "https://127.0.0.1:$AGENT_PORT" \
    --allow-private-git --poll-interval 0 >>"$WORK/controller.log" 2>&1 &
  SERVER_PID=$!
  wait_for 30 "controller start" curl -sf "$API/api/v1/setup"
}
start_controller
TOKEN=$("$BIN/hoplet-server" --data-dir "$WORK/data" setup-token 2>/dev/null | tail -1 | tr -d ' ')
CSRF=$(call POST /api/v1/setup "{\"token\":\"$TOKEN\",\"org_name\":\"Acme\",\"name\":\"Ada\",\"email\":\"ada@example.com\",\"password\":\"correct horse 1\"}" | jq -r .csrf_token)
expect 200 "setup"
check "controller advertises remote_builds" \
  "$(call GET /api/v1/meta | jq '.capabilities | index("remote_builds") != null')" true

echo "== enrollment"
call POST /api/v1/machines '{"name":"builder","roles":["build"]}' >/dev/null
expect 201 "machine added with a one-time invitation"
MACHINE=$(jq -r .machine.id "$WORK/body")
INVITATION=$(jq -r .invitation "$WORK/body")
check "machine starts pending" "$(jq -r .machine.lifecycle "$WORK/body")" pending
mkdir -m 700 "$WORK/agent" "$WORK/agent/state"
# Host networking lets the test builder reach the loopback registry.
printf '{"state_dir":"%s","builder_network":"host","insecure_registry":true,"min_free_disk_bytes":1073741824}' \
  "$WORK/agent/state" >"$WORK/agent/agent.json"
join() {
  printf '%s\n' "$INVITATION" | "$BIN/hoplet-agent" join \
    --controller "https://127.0.0.1:$AGENT_PORT" --config "$1/agent.json" --state-dir "$1/state"
}
join "$WORK/agent" >"$WORK/agent.log" 2>&1 || die "agent join"
pass "agent joined"
mkdir -m 700 "$WORK/replay"
if join "$WORK/replay" >/dev/null 2>&1; then die "the invitation worked twice"; fi
pass "invitation is single use"
DOCKER_CONFIG="$WORK/agent-docker" "$BIN/hoplet-agent" run --config "$WORK/agent/agent.json" >>"$WORK/agent.log" 2>&1 &
AGENT_PID=$!
machine_ready() {
  call GET "/api/v1/machines/$MACHINE" | jq -e '.lifecycle == "ready" and .connectivity == "ready"'
}
wait_for 30 "agent ready" machine_ready
pass "agent connected and ready"

echo "== grants and spec"
PROJECT=$(call POST /api/v1/projects '{"name":"Shop"}' | jq -r .id)
TOML=$(printf 'version = 2\n\n[project]\nname = "Shop"\n\n[services.web]\ngit = { url = "%s", branch = "main" }\nbuild_type = "dockerfile"\nport = 80\nplacement = { build = "builder" }\n' "$GIT_URL")
PLAN_BODY=$(jq -n --arg toml "$TOML" '{toml: $toml}')
apply() {
  call POST "/api/v1/projects/$PROJECT/spec/apply" \
    "$(jq -c '{plan_id: .id, expected_head: .head_revision, acknowledge_warnings: true}' "$WORK/plan.json")"
}

# Without a grant the plan or its apply must be refused, leaving no app behind.
call POST "/api/v1/projects/$PROJECT/spec/plan" "$PLAN_BODY" >"$WORK/plan.json"
[ "$(cat "$WORK/status")" = 200 ] && apply >/dev/null
expect 409 "placement without a grant is refused"
check "refused placement created no app" "$(call GET /api/v1/apps | jq 'length')" 0

call PUT "/api/v1/machines/$MACHINE/projects/$PROJECT" >/dev/null
expect 204 "project granted the builder"

call POST "/api/v1/projects/$PROJECT/spec/plan" "$PLAN_BODY" >"$WORK/plan.json"
expect 200 "spec planned"
check "plan keeps the build placement" "$(jq -r .spec.services.web.placement.build "$WORK/plan.json")" builder
apply >"$WORK/apply.json"
expect 200 "spec applied"
check "apply status" "$(jq -r .status "$WORK/apply.json")" applied
APP=$(call GET /api/v1/apps | jq -r '.[0].id')
DEP=$(jq -r '.deployment_ids[0] // empty' "$WORK/apply.json")
if [ -z "$DEP" ]; then
  DEP=$(call POST "/api/v1/apps/$APP/deploy" | jq -r .id)
  expect 202 "deployment queued"
fi

echo "== remote build and deploy"
wait_for 600 "deployment finished" deployment_done "$DEP"
call GET "/api/v1/deployments/$DEP" >"$WORK/deployment.json"
call GET "/api/v1/deployments/$DEP/logs/history" >"$WORK/deploy.log"
[ "$(jq -r .status "$WORK/deployment.json")" = running ] \
  || die "deployment: $(jq -r '.error // .status' "$WORK/deployment.json")"
pass "deployment is running"
grep -q "Building on machine $MACHINE" "$WORK/deploy.log" || die "the build log does not name the builder"
pass "build log names the builder"
if grep -Fq 'ghs_mocktoken0123456789' "$WORK/deploy.log"; then
  die "repository credentials appeared in the deployment log"
fi
pass "clone credentials stay out of deployment logs"
check "built the pinned commit" "$(jq -r .commit_sha "$WORK/deployment.json")" "$COMMIT"

IMAGE=$(jq -r .image_ref "$WORK/deployment.json")
REPOSITORY=e2e/$PROJECT/$APP
[[ $IMAGE == "$REGISTRY/$REPOSITORY@sha256:"* ]] || die "deployed image is not pinned by digest: $IMAGE"
TAG=$(registry "http://$REGISTRY/v2/$REPOSITORY/tags/list" | jq -r '.tags[0]')
PUBLISHED=$(registry -I -H 'accept: application/vnd.oci.image.manifest.v1+json, application/vnd.oci.image.index.v1+json, application/vnd.docker.distribution.manifest.v2+json' \
  "http://$REGISTRY/v2/$REPOSITORY/manifests/$TAG" | tr -d '\r' | awk 'tolower($1) == "docker-content-digest:" {print $2}')
check "published and deployed digests match" "${IMAGE#*@}" "$PUBLISHED"
CONTAINER=$(docker ps -q -f "label=hoplet.app=$APP" | head -1)
[ -n "$CONTAINER" ] || die "no running container for the app"
docker image inspect "$(docker inspect -f '{{.Image}}' "$CONTAINER")" | jq -e --arg ref "$IMAGE" '.[0].RepoDigests | index($ref) != null' >/dev/null \
  || die "the container does not run $IMAGE"
pass "container runs the published digest"
ADDRESS=$(docker port "$CONTAINER" 80/tcp | head -1)
check "app serves the built file" "$(curl -fsS -m 5 "http://$ADDRESS/version")" "$RUN"

echo "== grant removal"
call DELETE "/api/v1/machines/$MACHINE/projects/$PROJECT" >/dev/null
expect 204 "grant removed"
D2=$(call POST "/api/v1/apps/$APP/deploy" | jq -r .id)
expect 202 "redeploy queued"
wait_for 120 "redeploy finished" deployment_done "$D2"
check "redeploy without a grant fails" "$(call GET "/api/v1/deployments/$D2" | jq -r .status)" failed
REASON=$(jq -r .error "$WORK/body")
[[ $REASON == *"project has no grant for its build machine"* ]] || die "redeploy failed for another reason: $REASON"
pass "refused for the builder, not built locally: $REASON"
check "old container keeps serving" "$(curl -fsS -m 5 "http://$ADDRESS/version")" "$RUN"

echo "all machines build checks passed"
[ "$MODE" = full ] || exit 0

release_checks
if ((FINDINGS > 0)); then
  echo "machines full checks finished with $FINDINGS bug(s)" >&2
  exit 1
fi
echo "all machines full checks passed"
