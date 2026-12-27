-- Fine-grained policy of a remote MCP connection, as JSON (`McpScopePolicy`).
-- NULL keeps the role-only behaviour of connections made before policies.
ALTER TABLE oauth_connections ADD COLUMN scope_policy TEXT;
-- Carries the choice made on the consent page to the token exchange.
ALTER TABLE oauth_codes ADD COLUMN scope_policy TEXT;
