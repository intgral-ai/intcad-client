# R18 — keep the result of a checked-out Work Items write visible after the reload

Status: DONE.

Branch `feat/work-items-desktop-actions`, worktree `intcad-client-work-items-actions`.
Base `4ff266ca1b1a9c8953ef24dafed019a28ece87a5`, clean. Final HEAD
`33652b67a8159cd488f9b20ce8d8ab09a4e328c4`, clean. Local commits only; no push,
merge, CI, GUI, fixture edit or `intcad-e2e`.

## Commits

- `96c5c5d` — tests-only: real checked-out delivery/undo/restore notice tests, forced
  uncertain/needs-recovery hook tests, per-project/dismiss/sign-out test, save-during-write
  tests, page-string EN/ZH guard, and the test-support delivery-change hooks. Behavioral RED
  recorded on this commit (below).
- `aaa6ba5` — product: host-owned terminal write notice, page-state field, dismiss route,
  save-refusal wording, and the existing comparison/change-confirm sites feed it through
  `WriteReport`.
- `1fd50bf` — page: notice component, host.ts types, View/WorkItemsView placement, pending
  EN/ZH locale overlay, regenerated `dist/assistant.js` and `inventory.json`.
- `8871750` — `desktop/SOURCES.tsv` working hashes for changed indexed files + the new overlay.
- `3a20ad5` — every new Work Items write route (definition/requirement/comment/contribution
  start) also clears a Recorded notice as “another action”; refreshed indexed hash.
- `33652b6` — no canonical-root lookup when no notice is kept (page-state fast path).

## Notice design

Owned by the host in `tickets/work_items_record` as `State::notices: BTreeMap<PathBuf, WriteNotice>`,
keyed by the canonical project root. It is outside `Panel.snapshot` and `goal.reply`, so the
reload cannot destroy it. Only the existing one typed write entry point (`write_finished`) stores
it: `WriteReport` gained `notice: Option<WriteNotice>`, and the two sites that already build a
`WriteReport` pass it from their typed outcome:

- formal delivery confirm (`tickets.rs`, from `Panel::comparison_delivery`): operation delivered,
  outcome recorded, delivery commit + receipt + installed design paths.
- `apply_publication` (`tickets/goal.rs`, from `DeliveryChangeWrite` + `DeliveryChangeOutcome`):
  operation delivery-undone/file-restored; outcome recorded, uncertain or needs-recovery with the
  typed `PageError`; the new change commit, original receipt path, and installed design paths
  filtered to design files (excluding `.intcad/` metadata).

`write_finished` stores a started write's notice even if the account epoch changed since
admission (it is a fact about the project, not an admission). No other function can admit
recovery or clear a pending restore/discard decision; the structural guard test stays green.
The notice is serialized as `workItemsNotice` in both page-state branches (snapshot and the
transient no-snapshot/legacy branch), filtered to `app.tickets.root`, so another project never
shows it. The page renders it above the list/detail and in `WorkItemsUnavailable` during the
reload gap.

### Lifetime

| Event | Recorded | Uncertain / needs recovery |
| --- | --- | --- |
| Design reload closes/reopens the tab | kept | kept |
| Tab switch in the same project, context/generation bump, hidden panel | kept | kept |
| Another project shown | kept in the map, hidden | kept in the map, hidden |
| Return to its project | shown | shown |
| A newer write to the same root | replaced | replaced |
| Starts another Work Items write in that root | cleared | kept (its hold is unresolved) |
| Dismiss control | cleared | not offered |
| Successful recovery resolving the hold | kept | cleared |
| Project close / sign-out / account switch | kept; text may remain, controls re-gated | kept; text may remain, controls re-gated |
| Refused/read-only request | unchanged | unchanged |

“Starts another write” covers compare prepare/publish, delivery confirm, goal/delivery-change
confirm, record retry/now, recovery run/force/restore/keep/discard, definition create/edit,
requirement add, comment, and contribution start. Read routes (history open/read, snapshot,
open, refresh) never dismiss it, so “View project history” does not remove the result.

Exactly one primary action is rendered: “View project history” for recorded results (selected
then history opened through the existing route) and “Check and recover” for unresolved results
(the existing `ticket_work_items_recovery_run` route, disabled while signed out). Technical
details are collapsed, copyable, and are the only place raw refs/commits/errors appear.

## Page state JSON per variant

Paths/commits below are illustrative; shapes and field names are the exact serialized values.
`workItemsNotice` is `null` when another project is shown.

Recorded, delivered:

```json
"workItemsNotice": {
  "operation": "delivered",
  "outcome": "recorded",
  "item": "goal",
  "itemName": "Bounded volume",
  "paths": ["Box.sc"],
  "file": null,
  "actor": "Alice",
  "at": 1797117695083,
  "commit": "0123456789abcdef0123456789abcdef01234567",
  "receiptPath": ".intcad/work-items/goal/events/<id>.json",
  "target": "refs/heads/main"
}
```

Recorded, delivery undone:

```json
"workItemsNotice": {
  "operation": "delivery_undone",
  "outcome": "recorded",
  "item": "goal",
  "itemName": "Bounded volume",
  "paths": ["Box.sc"],
  "file": null,
  "actor": "Alice",
  "at": 1797117695083,
  "commit": "89abcdef0123456789abcdef0123456789abcdef",
  "receiptPath": ".intcad/work-items/goal/events/<id>.json",
  "target": "refs/heads/main"
}
```

Recorded, one-file restore (replaces the delivery notice):

```json
"workItemsNotice": {
  "operation": "file_restored",
  "outcome": "recorded",
  "item": "goal",
  "itemName": "Bounded volume",
  "paths": ["Box.sc"],
  "file": "Box.sc",
  "actor": "Alice",
  "at": 1797117695083,
  "commit": "fedcba9876543210fedcba9876543210fedcba98",
  "receiptPath": ".intcad/work-items/goal/events/<id>.json",
  "target": "refs/heads/main"
}
```

Uncertain (kept until recovery; a second preview is refused by the existing hold):

```json
"workItemsNotice": {
  "operation": "file_restored",
  "outcome": "uncertain",
  "item": "goal",
  "itemName": "Bounded volume",
  "paths": [],
  "file": "Box.sc",
  "actor": "Alice",
  "at": 1797117695083,
  "commit": "0123456789abcdef0123456789abcdef01234567",
  "receiptPath": ".intcad/work-items/goal/events/<id>.json",
  "target": "refs/heads/main",
  "error": {
    "situation": "interrupted",
    "refusal": null,
    "details": "the delivery change result could not be verified",
    "summary": "The last operation did not finish.",
    "next": "Use Recover to finish it.",
    "action": "recover"
  }
}
```

Needs recovery:

```json
"workItemsNotice": {
  "operation": "file_restored",
  "outcome": "needs_recovery",
  "item": "goal",
  "itemName": "Bounded volume",
  "paths": [],
  "file": "Box.sc",
  "actor": "Alice",
  "at": 1797117695083,
  "commit": "0123456789abcdef0123456789abcdef01234567",
  "receiptPath": ".intcad/work-items/goal/events/<id>.json",
  "target": "refs/heads/main",
  "error": {
    "situation": "incomplete",
    "refusal": null,
    "details": "the delivery change tests need recovery",
    "summary": "The last operation did not finish.",
    "next": "Use Recover to finish it.",
    "action": "recover"
  }
}
```

(Page errors are localized by the host before serialization, as for existing notices.)

## EN / ZH strings

`desktop/assets/locales/pending/work-items-notice.json`:

| id | EN | ZH |
| --- | --- | --- |
| `ui.work_items_notice_title` | Last change | 最近一次更改 |
| `ui.work_items_notice_delivered` | The confirmed change to {item} was delivered to this project. | 已确认的 {item} 更改已交付到此项目。 |
| `ui.work_items_notice_undone` | The delivery to {item} was undone. This project is back to the version before that delivery. | 已撤销对 {item} 的交付。此项目已恢复到该次交付之前的版本。 |
| `ui.work_items_notice_restored` | The earlier version of {item} was restored in this project. | 已在项目中恢复 {item} 的较早版本。 |
| `ui.work_items_notice_recorded` | It was recorded in this project's history. | 已记录到此项目的历史中。 |
| `ui.work_items_notice_uncertain` | The change may have been recorded, but the app could not verify what changed. Check the project's history before trying again. | 更改可能已被记录，但应用无法确认更改了什么。重试前请检查项目历史。 |
| `ui.work_items_notice_needs_recovery` | The change was recorded, but this project's files may not be complete. Check the project and recover before continuing. | 更改已被记录，但此项目的文件可能不完整。继续前请检查项目并恢复。 |
| `ui.work_items_notice_by` | By {actor} · {at} | 操作者：{actor} · {at} |
| `ui.work_items_notice_you` | you | 你 |
| `ui.work_items_notice_history` | View project history | 查看项目历史 |
| `ui.work_items_notice_dismiss` | Dismiss | 关闭 |
| `ui.work_items_notice_recover` | Check and recover | 检查并恢复 |
| `ui.work_items_notice_project` | this project | 此项目 |

The uncertain wording never says “nothing changed” / “nothing was recorded”; the test checks both
language variants for those claims.

## Tests: RED vs coverage

Tests-only commit `96c5c5d` (production untouched; only test-support hooks):

- `r18-red-host-notice.log` @ `96c5c5d` — the five real/forced notice tests fail on the missing
  `workItemsNotice` (`Null` instead of `recorded`/`uncertain`), each `EXIT=101`. The forced test
  also proves the typed result + hold existed before the notice; it failed only on the missing
  host notice.
- `r18-red-host-save.log` @ `96c5c5d` — `EXIT=101`: `Ctrl+S during the reload was refused
  silently: None`; the real publication/reload state owned the save.
- `r18-red-web-text.log` @ `96c5c5d` — 12 passed, 2 failed: the page had no notice words in EN/ZH
  and the reading-order page state did not carry the new keys (`EXIT=101`).

Coverage after the fix (all at final HEAD unless noted):

- `r18-final-notice.log` — six tests green (`EXIT=0` each): real checked-out `main` delivery,
  undo and one-file restore each reload the open design (session uid changes, installed bytes are
  the ones the branch names) and the notice survives with exact commit/receipt/operation;
  forced uncertain and needs-recovery notices keep their hold, survive a design switch and a
  whole-project tab close/reopen, refuse a second preview, never say nothing changed, and clear
  when a successful recovery resolves the hold; two projects isolate the notice; sign-out keeps
  the text while `workItemsCanComment` gates recovery; dismiss works signed out; a newer write
  replaces the notice.
- `r18-final-host.log` — `254 passed; 0 failed; 1 ignored`, `EXIT=0` (all Tickets/goal/record/
  read/contribution/requirement/prefs host tests).
- `r18-final-guard.log` — structural recovery entry-point guard green, `EXIT=0`.
- `r18-red-host-*` above is the behavioral RED; `r18-red-web-text.log` is the page RED.

## Checks and results (final HEAD `33652b6`)

All commands use `CARGO_TARGET_DIR=/tmp/opencode/work-items-actions-target
CARGO_BUILD_JOBS=4`, `--manifest-path desktop/Cargo.toml --locked --offline`, no native
`--target`.

- `r18-final-host.log` — 254 passed, `EXIT=0`.
- `r18-final-project.log` — default project: 272 + 11 + 18 + 80 + 67 + 17 + 1 passed,
  `EXIT=0`.
- `r18-final-project-support.log` — `--features test-support`: same with 68 git tests,
  `EXIT=0`.
- `r18-final-locale.log` — `locale_ids` 7 and `web_text_order` 14 passed, `EXIT=0`.
- `r18-final-wasm.log` — wasm32 `cargo check -p solidcraft-ui-egui`, `EXIT=0` (pre-existing
  warnings only).
- `r18-final-clippy.log` — `-p intcad-project --tests -- -D warnings`, `EXIT=0`.
- `r18-final-bundle.log` — `build.mjs --check` (Mastra pin) says checked-in bundle is what the
  source builds, `EXIT=0`.
- `r18-final-browser.log` — repo wrapper, 18 runs, `FAILED_RUNS=0`, `EXIT=0`.
- `r18-page-check.log` — evidence-only headless DOM check (not a repository fixture): recorded
  EN, recorded ZH, uncertain EN, needs-recovery ZH; one primary action, details collapsed on
  mount, raw commit/ref absent until expansion, no dismiss on unresolved warnings,
  `R18_PAGE_CHECK=0`, `EXIT=0` (script `r18-page-check.mjs`).
- `r18-final-attribution.log` — 14 attribution tests OK, `EXIT=0`.
- `r18-final-hygiene.log` — inventory `rows=1320 checked=1317 stale=0 verbatim_changed=0`;
  `git diff --check 4ff266c..HEAD` `DIFFCHECK=0`; `git status --porcelain` empty.
- `r18-final-guard.log` — `work_items_recovery_guard`, `EXIT=0`.

## Gaps / notes

- No Windows run and no real-window/GUI acceptance; the browser evidence is headless Chromium
  plus the host’s real Git/editor state. No `intcad-e2e`.
- One full host run hit a pre-existing test-fixture cleanup race
  (`a_pending_reload_in_one_project_is_not_masked_by_an_owner_in_another`: fixture `Drop` got
  `DirectoryNotEmpty`); it passed alone and the rerun of the whole group was green. The worktree
  was not changed for it and it is outside this diff’s code paths.
- The repository browser fixtures were not edited (they pass unchanged); the controller can
  write the notice fixture against the page-state JSON above.
- A formal delivery into a target that is not checked out in this window still shows only the
  existing comparison result view; R18 sets the terminal notice only where the existing
  checked-out write path already builds a `WriteReport`.
- Uncertain/needs-recovery notices deliberately have no dismiss control; they end when a
  successful recovery resolves the hold. A failed recovery keeps both the hold and the notice.
- When the signed-in account exposes no name distinct from its id, `actor` is `null` and the page
  says “you”; no account id is shown outside technical details.
- Starting a read (history, snapshot, refresh, opening an item) does not dismiss a recorded
  notice, so the primary “View project history” route keeps the result visible.

## Fix round 1

Base: R17a fix round 4 endpoint `1b3602e2b40e5c8bcd845822df85ff879d7591ae`.
Tests-first: `f127aec20e3baa9b322bb90873c5431c3c9593d2`. The final RED run on
the base (`r18-fix1-red-final-goal.log`) executed 126 tests: 118 passed,
8 behavioral failures.

- **Wording:** the native `WriteNotice` maps the typed operation and outcome to the
  headline and summary once. The browser renders those two strings. The EN/ZH
  matrix pins all 18 combinations, including neutral headlines for both warning
  types, file name without directory for restore, and no claim that undo reverses
  other edits. The warning text and action use the same “Check and recover” phrase.
- **Admission and identity:** comparison confirmation reports a new receipt even
  if the target is not checked out. The failure carries its provisional receipt,
  target and commit only once the journal/ref mutation boundary is crossed. That
  same typed fact authorizes the unverified notice and R17a recovery admission.
  Goal Undo/Restore captures the operation, item title, file and actor before
  spawning, beside the job's checkout. A later page/account transition never
  supplies text to that completion. No-start, replay, stale and refused
  operations leave the previous result in place.
- **Lifetime:** each checkout keeps its unresolved warnings and newest recorded
  result. Warnings precede the recorded result; only the first notice can have a
  primary action. Recovering a checkout settles the panel retry holds, history's
  delivery warning, and the notice at the same owner transition, revealing any
  following recorded receipt. A warning cannot be dismissed. A recorded notice's
  dismiss message must match its checkout, commit and timestamp.
- **Actions and cost:** the host emits a primary action only when history or the
  shared recovery gate allows it. The view also withholds history while its own
  pending interaction would prevent the transition. Root canonicalization for
  notice lookup is cached on checkout observation; notice facts and localized
  copy are cached per entry and locale. Each frame still clones the visible
  payload for page JSON and recomputes live control eligibility. The existing
  Save As button and shortcut both use the same refusal before
  opening the file picker; destination checks at write time are unchanged.
- **Scope:** `Panel::begin_delivery_change_preview` consults
  `uncertain_delivery_targets`; its single-use confirmation publishes from the
  corresponding review, not a separate lookup. `goal::State::delivery_hold`
  projects `delivery_holds` into the selected history target's state.
  `start_delivery` and `confirm_delivery_outcome` (formal comparison delivery)
  do not consult either map, as requested. Candidate preparation is a review,
  so it does not replace a recorded result. The no-notice Work Items write
  routes report their fresh typed mutation result (or an unknown stopped worker)
  without changing those routes' existing journal settlement.

### Page-state examples

These are the notice fields within `TicketsState`, showing English text and
illustrative repository identifiers. `workItemsNotice` is `null` outside the
notice's own project. With an unresolved warning, additional warnings are in
`workItemsAdditionalNotices` and a newer successful result appears in
`workItemsRecordedNotice` with `primaryAction: null`.

```json
{
  "workItemsNotice": {
    "root": "/projects/box", "item": "goal", "itemName": "Bounded volume",
    "operation": "delivered", "outcome": "recorded", "paths": ["Box.sc"],
    "file": null, "actor": "Alice", "at": 1797125000000,
    "commit": "verified-delivery-commit", "receiptPath": ".intcad/work-items/goal/events/delivery.json",
    "target": "refs/heads/main", "primaryAction": "history",
    "headline": "The confirmed change to Bounded volume was delivered to this project.",
    "summary": "It was recorded in this project's history."
  },
  "workItemsAdditionalNotices": [],
  "workItemsRecordedNotice": null
}
```

```json
{
  "workItemsNotice": {
    "root": "/projects/box", "item": "goal", "itemName": "Bounded volume",
    "operation": "delivery_undone", "outcome": "uncertain", "paths": [],
    "file": null, "actor": "Alice", "at": 1797125100000,
    "commit": "proposed-undo-commit", "receiptPath": ".intcad/work-items/goal/events/delivery.json",
    "target": "refs/heads/main", "primaryAction": "recover",
    "headline": "Undo of the delivery to Bounded volume.",
    "summary": "The change may have been recorded, but the app could not verify what changed. Check and recover before trying again.",
    "error": {
      "situation": "interrupted", "action": "recover",
      "details": "the delivery change result could not be verified",
      "summary": "The last operation did not finish.", "next": "Use Recover to finish it."
    }
  },
  "workItemsAdditionalNotices": [],
  "workItemsRecordedNotice": null
}
```

```json
{
  "workItemsNotice": {
    "root": "/projects/box", "item": "goal", "itemName": "Bounded volume",
    "operation": "file_restored", "outcome": "needs_recovery", "paths": [],
    "file": "Box.sc", "actor": "Alice", "at": 1797125200000,
    "commit": "recorded-restore-commit", "receiptPath": ".intcad/work-items/goal/events/delivery.json",
    "target": "refs/heads/main", "primaryAction": null,
    "headline": "Restore of Box.sc for Bounded volume.",
    "summary": "The change was recorded, but this project's files may not be complete. Check and recover before continuing.",
    "error": {
      "situation": "incomplete", "action": "recover",
      "details": "the delivery ref advanced but its checkout or journal needs recovery",
      "summary": "This may have been only partly done.", "next": "Use Recover to check before trying again."
    }
  },
  "workItemsAdditionalNotices": [],
  "workItemsRecordedNotice": null
}
```

`primaryAction` is `null` for the third example because the page is signed out,
already recovering, or waiting for the current owner. The notice still shows its
text and technical details. Its only possible primary action is `"recover"`.

### Regression evidence

- The eight RED cases were the EN/ZH wording matrix, stale request retention,
  exact dismissal/history gating, detached-target delivery receipt, a formal
  comparison failing after its journal write, unresolved warning lifetime,
  late delivery-change subject from another checkout, and the Save As button.
- The first post-fix run recovered the injected comparison journal before
  the test sampled the page. The final test defers the normal scan with a save,
  verifies the real unresolved journal and warning while recovery is blocked,
  then checks that the warning clears when the scan actually resolves it.
- Coverage includes signed-out warning and hold retention, primary action
  suppressed by sign-out or a save, and the existing active-session reload
  tests. The settle loop continues to require `test_reload_pending == false`
  and an idle loader; the #172 implementation does not settle until the open
  admitted uid changes or its person explicitly keeps the design. The R18
  tests also check the new uid and reloaded bytes.

### Handoff

- `b21534f5` — native notice facts and presentation, recovery settlement and
  Save As dispatch, page rendering and regenerated bundle.
- `32d6cc20fc18fbb94d47b108d2de8b5b70ef6ad6` — standalone indexed hash
  update; clean R18 handoff.
- Separate host suites: goal 126, record 93 (one intentionally ignored child),
  read 10; default and test-support project suites passed (272 library tests
  each plus integration suites); locale 7, web text order 14, guard 2.
- Wasm check exited 0 with warnings; strict project clippy exited 0.
  `build.mjs --write` and `--check` exited 0; browser wrapper 18/18,
  `FAILED_RUNS=0`. Attribution and diff check exited 0; inventory
  `stale=0 verbatim_changed=0`. Logs are `r18-fix1-*.log`.
- No browser fixture changes. The wrapper verifies the existing browser
  coverage; the new wording and controls are verified at the native page-state
  boundary. The controller's notice-specific DOM fixture can use the examples
  above. No Windows or real-window validation.

## Fix round 2

Base: Part A endpoint `277d11704a98e76a30a41013b785ec24c8aacbd3`.
Tests-only `07f76da` produced three behavioral REDs in
`r18-fix2-red-goal_tests.log`: the earlier target was first, six warnings
were all shown, and the late restore still showed the previous delivery.
The late-restore test reached that assertion only after it had verified a
distinct Git commit, the original design bytes in the commit, and a new
session containing the restored design. The earlier version of the test
passed because both notices named the same item and actor.

The fix (`7833200`) keeps at most four warnings per checkout, at most one per
target. Within an account, the newest completion is first. A late older-account
result cannot overwrite a newer account's result or evict its warning; it can
replace a previous recorded result from its own account. Extra warnings fold
into one visible “More changes need checking” line after the fourth warning.
The line points to the first card's **Check and recover** action when available;
settling recovery clears the warnings and the overflow together. The retained
recorded card has a separate title and no primary action while warnings are
present. The approved build command regenerated the bundle (`06d0d37`).

Page state, showing the fields used by the card renderer (other receipt
fields are unchanged):

```json
{
  "workItemsNotice": {
    "target": "refs/heads/release-5",
    "outcome": "uncertain",
    "title": "Change needs checking",
    "primaryAction": "recover"
  },
  "workItemsAdditionalNotices": [
    {"target": "refs/heads/release-4", "title": "Change needs checking", "primaryAction": null},
    {"target": "refs/heads/release-3", "title": "Change needs checking", "primaryAction": null},
    {"target": "refs/heads/release-2", "title": "Change needs checking", "primaryAction": null,
     "moreUnverified": "More changes need checking. Use Check and recover to review them."}
  ],
  "workItemsRecordedNotice": {"outcome": "recorded", "title": "Last change", "primaryAction": null}
}
```

The Chinese titles are `更改需要检查` and `最近一次更改`. Overflow reads
`还有更改需要检查。请选择“检查并恢复”进行查看。`

A separate headless check of the built page passed in both languages. It
asserted the rendered heading order, visible overflow, and that the sole
primary button posted `ticket_work_items_recovery_run` with the current
context (`r18-fix2-retry-notice-dom.log`). The first attempt used language
codes as context tokens; the existing numeric context comparison rejected
the second push. The retry used successive numeric tokens, with no product
change or edits to the shared browser fixtures.

On clean `06d0d37218fe0a9867d17a00a87f62b57e58a048`, the three separate
host suites passed: goal 132, record 96 (one intentionally ignored child),
read 10. The bundle matched a clean rebuild and all 18 browser-wrapper runs
passed (`FAILED_RUNS=0`). See `r18-fix2-green-*.log`.
Both project test modes, the locale/web-text/recovery guards, wasm, and
project Clippy with `-D warnings` also passed. Part B ends at
`b8a8b5e991f8cfda8944aa4cdfcdb920cf8bf5dd`, the inventory-only hash update.
Attribution, inventory (`stale=0 verbatim_changed=0`), and
`git diff --check` from the dispatch base passed at that clean endpoint
(`r18-fix2-endpoint-*.log`).

After the R17a round-5 re-review, a late older-account warning for a target
already represented by a newer warning now sets that checkout's overflow
flag. The newer card and its target stay in place; even when it is the only
warning, it shows the existing “more changes need checking” text and shares
the same checkout recovery route. The host test parks a real restore for A,
records B's unverified warning for the same target, then releases A and
checks that the line appears and that successful recovery clears it and the
delivery hold. See `r17-a-regress-red-goal_tests.log` and the corresponding
green goal-suite run. No web source, shared browser fixture, or dist change
was needed.
