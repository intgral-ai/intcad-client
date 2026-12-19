# Fix: the goal card says "Ready for your review" while the Assistant is working and nothing was done

You implement ONE small test-first fix in a desktop CAD app (IntCAD: Rust/egui host + React WebView panel). You have no
earlier context. English in code, comments and commits. No push, PR, CI, GUI/e2e, VMs, other checkouts, or subagents.
Read the repository's `AGENTS.md` first.

## Where
- Worktree `/home/hyjing/Code/intgral/.worktrees/client-154-goal-status`, branch
  `fix/work-items-goal-status-while-working`, from Client `develop` `9749ed57` (clean). Only this worktree.
- The Tickets/Assistant page is `desktop/packages/assistant-web/` (read its README). Rebuild `dist/` **only** with
  `M=/home/hyjing/Code/intgral/.dev/work-items-tickets-evidence/mastra; node desktop/packages/assistant-web/tools/build.mjs --write --mastra "$M"`
  and check with `--check`. Never hand-edit `dist/`. Browser checks run with
  `WORK_ITEMS_PLAYWRIGHT=/home/hyjing/Code/intgral/.dev/work-items-actions-evidence/browser/node_modules/playwright CHROMIUM=/home/hyjing/Code/intgral/.dev/gcroots/playwright-chromium-headless-shell/chrome-headless-shell-linux64/chrome-headless-shell node desktop/packages/assistant-web/tools/work-items-browser/<check>.mjs desktop/packages/assistant-web/dist`
  (look at existing `check-*.mjs` there for the pattern; add yours next to them).
- Update `desktop/SOURCES.tsv` / `inventory.json` rows for changed listed files; the attribution test
  (`python3 desktop/tools/test_product_attribution.py` or as the README says) must pass. New visible strings, if any,
  go in `desktop/assets/locales/pending/*.json` (en + zh) — prefer existing strings.
- Rust checks, if you touch Rust: from `desktop/`, `direnv exec . build-env cargo test -p solidcraft <filter>`.

## Logs and commits
Commit the tests first (RED), then the fix (GREEN). Logs
`/home/hyjing/Code/intgral/.dev/work-items-agent-first/evidence/p4fix-goalstatus-{red,green}-<short sha>.log`: first line
the full SHA, second `--- dirty: 0` (clean tree at that commit), last line exactly `EXIT=<n>`. RED runs every new check
by name. Never amend a logged commit.

## The defect (seen in real windows on Linux and Windows, release rehearsal R4)
Fresh goal "Make this block meet both requirements" (two requirements, no ticket, no work yet). The person presses
**Open Assistant**; the Assistant's turn starts. Within ~12 s, while the chat header says "Working…", the goal card
reads **"Ready for your review"** with primary **Review work**, and "0/2 requirements met · 0/0 tasks included". That is
an untrue statement to the person (nothing is ready; the Assistant is still working). Cause found by an earlier
investigation: `desktop/packages/assistant-web/src/tickets/WorkItemsGoalFlow.tsx` ≈82–83 checks `canOpenAcceptance`
before the bound-session / working branch (≈86–90).

## Required behaviour (do not weaken anything else)
- While the goal's Assistant conversation is bound and working, the card says the existing "working" words
  (`workItemsGoalWorking`, or `workItemsHandoffBound` when the Assistant is unavailable), never "Ready for your review".
  **Review work** may stay available only as the secondary action when its acceptance page can open (existing rule).
- "Ready for your review" appears only when there is something to review and no Assistant turn is running. Find out
  from the data the page already receives (`host.ts` goal types, `canOpenAcceptance`, `goal.session`,
  `goal.assistantAvailable`, tasks/outcome) what "something to review" and "working" mean; if the page cannot tell
  whether a turn is running, use the bound session as "working" (the existing branch) and say so in your return.
- Keep every other row of the function as it is (delivered, confirm, choose, stalled, undone, returned, the recorded
  hand-off whose turn never started → Open Assistant, stopped). Read `/home/hyjing/Code/intgral/.worktrees/doc-69-work-items/docs/system/work-items-current.md`
  for the intended statuses; if it disagrees with the code, follow the doc and report the difference.

Tests first: a browser check (or the page's existing unit-test style if there is one) with goal fixtures for (a) bound
session working on a fresh goal with a confirmable gate → "working" words, not review-ready; (b) after work exists and no
turn runs → "Ready for your review" still shown; (c) the unchanged rows above keep their texts. RED, then GREEN with the
new check 3×, the existing work-items browser checks that touch the goal card, `build.mjs --check`, attribution.

## Return (≤ 10 lines)
Commits; RED/GREEN log paths with last lines; what changed (file:line); what "working" means in your fix;
`Simpler alternatives:`.
