# R17c fix round 2/5 — #170 New Project failure guidance

Checkout `/home/hyjing/Code/intgral/intcad-client-wi-r17c` only, branch
`feat/work-items-r17c`, clean at `c4cbd88`. Fence, constraints and process as in
`r17c-brief.md` + `r17c-fix1-brief.md` (new EN/ZH keys allowed only in
`assets/locales/pending/work-items-project.json`; update its `SOURCES.tsv` working hash).

## Scoped re-review at c4cbd88

Addressed: P1 Recover wording, P2 page after check-again, P2 stale plan, P2
read-after summary, P3 check-again outcomes; P3 preview retry addressed for the pure
preview / missing-Git state only. Evidence gaps partial.

### New findings (verbatim)

**New P1** `new_project_baseline.rs:566-574` always renders `ui.work_items_baseline_preview_next` (“Fix the cause, then choose Close and reopen this step to check again.” / “请解决问题，然后选择“关闭”并重新打开此步骤以重新检查。”), but in the still-unreadable check state the dialog is `unsettled` (`:381-405`), so its cancel is `ui.work_items_baseline_later` (“Not now”/“暂不创建”), not Close; `new_project_tests.rs:1245-1254` asserts only the still-unreadable/Check again lines. Sequence: write-uncertain failure → Check again → re-read fails (project moved) → dialog shows the preview error with “choose Close” plus “It still could not be checked…” while the buttons are Check again, Create (disabled), Not now. Impact: the named control is absent and the two next steps disagree. Remedy: render `preview_next` only when `confirm_error.is_none()` (or format it with the actual cancel label), and assert the unreadable state names only controls that exist.

**New P3** `new_project_baseline.rs:600-606` `ui.work_items_baseline_before_write_next` also hardcodes “Close”, while an actionable `BeforeWrite`/`None` state shows “Not now” (`:399-405`); the long-raw test `new_project_tests.rs:1329-1332` constructs `confirm_error` with default `ConfirmState::None`, displays this wrong next, and never asserts the next/cancel label. Remedy: use the actual cancel label or a dedicated state string; set the long fixture to `AppliedUnread` and assert Check again/its button.

**New P3** `206400c` is not tests-only: it adds 22 pending EN/ZH locale lines and a `desktop/SOURCES.tsv` hash. (Controller: disclose in the report; do not rewrite history.)

**New P3** `new_project_baseline.rs:600-633`: `before_write_next`, `invalid_identity_next` and `nothing_written_close` have no rendering tests; `invalid_identity` leaves the named primary disabled until corrected, and `nothing_written_close` is effectively unreachable because NotFound implies an actionable control. The report’s “every failure kind” is not fully covered.

**Evidence gaps** — the real final-read case remains `#[cfg(unix)]`; no Windows run.

## Controller ruling

The rule from round 1 is unchanged and must hold **in every state the dialog can
reach**: a visible sentence may name a control only if that control is shown in that
state with exactly that label, and it does what the sentence says. Do not fix this
string by string. Make it structural:

1. Whenever text names the cancel/primary/check control, take the label from the same
   place the button takes it for the current state (format the sentence with the actual
   label), so text and buttons cannot drift apart. At most one next-step sentence is
   shown at a time; when a confirm error is present it owns the next step.
2. Enumerate the dialog's states explicitly in the report as a table: state → visible
   summary → next-step sentence (EN and ZH) → buttons shown (label, enabled?) → what each
   does. Every reachable combination of {preview ok / preview failed / Git missing} ×
   {no confirm error / before-write failure / invalid identity / may-have-written /
   applied-unread} × {check-again: not run / found / not found (baseline) / not found
   (identity) / still unreadable} that the code can produce must appear, or be shown
   unreachable with the code line that prevents it. Remove strings and branches that are
   unreachable (`nothing_written_close` if it is) instead of leaving dead copy.
3. One table-driven test walks every row of that table through the real dialog in EN and
   ZH and asserts: each control label quoted or named in the visible text exists as a
   button in that state; if the sentence tells the person to press it now, it is enabled
   (for invalid identity the sentence must say to correct the fields first, and the test
   corrects them and then presses it); no second, contradicting next-step sentence is
   visible; no Recover/恢复, no Git terms or raw text outside expanded details. The
   long-raw-error fixture uses a real state (`AppliedUnread`) and asserts its button.

## Tests first, handoff

Tests-only commit (this time truly tests only: if new locale keys are needed, add them
in the fix commit and let the tests fail on the missing/incorrect text), behavioral RED
on `c4cbd88`, then the fix. Logs
`/home/hyjing/Code/intgral/.dev/work-items-actions-evidence/r17-c-fix2-*.log` (clean SHA
first, command, output, `EXIT=<n>` last; compile lines must show your checkout; Cargo
target as before). Run all `new_project_` host tests, `locale_ids`, `web_text_order`,
wasm check, inventory audit (`stale=0 verbatim_changed=0`), attribution,
`git diff --check 0ade012..HEAD`. Append "Fix round 2" to `r17c-report.md` with the state
table and a note that `206400c` carried locale keys. Commit in milestones; clean
committed handoff. Return status, commits, one-line test summary, concerns. If blocked,
report the precise point rather than weakening a test.
