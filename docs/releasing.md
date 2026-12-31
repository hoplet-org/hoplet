# Releasing Hoplet

For maintainers.

## Cutting a release

1. Bump the version in `Cargo.toml` (`[workspace.package]`), the `hoplet-*` dependencies in `crates/*/Cargo.toml`, every `package.json`, `apps/web/openapi.json`, `apps/desktop/src-tauri/tauri.conf.json`, and `SOURCE_VERSION` in `docs/lib/downloads.ts` (re-exported by `docs/lib/site.ts`).
2. Move entries from `[Unreleased]` to a dated version heading in `CHANGELOG.md`, and update the version in the install commands in `README.md`.
3. Run `.github/workflows/release.yml` manually (`workflow_dispatch`) to build every server, CLI, and Desktop asset and create a draft release. Inspect the draft assets and `SHA256SUMS`.
4. Push a matching `v<version>` tag (for example `v0.0.1`) to publish the release.

Test versions such as `0.0.1-pre.1` are published as GitHub pre-releases. GitHub's `releases/latest` links and in-app updates skip those, so their release notes link to the exact version.

Pull requests that touch release files run the workflow without publishing. macOS builds use ad-hoc signing unless Apple signing secrets are configured in GitHub repository settings; Windows builds are unsigned.

## Desktop update signing key

Installed copies of Hoplet Desktop only accept updates signed by one key. Its public half is `plugins.updater.pubkey` in `apps/desktop/src-tauri/tauri.conf.json`. The release workflow reads the private half from two GitHub Actions secrets and refuses to run without them:

```sh
gh secret set TAURI_SIGNING_PRIVATE_KEY < ~/.tauri/hoplet.key
gh secret set TAURI_SIGNING_PRIVATE_KEY_PASSWORD < ~/.tauri/hoplet.key.password
```

Keep an offline backup of both files. If the key is lost, or the public key is changed, installed copies cannot update again and people have to reinstall by hand. Local builds don't need the key.

## Installation and recovery gate

The release workflow requires three disposable Ubuntu 24.04 x86_64 hosted VMs before publication. Use the release PR checks to exercise this gate. Never run the destructive drill on a persistent server. The two fresh candidate installs measure through HTTP readiness with the Caddy image present or absent. Docker is already installed. Bundle download and extraction are outside the timers.

The upgrade job verifies the pinned pre.1 bundle, seeds an owner, project, domain, nginx app and managed PostgreSQL backup, then follows the same-host recovery procedure in the upgrade guide. It injects download errors, a full private binary filesystem and a changed SQLite migration checksum. It checks that the old session survives recovery and upgrade and that a deleted row returns after restoring the backup. An independent HTTP loop samples the domain and setup status throughout. Sampling cannot rule out gaps between requests. Candidate startup timings use cold and warm Linux page caches. Timings are diagnostic only.

On failure, inspect the last phase in Actions. Keep installer logs, journals, cookies and recovery archives private to the disposable guest. No release credentials are required.
