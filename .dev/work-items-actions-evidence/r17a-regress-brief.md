# R17a/R18 — regression fix after round 5, plus the re-reviews' P3s

Checkout `/home/hyjing/Code/intgral/intcad-client-work-items-actions` only, branch
`feat/work-items-desktop-actions`, clean at `b8a8b5e9` (`<base>`). Same implementer as
rounds 4–5. Fence and process as in `r17a-fix5-brief.md`. Logs `r17-a-regress-*.log`;
append "After round 5" to `r17-report.md` (and one paragraph to `r18-report.md` for
item 4).

Both scoped re-reviews passed: **R17a "no open P1/P2" at 277d117** (root key, cross-root
action, typed constructors + guard, epoch ordering all ADDRESSED; the intermittent hold
test accepted as a test defect) and **R18 "no open P1/P2" at b8a8b5e**. What follows is
one regression the controller's full suite found, and their P3s.

## 1. Regression (must fix) — found by the controller's full suite

`assistant_web::new_project_tests::new_project_check_again_reports_still_unreadable_and_recovers_in_english_and_chinese`
fails deterministically at `277d117` and `b8a8b5e` and passes at `32d6cc2`:

```
panicked at apps/solidcraft/src/assistant_web/new_project_tests.rs:1917:5:
assertion `left == right` failed: en: the page keeps the failure
  left: Null
  right: "busy"
```

(3/3 alone and 2/2 in `new_project_` at `b8a8b5e`; 2/2 failing at `277d117`; 2/2 passing
at `32d6cc2`; log `sync-final-b8a8b5e-host.log`.) Round 5 did not touch that test or
the dialog; it changed how the host identifies a project root and when a root counts
as "current"/"replaced". The page lost the setup failure it must keep after a "Check
again" that still cannot read the project. Find the cause (do not adjust the test):
which round-5 change makes the page's setup error disappear — a root stored under one
key and read under another, the new `is_current`/replacement rule treating this
folder (history being started, unreadable on purpose) as replaced or not a project, or
a `read_again`/`project_closed` now clearing page state. Then check the neighbours
that share the mechanism: every piece of host/page state that round 5 re-keyed or now
drops when a root is "not current" — setup error, identity/setup hand-off from the New
Project dialog, record status, pending decisions, notices, holds — for a folder that
is not (yet) a readable project, is unreadable for a moment, or is being initialised.
The round-5 checks did not include the `new_project_`, `tickets_`, `record_`,
`contribution_`, `requirement_`, `prefs_` host groups; this time run them.

## 2. R17a re-review P3s (verbatim)

- P3 panel holds survive a same-path replacement: `panel.rs:537,546,551,2018-2026` + `work_items_record.rs:690-703`. Old checkout has an uncertain goal/delivery/comment hold; its directory is replaced by a different project behind the open design; `project_closed` drops host maps but not the panel's `PathBuf`-keyed holds, so the new project's same-id item/target is refused as "may have been recorded" until explicit recovery/restart. Remedy: clear those holds when `!root.is_current()`; test a held goal across replacement.
- P3 manifest-read failure reads as replacement: `project/mod.rs:329-335` + `work_items_record.rs:56-59,534-535,1341-1342`. A momentarily unreadable/malformed manifest makes `is_current` false; a started completion returns before notice/rescan and a recovery result is discarded. Remedy: distinguish Unreadable from Missing and defer the completion; test.
- P3 per-frame root rebuild: `tickets.rs:488-511` + `work_items_record.rs:710-733` (also 597-604). Every Tickets frame canonicalizes and TOML-reads each open session; `project_opened/closed` re-run `open_checkout_keys` per root (O(N^2)). Impact: UI-thread disk I/O; remedy: cache by open-session generation and pass the computed set.

### Rulings

a. **"Replaced" must be proven, never inferred from a failed read.** A root is treated
   as replaced only on positive evidence that a different project now lives at the
   path. Unreadable, missing-for-a-moment, malformed or mid-initialisation is "unknown":
   nothing is dropped, a started write's completion (notice, decision invalidation,
   rescan admission, recovery result) is kept and applied when the root can be read
   again, and nothing is admitted meanwhile. This is very likely the same root cause as
   item 1 — fix them as one rule and test both.
b. When a replacement **is** proven, everything keyed to the old project goes together:
   host maps and the panel's holds (`uncertain_delivery_targets`, goal/comment holds).
   One function, one test with a held goal across a replacement.
c. No disk I/O per frame for root identity: compute root keys when the set of open
   sessions or their paths changes (generation-keyed cache), not on every Tickets
   frame; `project_opened/closed` take the computed set. Show in the report where the
   remaining filesystem calls are and how often they run. The guard test may assert
   that the per-frame path does not call `canonicalize`/read the manifest.

## 3. R18 re-review P3 (verbatim)

New P3 — `work_items_record.rs:418-421`: account A's late completion for target T is dropped when account B's newer-epoch warning for T exists, with no overflow line; seq: A starts a write, switch to B, B records an unverified T, A completes; impact: A's commit/receipt silently absent while only B's T result shows; remedy: fold the older attempt into the overflow/`moreUnverified` line (or a secondary line) instead of returning, and test old-account same-target.

Ruling: an unverified result is never dropped silently. Fold it into the visible
"more changes need checking" line and keep enough identity that recovery resolves it
with the rest. Test the sequence.

## Tests first, checks, handoff

Item 1's existing failing test is the RED (record it on clean `<base>` first). For the
neighbours and for 2a–c and 3: tests-only commit, RED on that clean commit, then the
fix. Every recorded log starts with the SHA of a clean committed tree. Checks after the
fix, one host suite per cargo invocation: `assistant_web::goal_tests`,
`assistant_web::work_items_record_tests`, `assistant_web::work_items_read_tests`,
`new_project_`, `tickets_`, `record_`, `contribution_`, `requirement_`, `prefs_`;
`-p intcad-project` default and `--features test-support`; ui-egui `--test locale_ids
--test web_text_order --test work_items_recovery_guard`; `-p solidcraft-mcp --test
ticket_write_hold`; wasm; clippy `-p intcad-project --tests -D warnings`;
`cargo check -p solidcraft -p solidcraft-cli`; bundle `--check` and the browser wrapper
if the page changed; attribution; inventory audit; `git diff --check <base>..HEAD`.
Finally the whole host binary once (`cargo test -p solidcraft`) and list its failures
by name: exactly `nav_bridge::tests::each_frame_hands_the_view_the_motion_and_passes_the_preferences_on`,
`msaa_tests::a_fresh_install_starts_in_black_and_saved_preferences_keep_their_theme`
and `viewport_tests::fullscreen_bar_clears_native_chrome_and_undo_redo_keep_working`
are known and unrelated; any other failure is yours to explain. Inventory hashes last
and alone. Clean committed handoff; return status, commits, one-line test summary,
concerns.
