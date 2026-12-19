# R21 fix round 1/5 — a test that stopped testing, and one cleanup behaviour

Checkout `/home/hyjing/Code/intgral/intcad-client-wi-botfix` only, branch
`feat/work-items-r21`, clean at `574fd6ac`. Requirements, fence and process as in
`r21-brief.md`. Logs `r21-fix1-*.log`; append "Fix round 1" to `r21-report.md`.

## Independent task review at 574fd6a — verdicts

Spec a–e MET: tests only (no production line changed), no test removed/ignored, no
statement-temporary or unbound guard, children are waited for, the two review remarks
are applied in the project crate, nothing leaking is left. Quality NOT MET: two P2s.

## Findings (verbatim)

- **P2-1** `desktop/apps/solidcraft/src/assistant_web/work_items_record_tests.rs:606-610` — `outside_root` is never created (base had `create_dir_all`); `file.save_as` fails ENOENT, so the three “records nothing” assertions pass on a failed save and the test no longer proves a successful save outside Work Items records nothing. Remedy: `std::fs::create_dir(&outside_root).unwrap();` after line 607 (and assert the save status).
- **P2-2** `desktop/apps/solidcraft/src/assistant_web/test_support.rs:48-56` — host `Temp` panics on any normal-path delete failure, with no retry and no Windows tolerance; a transient antivirus/handle lock makes the converted host suites flaky, exactly what remark 1 avoids. Remedy: mirror `tests/common/mod.rs:57-75` or share one helper.
- **P3-1** `desktop/crates/project/tests/work_items_commands.rs:1553` (same owner-last return in `action.rs:5850`, `deliver.rs:998`, `panel.rs:3242,3453`, `panel_definition.rs:863`, `integrate.rs:1302`, `panel_third.rs:70`) — callers bind `_owner` last, so it drops first, before the `Git`/`Confirm` locals; inert today because those have no `Drop`/open handle, but the report's “guard last” rationale is backwards. Remedy: return `(Temp, …)` and bind first, or use a struct with the owner last.
- **P3-2** `desktop/apps/solidcraft/src/assistant_web/new_project_tests.rs:469-472` still has an empty `Drop for Host`; `desktop/crates/project/tests/work_items_git.rs:27` still says “races `Drop`'s removal” after `Repo::Drop` was removed. Remedy: delete both.
- Quality: two `Temp` definitions with different cleanup behaviour; `Deref<Path>`/`AsRef<Path>` makes `Temp::new(..).join(..)` a one-line early drop (no such site at head).

## Rulings

1. **P2-1 is the kind of defect this whole task must not introduce** — a conversion
   that silently turns a test vacuous. Fix it as the review says and make the test
   assert that the save outside the project **succeeded** before asserting that
   nothing was recorded. Then look for siblings, systematically: for every converted
   site where the old code had `create_dir_all`/`create_dir`/`fs::write` on a path
   derived from a kept temp dir, confirm the directory or file is still created
   (list them in the report: file:line before → after). And for every converted test
   whose key assertion is "nothing happened / nothing was recorded / refused", confirm
   the action it follows actually ran — add a positive assertion where one is missing.
   Use `git diff 377ff580..HEAD` and search the removed lines for `create_dir`, `write(`,
   `copy(` and `mkdir`.
2. One cleanup behaviour for host and project tests: the host `Temp` gets the same
   retry / Windows tolerance / never-mask-unwinding behaviour as
   `tests/common/mod.rs` — share one implementation if the crates' structure allows
   it without touching production code; otherwise mirror it and add a comment in each
   pointing at the other.
3. Locals drop in reverse declaration order. Make the ownership rule true and simple:
   helpers return a struct whose directory field is declared last, or return the guard
   first and callers bind it first. Apply to the listed sites.
4. Delete the empty `Drop for Host` and the stale comment. If `Temp`'s `Deref<Path>`
   makes `Temp::new(..).join(..)` compile, add a short doc comment on `Temp::new`
   warning that the guard must be bound, and — if cheap — a test-only lint-style check
   (a grep in an existing hygiene test) that no line matches `Temp::new(` followed by
   `.join(`/`.to_path_buf()` in the same statement without a binding.

## Checks and handoff

Still tests only. One concern per commit; SOURCES hashes last and alone. **Every
recorded log's first line is the full SHA of a clean committed tree** (your previous
logs used another header; `git rev-parse HEAD` first, then the command, output, last
line `EXIT=<n>`; run `test -z "$(git status --porcelain)"` before each recorded run).
For P2-1 record the strengthened test failing against the unfixed fixture (tests-first
commit: add the "save succeeded" assertion → RED; then create the directory → green).
Re-run: `-p intcad-project` default and `--features test-support`; host
`assistant_web::goal_tests`, `assistant_web::work_items_record_tests`,
`assistant_web::work_items_read_tests`, `new_project_`, `tickets_`, `contribution_`;
clippy `-p intcad-project --tests -- -D warnings`; attribution; inventory audit;
`git diff --check 377ff580..HEAD`; the private-TMPDIR leftover count (zero) for the
project and host runs. Clean committed handoff; return status, commits, one-line test
summary, concerns.
