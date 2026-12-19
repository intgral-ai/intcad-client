# R16c fix round 1 — #162 editing-copy status

Resume R16c after the current #172 writer hands off the tree. Use the clean, handed-off
SHA, not the earlier pin. Read `r16c-brief.md` and `r16c-report.md`. Original instructions
apply: no push, other worktrees, delegation, CI, GUI or edits to generated assets.

## Reviewer finding verbatim, `51686a0..b8a3cfc`

- `desktop/crates/project/src/work_items/panel.rs:2213` (seeded at `:2160`): when `WorkItems::open`/`exact_local_reads` fails during refresh, the previous root's header is re-installed with `checkout_pending=false`, `checkout_error=None`; the page shows the last-known "Editing …" copy as current beneath a generic store error, contrary to "known data preserved only while pending". Fix: on this `Err` arm clear `view.checkout` (or set a typed `checkout_error`); do not seed `previous_checkout` when the store cannot be read.

## Controller trace: test the invariant across transitions

- [ ] `Panel::observe` resets snapshot for a *different* root at :1877. Reproduce on
  **same-root** refresh after a verified header; keep `.git` present but make store
  opening or exact read setup fail. Test the actual `Err` path, not just a failed
  worker. Recovery on valid refresh must restore the correct label. Generic store
  failure with `checkout: None` suffices if it has an honest read-only next step.
- [ ] `close` at :2124 clears pending and revokes the job without verifying the retained
  header. Same invariant: never promote old data merely because the user left detail.
  Preserve a verified header when not refreshing. While refreshing, arrange a fresh
  header-only read or show unavailability, not the last good label as current. Test
  pause→close, stale result, fresh completion; overlapping refresh and idle frames must
  not create a stream of duplicate jobs.
- [ ] Native retained-row actions: `Panel::contribution_copy` and `start_comparison`
  match previously retained rows even while `contributions_pending`. Real delayed page
  messages may arrive after refresh but before completion. Prove refusal during that
  interval for both Open and Compare, and normal operation after completion. A separately
  confirmed contribution receipt (`contribution_design`) is not a retained row.
- [ ] `WorkItemsComparisonView` renders `CheckoutNote` with the generic retry_read
  fallback, but `Panel::refresh` refuses with a comparison open. Check actual reachability
  (e.g. delivery comparison while pending); never drop an open comparison or pretend
  a rejected retry worked. If reachable, offer a real bounded, read-only retry without
  losing the comparison, or an honest next step with no ineffective button.
- [ ] Tests: `crates/project/src/work_items/panel.rs`, host
  `apps/solidcraft/src/assistant_web/work_items_read_tests.rs`, and relevant
  contribution/goal fixtures. Expand local `browser/check-checkout.mjs` (prior hash
  `817c6ac3d08d1cedee8cbf9a35b7f5b339ccd46d3b5f2e0ba2f488ed5fe24096`) for visible
  pending/failed/successful refresh and EN/ZH keyboard retry, exact message delta and
  no extra actions. Save exact fixture and hash. Run only via `run-browser.sh`.
  Tests-only clean RED commits first (identify the failing behavior); new evidence
  prefix `r16c-fix1-`, full tested SHA first and real EXIT last. Keep guards/defaults,
  do not alter #172 ownership. Append `r16c-report.md` with commands, output, covering
  tests, changed expectations, findings dispositions and gaps. Deliver local commits only.
