# Release pipeline, installers, download page and MCP buttons

## Goal
A person on any OS gets Hoplet running from the website: one command for a server, one command or a
download for a laptop, one click to add Hoplet to an AI client. Pushing a `v*` tag builds everything.

## Non-goals
Publishing the first release, buying signing certificates, desktop auto-update, Homebrew/winget/apt
repositories, running `hoplet-server` on macOS or Windows (it needs Linux and systemd).

## Failure even if it works
- `releases/latest` points at a release with missing files (today two workflows race to create it).
- The site offers a download that 404s, or claims a binary is signed when it is not.
- An install link contains a token. Install links never carry credentials.
- An installer runs an unverified download or half-runs when the connection drops.

## Release assets (exact names; site, installers and workflow all rely on them)
| Part | Assets |
| --- | --- |
| Server | `hoplet-<ver>-x86_64-linux.tar.gz`, `hoplet-<ver>-aarch64-linux.tar.gz`, each with `.sha256` |
| CLI | `hoplet-cli-linux-x64.tar.gz`, `hoplet-cli-linux-arm64.tar.gz`, `hoplet-cli-macos-x64.tar.gz`, `hoplet-cli-macos-arm64.tar.gz`, `hoplet-cli-windows-x64.zip`, `hoplet-cli-windows-arm64.zip` (binary at archive root: `hoplet` / `hoplet.exe`, plus `LICENSE`) |
| Desktop | `hoplet-desktop-macos-arm64.dmg`, `hoplet-desktop-macos-x64.dmg`, `hoplet-desktop-windows-x64-setup.exe`, `hoplet-desktop-windows-arm64-setup.exe`, `hoplet-desktop-linux-{x64,arm64}.{AppImage,deb,rpm}` |
| Scripts | `install.sh`, `install-cli.sh`, `install-cli.ps1`, `SHA256SUMS` (covers every other asset) |

CLI and desktop names carry no version, so
`https://github.com/hoplet-org/hoplet/releases/latest/download/<name>` is a permanent link.

## Workflow
One `.github/workflows/release.yml` replaces `release-server.yml` and `release-desktop.yml`:
`verify` (tag = Cargo.toml = tauri.conf.json version) → `server`, `cli`, `desktop` matrices on native
runners → `publish`, the only job with `contents: write`, which checks that every asset in the table
exists, writes `SHA256SUMS`, attests, and creates the release in one step. Tag push publishes;
manual run makes a draft; a pull request touching release files builds without publishing.
macOS is ad-hoc signed unless Apple secrets exist; Windows is unsigned.

## Commands
- Server: `curl -fsSL https://github.com/hoplet-org/hoplet/releases/latest/download/install.sh | sudo bash`
- CLI, macOS/Linux: `curl -fsSL https://github.com/hoplet-org/hoplet/releases/latest/download/install-cli.sh | sh`
- CLI, Windows: `irm https://github.com/hoplet-org/hoplet/releases/latest/download/install-cli.ps1 | iex`

CLI installers need no root, verify against `SHA256SUMS`, install to `~/.local/bin`
(`%LOCALAPPDATA%\Programs\Hoplet` on Windows), honour `HOPLET_VERSION` and `HOPLET_INSTALL_DIR`.

## Before the first release
The page asks GitHub for the latest release in the browser. 404 means none yet: it says so and shows
the source build. Any other failure (rate limit, offline) keeps the permanent links. No flag to flip.

## MCP install links
`packages/ui/src/lib/mcp-install.ts` builds them; `docs/lib/mcp-install.ts` is an identical copy
checked by `validate-docs`. `McpTarget` is remote `{ url }` or local `{ command, args }`.
- Cursor `cursor://anysphere.cursor-deeplink/mcp/install?name=hoplet&config=<encodeURIComponent(base64(JSON))>`
- VS Code `vscode:mcp/install?<encodeURIComponent(JSON with name, type)>` (`vscode-insiders:` too)
- LM Studio `lmstudio://add_mcp?name=hoplet&config=<encodeURIComponent(base64(JSON))>`
- Claude (remote only) `https://claude.ai/customize/connectors?modal=add-custom-connector&connectorName=Hoplet&connectorUrl=<enc>`
- Claude Code, Codex, Gemini CLI: copyable command. ChatGPT, Gemini: written steps, they have no link.

Shown on `/download/`, in the MCP docs, and in web and desktop Connections with the server's real URL.
