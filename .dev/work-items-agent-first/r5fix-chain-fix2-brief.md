# PR #288 — batch 2 after the task + L3 review (same worktree/branch)

Same rules as `/home/hyjing/Code/intgral/.dev/work-items-agent-first/r5fix-chain-brief.md` (worktree
`/home/hyjing/Code/intgral/.worktrees/client-154-assistant-chain`, branch `fix/work-items-assistant-measured-chain`, head
`360623ab`, **pushed as PR #288 — add commits, never amend**). Logs `…/evidence/r5fix-chain2-{red,green}-<short sha>.log`
(first line SHA, `--- dirty: 0`, sub-steps `--- <name> EXIT=<n>` or `SKIPPED`, last line `EXIT=<n>`; RED runs every new
test by name on a clean commit). GREEN: new tests, `goal_tests`, `work_items_record_tests`, `window_work`, every
`desktop/packages/assistant-web/tools/work-items-browser/check-*.mjs` once plus any Assistant-page check you add (3×),
`build.mjs --check --mastra /home/hyjing/Code/intgral/.dev/work-items-tickets-evidence/mastra`, wasm check, attribution,
`git diff --check origin/develop...HEAD`. The Assistant page is `desktop/packages/assistant-web/` (read its README);
rebuild `dist/` **only** with `node desktop/packages/assistant-web/tools/build.mjs --write --mastra <that mastra dir>`;
browser checks run with `WORK_ITEMS_PLAYWRIGHT=/home/hyjing/Code/intgral/.dev/work-items-actions-evidence/browser/node_modules/playwright CHROMIUM=/home/hyjing/Code/intgral/.dev/gcroots/playwright-chromium-headless-shell/chrome-headless-shell-linux64/chrome-headless-shell node <check>.mjs desktop/packages/assistant-web/dist`.

## Review of 360623ab — Request changes (fix all six)
**Task**
1. **Wrong tool names.** `tickets.rs:2282` names bare `work_item_*`; the packaged runtime prefixes every model-facing
   tool with `intcad-app_` (`mastra-runtime/agent/cad.mjs:61–68`); bare names are host callbacks only. → Use the exact
   model-facing spellings, **derived from the offered catalog** (do not hard-code a second list: build the text from the
   same names the session is offered, or assert in a test that every tool the text names is in the packaged
   `session/new` tool list under that spelling).
2. **Incomplete integration.** `dispatch.rs:1467–1495` needs two integration/publish cycles — copy → ticket (with
   `{"item": <ticket>}`), ticket → goal — and then the goal review call with `{}`; `goal_tests.rs:1690–1697` shows the
   working order. → Describe exactly that order with the arguments each call needs, as the test does.
3. **False promise.** `dispatch.rs:1706,1851–1857`: the gate result projected to the Assistant has the verdict and open
   decisions per requirement, **not** measured values. → Say what it really returns (pass / not yet per requirement,
   measured by the app) and tell the model to compute expected sizes from the parameters it set. Do not change the
   projection in this batch.
**L3**
4. **Scratch containment.** `gate.rs:285–331` now drops root/namespace distinctions and treats `\` as a separator on
   Unix: relative `tmp/solidcraft-mcp-x/a.png` matches absolute `/tmp/solidcraft-mcp-x`; UNC and local rooted paths can
   collapse. → Keep native `std::path` semantics as before (absolute roots, components, `ParentDir` refusal) and
   normalise **only** the equivalent Windows absolute forms (`\\?\C:\…` ⇄ `C:\…`, `\\?\UNC\server\share` ⇄
   `\\server\share`), case-insensitively on Windows only. A relative path, a drive-relative path (`C:foo`), a different
   root/namespace, a sibling folder whose name merely starts with the root's name, or any `..` never matches.
5. **Permission identity.** `mod.rs:3194–3208,3224–3235,3164–3170`: servers whose name merely contains
   `intcad`/`solidcraft` are labelled as Intcad's, and the lossy display title is used as the key for remembered grants,
   so distinct tools can share an authorization. → Decide "Intcad-owned" only with the existing exact rule
   (`acp::bridge_tool`), use the plain title for **display only**, and keep remembered grants keyed by the raw, exact
   tool identity as before this PR.
6. **Details not rendered in the WebView.** `web.rs:373–374` sends `details`, but `assistant-web/src/host.ts:113` and
   `App.tsx:266–329,654–659,2921–2931` never show them, so in the installed app (WebView composer) the person cannot see
   the destination before approving. → Render the details in the approval card's existing expandable/technical area
   (collapsed by default, copyable), type it in `host.ts`, rebuild `dist/` with the tool.
Tests first: (1) every tool named in the model-only text is in the packaged `session/new` tool list with that exact
spelling; (2) the text's sequence equals the working order (assert against the same calls `goal_tests.rs:1690–1697`
makes; ideally drive the packaged lane through ticket → copy → parameter edit → save → both integration cycles → gate and
assert a pass verdict comes back — with live readiness, no `test_ready`, if the harness allows; say if not); (3) the text
does not promise measured values; (4) table test for scratch containment incl. every case listed in item 4, on Unix and
with Windows-style strings; (5) a non-Intcad server named like `my-intcad-tools` is not labelled Intcad's, and two
different tools with the same display title do not share a remembered grant; (6) a browser check: an approval item with
`details` renders them in the collapsed technical area and the visible sentence has no path.

## Return (≤ 12 lines)
Commits; RED/GREEN log paths with last lines; what changed (file:line); the final model-only text; `Simpler alternatives:`.
