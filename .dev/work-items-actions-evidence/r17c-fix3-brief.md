# R17c fix round 3/5 — #170 New Project failure guidance

Checkout `/home/hyjing/Code/intgral/intcad-client-wi-r17c` only, branch
`feat/work-items-r17c`, clean at `5da78a0`. Fence, constraints, Cargo target and process
as in `r17c-brief.md`, `r17c-fix1-brief.md`, `r17c-fix2-brief.md`.

## Scoped re-review at 5da78a0

Addressed: the still-unreadable "Close" P1; hardcoded Close / long fixture; tests-only
disclosure. Structural check passed: sentence and button labels come from one source.
No regression from round 1.

### Open (verbatim)

**New P2** `new_project_baseline.rs:420` calls `confirm()` only when `ready()`, and `ready()` is false for branch-required/invalid identity (`:181-197`); the table’s rows 3/4 (`new_project_tests.rs:1371-1384`, table `:1526-1539`) construct those states manually/by direct `confirm()` and the report lists them as reachable. A person with a detached HEAD or bad name sees only the branch note/disabled primary, never “The project changed…”/“Correct the name…”; the dead `before_write_next`/`invalid_identity_next` copy still ships. Impact: the “one table-driven test over every reachable state” claim is false and the controller’s remove-unreachable rule is unmet. Remedy: mark rows 3/4 unreachable with `show:420`/`ready:181-197`, remove those strings/branches/test rows, or surface the refusals through a reachable state.

**New P3** `new_project_tests.rs:1365-1370` builds the Git-missing row with `PageError::new(Situation::GitMissing)` and expects “Git is not installed or is too old…” (`:1520`), but `reload` uses `PageError::of_store_read` (`new_project_baseline.rs:139-143`), which maps GitMissing to `Situation::Unknown` (“Something went wrong… Nothing was changed.”), as `new_project_tests.rs:1063` still asserts. The table row is not the code’s summary; the table test passes on a synthetic state. Remedy: build the row from the real `Baseline::new`/`of_store_read` and assert the real summary.

**New P3** Reachable states missing from the table/test: identity-found (`check_again:323-330`, “Git name and email saved.”; only baseline-found row 7), the initial write-uncertain failure whose `reload` also fails (MayHaveWritten/AppliedUnread + preview error + NotRun; `confirm:283-301`; the report’s “only failed check” note is false), and GitMissing/Unknown during check-again (install guidance is now suppressed by `draw_preview_failure:571-575`; rows 10/11 only ProjectUnusable). The identity-only Save variant of row 5 is also only in the dedicated test, not the table.

**Evidence gaps** — the table test’s raw-text check is AccessKit text only (tooltips untested); identity-found page hand-off untested.

## Controller ruling

- **A table row is a state the person can reach through the dialog, produced by the
  dialog's own code.** Every row is built by driving the real dialog (`Baseline::new` /
  `reload`, typing into the fields, pressing the real buttons, injecting failures only at
  the Git/file boundary the existing tests already use) — never by constructing
  `PageError`/`ConfirmState` values by hand or calling `confirm()` directly. If a state
  cannot be produced that way it is unreachable: delete its copy, its branch and its row,
  and name the guarding line in the report.
- **What a person with a detached checkout or an invalid name/email actually sees** must
  itself be plain, localized and consistent with the buttons (it is a reachable state:
  give it a row). If today that is only a disabled primary button with a note, the note
  is the next step and must name a control or field that exists.
- **Missing Git:** the visible summary the real code produces must be the right one. If
  `of_store_read` turns `GitMissing` into the generic "Something went wrong… Nothing was
  changed." while the dedicated install guidance is shown below it, decide inside the
  fence how the dialog shows one coherent message (the dialog already keeps
  `git_missing`); do not change `situation.rs`. Assert what the real path renders.
- Add the reachable states the review lists (identity-found with its page hand-off; a
  write-uncertain failure whose immediate re-read also fails; Git missing or unreadable
  during check-again; the identity-only variant) as rows.
- Tooltips/hover text: assert that no control in the dialog exposes raw error text,
  identifiers or Git terms through hover text while details are collapsed (use whatever
  the existing egui test harness exposes; if it exposes nothing for tooltips, say so
  precisely and list which widgets have hover text in the code).

## Tests first, handoff

Tests-only commit (tests only), behavioral RED on `5da78a0`, then the fix. Logs
`/home/hyjing/Code/intgral/.dev/work-items-actions-evidence/r17-c-fix3-*.log` (clean SHA
first, command, output, `EXIT=<n>` last; compile lines must show your checkout). Run all
`new_project_` host tests, `locale_ids`, `web_text_order`, wasm check, inventory audit
(`stale=0 verbatim_changed=0`), attribution, `git diff --check 0ade012..HEAD`. Replace the
state table in `r17c-report.md` ("Fix round 3") with the corrected one: for each row how
the test reaches it (inputs and injected boundary), summary, next step EN/ZH, buttons;
and the list of removed unreachable states with their guarding lines. Commit in
milestones; clean committed handoff. Return status, commits, one-line test summary,
concerns. If blocked, report the precise point rather than weakening a test.
