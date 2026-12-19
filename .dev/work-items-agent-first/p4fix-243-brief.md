# Fix batch — Assistant Connections: "Add address" form loses typed values (#243)

You implement ONE small, test-first fix in the Assistant's web panel (React + TypeScript, built into a bundle
the desktop app loads). No earlier context. Do only this, then return. No subagents, no push, no CI, no GUI/e2e,
no other checkouts.

## Where
- Worktree `/home/hyjing/Code/intgral/.worktrees/client-243-custom-address`, branch
  `fix/assistant-custom-address-form`, based on `develop` `8d701baa23adb15c493980ba419121341726355a` (clean). Read the
  repo's `AGENTS.md` (root and `desktop/`) and `desktop/packages/assistant-web/README.md` first.
- Web source: `desktop/packages/assistant-web/src/App.tsx` — `plainAddress` (≈1992), `CustomForm` (≈2009–2090), used
  at ≈2383. Never hand-edit `desktop/packages/assistant-web/dist/`: rebuild it with
  `M=/home/hyjing/Code/intgral/.dev/work-items-tickets-evidence/mastra; node desktop/packages/assistant-web/tools/build.mjs --write --mastra "$M"`
  and verify with `--check` (run from the worktree root; read `tools/build.mjs` for its exact arguments).
- Browser fixtures: `desktop/packages/assistant-web/tools/work-items-browser/` (`fixture.mjs` serves `dist/` and drives
  it with Playwright + headless Chromium; see the existing `check-*.mjs`). `run-browser.sh` derives a wrong
  Playwright path for worktrees under `.worktrees/`, so run fixtures directly:
  `WORK_ITEMS_PLAYWRIGHT=/home/hyjing/Code/intgral/.dev/work-items-actions-evidence/browser/node_modules/playwright CHROMIUM=/home/hyjing/Code/intgral/.dev/gcroots/playwright-chromium-headless-shell/chrome-headless-shell-linux64/chrome-headless-shell node desktop/packages/assistant-web/tools/work-items-browser/<check>.mjs desktop/packages/assistant-web/dist`
  (run each new/changed fixture 3 times). If the fixture helper only knows Work Items strings, extend it minimally or
  add a sibling helper for the Connections page.
- New user-facing strings (if any): EN + ZH in `desktop/assets/locales/pending/*.json`; update `desktop/SOURCES.tsv`
  working hashes for inventory-listed files you change (including `dist/` outputs the inventory lists). Before returning
  run `python3 -B tests/test_product_attribution.py` at the worktree root (must pass).

## The bug (real window, Windows 11, installed 0.1.4 from develop `9d647860`)
In the built-in Assistant's **Connections › Custom addresses › Add address**, Name, Address, API key and Models were
filled (also with harmless values: `Probe`, `https://example.com/v1`, `dummy`, `m1`) and **Add** pressed. The fields
visibly held the text, yet the form's own check answered "Enter a name and an http or https address."
(`connCustomNeedBoth`, i.e. `!name || plainAddress(url) === 'not'`). That message is rendered at the very top of the form,
above Name — scrolled out of view in the Assistant's small panel while Add is on screen — so the person saw nothing
happen. Input arrived as fast synthetic key events (VNC → QEMU keyboard). On Linux the same values worked.
Suspected cause: every field's `onChange` does `setDraft({ ...draft, <field>: event.target.value })` with the `draft` of
the render that created the handler; fast events across fields (or a re-render racing them) can write a stale `draft`
back and blank fields typed earlier, while the DOM still shows the text.

## Do
1. **Test first** (`test:` commit): a browser fixture that opens Connections › Add address and fills the four fields
   the way fast input does — e.g. Playwright `keyboard.type` with `delay: 0` and **no awaited re-render between
   fields** (focus next field with `Tab` inside the same burst), or `dispatchEvent` of `input` events in one task —
   then presses Add and asserts that the host receives a `conn_custom` message with the typed name/url/models (capture
   the posted message the way existing fixtures observe host posts). It must fail on the current code. Also assert
   that when the check refuses (e.g. an empty Name), the refusal text is visible **next to the Add button** (in the
   viewport after scrolling Add into view at a small panel height, e.g. 600×400). Record RED to
   `/home/hyjing/Code/intgral/.dev/work-items-agent-first/evidence/p4fix-243-red-<short sha>.log` (first line full SHA,
   last line `EXIT=<n>`; build the bundle on that commit first so the fixture runs the committed code).
   If the fast-input reproduction does **not** fail on the current code, stop and report exactly what you tried —
   do not guess a fix.
2. **Fix** (`fix:` commit): functional updates `setDraft(previous => ({ ...previous, <field>: value }))` for all four
   fields; render the refusal message next to the Add/Cancel row (keep one copy; plain text; same strings) and make it
   announced (e.g. `role="alert"`) so it is noticed; nothing else changes. Rebuild `dist/` with the build tool; update
   SOURCES rows. GREEN: rerun the fixture 3× and the existing assistant-web fixtures that touch this file on the
   committed SHA from a clean tree → `…/evidence/p4fix-243-green-<short sha>.log`. Never amend a commit a log names.

## Return (≤ 12 lines)
Commits; RED/GREEN lines with log paths; how the fixture reproduces the fast input; what you changed; checks run;
`Simpler alternatives:`.
