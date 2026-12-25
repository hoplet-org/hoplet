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
