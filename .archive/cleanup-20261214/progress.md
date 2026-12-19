# SDD ledger — plan: docs/superpowers/plans/2026-12-14-local-cache-cleanup.md
Pre-flight: 1 → 2: only allow reclamation after isolated cross-workspace hits.
Ruling: The workspace root is not Git; sdd-workspace refused. Use this local ledger, scoped before-files and direct tests instead of initializing a parent repository. No commit rollback; compare local files before reverting.
- [x] 1 Cache & benchmark
- [x] 2 Inventory & reclamation
- [x] Final independent review: passed, no blockers. Verified registered common dirs, retained SHA/branches, server checksums, and distinct metadata targets for three real client trees. 51 registered within workspace, 48 flat (one new concurrent client-204-flatpak-git); 202G du, 88.97 GiB removed Cargo directories.

Task 1: complete. test-cache RED missing build-env → GREEN. Initial warm misses 5/5; registry compiler probe showed only CARGO_TARGET_DIR differed; Cargo CLI config instead → 5 hits. RED explicit build-dir, explicit target and missing helper mode → GREEN. benchmark uses private temporary directory even under -O. Review P1/P2 fixed. See bench-reviewed.log, migration-final.log.
Ruling: restored owner execute bit on existing E2E worktree helper — migration test and documented direct invocation required it — no change to its code or VM state.
Task 2: first rehearsal differed on three parent mtimes. Rebuild overlays delta twice to restore them. Final rsync zero differences and isolated pointer/fsck checks passed. See inventory.tsv and actions.tsv. Reviewer concerns checked: old script references only set Cargo output; R19–24/W11 closed, #101/#145 merged. No active processes/locks at cleanup, Cargo metadata matched both outputs. No executable evidence removed outside the two Cargo directories.
Ruling: retain legacy audit in place — unclear infra/.npmrc provenance and unique legacy data — residual clutter, no credential move. Keep active release and Work Items outputs; removing them risks interrupted work. Only proven duplicate client subtrees removed. No branch deletion.
