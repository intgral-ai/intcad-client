# Plan 2 Task 6 — run project actions in the bound window

Base `0f491b8e`, branch `feat/work-items-agent-first-p2t3`.

## Tests and commits

- `d3b729c8`: the signed-out request enters the real chat pump. Its first
  clean run returned “not a command” instead of `AUTH_REQUIRED`; 36
  existing cases passed (`p2-6-red.log`).
- `f8ac09c1`: clean RED for contribution, delivery, Decision, and
  partial-clone reads as well as sign-in. All five stopped at the
  unregistered command, with 36 other passes (`p2-6-red-actions.log`).
- `676eb55d`: the test-ready native route, workers and completion.
- `3cda4981`: pin the review before approval, check sign-in before showing
  approval, and keep command responses limited to chat-facing fields.
- `e489d5ce`: stop new admission during Quit and refuse malformed item
  parameters or incomplete gate responses.
- `e3aa9698`: keep the request carrier's native fields out of its wasm
  initializer as well as out of the wasm type.

The live-pump sign-in test checks the exact sentence and `AUTH_REQUIRED`,
then compares ref output, the item's tree entries, and working status byte
for byte. With a signed-in window and bound goal, the same command records
a real comment. The partial-clone fixture checks a promisor configuration
and a typed incomplete read. Contribution verifies the new worktree,
open design, invalidated old binding, and a subsequent command. Delivery
tests a moved target, dirty in-memory design, and clean installation and
reload. The Decision fixture checks that a volume miss leaves a recorded
Decision and no delivery. The phase fixture records a different
destination on the enclosing goal and rejects a tool-supplied target.

## Controller requirements and self-sweep

- **Live sign-in guard and generic hold:** `desktop/crates/ui-egui/src/agent_chat/mod.rs:3103`
  takes the dedicated native request through `execution_guard::check_application`
  before approval. `desktop/crates/ui-egui/src/work_items_session/dispatch.rs:276`
  goes through `admit` again when the request is applied. The generic
  `hold_record_write` (`desktop/crates/ui-egui/src/control.rs:1037`)
  is unchanged. Raw execute and batch parameters cannot select the
  dedicated adapter.
- **Classification:** `desktop/crates/project/src/command/mod.rs:79` is
  the source of read/write policy. `gate` and `open_decisions` are reads,
  `fetch` is a write, and unknown record commands are writes. MCP uses
  the same table (`desktop/crates/mcp/src/document_guard.rs:104`);
  hold tests also cover save and contribution through wrappers.
- **Authority and pins:** `desktop/crates/ui-egui/src/work_items_session/dispatch.rs:259`
  captures the native lease, document stamp and current review or
  integration pin before approval. Checkout identity and the active
  branch are checked before use. Agent identity and project come from
  the lease. `desktop/crates/project/src/work_items/store.rs:671`
  inherits the recorded enclosing destination under the writer lock
  and pins it when creating a phase.
- **Durable release:** `desktop/crates/ui-egui/src/control.rs:2871`
  refuses a controlled request without its existing bridge journal
  carrier. Known pre-dispatch refusals settle as `NoEffect` or release
  through the original request; uncertainty is never reported as a
  successful write. The live-pump fixture uses the local test window;
  it does not exercise a paid transport end to end.
- **Unreadable evidence:** `desktop/crates/project/src/command/mod.rs:158`
  bounds the dedicated read scope only. The worker refuses partial
  clones before evidence reads; the read commands also disable transport
  protocols. `desktop/crates/ui-egui/src/work_items_session/dispatch.rs:739`
  refuses listed parse errors and incomplete evidence instead of
  projecting a successful empty answer. The strict scope propagates
  bounded Git failures and uses strict gate and receipt readers.
  An omitted integration item selects the bound goal; a malformed
  supplied item is refused.
- **Foundation behavior and scoped results:** non-route commands retain
  their original executor, read mode, and default goal creation path.
  `desktop/crates/ui-egui/src/tickets.rs:666` keeps admitted writes in
  Quit's wait. Existing W11 cancellation handling is unchanged. Delivery
  keeps install paths in native reconciliation
  (`desktop/crates/ui-egui/src/tickets.rs:735`), uses the original
  account epoch and checkout for notice and reload, and never returns
  install paths in chat. Contribution binds only after the design is open
  (`desktop/crates/ui-egui/src/work_items_session.rs:636`).
- **Production readiness:** no production adapter marks a request as
  dedicated. `desktop/crates/ui-egui/src/work_items_session/dispatch.rs:202`
  is always false without `test-support`, and remains false under that
  feature unless the native test fixture explicitly enables it. Task 7
  owns the tool adapters; Plan 3 owns readiness.

## Final verification

All final logs were taken on clean `e3aa9698`. The `window_work` filter
passed all 42 cases, including the live chat refusal and signed-in
write. Task 5 inbox budgets remained 64 Git spawns for 12 goals and 218
for 50. Command classification, MCP hold/document guard (13), record
(179 passed, one ignored), Assistant guards (58), Tickets (128),
Work Items (195 passed, one ignored), goal (159), contribution (12),
and the seven formal UI suites (119) passed.

The full project crate passed with 737 default and 746 `test-support`
passes, 27 ignored in each. MCP (14), strict project Clippy, wasm, bundle
`--check`, attribution (15), and inventory (1,329 rows, 1,326 checked;
zero stale hashes or changed verbatim files) passed.

Whole host ran once: 857 passed, one ignored, and the same three
baseline failures (exit 101):

- `nav_bridge::tests::each_frame_hands_the_view_the_motion_and_passes_the_preferences_on`
- `msaa_tests::a_fresh_install_starts_in_black_and_saved_preferences_keep_their_theme`
- `viewport_tests::fullscreen_bar_clears_native_chrome_and_undo_redo_keep_working`

#174 and #193 both passed. `git diff --check 0f491b8e..HEAD` passed, and
the branch is clean. No controller ruling was needed.

## Review fix 1

Clean test commit `1cc9db16` (production `e3aa9698`) reproduced all five
P2s in six behavioral failures, with 41 passing cases
(`p2-6-fix1-red.log`, exit 101).

Fix `bba5d7b3`:

1. A dedicated window edit now preserves Decision `resolves` edges and
   existing `requires` and `parent` edges. It refuses edits to confirmed
   requirements and checks that the tip used for the policy check is
   also the tip pinned for the write. The person gets directions to
   decide in Tickets. The ordinary project and person edit paths keep
   their existing policy. The live fixture starts from a passing gate,
   records an open Decision, and verifies that a detach attempt leaves
   the gate blocked and the project refs and files unchanged.
2. A phase approval captures the enclosing goal's recorded destination
   with one bounded local blob read. The worker compares it before
   writing, and the project store checks it again under the writer lock.
   The redirect fixture makes an actual person-authored change while
   the approval waits and checks that no phase ref was created.
3. Contribution creation and design opening are distinct outcomes.
   The branch and worktree remain an effect if the design cannot be
   decoded or opened. The reply reports the created copy and gives the
   Tickets open path in words; the current chat shows the same notice.
   The test verifies the registered copy on disk and the unchanged
   original binding.
4. Switching designs records the approval's original checkout,
   design and account in W11's cancellation store before the chat
   declines its waiting requests. The fallback apply check records
   the same scoped notice if it detects the switch first. The fixture
   verifies that the notice is visible only in the original design
   and account, and that no ref changed.
5. Gate refusal distinguishes a Decision awaiting a person, work
   still to integrate, and a measurement that needs a Decision.
   Ticket IDs are kept in both the gate response and refusal. Where a
   Decision and an unintegrated ticket coexist, the refusal names both.

The checked-out task publication P3 was left unchanged. The existing
panel publication refuses a checked-out task, and the generic task
publication result carries no install paths. Supporting a guarded
install and reload here would require a separate native result and
reconciliation change.

Clean `bba5d7b3` passed all 47 `window_work` cases and the separate
live-pump sign-in check. Task 4 (16), inbox (16), human-only (2), and
budget (5) passed. The inbox still used 64 Git spawns for 12 goals and
218 for 50. Record (179 passed, one ignored), Assistant guards (58),
Tickets (128), Work Items (196 passed, one ignored), goal (163), and
contribution (13) passed, as did bundle, attribution, and inventory.

The seven formal UI suites passed (119). The full project crate passed
with 737 default and 746 `test-support` passes, 27 ignored in each.
MCP (14), strict project Clippy, and wasm passed.

Whole host ran once on clean `bba5d7b3`: 862 passed, one ignored,
and the same three baseline failures (exit 101):

- `nav_bridge::tests::each_frame_hands_the_view_the_motion_and_passes_the_preferences_on`
- `msaa_tests::a_fresh_install_starts_in_black_and_saved_preferences_keep_their_theme`
- `viewport_tests::fullscreen_bar_clears_native_chrome_and_undo_redo_keep_working`

#174 and #193 both passed. `git diff --check e3aa9698..HEAD` passed
and the branch is clean.

## Review fix 2

Clean `61acc630` reproduced the three findings against production
`bba5d7b3`: the contribution instructions were absent after returning
to the original design, an unapproved comment had the confirmed-change
notice, and a satisfied gate with no confirmed requirement returned
`RESULT_UNVERIFIED` on closure. The filter had 46 passes and three
failures (`p2-6-fix2-red.log`, exit 101).

Implementation `49422058` was simplified by `18c4e134` and `f7d6ab11`.
The existing W11 viewport notice now reads one latest outcome per
checkout, design, and account. A later outcome replaces the earlier
one in that scope. There is no second notice store or chat-only path
for these outcomes. The panel confirmation clears its prior notice
by its exact typed scope key; the recovery guard remains unchanged.

- Contribution completion retains the checkout, design and account
  captured at admission. If its chat turn cannot show the result, the
  original design shows the created-copy notice and Tickets reopening
  instructions. The notice is dismissible and remains available to the
  originating account after an account switch. It does not appear in
  the destination tab or for another account.
- An unapproved Assistant request gets its own dismissal notice in
  English and Chinese. It says the request was not carried out after
  switching designs and can be asked again. Panel-confirmed operations
  retain the W11 wording and its existing dismissal behavior.
- Closure and delivery check the confirmed requirement count after a
  complete, current, satisfied gate. Zero returns the specific Tickets
  confirmation instruction before any write. The gate response also
  includes the count; a missing or malformed count is incomplete.

Clean `f7d6ab11` passed all 49 `window_work` cases, the separate
live-pump sign-in check, Task 4 save routing (16), and Task 5 inbox
(16), human-only (2) and budget (5) filters. Inbox Git spawns stayed
at 64 for 12 goals and 218 for 50. All seven formal UI suites passed
(119), including `locale_ids`, `notice_words`, and the recovery guard.
Bundle `--check`, attribution (15), and inventory passed; all 1,326
checked source hashes matched.

Record (179 passed, one ignored), Assistant guards (58), Tickets (128),
Work Items (196 passed, one ignored), goal (165), and contribution (13)
passed. The default project crate passed (737, 27 ignored), as did MCP
(14), strict project Clippy, and wasm.

Whole host ran once on clean `f7d6ab11`: 864 passed, one ignored, and the
same three baseline failures (exit 101):

- `nav_bridge::tests::each_frame_hands_the_view_the_motion_and_passes_the_preferences_on`
- `msaa_tests::a_fresh_install_starts_in_black_and_saved_preferences_keep_their_theme`
- `viewport_tests::fullscreen_bar_clears_native_chrome_and_undo_redo_keep_working`

#174 and #193 passed. `git diff --check bba5d7b3..HEAD` passed and the
branch is clean. Final rerun logs use `p2-6-fix2-*-scoped.log`.
