# Developing Hoplet

How to build, run and test Hoplet from source. To propose a change, start with the [contributing guide](../CONTRIBUTING.md).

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

[AGENTS.md](../AGENTS.md) documents the key invariants (single client transport,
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
