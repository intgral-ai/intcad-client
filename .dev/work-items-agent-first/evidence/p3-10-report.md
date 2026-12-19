# Plan 3 Task 10 — readable, keyboard-usable panel; panel checklist

Checkout `/home/hyjing/Code/intgral/intcad-client-work-items-t2fix`, branch `feat/work-items-agent-first-p2t3`.
Final commit `d69cdaf6`.

## Named browser tests (EN/ZH, all fixtures three times)

| Test | What it proves | Commit |
| --- | --- | --- |
| `noTechnicalTextOutsideDisclosure` | Refs, tips, account ids and private paths never appear in visible text, titles or accessible names; the disclosure is present, keyboard reachable and its Copy carries the technical value. | `a06e9fe5` (fixture), green `63be1003` |
| `oneVisiblePrimaryAt1024x720` | A 24-row acceptance review at 1024×720 has exactly one submit action, and wheel-scrolling the body keeps it visible at the bottom-right. | `a06e9fe5`, green `63be1003` |
| `goalJourneyByWheelTabEnter` | Wheel to the end of a long review, tick the manual row, Tab reaches the one primary, Enter submits the reviewed action. | `a06e9fe5`, green `63be1003` |

The page numbers checked by the existing fixtures and by these scans: every Work Items view
(list, detail, goal flow, acceptance, comparison, history, result/snapshot, notices, forms) in
EN and ZH, signed in and signed out, with hostile refs, tips, hashes, account ids and paths in
the fixture state. User-authored text (titles, descriptions, quotes, design names) is project
content and is not treated as application copy.

## Panel checklist (Task 10 owns every unchecked item in the section)

| Item | Result |
| --- | --- |
| Failed Save As from an untitled design | Native status is the right place (`d69cdaf6`): the untitled session has no project file to own a banner, so the panel stays empty and the test asserts no banner, no path and the failed Save As named in the native status. |
| Browser fixture establishes clicks only; wheel/Tab/Enter reach | The three named fixtures above (`a06e9fe5`, `63be1003`). |
| Standalone requirement-edit fallback without `apply_human` | Confirmed trusted and signed in: reached only from the native page's `receive` (page activation, signed-in account) and records as `Actor::human` with that account's own record writer. No second entry added. |
| History says "selected tip" / "所选提交" | Fixed in `63be1003` ("match this version" / "与此版本一致"). |
| Old goal review disclosure not copyable | Fixed in `63be1003`: the old page's disclosure now carries the same Copy control. |
| Acceptance submit has its own handler | Stated reason in `63be1003`'s review and here: the acceptance writer needs the frozen review pins and the exact ticked row set, which `apply_human`'s request model does not carry; the handler already enforces page activation, the current account and the current review, so no second entry was added. No code. |
| Acceptance interruption after the write | Its own text assigns the post-write case to Task 11's matrix; left there (not a Task 10 code change). |
| Editing-copy banner "Editing branch <name>" | The active-copy banner already says "You're editing a copy for “{goal}”." / "You're viewing a separate copy." with the values in details; the unused branch wording is removed with its deferred-key entry (`18773691`). |
| "Accept now, deliver later" checks the invoking checkout (P3) | Ruling needed (below): proving the destination is clean needs a destination checkout read in a second copy; the controller already rated it P3 and closure does not write the destination. Not built. |
| Manual-requirement waiver shows author/reason as unavailable | Fixed in `63be1003`: the delivery readback accepts a waived manual row and reads the pinned decision; `panel_delivery_result_reads_a_manual_waiver_from_its_decision`. |
| "View delivered model" with only another model | Fixed in `63be1003`: one true sentence ("This delivered version has no model file that can be shown here.") beside "Show a model from this delivered version…". |
| Unpinned legacy closure fallback | Fixed in `63be1003`: an unpinned legacy receipt says its evidence is unavailable instead of guessing a closure; `panel_delivery_result_does_not_guess_an_unpinned_legacy_closure`. |
| Reopened comparison: a resolved imported file disappears | Ruling needed (below); needs the imported paths kept with the saved comparison. |

## Evidence

- RED `a06e9fe5` on a clean commit: the closure group shows the manual waiver row missing and the
  unpinned legacy receipt still matching a guessed closure; the page-word test fails on
  "selected tip" (`p3-10-red-project.log`, `p3-10-red-words.log`). The browser fixtures pass on
  the unchanged bundle for the pages they guard; the named tests fail to *exist* before this
  commit.
- GREEN `63be1003` and `d69cdaf6`: five closure delivery-result tests; the page-word/actor tests;
  all ten headless fixtures EN/ZH three times; the seven UI suites (119) and `window_work` (14);
  project default and `test-support`; strict Clippy both modes; wasm; MCP; bundle `--check`;
  attribution (15) and inventory (1,326 checked, zero stale). Whole host at `d69cdaf6`: 925
  passed, one ignored, exactly the three known baseline failures.
- Logs: `p3-10-{red-project,red-words,browser-green,ui-green,project-green,project-all-green,clippy,clippy-test-support,wasm-mcp-green,bundle-green,words-final,whole-host,browser-final}.log`.

## Rulings needed (each needs a new mechanism; simpler alternative given)

1. **Reopened comparison, resolved imported file** (`panel_compare.rs:378,516`). Choosing another
   side for a file whose imported result was already resolved needs the comparison to know which
   paths its saved state resolved. Simpler alternative: one `third: Vec<{path, mode, object}>`
   list in the existing private checkpoint (same file, `#[serde(default)]`, no version bump),
   loaded into `PathChoice` on reopen; `choose` already restores the conflict in the pinned
   checkpoint, so no new writer is needed.
2. **"Accept now, deliver later" destination cleanliness (P3).** Checking the destination when it
   is open in another copy needs a destination checkout read under that copy's writer; the
   controller already rated it P3, closure writes nothing to the destination and a later
   delivery refuses a dirty target. Simpler alternative: keep it as recorded — no code.
3. **#198 foundation P3s.** No location was given in the brief; not changed here. If the two
   items are named (read-failure headings, a stale "not saved" refusal), they are small panel
   changes for a follow-up.

## Review fix 1

- **One shared scan, used by every fixture.** `tools/work-items-browser/scan.mjs` pushes states whose technical values are unique sentinels — a filesystem path, a project path, an item id, a relation code, a ref, a hash and an account id — through the home, detail, goal, comparison and notice surfaces, and checks visible text, `title` and accessible names: no sentinel may appear outside the collapsed details. `fixture.mjs` calls it after **every** fixture, so all ten fixtures scan in EN and ZH on all three runs. It also opens every technical disclosure from the keyboard and requires a keyboard-reachable Copy.
- **Leaks fixed** (`fb989624`): the retained editor path, linked-item ids/relation codes and "Branches and revisions" in the detail view; comparison headings and accessible names now show the design's name (folder added only when two rows share a name) with the full path in its copyable details; the restore changed-path list and the "Delivery commit"/"交付提交" option are plain words with paths in details; "checking delivery receipts", "result commit" and the snapshot/result diagnostics are plain and copyable; the history close focuses its trigger only when it is reachable and otherwise the heading.
- **Named tests strengthened.** The 1024×720 test asserts the whole primary stays inside the viewport after wheel-scrolling; the keyboard journey ticks the manual row with Space, submits with Enter and checks focus returns to the review entry after Back.
- **RED** `e644bbf8` (`p3-10-fix1-browser-red.log`): the shared scanner fails on the retained-editor filesystem path in `en/home`, on the unchanged bundle. **GREEN** `fb989624`: all ten fixtures EN/ZH ×3, bundle `--check`, the host word/key/actor tests, the seven UI suites + `window_work`, project default and `test-support`, attribution and inventory.
- Not separately driven: the 1024×720 wheel/bounds assertion for the decision and restore pages. They use the same `WorkItemsReview` frame (fixed footer outside the scrolling body) and the shared scanner's keyboard and Copy checks cover them; the acceptance page is the driven case.

## Review fix 2

- **Prepared delivery** (`ComparisonView.tsx`): candidate files and models show the design's name (folder only on duplicate names); full paths, objects and the tree stay in copyable details; preview aria labels and image `alt` use the name.
- **Result / snapshot** (`SnapshotView.tsx`): evidence rows show the design name with the path in copyable details; a requirement is named by its label and its id only in details; every notice path goes through the copyable disclosure; the linked-definition disclosure now receives the real words, so its Copy control has an accessible label; result labels say "the checked version" / "the delivered version" among "result commit"/"回执提交" leftovers in the snapshot and history overlays.
- **Scanner gaps closed**: sentinels are injected into `definition.links` (the rendered place), comparison conflicts are kept, and a prepared-delivery comparison state with candidate files/models was added; `alt` is scanned; every technical disclosure must have a keyboard-reachable Copy with an accessible label; `check-record.mjs` runs the shared scanner on its own harness; the delivery fixture drives a hostile restore path and snapshot notice path; the keyboard journey now presses Escape before submitting and asserts no write was posted.
- RED `6be1cba0` (`p3-10-fix2-browser-red.log`): `en/prepared delivery: the project value … is outside the details`. GREEN `8cefd130`: all ten fixtures EN/ZH ×3, bundle `--check`, attribution, inventory, the host word/key/actor tests, the seven UI suites (`p3-10-fix2-*.log`).
