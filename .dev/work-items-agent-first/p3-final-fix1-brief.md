# Plan 3 final review — fix 1 (Integration seat; Boundary seat items will be appended)

Same checkout / branch / discipline as `p3-deepseek-handover.md` (test-first with RED on a clean
`test:` commit; logs `evidence/p3-final-fix1-*.log`, first line full SHA, last line exactly
`EXIT=<n>`, clean tree; never amend a logged commit; no push / CI / GUI / intcad-e2e / other
checkouts / subagents; `CHROMIUM=/home/hyjing/Code/intgral/.dev/gcroots/playwright-chromium-headless-shell/chrome-headless-shell-linux64/chrome-headless-shell`
for the browser fixtures). Write "Final review fix 1" in `evidence/p3-11-report.md`.

The Integration seat (head `0ab928fe`) confirmed §8.2 (same revision-pinned request on both
surfaces, partial confirmation reachable), §8.4 (stored evidence + direct Undo) and §8.5
(saved-versus-recorded + recovery). Fix, in this order:

1. **P1 — a routine refresh kills the Assistant turn (§8.1, §8.3).** The two-second inbox probe marks
   the controls unready even when nothing changed; that clears the live admission and mints a new
   one, so the rest of the turn loses its Work Items tools (`ui-egui/src/tickets/work_items_inbox.rs:271,600,635`,
   `tickets.rs:511`). The handoff test re-pins each call and misses it
   (`apps/solidcraft/src/assistant_web/goal_tests.rs:2333`). Rule: **a routine probe / re-check never
   changes readiness or the admission** — like the page rule "keep the last shown rows while
   re-checking", readiness keeps its last value during a read and changes only when a completed
   read changes the bound goal's writability / completeness, or on the real revocation events
   (close, reload / reopen generation, entry off, sign-out / account change, goal unbound). Test: one
   real turn (no per-call re-pin) spanning several routine probes keeps its tools and records.
2. **P2 — choosing an option never resumes the Assistant (§8.3 "sees work resume once").** Success posts
   "the assistant will not continue automatically" (`work_items_inbox.rs:543`); the test named
   `resumes_once` asserts no new turn (`goal_tests.rs:105`). Now that dispatch is on: after a recorded
   choice, with a bound session in this window, start **exactly one** continuation turn through the
   same mechanism the handoff / successor turn uses ("The person chose <option>. Continue."); without a
   session, the truthful Stopped text stays. The test asserts exactly one turn, and none after a refused
   or uncertain choice.
3. **P2 — acceptance conflict offers a dead-end action.** With a bound Assistant the review offers "Open
   Assistant", whose route refuses because a session is bound (`WorkItemsAcceptance.tsx:53`,
   `tickets/work_items_delegation.rs:230`). With a bound session: "Ask the assistant to bring in the main
   design's changes" starts one continuation turn (same mechanism as item 2); without one: the manual
   repair ("Bring destination changes into the goal") is the primary action.
4. **P2 — Tab / Enter cannot finish a choice or an undo (§8.8).** Enter does not select the option radio or
   tick the required undo checkbox (`WorkItemsDecisionView.tsx:64`, `WorkItemsDeliveryChangeView.tsx:178`);
   the keyboard fixture uses Space and skips both (`check-panel.mjs:591`). The blind participant is told
   to use only wheel, Tab and Enter: make Enter select / toggle on these controls (and on the acceptance
   checkboxes), and drive choice, acceptance and undo in the browser test with **Tab and Enter only**.
5. **P2 — undo and manual reviews stay in the sidebar (§8.7).** Native placement expands only comparison,
   decision and acceptance; undo, file restore and own-copy setup stay narrow (`tickets.rs:309`,
   `WorkItemsHistoryView.tsx:251`, `WorkItemsView.tsx:512`). Simpler (take it): one native
   "review open" state, set by the shared review shell for **every** review type, drives placement.
6. **P2 — the manual copy receipt shows its filesystem path (§8.6).** `WorkItemsView.tsx:1013`,
   `assets/locales/pending/work-items-contribution.json:13,31`: plain sentence with the design name; the
   path only in collapsed, copyable details. Add this receipt to the shared scanner states.

Simpler (take it): a ready goal shows **one** "Review work" entry (derived from the goal state), not the
same action in the flow and again under "Do it myself" (`WorkItemsView.tsx:645,1032`).

Reruns: the named tests, host `panel_` / `window_work` / `goal_` / `tickets_` / `work_items_`, project
both modes, strict clippy, plain app + CLI and wasm checks, MCP, UI suites, all browser fixtures ×3,
bundle `--check`, attribution, inventory, whole host once. Return: status, commits, RED / GREEN one
line each, test summary, "Simpler alternatives:", rulings needed.

## Appended — Boundary seat (head 0ab928fe)

It confirmed: zero unchecked enablement items; person-only requirement and choice guards; the
measured / exact-tree delivery gate; ticket and destination-save guards; CLI / generic / external MCP
holds; refusal diagnostics in collapsed details. It overlaps items 1 (routine scan retires the
admission while the turn keeps its pin — take its simpler rule: **one admission id per genuinely loaded
page generation; an ordinary scan is a temporary pause, never a revocation**) and 2 (decision
continuation; also fix the overlay sentence `assets/locales/pending/work-items-goal.json:31` that says it
will not continue). New:

7. **Reopen bypasses the real page lifecycle.** `tickets.rs:541` marks Tickets ready without a WebView
   handshake, even during a reload; opening Tickets from a chat request (`work_items_inbox.rs:1047,1062`)
   bypasses reactivation, so a reused page can stay unready after an explicit close. Rule: a page
   generation becomes ready only on the page's own `ready` handshake (load / reload / reopen alike); any
   way of showing Tickets again (rail, chat request) triggers the same reactivation path.
8. **Durable stages that still use an earlier authorization.** Task publication runs without the Git
   admission scope (`work_items_session/dispatch.rs:1297`) and the unchecked-out ref update follows more
   preflight with no recheck (`project/src/work_items/action.rs:994`); contribution start has no fresh
   check before its commit or worktree creation (`project/src/work_items/contribution.rs:397,438`). All of
   them run on the token-bearing `Git` through the shared boundary (recheck before each object / ref /
   worktree creation).
9. **Signed-out human writes keep going.** The delegation checks the writer once
   (`tickets/work_items_delegation.rs:198`) and `store.rs:721` then starts separate requirement and goal
   writes; the inbox confirmation / carry path is the same (`work_items_inbox.rs:1234`). Human panel writes
   also run inside the write scope, with the **signed-in account writer** as the predicate (no page / turn
   for a person's own action), so each durable step rechecks; signing out between them stops the rest
   and the panel says plainly which parts were recorded.
10. **Delivery read-back reports done too early.** `project/src/work_items/deliver.rs:718,739` returns
    Recorded on an exact receipt before checking the journal or verifying the installed checkout, and a
    failed changed-path read becomes an empty reload list. Simpler (take it): **reuse the checked-out
    acceptance read-back** (`deliver.rs:818`) for the Assistant delivery: Recorded only with ref + receipt +
    verified checkout and the journal retired; otherwise Uncertain with the existing recovery; a failed
    read is Uncertain, never an empty reload list.
11. **The successor works on the wrong design.** Contribution start opens the manifest's first design, not
    the design recorded on the goal (`contribution.rs:385,764`), and dispatch rebinds and continues on it
    (`dispatch.rs:1490`). Open and bind the goal's recorded design; if it is not in the copy, refuse plainly.

Tests for 7–11 as in the items (RED first). Reruns unchanged.
