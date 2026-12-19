# Docs PR #69 — sync 5 (Assistant route fixes after the R4 real-window acceptance)

You edit documentation only, in one existing worktree. You have no earlier context. No subagents, no push, no PR
changes, no other checkouts. Read the repository's `AGENTS.md` (and any docs style guide it points to) first and follow
it exactly, including how the Wiki publication manifest is regenerated after a docs change (the last commits on this
branch show the pattern: a content commit, then "Update Wiki publication manifest").

## Where
- Worktree `/home/hyjing/Code/intgral/.worktrees/doc-69-work-items`, repo `intgral-ai/intcad-doc`, branch
  `docs/work-items-implementation` at `3170ba3` (clean, in sync with origin). This is docs PR #69.
- Main file: `docs/system/work-items-current.md` (line 7 describes the hand-off and cites Client PR #256 and #252).
  Check `docs/system/agent-runtime.md` and `docs/system/testing-and-validation.md` for statements the facts below
  contradict; change only what is now wrong or missing.
- Client source of truth (read only): `/home/hyjing/Code/intgral/intcad-client` — use `git -C … fetch origin` then
  `git show origin/develop:<path>` / `git show origin/fix/work-items-ready-pin:<path>` /
  `git show origin/fix/work-items-goal-status-while-working:<path>`; PR bodies via
  `gh pr view <n> --repo intgral-ai/intcad-client --json body -q .body` (#266, #268, #273) and issues #204, #269, #272,
  #276, #277. Pin every code link to a full commit SHA, as the doc already does.

## Facts to document (verify each against the PR bodies/code before writing)
1. **Root cause found in the R4 acceptance (#204):** in installed packages the built-in Assistant's Work Items calls
   were all refused ("not available in this window") because the window built the Assistant's Work Items lease for a
   person (`set_host_agent` had no production caller); host tests staged the agent and readiness, so they passed.
   **Client PR #266** (open, merges after #268): the Assistant's calls carry the agent actor; only this package's
   built-in Assistant gets the route (custom/external agents refused; S1 external MCP still held); a person's edit is
   never recorded as the Assistant's (the turn is pinned at its start and advances only with the Assistant's own
   successful results, including its save and its own contribution-copy open); calls arriving while the window is not
   ready are refused before queueing or billing; the bound goal's key/title/id is named to the model in model-only
   context and marked in the list; only offered tools are named; the actor label is pinned at binding (≤ 64 chars).
2. **Client PR #268 (merged into develop as `2a16c393`):** one cancellable hand-off attempt (fixed 120 s) holds Send in
   every Assistant message box while a goal hand-off prepares; the box keeps its text; Stop/New chat/sign-out/failure/
   deadline end it, release the goal (Open Assistant again), and late results do nothing; a second manual press is
   busy; recording still settles Tickets. Known P3s: #269 (layout change loses a draft), #276, #277.
3. **Client PR #273 (open, merges after #266):** the goal card follows the bound conversation's turn — running
   (including a hand-off waiting for its first turn) → "The assistant is working"; waiting for the person → the chat's
   own waiting words; idle → "Ready for your review" when there is something to review, else "Stopped"; Review work stays
   reachable on card and detail. Closes #274. #272 (P3) is the one-frame single-flight refusal.
4. **Release:** the owner decided (2026-12-15) that 0.1.4 is released only after #268, #266, #273 are on develop and the
   next rehearsal package (R5) passes the real-window acceptance on Linux and Windows; the 0.1.4 release notes (#263)
   are unchanged. State that the acceptance status of the agent-first route is "not yet passed in installed packages".
Keep the doc's existing voice and structure; no Git terms in text meant for CAD users (this is a system doc for
developers, follow its existing conventions). Do not claim anything is done that the PR state does not show; mark
#266/#273 as open.

## Commit and report
Commit the content change (one commit, English, imperative), then regenerate the Wiki publication manifest exactly as
the repo's tooling says and commit that. Run the repo's docs checks if `AGENTS.md` names any, and keep their output in
`/home/hyjing/Code/intgral/.dev/work-items-agent-first/evidence/doc69-sync5-checks.log` (first line the content commit
SHA, last line `EXIT=<n>`). Return ≤ 8 lines: commits, files changed, checks result, anything you could not verify,
`Simpler alternatives:`.
