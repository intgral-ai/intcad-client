# Assistant Work Items route — batch 4e (closing fix: blocked switch on the remaining paths)

Same rules as the earlier ready-pin briefs (latest `p4fix-ready-pin-fix4d-brief.md`): worktree
`/home/hyjing/Code/intgral/.worktrees/client-154-ready-pin`, branch `fix/work-items-ready-pin`, head `0cdb7b74` (clean,
pushed as PR #266 — add commits, never amend or rebase). Logs
`/home/hyjing/Code/intgral/.dev/work-items-agent-first/evidence/p4fix-readypin4e-{red,green}-<short sha>.log`: first line the
full SHA, second `--- dirty: 0`, each sub-step `--- <name> EXIT=<n>`, last line exactly `EXIT=<n>`; RED runs every new
test by name on a clean commit. GREEN contains: the new tests, `goal_tests`, `work_items_record_tests`, `window_work`,
every `desktop/packages/assistant-web/tools/work-items-browser/check-*.mjs` once,
`build.mjs --check --mastra /home/hyjing/Code/intgral/.dev/work-items-tickets-evidence/mastra`, the wasm check,
attribution. Rust from `desktop/`: `direnv exec . build-env cargo test -p solidcraft <filter>`. No push, CI, GUI, VMs,
other checkouts or subagents. This is a closing fix: do exactly these three items.

Floors: never report a design as opened, or act on the previously active design, when the switch was refused; plain,
localized words in normal UI text (no raw English-only or technical strings); no dead end — the words must say what
the person can do.

## Scoped L3 re-check 3 of 0cdb7b74 — Request changes
1. **Synchronous open swallows the refusal.** `documents.rs:739–749` (`prepare_open`), `lib.rs:2949–2955` (`doc.open`),
   `file_load.rs:334–338,361`: when the switch is refused, `doc.open` still runs and answers success against the
   previous design; the non-staged (WASM) loader answers success unconditionally. → Propagate the `Result` through
   synchronous preparation/open: a refused switch makes `doc.open` (control channel, agent tools) answer an error with the
   localized refusal words and do nothing to any design; the WASM loader answers the refusal instead of success.
2. **Import still returns raw English.** `documents.rs:664–665`: the import busy precheck returns an English string. → Use
   the same `Refusal` words.
3. **Misleading busy words.** `file_picker.rs:33–35`, `open_elsewhere.rs:123–125`, `work-items-window-action.json:21`:
   "Wait for the current project action to finish." is wrong when a **file dialog or a disk-change prompt is waiting
   for the person** — waiting will not end it. → Distinguish the two causes: a dialog/prompt that needs the person →
   words that say so (e.g. "Finish or close the open dialog first, then try again."; reuse an existing string if one
   says this, else add one key in `assets/locales/pending/document-tabs.json` en+zh and `SOURCES.tsv`); a background
   save/load → the existing busy words. Make `Refusal` carry which one.
Tests first: (a) `doc.open` through the control channel while the switch is refused → error with the localized words,
the active design and its revision unchanged, no new tab; (b) import while a file dialog is open → the dialog words, no
English-only string; (c) a refusal caused by a disk-change prompt → the dialog words; a refusal caused by a background
save → the busy words; (d) the wasm check compiles the loader change (a native unit test of the shared refusal mapping is
enough if the WASM loader cannot run in tests — say so).

## Return (≤ 10 lines)
Commits; RED/GREEN log paths with last lines; what changed (file:line); phrase keys; `Simpler alternatives:`.
