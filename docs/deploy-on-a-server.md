# Running Hoplet on a server

This puts Hoplet on a fresh Linux VM (any cloud, or a box at home) and deploys a
first app. It takes about five minutes.

## What you need

- A 64-bit x86 (`x86_64`) or ARM64 (`aarch64`) VM running Debian 12+, Ubuntu 24.04+ or Fedora 40+ / RHEL 9+,
  with 1 GB of memory or more and 10 GB of free disk.
- Root access (`sudo`).
- Ports **80** and **443** open in the provider's firewall. Nothing else
  needs to be exposed: Hoplet itself listens on `127.0.0.1:7460` and is reached
  through its proxy.
- Optional: a domain whose DNS you control, for HTTPS.

## 1. Install on your server

Run the interactive installer from `https://github.com/hoplet-org/hoplet/releases/latest/download/install.sh` (it downloads and verifies the matching release bundle from GitHub Releases):

```sh
curl -fsSL https://github.com/hoplet-org/hoplet/releases/latest/download/install.sh | sudo bash
```

Or pass flags directly (for scripted installs or to skip prompts):

```sh
curl -fsSL https://github.com/hoplet-org/hoplet/releases/latest/download/install.sh \
  | sudo bash -s -- --podman --domain hoplet.example.com --tls auto --access public
```

Until version 0.0.1 is out, these links return "404 Not Found". To try a test version, copy the commands from its notes on the [Releases page](https://github.com/hoplet-org/hoplet/releases). Or build from source. Build a bundle from source and copy the tarball to your server:

### Build a bundle from source

```sh
git clone https://github.com/hoplet-org/hoplet.git
cd hoplet
scripts/package.sh
# -> dist/hoplet-0.0.1-pre.1-x86_64-linux.tar.gz and dist/install.sh
scp dist/hoplet-0.0.1-pre.1-x86_64-linux.tar.gz dist/hoplet-0.0.1-pre.1-x86_64-linux.tar.gz.sha256 you@your-vm:
ssh you@your-vm
sha256sum -c hoplet-0.0.1-pre.1-x86_64-linux.tar.gz.sha256 &&
  tar xzf hoplet-0.0.1-pre.1-x86_64-linux.tar.gz &&
  cd hoplet-0.0.1-pre.1-x86_64-linux &&
  sudo ./install.sh
```

The interactive wizard clears the terminal and walks you through:

- **Container engine:** rootless Podman (4.9+) or Docker. Missing packages are installed from your distro automatically, existing Docker installs are detected and pre-selected, older installed Podman (`< 4.9`) is upgraded when your distro ships `4.9+`, and unavailable options stay visible with clear guidance (e.g. `[upgrade needed]` on Debian 12's Podman 4.3).
- **Mode:** Full (API + web dashboard) or Headless (API only, managed from Hoplet Desktop or `hoplet` CLI).
- **Dashboard address & HTTPS:** configure HTTPS right during installation so your initial password never crosses the network unencrypted:
  - **Custom domain + Let's Encrypt (`--domain hoplet.example.com --tls auto`)** with live DNS verification and retry;
  - **Tailscale HTTPS (`--tls tailscale`)** when Tailscale is installed and connected (shown as `[not installed]` or `[not connected]` otherwise);
  - **Self-signed HTTPS (`--tls internal`)** on your server IP or LAN hostname; or
  - **Plain HTTP (`--tls off`)** with an SSH tunnel tip.
- **Dashboard access scope:** Public, LAN only, Tailscale only, or Local only (`--access public|lan|tailscale|local`).

### Installer flags

All choices can also be passed on the command line (or via `HOPLET_*` environment variables). Partial flags skip those prompts in the wizard; pass `-y` / `--yes` (or run without a TTY) for fully unattended installs.

| Flag | Env var | Description |
| --- | --- | --- |
| `--podman` / `--docker` | `HOPLET_ENGINE` | Select rootless Podman or Docker |
| `--engine <podman\|docker>` | `HOPLET_ENGINE` | Explicit container engine |
| `--domain <host>` | `HOPLET_DOMAIN` | Dashboard domain or IP |
| `--tls <auto\|internal\|tailscale\|off>` | `HOPLET_TLS` | Dashboard HTTPS mode |
| `--access <public\|lan\|tailscale\|local>` | `HOPLET_ACCESS` | Who may reach the API/dashboard (`local` = loopback only, no Caddy route) |
| `--mode <full\|headless>` / `--headless` | `HOPLET_MODE` | Install mode: `full` (API + dashboard) or `headless` (API only) |
| `-y`, `--yes`, `--non-interactive` | `HOPLET_YES=1` | Skip interactive prompts and use flags/defaults |
| `--version <ver>` | `HOPLET_VERSION` | Pin GitHub Release version (default: latest) |
| `--repo <owner/repo>` | `HOPLET_REPO` | Override GitHub Releases repository |
| `--uninstall` | — | Stop and remove Hoplet while keeping running apps, databases, `hoplet-caddy`, `/var/lib/hoplet`, and `/etc/hoplet` online |

Running `install.sh` again on an existing server upgrades in place with zero workload downtime after staging the new binaries, pre-pulling any proxy image update, gracefully stopping `hoplet.service` (checkpointing the SQLite WAL), and backing up `/var/lib/hoplet/hoplet.db` to `/var/lib/hoplet/hoplet.db.pre-upgrade-<time>`.

## 2. Create the owner account

For `--mode full` installs, open the printed address (`https://hoplet.example.com` or `https://<vm-ip>`), paste the one-time setup token (valid 30 minutes), and choose an email and password.

For `--mode headless` or `--access local` installs (or to initialize from your terminal), run `hoplet setup` (which automatically prompts to pin self-signed `--tls internal` certificates, or accepts `--tls-pin <sha256>`):

```sh
hoplet setup https://hoplet.example.com
```

Lost the token or it expired?

```sh
sudo -u hoplet hoplet-server --data-dir /var/lib/hoplet setup-token
```

## 3. Change dashboard domain or HTTPS later

If you skipped HTTPS during installation (or want to change domains later):

1. Add a DNS **A** record such as `hoplet.example.com` pointing at the VM.
2. In the dashboard, open **Settings → Network → Dashboard address**, enter
   the name, keep HTTPS on **Automatic** and save.

Caddy fetches a Let's Encrypt certificate and the browser moves to
`https://hoplet.example.com`. Sessions are then marked secure. Locked yourself
out (bad DNS, typo)?

```sh
sudo -u hoplet hoplet-server --data-dir /var/lib/hoplet dashboard-domain --clear
```

It takes effect within a minute, or at once after `sudo systemctl restart hoplet`.

No public domain? Pick **Tailscale** (on a VM in your tailnet) or
**Private CA** instead.

## 4. Deploy an app

1. **Projects → New project**, then **Create service → App**.
2. Choose a source:
   - **Docker image**, e.g. `nginx:alpine` on port 80; or
   - **Git URL**, e.g. a public repo with a Dockerfile. Without a Dockerfile Hoplet
     builds it with Railpack, which it downloads (pinned and checksum-checked)
     on first use.
3. Press **Deploy** and watch the build log.
4. On the app's **Domains** tab, add `app.example.com` (another A record to
   the VM). It gets its own certificate.

No domain for the app? Add one with a **Port** (for example 8081) and open
`http://<vm-ip>:8081`, after opening that port in the firewall.

## 5. Customize branding and workspace preferences

- **Organization branding (`Settings → General`, Admin/Owner):** Rename your organization, upload a custom logo or link to a hosted image, and optionally display an environment badge (such as `Production` or `Homelab`) in the sidebar. The organization name and logo also brand the sign-in screen, browser tab title, and favicon.
- **Profile & avatar (`Account` in the user menu):** Update your display name and set your account avatar using built-in presets, an uploaded image, or an image link.
- **Appearance & operator ergonomics (`Account`):** Toggle light/dark/system theme, compact vs. default UI density, rounded/sharp/pill corner style, classic/floating/inset sidebar with hover-peek, default landing route, timestamp style/timezone/clock format, log & terminal font size and line wrapping, and pin frequently used projects directly to the sidebar.

## 6. Full server snapshots & cross-server migration

Hoplet can export a portable full-server snapshot containing organization branding & media, projects, apps, env vars/secrets, webhook secrets, persistent volume specs, domains, alert channels, live database dumps, and (optionally) the connected GitHub App.

### Via CLI (`hoplet snapshot`)

```sh
# Download an encrypted full-server snapshot (Argon2id + XChaCha20-Poly1305)
hoplet snapshot download --passphrase "$HOPLET_SNAPSHOT_PASSPHRASE"

# Dry-run inspect a snapshot against another Hoplet server context without modifying anything
hoplet snapshot inspect ./my-org-snapshot-20261125-120000.hoplet-snapshot.enc \
  --node staging --passphrase "$HOPLET_SNAPSHOT_PASSPHRASE"

# Restore onto any target Hoplet server (merge safely by default, or --mode replace)
hoplet snapshot restore ./my-org-snapshot-20261125-120000.hoplet-snapshot.enc \
  --node staging --mode merge --passphrase "$HOPLET_SNAPSHOT_PASSPHRASE"
```

- **Cross-server portability:** Secrets are decrypted on export (protected by your optional passphrase) and automatically re-encrypted under the target server's own `master.key` on restore.
- **Target account safety:** Target server users, memberships, active sessions, and paired Hoplet Desktop device tokens are always preserved during both `merge` and `replace` restores.
- **Hoplet Desktop & periodic reminders:** Open **Settings → Backup** in Hoplet Desktop to download snapshots directly to disk, enable per-server periodic backup reminders (daily, weekly, biweekly, monthly, or custom interval with 24-hour snooze and native OS notifications), and restore snapshots onto any paired server with a dry-run conflict preview.
- **AI agents (MCP):** `hoplet mcp` exposes `export_server_snapshot`, `inspect_server_snapshot`, `get_snapshot_restore_status`, and `restore_server_snapshot` (all accepting a `node` parameter to target a server).

## Day to day

| What | How |
| --- | --- |
| Logs | `journalctl -u hoplet -f` and `docker logs hoplet-caddy` (or `sudo -u hoplet XDG_RUNTIME_DIR=/run/user/$(id -u hoplet) podman logs hoplet-caddy` on Podman) |
| Restart | `sudo systemctl restart hoplet` |
| Settings | `/etc/hoplet/hoplet.env`, then restart |
| Back up (portable snapshot) | `hoplet snapshot download --passphrase ...` or Hoplet Desktop **Settings → Backup** |
| Back up (raw data dir) | `/var/lib/hoplet`; keep `master.key` safe, it decrypts your secrets |
| CLI | `hoplet login https://hoplet.example.com --email you@example.com` (interactive password + 2FA), `hoplet login https://hoplet.example.com --pair <CODE>`, or `hoplet login https://hoplet.example.com` with a token from **Access tokens** in the user menu (use `--tls-pin` or interactive TOFU for `--tls internal` servers) |
| Network settings (CLI) | `hoplet network`, `hoplet network access <public\|lan\|tailscale\|local>`, `hoplet network domain <host> --tls auto` |
| Password reset | `sudo -u hoplet hoplet-server --data-dir /var/lib/hoplet reset-password you@example.com` (generates a 7-day temporary password requiring change on next sign-in via browser, Hoplet Desktop, or `hoplet login`, revokes all sessions and API tokens, and clears login rate limits) |
| Two-factor reset | `sudo -u hoplet hoplet-server --data-dir /var/lib/hoplet reset2fa you@example.com` (disables TOTP, removes recovery codes, and signs out all active sessions) |
| Clear dashboard domain | `sudo -u hoplet hoplet-server --data-dir /var/lib/hoplet dashboard-domain --clear` (applied within 60s, or immediately on restart) |
| Reset dashboard access | `sudo -u hoplet hoplet-server --data-dir /var/lib/hoplet dashboard-access public` (applied within 60s, or immediately on restart) |
| Uninstall | `sudo ./install.sh --uninstall` (detaches the dashboard route and removes `hoplet.service` and binaries while leaving running apps, databases, `hoplet-caddy`, and `/var/lib/hoplet` untouched) |

## Security notes

- Hoplet's own port (7460) only listens on localhost. Caddy is the only public
  entry point.
- On Podman, `hoplet` runs its own rootless Podman instance in a private
  subordinate UID/GID range, with no root-equivalent group membership.
- On Docker, the `hoplet` user belongs to the `docker` group, which is equivalent
  to root on that machine. Treat dashboard owner and admin accounts
  accordingly. Apps never get the engine socket.
- Managed app and database containers run with `no-new-privileges`, `NET_RAW`
  dropped, and a default 512 PID ceiling (`pids_limit`). Local container bridge
  subnets (`docker*`, `br-*`, `podman*`, `cni*`) are automatically excluded from
  LAN and Tailscale access checks.
- Database backups written to `/var/lib/hoplet/backups/` are encrypted at rest with
  chunked XChaCha20-Poly1305 using `master.key` and decrypted on the fly during
  download or restore. Off-site copies (`hoplet storage connect`) are encrypted
  with a separate recovery key. Keep that key somewhere other than the server.
- The installer mounts `/run/tailscale` into `hoplet-caddy` only when Tailscale
  TLS or Tailscale access mode is selected.
- The systemd unit runs Hoplet without capabilities, with a read-only system
  and `/var/lib/hoplet` as the only writable path.
