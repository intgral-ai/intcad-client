# F1 — project-layer final-review fixes

Checkout `/home/hyjing/Code/intgral/intcad-client-work-items-actions`, branch
`feat/work-items-f1`, based on `635513fa833e1b7ece626d32aaa297a82e843667`.

| Item | Status | Commits |
|---|---|---|
| A1-2 — adoption ref readback | Fixed | `3c054a83` tests; `592449e4` fix |
| A1-3 / outside-operation part of A1-1 — checkout admission | Fixed | `534e5804` tests; `4b47ef13` fix; `4098c753` import regression expectations |
| A1-5 / project part of C1 — setup index order and readiness | Fixed | `c066cb2b` tests; `eb42aec0` valid fixture correction; `86454287` fix |
| A1-11 — formal delivery during an archived undo | Fixed; reproduced | `277385a5` test; `53bd8dac` fix |

## Behavior and evidence

1. **Adoption:** The expected-old ref update can fail after the ref moved. A readback at the
   candidate continues the normal verification; at the old tip the selected index entries roll
   back and Retry stays available. A read error, missing ref, or other tip keeps the index and
   journal and reports a potentially published result. Recovery retires a verified landed
   adoption without a second commit. The pre-attempt check keeps the existing clean refusal for
   a branch already known to have moved. `f1-1-red.log` reproduces a false retryable refusal
   after a real ref move; `f1-1-green.log` covers both acknowledgments and failed readback.
   Adoption is the only `action.rs` writer that set a published flag after a fallible ref
   update. `Writer::commit` and checked-out publication already preserve their journals on
   any update error; `commit_on_ref_held` and unchecked-out target publication are ref-only and
   have no checkout index rollback or adoption retry state.
2. **Checkout admission:** `require_checkout_idle` reuses the typed record reasons, accepts
   the writer's own journal during installation, and leaves journal inspection to recovery
   itself. It runs under the lock for record adoption, checked-out publication, delivery,
   undo, restore, contribution start, import, setup, and recovery (including archive restore and
   discard). Tests show a clean pending merge blocks the operation without changing refs, loose
   or packed object counts, the index, config, or tracked working files; finishing the merge
   permits the operation. Setup also refuses an earlier journal. `f1-2-red.log` and
   `f1-2-green.log` show the four focused groups. The import regressions also pin the typed
   refusal and recovery after the merge ends.

   Ref-only exclusions: `commit_on_ref_held` (store create, comment, edit and recorded checks)
   refuses to touch a checked-out branch. `panel_definition::record` and
   `record_requirement`, the goal publication in `panel_goal`, `publish_unchecked_out_target`,
   and `record_comment` on an unchecked task retain their existing ref-only admission. A
   `record_comment` that installs to this checkout uses the shared checkout admission.
3. **Setup:** Install and verify the reviewed index before moving the baseline ref. If the
   index write fails, history remains unchanged; if the ref write fails before publication, the
   next plan still shows the work and accepts an already-staged tree only if it matches that
   plan in full. A no-baseline plan refuses to report readiness if the index differs from HEAD.
   The tests cover both failures on first and existing history, and a later design record.
   `f1-3-baseline-red.log` reproduces both false-ready cases with valid fixtures and the staged
   mismatch; `f1-3-green.log` passes all three. Setup has no new journal. A process crash may
   still leave the ordinary stale writer marker; the established lock-recovery rule applies.
4. **Archived undo:** A real interrupted undo left a publication archive after an outside edit.
   The checkout was restored to its old clean state and Discard was still possible, but both
   formal review and confirmation were admitted on the tests-only commit (`f1-4-red.log`).
   The panel now checks the in-memory target hold, and review and the locked publication both
   check the on-disk archive for that target. The regression proves a fresh panel still
   refuses with only the archive present, then successfully delivers after Discard
   (`f1-4-green.log`).

No page, locale, or desktop host source changes are part of F1.

## Verification

Default project: 483 passed; project with `test-support`: 484 passed (top-level suite
totals only). All 14 page-error tests and project clippy passed. The first package sweeps
exposed two import assertions that expected the old untyped message or recovery during a
merge; `4098c753` updates those assertions to verify the new refusal and subsequent recovery.
`f1-final-project*.log` supersede those trial package logs.

The `record_` host filter passed 128 (1 ignored); `new_project_` passed 59;
`assistant_web::work_items_record_tests` passed 114 (1 ignored).
`assistant_web::goal_tests` passed 144 and failed one: the existing
`an_unverified_notice_and_its_hold_outlive_a_newer_delivery` fixture expects another formal
delivery to the *same* target before its uncertain undo hold is resolved. F1 implements the
opposite admission rule. It declines the new review at exactly that step. The test lives in
`desktop/apps/solidcraft/src/assistant_web/goal_tests.rs`, outside the F1 fence, and needs to
assert the refusal and move its notice-coexistence exercise to a delivery to a different target.

Endpoint `4098c75327874110fd1b9570ff379bb9939b55c5` is clean.
`feat/work-items-desktop-actions` still points at the base. No changed F1 file has an
existing working-hash row in `desktop/SOURCES.tsv`; there was no inventory change to
commit. The endpoint audit checked 1,320 of 1,323 rows, with zero stale hashes or altered
verbatim entries. Endpoint attribution (15 tests) and diff checks passed.

The whole host binary ran once at the clean endpoint (`f1-endpoint-whole-host.log`):
**756 passed, 1 ignored, 4 failed**, exit 101. The failures were:

- `assistant_web::goal_tests::an_unverified_notice_and_its_hold_outlive_a_newer_delivery` — obsolete same-target expectation described above.
- `nav_bridge::tests::each_frame_hands_the_view_the_motion_and_passes_the_preferences_on` — baseline.
- `msaa_tests::a_fresh_install_starts_in_black_and_saved_preferences_keep_their_theme` — baseline.
- `viewport_tests::fullscreen_bar_clears_native_chrome_and_undo_redo_keep_working` — baseline.

The #174 keyring flake did not appear. No push, merge, or desktop GUI run was performed.

## Follow-up: the notice outlives a delivery to a different target

The F1 ruling stays in force. The adapted host test first refuses a new review for
the held target in English and Chinese. It compares refs, object IDs, index bytes,
working files, and the journal before and after admission, and checks that the
notice and hold remain. Dismissal and sign-out still leave the warning intact.
A real delivery to another target in the same project creates a newer recorded
notice while the warning and hold persist. The test then posts the recovery
route from the displayed refusal and records a new delivery on the original
target after the hold clears.

The previous `interrupted` presentation claimed the earlier change did not finish
even when it could have been recorded (`f1-fix1-red.log`). The in-memory hold now
uses the existing `incomplete` / `record_unverified` presentation:

| | Summary | Next step | Action |
|---|---|---|---|
| EN | The app could not check whether your change was recorded. | Use Recover to check before trying again. | Recover |
| ZH | 应用无法确认你的更改是否已记录。 | 请先使用“恢复”检查，再重试。 | 恢复 |

The terminal warning labels the same route **Check and recover** / **检查并恢复**.
The original refusal stays under the collapsed Technical details disclosure.
No enum or locale string was added. `page_error_summary` still exhaustively
matches the source errors and checks all existing situations and refusals.

`goal_tests.rs` and `panel.rs` do not have `desktop/SOURCES.tsv` entries. No
import-provenance row or inventory commit is needed.

Commits: `365e7f4a` (test), `ff0bde8b` (existing wording mapping), and `f2a2cb1f`
(exercise recovery directly from the refusal). The goal group passed all 145 tests;
default project tests, including `page_error_summary` and its exhaustive mapping test,
passed. A single whole-host run at clean `f2a2cb1f` passed 757, ignored 1, and failed
only the three baseline tests (`nav_bridge`, `msaa_tests`, and `viewport_tests` named above).
The diff and inventory audits passed.

## Fix round 2

Base `f2a2cb1f041469274b86f45ce6f711273dc95e64`.

| Ruling | Result | Commits |
|---|---|---|
| 1. Setup rollback | Fixed | `83f4d2c9` tests; `586c3ebc` fix |
| 2. Archive write admission | Fixed | `fb4a89e6`, `34f40329` tests; `3ae9dcbb` fix |
| 3. Moved archive Keep decision | Project route fixed; needs page wiring | `6f9caa00` test; `fdb3c9f6` fix |
| 4. One portable name rule | Fixed in the project layer; save guidance needs the page | `da4b4f58` tests; `aa5174f3` fix |

1. The setup test saves newer design bytes after a failed baseline ref write. Both unborn
   and existing history used to leave a mixed staged/unstaged state (`f1-fix2-1-red.log`).
   Setup and adoption now share failed-ref readback. If the old ref is proven unchanged,
   setup puts back only its selected entries that still match what it installed. It leaves
   unrelated staging, any independently replaced entry, and an already-staged matching tree
   alone. Matching the new ref means the setup landed; an unreadable or unexpectedly moved ref
   is not undo evidence. Both retries now record the newer bytes (`f1-fix2-1-green.log`).
2. The older archive's confirmed Restore and Discard both used to proceed while a newer journal
   was unresolved (`f1-fix2-2-confirmed-red.log`). Both now refuse as `InterruptedAction` before
   changing the checkout, and work after recovery processes that newer journal
   (`f1-fix2-2-green.log`). Keep uses the same normal admission. Only `recover_tracked`
   bypasses the check for an earlier write's journal.
3. A real interrupted, landed restore was archived when an unrelated file prevented verification.
   After that file was removed, a regular design Save advanced the target. Recover could not
   resolve the archive at the new tip; Discard refused, the archive still blocked formal
   delivery, and Keep rejected publication archives (`f1-fix2-3-red.log`). Keep now accepts
   this case and moves the intact archive to `recovery/resolved/<action>` without changing
   history, the index, or working files. The disk hold lifts (`f1-fix2-3-green.log`).

   **Page handoff:** `WorkItemsView.tsx` offers only Discard for `kind: "publication"`. Show
   a Keep-current-state control for publication archives whose target is neither journal tip
   (the archive payload currently has no eligibility flag), posting the existing
   `ticket_work_items_recovery_keep` message with `context`, `action`, and `root`. On accepted Keep,
   reconcile that archive's target warning and any remaining in-memory hold for that target.
   The current host message accepts the call but its archive-result path only rescans; it
   does not explicitly settle a target's in-memory hold. No new message type is required.
4. `safe_path` now applies the same unsupported-character, reserved-name, and literal-path
   checks on all platforms, using the existing history path size and depth limits. Setup and
   recording share it; formal delivery checks even an unchecked target, and Undo and single-file
   Restore use the same function. Linux can still save `a:b.sc` to disk, but cannot add it to
   history through recording. An older such path is refused before undo/restore publication
   as `invalid_input`, with the exact unsafe-path reason in Technical details and no write
   action. The regressions for shared path validation, Save, formal delivery, and both inverse
   routes moved from RED to green (`f1-fix2-4-{red,green}.log`).

   **Copy handoff:** The regular Save summary (saved but not recorded) is true. Its existing
   capture mapping can still show `RefusalReason::SavedNotRecorded` / “Use Retry to record it.”
   for `ActionError::Path`. Retrying cannot make that spelling portable. The host/page should
   offer rename or Save As with a supported name for this typed, nontransient refusal. Neither
   `situation.rs` nor the overlays were edited in this round.

Default project tests passed (489 top-level results), as did `test-support` (490),
the 14 page-error tests, and clippy. The four targeted host groups passed: `record_`
128 (1 ignored), `new_project_` 59, `goal_tests` 145, and `work_items_record_tests`
114 (1 ignored).

Endpoint `aa5174f3e553e86c3265c27fb0915b0c5e0011be` is clean. No changed path has
an existing `desktop/SOURCES.tsv` entry. Attribution and diff checks passed; the
inventory audit checked 1,320 of 1,323 rows with no stale hashes or verbatim changes.
The whole host binary ran once at this endpoint (`f1-fix2-whole-host.log`, exit 101):
**757 passed, 1 ignored, 3 failed**, exactly the known baseline:

- `nav_bridge::tests::each_frame_hands_the_view_the_motion_and_passes_the_preferences_on`
- `msaa_tests::a_fresh_install_starts_in_black_and_saved_preferences_keep_their_theme`
- `viewport_tests::fullscreen_bar_clears_native_chrome_and_undo_redo_keep_working`

The #174 keyring flake did not appear.
