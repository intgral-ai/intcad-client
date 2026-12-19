# Plan 2 Task 3 — independent task review (Spec + Quality)

Read-only review of committed revisions. No builds, tests, edits, git state changes,
GitHub writes or subagents. Checkout to read from:
`/home/hyjing/Code/intgral/intcad-client-work-items-t2fix` (branch
`feat/work-items-agent-first-p2t3`; the implementer has finished; nobody writes there
during the review). Use `git show`, `git diff`, `git log`, `git grep` on the SHAs below.

## What was done

- Assistant branch `feat/work-items-agent-first` = `f35365db` (Plan 1 + Plan 2 Tasks 1–2,
  each independently reviewed).
- Foundation (#145) final-reviewed candidate `43c57e2e…` → merged as `0ff188b6`
  (first parent f35365d, second 43c57e2), then 14 follow-ups up to `c765e765`.
- The foundation then took `develop` `c85706d` through #101 (`da21c3d6`) as
  `11d9d686…` (seat-B reviewed: no open P1/P2). Replayed onto the Task 3 branch as a
  second merge: **`cf83e98e1a597df695a5f73e306cba39a9710ee2`** (parents c765e765,
  11d9d686), no follow-ups. This is the revision under review.

Inputs:
- Plan: `/home/hyjing/Code/intgral/.dev/work-items-agent-first/2026-12-12-agent-first-plan-2-window-route.md`
  — Global Constraints, Review Focus, Task 3, and the "Controller notes" bullets that
  name Task 3 (trailers field, SOURCES union, merge direction / no duplicate test
  names, no `.keep()`, signed-in fixtures with the foundation's rollback assertions,
  `RECORD_COMMANDS` classification, guard delete behaviour). The "Keep Tickets off by
  default" constraint is superseded: Tickets entry shown by default, panel not opened.
- Implementer's report: `/home/hyjing/Code/intgral/.dev/work-items-agent-first/evidence/p2-3-report.md`
  (incl. "Replay onto 11d9d68"); logs `evidence/p2-3-*.log` (first line = tested SHA,
  last = `EXIT=<n>`).
- Diff of what the Assistant branch adds on top of the foundation:
  `evidence/review-p2t3-f35365d..cf83e98.diff` (= `git diff 11d9d686 cf83e98e`, dist
  excluded; ~23k lines) and `evidence/review-p2t3-summary.txt` (first-parent log).
  Merge resolutions: `git show --remerge-diff 0ff188b6` and `… cf83e98e`.

Controller already verified: clean tree; 55 + 21 logs on commit SHAs; ledger union
1,323 rows; no duplicate test names in the three files; `every_record_command_is_classified`
passes; budgets max 240 spawns at 50 items, typed `ReadLimited` on oversized history;
project 712/721; whole host 810 + exactly the 3 long-known failures; `7c49c71b`
(gate / open_decisions now reach the guarded-unsupported reply once registered — not a
sign-in change). Pre-existing, not Task 3: `solidcraft-ui-egui --lib` unit tests do not
compile on `develop` itself (`account/tests.rs`, `agent_chat/tests.rs`,
`predict_tests.rs` were never published — INT-1501 "frozen production source").

## Check

Spec (does cf83e98 do what Task 3 and its controller notes ask, nothing less):
1. Both histories retained; no foundation rule weakened: `Git::operation`, bounded
   reads, expected-old ref updates, `RecordedNeedsRecovery`, typed page errors, actor
   trailers, the integrated test-support spawn counter only (no second counter).
2. `window_budget_12_and_50` covers gate, close, delivery, inspect, open decisions and
   confirmation across linked goals; asserts `spawns <= 250`; over-limit history is a
   typed refusal, never a partial list reported as complete.
3. Batching reuses immutable facts **within one operation only**; facts are cleared or
   re-read under the writer lock; line-ending handling preserved; journal, installed
   files and exact destination verified before success (`c04c7fde`, `b2ddfd73`,
   `4ba952c9`, `a7f8dd10` — the "proved expected-tip moves" and batched ref
   verification especially: can a batched read let a stale ref pass an expected-old
   check?).
4. Controller notes: `trailers` in the foundation's `panel_goal::Request` test; no
   `.keep()` / `into_path()` / `mem::forget` on a scratch folder; every guard bound to a
   named variable that outlives its last use; signed-in fixture hosts kept together with
   the foundation's rollback assertions (no fallback to unsigned `Host { enabled: true }`);
   every command the Assistant branch registers classified in `RECORD_COMMANDS`
   (unclassified `ticket.*`/`goal.*`/`work_item.*` = write; gate/open_decisions read;
   `work_item.fetch` write); SOURCES rows = union, hashes recomputed.
5. Sign-in boundary: signed out, no Assistant/MCP write to tickets, goals or Work
   Items succeeds; the generic write lock stays closed; nothing in the merge opens a
   desktop route to `intcad_project::command::execute` (that is Tasks 6–7).

Quality (independent of the spec): correctness of the merge resolutions, dead or
duplicated code left by the merge, test adaptations that weaken an assertion (compare
each adapted test against both parents — `dcd0156e`, `81b5ff00`, `a8883b1f`,
`e7fd91f5`, `7c49c71b`, `9f2ec4db`, `7e99d8f8`), and the host `control` filter that
failed once in parallel "involving the shared Tickets preference" and passed serially
(is it a test-isolation bug the merge introduced, and does it hide a real ordering
problem?).

Rating: P1/P2 = a safety floor broken (signed-out write, generic write lock opened,
waiver transferred, Git terms or raw errors shown), data lost or hidden, a false
statement to the person, or a dead end, reachable without Git tools or a millisecond
crash window; otherwise P3.

## Output

Under 25 lines: Spec verdict, Quality verdict, findings with `path:line` at cf83e98 and
rating, then exactly one line:
`FINAL P2T3: no open P1/P2` or `FINAL P2T3: open P1/P2 remain — <list>`.
