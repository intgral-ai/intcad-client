# SDD ledger — plan: docs/superpowers/plans/2026-11-26-intgral-local-dev.md

- [x] Task 1: default shell and PostgreSQL
- [x] Task 2: on-demand E2E
- [x] Task 3: shared OpenCode

Baseline: `.dev/migration-backup.hFEm4m4s/` (private, outside the Nix flake source).
Ruling: work in the parent workspace with rollback copies rather than a Git worktree — the enclosing repository has no commits and both product trees are independent; no Git-based rollback for these local-only changes.
Pre-flight: Tasks 1 and 2 share `.dev/nix/`; Task 3 updates the helper moved in Task 2.
Task 3 ruling: also migrate the ignored `intcad/opencode.json` — it only duplicates the Linear MCP entry being moved into the parent config; leaving it would retain a second configuration source.

Task 1: complete — `bash .dev/test-migration dev` and `bash .dev/test-migration direnv` passed; three Locations share 1.98.1 / 22.23.3 / 16.15 / 0.8.6, preserved DB URL and stopped state.
Task 2: complete — `nix flake show`, Nix package-list checks, Rust target check, script syntax checks and Linux/Windows `status` with a disposable empty state path passed; neither status call created state.
Task 3 ruling: old helper-generated pointers exist in external, potentially active worktrees — support exact-match refresh on demand, don't edit their live configurations from this migration; users of those worktrees need to rerun the helper to restore their instructions.
Task 3: complete — helper test passed for new, repeat, legacy and hand-written configs. Workspace OpenCode V2 config/API checks passed in all three directories; Linear connected and official DeepSeek absent. Git status snapshots of both repos agree with the baseline; client release Flake SHA-256 values unchanged.

Final review: no critical findings; three important items reproduced before repair.
Final: Ruling: keep the shared default `build`, and expose `server-build` as an explicit mode with the server's native allowlist — V2 agent permissions are agent-scoped, not directory-scoped; server implementers must select the mode, but the client keeps its existing generic workers and the server keeps the restricted worker profile.
Final: fixed optional overrides replacing `DATABASE_URL` — isolated direnv fixture RED→GREEN for set, unset and empty values.
Final: fixed helper writing to the caller's Git excludes — cross-repository fixture RED→GREEN; reject symlinked config directories and render into a temporary file before replacing an original loader to avoid loss on failed rendering.
Final: fixed missing native server delegation boundary — V2 agent API checks RED→GREEN at the workspace, client and server locations.
