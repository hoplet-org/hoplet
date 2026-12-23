-- Remote MCP (`/mcp`) and the OAuth 2.1 authorization server behind it.
--
-- A connection is one `api_tokens` row with `kind = 'oauth'`. That row holds the
-- role ceiling, so everything that already revokes or clamps tokens (member
-- removal, role change, password reset) applies to connections too. Its own
-- `token_hash` is an unusable placeholder; the credentials live in `oauth_tokens`.

CREATE TABLE oauth_clients (
  client_id           TEXT PRIMARY KEY,
  -- 'dynamic' (RFC 7591) or 'metadata' (client_id is an https URL we fetched).
  source              TEXT NOT NULL,
  name                TEXT NOT NULL,
  redirect_uris       TEXT NOT NULL,             -- JSON array
  auth_method         TEXT NOT NULL,             -- none | client_secret_post | client_secret_basic
  secret_hash         TEXT,
  -- Metadata documents are fetched again after this time.
  metadata_expires_at TEXT,
  last_used_at        TEXT,
  created_at          TEXT NOT NULL
);

-- A validated /oauth/authorize call waiting for the person to decide.
CREATE TABLE oauth_requests (
  id_hash        TEXT PRIMARY KEY,
  client_id      TEXT NOT NULL REFERENCES oauth_clients(client_id) ON DELETE CASCADE,
  redirect_uri   TEXT NOT NULL,
  state          TEXT,
  code_challenge TEXT NOT NULL,
  resource       TEXT NOT NULL,
  issuer         TEXT NOT NULL,
  requested_role TEXT NOT NULL,
  expires_at     TEXT NOT NULL
);
CREATE INDEX idx_oauth_requests_expires ON oauth_requests (expires_at);

CREATE TABLE oauth_codes (
  code_hash      TEXT PRIMARY KEY,
  client_id      TEXT NOT NULL REFERENCES oauth_clients(client_id) ON DELETE CASCADE,
  org_id         TEXT NOT NULL REFERENCES organizations(id) ON DELETE CASCADE,
  user_id        TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
  redirect_uri   TEXT NOT NULL,
  code_challenge TEXT NOT NULL,
  resource       TEXT NOT NULL,
  role           TEXT NOT NULL,
  expires_at     TEXT NOT NULL,
  used_at        TEXT,
  -- The connection this code produced, so a replayed code can revoke it.
  token_id       TEXT REFERENCES api_tokens(id) ON DELETE CASCADE
);
CREATE INDEX idx_oauth_codes_expires ON oauth_codes (expires_at);

CREATE TABLE oauth_connections (
  token_id    TEXT PRIMARY KEY REFERENCES api_tokens(id) ON DELETE CASCADE,
  client_id   TEXT NOT NULL REFERENCES oauth_clients(client_id) ON DELETE CASCADE,
  client_host TEXT NOT NULL,
  -- Audience: tokens only work on the MCP URL they were issued for.
  resource    TEXT NOT NULL
);
CREATE INDEX idx_oauth_connections_client ON oauth_connections (client_id);

-- Several access tokens may be live per connection, so a refresh never breaks
-- a call that is still running with the previous one.
CREATE TABLE oauth_tokens (
  token_hash TEXT PRIMARY KEY,
  token_id   TEXT NOT NULL REFERENCES api_tokens(id) ON DELETE CASCADE,
  kind       TEXT NOT NULL,                      -- access | refresh
  expires_at TEXT NOT NULL,
  used_at    TEXT,                               -- refresh tokens: when it was rotated
  created_at TEXT NOT NULL
);
CREATE INDEX idx_oauth_tokens_token ON oauth_tokens (token_id);
CREATE INDEX idx_oauth_tokens_expires ON oauth_tokens (expires_at);
