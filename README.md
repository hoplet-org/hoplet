<div align="center">

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/public/brand/hoplet-lockup-inverse.png">
  <img src="docs/public/brand/hoplet-lockup.png" alt="Hoplet" width="280">
</picture>

<h3>Deploy to your own server, light and fast</h3>

Push to Git or run `hoplet up`. Hoplet builds your app, sets up HTTPS and keeps it running.<br>
Hoplet itself starts at [about 17 MB of memory](docs/performance-optimization-2026-11-24.md), so the rest of your server is for your apps.

[![Latest version](https://img.shields.io/github/v/release/hoplet-org/hoplet?include_prereleases&style=flat-square&label=version&labelColor=0a0a0a&color=525252)](https://github.com/hoplet-org/hoplet/releases)
[![CI](https://img.shields.io/github/actions/workflow/status/hoplet-org/hoplet/ci.yml?branch=main&style=flat-square&label=checks&labelColor=0a0a0a)](https://github.com/hoplet-org/hoplet/actions/workflows/ci.yml)
[![Apache 2.0 license](https://img.shields.io/badge/license-Apache_2.0-525252?style=flat-square&labelColor=0a0a0a)](LICENSE)

[**Install**](#install) &nbsp;·&nbsp; [**Quickstart**](docs/content/docs/quickstart.mdx) &nbsp;·&nbsp; [**Docs**](https://hoplet.sauravcodes.in/docs/) &nbsp;·&nbsp; [**Discussions**](https://github.com/hoplet-org/hoplet/discussions) &nbsp;·&nbsp; [**Contribute**](CONTRIBUTING.md)

<br>

<img src="docs/public/product/dashboard.webp" alt="Hoplet dashboard with five running apps, server CPU, memory and disk use, and usage charts. Sample data." width="900">

</div>

<br>

## One command from folder to live app

```sh
cd my-app
hoplet up
```

You don't need a Dockerfile for most projects. You can also deploy from a Git repository, a container image, a Compose file or a compiled binary.

## What you get

- **Safe deploys.** Hoplet checks that a new version responds before sending it traffic. If the check fails, visitors stay on the old one.
- **Domains and HTTPS.** Point a domain at your server and Hoplet gets the certificate. [Tailscale and LAN](docs/content/docs/platform/domains-and-networking.mdx) work too.
- **Databases with backups.** Run PostgreSQL, MySQL, MariaDB, Redis or MongoDB. [Schedule backups](docs/content/docs/platform/databases-and-backups.mdx) and keep encrypted copies in S3-compatible storage.
- **Previews.** [Share a link](docs/content/docs/platform/previews-and-sleep.mdx) to a branch or a local build before you merge it.
- **Sleeping apps.** Let staging sleep when nobody's using it. The next visit wakes it up.
- **Crash alerts.** Hear about it in Slack or Discord, then [see what caused the crash](docs/content/docs/platform/monitoring-and-alerts.mdx).
- **Team access.** Give people roles, use two-factor sign-in, and check the audit log to see who changed what.
- **Docker or Podman.** Use the engine you prefer. Podman runs without root.

Every feature is free, and [if you uninstall Hoplet, your running apps keep going](docs/content/docs/operations/upgrade-and-uninstall.mdx#uninstall-the-server).

<table>
<tr>
<td width="50%"><img src="docs/public/product/catalog.webp" alt="Hoplet app catalog with Uptime Kuma, Grafana, n8n and other apps"></td>
<td width="50%"><img src="docs/public/product/overview.webp" alt="Hoplet overview showing that an app failed because it ran out of memory"></td>
</tr>
<tr>
<td align="center"><b>Start from 33 ready-made apps</b><br><a href="docs/content/docs/platform/catalog.mdx">Browse the catalog</a></td>
<td align="center"><b>See why an app stopped</b><br><a href="docs/content/docs/operations/troubleshooting.mdx">Fix a crashing app</a></td>
</tr>
</table>

## Use it your way

- **In the browser.** The dashboard is built in.
- **On your desktop.** [Hoplet Desktop](docs/content/docs/desktop.mdx) manages several servers from one window on macOS, Windows and Linux.
- **In your terminal.** The [`hoplet` command](docs/content/docs/cli/index.mdx) deploys, reads logs, rolls back and more.
- **With an AI assistant.** Connect [ChatGPT, Gemini, Claude](docs/content/docs/mcp/remote.mdx) or a [local coding agent](docs/content/docs/mcp/client-setup.mdx), and choose [which changes need your approval](docs/content/docs/mcp/security-and-guardrails.mdx).

## Keep your setup in Git

Describe a project in one file. This one connects a web app to PostgreSQL and keeps seven daily backups:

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

`hoplet plan` shows what would change. `hoplet apply` makes the change. [Read about `hoplet.toml`](docs/content/docs/platform/hoplet-toml.mdx).

## Install

> [!NOTE]
> Hoplet is in early testing. These commands install the test version `0.0.1-pre.1`, so don't rely on it for anything important yet.

**On your server.** You need Linux with systemd on `x86_64` or ARM64: Debian 12+, Ubuntu 24.04+, Fedora 40+ or RHEL 9+.

```sh
curl -fsSL https://github.com/hoplet-org/hoplet/releases/download/v0.0.1-pre.1/install.sh | sudo bash -s -- --version 0.0.1-pre.1
```

The installer prints an address and a setup token. Open the address within 30 minutes and enter the token to create your account.

**On your computer.** Install the `hoplet` command. It doesn't need root.

```sh
# macOS and Linux
curl -fsSL https://github.com/hoplet-org/hoplet/releases/download/v0.0.1-pre.1/install-cli.sh | sh -s -- --version 0.0.1-pre.1
```

```powershell
# Windows (PowerShell)
$env:HOPLET_VERSION="0.0.1-pre.1"; irm https://github.com/hoplet-org/hoplet/releases/download/v0.0.1-pre.1/install-cli.ps1 | iex
```

**Prefer an app?** Download Hoplet Desktop from the [release page](https://github.com/hoplet-org/hoplet/releases/tag/v0.0.1-pre.1), then follow the [first-launch steps](docs/content/docs/desktop.mdx).

Next, [deploy your first app](docs/content/docs/quickstart.mdx). Stuck? See [installation options](docs/content/docs/installation.mdx) or [troubleshooting](docs/content/docs/operations/troubleshooting.mdx).

## Contribute

Found a bug or have an idea? [Open an issue](https://github.com/hoplet-org/hoplet/issues/new/choose), or read the [contributing guide](CONTRIBUTING.md) to send a fix. Please [report security problems privately](SECURITY.md).

Hoplet sends anonymous usage counts to help improve it. [See what's sent and how to turn it off](docs/content/docs/operations/telemetry.mdx).

## License

[Apache License 2.0](LICENSE). Copyright 2026 Saurav K.
