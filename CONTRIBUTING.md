# Contributing to Hoplet

Thanks for helping out. Hoplet is source-available under the
[Functional Source License, Version 1.1, ALv2 Future License](LICENSE)
(FSL-1.1-ALv2). It is not OSI open source; see [HOPLET.md](HOPLET.md#15-license)
for the reasoning.

## Licensing of contributions

By submitting a pull request you agree that your contribution is provided
under the same license as the repository (FSL-1.1-ALv2). There is no CLA yet.

## Prerequisites

- Rust (stable, edition 2024) with `cargo`
- Node.js and [pnpm](https://pnpm.io)
- Podman (4.9+) or Docker, for the dev server and end-to-end scripts
- `curl` and `jq`
- For Hoplet Desktop only: the [Tauri 2 system dependencies](https://v2.tauri.app/start/prerequisites/) for your OS

## Repository layout

| Path | What lives there |
| --- | --- |
| `crates/hoplet-api` | Shared wire types and OpenAPI schemas |
| `crates/hoplet-config` | `hoplet.toml` v2 parser, differ, merger, detector |
| `crates/hoplet-client` | Typed HTTP/SSE/WebSocket client, TLS pinning, sealed-box |
| `crates/hoplet-server` | Axum + SQLite control plane |
| `crates/hoplet-cli` | `hoplet` CLI and `hoplet mcp` stdio MCP server |
| `crates/hoplet-mcp` | MCP protocol and tools shared by the CLI and the server's remote `/mcp` endpoint |
| `packages/ui` | Shared `@hoplet/ui` components and design tokens |
| `apps/desktop` | Tauri 2 desktop app |
| `apps/web` | Embedded React dashboard |
| `docs` | Fumadocs documentation site and engineering reports |
| `packaging` | Linux server installer (`install.sh`) and systemd unit |
| `scripts` | Dev, E2E (`scripts/e2e/`), VM, brand, and release scripts |

[AGENTS.md](AGENTS.md) documents the key invariants (single client transport,
desktop security boundary, single `hoplet.toml` write path through `SpecService`,
and so on). Please read it before changing those areas.

## Build and run

```sh
pnpm install                      # from the repo root (workspace: apps/*, packages/*)
pnpm build:web                    # hoplet-server embeds apps/web/dist at build time
cargo build

scripts/dev.sh                    # Hoplet + Caddy container + Vite dev server (ENGINE=podman for Podman)
pnpm dev:desktop                  # Hoplet Desktop with hot reload
```

The docs site is a separate pnpm project: `cd docs && pnpm install && pnpm dev`.

## Test

Run what matches your change:

```sh
cargo test                                            # hoplet-api, hoplet-config, hoplet-client, hoplet-server, hoplet-cli
pnpm build:desktop                                    # Desktop typecheck + bundle
cargo test -p hoplet-desktop                             # Desktop native Rust core
bash -n packaging/install.sh                          # installer syntax check
pnpm typecheck:web && pnpm lint:web                   # dashboard
pnpm test:web                                         # Playwright flows against a built dashboard
scripts/e2e.sh                                        # end-to-end API checks (OFFLINE=1, ENGINE=podman)
pnpm validate:docs && pnpm typecheck:docs             # docs
```

If you change an API type, regenerate the dashboard types with
`pnpm gen:api`.

## Branches and pull requests

- Branch from `main`; use a short descriptive name (for example `fix/preview-cleanup`).
- Keep PRs focused, and describe what changed and how you tested it.
- Include tests for behavior changes, and update `docs/` when user-facing behavior changes.
- Make sure the relevant commands above pass before requesting review.
- Do not commit secrets, `.env` files or `master.key`.

## Commit messages

History uses a single imperative, sentence-case summary line that starts with
a verb, for example:

```
Add hoplet-config crate and declarative hoplet.toml v2 / source-deploy wire types
Fix installer interactive mode selection, local/headless UX, and VM test assertions
Harden security across auth, SSRF, Git builds, proxy, containers, and backups
```

## Desktop update signing key

Installed copies of Hoplet Desktop only accept updates signed by one key. Its public half is `plugins.updater.pubkey` in `apps/desktop/src-tauri/tauri.conf.json`. The release workflow reads the private half from two GitHub Actions secrets and refuses to run without them:

```sh
gh secret set TAURI_SIGNING_PRIVATE_KEY < ~/.tauri/hoplet.key
gh secret set TAURI_SIGNING_PRIVATE_KEY_PASSWORD < ~/.tauri/hoplet.key.password
```

Keep an offline backup of both files. If the key is lost, or the public key is changed, installed copies cannot update again and people have to reinstall by hand. Local builds don't need the key.

## Cutting a release

1. Bump the version in `Cargo.toml` (`[workspace.package]`), `apps/desktop/src-tauri/tauri.conf.json`, and `SOURCE_VERSION` in `docs/lib/downloads.ts` (re-exported by `docs/lib/site.ts`).
2. Move entries from `[Unreleased]` to a dated version heading in `CHANGELOG.md`.
3. Run `.github/workflows/release.yml` manually (`workflow_dispatch`) to build every server, CLI, and Desktop asset and create a draft release. Inspect the draft assets and `SHA256SUMS`.
4. Push a matching `v<version>` tag (for example `v0.0.1`) to publish the release.

Pull requests that touch release files run the workflow without publishing. macOS builds use ad-hoc signing unless Apple signing secrets are configured in GitHub repository settings; Windows builds are unsigned.

## Reporting security issues

Do not open a public issue for vulnerabilities. See [SECURITY.md](SECURITY.md).
