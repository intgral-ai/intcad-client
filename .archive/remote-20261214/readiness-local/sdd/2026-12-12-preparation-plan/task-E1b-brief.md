### Task E1b: Add the reviewed A1, C1 and D1 fixes to the local joint snapshot and run the joint checks

Context: `client-014-joint`, branch `local/v014-joint-rehearsal`. Never push it. The reviewed E1a head is `08cdf59`, recorded in `progress.md`. These reviewed inputs are draft Client PRs:

| Fix | Head | Base | PR |
|---|---|---|---|
| A1 | `f54e4c2` | `develop` `0c62231` | #175 |
| C1 | `8ab9e38` | #145 `298e46a` | #177 |
| D1 | `12eef8e` | #145 `298e46a` | #176 |

The joint already contains `0c62231` (through #101) and `298e46a`.

- [ ] Before merging, recheck the upstream heads with `git ls-remote origin`: `develop`, `feat/work-items-91`, `feat/work-items-desktop-actions`, `feat/work-items-agent-first`, and the three fix branches. If any moved from the recorded SHA, stop and report.
- [ ] Merge `f54e4c2`, `8ab9e38` and `12eef8e` one at a time with `git merge --no-ff`, recording the conflicts of each.
  - Resolve conflicts so both intents survive. Do not invent behaviour.
  - For `desktop/SOURCES.tsv`, keep the union of rows and refresh each SHA-256 to the merged bytes. A `verbatim` row whose file changed becomes `derived`; keep the disposition the fix set otherwise. Add no rows that no input had.
  - If a fix's tests need adapting to newer joint APIs or fixtures, do it in a separate commit, limited to tests. Report any production-code conflict instead of resolving it by guesswork.
- [ ] Run the joint checks from a fresh, empty private `TMPDIR`, recording exact counts:
  - **Inventory, notices and contracts** (Client root): check every `SOURCES.tsv` row against the actual bytes (the three root notice rows resolve to `desktop/assets/render/notices/`); run `python3 -B desktop/tools/verify_vendor_notices.py --check`, `python3 -B tests/test_product_attribution.py`, `python3 -B -m unittest discover -s .github/scripts -p 'test_*.py'`, and `git diff --check`.
  - **ui-egui** (`desktop/`): `cargo test --locked -p solidcraft-ui-egui --test locale_ids --test account_entry`, plus `notice_words`, `web_text_order` and `dfm_review`.
  - **Desktop host:** the full `cargo test --locked -p solidcraft --bin intcad` suite. Name every failure. Three are known: `msaa_tests::a_fresh_install_starts_in_black…`, `nav_bridge::tests::each_frame_hands_the_view…` and `viewport_tests::fullscreen_bar_clears_native_chrome…`. Confirm that the A1 account tests, C1 `new_project_tests`, D1 `prefs_tickets_tests` and `assistant_ticket_writes_tests` all pass.
  - **Project and MCP:** `cargo test --locked -p intcad-project --features test-support` (the TMPDIR must be empty afterwards), then `cargo test --locked -p solidcraft-mcp`.
- [ ] **Assistant write route.** Confirm in the joint whether any desktop path runs `ticket.*`, `goal.*` or `work_item.*` writes for a chat turn. The controller found that `control.rs` `execute` reaches only the Engine registry, which returns "unknown command". If a route exists, add a test showing that a signed-out Assistant write leaves the project's ticket files unchanged. If none exists, record that the D1 rule is verified only at the guard decision.
- [ ] Commit any adaptation. Write `task-E1b-report.md` beside this brief. Include:
  - every input SHA and each merge SHA and tree;
  - each conflict decision;
  - command results and failures;
  - the route finding;
  - gaps;
  - the final HEAD and tree, plus the dirty status (it must be clean).
