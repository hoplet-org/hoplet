## Summary

<!-- Briefly describe what this PR changes and why. -->

## Linked Issue

<!-- e.g. Closes #123 -->

## Verification Checklist

Run the checks relevant to the areas you changed (see `AGENTS.md`):

- [ ] `cargo test`
- [ ] `pnpm build:web && pnpm lint:web`
- [ ] `pnpm build:desktop`
- [ ] `cargo test -p hoplet-desktop`
- [ ] `pnpm validate:docs`
- [ ] If routes or MCP tools changed: ran `node docs/scripts/sync-api-reference.mjs` / `node docs/scripts/sync-mcp-reference.mjs`
- [ ] If shell scripts changed: `for script in packaging/install.sh scripts/*.sh; do bash -n "$script" || exit 1; done`
