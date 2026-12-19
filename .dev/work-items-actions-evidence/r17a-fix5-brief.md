# R17a fix round 5/5 (last) — one spelling of a project root; plus R18 P3 polish

Checkout `/home/hyjing/Code/intgral/intcad-client-work-items-actions` only, branch
`feat/work-items-desktop-actions`, clean at `32d6cc20fc18fbb94d47b108d2de8b5b70ef6ad6`
(`<base>`). Same implementer as round 4 and R18 fix round 1. Requirements, fence and
process as in `r17a-fix4-brief.md` and `r18-fix1-brief.md`. Two parts, separate commits,
logs and report sections: **Part A** = R17a round 5 (`r17-a-fix5-*.log`, "Fix round 5"
in `r17-report.md`); **Part B** = R18 fix round 2 (`r18-fix2-*.log`, "Fix round 2" in
`r18-report.md`). Name the SHA where Part A ends.

Both re-reviews confirmed everything from the previous rounds as addressed: the
`started` truth table per worker kind, no trace from a write that never started,
owner-private fields, the decision rule, the account epoch (R17a); wording by
(operation, outcome), notices for every terminal outcome, lifetime, identity at
admission, gated controls, dismiss identity (R18 — "no open P1/P2"). Do not redesign.

## Part A — R17a: open findings (verbatim)

- **P2** Root spelling is not normalized consistently. `recovery_archive` compares the page’s `view.checkout.root` with `crate::tickets::root` (`work_items_record.rs:816-824`), while the page gets a canonical `Git::root` and the host a `Project::locate` plain path; the same mismatch affects `write_finished` decision/pending maps (`:333-352`) and goal/delivery publication roots (`Git::root`). On a symlinked/Windows project a legitimate restore/keep/discard is refused and a started publication’s decisions/rescan are not applied. Remedy: canonicalize once at capture and use one root form for page, maps and action; test a symlink/case-different page root.
- **P2/P3** `work_items_record.rs:828-836` looks a decision up only in the shown root’s map. A message carrying B’s shown/message root but A’s action id is not refused as a cross-root decision; it is treated as a B archive action, opens B’s Git and, on an action-id collision, can act on B’s archive. Remedy: check all decision maps for the action and refuse if its root differs; test root-B/action-A for restore, discard and keep.
- **P3** The guard does not detect an owner field becoming `pub(crate)` again (the owner declaration is skipped) and does not scan `WriteReport::recorded`/`disconnected`/`from_outcome` constructor calls; a future caller can call `write_finished` with `started:true` without a started worker. `project_opened/closed` are likewise public entry points. Remedy: compile-fail/private constructor token and guard visibility/constructor forms.
- **P3** `write_finished` handles notices before the account check (`work_items_record.rs:333-352`), so a started old-account completion with `notice:None` removes a Recorded notice inserted under the new account. (Line numbers at `1b3602e`; R18 fix round 1 has since rewritten this function — re-check at `<base>`.)

### Rulings, Part A

1. **One identity for a project root, in one type.** Introduce (or reuse) a single
   root-key type private to the Work Items host code, built only by one constructor
   that normalises a path the same way on every platform (resolve to the canonical
   existing directory; compare with the project crate's platform-neutral helper —
   `intcad_project::path::relative_within` / the same rule `tickets::roots_match` and
   `canonical_root` already use — so `\\?\` prefixes, drive-letter and name case on
   Windows, `/` vs `\`, 8.3 names and symlinks do not matter). Every map keyed by a root
   in `work_items_record.rs` (admissions, pending decisions, notices, project-open
   set), every `WriteReport.root`, every comparison of "message root", "stored
   decision root" and "shown root", and what the page is given as its root use that
   key. No `PathBuf ==` between roots from different sources remains (prove with a
   grep in the report, and extend the guard test to flag `root ==`/`!= root`
   comparisons on raw paths in the Work Items host modules, with its self-check).
   A root that no longer exists on disk still gets a stable key (decide and test:
   pending decisions and notices for a folder that was moved or deleted must not
   panic, must not attach to another project, and are not offered).
2. **A decision action names its decision.** An action id is looked up across all
   roots; it is accepted only if the decision it names belongs to the root that the
   message carries and that is shown; anything else is refused before any Git access
   to either project. Test root-B/action-A for restore, discard and keep, and an id
   collision (same action id present in A and B) acting only on the shown project's.
3. **Entry point by construction.** `WriteReport` can only be built through
   constructors that take the typed worker fact (not a `bool`); the guard test flags
   any struct-literal construction or `started`-setting outside the owner, and flags
   the owner re-exposing an admission/decision/notice field (scan the declaration
   too). `project_opened/closed` stay public but document and test that they cannot
   admit for a root that has no open design.
4. Account ordering in `write_finished`: nothing — admission, decision invalidation or
   notice replacement/removal — is done for a completion whose account epoch is older
   than the current one, except recording that completion's own terminal notice (a
   fact about the project). A started old-account completion must not remove or
   replace a notice written under the new account. Test it.

### Tests first, Part A

Through the real handlers and following frames, on real two-project fixtures: the page
sends the root in a different but equivalent spelling (symlinked path on Unix; on all
platforms a spelling that differs by the neutral helper's rules, e.g. a trailing
separator or `./` segment, and — where the test can construct it — case) → restore,
keep and discard are accepted and act on the right project; a started goal/delivery
publication whose `Git::root` spelling differs from the host's project root still
invalidates that root's decisions and earns its rescan; pending decisions and notices
keyed under one spelling are found under the other; rulings 2–4 as above. State RED vs
coverage (a compile error is not RED).

## Part B — R18: open P3s from the re-review (verbatim)

New P3 warnings: `work_items_record.rs:481-483,541-549` + `WorkItemsNotice.tsx:57` — repeated unverified results append without a cap and the page shows the oldest first (`split_first`), so two failures (main, then release) produce two cards with the sole primary on the oldest; after a later delivery, the warning and recorded card are both titled “Last change”, the recorded below. Impact: unbounded per-root state/page, newest warning not first, latest recorded looks older; remedy: cap/dedupe warnings per root/target, show newest first, and title warning vs recorded distinctly.
Evidence gaps: `goal_tests.rs:4143` does not assert restore operation/commit/reload, so it can pass on the earlier delivery notice; no test for multiple warnings/order/bound.

### Rulings, Part B

5. At most one unresolved warning per (root, target): a newer unverified result for
   the same target replaces the older one; different targets each keep theirs, with a
   small fixed bound per root (state it; when exceeded the oldest are folded into one
   line that says more unverified changes exist and points to the same check/recover
   route — never silently dropped). Newest warning first; the single primary action
   belongs to the first card. A warning card and a recorded-result card have different
   titles (new EN/ZH keys in the pending overlay; e.g. a title that says the change
   needs checking versus "Last change"). Tests: two targets, same target twice, bound,
   order, titles in EN and ZH, one primary.
6. Strengthen `a_late_restore_notice_uses_its_own_projects_item_title_and_actor` (or
   its current name) to assert the notice's operation is the restore, its commit is
   the restore's commit, and the design reloaded — so it cannot pass on the earlier
   delivery notice.

## Process and handoff

As before: bash; `CARGO_TARGET_DIR=/tmp/opencode/work-items-actions-target
CARGO_BUILD_JOBS=4`; `--manifest-path desktop/Cargo.toml --locked --offline`; one host
suite per cargo invocation. **Evidence rule that was broken last time:** every log's
first line is the SHA of a **clean, committed** tree — commit the tests first, then run
RED on that commit; commit the fix, then run green on that commit; never run a recorded
check with uncommitted changes (`test -z "$(git status --porcelain)"` before each
recorded run). After each part: all `goal_tests`, `work_items_record_tests`,
`work_items_read_tests`, project default and `--features test-support`, ui-egui
`--test locale_ids --test web_text_order --test work_items_recovery_guard`, wasm,
clippy `-p intcad-project --tests -D warnings`; for Part B also bundle `--check` and
the browser wrapper; attribution; inventory audit (`stale=0 verbatim_changed=0`);
`git diff --check <base>..HEAD`. Inventory hashes in their own last commit per part.
This is the last round allowed for R17a: if a ruling cannot be fully met, implement
the safe subset, do not weaken a test, and report precisely what remains and why.
Clean committed handoff; report the two parts separately (status, commits, one-line
test summary, concerns).
