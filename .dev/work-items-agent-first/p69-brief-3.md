# Docs PR #69 — third status update: rehearsal-package results by platform and new issues

You have no earlier context. Do only this, then return. No subagents.

## Where
Worktree `/home/hyjing/Code/intgral/.worktrees/doc-69-work-items` (repo intgral-ai/intcad-doc), branch
`docs/work-items-implementation` = PR #69, head `6103013` (clean). Read its `AGENTS.md` and `README.md` ("Update the
publication manifest", "Local build") and follow them. English only. Commit on this branch and push **this branch only**
(`git push origin docs/work-items-implementation`); never push to `main`, merge, publish, or edit/comment on the PR.
Touch no other checkout. Product source for fact-checking (read-only): `/home/hyjing/Code/intgral/.worktrees/client-154-agent-first`
(detached at `develop` `9d647860`). Previous briefs for style:
`/home/hyjing/Code/intgral/.archive/local-layout-20261215/history/work-items-docs69/p69-brief-2.md`.

## Facts to record (state them as facts with dates; nothing here is released or UX-accepted)
- 14 December 2026: the agent-first line was merged into the client `develop` branch by PR #209 (squash `658cb7e6`).
  It is on `develop`, **not released**.
- 15 December 2026: the product owner approved **rehearsal packages** for the Work Items acceptance — built from `develop`
  `9d647860` with the release recipe and the built-in Assistant included; not signed, not published, not a release
  (a re-check of key cases on the signed release is planned for January 2027). Tracked in intgral-ai/intcad-client#204.
- Real-window results on those packages so far (fresh install, Intcad account signed out), Linux `.deb` (`intcad`
  SHA-256 `ea2ec894…536f`) and Windows 11 MSI (`intcad.exe` SHA-256 `c4b790c0…fb44`):

  | Check | Linux | Windows 11 |
  |---|---|---|
  | Tickets entry shown by default, panel not opened | Pass | Pass |
  | Built-in Assistant offered | Pass | Pass |
  | Signed out: Tickets read-only on a project, project files unchanged | Pass | Pass |
  | Turning Tickets off is kept, also after closing and starting the app | Pass | Pass |
  | Signed out, built-in Assistant connected to a model: a write request is refused, project files unchanged | Pass | Pass |
  | …and the Assistant explains the refusal in plain words | Fail: it quoted tool names and raw errors (fix in PR intgral-ai/intcad-client#244) | Fail: same (#244) |

- The built-in Assistant uses the person's own model connection (its Connections page: plan sign-ins, API keys or a
  custom OpenAI-compatible address), not the Intcad account. Work Items tools are given to it only after the person
  starts a goal in Tickets › New goal and presses Hand to the assistant; external agents keep the held route (#194).
- Fixes found by these checks, open as PRs to `develop` (not merged): intgral-ai/intcad-client#241 (a contribution copy's
  feature warning showed a file path, folder list and command-line flag), #244 (the Assistant explains refusals plainly
  and points to New goal), #245 (the custom-address refusal is shown next to Add in a short panel).
- New issues: #237 (Windows: Send clears the message without a turn when no model is connected), #238 (the
  `solidcraft-ui-egui` unit tests do not compile on `develop`), #243 (Add-address refusal out of view; the Assistant's
  footer can cover Add — P3; the first Windows failure was the test keyboard typing `;` for `:`), #205/#206/#207 if not
  already listed.
- Not done: the Assistant-driven cases A01–A07, the #145 re-checks on the packages, the blind test of panel-design §8
  items 1–8 by a non-developer, and the owner's UX verdict (INT-1549) — they wait for the owner's production sign-in and
  the three fix PRs.

## Do
1. In `docs/future/work-items.md` ("Implementation status"): update the agent-first status (now on `develop` via #209,
   not released), add the rehearsal-package table labelled by platform and build, list the open fix PRs and new issues,
   and update "Not done". Keep design / on `develop` / released explicitly separate. Check
   `docs/system/work-items-current.md`: if it says the agent-first panel is not on `develop`, correct only that sentence
   (on `develop` since 14 December 2026, not released, acceptance in progress).
2. Commit the Markdown. Regenerate the publication manifest exactly as README says and commit it separately.
3. Run `git diff HEAD --check` and the README **Local build** from the clean final commit; save the output to
   `/home/hyjing/Code/intgral/.dev/work-items-agent-first/evidence/docs69-local-build-<short sha>.log` (first line the
   commit SHA, last line `EXIT=<n>`).
4. Push the branch.

Reply in under 10 lines: commits, build EXIT, pushed head, anything you could not verify, `Simpler alternatives:`.
