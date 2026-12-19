# Fix batch 2 — the plain sentence for an outside-folder refusal must not say "read"

You implement ONE small follow-up fix in a Rust desktop CAD app (IntCAD, egui). No earlier context. Do only
this, then return. No subagents, no push, no CI, no GUI/e2e, no other checkouts.

## Where
Worktree `/home/hyjing/Code/intgral/.worktrees/client-154-copy-font-warning`, branch
`fix/work-items-copy-font-warning`, head `b6570814f3b5c51fe0be526c9655b439a06e2368` (clean). Read the repo's
`AGENTS.md` (root and `desktop/`). Build/test from `desktop/` with
`direnv exec . build-env cargo test -p <package> <filter>` (do not set `CARGO_TARGET_DIR`, no native
`--target`). New/changed strings EN + ZH only in `desktop/assets/locales/pending/*.json`; update
`desktop/SOURCES.tsv` working hashes for inventory-listed files you change; run
`python3 -B tests/test_product_attribution.py` at the worktree root before returning (must pass). Never
hand-edit `desktop/packages/assistant-web/dist/`.

## Background
The previous commits (`5a3404f3`, `b6570814`) map the engine's folder refusal
`"{path}: outside the folders this agent may use (…); allow another folder with `--allow-path DIR`"` to a plain
sentence (`diagnostic.outside_folders` in `desktop/assets/locales/pending/work-items-copy.json`) in
`desktop/crates/ui-egui/src/i18n.rs` (≈318–325), and keep the raw refusal in the copied message.
An independent re-review found: the same refusal also comes from **denied writes** — theme and shortcut
exports (`desktop/crates/ui-egui/src/prefs.rs` ≈2230–2232, `desktop/crates/ui-egui/src/keymap.rs` ≈795, 998) —
so a sentence that says the assistant "could not read a font" misreports those (a false statement, EN and ZH).
`prefs.rs` ≈8354–8359 even asserts the misleading wording. It also suggested a simplification: drop the
heuristic in `i18n.rs` (≈322–325) that keeps the first colon-delimited fragment — the localized sentence stands
alone and the clipboard keeps the full refusal.

## Do
1. **Test first** (`test:` commit): change/extend the tests so they require an **operation-neutral** sentence
   (it must not say read, write, font or export; e.g. EN "This needs a file outside the folders the assistant
   may use." with a natural ZH counterpart — pick wording in the locale's style) for (a) the contribution
   font case in `desktop/apps/solidcraft/src/assistant_web/work_items_contribution_tests.rs` and (b) one export
   case through an integration-level test if one exists or can be added outside `solidcraft-ui-egui`'s lib unit
   tests (those do not compile on develop — issue #238; still update the `prefs.rs`/`keymap.rs` unit-test
   assertions to the new wording). Run on that clean commit; keep the failing output (RED) in
   `/home/hyjing/Code/intgral/.dev/work-items-agent-first/evidence/p4fix-font2-red-<short sha>.log`
   (first line full SHA, last line `EXIT=<n>`).
2. **Fix** (`fix:` commit): neutral wording in both languages; remove the colon-fragment heuristic; the copied
   message still carries the raw refusal under the technical-details heading; nothing else changes.
3. Rerun the contribution tests, `window_work`, any test you added, and attribution on the committed SHA from a
   clean tree → `…/evidence/p4fix-font2-green-<short sha>.log` (first line SHA, last line `EXIT=<n>`). Never amend
   a commit a log names.

## Return (≤ 12 lines)
Commits; RED/GREEN lines with log paths; the final EN and ZH sentence; checks run; `Simpler alternatives:`.
