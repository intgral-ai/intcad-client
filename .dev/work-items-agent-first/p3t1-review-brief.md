# Plan 3 Step 0 + Task 1 — independent task review

Read-only review of committed revisions in
`/home/hyjing/Code/intgral/intcad-client-work-items-t2fix` (branch
`feat/work-items-agent-first-p2t3`). The implementer continues on later tasks in the same
checkout: **use only `git show` / `git diff` / `git grep` on the SHAs below, never the
working tree.** No builds, tests, edits, git state changes, GitHub writes or subagents.

## Under review

Range **`aa37afbc..eb1d7414`** (aa37afbc = reviewed Plan 2 head): `937904f6` test +
`2a750d95` fix (Step 0: restore non-route delivery refusal precedence, `deliver.rs`);
`4004b1ae` test + `8ceb09c5` fix (Task 1: explain Work Items failures, preserve recovery
actions); `3c799d0d` test + `d345b294` fix (native setup refusal paths → technical
details); `eb1d7414` test-only (replaces a native source-text assertion with browser
coverage). 20 source files +427/−128 plus the rebuilt page bundle. Diff (bundle excluded):
`…/work-items-agent-first/evidence/review-p3t1.diff`. Brief `…/p3t1-brief.md`; plan
`…/2026-12-12-agent-first-plan-3-panel.md` (Global Constraints, Review Focus 3, Task 1,
owner decisions at the end); panel design
`/home/hyjing/Code/intgral/.dev/work-items-panel-design/2026-12-12-work-items-panel-design.md`
§4.9, §5, §6a; report `…/evidence/p3-1-report.md`.

Controller verified: clean tree at eb1d7414; 39 logs on SHAs; RED on 937904f6, 4004b1ae
(native + browser), 3c799d0d; GREEN: closure 21, save regressions 3, baseline dialog,
browser EN/ZH ×3; goals 186, record 188, tickets 137, work items 205, `window_work` 67,
UI 119, project 738/747, MCP 14, clippy, wasm, bundle, attribution, inventory. Whole host
was run at d345b294: 893 + the three long-known failures + **one more**:
`assistant_web::goal_tests::an_unverified_notice_and_its_hold_outlive_a_newer_delivery`
(a foundation test); `eb1d7414` then changed that test ("obsolete source-text assertion
replaced by browser coverage"; its native regression passes at eb1d7414).

## Check

1. **eb1d7414:** the foundation guarantee that test protected — an unverified result's
   notice and its save hold outlive a newer delivery — is still asserted somewhere with
   the same strength (native behaviour, not only a rendered string). If the guarantee
   itself changed, that is blocking.
2. Step 0: non-route delivery reports the same refusal as at `43241f4d` when both the gate
   and the closure fail; the route keeps the single locked gate.
3. Task 1: the file's outcome and whether its version was recorded are stated separately
   and truthfully in every path (saved + recorded; saved, not recorded; could not verify;
   disk failure; worker lost) — never "unchanged" / "nothing changed" without proof, never
   an implied rollback; Retry reaches the original native worker and records once; Recover
   stays reachable; one primary action; goal failures on the card, project failures in the
   top banner; React never parses raw messages.
4. Text: no Git terms, ids, paths or raw errors outside collapsed copyable details, EN and
   ZH; signed out stays read-only; drafts and archived bytes kept.
5. Simplicity: a second mechanism next to an existing one (the foundation's scoped notice
   slot, "busy with a confirmed change", Recorded/Uncertain read-back), or anything that
   can be deleted.

Output — three lists with `path:line` at eb1d7414: **Blocking** (a floor broken, a false
statement, data lost or hidden, a dead end, Git terms/raw errors in normal text —
reachable by a person without Git tools), **Checklist** (everything else),
**Simpler**. Under 20 lines, then exactly one line:
`FINAL P3T1: no open blocking P1/P2` or `FINAL P3T1: blocking P1/P2 remain — <list>`.
