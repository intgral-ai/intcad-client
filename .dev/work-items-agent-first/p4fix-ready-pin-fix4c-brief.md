# Assistant Work Items route — batch 4c (floor fixes after the scoped L3 re-check of 4a+4b)

Same rules as the earlier ready-pin briefs (`p4fix-ready-pin-brief.md`, `-fix2`, `-fix3`, `-fix4`): worktree
`/home/hyjing/Code/intgral/.worktrees/client-154-ready-pin`, branch `fix/work-items-ready-pin`, head `5b4a7d4a` (clean,
pushed as PR #266 — add commits, never amend or rebase). Logs
`/home/hyjing/Code/intgral/.dev/work-items-agent-first/evidence/p4fix-readypin4c-{red,green}-<short sha>.log`: first line the
full SHA, second `--- dirty: 0`, last line exactly `EXIT=<n>`; RED runs every new test by name on a clean commit. GREEN
contains: the new tests, `goal_tests`, `work_items_record_tests`, `window_work`, every
`desktop/packages/assistant-web/tools/work-items-browser/check-*.mjs` once, `build.mjs --check --mastra
/home/hyjing/Code/intgral/.dev/work-items-tickets-evidence/mastra`, the wasm check, attribution. Rust from `desktop/`:
`direnv exec . build-env cargo test -p solidcraft <filter>`. No push, CI, GUI, VMs, other checkouts or subagents.

Floors: a person's edit is never recorded as the Assistant's work; an explicitly revoked admission (account change,
sign-out, Tickets closed/off, page reset, another binding) never comes back for the old turn; only this window's
built-in Assistant acts; nothing written when refused; plain words.

## Scoped L3 re-check of 5b4a7d4a — Request changes (fix all three)
1. **Person's edit during recording.** `save_job.rs:632–640,1277–1301` + `control.rs:3075–3081,3159–3162`: after the
   disk save, while recording runs, a person can edit; even `EarlierVersionRecorded` advances the pin to the **live**
   revision, so a later Assistant save can record the person's edit as the Assistant's. → Capture the **exact
   post-save stamp** when the save is adopted and carry it through recording; advance the pin only to that stamp (and
   only if the pre-call stamp equalled the pin, as now). A person's edit at any point after it leaves the pin behind.
2. **Copy readiness can revive a revoked turn.** `dispatch.rs:524–534,1627–1637` + `tickets.rs:615–626`: copy readiness
   follows the next nonzero admission and overwrites the expected account epoch; explicit revocation does not clear the
   flag, so closing and reopening Tickets while waiting can reauthorize the old turn.
3. **Unverified copy follow.** `documents.rs:338–343,550–566` + `dispatch.rs:1621–1637` + `acp_client.rs:1276–1305`:
   `open_tab` can return success although the switch was blocked; both follow flags are armed before the rebinding
   succeeds; the backend adopts the next document identity without checking it is the intended copy.

## Do (the reviewer's simpler design)
- Replace both follow booleans (`follow_copy`, `follow_copy_readiness`) with **one verified copy transition** recorded
  when the Assistant's own contribution-copy open succeeds **and** the rebinding succeeded: it holds the original turn,
  the binding, the account epoch and the destination copy's exact document identity. The running turn follows only a
  document whose identity equals that destination, under the same binding and account epoch; then the transition is
  consumed. Any revocation (account change, sign-out, Tickets closed/off, page reset, rebinding), a blocked switch, a
  failed open or a different document invalidates it, and the turn ends as before (no follow, no readiness re-pin).
  `open_tab` must report a blocked switch as not opened.
- Item 1 as above (exact post-save stamp carried through recording).
- Checklist (small, same batch): the post-save test must edit **while recording is outstanding**, not only after it
  completes; the public `admit_agent` override must not take precedence over the binding's pinned label in production
  (restrict it to test support or remove it).

Tests first (native harness, real paths): (a) Assistant save → person edits while recording is outstanding → recording
finishes → a later Assistant save/write in the turn is refused, nothing recorded; (b) the Assistant opens its copy and
waits for the copy's readiness → close and reopen Tickets (and separately: account change) → the old turn stays refused;
(c) the copy open is blocked / the switch fails / a different design becomes active → the turn does not follow it and
ends; (d) the normal one-turn flow (hand-off → ticket → copy → CAD edit → save → follow-up read and write) still works
and is recorded as the agent.

## Return (≤ 10 lines)
Commits; RED/GREEN log paths with last lines; what changed (file:line); `Simpler alternatives:`.
