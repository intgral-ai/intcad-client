# Plan 1 final fix wave — report

Worktree: `/home/hyjing/Code/intgral/intcad-client-work-items-t2fix`
Branch: `feat/work-items-agent-first`, started clean at `0ffe1b3`.
Final code commit: `e2515a8`; whole branch diff checked from `db460fd`.
Scope: mandatory Fix wave only (findings 1–7, 9, 18, 19; 6 + 21 combined).
Deferred integration, Plan 2, Plan 3 and product/UI enablement were not started. The
Assistant/MCP write hold remains closed (`document_guard.rs` untouched).

## Result by finding

1. **Protect Work Records through integration and publication — done.**
   `integrate.rs` now, for an agent actor only:
   - enforces the task topology: a contribution may publish only to the task it was copied
     from; a child ticket task may merge only into its parent goal; a goal task may be
     reviewed only into the goal's recorded delivery target (the review-only path).
   - refuses an agent conflict choice on any `.intcad` path.
   - validates the final tree before freezing: an existing `.intcad/work-items/**` record may
     not be deleted, and any changed or added record blob must equal the exact blob at the tip
     of the record's own `refs/heads/task/<id>` branch.
   - rechecks the same topology, record provenance and review actor under the publication lock
     for stored reviews.
   Tests drive `work_item.integrate` / `work_item.integrate_publish`, including a positive
   contribution, a forged record change/addition, an agent `.intcad` conflict choice, a positive
   child-ticket integration, a non-child source refusal, and the goal review-only path.
   Commits: RED `6e7bc67`, GREEN `4d54821`.

2. **Real frozen review alternative and exact waiver tree — done.**
   `Alternative` gained an optional `review` id; `open_decision` validates the app's frozen
   review record, requires `candidate == review.commit`, requires the review's work item to be
   one of the decision's `resolves`, and fills the candidate from the review. `choose_decision`
   re-reads the review, verifies the same association, and derives the waiver tree from the
   verified review. Legacy alternatives with a raw task/contribution commit still work; waiver
   without a review keeps the old tree check.
   `work_items_closure.rs` now uses `open_decision → human choose_decision → gate → close →
   deliver` on the real combined candidate and asserts the stored choice/waiver. A second test
   adds one commit to the goal branch and proves the old waiver does not cover the changed tree.
   Commits: RED `7fd9c52`, GREEN `3abfa6d`.

3. **Edit CAS and agent expected revision — done.**
   `work_item.edit` captures the loaded tip; a human that omits `seen` CASes against it, and an
   agent must supply `seen` (`an agent edit needs the revision it read`). A feature-gated
   integration test moves the branch between the command load and the store edit and proves the
   concurrent person's title survives.
   Commits: RED `895c110`, GREEN `326c21a`.

4. **No attribution-line injection from titles/reasons — done.**
   `create_as` and `edit_as` build their commit message through
   `actor::attributed_message`, which refuses any `Work-Items-` line. Titles and edit `why`
   text can no longer forge actor trailers. Legacy items whose title already contains such a
   line remain readable. Tests cover both actors and legacy readback.
   Commits: RED `895c110`, GREEN `326c21a`.

5. **One app-resolved default destination — done.**
   A new goal with no explicit person target resolves the main worktree's default branch once,
   persists it as `delivery_target`, and uses that branch's tip as the creation base. The agent
   never supplies it (policy still sees the untargeted bytes first). Later checkout changes do
   not change the recorded target. A deleted target is refused, never redirected; a legacy goal
   with no target still refuses gated close/delivery; explicit person targets are unchanged.
   Commits: RED `9380daa` (`p1-wave-b-red-9380daa.log`; the earlier misheaded log is preserved
   as `p1-wave-b-red.log`), GREEN `10f496f`.

6 & 21. **Truthful missing-task-branch verdict for legacy embedded requirements — done.**
   `RequirementVerdict::MissingTaskBranch` distinguishes a requirement present in the candidate
   but without its own `task/<requirement>` branch. The gate remains unsatisfied and does not
   implicitly confirm it. The old human panel closure path still works (verified by the legacy
   volume-goal test).
   Commits: RED `bb7358f`, GREEN `b01ae32`.

7 & 17. **Typed closure-evidence reader — done, project API only.**
   `panel::read_closure_evidence` returns typed records with exact candidate/tree, review id,
   actor and provenance, verdicts, remaining blockers, measurements and
   `Verified | Stale | Malformed` status. It verifies the closure addition, gate shape, exact
   candidate tree, review pins and the measurement events added by the closure commit. The
   legacy `read_goal_history` reader is preserved. Tests read back after delivery and cover
   malformed and stale records.
   Commits: RED `3d189bf`, GREEN `b1e3a21`.
   Unavailable surfaces: no Tickets panel row/detail rendering, no window history UI and no
   command/CLI output for this typed reader. Those are Plan 2/3 surfaces; the reader is exported
   for them.

8. **Shared complete-evidence prerequisite — done.**
   One `Git::require_complete_local_objects` helper refuses partial clones, shallow history and
   promisor packs. It is used by `check::open_local_evidence` (measurement and gate),
   `panel_goal` closure evidence, and both delivery paths. Tests prove a shallow repository and
   a promisor pack fail the gate and a promisor pack refuses delivery before publication.

18. **Closure inputs revalidated through publication — done.**
   `close_goal` now holds one writer lock from the gate evaluation through the commit, snapshots
   the goal/target/review/task refs, runs the new test hook, re-reads and compares all of them
   under that same lock, and commits through a lock-taking variant (`commit_reviewed_locked` /
   `commit_on_ref_expecting_held`) instead of nested acquisition. A test moves a requirement
   branch between evaluation and commit and gets the typed refusal; no closure event lands.
   `deliver_goal` likewise holds one lock and rechecks the task refs before the held delivery
   path re-validates the frozen pins.

19. **Review publication attribution — done.**
   An agent may publish only a frozen review whose commit trailers name the same agent. Command
   and panel publication both go through this check. A person can still publish reviews it froze.

## Modified expectations (explicit)

- `panel_publication_moves_only_the_exact_unchecked_out_task` previously let an agent publish a
  review a person had frozen. That contradicts finding 19. The test now expects the typed refusal
  `an agent can only publish a review it froze`, then lets the person publish and keeps all
  original publication invariants. No assertion was weakened.
- No production test was deleted or loosened. New malformed-evidence and changed-waiver checks
  were added as new tests; their final assertions were adjusted only to the actual malformed
  reason and the already-advanced goal tip.

## Verification (final code `e2515a8`)

Evidence files live in `.dev/work-items-agent-first/evidence/`, first line the tested SHA and
last line `EXIT=<real code>`.

| Check | Result | Log |
|---|---|---|
| `cargo test -p intcad-project` | 293 lib + 18 + 17 + 101 + 42 + 109 + 19, all passed; 22 ignored | `p1-final-wave-project.log` |
| `cargo test -p intcad-project --features test-support` | 293 lib + 18 + 18 + 102 + 43 + 109 + 19, all passed; feature-only hook tests run | `p1-final-wave-project-test-support.log` |
| `cargo test -p solidcraft --bin intcad -- tickets_ new_project_ record_ contribution_ requirement_ prefs_ delivery_ goal_` | 148 passed | `p1-final-wave-solidcraft-bin.log` |
| `cargo test -p solidcraft-mcp` | 1 + 6 + 0 passed | `p1-final-wave-mcp.log` |
| `cargo clippy -p intcad-project --tests --features test-support -- -D warnings` | clean | `p1-final-wave-clippy.log` |
| `cargo check -p solidcraft -p solidcraft-cli` | clean | `p1-final-wave-check.log` |
| wasm check (`-p intcad-project -p solidcraft-ui-egui --target wasm32-unknown-unknown`) | clean | `p1-final-wave-wasm.log` |
| `cargo test -p solidcraft` | 432 passed, exactly the 3 known failures (`nav_bridge…`, `msaa_tests…`, `viewport_tests…`) | `p1-final-wave-solidcraft.log` |
| `git diff --check db460fd..HEAD` | clean | `p1-final-wave-diff-check.log` |

Per-chunk RED/GREEN logs: `p1-wave-a-*` … `p1-wave-g-*`. The B RED rerun on the clean
tests-only commit is `p1-wave-b-red-9380daa.log`; the original log is preserved.

## Limitations / residual risks

- The typed closure reader is not yet rendered in Tickets or exposed as a CLI/command response;
  only the project API exports it. This is intentional for Plan 2/3.
- A legacy embedded requirement has no own task branch, so the new gated flow cannot satisfy it;
  migration and replacing the legacy panel writer remain Plan 3 work. The old human panel path is
  preserved.
- Integration protection is scoped to an agent actor. A person keeps the prior manual resolution
  and publication powers. Existing records may change through automatic integration only when
  the candidate bytes exactly equal the owning task branch tip; additions require the same.
- Raw task/contribution commit alternatives and waivers without a `review` remain accepted for
  backward compatibility; the new verified-review path is used by the real closure flow. A
  stricter removal of the legacy alternative form is a later format decision.
- The writer lock coordinates app writers; a concurrently running external Git process is outside
  the documented threat model. The closure snapshot additionally catches ref moves under the lock
  in tests.
- The shared evidence prerequisite stops at 4096 pack entries and reports the existing
  `ReadLimited` error rather than scanning unbounded.
