# Docs PR #69 — sync 6 (#266 and #273 merged)

Same rules, worktree and tooling as `/home/hyjing/Code/intgral/.dev/work-items-agent-first/doc69-sync5-brief.md` (read it
fully: repo `intgral-ai/intcad-doc`, worktree `/home/hyjing/Code/intgral/.worktrees/doc-69-work-items`, branch
`docs/work-items-implementation`, now at `041ba7c`; content commit, then the Wiki publication manifest commit per the
repo's `AGENTS.md`; docs checks into an evidence log). No push, subagents or other checkouts.

## What changed since sync 5 (verify each against Client `origin/develop` and the PR bodies first)
- **#266 is merged** into Client `develop` as `a71171ef31c092434cebf41e05e30d102b59f46e` (squash; tree identical to the
  reviewed head `e9c55f28`). Since sync 5 it gained closing rounds 4c–4g: the exact post-save stamp is carried through
  recording; one verified copy switch (a blocked switch or failed open changes nothing and the turn keeps working; a
  different design or any revocation ends the turn; no continuation for a followed copy; no stall while a turn runs or
  waits for the person); explicit preconditions move the pin; a blocked design switch inserts no tab and is never reported
  as opened, with plain words (dialog waiting / background save / tab limit) across Files, recent designs, Home samples,
  import, linked sources, reloads after delivery, autosave recovery (the autosave stays offered) and `doc.open`; outline
  framing before adoption. Read the final PR body: `gh pr view 266 --repo intgral-ai/intcad-client --json body -q .body`.
- **#273 is merged** (read its merge commit from `git log origin/develop`; it closes #274): the goal card follows the bound
  conversation's turn (running incl. a pending first turn / waiting for the person / idle → review-ready or Stopped).
- Re-pin every Client code link the doc gives for these behaviours to the new `develop` SHA (full SHA); drop "open" wording
  for #266/#273; keep #268 as merged (`2a16c393`).
- Acceptance status stays: **not yet passed in installed packages** — the R5 rehearsal package is being built from that
  `develop`; the owner's release decision (0.1.4 only after R5 passes on Linux and Windows) is unchanged.
- Open P3 issues to keep listed: #269, #272, #276, #277 (and drop #274 from the open list).

Log `/home/hyjing/Code/intgral/.dev/work-items-agent-first/evidence/doc69-sync6-checks.log` (first line the content commit SHA,
last line `EXIT=<n>`). Return ≤ 8 lines: commits, files changed, checks result, anything you could not verify,
`Simpler alternatives:`.
