# Scoped re-review — contribution copy font warning fix

Independent reviewer, read-only: `git show` / `git diff` / `git log` only on committed content in
`/home/hyjing/Code/intgral/intcad-client` (branch `fix/work-items-copy-font-warning`, worktree
`/home/hyjing/Code/intgral/.worktrees/client-154-copy-font-warning`). Do not read uncommitted files, edit, build or
run tests. No subagents.

## What was found (earlier review of `develop`)
When the in-app Assistant opens a goal's contribution copy, the copy's design is evaluated inside the agent's
folder scope; a text feature whose font is outside it gets the engine's refusal as its warning:
`"{path}: outside the folders this agent may use ({allowed folders}); allow another folder with `--allow-path DIR`"`,
and that text was shown verbatim in normal UI (feature tooltips). Floor: no paths, folder lists, flags or raw
errors in normal UI text (EN and ZH); technical values only in collapsed/copyable details.

## Review exactly
`git diff 8b59a2695d53f7d8bd0f69e6a5eda594b3ce74a9..b6570814f3b5c51fe0be526c9655b439a06e2368`
(commits `8d775589` test, `5a3404f3` fix, `b6570814` SOURCES.tsv). Logs:
`/home/hyjing/Code/intgral/.dev/work-items-agent-first/evidence/p4fix-font-red-8d77558.log` (RED, EXIT=101) and
`…/p4fix-font-green-b657081.log` (GREEN, EXIT=0).
The implementer reports these surfaces: history row tooltip `timeline_left.rs:1580`; bottom-strip chip tooltip
`timeline.rs:1153`; folder/group tooltips `timeline_left.rs:1134`, `browser/features.rs:116`; browser feature
panel `browser/features.rs:287`; status bar `lib.rs:2925`; shortcut status `keymap.rs:998`; copyable message
`timeline.rs:615`. Known limit: `solidcraft-ui-egui` lib unit tests do not compile on `develop` (the tracked
`agent_chat/predict.rs:2050,2054` names `predict_tests.rs`/`predict_ghost_tests.rs`, which are not in the
repository since 2026-12-03), so the two changed `prefs.rs` assertions were not executed.

## Check
1. Every normal-text surface the same warning reaches now shows the plain sentence (EN + ZH) and no path,
   folder list or flag; is any surface missed (search all uses of `FeatureResult::warning` / `warning_text` /
   `tr_diagnostic` and status messages)?
2. The raw refusal is still available in copyable/technical form (not hidden from a bug report) and not shown
   in normal text.
3. The mapping matches only this refusal (no other warning silently replaced); wording fits the locale style;
   new strings in the pending overlay with both languages; `SOURCES.tsv` rows correct.
4. The test really fails without the fix (RED log) and checks the person-facing text, not an internal string.
5. No widening of the agent's folder scope, no engine change.

## Output (≤ 30 lines)
**Blocking** / **Checklist** / **Simpler**, each with commit, file:line and reason; one-line verdict.
