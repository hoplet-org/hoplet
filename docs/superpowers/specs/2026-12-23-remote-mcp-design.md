# Remote MCP: use Hoplet from ChatGPT, Gemini and Claude

## Goal
Someone with Hoplet on a VPS pastes `https://<dashboard-domain>/mcp` into a chat app, signs in,
picks how much access to give, and can then inspect and operate their server from chat.
Local agents keep using `hoplet mcp`; both run the same tool code.

## Non-goals
Approving connections on headless servers (API tokens work there), OIDC, `private_key_jwt`,
HTTP+SSE, server-initiated messages, MCP tasks/resources/prompts.

## Failure even if it works
- A connection can do something REST would refuse the same user, or can approve its own plan.
- A leaked access token works on `/api/v1/*`.
- An unreachable or half-configured server shows a URL without saying why it will not connect.

## Architecture
`crates/hoplet-mcp` (protocol, tools, ops, API adapter) is used by
- `hoplet-cli`: stdio, `Profile::Local`, plus the tools that need the local disk;
- `hoplet-server`: `POST /mcp`, `Profile::Remote { role }`. Tools call this server's own REST API
  over loopback with the caller's bearer, so RBAC, `mcp_apply`, and audit apply unchanged.

## Protocol (hoplet-mcp)
- Modern `2026-07-28` (stateless, `_meta`), legacy `2025-11-25`, `2025-06-18`, `2025-03-26`,
  `2024-11-05` (`initialize`). No `Mcp-Session-Id`.
- Era is chosen by `params._meta["io.modelcontextprotocol/protocolVersion"]`.
- Modern results add `resultType: "complete"` and `_meta["io.modelcontextprotocol/serverInfo"]`;
  `server/discover` and `tools/list` add `ttlMs`, `cacheScope: "private"`. `initialize` and `ping`
  do not exist in the modern era. Unknown version: `-32022` with `data.supported`/`requested`.
- `Profile::Remote` lists only tools whose `min_role` the connection has, hides local-only tools
  and parameters, and adds `securitySchemes` (also in `_meta`) with the needed scope.
- Remote waits are capped at 45 s, then return `status: "in progress"` and the deployment id.

## `/mcp`
- Off by default (setting `remote_mcp_enabled`). Off means 404 for `/mcp`, `/oauth/*` and the
  `.well-known` documents. Respects `access::guard`.
- Bearer only, never cookies. Accepts `oauth` and `api` tokens; refuses `device` tokens, because
  they count as interactive and could approve plans.
- 401: `WWW-Authenticate: Bearer resource_metadata="…", scope="mcp:read"` (plus
  `error="invalid_token"` when a token was sent). A known tool above the connection's role:
  403 `insufficient_scope` with the scope needed (oauth), or a tool error (api tokens).
- `Origin`, when present, must be this server. Header/body mismatch: 400, `-32020`.
- JSON replies; SSE when a call has a progress token and the client accepts it.
  GET/DELETE: 405.

## OAuth
- Issuer = public base URL; resource = `<base>/mcp`. Base is `https://<dashboard domain>`, or
  `http://<loopback host>` for direct loopback requests without `X-Forwarded-For` (development).
- Scopes: `mcp:read` → viewer, `mcp:write` → developer, `mcp:admin` → admin. Owner is never
  granted. The person picks the role on the consent page; the client only suggests it.
- Clients: CIMD (https `client_id`, SSRF-safe fetch) and DCR. Public or `client_secret_*`.
- PKCE `S256` required. Redirect URIs match exactly, except the port of loopback URIs.
- Responses carry `iss` (RFC 9207). Codes: 2 min, single use, replay revokes the connection.
- Access tokens: 1 h, only valid on `/mcp` (REST accepts them only with the per-process internal
  header). Refresh tokens: 60 days sliding, rotated; reuse later than 60 s revokes the connection.
- Consent is a dashboard page at `/connect?request=…`; browser session only.

## Surfaces
- Web `Settings → Connections`: toggle, URL, blocking issue with its fix, per-app steps,
  connected apps with role change and disconnect. Desktop: the same in server settings.
- CLI: `hoplet mcp remote status|enable|disable|connections|revoke`; `hoplet mcp` is unchanged.
- Docs: how to connect ChatGPT, Gemini, Claude and header-based clients.
