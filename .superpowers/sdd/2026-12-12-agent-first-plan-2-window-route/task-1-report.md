# Task 1 checkpoint — command evidence contract

Worktree: `/home/hyjing/Code/intgral/intcad-client-work-items-t2fix`
Branch: `feat/work-items-agent-first`
Base: `e2515a83c6103c0e37a4c60c4b028b7f83fbb105`
Brief: `.superpowers/sdd/2026-12-12-agent-first-plan-2-window-route/task-1-brief.md`

## Current status

DONE. Chunk 1, chunk 2, the review-pin waiver/schema follow-up and the
per-alternative provenance ruling are green; final verification at `4e48bcb`.
Baseline was not rerun by instruction; ledger records `p2-1-baseline.log`
163 passed, 3 ignored, EXIT=0.

## Commits

- `8039026` `test: pin the window command waiver contract` (tests only)
- `c56205d` `fix: separate window evidence currency, notes and blockers`
- `207e618` `test: pin window provenance and actor authority` (tests only)
- `9ec4a43` `test: accept serde duplicate-field refusal wording` (tests only)
- `6a8a9a5` `test: duplicate the real top-level links member` (tests only)
- `215e17e` `fix: make window evidence and actor reports authoritative`
- `d772cab` `test: require a reviewed alternative for agent waivers` (tests only)
- `f65935c` `fix: require reviewed alternatives for agent waivers`
- `daad363` `test: track waiver provenance to the alternative` (tests only)
- `4e48bcb` `fix: attribute waiver provenance to the chosen alternative`

## Chunk 1 — command waiver/currentness/report

Evidence:
- `.dev/work-items-agent-first/evidence/p2-1-waiver-red.log` — SHA
  `8039026...`, `window_contract_waiver_round_trip` failed on the missing
  `current` field; `EXIT=101`.
- `.dev/work-items-agent-first/evidence/p2-1-waiver-green.log` — SHA
  `8039026...`, one filtered test passed; `EXIT=0`.
- `.dev/work-items-agent-first/evidence/p2-1-chunk1-full.log` — SHA
  `8039026...`, `intcad-project --features test-support` all green; `EXIT=0`.

Changed expectations:
- `work_item.gate` now returns named `requirements`
  `{id, verdict, decision?, reason?, check?}`, plus `notes`, `blockers`,
  `current`, `satisfied`, camelCase collection fields, and a legacy flat
  `reasons` list containing blockers only.
- `work_item.close_goal` wraps the same report under `report`.
- `GateReport::notes()` is informational; `blocking_reasons()` excludes the
  no-confirmed-requirement note. `reasons()` remains the legacy union.
- `goal_closure` records `blockers` and `notes` separately; `reasons` is kept
  for old readers but now carries blockers only. `read_gated_closure` prefers
  `blockers` and reads `notes`, so old records with only `reasons` still read.
- A frozen review is `current` when the goal branch is unchanged or advanced by
  exactly its own event-only closure and the recorded target tip is unchanged.
  A stale review reports `current: false` and `satisfied: false`, while the
  historical closure record still reads `Verified`.

## Chunk 2 — provenance and actor authority

Evidence:
- `.dev/work-items-agent-first/evidence/p2-1-provenance-red.log` — SHA
  `207e618...`; five command tests failed behaviorally and the moved-task test
  failed to compile on the missing hook API (`EXIT=1`), separately recorded.
- `.dev/work-items-agent-first/evidence/p2-1-provenance-green.log` — SHA
  `6a8a9a5...`; six provenance tests passed (five command, one delivery);
  `EXIT=0`.
- `.dev/work-items-agent-first/evidence/p2-1-precommit.log` and
  `p2-1-final.log` — filter plus full package suite green; final SHA
  `f65935c...`, `EXIT=0`.
- `.dev/work-items-agent-first/evidence/p2-1-waiver-review-red.log` — SHA
  `d772cab...`; agent-proposal raw-candidate waiver was accepted instead of
  refused; `EXIT=101`.

Changed expectations:
- `work_item.measure_volume` refuses a candidate carrying a requirement that is
  not the exact definition on its own local task branch. A legacy embedded
  requirement without a task branch stays measurable; the gate still cannot
  close on it (`MissingTaskBranch`).
- `work_item.inspect` refuses duplicate top-level core members. `kind` was
  already refused by serde; `links` used a custom deserializer and was
  last-wins, so the explicit scanner closes that path.
- `work_item.open_decisions` now keeps an unreadable or mismatched decision
  that mentions the queried work item, with its branch id and error, matching
  the gate's fail-closed blocker.
- Agent-created requirements record `proposed_by` as `agent <name> for
  <account>`. A replayed `comment`/`check` action reports the original event's
  actor and `recorded: false`, never the caller.
- Agent integration compares every changed `.intcad` entry: non-record project
  metadata and non-regular entries (gitlinks/submodules) are refused, while
  Work Items records still land only with exact owning-task provenance. A valid
  contribution still integrates and publishes.
- Gated goal delivery rechecks the full task-ref set after evaluation and pins
  those refs in the publication transaction. A task moved after the gate records
  nothing and refuses with "the Work Items evidence changed during delivery".
- (Superseded by the review-pin follow-up below.) The first waiver rule used
  the commit that first added the decision. A later agent edit could replace a
  human raw alternative, so this rule was not sufficient.
- `Alternative.review` stays inside schema version 1. The current reader
  round-trips it; an older reader with `deny_unknown_fields` refuses it
  explicitly; a newer-version record is refused as read-only rather than
  misread. Unsafe review ids are malformed.
- The existing store-level waiver tests now open their raw-candidate decisions
  as a person, because they exercise the person proposal/waiver path. The
  agent-proposal refusal is covered through the command surface.

## Limitations / notes

- The Assistant/MCP write hold is untouched; this only pins command behavior.
- `work_item.deliver_goal` still returns the delivery record rather than a gate
  report; stale delivery is refused before publication and the gate command
  exposes `current`/`satisfied`.
- `GateReport` serialization keeps `current` with `serde(default)`, so an older
  report body read back defaults to not current.
- The duplicate `kind` case relies on serde's duplicate-field refusal; the new
  scanner is the active refusal for `links` and other core fields with custom
  deserializers.
- Legacy embedded requirement measurement remains supported; strict task-branch
  matching applies only when a requirement task branch exists.
- Waiver provenance is now per chosen alternative, over at most 128 path-changing
  decision commits; more history, unreadable blobs, removals or unattributed
  commits fail closed by requiring the reviewed alternative.

## Self-review

- Reviewed the final diffs only (`207e618..215e17e` and `215e17e..f65935c`)
  and the affected call sites in `gate`, `panel_goal`, `store`, `integrate`,
  `check`, `deliver`, `format`.
- Confirmed old closure records without `blockers` still read via `reasons`, and
  old command tuple-shaped gate output was replaced deliberately and updated in
  the two command tests that read it.
- Confirmed no source change from the earlier worktree; no push, GUI, CI,
  delegation, or other worktree was used.

## Review-pin follow-up — per-alternative waiver provenance

Diagnostic from the new ruling: the first rule trusted the creation commit, but
policy permits an agent to edit an open decision's alternatives and
`command::work_items::edit_typed` replaces the whole alternatives member. A
human-opened decision could therefore acquire an agent-supplied raw candidate
and still be waived as if the human proposed it.

Behavior-first regression:
- `daad363` `test: track waiver provenance to the alternative` (tests only).
- `.dev/work-items-agent-first/evidence/p2-1-waiver-provenance-red.log` — SHA
  `daad363...`, `window_contract_waiver_tracks_alternative_authorship` failed
  because the agent replacement was waived; `EXIT=101`.
- The test covers: agent raw replacement is refused; the same replacement may
  be chosen without a waiver; an agent title-only edit does not relabel an
  unchanged human alternative; an agent adding a reviewed alternative leaves an
  unchanged human raw alternative waivable; and an agent-supplied reviewed
  alternative can be chosen and waived on its exact reviewed tree.

Fix:
- `4e48bcb` `fix: attribute waiver provenance to the chosen alternative`.
- `gate::path_versions` is now `pub(super)` with accessible `PathVersion`
  fields, so the store reuses the existing bounded raw path-history primitive.
- `choose_decision` walks at most 128 path-changing decision commits oldest to
  newest. It tracks the chosen `Alternative` value (id/title/candidate/review/
  note) and attributes each introduction or change to that commit's
  Work-Items actor trailer. An agent-authored change needs the app-reviewed
  alternative; a human-authored change keeps the raw waiver path.
- Fail-closed uncertainty: empty history, more than the bound, a non-regular or
  zero blob, an unreadable item/decision, a changed or removed alternative, or
  an unattributed commit all require the reviewed alternative.
- Unrelated decision title/description edits leave the alternative value equal,
  so they do not relabel it.
- The two prior concerns remain as specified: `work_item.deliver_goal` still
  returns the delivery record, and legacy embedded requirement measurement
  remains available without a task branch.

Authoritative final logs (new filenames):
- `.dev/work-items-agent-first/evidence/p2-1-window-contract-final2.log` — SHA
  `4e48bcb...`, `window_contract` eight command tests plus the delivery-closure
  test passed; `EXIT=0`.
- `.dev/work-items-agent-first/evidence/p2-1-full-final2.log` — SHA
  `4e48bcb...`, full `intcad-project --features test-support` passed (296 lib,
  18 ticket, 19 closure, 110 commands, 43 gate, 109 git, 19 goal); `EXIT=0`.

Log caveat: earlier green logs (`p2-1-waiver-green.log`,
`p2-1-provenance-green.log`, `p2-1-precommit.log`, `p2-1-final.log`) are stamped
with pre-fix SHAs and are intermediate history only. They do not prove the
final commit; use `p2-1-window-contract-final2.log` and `p2-1-full-final2.log`
for the final SHA.

## Task 1 fix round 1/5 — review findings

Controller verification at clean `5ef5950` (separate from implementer results):
`cargo test --manifest-path desktop/Cargo.toml --locked --offline -p intcad-project --features test-support --test work_items_commands --test work_items_closure window_contract -- --nocapture`
using the plan's dedicated target and 4 jobs. `p2-1-fix1-controller.log`:
1 closure + 13 command tests passed, 0 failed; 157 Git spawns near the bound; EXIT=0.

Commits:
- `f0ac292` `test: bound waiver provenance to complete local history` (tests only)
- `eb7a9ea` `test: record the measured waiver spawn count` (tests only)
- `5ef5950` `fix: prove waiver alternatives from complete local history`

Covering tests in `work_items_commands.rs` (all `window_contract`):
- `window_contract_provenance_refuses_replaced_and_shallow_history` — a
  `refs/replace/<agent-commit>` entry with a human message cannot hide the
  agent edit; a `shallow` marker makes the waiver refuse with the complete-local
  evidence error.
- `window_contract_provenance_refuses_unattributed_alternative_changes` — an
  unattributed commit changing the candidate requires the reviewed alternative.
  This already failed closed at `4e48bcb`, so the RED log shows it passing.
- `window_contract_provenance_requires_candidate_authorship_not_cosmetic_edits`
  — a human title/note edit on an agent-supplied raw candidate does not make it
  waivable; a later human change of the candidate itself does.
- `window_contract_provenance_bounds_history_and_spawns` — 64 path changes
  (the near bound) still allow a person candidate with measured whole-call cost;
  65 path changes require review. Positive controls for original human choices
  and actual reviewed options remain in
  `window_contract_waiver_tracks_alternative_authorship`.
- `window_contract_provenance_replay_refuses_unreadable_events` — both
  `work_item.comment` and `work_item.check` action replays refuse when the
  existing event is unreadable, instead of falling back to the caller's actor.

Fix:
- The provenance scan runs on `self.git.clone().exact_local_objects()`, after
  `require_complete_local_objects()`. This ignores replace refs, disables lazy
  fetch, and refuses shallow, partial or promisor history before reading a
  truncated boundary.
- Provenance tracks only the chosen alternative's `(candidate, review)`
  identity. Title/note wording is not evidence of proposal authorship.
- The history bound is 64 path-changing commits. At the bound the measured
  whole `work_item.choose_decision` call used **157 Git spawns**; 65 changes
  fail closed before the blob/actor walk.
- An unreadable or missing recorded action event now returns an explicit
  command error; neither replay command can report the caller as the original
  actor.

Logs (SHA first, real EXIT last):
- `.dev/work-items-agent-first/evidence/p2-1-fix1-red.log` — SHA `f0ac292...`;
  window_contract failed on replacement, shallow, cosmetic, over-limit and
  replay coverage; `EXIT=101`.
- `.dev/work-items-agent-first/evidence/p2-1-fix1-spawn-clean.log` — SHA
  `5ef5950...`; near-bound test measured 157 spawns, `EXIT=0`.
- `.dev/work-items-agent-first/evidence/p2-1-fix1-window-contract-green.log` —
  SHA `5ef5950...`; 13 command `window_contract` tests plus the delivery-closure
  test passed, `EXIT=0`.
- `.dev/work-items-agent-first/evidence/p2-1-fix1-full-green.log` — SHA
  `5ef5950...`; full `intcad-project --features test-support` passed (296 lib,
  18 ticket, 19 closure, 115 commands, 43 gate, 109 git, 19 goal), `EXIT=0`.

Concerns / caveats:
- The replacement and shallow cases share one test, so the RED log shows the
  replacement assertion failing first; the shallow assertion is confirmed by the
  GREEN run. The replay test similarly shows the comment command failing first;
  the check command is confirmed by GREEN.
- `p2-1-fix1-spawn.log` was measured before the product commit and is
  diagnostic only; `p2-1-fix1-spawn-clean.log` is the clean-HEAD measurement.
- The two prior concerns remain as specified: `work_item.deliver_goal` keeps
  its delivery-record reply, and legacy embedded requirement measurement remains
  available without a task branch.

## Task 1 fix round 2/5 — decision tip and exact local view

Open finding fixed: `choose_decision` read the decision item and chosen
alternative through the replace-affected plain handle while provenance used the
exact handle. A replacement of the decision tip could therefore show a
different candidate than the one whose history was being checked.

Commits:
- `105712e` `test: refuse a replace-affected decision tip` (tests only)
- `4bd24c3` `fix: choose decisions from the exact local tip`

Covering test:
- `window_contract_provenance_refuses_a_replaced_decision_tip` in
  `work_items_commands.rs` (name matches `window_contract`). A human decision's
  raw alternative is changed to an agent candidate, then the real tip commit is
  hidden behind `refs/replace/<tip>` with a human message and a tree showing the
  original human candidate. Choosing the displayed human candidate with a
  waiver must refuse with a reload message and must leave the decision ref
  unchanged. This failed at `105712e` with `EXIT=101`.

Fix:
- `choose_decision` reads `before_bytes`, the item and the chosen alternative
  through `self.git.clone().exact_local_objects()`.
- It also reads the plain displayed view and, when the bytes differ, requires
  the displayed alternative's `(candidate, review)` identity to equal the exact
  chosen alternative. A mismatch refuses with
  "the decision's alternative changed; reload it before recording" and records
  nothing.
- The review record, candidate kind/tree, and the reviewed-tip commit all use
  the same exact-local handle. The CAS on `seen`/the reviewed tip is unchanged.
- Title/note differences alone do not block: the finding defines approval by
  `(candidate, review)` identity.

Exact verification commands:
- `cargo test --manifest-path desktop/Cargo.toml --locked --offline -p
  intcad-project --features test-support --test work_items_closure --test
  work_items_commands window_contract -- --nocapture`
- `cargo test --manifest-path desktop/Cargo.toml --locked --offline -p
  intcad-project --features test-support`

Logs (SHA first, real EXIT last):
- `.dev/work-items-agent-first/evidence/p2-1-fix2-red.log` — SHA `105712e...`,
  the new tip-replacement test failed, `EXIT=101`.
- `.dev/work-items-agent-first/evidence/p2-1-fix2-window-contract-green.log` —
  SHA `4bd24c3...`; work_items_closure 1 passed, work_items_commands 14 passed,
  `window_contract` filter with `--nocapture`; `EXIT=0`.
- `.dev/work-items-agent-first/evidence/p2-1-fix2-full-green.log` — SHA
  `4bd24c3...`; full project test-support 296 lib, 18 ticket, 19 closure, 116
  commands, 43 gate, 109 git, 19 goal passed; `EXIT=0`.

Spawn check: the near-bound waiver measured **158 Git spawns** in the GREEN
window-contract log, up one from the previous round; still 92 below the
250-spawn normal-operation budget. `git diff --check` is clean and the worktree
is clean at `4bd24c3`.

Concerns:
- The plain view is now read only to compare `(candidate, review)` identity;
  title/note wording differences do not invalidate a choice, by the ruling.
- Other store paths (for example the requirement-kind read behind a waiver) were
  not changed in this scoped fix; the review finding named the decision item,
  candidate/tree checks and reviewed-tip commit.
- The two previously accepted concerns remain: `work_item.deliver_goal` keeps
  its delivery-record reply, and legacy embedded requirement measurement remains
  available without a task branch.

## Task 1 fix round 3/5 — prove the display/exact mismatch

Scoped re-review said the round-2 code fix was ADDRESSED but the test did not
prove it: the existing tip-replacement test left an agent edit in real history,
so old code already refused with "reviewed alternative". Added the inverse test
and kept the existing one.

Commits:
- `fcee537` `test: prove a displayed candidate the exact tip lacks is refused` (tests only)
- `73bfb0b` `fix: check waiver requirement kinds through the exact handle`

New covering test:
- `window_contract_provenance_refuses_a_displayed_candidate_the_exact_tip_lacks`
  in `work_items_commands.rs`. Real history is entirely human-authored with raw
  candidate A. `refs/replace/<decision-tip>` makes the plain view show raw
  candidate X from an agent-made ticket. Choosing X with a waiver naming X's
  tree must refuse with the reload message, leave the decision ref unchanged,
  and record no choice/waiver.

Proof the test would have caught the old bug:
- Reverted only the store.rs product change of `4bd24c3` with
  `git diff 5ef5950 4bd24c3 -- desktop/crates/project/src/work_items/store.rs | git apply -R`,
  leaving the new test in the working tree, and ran:
  `cargo test --manifest-path desktop/Cargo.toml --locked --offline -p intcad-project --features test-support --test work_items_commands window_contract_provenance_refuses_a_displayed_candidate_the_exact_tip_lacks`
- `.dev/work-items-agent-first/evidence/p2-1-fix3-prefix-demo.log` — first line
  `4bd24c3 with store.rs reverted to 5ef5950 (working tree)`, last line
  `EXIT=101`. The old code accepted X: `unwrap_err` saw `"recorded": true` at
  assertion line 6118. The file was then restored with
  `git checkout -- desktop/crates/project/src/work_items/store.rs`; `git diff
  --stat` showed only the test file before its commit.

Residual exact-handle change:
- `local_item_kind` now delegates to `local_item_kind_with`; `choose_decision`
  passes the exact-local handle for waiver requirement-kind validation. No
  dedicated replace-ref requirement-kind test was added; the existing waiver
  validation and full suite cover the path.

Clean final verification (SHA first, real EXIT last):
- `.dev/work-items-agent-first/evidence/p2-1-fix3-window-contract-green.log` —
  SHA `73bfb0b...`, command:
  `cargo test --manifest-path desktop/Cargo.toml --locked --offline -p
  intcad-project --features test-support --test work_items_commands --test
  work_items_closure window_contract -- --nocapture`
  Result: work_items_closure 1 passed, work_items_commands 15 passed,
  near-bound spawn count 158, `EXIT=0`.
- `.dev/work-items-agent-first/evidence/p2-1-fix3-full-green.log` — SHA
  `73bfb0b...`; full project test-support 296 lib, 18 ticket, 19 closure, 117
  commands, 43 gate, 109 git, 19 goal passed; `EXIT=0`.
- `git diff --check 4bd24c3..HEAD` clean; worktree clean at `73bfb0b...`.

Concern:
- The inverse test uses a replacement commit whose tree presents agent candidate
  X; it proves the displayed/exact identity guard but does not separately test
  the exact `local_item_kind` read with a replacement requirement branch. That
  residual change is mechanical and covered by existing waiver validation paths.
- The previously accepted delivery-record and legacy-measurement concerns remain.
