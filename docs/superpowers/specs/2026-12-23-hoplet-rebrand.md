# Hoplet rebrand

## Goal
Rig becomes **Hoplet**: new name, grasshopper logo, one black/white/grey look across the website, dashboard and desktop app. Low memory use is the lead reason to choose it.

## Decisions
- Name: `Hoplet` in prose and UI, `hoplet` for the CLI command.
- Logo: original low, segmented grasshopper drawn in profile. Full mark for headers, compact mark for favicon and app icon.
- Color: black, white, neutral greys. Red for failures, amber for warnings. No brand accent, no accent picker. Healthy state is plain text. Dark is the website default; the apps keep light and dark.
- Type: Schibsted Grotesk everywhere, JetBrains Mono for code.
- Website: opens on the server-memory plot, drawn to scale. No competitor numbers until all three are measured on identical servers. No license wording; it is undecided.
- Existing servers must keep working. At least one live server holds real data.

## Rename rules
Change what people read or type:

| Old | New |
|---|---|
| `Rig`, `Rig Desktop`, `Rig's` (product name) | `Hoplet`, `Hoplet Desktop`, `Hoplet's` |
| `rig up`, `rig deploy`, any `rig <command>` | `hoplet up`, `hoplet deploy`, ... |
| `rig.toml` | `hoplet.toml` |
| `.rigignore` | `.hopletignore` |
| `RIG_TOKEN`, `RIG_URL`, `RIG_CONTEXT`, `RIG_CONFIG`, `RIG_INSECURE`, `RIG_SNAPSHOT_PASSPHRASE` | `HOPLET_...` |
| MCP tools `rig_read_config`, `rig_plan_config`, `rig_apply_config`, `rig_check_drift` | `hoplet_...` |
| `rig.example.com` | `hoplet.example.com` |

Old names stay accepted: `rig.toml`, `.rigignore`, `RIG_*`, `~/.config/rig`, old MCP tool names.

Never change (stored data, wire protocol or internal code):
- Crate, package and import names: `rig-api`, `rig-cli`, `rig-server`, `rig-web`, `rig-desktop`, `@rig/ui`, `rig_api::`, paths under `crates/rig-*`.
- Code identifiers: `RigLink`, `rig_toml`, `LocalRigTomlState`, `rig_version`, JSON fields, CSS classes, test ids.
- Server install layout: `rig-server`, `rig.service`, `rig.env`, `/etc/rig`, `/var/lib/rig`, `rig.db`, the `rig` system user, server-side `RIG_*` settings (`RIG_MODE`, `RIG_LISTEN`, `RIG_PUBLIC_URL`, ...). This moves in a later step tested on a VM.
- Labels and names on containers, networks, volumes, images: `rig.managed`, `rig.app`, `rig-app-*`, `rig-caddy`, `rig-db-*`.
- Headers `x-rig-*`, cookie `rig_session`, token prefix `rig_`, `/__rig/wake/`, `rig://` events and links, localStorage and keychain keys, `sh.rig.desktop`.
- Encryption strings and file magic: `rig-hmac-subkey-v1:`, `RIGBK1`, `RIGSNAP1`, `.rig-snapshot.tar.zst`.
- `.rig/` project state folder.
- SQL migrations (checksummed), lockfiles, repository URLs, dated audits and specs.

## Out of scope
License choice, trademark search, domain purchase, GitHub repository rename, publishing.
