# Final branch review brief — Work Items fix PRs into `develop` (read-only, integration and delivery only)

You do the **final broad review** of one whole PR branch before it is queued into Client `develop`. Earlier task reviews,
scoped re-reviews and controller checks already covered each round; do **not** redo them. Judge integration and
delivery: does the whole branch, as one change on top of current `origin/develop`, do what its PR says, keep the floors,
fit with the two sibling PRs, and is its evidence honest? Read-only: `git -C /home/hyjing/Code/intgral/intcad-client`
(`fetch` is allowed; `show`, `diff`, `log`, `merge-tree`), `gh pr view <n> --repo intgral-ai/intcad-client` (body,
comments, checks). No edits, builds, pushes, comments on GitHub, subagents, VMs or GUI.

## Product and floors
IntCAD desktop CAD app (Rust/egui host + React WebView Assistant/Tickets panel). Non-Git CAD users hand a goal to the
in-app Assistant (**Tickets › New goal → Hand to the assistant / Open Assistant**) and only confirm requirements, decide
and accept. Floors: the Assistant never weakens/removes requirements or chooses for the person; no close/deliver without
app-measured passes; generic write hold and external MCP hold stay (S1: only the in-app built-in Assistant acts this
cycle); signed out nothing is written; a person's edit is never recorded as the Assistant's; no Git terms, ids, paths
or raw errors in normal UI text; never claim "done"/"no change" without verification. Severity: Blocking only for a
broken floor, data loss/hiding, an untrue statement, or a dead end, reachable without Git tools or millisecond races.

## The three sibling PRs (all found by the real-window acceptance of rehearsal R4, #204)
- **#268** `fix/work-items-handoff-hold` — one cancellable hand-off attempt holds every composer's Send while a goal
  hand-off prepares. Ledger of its rounds: `/home/hyjing/Code/intgral/.dev/work-items-actions-evidence/review-followups.md`
  (search "Hold"); briefs `p4fix-handoff-hold*-brief.md`, `p4fix-hold-rereview-brief.md`.
- **#266** `fix/work-items-ready-pin` — the Assistant's Work Items calls get the agent actor (root cause: no production
  caller of `set_host_agent`), built-in Assistant only, person's edits never recorded as the Assistant's, the bound goal
  named to the model. Briefs `p4fix-ready-pin*-brief.md`, root cause `evidence/p4fix-readypin2-rootcause.md`.
- **#273** `fix/work-items-goal-status-while-working` — the goal card follows the bound conversation's turn
  (running / waiting for the person / idle). Briefs `p4fix-goal-status*-brief.md`.
All briefs and logs are under `/home/hyjing/Code/intgral/.dev/work-items-agent-first/` (logs in `evidence/`: first line
SHA, `--- dirty: 0`, last line `EXIT=<n>`). Known: the three conflict only in generated files (`dist/assistant.js`,
`inventory.json`, `SOURCES.tsv`); merge order #268 → #266 → #273, each later branch merges `develop` and regenerates
those files with the build tool. Known issues filed: #269, #272, #274 (closed by #273).

## Check for the PR you are given
1. The whole diff `origin/develop...origin/<branch>` matches the PR body (no unexplained changes, no leftovers, no
   debug/test-only paths reachable in production, no hand-edited `dist/`).
2. Floors above hold across the branch as a whole (not just the last round).
3. Integration with the two siblings: any **semantic** clash beyond the generated files (e.g. a state one PR removes or
   renames that another reads; two PRs changing the same hand-off lifecycle differently).
4. Evidence: the PR body's verification table matches the logs; every round has RED then GREEN on clean commits.
5. User-visible strings: plain, both languages, in pending overlays with `SOURCES.tsv` rows.

## Output (≤ 25 lines): **Blocking** / **Checklist** / **Simpler** with file:line and one-line reasons, then
`Verdict: Approve` or `Verdict: Request changes`.

---
## Scoped re-review of the #266 final review (`b7333952..e9c55f28`)
Your final review of #266 at `b7333952` requested changes (copy follow scheduled a continuation that stalled → card
Stopped over a live turn; blank-tab replacement bypassed the refusal; refused recovery dropped its autosave entry and
used non-localized words; PR text on a blocked copy switch; whitespace; duplicate attribute; Simpler: outline framing
before adoption). Fixes: 4f `fc2202c9`→`0356f130` (Codex: outline framing before adopt, restored on refusal), 4g
`e0b93cf3`→`4b4b41f0`+`e9c55f28` (brief `p4fix-ready-pin-fix4g-brief.md`; `e9c55f28` builds the recovery fixture on disk
instead of through the autosave writer and stops the live turn in `panel_decision_returns_to_goal_and_resumes_once` so its
stall check matches the new rule). Logs `evidence/p4fix-readypin4f-*`, `evidence/p4fix-readypin4g-*` (GREEN: goal_tests 346,
record 182, window_work 73, browser checks, build, wasm, attribution, `git diff --check`). The controller corrected the
PR body (blocked copy switch: nothing switches, the turn keeps working).
Check only that your items are closed, nothing new is introduced by 4f/4g (esp. a continuation that is now never
scheduled when it is needed, or never stalls when nothing runs), and the PR body matches the code. ≤ 20 lines, then
`Verdict:`.
