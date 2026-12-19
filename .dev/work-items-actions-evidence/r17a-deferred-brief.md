# R17a — a deferred result still owns its project (after the regression fix)

Checkout `/home/hyjing/Code/intgral/intcad-client-work-items-actions` only, branch
`feat/work-items-desktop-actions`, clean at `a19753b0f0a1f18f6752db8ad259b3c35c171772`
(`<base>` = your `5ece806` plus the reviewed "Git too old" task cherry-picked on top:
project-crate `git.rs`/`store.rs`/`situation.rs`, `command/work_items.rs`, the New
Project dialog and its tests; nothing in your files). Same implementer; fence and
process as in `r17a-regress-brief.md`. Logs `r17-a-deferred-*.log`; append "Deferred
results" to `r17-report.md`.

## Scoped re-review at 5ece806 — what stands

Regression ADDRESSED (Unknown keeps state; setup error cleared only by
`project_changed` or proven retirement). Holds across replacement, tri-state
`RootKey::verify`, no per-frame disk I/O (one 500 ms probe, cached by open-path set),
older-account warning counted in overflow: all ADDRESSED. Single RootKey constructor,
cross-root refusal before Git, typed constructors + guard, epoch ordering, notice
lifetime rules: hold. Work Items actions, record spawn, admitted scans and completions
re-verify identity synchronously.

## Open findings (verbatim)

New findings: P2 deferred started results are not owners — `goal.rs:75,102-119,374-394`, `work_items_record.rs:1630-1648`, `tickets.rs:583-584,624-630,741-777`: a delivery/recovery worker finishes while Unknown; its result moves to a deferred Vec, the slot clears, `publishing`/`recovery_busy`/`running_owner` become false and no reload is queued yet, so a save or undo/redo writes the stale open design over installed/recovered bytes before the deferred completion queues its reload; count deferred results in the owner/busy predicates (or block saves per root) until settled, with a save-refused test.
P3 deferred order — `work_items_record.rs:461-477,652-668,935-954` + `goal.rs:596-618`: W1 finishes while Unknown and is deferred, W2 applies after Current, then W1 settles with a fresh `at` and can replace W2’s recorded or lead the warning list; capture a completion sequence in `WriteReport`/`Worker` and compare it in `update_notices`/`add_warning`, with a same-account test.
From check (d): the record worker still opens the project by path, so a replacement between spawn and open can commit into the new project (P3), untested.
From check (c): native saves are not identity-re-verified (residual); the guard test checks three snippets, not the `sync_open_roots` gate.
From check (a): a completed pending reload pins saves while Unknown, with "fix the manifest or close the design" as the out.

## Rulings

1. **Between a worker finishing and its result being applied, the project is still
   owned.** A started write whose completion is waiting (deferred because the root is
   Unknown, or simply not yet applied) keeps everything a running write keeps: the
   save guard for its root, the busy/owner predicates (`publishing`, `recovery_busy`,
   `running_owner`, `work_items_save_blocked`, edit-in-place blocking, undo/redo that
   would dirty the design), and the refusal of another Work Items write on that root.
   One predicate "this root has an unsettled started write" used by all of them, so a
   new deferral site cannot forget it. It ends only when the completion is applied
   (and its reload queued — from then on the pending-reload guard takes over without a
   gap) or the root is proven replaced. Test the exact sequence from the finding for
   delivery, undo/restore and recovery: worker finishes while Unknown → Save, Save As
   into the project, an edit that would dirty the design and undo/redo are refused
   with the existing owner wording; root becomes Current → completion applies, reload
   is queued, the design shows the installed bytes; no frame in between where a save
   is admitted (drive it frame by frame).
2. **The person is never pinned without being told why.** While Unknown blocks saving,
   the window says in plain words that the project folder cannot be read right now and
   what resolves it (the folder is back / the design is closed and reopened), through
   the existing status line or notice — reuse existing wording if one fits; otherwise
   new EN/ZH keys in the pending overlay. Saving a copy elsewhere (Save As outside
   the project) must remain possible; test it.
3. **Order is the order of completion, not of settlement.** Give each started write's
   completion a sequence captured when the worker result is received; notices and
   warnings compare that sequence, so a deferred older result never replaces or
   outranks a newer one. Same-account test W1 (deferred) / W2 (applied) / W1 settles.
4. **A worker acts on the project it was started for.** The record worker (and any
   other worker that re-opens the project by path after spawn) verifies, after opening
   and before its first write, that the project it opened is the one captured at
   spawn; if not, it writes nothing and reports a typed "project changed" completion.
   Test with a replacement between spawn and open (through the existing test gate).
5. Native saves: state in the report exactly what a plain File → Save verifies about
   the project identity today and whether a save into a folder that was replaced
   behind the open design is a Work Items concern or pre-existing behaviour outside
   this task; do not change native save semantics here.

## Tests first, checks, handoff

Tests-only commit, RED on that clean commit, then the fix; every recorded log headed
by the SHA of a clean committed tree; one host suite per cargo invocation. Check list
as in `r17a-regress-brief.md` (all nine host groups, project both modes, guard,
locale, mcp hold, wasm, clippy, native check, bundle/browser if the page changed,
attribution, inventory, diff check) and the whole host binary once with failures
listed by name against the three known ones. Inventory hashes last and alone. Clean
committed handoff; return status, commits, one-line test summary, concerns. If a
ruling cannot be met inside this scope, implement the safe subset, do not weaken a
test, and report precisely what remains.
