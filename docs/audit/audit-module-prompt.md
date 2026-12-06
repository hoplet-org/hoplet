Audit **Assigned Module: `<MXX>`** (e.g., `M02`–`M14`; `M01` is already complete) of the Rig platform end-to-end—including live runtime testing against running `rig-server`, Web, Desktop, CLI, and MCP sessions as applicable—for usability, user experience, ease of use, UI layout issues (such as confusing layouts or excessive empty space), and all usage types and edge cases. This is a single-agent, **audit-and-report-only** task scoped strictly to the assigned module; do not modify project source code and do not audit other modules.

Working directory: `/home/xlr8/code/rig`
Audit output directory: `/home/xlr8/code/rig/docs/audit`
Integrity mode: development

Reference material:
- Module definitions, key files, surface matrix, E2E journeys & 6-dimension rubric (refer here for `<MXX>` details): `/home/xlr8/code/rig/docs/audit/platform-audit-modules.md`
- Completed `M01` reference report (format, rigor & screenshot benchmark): `/home/xlr8/code/rig/docs/audit/audit-m01-install-setup-access.md`
- Platform invariants, UI/layout rules & verification commands: `/home/xlr8/code/rig/AGENTS.md`
- Desktop architecture & boundaries: `/home/xlr8/code/rig/apps/desktop/AGENTS.md`
- Product specification: `/home/xlr8/code/rig/PRODUCT.md`

## Requirements

### R1. End-to-End Audit of Assigned Module (`<MXX>`)
Look up `<MXX>` in `docs/audit/platform-audit-modules.md` and read every file listed for `<MXX>` (plus related migrations and tests). Trace every listed E2E user journey step-by-step across every surface marked active (`Yes`, `Partial`, or `Catalog`) for `<MXX>`—Server/API, Client/Config, CLI, MCP, Web Dashboard, and Rig Desktop—using the 6-dimension Standard Audit Rubric. For any blank or `Partial` surface cell in the matrix, explicitly assess whether the absence is an intentional scope boundary or an accidental parity gap.

### R2. Live Runtime & Automated Verification
Run module-relevant tests and applicable workspace checks from `AGENTS.md`, then spin up an ephemeral live `rig-server` (isolated temp data directory and dedicated port) along with active CLI, MCP, Web, and Desktop sessions to exercise `<MXX>`'s E2E journeys at runtime. Inspect rendered UI layouts live (including desktop `1440×900` Light/Dark and mobile `375×812` where Web applies), capture screenshots under `docs/audit/m<XX>-shots/`, and cleanly shut down all spawned processes and temporary directories when finished.

### R3. Usability, UI Layout & Edge-Case Analysis
Evaluate ease of use, confusing workflows or layouts, excessive empty space, orphan grid cells, scope-tier boundaries (Desktop vs. Server vs. Account vs. Project vs. App), signal-only copy, cross-surface parity, and all usage types and edge cases (first-time setup, empty states, error/recovery states, permissions/RBAC, offline/disconnect, and burst load).

### R4. Audit-Only Constraint & Standalone Module Report
Do not edit any project source code or configuration files outside `docs/audit/`. Produce a single standalone audit report (`docs/audit/audit-m<XX>-<slug>.md`) matching the structure and depth of `docs/audit/audit-m01-install-setup-access.md`:
1. **Summary Scorecard** (`1`–`5` across all 6 rubric dimensions + Overall UX Heuristic Score)
2. **Live Verification & Test Execution Log** (commands/actions executed, results, and embedded screenshot carousel from `./m<XX>-shots/`)
3. **What's Working Well** (specific strengths worth preserving, with `file:line` citations)
4. **Issues Found** grouped by severity (`P0 Blocker`, `P1 High UX Friction`, `P2 Polish / Parity`), each with affected surface(s), exact `file:line` references, live proof/reproduction steps, user impact, and a concrete recommended fix
5. **Cross-Surface Parity Matrix** (comparing `<MXX>` capabilities & UX across every relevant surface)
6. **Top 5 Fixes for Maximum UX Impact** (prioritized order)

## Verification Resources
- Module definition, key files, surface matrix, E2E journeys, and Standard Audit Rubric for `<MXX>` in `docs/audit/platform-audit-modules.md`
- Completed report format and quality benchmark in `docs/audit/audit-m01-install-setup-access.md`
- Architectural invariants, UI/layout guidelines, and verification commands in `AGENTS.md`, `apps/desktop/AGENTS.md`, and `PRODUCT.md`

## Acceptance Criteria

### Scope & Runtime Execution
- [ ] Every file, E2E journey, and active surface (`Yes`, `Partial`, or `Catalog`) defined for `<MXX>` in `docs/audit/platform-audit-modules.md` is audited, with intentional vs. accidental parity gaps documented
- [ ] Module-relevant tests and applicable `AGENTS.md` checks are executed and recorded in the report
- [ ] Live runtime sessions (`rig-server` plus active CLI, MCP, Web, and Desktop flows for `<MXX>`) are exercised end-to-end, with observed behavior and UI layout screenshots saved under `docs/audit/m<XX>-shots/` and all temporary processes cleaned up

### Findings Quality & Deliverable
- [ ] Standalone report `docs/audit/audit-m<XX>-<slug>.md` follows the 6-section `M01` format (scorecard, live verification log + screenshots, strengths, severity-grouped issues, cross-surface parity matrix, top 5 fixes)
- [ ] Every reported issue specifies severity (`P0 Blocker`, `P1 High UX Friction`, or `P2 Polish / Parity`), affected surface(s), exact `file:line` references (and/or runtime reproduction steps), user impact, and a concrete recommended fix
- [ ] No existing project source code or configuration files outside `docs/audit/` are modified
