# R16c report (PR #145) — contribution rows and open-copy header off the owner

Branch `feat/work-items-desktop-actions`, base `51686a02e551443adbb606812619b0bd51e2919c`.
Local commits only. No push, CI, merge, GUI or other worktree was touched.

## Status

Done for the requested paths. The contribution scan and checkout/header reads now run on one
bounded worker. No real-window acceptance is claimed; this round does not replace #145 acceptance.

## Commits

- `b3c75a89abc9c38e132b9c596228f10bf44e7455` — tests-only RED: new host routes with a
  deterministically paused read, stale/navigation, typed failure, normal empty and refresh
  recovery; project limit/refresh test; test-support pause/fail/busy instrumentation.
- `b8a3cfcca8e0d64d48e4a075a8290d73b6b44c30` — implementation: one shared bounded read job,
  request identity, pending/error read model, typed read-only notices, worker polling, UI overlays,
  locale keys, rebuilt bundle/inventory and provenance ledger.

## Call sites and behavior

- `panel.rs` `read`, `open`, `refresh` and `observe` no longer build `checkout` or contribution
  rows synchronously. They install `WorkItemsReadJob` with a request carrying canonical root,
  context, read generation, selected item and the selected item's discovered ref/tip pins.
  `close` bumps the generation, clears the pending job and stops claiming a pending header.
- `WorkItemsReadJob::run` consumes the job and creates exactly one `bounded_history(false)`
  handle (60 s / 2048 commands). That single handle reads the open checkout
  (`has_head`, `HEAD`, `symbolic-ref`, header label/author) and the selected item's rows. It is
  never stored for later calls.
- `panel_compare::contributions_bounded` now shares the caller's handle and propagates Git
  read/limit errors. `cached_contribution`, label and author reads cache only successful results;
  a failed or partial lookup is no longer cached as an authoritative "no label". The existing
  `contributions`/`contribution_label` wrappers keep the 5 s/512 owner budget for project-layer
  tests only.
- `Panel::complete_read` applies only while the request still equals the pending root/generation/
  selection/pins. A same item id in another project is rejected (`panel_contribution_read_of_
  another_project_cannot_apply_here`). Pending keeps known rows/header and marks them pending;
  success replaces them; failure clears them and shows `Situation::Slow` or the typed
  `of_integration_read`/`of_git_read` notice (action `retry_read`), never an empty success.
  A real zero is a successful empty row list.
- `tickets/work_items_read.rs` is the native owner worker. `poll_background` (always-run) and
  `tickets::receive` poll it; the worker requests a repaint through a cloned context when done.
  reaping is `is_finished` + `try_recv`, never a blocking join. The latest pending job is started
  only when the slot is free, so idle frames start no second scan. `tickets::receive`'s close
  path drops an older completion by request mismatch.
- UI: new `contributionsPending`/`contributionsError` on `detail`, `checkoutPending`/
  `checkoutError` on the snapshot. `CheckoutNote` shows the localized reading line, a typed
  read-only notice, or the known header identified as pending. Contribution Compare/Open are
  disabled while pending. New EN/ZH keys are in `assets/locales/pending/work-items-copy.json`.
- Legacy-only mode is unchanged; a detached checkout is still `detached` and never a
  contribution. Save/publication ownership, authorization, Tickets defaults and the generic write
  hold are untouched.

## Budget evidence

- The project test resets the real budgeted-spawn counter, runs the worker, asserts the scan used
  more than zero and at most 250 commands. It then charges a simulated 61 s spawn cost and asserts
  the real bounded handle fails as `slow`/`retry_read` for both the header and rows, followed by a
  normal-budget refresh that recovers the row and header. The worker passes only the one bounded
  handle to every checkout/row read; the test asserts the scan really used that budget and stayed
  within the normal ≤250 command target.
- Remaining owner-thread Git work outside the requested paths, reported accurately: store
  open/exact reads, discovery, item definition, requirement models/checks, edit target and events
  still run synchronously. The two checkout-adjacent reads left in `detail` (`symbolic-ref` for
  open delivery targets and `for-each-ref refs/heads`) each use their own `final_probe` 1 s/1
  command budget. No foreground wait was replaced by a larger synchronous budget.

## Tests (RED then green)

- RED on `b3c75a8`: `r16c-red-project.log` — project limit test failed (`EXIT=101`);
  `r16c-red-host.log` — 5 new host tests failed (`EXIT=101`).
- Green on `b8a3cfc`, clean: `r16c-green-project.log` — 2 targeted project tests (`EXIT=0`);
  `r16c-green-host.log` — 5 targeted host tests (`EXIT=0`). The paused-read test proves the owner
  answers page state and frames while the worker is blocked; the stale test navigates to a second
  item while the old scan is paused and proves the old completion is dropped; the failure test
  asserts `situation=slow` and `action=retry_read`, not `[]`.

## Final checks (on `b8a3cfc`, clean)

- `r16c-final-project.log`, `r16c-final-project-support.log`, `r16c-final-host.log` (185 passed),
  `r16c-final-mcp.log`, `r16c-final-locale.log`, `r16c-final-clippy.log`,
  `r16c-final-desktop-cli.log`, `r16c-final-wasm.log`, `r16c-final-browser.log`
  (`FAILED_RUNS=0`), `r16c-final-hygiene.log` (`DIFFCHECK=0`) all `EXIT=0`.
- `r16c-final-solidcraft.log` `EXIT=101` with exactly the three known baseline failures:
  `msaa_tests::a_fresh_install…`, `nav_bridge::tests::each_frame…`,
  `viewport_tests::fullscreen_bar…`.
- Commands used `CARGO_TARGET_DIR=/tmp/opencode/work-items-actions-target`,
  `CARGO_BUILD_JOBS=4`, `--manifest-path desktop/Cargo.toml --locked --offline`; no native
  `--target`. Browser ran only through `run-browser.sh`; the bundle was generated with
  `tools/build.mjs --write` against the pinned Mastra checkout, then verified with `--check`.

## Changed expectations / test callers

- Existing project unit checkout tests now execute the real pending job via `test_read_now`
  before asserting the same checkout/row fields; no assertion was weakened.
- Existing project integration callers in `work_items_commands.rs` call the public
  `take_read_job`/`complete_read` through a small `settle_read` helper after `open`/`refresh`, so
  they still exercise the real job rather than bypassing the worker. Host contribution/goal
  fixtures drive the real always-run poll until the read finishes after `open`/`refresh`.
- Serialization tests now expect the new read-model keys; `host.ts`, the page bundle and
  `inventory.json` were regenerated, and `SOURCES.tsv` records the new pending-locale digest.
- New tests are additive. `panel_contribution_read_of_another_project_cannot_apply_here` and the
  real 61 s budget assertion were added with the implementation, so they have no separate RED
  replay; the earlier RED test covers the same limit/recovery path through the public snapshot.

## Risks / limits

- Discovery and definition/activity reads remain on the owner; a huge item list can still take
  time. This round moved only the contribution scan and checkout/header reads.
- A refresh failure clears the header and rows and shows the typed notice. Known data is
  preserved only while a read is explicitly pending, which is the requested distinction.
- The pause/failure hooks are test-only and root-scoped; the limit test uses the real budgeted
  handle with a simulated spawn cost rather than a fake error.
- The web bundle build depends on the pinned Mastra checkout
  (`../.dev/work-items-tickets-evidence/mastra`); no generated asset was hand-edited.

# R16c fix round 1 — stale header, close/overlap, pending row actions, comparison retry

Base: `2aebc4f360c1883211b6c6cf5e3d1ad4e5596ec3` (R16d handoff, preserved; its reviewer only reads
that commit). Local commits only. No push, CI, merge, GUI acceptance or other worktrees.

## Commits

- `513a39cfaa2b9cc02f0459a965b5e682f28f968a` — tests-only RED: same-root refresh store failure,
  pause→close header verification, retained Open/Compare during pending, comparison header retry,
  root-scoped read-start instrumentation.
- `772e60724ab9216fd8cd2f0bc3e934b983a395f7` — fixes: clear stale header on store failure,
  header-only verification after closing a pending refresh, refuse retained row actions while
  pending, native `ticket_work_items_read_retry`, comparison-local retry button, regenerated bundle.

## Finding dispositions

1. **Same-root refresh store failure** (`read` `Err` arm): the previously verified header is now
   cleared (`checkout = None`) and the generic store failure is shown. `previous_checkout` is not
   presented as current. A valid subsequent refresh restores the verified label.
   Test: `panel_refresh_store_failure_never_presents_the_last_header_as_current` keeps `.git`
   present and sets `extensions.partialClone` to force the real `exact_local_reads` `Err` path,
   then unsets it and verifies recovery.
2. **Close while the header is refreshing**: `close` no longer marks the retained header current.
   If `checkout_pending` was true it schedules one fresh header-only read (same bounded worker);
   if no worker can be scheduled it clears the header and shows a typed unavailable notice. An
   already verified header is preserved when no refresh was outstanding. Test:
   `panel_close_during_a_header_refresh_keeps_reading_instead_of_promoting_it` and host
   `tickets_closing_detail_during_a_header_refresh_never_promotes_the_last_copy`.
3. **Retained row actions during pending**: `contribution_copy` and `start_comparison` now refuse
   with an explicit “still being read” refusal while `contributions_pending`; after completion both
   work normally. `contribution_design` (the separately confirmed started receipt) is untouched.
   Tests: `panel_retained_contribution_actions_refuse_while_the_list_is_pending` and host
   `tickets_a_retained_row_cannot_start_a_comparison_while_the_list_is_pending`.
4. **Comparison retry**: the comparison header now offers a real bounded, read-only
   `ticket_work_items_read_retry`. `Panel::retry_read` starts a header-only job without closing the
   comparison or refreshing the item list; a failure keeps the comparison and shows the typed
   notice, a later retry recovers it. The generic full refresh remains refused with a comparison
   open, so the old fallback would have been ineffective. Test:
   `tickets_a_comparison_keeps_its_review_while_the_header_retries` (also asserts the full refresh
   is refused).
5. **Frontend fixture**: local `browser/check-checkout.mjs` now shows visible pending rows/header,
   failed detail+header notices, successful refresh, and EN/ZH keyboard retry with an exact
   one-message delta. Detail retry sends `ticket_work_items_refresh`; comparison retry sends
   `ticket_work_items_read_retry`. No extra actions are accepted. Fixture SHA-256:
   `985a725ae5348207179d82949451fcdda8e4fc0f199086ec337f644a60c1aa4b`
   (`r16c-fix1-browser-fixture.sha256`). Run only through `run-browser.sh`.

## No duplicate scans

`tickets/work_items_read.rs` now counts started workers per checkout for host tests. The close test
shows one refresh starts one worker, 50 idle frames start none, close queues the header verification
without starting a second worker while the first occupies the slot, and after the stale completion
exactly one fresh worker starts; further idle frames start none.

## RED evidence on `513a39c`

- `r16c-fix1-red-project.log` — 3 new project tests failed; `EXIT=101`.
- `r16c-fix1-red-host.log` — 3 new host tests failed; `EXIT=101`.
- `r16c-fix1-red-browser.log` — expanded fixture failed waiting for the comparison
  `ticket_work_items_read_retry` action (old dist posted the ineffective generic refresh);
  `EXIT=1`.

## Green evidence on `772e607`

- `r16c-fix1-green-project.log` — 52 targeted panel tests; `EXIT=0`.
- `r16c-fix1-green-host.log` — 8 targeted read tests; `EXIT=0`.
- `r16c-fix1-green-browser.log` — `FAILED_RUNS=0`; `EXIT=0`.

## Final checks (on `772e607`, clean)

- `r16c-fix1-final-project.log`, `r16c-fix1-final-project-support.log`,
  `r16c-fix1-final-host.log` (192 passed), `r16c-fix1-final-mcp.log`,
  `r16c-fix1-final-locale.log`, `r16c-fix1-final-clippy.log`,
  `r16c-fix1-final-desktop-cli.log`, `r16c-fix1-final-wasm.log`,
  `r16c-fix1-final-browser.log` (`FAILED_RUNS=0`), `r16c-fix1-final-hygiene.log`
  (`DIFFCHECK=0`) all `EXIT=0`.
- `r16c-fix1-final-solidcraft.log` `EXIT=101` with exactly the same three known baseline failures
  (`msaa_tests::a_fresh_install…`, `nav_bridge::tests::each_frame…`,
  `viewport_tests::fullscreen_bar…`).
- Commands used the same `CARGO_TARGET_DIR`, job count, manifest, locked/offline and no native
  `--target` as R16c. Bundle was regenerated with `build.mjs --write` and checked with `--check`.
  Generic Assistant/MCP write hold and Tickets defaults were not touched.

## Changed expectations / gaps

- The RED start-count hooks had no arguments; the implementation makes them checkout-scoped
  (`test_reset_work_items_read_starts(root)` / `test_work_items_read_starts(root)`) so parallel host
  tests do not share counts. The tests and test-support wrappers were updated accordingly.
- Existing project integration callers and contribution/goal fixtures still settle the real read
  worker; no assertion was weakened.
- Gaps: a same-root store failure now has no header at all (generic store notice only), which the
  brief permits; close queues verification behind an already occupied slot rather than joining it;
  the retry is header-only and does not re-read contribution rows; the browser fixture injects
  page state and is not real-window acceptance.

# R16c fix1b — retry request identity and provenance reconciliation

Base: `772e60724ab9216fd8cd2f0bc3e934b983a395f7`. Local commits only. No GUI, delegation,
other worktree, push or CI. R16d ownership and the generic Assistant/MCP write hold remain untouched.

## Commits

- `5d528aa392915b4ea4dd75989ab0688a06a5c343` — tests-only RED: pending joint read must not be
  discarded by a retry; live comparison retained while a stale/overlapping retry is refused;
  host stale-after-navigation and duplicate-retry routes.
- `2b9bee80500593a01f78dfa9c6fc39d2d3819da2` — fixes: comparison-named retry with pending/stale
  guards; action/bundle identity; reconciled #145 SOURCES.tsv records.

## Concern 1 disposition

`Panel::retry_read` now takes `(context, comparison)` and requires:

1. the snapshot context still equals the request context;
2. the named comparison is still the open one;
3. no read (`checkout_pending`, `pending_read` or `pending_read_job`) is already running.

A stale queued action from a closed comparison is refused before `next_read`, so it cannot discard
a pending joint read. A duplicate retry while a header read runs returns `NotReady` and leaves the
first request intact. A legitimate live-comparison retry still starts a header-only bounded read
and does not clear the comparison. The action now carries `comparison` through `host.ts`,
`WorkItemsComparisonView`, and the local fixture; the Rust action parses and forwards it.

Covering tests:

- `panel_retry_read_never_discards_a_pending_joint_read`: keeps a joint selected-item job, refuses
  the retry, then runs the original completion and proves `contributionsPending=false`, one
  retained row.
- `panel_retry_read_keeps_a_live_comparison_and_refuses_stale_or_overlapping_requests`: live retry
  succeeds; duplicate while pending is refused; a closed-comparison retry is refused.
- Host `tickets_a_stale_comparison_retry_does_not_discard_the_joint_refresh`: cancel the comparison,
  pause a refresh, send the old retry, then release and prove rows settle.
- Host `tickets_a_duplicate_comparison_retry_waits_for_the_first`: failed retry, gated retry, duplicate
  refused, then comparison retained and header recovered.
- Browser fixture comparison retry now asserts the exact `comparison` id in the one sent action.

Note on the earlier fix1 RED: the host close test failed at `513a39c` on the not-yet-root-scoped
worker counter stub, not on its own behavior; the project close test at that SHA was genuine
behavioral RED. This round keeps both tests.

## Concern 2 disposition

Reconciled the 11 stale #145 rows in `desktop/SOURCES.tsv`: `assistant_web.rs`,
`dialogs.rs`, `file_tree.rs`, `file_tree_panel.rs`, `lib.rs`, `save_job.rs`, `sketch_text.rs`,
`tickets.rs`, `dist/assistant.js`, `dist/style.css`, `inventory.json`.

- Every `desktop_sha256` now equals the current bytes; the frozen `source_sha256_70e6855`
  values are unchanged.
- Dispositions where current bytes differ from the frozen source are now `derived` (previously
  `verbatim` for `dialogs.rs`, `save_job.rs`, `sketch_text.rs`, `dist/assistant.js`,
  `dist/style.css`, `inventory.json`); already-derived rows stay `derived`. No new rows.
- The three Assistant bundle rows' rights basis now says the working bundle is rebuilt from the
  reviewed page source and pinned Mastra checkout, notices retained.
- Full audit at final HEAD: `HASH_AUDIT=0 checked=51 stale=0` over every `0996a1b..HEAD` changed
  path that has a SOURCES.tsv row. `tests/test_product_attribution.py`: 14 tests OK.
  `build.mjs --check`: what is checked in is what the source builds. `DIFFCHECK=0`.

## Evidence (`r16c-fix1b-*`)

- RED on `5d528aa`: project `EXIT=101` (2 failures); host `EXIT=101` (2 failures).
- Green on `2b9bee8`: project 2 targeted tests `EXIT=0`; host 10 targeted tests `EXIT=0`;
  browser `FAILED_RUNS=0`.
- Final on `2b9bee8`: project, project test-support, host (194 passed), MCP, locale, clippy,
  desktop+CLI, wasm, browser, hygiene all `EXIT=0`. Solidcraft full `EXIT=101` with only the
  three known baseline failures.
- Expanded browser fixture SHA-256 `ab405fb4b53c3fbc217263669b28870d05b06a749bac32bb7afdcc83d61b0279`
  (`r16c-fix1b-browser-fixture.sha256`); earlier fix1 hash `985a725a…` remains recorded.
  Browser ran only through `run-browser.sh`; bundle generated with `--write`, not hand-edited.

## Changed expectations / gaps

- `ticket_work_items_read_retry` is now comparison-specific; all tests and the page send the id.
  No compatibility shim is kept for the one-day-old action shape.
- The retry remains header-only and comparison-only; it does not re-read contribution rows, so a
  joint read is never replaced by it.
- Browser evidence is injected page state; no real-window acceptance is claimed.

### Controller verification of 2b9bee80500593a01f78dfa9c6fc39d2d3819da2

Final command list `run-r16c-fix1b.sh`; first/last records verified for RED at
5d528aa and green/final logs at 2b9bee8. Full host 486 passed plus the same three failures.
Controller ran `cargo test --manifest-path desktop/Cargo.toml --locked --offline` with:

- `-p intcad-project --lib -- panel_retry_read panel_refresh_store_failure_never panel_close_during_a_header panel_retained_contribution_actions` — 5 passed.
- `-p solidcraft --bin intcad -- assistant_web::work_items_read_tests` — 10 passed.

Logs `r16c-fix1b-controller-{project,host}.log` EXIT=0. Independently compared committed
bytes for 51 indexed paths changed vs 0996a1b; all match. Eleven rows changed since
2aebc4f, frozen source hashes unchanged. Saved the fixture as
`r16c-fix1b-ab405fb-check-checkout.mjs`, SHA-256 checked.
