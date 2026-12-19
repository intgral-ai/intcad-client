# Plan 2 Task 5 — shared goal inbox and native human responses

Base: `6d8df481`. Test commits: `5362ea7d`, `72647287`, `d84458d0`.
Implementation: `38a1cf42`; provenance follow-up: `b6947974`.

## Red and green

- Behavioral RED at clean `72647287`: `p2-5-red-inbox-fixture.log`
  (no shared inbox) and `p2-5-red-human-fixture.log` (no signed-out
  read-only inbox), both exit 101. The earlier attempt stopped in
  compilation; the fixture logs are the behavioral evidence.
- Initial GREEN at clean `38a1cf42`: `p2-5-green-inbox.log` (2 passed)
  and `p2-5-green-human.log` (1 passed), both exit 0.

## What the tests cover

- `window_work_inbox_shared_revision` binds a goal and checks that
  Tickets and Assistant see the same requests and generation, with an
  expected revision on each item and controls marked unavailable.
- `window_work_inbox_native_responses` confirms one of two requirements
  and checks both pages retain the other; retries the old response;
  moves the selected destination before recording, checks that no ref
  moved as a result, then retries against current evidence. It refuses
  responses from a previous account or before sign-in, retains signed-out
  reads, records a person's choice, and rejects a repeat.
- `window_work_requires_human` sends attempted responses through both
  page handlers and tries the underlying decision command through the
  chat-turn and independent control paths. It checks refusal and no ref
  changes. `window_work_requires_human_over_mcp` exercises the MCP
  `tools/call` and headless command routes. The native response type has
  no decoder or registration in any of those paths.

## Plan 3 handoff

Both page states serialize `workItemsInbox` from one window owner. Render
the work from the exact snapshot: current session and ticket, pending
requirements, measured verdicts and values, separately labeled waivers,
open tickets and decisions, and recorded closure/delivery/undo outcomes
with recorded actor and time where available. Unknown and loading never
count as satisfied. A response carries the snapshot generation, goal,
item and revision; the native worker rechecks the recorded refs, and the
ref transaction checks the selected destination. A queued response is
not a success receipt: wait for the shared `lastResponse` and refreshed
records; report skipped requirement carries separately.

Treat names, quotes, option notes and descriptions as plain text. Keep
revisions, candidate and review IDs as technical detail. Use the existing
goal review flow to obtain exact review evidence for acceptance; the
progress summary is not the approval for delivery. The response route
has no page action and `humanControlsReady` and request `answerable`
remain false until Plan 3 provides trusted controls. The foundation has
no typed goal cancellation record; no second status was introduced.

## Final verification

Clean `b6947974`, logs under `evidence/p2-5-*.log`:

| Check | Result |
| --- | --- |
| Inbox and native response filters | 2 and 1 passed |
| Recording | 161 passed, 1 ignored |
| Assistant ticket-write guards | 58 passed |
| Tickets | 123 passed |
| Goal tests | 151 passed |
| UI billing, account entry and recovery guard | 88 passed |
| Project default / `test-support` | 731 / 740 passed; 27 ignored in each mode |
| MCP | 14 passed |
| Strict project Clippy and UI wasm | Passed |
| Attribution and inventory | 15 tests passed; 1,326 rows, 1,323 checked, no stale or changed verbatim entries |

Whole host ran once: 829 passed, 3 failed, 1 ignored (`p2-5-whole-host.log`,
exit 101). The failures match the baseline:

- `nav_bridge::tests::each_frame_hands_the_view_the_motion_and_passes_the_preferences_on`
- `msaa_tests::a_fresh_install_starts_in_black_and_saved_preferences_keep_their_theme`
- `viewport_tests::fullscreen_bar_clears_native_chrome_and_undo_redo_keep_working`

Separately, **#174** (`account_namespace_is_exclusive_until_its_owner_releases_it`)
and **#193** (`guarded_control_capability_is_additive_and_pending_preserves_metadata`)
both passed. The branch is clean and `git diff --check 6d8df481..HEAD` passed.

## Review fix 1

- The inbox compares verified legacy and gated closures with delivery and
  undo records from local destination histories. Delivery and undo report the
  destination they were recorded on, which can differ from the current one.
- Both surfaces suppress old passing verdicts and satisfaction while an
  off-thread refresh is running. A bounded read that cannot finish retains
  readable goal rows, marks the data incomplete, and reports “Could not read
  everything.” It does not claim a complete empty inbox.
- One batched local task inventory serves the goal, requirement, ticket and
  decision projections. Delivery histories are indexed once per distinct
  destination tip; the foundation readers still verify the actual records.
  The inbox lists verified waivers with their decision, review, candidate tree
  and requirement IDs. Only a waiver for the evaluated tree can change its
  verdict.
- The transport tests send the three native write operations through the
  Assistant's tool handoff and an authenticated loopback control connection.
  They require the named capability refusal. The MCP tests require the
  unknown-tool refusal and the headless record-write hold. The native test
  moves the destination behind a frozen choice and verifies it records
  nothing; the same scoped choice succeeds once the original pins are current.

Behavioral RED on clean `74206b52` (`p2-5-fix1-red-final.log`, exit 101):
five failures covering the missing gated closure, stale success, the
50-goal scan, cleared rows on a limit, and the hidden reviewed waiver.
The chat and control refusals already passed before the fix.

GREEN on clean `8c2fc078`: seven inbox tests and two human-only route
tests passed. The separate budget filter passed; the ordinary fixtures
took **64 Git spawns for 12 goals** and **218 for 50**, both below 250.
The outcome regression also verifies that undo on the original
destination survives the redirect and shows the person who undid it.

All focused reruns at `8c2fc078` passed: goal (151), recording (166 and
1 ignored), Assistant guards (58), Tickets (123), UI billing/account/recovery
(88), MCP (14), and project default/`test-support` (714/723 top-level
passes; 27 ignored each). Strict project Clippy and UI wasm passed.
Attribution passed all 15 tests; inventory checked 1,323 of 1,326 rows,
with zero stale entries or changed verbatim entries.

Whole host ran once at `8c2fc078`: 835 passed, 1 ignored, and the same
three baseline failures (exit 101):

- `nav_bridge::tests::each_frame_hands_the_view_the_motion_and_passes_the_preferences_on`
- `msaa_tests::a_fresh_install_starts_in_black_and_saved_preferences_keep_their_theme`
- `viewport_tests::fullscreen_bar_clears_native_chrome_and_undo_redo_keep_working`

Separately, **#174** (`account_namespace_is_exclusive_until_its_owner_releases_it`)
passed, and **#193** (`guarded_control_capability_is_additive_and_pending_preserves_metadata`)
passed. Native Windows and GUI were not exercised.

## Review fix 2

- Read limits still suppress incomplete progress. Native responses now use the
  destination and records for their own goal; a notice about an unrelated
  destination does not block a current, complete request. Retained rows that were
  not freshly read cannot authorize a response.
- The history index uses `--first-parent -m`. The Git floor test rejects
  `--diff-merges=first-parent` and checks that the index still sees a file
  added by a merge. Receipt and undo verification still use the foundation reader.
- On each destination the last verified first-parent event wins. Across
  destinations and the goal's closure history, ancestry takes precedence over
  commit time; time is the fallback where no ancestry relates the records.

Behavioral RED on clean `273ab2ef`: `p2-5-fix2-red-inbox.log` had two expected
failures (the unrelated limit blocked confirmation, and a same-second undo
outranked the following delivery). `p2-5-fix2-red-floor.log` rejected the
post-floor option. Both logs end in `EXIT=101`.

GREEN on clean `7e20f915`: nine inbox tests, two human-only route tests,
and the three-test budget filter passed. The ordinary fixtures remained at
64 Git spawns for 12 goals and 218 for 50. The scoped-limit regression checks
that the goal attached to the oversized destination refuses and the
unrelated goal records its confirmation.

The delivery-history filter passed in both project modes (43 default and
45 with `test-support`; one ignored in each), including the Git floor
regression. Strict project Clippy, goal (151), recording (168 and one
ignored), Assistant guards (58), Tickets (123), attribution, and inventory
passed. Compatibility was checked by the option guard on the installed Git
2.55, without executing Git 2.26 itself.

UI billing/account/recovery (88), MCP (14), and UI wasm also passed.
Whole host ran once on clean `7e20f915`: 837 passed, 1 ignored, and the
same three baseline failures (exit 101):

- `nav_bridge::tests::each_frame_hands_the_view_the_motion_and_passes_the_preferences_on`
- `msaa_tests::a_fresh_install_starts_in_black_and_saved_preferences_keep_their_theme`
- `viewport_tests::fullscreen_bar_clears_native_chrome_and_undo_redo_keep_working`

Separately, **#174** (`account_namespace_is_exclusive_until_its_owner_releases_it`)
passed, and **#193** (`guarded_control_capability_is_additive_and_pending_preserves_metadata`)
passed.

## Review fix 3

- A limited inbox result stays visible but its ref list is not cached as
  complete. The owner retries it after ten seconds even when refs are
  unchanged, and retains per-goal response admission. The desktop test
  feeds the owner the result of a final ref probe timing out, then verifies
  that the next real read restores confirmation without any ref changes.
- Each destination still supplies its newest verified first-parent event.
  Across destinations, the later recorded second wins; on a tie the
  current destination wins. Both branch-name orders are exercised with an
  old undo and a current delivery recorded in the same second.
- The latest-receipt index is private to the reader. Public `History`
  again contains only `receipts`, preserving struct literals and the
  previous equality behavior.

Tests: `518f92a9` and `28b4b5d0`. Behavioral RED on clean `28b4b5d0`
(`p2-5-fix3-red-final.log`, exit 101): the timed-out snapshot never
recovered, and the old destination's undo won in one iteration order.
The initial standalone UI unit-test attempt hit missing test modules;
the retry regression was moved to the desktop host suite.

GREEN on clean `8c55da23`: eleven inbox tests, two human-only route
tests, and the four-test budget filter passed. The ordinary fixtures
used 64 Git spawns for 12 goals and 218 for 50. Delivery history passed
in both project modes (43 default and 45 with `test-support`, one
ignored each), including the Git floor guard. Strict project Clippy,
goal (151), recording (170 and one ignored), Assistant guards (58),
Tickets (123), UI billing/account/recovery (88), MCP (14), wasm,
attribution, and inventory passed.

Whole host ran once on clean `8c55da23`: 839 passed, 1 ignored, and the
same three baseline failures (exit 101):

- `nav_bridge::tests::each_frame_hands_the_view_the_motion_and_passes_the_preferences_on`
- `msaa_tests::a_fresh_install_starts_in_black_and_saved_preferences_keep_their_theme`
- `viewport_tests::fullscreen_bar_clears_native_chrome_and_undo_redo_keep_working`

Separately, **#174** (`account_namespace_is_exclusive_until_its_owner_releases_it`)
passed, and **#193** (`guarded_control_capability_is_additive_and_pending_preserves_metadata`)
passed. `git diff --check 7e20f915..HEAD` passed and the branch is clean.

## Review fix 4

Incomplete reads share the same notice, cache invalidation, and ten-second
retry. A read limit still has its own diagnostic flag; that flag no longer
decides whether the read is retried. Uncertain verdicts from otherwise
complete reads remain distinct from read failures. A goal with incomplete
response data cannot record a response; a fully read goal remains eligible.

Test commit `502f0f1b`, fix `f0aa6eef`. The desktop regression injects a
one-off Git error into the history read of one destination. It checks the
affected goal refuses and the unaffected goal reaches response validation.
On clean RED (`p2-5-fix4-red.log`, exit 101), the incomplete notice was
missing. The regression also requires recovery on unchanged refs and then
records a confirmation for the recovered goal.

GREEN on clean `f0aa6eef`: 12 inbox tests, two human-only tests, and
four budget tests passed. The budget fixtures used 64 Git spawns for
12 goals and 218 for 50. Goal (151), recording (171 and one ignored),
Assistant guards (58), Tickets (123), UI billing/account/recovery (88),
default project (715 and 27 ignored), MCP (14), strict project Clippy,
wasm, attribution, and inventory all passed.

Whole host ran once on clean `f0aa6eef`: 840 passed, 1 ignored, and the
same three baseline failures (exit 101):

- `nav_bridge::tests::each_frame_hands_the_view_the_motion_and_passes_the_preferences_on`
- `msaa_tests::a_fresh_install_starts_in_black_and_saved_preferences_keep_their_theme`
- `viewport_tests::fullscreen_bar_clears_native_chrome_and_undo_redo_keep_working`

Separately, **#174** (`account_namespace_is_exclusive_until_its_owner_releases_it`)
passed, and **#193** (`guarded_control_capability_is_additive_and_pending_preserves_metadata`)
passed. `git diff --check 8c55da23..HEAD` passed and the branch is clean.

## Review fix 5

Each goal now has one incomplete flag for native response admission.
The waiver reader returns evidence or a read failure alongside its source
decision. A failed read affects goals linked through the decision's goal,
ticket, or requirement links; verified waivers from other decisions remain
available. The shared incomplete notice and ten-second retry remain in
effect, even when no ref moved.

Fallbacks checked in the inbox projection:

- A partial inventory or destination list, an unreadable goal definition, or a
  failed gate evaluation can still show descriptive data. They cannot authorize
  a response with missing input.
- Missing or malformed linked requirement, ticket, or decision definitions
  leave the affected goal incomplete, even when the fallback still lists the
  item or a pending request.
- Failed waiver provenance, unreadable current-destination history, and a
  failed closure/delivery/undo outcome read all mark the affected goal
  incomplete. An unrelated destination failure does not block responses to a
  fully read goal.
- A failed final ref probe or retained row without fresh evidence cannot
  authorize a response. Known absence (such as an unset destination or no
  historical outcome) still follows the normal flow.

Behavioral RED on clean `38ab6b63` (`p2-5-fix5-red.log`, exit 101): the
injected Git failure made the waiver evidence unavailable, but the affected
goal still admitted confirmation. The regression checks that another goal
still reaches response validation, then waits for recovery on unchanged refs
and records the affected goal's confirmation.

GREEN on clean `421227b3`: 13 inbox tests, two human-only tests, and
four budget tests passed. The budget fixtures used 64 Git spawns for
12 goals and 218 for 50, both under 250.

All other requested focused checks passed: goal (151), recording (172
and one ignored), Assistant guards (58), Tickets (123), UI
billing/account/recovery (88), default project (715 and 27 ignored),
MCP (14), strict project Clippy, wasm, attribution, and inventory.

Whole host ran once on clean `421227b3`: 841 passed, 1 ignored, and the
same three baseline failures (exit 101):

- `nav_bridge::tests::each_frame_hands_the_view_the_motion_and_passes_the_preferences_on`
- `msaa_tests::a_fresh_install_starts_in_black_and_saved_preferences_keep_their_theme`
- `viewport_tests::fullscreen_bar_clears_native_chrome_and_undo_redo_keep_working`

Separately, **#174** (`account_namespace_is_exclusive_until_its_owner_releases_it`)
passed, and **#193** (`guarded_control_capability_is_additive_and_pending_preserves_metadata`)
passed. `git diff --check f0aa6eef..HEAD` passed and the branch is clean.

## Review fix 6

Tests `39e10b0b`; fix `20225908`. Behavioral RED on clean `39e10b0b`
(`p2-5-fix6-red.log`, exit 101): the waiver cap, closure review I/O failure,
and malformed present history event all looked absent. The inbox regressions
also check that the unaffected goal remains eligible, the closure review
recovers on unchanged refs, and malformed events on either the goal or its
destination are incomplete.

### Read sites changed (20)

1. `git::text`: bounded evidence commands reject diagnostics and invalid UTF-8
   instead of accepting partial or lossy text.
2. `git::refs`: bounded inventories reject diagnostics and malformed ref rows
   instead of silently omitting unreadable refs.
3. `git::tree_entry`: bounded reads reject diagnostics even when stdout looks
   like an empty tree result.
4. `git::ref_target`: only the exact missing-ref exit status means absent.
5. `gate::waiver_reads_at`: a present undecodable decision reaches the inbox
   as a scoped error. The gate's normal waiver scan still ignores an invalid
   decision and keeps its existing verdict rules.
6. `gate::choice_is_person_made`: an over-cap history returns typed
   `ReadLimited` for the inbox; the foundation gate still receives `Ok(false)`.
   Missing provenance, malformed historical decisions, and unreadable actor
   evidence are also incomplete for the inbox.
7. `gate::prior_confirmation`: empty or malformed historical requirement
   evidence is incomplete for the inbox.
8. `gate::older_definition`: a present requirement with no readable history
   is incomplete for the inbox.
9. `gate::requirement_verdict`: historical limit verdicts and malformed
   present candidate requirements surface as read errors to the inbox. Gate
   callers retain the existing verdicts.
10. `check::exact_commit_at`: inbox evidence keeps Git errors and typed
    limits instead of collapsing them into an invalid commit diagnostic.
11. `check::measure_constraint_at` / `measure_native_design`: inbox reads
    distinguish an undecodable present design from a readable design the
    measurement does not cover. Normal measure and gate callers retain
    existing verdicts.
12. `actor::read_recorded_actor` / `store::commit_is_agent_authored_at` and
    the inbox undo reader: present malformed actor trailers are errors;
    legacy attribution behavior remains for the other callers.
13. `deliver::read_review_record`: the file-size limit is `ReadLimited`;
    malformed data and I/O stay errors; a verified difference in a ref,
    tree, or parent list is `Stale`.
14. `panel_goal::closure_claims`: malformed or nonregular present event
    entries fail the inbox scan; previous callers retain their scan rules.
15. `panel_goal::read_gated_closure` / `inbox_closures`: unreadable
    candidates, frozen-review I/O or limits, and malformed closure claims
    reach the incomplete path.
16. `panel_goal::read_closure`: malformed legacy review or measurement
    data, and a recorded measurement that cannot be reproduced, fail the
    inbox read rather than disappearing.
17. `deliver::receipts_at`: inbox history rejects malformed present event
    payloads, field shapes, and nonregular event files; decoded blobs are
    reused in that scan.
18. `deliver::verify_historical_receipt`: invalid receipt pins or wrong
    object kinds fail the inbox read.
19. `deliver::read_undo_history` / `receipts_at`: malformed commit IDs or
    a scan that cannot order verified receipts fail the inbox read.
20. `deliver::matches_text_revert`: diagnostics from bounded replay are
    errors rather than an ordinary nonmatching undo.

### Read sites deliberately left (12)

1. `tickets::work_items_inbox::load` already propagates repository open,
   inventory, and final-ref read errors; a ref mismatch still invalidates the
   entire sample. Per-goal errors already flow to the shared notice and retry.
2. `gate::inbox_tasks` / `read_task_refs` retain unreadable placeholders on
   definition parse or ID errors; the inbox already marks related goals
   incomplete. Unsupported task ref names do not identify a Work Item.
3. `kinds` recognizes a genuinely absent typed member (legacy requirement
   state or manual constraint, open choice, unset destination). Errors from
   present typed members continue through the inbox definition fallback.
4. `gate::open_decisions` and the inbox requirement/ticket/decision lookup
   still keep malformed related records visible and incomplete.
5. `gate::requirement_verdict` still reports known missing candidate input,
   known older/mismatched definitions, manual constraints, and unsupported
   readable geometry as verdicts rather than transient read failures.
6. `gate::older_definition` still accepts a positive exact blob match
   within the bounded prefix; it does not need the unseen history to prove
   that match. Known deleted versions and nonmatching typed identities are
   not evidence for the current choice.
7. `gate::choice_is_person_made` still rejects a verified agent-authored
   choice. That negative result is not a failed read.
8. `panel_goal` ignores activity outside the event namespace and carried
   events that are not new closures. A genuine mismatch or genuinely
   absent frozen review is not an I/O failure.
9. `panel_goal::read_closure` still rejects well-read records whose
   outcome, input pins, actor, or originating commit do not prove closure;
   it does not promote them to recorded outcomes.
10. `deliver::prepare_history_scan` and `inbox_history_items` already
    propagate history caps and Git errors. A complete index with no event
    path for the goal means no delivery activity.
11. `deliver::verify_historical_receipt` and `has_inverse_delta` still
    reject well-read receipts belonging to a different history, and
    proven non-inverse deltas (including unsupported nonexact binary
    replays). A failed Git or filesystem read remains an error.
12. `tickets::work_items_inbox::recorded_outcome` still sorts verified
    outcomes by their existing rules. If all reads succeed and none
    contain a verified outcome, the outcome remains absent.

### Verification

GREEN on clean `20225908`: 16 inbox tests, two human-only tests, and five
budget tests passed. The 12- and 50-goal inboxes took 64 and 218 Git
spawns, both below 250. Project unit, gate, goal, and closure tests passed
in both modes (452 default and 458 with `test-support`; 24 ignored in
each). Goal (151), recording (175 and one ignored), Assistant guards (58),
Tickets (123), UI billing/account/recovery (88), MCP (14), strict project
Clippy, wasm, attribution, and inventory all passed.

Whole host ran once on clean `20225908`: 844 passed, 1 ignored, and the
same three baseline failures (exit 101):

- `nav_bridge::tests::each_frame_hands_the_view_the_motion_and_passes_the_preferences_on`
- `msaa_tests::a_fresh_install_starts_in_black_and_saved_preferences_keep_their_theme`
- `viewport_tests::fullscreen_bar_clears_native_chrome_and_undo_redo_keep_working`

Separately, **#174** (`account_namespace_is_exclusive_until_its_owner_releases_it`)
passed, and **#193** (`guarded_control_capability_is_additive_and_pending_preserves_metadata`)
passed. `git diff --check 421227b3..HEAD` passed and the branch is clean.

## Review fix 7

The inbox explicitly opts its read handle into the incomplete-evidence
policy; a bounded read alone no longer selects that policy. Normal
foundation commands and history readers use their `421227b3` behavior.
The inbox still propagates history caps, I/O failures, and unreadable
present evidence to the scoped refusal and retry.

### Reverted non-inbox behavior (10 sites)

1. `Git::text` again accepts ordinary stderr on a successful command and
   decodes legacy-encoded output lossily.
2. `Git::refs` again uses the previous tolerant ref-list decoding.
3. `Git::tree_entry` again accepts ordinary stderr on a successful lookup.
4. `Git::ref_target` again treats an unsuccessful `show-ref` as no ref.
5. `deliver::read_review_record` again returns the previous `Invalid`
   errors for oversized reviews.
6. `deliver::read_review_record` again returns the previous `Invalid`
   error for a frozen ref, tree, or parent mismatch.
7. `deliver::matches_text_revert` again keeps the previous bounded replay
   status handling without a new stderr refusal.
8. `panel_goal::read_gated_closure` once again keeps and classifies a
   carried merge row in public closure evidence.
9. `panel_goal::read_gated_closure` once again classifies candidate read
   failures as malformed rows in public closure evidence.
10. `panel_goal::read_gated_closure` again classifies non-Git frozen
    review failures as stale rows in public closure evidence. Git errors
    already propagated at `421227b3`; that behavior remains.

Verified the gate, measurement, historical receipt, legacy closure, and
actor parsing changes already select their stricter branches only for
inbox reads. The two deferred trailer findings were left untouched.

Behavioral RED on clean `ec975935`, with production at `20225908`:
`p2-5-fix7-red.log` failed both bounded-history compatibility tests, and
`p2-5-fix7-red-closure.log` failed all three public closure row tests
(both exit 101). GREEN on clean `8c360b71`: all five regressions passed.

The 16 inbox tests, two human-only tests, and five budget tests passed.
The budget fixtures used 64 Git spawns for 12 goals and 218 for 50.
The full project crate passed in both modes (720 default and 729 with
`test-support`; 27 ignored in each). Goal (151), recording (175 and one
ignored), Assistant guards (58), Tickets (123), UI billing/account/recovery
(88), MCP (14), strict project Clippy, wasm, attribution, and inventory
all passed on `8c360b71`.

Whole host ran once on clean `8c360b71`: 844 passed, 1 ignored, and the
same three baseline failures (exit 101):

- `nav_bridge::tests::each_frame_hands_the_view_the_motion_and_passes_the_preferences_on`
- `msaa_tests::a_fresh_install_starts_in_black_and_saved_preferences_keep_their_theme`
- `viewport_tests::fullscreen_bar_clears_native_chrome_and_undo_redo_keep_working`

Separately, **#174** (`account_namespace_is_exclusive_until_its_owner_releases_it`)
passed, and **#193** (`guarded_control_capability_is_additive_and_pending_preserves_metadata`)
passed. `git diff --check 20225908..HEAD` passed and the branch is clean.

## Merge of fb34ac24

Merge `0f491b8e` has first parent `8c360b71` and second parent
`fb34ac24be380914ea47a1aa6bb16d76acb20c3b`. The merge base was `11d9d686`.

- `desktop/SOURCES.tsv`: kept the union of the parent inventories, including
  W11's goal row and Plan 2's inbox rows; preserved provenance and recomputed
  working hashes from the merged files.
- Save As retains W11's pre-picker ownership check and Task 4's destination
  checks after the picker (including paused recovery and reserved paths).
  Task 4's control routing is unchanged.
- Quit waits for saves, their recordings, and admitted publications. The
  Task 4 bound-save path now starts recording before the close callback can
  resume Quit; Quit also reaps an admitted Task 5 inbox response worker.
  A finished publication deferred for checkout verification does not hold Quit.
- W11's cancellation feedback remains scoped to the original checkout,
  design, and account. The merge retains the changed-design delivery notice
  and the typed recovery guard.

Verification logs use the `p2-merge-fb34ac2-` prefix. W11 test names in the
merged source do not contain a literal `w11`; the focused commands use the
actual restore, caption-Quit, record-Quit, and Save As test names.

On clean `0f491b8e`, the six W11 filters had 10 passing test runs.
Task 4 save routing (16), Task 5 inbox (16), human-only (2), budget (5),
Tickets (128), Work Items (192 passed, 1 ignored), Assistant write guards
(58), and the seven formal UI suites (119) passed. Inbox Git spawns
remained at 64 for 12 goals and 218 for 50. Bundle `--check`, attribution
(15), and inventory (1,327 rows, 1,324 checked, no stale hashes or changed
verbatim files) passed.

The full project crate passed in both modes: 737 default and 745 with
`test-support`, with 27 ignored in each. MCP (14), strict project Clippy,
and wasm passed. Whole host ran once: 851 passed, one ignored, and the
same three baseline failures (exit 101):

- `nav_bridge::tests::each_frame_hands_the_view_the_motion_and_passes_the_preferences_on`
- `msaa_tests::a_fresh_install_starts_in_black_and_saved_preferences_keep_their_theme`
- `viewport_tests::fullscreen_bar_clears_native_chrome_and_undo_redo_keep_working`

Separately, #174 and #193 both passed. The worktree is clean, and
`git diff --check` passed against both parents. No follow-up commits
or rulings were needed.
