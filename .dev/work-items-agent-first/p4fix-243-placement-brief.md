# Fix batch — Connections "Add address": show the refusal next to Add (part of #243)

ONE small, test-first UI fix. No earlier context. No subagents, no push, no CI, no GUI/e2e, no other checkouts.

## Where
Worktree `/home/hyjing/Code/intgral/.worktrees/client-243-custom-address`, branch `fix/assistant-custom-address-form`,
base `develop` `8d701baa` (clean). Read the repo `AGENTS.md` (root, `desktop/`) and
`desktop/packages/assistant-web/README.md`. Source: `desktop/packages/assistant-web/src/App.tsx`, `CustomForm` (≈2009–2090).
Rebuild `dist/` only with `M=/home/hyjing/Code/intgral/.dev/work-items-tickets-evidence/mastra; node desktop/packages/assistant-web/tools/build.mjs --write --mastra "$M"`
(check with `--check`). Run browser fixtures directly:
`WORK_ITEMS_PLAYWRIGHT=/home/hyjing/Code/intgral/.dev/work-items-actions-evidence/browser/node_modules/playwright CHROMIUM=/home/hyjing/Code/intgral/.dev/gcroots/playwright-chromium-headless-shell/chrome-headless-shell-linux64/chrome-headless-shell node desktop/packages/assistant-web/tools/work-items-browser/<check>.mjs desktop/packages/assistant-web/dist`
(3 runs each). A previous session already wrote a fixture that opens Connections › Add address; its copy and diff are
next to `/home/hyjing/Code/intgral/.dev/work-items-agent-first/evidence/p4fix-243-norepro-8d701baa.log` — reuse it.
Update `desktop/SOURCES.tsv` working hashes for listed files you change (incl. listed `dist/` outputs); run
`python3 -B tests/test_product_attribution.py` at the worktree root before returning (must pass).

## Problem (verified)
`CustomForm` renders its refusal (`missing`, e.g. "Enter a name and an http or https address.") at the very top of the
form, above Name. In the Assistant's small panel the form's top is out of view while Add is on screen: at 600×320 the
refusal is at y=−35 while Add is at y=249. On Windows a person pressed Add repeatedly and saw nothing.

## Do
1. `test:` commit — fixture at a 600×320 viewport: open Add address, leave Name empty, press Add (scrolled into view);
   assert the refusal text is inside the viewport and adjacent to the Add/Cancel row, and is announced (an element with
   `role="alert"` or `aria-live`). RED log → `/home/hyjing/Code/intgral/.dev/work-items-agent-first/evidence/p4fix-243p-red-<short sha>.log`
   (first line full SHA, last line `EXIT=<n>`; build `dist/` on that commit first).
2. `fix:` commit — render the refusal once, directly above or beside the Add/Cancel row, with `role="alert"`; no new
   strings, no other behaviour change. Do **not** change how fields store their values. Rebuild `dist/`, update SOURCES.
   GREEN: the new fixture 3× plus existing fixtures that load this page, on the committed SHA from a clean tree →
   `…/p4fix-243p-green-<short sha>.log`. Never amend a commit a log names.

## Return (≤ 8 lines)
Commits; RED/GREEN with log paths; checks; `Simpler alternatives:`.
