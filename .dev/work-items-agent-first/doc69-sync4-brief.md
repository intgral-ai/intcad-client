# Docs PR #69 — prepare sync 4 (local commit only, do NOT push)

You prepare documentation edits in the IntCAD docs repository. No earlier context. No subagents. Do not push, do not open
or comment on PRs, do not touch other checkouts.

## Where
- Worktree `/home/hyjing/Code/intgral/.worktrees/doc-69-work-items` (repo `intgral-ai/intcad-doc`, branch
  `docs/work-items-implementation`, head `8124fd5`, clean, PR #69). Read its root `AGENTS.md` first and follow its writing,
  build and manifest rules exactly (the last sync ran the repo's local build with EXIT=0 and updated
  `candidate/publication-manifest.json` with the repo's own tool — do the same if the rules require it).
- Files in scope: `docs/system/work-items-current.md` (what `develop` implements) and `docs/future/work-items.md`.

## What changed in the client (three PRs, NOT yet merged — the owner decides)
Read their descriptions:
- `gh pr view 252 -R intgral-ai/intcad-client` — a goal whose hand-off never started offers **Open Assistant** again (Review
  work secondary, only when acceptance can open); a goal recorded by the hand-off opens from Goal Home; refusals shown in
  plain words.
- `gh pr view 254 -R intgral-ai/intcad-client` — Linux: no grey area left over the app after a web view closes (#207).
- The P1 PR (not opened yet) — its description draft:
  `/tmp/claude-1000/-home-hyjing-Code-intgral/45fdb511-b670-4164-8b8e-b7c03a794165/scratchpad/pr-agent-tools.md`: the
  built-in Assistant gets the Work Items tools on its packaged lane; the hand-off uses a session that has them (fresh session
  when needed), waits up to 60 s, holds typed messages while it waits, releases the goal if it stops before the first turn;
  calls are judged on the design revision the agent worked on; plain titles.

## Do
1. Find every statement in the two docs that these changes make wrong or incomplete (hand-off flow and what the person sees
   when it does not start; the Assistant's tools; waiting; refusals; Linux note if any). Prefer small edits to existing
   sentences; keep the docs' tone and the rule that user-facing descriptions avoid Git terms.
2. Because the PRs are not merged, write the edits so they are true **after** they merge, and list in your return which
   sentence depends on which PR. Commit locally with a clear message (one commit, plus the manifest commit if the repo's
   rules make it separate). Run the repo's local build/check and record its exit status.
3. Do not push.

## Return (≤ 12 lines)
Commit SHA(s); files and sections changed; sentence→PR dependency list; build command + exit status; anything you were
unsure about.
