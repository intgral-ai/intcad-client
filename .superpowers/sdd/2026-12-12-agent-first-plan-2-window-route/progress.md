# SDD ledger — plan: /home/hyjing/Code/intgral/.dev/work-items-agent-first/2026-12-12-agent-first-plan-2-window-route.md

Approved by user. Isolated intcad-client-work-items-t2fix, feat/work-items-agent-first, BASE e2515a83c6103c0e37a4c60c4b028b7f83fbb105. Both approved specs available. Baseline p2-1-baseline.log: 163 passed, 3 ignored, EXIT=0.

## Pre-flight

| Tasks | Shared scope | Result |
|---|---|---|
| 1 | gate tests vs command implementation | Existing tuple output and historical evidence need separate treatment; R1 |
| 2 | new session module and host fixture | Consistent; no product writes |
| 3 | integration prerequisite and performance RED | R2 |
| 4 | save capture and actor tests | Consistent, use existing worker |
| 5 | native responses before panel exists | R3 |
| 6 | native dispatch before MCP schema | R4 |
| 7 | approval, classification and closed hold | R3, R4 |
| 8 | integration verification vs mandatory RED | R5 |
| 1/3 | gate, store, delivery, evidence tests | Preserve T1 semantics under budget and typed errors |
| 1/5 | named gate and decision records → requests | Notes distinct from blockers |
| 1/6 | work_items.rs command parameters → dispatch | Only bound review and current target |
| 1/7 | command schema → external tool inputs | Narrower than project commands |
| 1/8 | waiver → end-to-end fixture | Repeat at transport layer |
| 2/3 | window context vs foundation changes | Resolve lib.rs owner lifecycle without losing admission |
| 2/4 | control.rs, lease → save | Same admitted identity throughout |
| 2/5 | session → inbox | One source, live generation |
| 2/6 | binding → dispatch | Rebind only after native confirmation, immediately before opening the copy |
| 2/7 | host_bridge, control → admission | Existing capability checks retained |
| 2/8 | record tests → session restart | New binding, same persisted questions |
| 3/4 | action and worker → save | Preserve recording and dirty guards |
| 3/5 | snapshots → inbox | No owner scan |
| 3/6 | delivery reload and operation jobs | Reconcile even when hidden |
| 3/7 | typed limits → tools | No incomplete success |
| 3/8 | integrated native workers → fixtures | Use integrated baseline |
| 4/5 | record tests → inbox | Evidence follows actual save completion |
| 4/6 | start_for_work → dispatch | Consume one lease |
| 4/7 | control.rs → bound save tool | No direct fallback |
| 4/8 | save tests → journey | Preserve failures and attribution |
| 5/6 | goal.rs, request ids → worker | Generation-bound snapshots |
| 5/7 | readiness → admission | R3 |
| 5/8 | shared responses → host tests | No real UX claim |
| 6/7 | dispatch and tool operations | R4 |
| 6/8 | contribution and goal fixtures | Verify native result after reopen |
| 7/8 | ticket_write_hold and both transports | Generic paths remain held |

Ruling: R1 Keep persisted records readable, separate named command output from storage, report stale reviews as not satisfied; require verified review for new agent-requested waivers without invalidating historical decisions — approved evidence semantics — otherwise compatibility or false pass risk.

Ruling: R2 Start T3 only after reviewed #145 foundation is available, preserve both histories; separate integration verification from fresh budget tests — two independently evolving trees — otherwise duplicate worker logic.

Ruling: R3 Test-only ready window until Plan 3 provides working human controls; no generic write hold changes — people must be able to respond — otherwise a stranded decision.

Ruling: R4 Native WorkAction owns semantics; MCP only maps the enumerated schemas onto it without a dependency cycle — dispatch precedes transport — otherwise schema drift.

Ruling: R5 Existing green journey tests count only as verification; every behavior change needs a tests-only RED first — avoid synthetic failures — otherwise weak regression coverage.

## Execution

- [x] 1 Command evidence contract — BASE e2515a8; original ses_d961daa67ffe3FDut9uUAiUltH accidentally cancelled before any edits. User confirmed continuation. Sole replacement ses_d961a7b99ffevPZP9XkJwTDwrU dispatched; reuse passing baseline.
  - DONE_WITH_CONCERNS e2515a8..f65935c. Final test-support EXIT=0. Intermediate GREEN logs stamped with pre-fix HEAD are not clean commit verification.
  - Ruling: agent-proposed includes an alternative supplied or changed by an agent on a person-created open Decision — policy permits editing alternatives and the author of the original Decision does not establish authorship of later choices — otherwise a raw replacement could receive a waiver without review. Preserve unchanged historical person alternatives and readback. Delivery retains its existing record reply; gate and close supply the named report. Embedded legacy requirements remain non-authorizing.
  - Follow-up `daad363` tests-only RED EXIT=101 → `4e48bcb` GREEN. Final2 logs at 4e48bcb: 9 targeted passed, 614 project passed/25 ignored, EXIT=0. Diff check clean. Task review e2515a8..4e48bcb dispatched ses_d95fedaafffeKD0JfrVcOmWrxs.
  - Task 1 review FAIL at 4e48bcb. Round 1/5: incomplete provenance, candidate attribution vs cosmetic edits, unreadable duplicate-event actor, Git spawn budget.
  - Ruling: trace candidate/review for the chosen alternative independently of descriptive wording, using exact complete local history; on ambiguity require an app review — a person's copy edit is not proposal authorship — overly conservative fallback costs a fresh review.
  - Cannot-verify disposition: require shallow/replacement, over-limit and unattributed history tests in round 1. Prior hook RED was compile-only; existing behavioral green stands without retroactive RED. Schema tests inside f65935c are verification, not RED. Transaction expected refs flow from deliver.rs:316–339 to action.rs:769,957; add late checked-out race and non-closure source advance verification to task 3 at integrated foundation. Windows metadata behavior remains unverified until platform tests.
  - Task 1: minor (deferred): separate project metadata and non-regular fixtures; legacy no-requirement informational reasons belong in notes; align close_goal reply docs; clarify currentness for bare candidate reads before tools expose them. Triage at final review.
  - Round 1/5 returned `4e48bcb..5ef5950`; scoped re-review pending ses_d95fedaafffeKD0JfrVcOmWrxs. Controller rerun: 14 passed, 157 Git spawns at bound. Full project test-support 619 passed / 25 ignored.
  - Task 1: fix round 1/5 (3 addressed, 1 open — decision tip and provenance use different object views; commits 4e48bcb..5ef5950). Spec FAIL, Quality PASS. Round 2 base 5ef5950.
  - Ruling: the selected decision, candidate and provenance must refer to the same exact local objects through recording — the decision snapshot, not just historical attribution, determines what a person approved — mixed reads can record the wrong choice.
  - Round 2/5 returned `5ef5950..4bd24c3` (RED 105712e EXIT=101 behavioral; green at 4bd24c3: 15 window_contract, full project test-support 620 passed, 158 spawns near bound, hold unchanged, diff check clean). Scoped re-review dispatched to ses_d95fedaafffeKD0JfrVcOmWrxs.
  - Task 1: fix round 2/5 (code addressed, 1 open — the regression test does not reproduce the bypass: old code already refused its setup; commits 5ef5950..4bd24c3). Spec approved, Quality not approved. Round 3 dispatched to the original implementer: inverse test (human exact history, displayed agent candidate), pre-fix demonstration with store.rs reverted in the working tree, `local_item_kind` on the exact handle.
  - Round 3/5 returned `4bd24c3..73bfb0b`: inverse test fcee537; pre-fix demo (store.rs reverted in the working tree) shows old code recorded the displayed agent candidate, EXIT=101; green at 73bfb0b: 16 window_contract, full project test-support 621 passed, 158 spawns; diff check clean, hold unchanged. Re-review dispatched.
  - Task 1: fix round 3/5 (1 addressed, 0 open; commits 4bd24c3..73bfb0b). Task 1: complete (commits e2515a8..73bfb0b, review approved: Spec + Quality).
  - Task 1: minor (deferred): no dedicated replace-ref test for the exact requirement-kind read in choose_decision.
- [x] 2 Bind a session — BASE 73bfb0b; implementer ses_d95e00f52ffetymOWiTcH8lPHi dispatched (rulings on generations, one-session rule, rebind_to_copy, no Deserialize carried in the dispatch)
  - DONE_WITH_CONCERNS `376fdb9`: 2 host cases pass; missing `account/tests.rs` and `agent_chat/predict_tests.rs` in 73bfb0b prevent crate unit tests, including copy rebind. See `p2-2-green-ui.log`. Clippy fails outside this diff. Not yet ready for independent review.
  - Ruling: run an explicit `solidcraft-ui-egui --test window_work` target against the normal library in addition to reporting the broken unfiltered suite — frozen test sources are intentionally absent and the binding cases must actually run — test harness costs extra but must not change shared test config or hide the failure.
  - Ruling: rebind changes only the copy, not the project or person, and is allowed only from the current binding to a native confirmed contribution — a stale or unrelated checkout must never redirect an existing session — ambiguous transitions require a fresh bind. Check that a previous binding cannot end/re-admit or redirect the newer one, and preserve already-issued leases.
  - Follow-up `376fdb9..67b4998`: 11 integration, 2 host pass; 434 + same 3 host failures as baseline. `admit_with` at :540 still accepts a captured context without observing the live window; its test changed the generation through an explicit rebind, not a sign-out between frames.
  - Ruling: delayed approval must freshly observe the window, even before the next tick — the captured context is a comparison input, never current authority — otherwise an intervening change can issue a lease in the prior person's name. Add a behavioral RED against 67b4998. No general writes.
  - Task 6 handoff: native `ContributionStarted` only; verify receipt is still current off-thread before rebind, then open the copy without exposing a stale admission window. Keep ordinary manual Tickets actions person-attributed.
  - `aaade42` RED: delayed sign-out and switched project each incorrectly issued `WorkLease`; rebind-case failure was only a refusal variant. `f405cce` GREEN: 14 UI integration and 2 host cases passed, check/wasm/diff clean. Full host 434 + 3 known failures. Unfiltered ui-egui test carrier missing; clippy lib 14 failures outside work_items_session. Independent review of `73bfb0b..f405cce` (13 commits) dispatched ses_d959a5ca5ffeyCRcKjtBZGDbHq.
  - Task 6: delayed approvals call `admit_with(&mut app, &binding, &captured)` which now samples live state at admission. Immediate calls use `admit(&mut app, &binding)`.
  - Independent Spec PASS / Quality PASS. Controller verified no production `set_host_agent` or `rebind_to_copy` caller at f405cce. Missing test modules confirmed at 73bfb0b; checked the baseline failure list, reviewed diagnostics, re-ran both executable targets (14+2 passed; `p2-2-controller-{ui,host}.log`), diff check and unchanged MCP guard/defaults. No runtime write or platform acceptance claim.
  - Ruling: receipt provenance and agent attribution are hard gates for tasks 4/6, before their first production use — only test callers today and no Task 2 dispatch — a misplaced receipt could redirect work or attribute a person's edits to an assistant. Test rejection of a held or different-item receipt in the same project; match current session/plan and independently verify start tip before rebind. Never leave `host.agent` set on the manual host: test a manual command after an agent operation including failure. If opening fails, invalidate the session.
  - Minor follow-ups at native integration: avoid repeating `pass_host` per active frame while still sampling on admission, remove unused `UnknownSession`, and do not add side effects to lease construction before the captured-context check.
  - Task 2: complete (commits 73bfb0b..f405cce, review clean)
  - Pushed `f405cce1fc6a304461d8a8b8b4b70b10813bb80f`; remote, local and tracking ref agree; tree clean.
- [ ] 3 Integrate reviewed foundation and bound reads
  - Not started. Preliminary path overlap only at `db460fd..f405cce` vs `db460fd..51686a0`: 19 common modified files (12 project modules, 1 project test, 4 host tests, lib.rs/tickets.rs). Not a conflict count. Recheck at approved foundation SHA. No histories combined.
  - [ ] Integration hygiene: `0996a1b..f405cce` has 7 stale desktop_sha256 values among 49 changed indexed paths. Five since db460fd: apps/solidcraft-cli/src/main.rs, crates/mcp/{src/document_guard.rs,tests/ticket_write_hold.rs}, crates/project/{src/project/tickets.rs,tests/ticket_store.rs}; two since e2515a8: crates/ui-egui/src/{lib,tickets}.rs. Recompute the working hashes of all changed indexed paths from the resolved bytes, retain source hashes, verify attribution + explicit per-path audit after each task. Avoid carrying an unreviewed inventory-only commit across the two-branch integration.
- [ ] 4 Attributed saves
- [ ] 5 Human responses and inbox
- [ ] 6 Native worker dispatch
- [ ] 7 Shared exact tool list
- [ ] 8 End-to-end journey
- [ ] Whole-branch review
