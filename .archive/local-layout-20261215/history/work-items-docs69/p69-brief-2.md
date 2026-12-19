# Docs PR #69 — second status update (Plan 3 complete; Plan 4 partly run)

You have no earlier context. Do only this, then return. No subagents.

## Where
Checkout `/home/hyjing/Code/intgral/intcad-doc-work-items` (intgral-ai/intcad-doc), branch
`docs/work-items-implementation` = PR #69, head `a874819` (clean). Read its `AGENTS.md` and `README.md`
("Update the publication manifest", "Local build") first and follow them. English only. Commit on this
branch and push **this branch only** (`git push origin docs/work-items-implementation`); never push to
`main`, never merge, never publish. Touch no other checkout. Product source for fact-checking (read-only):
`/home/hyjing/Code/intgral/intcad-client-work-items-t2fix`.

## Facts to record (state them as facts, with dates; nothing here is released or UX-accepted)
- Agent-first work is on the local branch `feat/work-items-agent-first-p2t3`, candidate
  `bdcdd835b614fa000da6d7f2aa2ae9b8044aa818`. It is **not merged** into `develop` and not released.
- Plans 1–3 are complete and reviewed (14 December 2026). Plan 3: all 11 tasks, each with an independent
  review; final review with two fix rounds; the enablement checklist has no unchecked item. Task 11
  opened the in-app Assistant route in code: after a person uses **New goal → Hand to the assistant**,
  the built-in agent bound to that goal gets the Work Items tools; a goal is delivered only through its
  acceptance page; external MCP and generic record writes stay held (#194).
- Checks at the candidate: project layer in both modes, clippy, plain app/CLI and wasm builds, UI suites,
  MCP, bundle and attribution checks passed; whole host suite 966 passed with 3 known unrelated failures;
  panel browser suites 30/30.
- Plan 4 (two-platform real-window acceptance), run so far on the candidate — Linux direct binary
  (SHA-256 `837cc2bd…31afa9`) and Windows 11 app-only MSI (SHA-256 `D327F4E1…286408`):

  | Check | Linux | Windows 11 |
  |---|---|---|
  | Tickets entry shown by default, panel not opened | Pass | Pass |
  | Signed out: panel read-only, project files unchanged | Pass | Pass (sample design) |
  | Signed out: Assistant write refused, project files unchanged | Blocked (no agent installed at the time) | Pass |
  | Turning the entry off is kept | Pass within the session (the test launcher clears settings on start) | Pass, including after a relaunch |
  | Goal form records the goal and its requirements as the person | Not run | Pass |
  | Assistant works a goal end to end (A01) | Blocked | Blocked |

- Why the Assistant cases are blocked: the Work Items tools are given only to the built-in agent that a
  package carries (`mastra-agent/`). The test builds above do not carry it. An external agent only gets
  the held command-line bridge (ticket writes refused, measurements refused) — by design. In the client
  repository the agent build/staging scripts are on hold (INT-1501; INT-1510 allows an offline private
  Linux x64 construction only) and the protected build on `main` produces no installable package yet.
  Product-owner decision of 14 December: acceptance must run on the releasable package, not on an
  internal-only build. Tracked in intgral-ai/intcad-client#204.
- Not done: A01–A07, the blind test of panel-design §8 items 1–8 by a non-developer, the owner's UX
  verdict (INT-1549), the batched signed-out recheck on a project with goal records.
- New small issues: #205 (goal form offers the handoff when no agent can work on goals), #206 (OpenCode
  sign-in label guessed from one file). Windows needs Git installed (#163); the app refuses truthfully
  without it ("Git is not installed. Nothing was written.").

## Do
1. In `docs/future/work-items.md` ("Implementation status"): update the "Agent-first work" and "Not done"
   parts and the known-limitations links with the facts above; add the Plan 4 table labelled by platform
   and build. Keep design / implemented on a branch / on `develop` / released explicitly separate. Do not
   describe the agent-first panel as current `develop` behaviour (check `docs/system/work-items-current.md`
   still says so correctly; change it only if it is now wrong).
2. Commit the Markdown. Regenerate the publication manifest exactly as README says
   (`docs_sha="$(git rev-parse HEAD)"; python3 candidate/publication.py "$docs_sha" --print >
   candidate/publication-manifest.json`), review its diff, commit it separately.
3. Run `git diff HEAD --check` and the README **Local build** sequence from the clean final commit; save
   the output to `/home/hyjing/Code/intgral/.dev/work-items-docs69/local-build-<short sha>.log` (first
   line the commit SHA, last line `EXIT=<n>`).
4. Push the branch. Do not edit the PR title/body, do not comment, do not merge.

Reply in under 10 lines: commits, build EXIT, pushed head, anything you could not verify, and
`Simpler alternatives:` (one line).
