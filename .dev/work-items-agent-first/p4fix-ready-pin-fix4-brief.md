# Assistant Work Items route — batch 4a (floor: the turn pin), then later 4b (integration)

Same rules as the earlier ready-pin briefs (worktree `/home/hyjing/Code/intgral/.worktrees/client-154-ready-pin`, branch
`fix/work-items-ready-pin`, head `7d4ed430`, pushed as PR #266 — add commits, never amend). Logs
`…/evidence/p4fix-readypin4a-{red,green}-<short sha>.log` (first line SHA, `--- dirty: 0`, last line `EXIT=<n>`; RED runs
each new test by name on a clean commit). GREEN: new tests, `goal_tests`, `work_items_record_tests`, `window_work`,
wasm check, attribution. **Do only 4a now.** 4b comes in a later message once PR #268 is merged into `develop`.

## Focused L3 check of 3a (request changes) — floor: a person's edit must never be recorded as the Assistant's
1. `agent_chat/acp_client.rs:758–765` + `agent_chat/host_bridge.rs:304–314`: after a person edits during a turn, the
   Assistant's next ordinary CAD call starts from the live revision, and **even a read-only inspection** advances the
   Work Items pin to that revision; a later save can then record the person's edit as the Assistant's.
2. `agent_chat/host_bridge.rs:576–583,613–642` + `agent_chat/acp_client.rs:824–825,1303–1307`: `WORK_CHANGED` counts as a
   possible effect; after the first save correctly refuses, the next UI poll can adopt the person's revision via
   `ours_pending`, and a same-turn retry can write it.
Reviewer's simpler design (do this): **keep the pin on the window thread; advance it only when an Assistant command's
actual pre-execution revision equals the pin, to that command's post-execution revision; remove the polling fallback
(`ours_pending` adoption).** Reads that change nothing do not move it; a refused call (incl. `WORK_CHANGED`) never moves
it. Once a person's edit has left the pin behind, every later Assistant save/write in that turn is refused with the
existing "changed" words and writes nothing; the next turn re-pins at its start (as the inherited lane does).
Tests first: (a) person edits, then the Assistant inspects (read-only), then saves → refused, nothing recorded; (b) first
save refused after a person's edit, a UI poll, then a same-turn retry → still refused; (c) the Assistant's own several
CAD edits in a row, one failing, then save → recorded as the agent (no false refusal); (d) next turn after a person's
edit → re-pinned, the Assistant's save works.

## Return (≤ 8 lines)
Commits; RED/GREEN log paths with last lines; what changed (file:line); `Simpler alternatives:`.

---
# Batch 4b — integration with develop (after #268) + one 4a follow-up

PR #268 is merged: `origin/develop` = `2a16c393`. Same rules; logs `…/evidence/p4fix-readypin4b-{red,green}-<short sha>.log`.
1. **Merge** `origin/develop` into `fix/work-items-ready-pin` (a merge commit; no rebase). The only textual conflict is
   `desktop/SOURCES.tsv` (hash rows): resolve by recomputing the rows for the merged files the same way you did before
   (never hand-guess hashes); the attribution test must pass. Commit the merge on its own.
2. **Adapt the tests #268 changes:** #268 makes a manual Open Assistant press during a live hand-off attempt return busy;
   the tests that open right after `delegate()` (final review: `goal_tests.rs` ≈10472, ≈10567, ≈10805 before the merge)
   must use #268's automatic-open path (its `auto_open_assistant_action` helper, which carries the attempt id), and the
   test near ≈10672 must check the send result instead of ignoring it (so a refused non-built-in binding is not masked).
3. **4a follow-up (L3, floor-neutral, route-critical):** after 4a a successful Work Items **save** advances no pin, so the
   Assistant's later Work Items calls in the same turn are refused until the next turn — this would stall the real flow
   (start copy → edit → save → record/check in one turn). A successful Work Items write by the Assistant that changes the
   design or switches to another design (save; starting/opening a contribution copy) must advance the turn pin to the
   resulting stamp, exactly as its own CAD results do (only when the pre-call stamp equals the pin). Tests first: one
   turn: hand-off → create ticket → start contribution copy → CAD edit in the copy → save → a following Work Items read
   and write are admitted and recorded as the agent; the same with a person's edit between the save and the follow-up →
   refused, nothing written.
4. **Small:** assert the packaged `session/new` payload itself names only offered tools (final review: the test checks a
   helper); pin one validated Assistant label at binding instead of recomputing it per call (`dispatch.rs` ≈664).
Order: merge commit → tests (RED on a clean commit, items 2–4) → fix → GREEN. GREEN must contain: new tests,
`goal_tests`, `work_items_record_tests`, `window_work`, every `tools/work-items-browser/check-*.mjs` once,
`build.mjs --check` (with `--mastra /home/hyjing/Code/intgral/.dev/work-items-tickets-evidence/mastra`), wasm check,
attribution. Return ≤ 10 lines ending with `Simpler alternatives:`.
