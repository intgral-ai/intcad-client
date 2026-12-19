# Plan 3 Task 10 — readable, keyboard-usable panel; clear the panel checklist

## Where

Same checkout and branch, after the handover queue items 1–2
(`p3-deepseek-handover.md`). Environment and discipline as in that file. Logs
`evidence/p3-10-<phase>.log`.

## Read

Plan `2026-12-12-agent-first-plan-3-panel.md`: Global Constraints, Review Focus 6, **Task
10** (files; named browser tests `noTechnicalTextOutsideDisclosure`,
`oneVisiblePrimaryAt1024x720`, `goalJourneyByWheelTabEnter`; the host tests
`the_work_items_page_gets_its_words_in_reading_order` and
`tickets_page_strings_cover_every_key_the_page_declares_in_english_and_chinese`; five
steps). Panel design `/home/hyjing/Code/intgral/.dev/work-items-panel-design/2026-12-12-work-items-panel-design.md`
§5 (banned terms), §4.5, §4.8, §8 items 6–8. The UX audit inventory named in the plan
(`.dev/work-items-ux-audit/…`).

## What

1. The plan's Task 10 as written: scan visible text, `title` and accessible names in EN and
   ZH with hostile diagnostic fixture values across all fixtures; keyboard order, focus
   return, text (not colour) verdicts, the one primary action bottom-right at 1024×720 while
   wheel-scrolling a long review; collapsed, keyboard-reachable, **copyable** technical
   details; existing locale formatting for units and dates. User-authored text (titles,
   descriptions, quotes, design names) is project content and is excluded explicitly.
2. **Clear the "Plan 3 panel checklist"** in
   `/home/hyjing/Code/intgral/.dev/work-items-agent-first/enablement-checklist.md` (the
   section from line ~116 to the end). Every unchecked item there is yours, including the
   Task 8 re-review items (manual-requirement waiver author/reason through the pinned
   decision; one true sentence when the delivered model is absent; unpinned legacy
   closures say "unavailable"), "selected tip" / "所选提交", the editing-copy banner
   "Editing branch <name>", the non-copyable old disclosure, the failed Save As from an
   untitled design, the standalone requirement-edit fallback through the human writer, and
   the acceptance handler vs `apply_human` (one human entry, or a one-line reason in the
   report why the separate handler is equivalent — it checks activation, account and the
   current review). Tick each with the fixing commit. If an item needs a new mechanism or
   persisted state, do not build it — return it under "rulings needed" with the simpler
   alternative. Items under the earlier sections (Plan 2 / enablement) are Task 11's, not
   yours.
3. The P3s already filed for the foundation (#198: read-failure headings that state
   untrue facts; a "not saved" refusal that stays after saving) — fix them here if they are
   a few lines in the panel and name the commit; otherwise leave them.

## Checks

The named browser tests (RED against the unchanged bundle, then GREEN), all browser
fixtures EN/ZH; `t -p solidcraft-ui-egui --test web_text_order`; `t -p solidcraft --bin
intcad tickets_page_strings`; `t -p solidcraft --bin intcad tickets_work_items_words`; seven
UI suites; project both modes; MCP; clippy; wasm; bundle `--check`; attribution;
inventory; whole host once at the final commit. `evidence/p3-10-report.md`: each checklist
item → commit / test; the scan's coverage (fixtures × languages × states).

Return only: status, commits, RED and GREEN one line each, test summary, Simpler
alternatives, rulings needed.
