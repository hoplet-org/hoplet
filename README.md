<h1 align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/public/brand/hoplet-lockup-inverse.png">
    <img src="docs/public/brand/hoplet-lockup.png" alt="Hoplet" width="260">
  </picture>
</h1>

<p align="center">
  Deploy apps and manage databases on your own Linux servers.<br>
  Hoplet runs containers with Docker or Podman and handles domains and HTTPS with Caddy.
</p>

<p align="center">
  <a href="#install-hoplet"><strong>Install Hoplet</strong></a> ·
  <a href="docs/content/docs/quickstart.mdx">Deploy your first app</a> ·
  <a href="https://hoplet.sauravcodes.in">Website</a> ·
  <a href="https://github.com/hoplet-org/hoplet/discussions">Discussions</a>
</p>

![Hoplet dashboard showing running apps, their domains, and server resource usage](docs/public/product/dashboard.webp)

## From code to a running app

Start with a Git repository, a container image, or a Compose file. If your code is still on your laptop, run [`hoplet up`](docs/content/docs/platform/local-deploys.mdx) from the project folder. You can also pick a ready-made app from the [catalog](docs/content/docs/platform/catalog.mdx).

| What you want to do | Where to start |
| --- | --- |
| Give an app a public URL | [Connect a domain and configure HTTPS](docs/content/docs/platform/domains-and-networking.mdx) |
| Keep a database private | [Create a database and schedule backups](docs/content/docs/platform/databases-and-backups.mdx) |
| Try a change before merging | [Create a temporary preview](docs/content/docs/platform/previews-and-sleep.mdx) |
| Find out why an app stopped | [Check logs, resource usage, and alerts](docs/content/docs/platform/monitoring-and-alerts.mdx) |
| Move to another server | [Export and restore a server snapshot](docs/content/docs/operations/snapshots.mdx) |

Use the built-in dashboard for one server or [Hoplet Desktop](apps/desktop) to switch between servers. For automation, use the [CLI](docs/content/docs/cli/index.mdx) or connect an AI assistant via [remote MCP](docs/content/docs/mcp/remote.mdx) (ChatGPT, Gemini, Claude) or [local `hoplet mcp`](docs/content/docs/mcp/client-setup.mdx).

## Install Hoplet

**Server** (`x86_64` or ARM64 Linux with systemd, Debian 12+, Ubuntu 24.04+, Fedora 40+ or RHEL 9+):

```sh
curl -fsSL https://github.com/hoplet-org/hoplet/releases/latest/download/install.sh | sudo bash
```

**CLI** (macOS, Linux, or Windows; no root needed):

```sh
# macOS and Linux
curl -fsSL https://github.com/hoplet-org/hoplet/releases/latest/download/install-cli.sh | sh
```

```powershell
# Windows (PowerShell)
irm https://github.com/hoplet-org/hoplet/releases/latest/download/install-cli.ps1 | iex
```

**Hoplet Desktop** installers for macOS, Windows, and Linux are on the [download page](https://hoplet.sauravcodes.in/download/#desktop) (see [first-launch steps](docs/content/docs/desktop.mdx)).

Until version 0.0.1 is out, these links return "404 Not Found". To try a test version, copy the commands from its notes on the [Releases page](https://github.com/hoplet-org/hoplet/releases), or [build and install from source](docs/content/docs/installation.mdx#build-and-install-from-source).

**Claim your server within 30 minutes.** Open the address the installer prints and enter the one-time setup token to create your owner account. For a headless install, run `hoplet setup <url>` with the CLI.

For local-only access, open an SSH tunnel from your laptop with `ssh -L 7460:127.0.0.1:7460 you@your-server` and use `http://127.0.0.1:7460`.

[Installation options](docs/content/docs/installation.mdx) · [Desktop install](docs/content/docs/desktop.mdx) · [First deployment](docs/content/docs/quickstart.mdx) · [Troubleshooting](docs/content/docs/operations/troubleshooting.mdx)

## Review changes in Git

An optional [`hoplet.toml`](docs/content/docs/platform/hoplet-toml.mdx) file keeps services, databases, and resource limits together. For example, this project connects a web app to PostgreSQL and keeps seven daily backups.

```toml
version = 2

[project]
name = "shop"

[services.web]
source = "./apps/web"

[services.web.env]
DATABASE_URL = "${databases.db.url}"

[databases.db]
engine = "postgres"
version = "16"
backups = { schedule = "daily", keep = 7 }
```

Run `hoplet plan` to review the changes, then `hoplet apply` to make them. You can also [require human approval for MCP plans](docs/content/docs/mcp/security-and-guardrails.mdx).

## Contributing

See the [development guide](CONTRIBUTING.md) for local setup and tests, or read the [architecture overview](docs/content/docs/architecture.mdx). [Report a bug](https://github.com/hoplet-org/hoplet/issues/new/choose) or [report a vulnerability privately](SECURITY.md).

Hoplet is open source under the [Apache License 2.0](LICENSE). Copyright 2026 Saurav K.
