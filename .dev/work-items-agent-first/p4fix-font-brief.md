# Fix batch — no raw refusal text in a contribution copy's feature tooltip (Blocking, floor)

You implement ONE small fix in a Rust desktop CAD app (IntCAD, egui UI). You have no earlier context.
Do only this, then return. No subagents, no push, no CI, no GUI/e2e, no other checkouts.

## Where
- Worktree `/home/hyjing/Code/intgral/.worktrees/client-154-copy-font-warning`, branch
  `fix/work-items-copy-font-warning`, based on `develop` `8b59a2695d53f7d8bd0f69e6a5eda594b3ce74a9` (clean).
  Read the repository's `AGENTS.md` (root and `desktop/`) first and follow it.
- Build/test from the Cargo workspace `desktop/` with the local wrapper (it gives this worktree its own
  target under `/home/hyjing/Code/intgral/.cache/targets/`; do **not** set `CARGO_TARGET_DIR`, do not pass a
  native `--target`): `cd desktop && direnv exec . build-env cargo test -p <package> <filter>` (and
  `build-env cargo check -p …`). Add `--locked --offline` if the repo's AGENTS.md asks for it. Keep test
  runs scoped to the packages you touch.
- New user-facing text: English and Chinese, only in `desktop/assets/locales/pending/*.json` (pick the
  pending file that fits; follow the existing id style), and update `desktop/SOURCES.tsv` working hashes
  for any inventory-listed file you change. Never hand-edit `desktop/packages/assistant-web/dist/`.
  Before returning run `python3 -B tests/test_product_attribution.py` at the worktree root; it must pass.

## The problem (from an independent review; controller-confirmed)
When the in-app Assistant starts a goal's contribution copy, the app evaluates the copy's design inside the
agent's folder scope (`desktop/crates/ui-egui/src/work_items_session/dispatch.rs`, `contribution_session`,
around lines 1405–1425: `vfs::scoped(scope, || Session::opened_at(doc, None, Some(&path)))`). If the design
has a text feature whose font file is outside those folders, the engine's refusal becomes the feature's
warning. Its text (engine `crates/io/src/vfs.rs:293`, a dependency) is:
`"{path}: outside the folders this agent may use ({allowed folders}); allow another folder with `--allow-path DIR`"`.
The person then sees it verbatim in the normal hover tooltip of the history/timeline row
(`desktop/crates/ui-egui/src/timeline_left.rs` ≈1578–1640 → `crate::timeline::feature_status_text` /
`status_text` in `desktop/crates/ui-egui/src/timeline.rs` ≈409–440, which passes warnings through
`crate::i18n::tr_diagnostic`). A design with engraved text using a normal system font is enough to reach it.
The existing test `desktop/apps/solidcraft/src/assistant_web/work_items_contribution_tests.rs` (≈295–321,
the font-outside fixture) already produces this warning — reuse its setup.

**Product floor:** no file paths, folder lists, command-line flags or raw errors in normal UI text (EN and ZH);
technical values only in collapsed, copyable details (copying the status message counts as copyable).

## What to do
1. **Find every normal-text surface** where this feature warning reaches the person (tooltip; any status
   line, feature panel or message the same warning feeds). List them in your reply with file:line.
2. **Test first** (one `test:` commit): a test that opens the contribution copy with the font-outside fixture
   and asserts that the person-facing tooltip/status text for that feature contains a plain-language
   sentence (e.g. EN "The assistant could not read a font this text uses." — choose wording that fits the
   existing locale style; ZH counterpart) and contains **no** path separator from the fixture paths, no
   "--allow-path", and no list of folders — while the copied/technical message still contains the original
   refusal (so nothing is hidden from a bug report). Run it on that clean commit and keep the failing output
   (RED) in `/home/hyjing/Code/intgral/.dev/work-items-agent-first/evidence/p4fix-font-red-<short sha>.log`
   (first line the full SHA, last line `EXIT=<n>`).
3. **Fix** (one `fix:` commit) with the smallest change that reuses the existing diagnostic translation
   (`tr_diagnostic` or the diagnostic mapping it uses) so this refusal is shown as the plain sentence in
   normal text and kept verbatim only in the copied/technical form. Do not widen the agent's folder scope
   and do not change the engine dependency.
4. Rerun the new test and the neighbouring suites you touched (the contribution tests, `ui-egui` timeline and
   locale-id tests, and any test that asserts this message — e.g. `keymap.rs`, `prefs.rs`, `control.rs`,
   `tests/window_work.rs` mention it) on the committed SHA from a clean tree; log GREEN to
   `…/evidence/p4fix-font-green-<short sha>.log` (first line SHA, last line `EXIT=<n>`). Never amend a commit
   a log names.

## Return (≤ 15 lines)
Commits; RED and GREEN in one line each with log paths; the surfaces list; checks run and results;
`Simpler alternatives:` (e.g. whether reading the design's own fonts read-only would be simpler and why you
did or did not do it — do not implement it); anything you could not do.
