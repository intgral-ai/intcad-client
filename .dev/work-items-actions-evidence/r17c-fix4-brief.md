# R17c fix round 4/5 — #170 New Project failure guidance

A prior implementer attempted this task three times; you own it now. Checkout
`/home/hyjing/Code/intgral/intcad-client-wi-r17c` only, branch `feat/work-items-r17c`,
clean at `80b564b`. Fence, constraints and process as in `r17c-brief.md` and the three fix
briefs (`r17c-fix1-brief.md` … `r17c-fix3-brief.md`, same folder); the current state table
is the "Fix round 3" section at the end of `r17c-report.md`. Do not redesign: three rounds
of findings are closed; this round closes what the last re-review left.

The rules that every round has been measured against (they still bind):
- The dialog shows **one next step at a time**, and a sentence only names a button that is
  on screen, enabled, and does what the sentence says. Sentence and button label come from
  one source.
- A state table row is a state the person can reach, **produced by driving the real
  dialog** (`Baseline::new`/`reload`, typed fields, real buttons, failures injected only at
  the Git/file boundary). Unreachable copy, branches and rows are deleted.
- Three outcomes after a write stay distinct (nothing written / written and readable /
  could not verify); "check again" never writes; Create is disabled on a stale plan.
- Raw error text, identifiers and Git terms only inside the collapsed, copyable
  "Technical details".

## Scoped re-review at 80b564b — open findings (verbatim)

**New P2** `new_project_baseline.rs:485-494` and `:510-516` render the branch note/re-read button and the invalid-identity note unconditionally, even when `confirm_error` owns the next step (`:643-664`). Sequence: a ready preview is detached externally, then Create is pressed; the failed plan reload reaches `branch_required` and the dialog shows “Open a branch… choose “Check again”…” with a `dialog:refresh_preview` Check button **and** “Choose “Check again”…” with a `dialog:check_again` Check button — two next steps and two identically labelled buttons with different actions. Or, during a write-uncertain failure, type an invalid name: the identity note says correct the fields then choose Create, but Create stays disabled until Check again. Impact: the one-next and text/button-agreement rules break; the table lacks the combination. Remedy: gate both notes (and the branch re-read button) on `confirm_error.is_none()`/`confirm_state == None`, let the confirm own the step, and add a test that detaches between preview and Create and one that edits invalid during a failure.

**New P3** Initial Git-missing confirmation is missing from the table/test: if Git disappears between a ready preview and Create, `apply_init`/`reload` produce the preview `git_missing_summary` **and** the confirm’s typed “Git is not installed or is too old…” (two Git summaries) with the “Check again” next and no install guidance (`:594-605`, `:643-655`); only a later check shows `still_unreadable_git`. Remedy: give this state one coherent Git message/next (or route it to the install guidance) and add the row.

**New P3** The report calls identity-found without `identity_mode` unreachable, but `identity_only()` is also true for a normal `Baseline::new` on an existing baseline with no work and missing identity; the identity-found test only uses `open_identity` (`new_project_tests.rs:1075`). Likewise the identity-only invalid-name row is untested (the invalid test is the normal form, `:760+`). Either cite the app entry point that prevents the normal identity-only path or add these rows/tests.

**New P3** Coverage regressions in the tests-only commit: the single table-driven test was removed in favor of individual tests, so no test asserts one-next/raw/enabled uniformly per row; the platform-neutral stale `confirm()` guard test was removed (only the UI disabled check remains); the long-1024 test is now `#[cfg(unix)]`; and the new write-uncertain/unreadable, detached, invalid and Git-check tests do not assert raw-details absence (the old `no_technical_terms` helper was removed).

## Controller ruling

1. **One owner of the next step, decided in one place.** Introduce (or tighten) a single
   function that, from the dialog's state, returns the one thing shown as the next step:
   its summary, its sentence, and the buttons with their enabled state and action. Every
   note, sentence and button in the dialog is drawn from that one value, so two next
   steps or two same-labelled buttons with different actions cannot be rendered. Priority
   when several conditions hold at once: an unresolved write outcome first (the person
   must learn what happened to the write), then Git missing, then the plan/branch state,
   then field validation. While a higher one owns the step the lower ones show nothing
   that names a control.
2. **Combinations are rows.** For every pair "pre-confirm condition × confirm outcome"
   that the real dialog can reach (detached between preview and Create; invalid field
   typed during a failure; Git gone between preview and Create; identity-only via both
   entry points if both are real), add a row or cite the exact line that makes it
   unreachable.
3. **One uniform invariant check over all rows.** Restore a single helper that every row's
   test calls after reaching its state through the real dialog, asserting: exactly one
   next-step sentence; every button the sentence names exists, is enabled and has the
   stated action (press it and assert what happens, not only that it exists); no two
   visible buttons share a label with different actions; no raw text, identifiers, Git
   terms or Recover wording outside collapsed details (including on hover where the
   harness exposes it); EN and ZH. Individual tests may stay, but each ends in that helper.
4. Restore the platform-neutral stale-plan guard test and the platform-neutral long-text
   test at 1024×720 (inject the long failure at a boundary that exists on every platform;
   only a row that truly needs a Unix-only injection may stay `cfg(unix)`, and the report
   lists each such row and why).
5. Missing Git appearing between preview and Create: one Git message, and the next step is
   the install guidance the dialog already has for Git missing at open.

## Tests first, handoff

Tests-only commit (tests only), behavioral RED on `80b564b` (a compile error or an
already-passing test is not RED), then the fix. Bash; Cargo target and proof-of-compile
rule as before (`/tmp/opencode/work-items-client-target`; compile lines must show your
checkout). Logs `/home/hyjing/Code/intgral/.dev/work-items-actions-evidence/r17-c-fix4-*.log`
(clean SHA first, command, output, `EXIT=<n>` last; never overwrite earlier logs). Run all
`new_project_` host tests, `-p solidcraft-ui-egui --test locale_ids --test web_text_order`,
wasm check, inventory audit (`stale=0 verbatim_changed=0`), attribution,
`git diff --check 0ade012..HEAD`. Append "Fix round 4" to `r17c-report.md`: the next-step
owner function and its priority, the full state table (row → how reached → summary → next
step EN/ZH → buttons/actions), combinations and unreachable ones with guarding lines, the
Unix-only rows and why, per-finding disposition, tests RED vs coverage, gaps. Commit in
milestones; clean committed handoff. No subagents, other checkouts, push, merge, CI, GUI.
Return status, commits, one-line test summary, concerns. If blocked, report the precise
point rather than weakening a test.
