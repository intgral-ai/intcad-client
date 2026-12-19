## Global Constraints

- Start from reviewed `feat/work-items-agent-first` at `e2515a8` in `intcad-client-work-items-t2fix`. Paths below are relative to `desktop/`. Do not edit the actions worktree. No automatic mainline merge or release.
- Tasks 1–2 can run on Plan 1 alone. Before task 3 integrate the reviewed #145 foundation into this feature branch. Do not duplicate the journal, budgets, recording state or publication workers.
- No unattended queue, parallel agents per window, remote publishing, additional geometry checks or automatic acceptance of unsupported models. Keep Tickets off by default.
- The signed-in host identifies the person and agent. Human-only: confirm, choose, weaken/remove requirements, redirect, undo, recover. Preserve app approval prompts, operation accounting and cancellation semantics. Approval to run a tool is never a human waiver.
- Git scans off the UI thread: 60 s / 2048 commands; final exact probe 1 s / 1. At 200 ms/spawn, budget normal operations to ≤250 spawns. Handle typed limits without partial success.
- No direct writes to `.intcad/` by app file tools. Use app-owned operations only. No new dependencies, wire version or billing capability without review. Keep legacy data readable; an old reader must reject an unsupported alternative rather than silently misread it.
- Use `bash`, `export CARGO_TARGET_DIR=/tmp/opencode/work-items-client-target CARGO_BUILD_JOBS=4` at checkout root. Define `t() { cargo test --manifest-path desktop/Cargo.toml --locked --offline "$@"; }`. No native `--target`.
- For **every** task commit only tests first (`git commit -m 'test: <case>' -- <test paths>`), run the command specified, then implement and commit the scoped fix. Log each run under `.dev/work-items-agent-first/evidence/p2-<task>-<phase>.log` in the parent workspace: full tested SHA first, real `EXIT=<n>` last. Distinguish missing API compilation from behavioral failures. Independently review each task and the final branch.

