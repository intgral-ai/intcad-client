# Plan 3 Task 1 — say what happened and keep recovery reachable (+ one foundation restore first)

## Where

Checkout `/home/hyjing/Code/intgral/intcad-client-work-items-t2fix`, branch
`feat/work-items-agent-first-p2t3` at **`aa37afbc`** = the reviewed Plan 2 head (both
final-review seats: "ready for Plan 3"; controller re-run: project 737/746, `window_work`
67, UI suites, MCP). Plan 3 continues on this branch. Environment as before
(`CARGO_TARGET_DIR=/tmp/opencode/work-items-client-target`, `CARGO_BUILD_JOBS=4`, `t()`
helper, no native `--target`). Logs `evidence/p3-1-<phase>.log` (tested SHA first,
`EXIT=<n>` last). No push, CI, GUI, intcad-e2e, other checkouts or subagents.

## Read

`/home/hyjing/Code/intgral/.dev/work-items-agent-first/2026-12-12-agent-first-plan-3-panel.md`:
Global Constraints, Review Focus 3, "File ownership and test cycle" (browser wrapper
`b()`; Playwright from `.dev/work-items-actions-evidence/browser/node_modules`; never
hand-edit `dist/`), **Task 1**, and the two sections at the end: "Product owner decisions
2026-12-13" (S1 in-app only, S2 no legacy migration, S4 no cancel goal; S3 and S5 stay as
planned; standing instruction: simple engineering) and "Carried in from the Plan 2
whole-branch review". Panel design:
`/home/hyjing/Code/intgral/.dev/work-items-panel-design/2026-12-12-work-items-panel-design.md`
§4.9, §5, §6a "出错的位置".

## Step 0 — restore one foundation behaviour (separate test + fix commit, before Task 1)

`/home/hyjing/Code/intgral/.dev/work-items-agent-first/enablement-checklist.md`, section
"integration seat (aa37afbc)", first item: `project/src/work_items/deliver.rs:538` — the
Plan 2 close-out (one gate under the lock) changed which refusal a **non-route** delivery
reports when both the gate and the closure fail. Restore the foundation's precedence
(compare with `git show 43241f4d:desktop/crates/project/src/work_items/deliver.rs`); test
it with a non-route delivery where both fail; keep the single locked gate for the route.
Tick the item. While there, if it is a few lines: keep strict ref reads in the locked gate
(`git.rs:1242`, next item) — otherwise leave it for its own step and say so.

## Task 1

As the plan's Task 1 says (five steps, named tests `panel_save_failure_explains_and_recovers`
and browser `saveFailureOffersOneAction`, commit messages). Points that bind:
- The file's outcome and whether its version was recorded are two separate facts; say each
  truthfully. "Unchanged" only after proof; an unknown outcome says "We couldn't verify
  what changed" with Refresh / recovery. Never imply a verified rollback.
- Typed situations only (native classification; React never parses raw messages). Goal
  failures on the goal's card, project failures in the top banner. One primary action.
- No Git terms, ids, paths or raw errors outside the collapsed, copyable technical details
  (EN + ZH; overlay `assets/locales/pending/work-items-*.json`; `SOURCES.tsv`).
- Keep drafts, archived bytes and the existing recovery safety checks. Signed out: read-only.
- The foundation already has, from the real-window fix packages: scoped result notices
  (delivery / undo / restore name the designs), "busy with a confirmed change" (Save, Save
  As, Quit), goal-closure read-back → Recorded / Uncertain, "Switching designs stopped the
  confirmed change…" — reuse these states and sentences rather than adding parallel ones.

Simplicity (owner's standing instruction): where a listed item needs a second mechanism
next to an existing one or new persisted state, stop and return the simpler alternative.
Add a "Simpler alternatives:" line to your return.

## Checks

Step 0 test RED → GREEN; `t -p solidcraft --bin intcad panel_save_failure` and
`b check-record.mjs` RED → GREEN; `t -p solidcraft --bin intcad baseline_dialog_at_1024x720`;
bundle `--check`; the seven formal UI suites; `record_`, `tickets_`, `work_items_`,
`window_work`; full project crate both modes; MCP; clippy; wasm; attribution; inventory;
whole host once (the three long-known failures by name; #174/#193 separately).
`evidence/p3-1-report.md`: what each test proves; the nine situations → where shown.

Return only: status, commits, RED and GREEN one line each, test summary, simpler
alternatives, rulings needed.
