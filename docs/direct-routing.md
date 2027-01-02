# Direct Docker routing

Hoplet normally sends application traffic from Caddy to a published loopback port. On a rootful Linux Docker host, an operator can reserve static addresses for individual apps and let Caddy connect directly. The published port stays available for startup checks, wake requests and fallback. The optimization is off by default.

## Prepare a new project

Use this only when Caddy and Hoplet share the host network namespace and the Caddy admin endpoint is on loopback. Use a dedicated, nonoverlapping private subnet and keep the static addresses exclusive to the named application. Docker administrators can attach other containers manually. Never reassign reserved addresses while a running or saved Caddy configuration might use them.

1. Create a project and an image or source app without deploying. Find their IDs. The Docker project network is named `hoplet-` followed by the last 12 characters of the project ID.
2. Before creating the first workload on that network, provision a local bridge with an explicit dynamic address range. Substitute your network name and available subnet. Leave existing networks intact. Docker cannot change their address pools in place.

```sh
docker network create --driver bridge --label hoplet.managed=true \
  --subnet 10.112.30.0/24 --ip-range 10.112.30.128/25 \
  --gateway 10.112.30.1 hoplet-PROJECTTAIL
```

3. Add a JSON object to `/etc/hoplet/hoplet.env`. Replace APP_ID with the full app ID. Reserve two addresses per app outside the dynamic range so an old and new deployment can overlap. Keep each address unique across the file. Malformed JSON, public addresses and duplicate addresses prevent startup.

```sh
HOPLET_DIRECT_ROUTES='{"APP_ID":["10.112.30.2","10.112.30.3"]}'
```

4. Restart the Hoplet service and deploy. Confirm the destination locally with `curl -fsS http://127.0.0.1:2019/config/ | jq -r '.. | objects | .dial? // empty'`. Avoid sharing the full Caddy configuration, which includes internal secrets.

## Lifecycle and fallback

Hoplet tries an unused slot on container creation. It verifies the running deployment, app labels, published binding, network and endpoint IDs, static IP assignment, pool boundaries and TCP reachability before selecting the direct address. A refresh checks each configured app once, up to eight concurrently with a two-second overall budget. Unsupported or unresolved ordinary routes stay on loopback. Existing Compose, preview isolation, custom destination, static and wake handling stays in place. A preexisting dynamically assigned container needs a new deployment to use a slot.

Checks run on proxy synchronization, including deployment, detected crashes and periodic reconciliation. A failure between checks can interrupt traffic until the next successful refresh. There is no request replay or live failover. To roll back, remove the setting, restart Hoplet and confirm the loopback destination before changing any reservations. Keep the network and reservations in place for containers that still have static bindings.
