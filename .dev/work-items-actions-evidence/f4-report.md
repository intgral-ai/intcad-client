# F4 — final-review fixes in the Tickets / Work Items page

Status: **done, nothing pushed.** Branch `feat/work-items-f4` in
`/home/hyjing/Code/intgral/intcad-client-wi-r17c`, cut from
`635513fa833e1b7ece626d32aaa297a82e843667`. The checkout is clean at the last commit;
the fence held (only `.tsx` files under `desktop/packages/assistant-web/src/tickets/`,
the regenerated `dist/` + `inventory.json`, and `desktop/SOURCES.tsv`; no `host.ts`
`post`, no Rust, no locale files, no `post` field added, no state type changed).

## Commits

| Commit | Contents |
|---|---|
| `40e54db0` | page sources (5 files) |
| `454c0e2a` | regenerated bundle alone (`dist/assistant.js`, `inventory.json`; built with `build.mjs --mastra … --write`, never hand-edited) |
| `a2c8c6e1` | `desktop/SOURCES.tsv` working hashes alone (`assistant.js`, `inventory.json`); `inventory-audit.py .` ends `stale=0` |

## Checks (logs in this folder; first line = tree, last line = EXIT)

- `f4-page-red.log` — the private page test against the archived committed `635513fa`
  bundle: every item fails (10 scenario failures).
- `f4-page-green.log` — the same test at `a2c8c6e1`: all seven items pass.
- `f4-browser-shared.log` — `run-browser.sh` (shared fixtures, three runs each, both
  fixture sets): `FAILED_RUNS=0`, EXIT=0. Fixtures were not edited; no fixture copy was
  made, so there is no `f4-fixture.patch` (private cases are the single-file
  `f4-browser.mjs`, modelled on `r23-browser.mjs`).
- `f4-r23.log` — `r23-browser.mjs` EXIT=0 (unchanged).
- `f4-bundle.log` — `build.mjs --check` EXIT=0.
- `f4-attribution.log` — `python3 tests/test_product_attribution.py` 15 tests OK.
- `f4-diff-check.log` — `git diff --check 635513fa..a2c8c6e1` EXIT=0.
- `f4-inventory.log` — `inventory-audit.py` `stale=0 verbatim_changed=0`.

Test summary: 10 scenarios (one per item plus three C3 faces) fail on the old bundle
and pass on the new one; shared fixtures, `r23`, bundle check, attribution and the
inventory audit are green.

## Items

1. **C2 — fixed.** A comparison publish error with `situation` `incomplete` /
   `interrupted`, an unpublished candidate and a target that is not the open copy is
   shown as unverified: the “The task has not changed.” heading is suppressed, Publish
   is not offered, and the one control is the existing `Refresh` (`workItemsRefresh`),
   which posts `ticket_work_items_compare_cancel` and then
   `ticket_work_items_refresh` (the only read of the page a comparison accepts) so the
   task’s current tip is visible.
2. **C3 — fixed, with one sentence missing.** Comparison notices never offer `Recover`
   (the comparison has no saved-change journal; `withoutRecover` clears its “Use
   Recover…” next step when signed in and leaves the sign-in substitution signed out).
   A `refresh` next step is routed through the comparison check above instead of the
   bare refresh the host refuses while a comparison is open. A failed preview’s retry
   re-sends the same `ticket_work_items_compare_preview` path/stage instead of Prepare;
   a comparison error whose failed action is unknown offers no retry. Publish is
   disabled when the page’s checkout says the compared target is the open branch
   (`checkout.branch === view.targetRef`).
   **Missing sentence:** there is no existing string that tells the person why Publish
   is off in that state. The page shows the existing active-copy line (“Editing the
   shared result of {key}”), which names the open task but not the consequence. Needed,
   EN + ZH, something like: “This task is open in this window. Switch this window to
   another branch before publishing to it.” The same sentence would let the stale-read
   case replace the host’s `Incomplete` summary (“This may have been only partly
   done.”) after a pre-write refusal at an open target. I did not invent one.
3. **C4 — fixed.** `mayConfirm` now requires `!blocked`; a passing open review keeps its
   content but Confirm is disabled while the owner banner shows.
4. **C5 — fixed for the requirement form; deviation on the definition form’s Cancel.**
   - Requirement form: Submit stays disabled after the 10 s receipt timeout (the
     “Do not submit again” notice is shown). A later pushed read with the same goal pin
     clears the hold, so the draft can be sent again; a moved pin keeps it held (the
     requirement may already be there). The host still refuses a stale pin.
   - Definition form: a refresh that brings a matching receipt settles the hold (tested
     with a matching refusal; a recorded one already closes the form). The form can
     always be left: the page header now shows the existing “Work Items” back control
     while the definition editor replaces the item page, and it closes the form.
     **Deviation:** the form’s own Cancel stays disabled in the uncertain states
     because the shared fixtures assert that and must stay green: `browser/check-panel.mjs`
     lines 150, 156 and 394 (`Cancel` disabled after a native uncertain receipt, after
     Refresh, and after a missing-receipt Refresh). Enabling Cancel breaks
     `run-browser.sh`. I did not edit the fixtures; if the intended fix is the literal
     Cancel-enabled one, those assertions need to change with it.
5. **C14 — fixed.** A setup failure whose action is `recover` is shown through the
   existing setup action (`workItemsSetupAction` → `ticket_work_items_setup`) instead of
   Recover, with the “Use Recover…” next step removed; signed out it keeps the notice’s
   sign-in route, so it never offers the write the page door refuses. Applied in both
   places the setup error is rendered (unavailable view and readable snapshot).
6. **C15 — fixed.** The `Toaster` moved from the legacy branch to the `Tickets` page
   boundary, so the dropped queued edit’s `ticketsProjectChanged` toast is visible on
   the legacy board, the Work Items list/detail/history/comparison and the empty
   no-project state.
7. **B3 page half — fixed.** Inspect (`workItemsRecordInspect`, the existing label) is
   shown whenever there are saved changes, signed in or out; Record now stays hidden
   signed out and the sign-in line stays as today. Busy (`owned`) still disables it.
   The host half is F2.

## Concerns

- **C5 definition-form Cancel conflict.** See item 4: the shared fixtures pin the old
  disabled Cancel in every uncertain state, so the literal fix and “shared fixtures stay
  green” cannot both hold. I chose the fixtures and added the header close; this is the
  one place the change is not the letter of the finding.
- **C3 missing reason sentence.** Publish is disabled at an open target, but the reason
  is not stated in words; only the active-copy line names the open task. This needs the
  EN/ZH sentence above (and ideally a truthful pre-write summary for that host refusal
  class, which is currently classified `Incomplete`).
- **Requirement form “refreshed” signal.** The page has no read-generation fact, so
  “the page has refreshed” is detected as the next state pushed after the timeout; the
  pin comparison decides whether the draft is safe. An unrelated push could clear the
  hold early, but the host refuses a moved pin, so no second write can land.
- **C2 check posts two messages** (`compare_cancel`, then `refresh`) in order: a
  comparison cannot be re-read in place, and the host refuses the full refresh while one
  is open. This is the smallest way to reach the current task tip with existing routes.
- **External Git between the read and the publish** can still surface the host’s
  `Incomplete` classification for a checked-out target; the page then shows the
  unverified state (no assurance, no repeat write, check offered), never Recover.
- The raw evidence test has a small diagnostic print (`RUN …` per scenario and the
  failure list before the page-error assertion); it is test scaffolding under `.dev/`,
  not repo code.

## Fix round 1

Status: **done, nothing pushed.** Branch `feat/work-items-f4` on top of `a2c8c6e1`,
clean at `c5055b2f`.

Commits:

| Commit | Contents |
|---|---|
| `621390dc` | page sources: the three fix-round changes |
| `f7b786d2` | regenerated bundle alone (`dist/assistant.js`, `inventory.json`) |
| `c5055b2f` | `desktop/SOURCES.tsv` working hashes alone; `inventory-audit.py` ends `stale=0` |

Checks (`f4-fix1-*.log`; first line = tree, last line `EXIT=`):

- `f4-fix1-page-red.log` — the extended `f4-browser.mjs` against the archived committed
  `a2c8c6e1` bundle: the revised definition-form case and the three fix cases fail (five
  scenarios).
- `f4-fix1-page-green.log` — the same test at `c5055b2f`: all round-1 and fix-round cases pass.
- `f4-fix1-browser-shared.log` — `run-browser.sh`: `FAILED_RUNS=0`.
- `f4-fix1-r23.log`, `f4-fix1-bundle.log`, `f4-fix1-attribution.log`,
  `f4-fix1-diff-check.log`, `f4-fix1-inventory.log` — all EXIT=0.

### What changed

1. **Setup button and a running write.** `SetupFailure` now takes the adjacent setup
   button's hold (`owned || readOnly`) and a `covered` flag for the surface's own setup
   banner. The setup check is the one action when that banner is absent; it is omitted
   when the banner already shows the action; and it is shown disabled while another
   write owns the project. `ErrorNotice`'s exact-read retry gained an optional
   `disabled` so the control stays visible under the same rule instead of disappearing.
   Applied in both the readable Work Items view (`baselineMissing` banner) and the
   unavailable view (`workItemsSetup` banner). Signed out the page door would refuse the
   write, so the notice keeps its existing sign-in route and the adjacent banner's setup
   button is the disabled control.
2. **Stale Undo toast.** `steps.tsx` records the ids of toasts whose action is bound to
   the session that made them; `Tickets` retires those ids when `ticketActivation`
   changes, after `hear` has run. Plain notifications carry no action and are not
   tracked, so the dropped-edit `ticketsProjectChanged` notification still appears and
   stays (the test advances the clock after it appears). The Undo toast for a deleted
   draft disappears on the same project switch, including a switch to the Work Items
   surface.
3. **Definition form in the uncertain state.** The form now reports whether it holds an
   unsettled create/edit; while it does, the page header renders the title instead of
   the back control, exactly as at `635513fa`. The draft and request are kept, and a
   second submission cannot be opened from the page. Every other editor state keeps the
   header close added in the previous round; a matching receipt settles the hold and the
   header close returns. The form's own Cancel remains disabled while the outcome is
   unknown (the shared fixtures pin that), so the uncertain form intentionally has no
   exit until the host fact for settling it arrives — the reviewer's stated follow-up.

Not changed this round: the comparison view's Recover suppression, the unverified-publish
wording, the third-result editor, the requirement form's later-state unlock.

### Concerns

- The Undo toast is dismissed through sonner's exit animation, so the page test runs the
  fake clock twice (the second removes the node from the DOM). The action is unusable as
  soon as the toast is dismissed.
- `ErrorRetry.disabled` is a small shared-component addition; every other retry call site
  passes no value and keeps its current enabled behaviour.
- The setup check while signed out remains a sign-in route rather than a disabled setup
  button, because the page door refuses the write then; the visible disabled setup
  action remains the adjacent banner's, matching its existing hold.
