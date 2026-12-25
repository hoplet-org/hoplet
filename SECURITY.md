# Security Policy

## Supported versions

| Version | Supported |
| --- | --- |
| 0.0.x | Yes |
| Anything older or unreleased branches | No |

Hoplet is pre-1.0. Fixes land on the latest 0.0.x release.

## Reporting a vulnerability

Please report vulnerabilities **privately** through GitHub Private Vulnerability
Reporting:

1. Open <https://github.com/hoplet-org/hoplet>.
2. Go to the **Security** tab.
3. Choose **Report a vulnerability** and fill in the form.

Do not open a public issue or pull request for a suspected vulnerability.

Helpful details: affected component and version, impact, reproduction steps or
a proof of concept, and any suggested fix.

### What to expect

- Acknowledgement within 3 business days.
- Follow-up as we triage, and credit in the advisory if you want it.
- This is a small project. There is no guaranteed SLA for fixes, and no bug
  bounty.

Please give us a reasonable chance to ship a fix before public disclosure.

## Scope

In scope:

- `hoplet-server` (API, auth, vault, proxy/Caddy configuration, builds, previews, snapshots)
- `hoplet-cli`, including the `hoplet mcp` stdio server and `hoplet mcp remote` commands
- `hoplet-mcp` (shared MCP protocol and tool definitions) and the remote `/mcp` and `/oauth/*` endpoints in `hoplet-server`
- Hoplet Desktop (`apps/desktop`)
- `install.sh` and the release bundle / systemd unit

Out of scope:

- Vulnerabilities in third-party software Hoplet drives or bundles (Caddy, Docker, Podman, Railpack) that you can reproduce without Hoplet. Report those upstream.
- Applications and databases you deploy with Hoplet.
- Attacks that need prior root or admin access to the host or to an Owner account.
- Denial of service through resource exhaustion by an authenticated user within their granted role.
- Findings that depend on deliberately weakened settings (for example `--tls off`, or `--access public` without a firewall).
- Social engineering, physical attacks, and automated scanner output without a demonstrated impact.

## Security properties

A summary of what the code implements today. It is not a guarantee, and Hoplet
has not had an independent third-party audit. An internal pre-release review
is in [docs/security-audit-2026-11-22.md](docs/security-audit-2026-11-22.md).

- **Secrets at rest:** environment secrets, alert and GitHub App credentials are encrypted with XChaCha20-Poly1305 under a per-instance `master.key` (created with mode `0600`). Secret values are not returned by the API.
- **Passwords and 2FA:** Argon2id password hashing; optional TOTP two-factor authentication with recovery codes.
- **Access control:** role-based access (`Viewer`, `Developer`, `Admin`, `Owner`) enforced per endpoint. Cookie sessions require a CSRF header. Device and API tokens are revalidated on long-lived streams, so revoking a token ends its streams.
- **Desktop:** device tokens persist only in the OS keychain. When it is unavailable, new tokens stay in native memory until the app exits. The app ignores legacy plaintext token files. See the [upgrade instructions](docs/content/docs/platform/dashboard-and-rbac.mdx#desktop-token-storage). All network calls run in the native Rust core (not the webview), and LAN or internal-CA servers use pinned TLS certificate fingerprints, with a mismatch surfaced as an explicit error rather than silently accepted.
- **MCP:** the server-wide MCP apply policy defaults to `approval`, so `hoplet.toml` plans created by AI agents wait for human approval. Admins and Owners can change it to `allow` or `deny`. Remote MCP (`/mcp` with OAuth 2.1) is off by default; OAuth access tokens last 1 hour, work only on `/mcp` (never directly on `/api/v1/*`), are capped at the approver's role and below Owner, and use rotated 60-day refresh tokens that revoke the connection on reuse.
- **Host hardening:** the shipped systemd unit sets `NoNewPrivileges`, `ProtectSystem=strict`, `ProtectHome` and `PrivateTmp`. The installer verifies the release tarball against its published SHA-256 before installing.
- **Server snapshots:** can be wrapped in an Argon2id + XChaCha20-Poly1305 envelope with a passphrase. Plaintext snapshots contain decrypted secrets, so protect them accordingly.
