# Plan 3 final review — combined scoped re-review of final fix 2 (batches A–E)

Committed SHAs only in `/home/hyjing/Code/intgral/intcad-client-work-items-t2fix` (`git show` /
`git diff` / `git grep`); never the working tree; no builds, tests, edits, git state changes, GitHub
writes or subagents.

Range: `git diff 50a9b3cb 57c8145d` (diff at `…/evidence/review-p3-final-fix2.diff`). The ten items of
your previous re-reviews were done as five small batches (briefs `…/p3-batch-{A..E}.md`, rules
`…/p3-batch-common.md`; logs `…/evidence/p3-batch{A..E}-*.log`):
- A `7cb520e8` → `eba1933b`: every option its own Tab stop (Enter selects); undo shows the one restorable
  earlier version (native accepts the first parent only); a stalled continuation → Stopped + "Let the
  assistant continue".
- B `bb447309` → `f504f1cb`: the conflict action posts only the continuation; "Review work" from the gate's
  `ready_for_human_acceptance()`; `review_open` cleared on page reset.
- C `9a51eac4` → `0fc25553`, `910f4e1c`: an unreadable item makes the bound goal's row incomplete (handler and
  readiness refuse together); the legacy chat card uses the reopen path; a `page_open` flag ignores a
  late `ready` after close.
- D `e846ac6d`, `008de20d` → `c566f14c`: contribution planned with the goal's design; a refusal after the
  contribution ref is published reads back (never "no effect"); admission rechecked right before the
  delivery commit object and right before installation.
- E `671e94d7` → `57c8145d`: partial delegation keeps the request and ids (idempotent resubmit) and says what was
  recorded; queued choice continuations merged, deadline on every path.

**Convergence rule:** this is the last re-review round of Plan 3. Report as **Blocking** only what breaks
the floor (the assistant writes what no person confirmed, writes after sign-out / revocation, closes or
delivers without measured passes or an exact-tree waiver, goal work leaves outside acceptance, a false
"nothing changed / done", identifiers or raw errors in normal text) or would make the panel design §8
journey impossible without instructions (a dead end on the main path). Everything else goes under
**Checklist** — it will become an issue, not another fix round.

Output under 10 lines, **Blocking** / **Checklist**, then exactly one line:
`FINAL P3 <Boundary|Integration> (fix 2): ready for Plan 4` or
`FINAL P3 <Boundary|Integration> (fix 2): blocking remain — <list>`.
