# Fix batch — two dead ends on a goal whose hand-off did not start (P2)

ONE small, test-first batch (two items) in IntCAD's Tickets web panel (React/TypeScript) and its native host (Rust,
egui). No earlier context. No subagents, no push, no CI, no GUI/e2e, no other checkouts.

## Where
- Worktree `/home/hyjing/Code/intgral/.worktrees/client-154-goal-dead-ends`, branch `fix/work-items-goal-dead-ends`, base
  `develop` `af51f0dbac020d84b859613f4807af64eabcee07` (clean). Read the repo `AGENTS.md` (root, `desktop/`) and
  `desktop/packages/assistant-web/README.md`.
- Rust tests from `desktop/` with `direnv exec . build-env cargo test -p <package> <filter>` (no `CARGO_TARGET_DIR`, no
  native `--target`). Rebuild `dist/` only with
  `M=/home/hyjing/Code/intgral/.dev/work-items-tickets-evidence/mastra; node desktop/packages/assistant-web/tools/build.mjs --write --mastra "$M"`
  (check `--check`). Browser fixtures run directly:
  `WORK_ITEMS_PLAYWRIGHT=/home/hyjing/Code/intgral/.dev/work-items-actions-evidence/browser/node_modules/playwright CHROMIUM=/home/hyjing/Code/intgral/.dev/gcroots/playwright-chromium-headless-shell/chrome-headless-shell-linux64/chrome-headless-shell node desktop/packages/assistant-web/tools/work-items-browser/<check>.mjs desktop/packages/assistant-web/dist`
  (3 runs each). New strings EN + ZH only in `desktop/assets/locales/pending/work-items-*.json`; update `desktop/SOURCES.tsv`
  (and `inventory.json` via the build) for listed files you change; `python3 -B tests/test_product_attribution.py` at the
  worktree root must pass before returning.

## Facts (real windows, installed 0.1.4 from `develop` `9d647860`, 2026-12-15)
A person used Tickets › New goal → Hand to the assistant. The goal and its two requirements were recorded, but the
Assistant's first turn did not start ("The goal could not be opened for the assistant. Retry from Tickets."). Then:
1. **No way to hand it over again.** The goal (0 tasks, 2 requirements "Not checked", no live session) offers only
   **Review work**, never **Open Assistant**. `describeGoal` in
   `desktop/packages/assistant-web/src/tickets/WorkItemsGoalFlow.tsx` (≈32–75) checks `acceptanceReady` (true here: the
   gate allows pending/unchecked requirements, `work_items_inbox.rs` ≈875–878) **before** the no-session branch that
   returns `openAssistant` (≈55–69). `onHandBack` (WorkItemsView.tsx ≈530) needs `flowGoal.session`. Dead end.
2. **Review work does nothing.** From the goal card, kind `review` falls to the generic `open(goal.goal)`
   (WorkItemsGoalFlow.tsx ≈117–129) which `post`s (WorkItemsView.tsx ≈133) instead of `ask`ing; the native refusal
   ("the Work Items selection is no longer current", `tickets.rs` ≈4125–4153) is only logged
   (`assistant web view: tickets view refused: …`). On the goal page `openAcceptance` (WorkItemsView.tsx ≈618–628)
   returns silently, or the button is disabled via `acceptanceBlocked` (≈623, 657) without a reason.

## Do (smallest changes; keep "one primary action per card")
1. `test:` commit(s) — browser fixture(s) (extend an existing one, e.g. `check-panel.mjs`/`check-acceptance-review.mjs`,
   or add one) that: (a) for a goal with a design, no session, `acceptanceReady: true`, unchecked requirements and no
   outcome, the goal card's **primary** action is **Open Assistant** (and pressing it posts/asks
   `ticket_work_items_resume_goal`), with Review work still reachable as a secondary action; (b) pressing Review work /
   opening the goal when the host refuses shows a plain, visible message (no raw text), and a disabled acceptance entry
   shows its reason as text. Plus a native test if you change native handling. RED log →
   `/home/hyjing/Code/intgral/.dev/work-items-agent-first/evidence/p4fix-deadends-red-<short sha>.log` (first line full
   SHA, last line `EXIT=<n>`; build `dist/` on that commit first).
2. `fix:` commit — `describeGoal`: when `!goal.session && goal.designPath` and the goal is not delivered/closed and has no
   pending person request, return `openAssistant` as the primary even if `acceptanceReady` (Review work as secondary).
   Make the card's open/review actions use the request/reply path (`ask`) so a refusal is shown in plain words (reuse
   existing strings where they fit; new ones EN+ZH in pending), and give the blocked acceptance entry a visible reason.
   Do not change the gate, the acceptance rules, or who may deliver. Rebuild `dist/`, update SOURCES. GREEN on the
   committed SHA from a clean tree → `…/p4fix-deadends-green-<short sha>.log`. Never amend a commit a log names.

## Floor
No Git terms, ids, paths or raw errors in normal text (EN + ZH); the Assistant never chooses for the person; a goal is
delivered only through its acceptance page.

## Return (≤ 12 lines)
Commits; RED/GREEN with log paths; what changed; checks run; `Simpler alternatives:`.
