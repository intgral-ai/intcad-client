# SDD ledger — plan: docs/superpowers/plans/2026-12-05-client-traced-launcher.md

- [ ] Task 1: isolated release execution
- [ ] Task 2: same-run evidence and export gate

Pre-flight: Task 1 `launch_traced_release` consumes Task 2's per-run `SealedBuildSeed` and fresh paths; Task 2 consumes its completed trace and novel cache only after successful return. No interface conflict.
Baseline: 118 pass, 3 skip on existing linked Client worktree, `3d7a3f779ab41f845164bcd56498f8171018c874`.
Task 1: RED missing worker/launcher, GREEN three unit tests. Physical hosted sandbox, ACL and tracing NOT_RUN.
Task 1: Ruling: keep production recipe pins unset — reviewed fixed-input evidence has no independent real full-desktop novel key and recipe yet; a synthetic or inferred pin would make the live gate untrustworthy.
Task 2: RED missing controller, GREEN both integration tests (seven rejection cases). Simulated providers/launch only; actual parser, build orchestration and export gate exercised.
Ruling: use the existing Sandbox unchanged; the isolated probe and traced instance differ only in launcher/capture and purpose-specific binds, avoiding a new execution path.
Final: fixed wrapper drift — launcher-shaped wrapper exec RED, common `/inputs/wrapper` GREEN.
Final: fixed incomplete shutdown — killed or missing daemon exits and surviving-child RED → GREEN; shutdown is required specifically on the export path, preserving historical direct parser use for archived traces.
Final: fixed effective sandbox settings — wrong system binds and altered seccomp RED → GREEN before any sandbox or storage reader.
Final: expanded launcher-shaped strict-parser integration with production mount destinations, stop clients and direct exits, and added wrong recipe and oversize trace rejection.
Final: scoped re-review cleared all three code blockers. Coverage follow-up makes the overflow fixture pass ELF/CLI before asserting the exact size rejection and checks final subprocess argv plus seed-probe rejection. Final full verification: 125 pass, 3 skip, actionlint and no workflow changes. Physical runner and independent production lane pins remain open.
