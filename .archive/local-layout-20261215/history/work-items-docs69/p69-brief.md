# Docs PR #69 — record the merged foundation (interim status update)

## Where

Repository checkout `/home/hyjing/Code/intgral/intcad-doc-work-items` (intgral-ai/intcad-doc),
branch `docs/work-items-implementation` = PR #69, head `dd6a5f4` (clean). Read its
`AGENTS.md` and `README.md` (Update the publication manifest; Local build) first and follow
them. English only. You may commit on this branch and push **this branch only** to the PR
(`git push origin docs/work-items-implementation`); never push to `main`, never merge, never
publish. Do not touch other checkouts.

## What changed in the product since the page was written (facts to record)

- Client PR #145 (desktop foundation) merged into #101 at `294f4c5b332a54dcf4e14c6817b8d4b13d460e58`;
  #101 merged into `develop` as squash commit `4d7eeb30855fae7060aaffb9a58a0ad0c174567d` on 2026-12-14 00:31 (UTC).
  Nothing is released.
- Real-window engineering results by platform: the table in
  https://github.com/intgral-ai/intcad-client/pull/145 (section "Real-window evidence by
  platform"; final candidate `294f4c5`, Linux direct binary, Windows 11 GUI-only MSI; earlier
  builds named per row). Copy the rows faithfully — each with its build — and link that PR.
  Not run in a real window and covered by host tests: sign-out timing races, account switch
  to a second account, mass checks (T14), LFS (#171), the command-line refusal.
- What the merged foundation does (from the #145 / #101 bodies): Tickets entry shown by
  default in the right rail (panel does not open by itself; saved choice, including off, is
  kept); signed out the panel is read-only and Assistant writes are refused; generic
  Assistant / MCP writes stay held; `intcad-cli exec` refuses record writes; result notices
  after delivery / undo / one-file restore name the designs; a confirmed change holds Save /
  Save As / Quit until its result; interrupted changes are recovered or settled on open.
- Closed as completed after the merge: #172 and #93 (comments link the real-window results).
- The 12 December "Open before #145 can merge" list is resolved: #93 re-review passed; #170,
  #162, #172 and the result notice passed in real windows (table above); whole-branch review
  done. Remaining small items: #198 (read-failure headings, email format, lingering refusal,
  detached text, silent settle of an interrupted change), #200 (file mode in the held generic
  writer), #188–#191.
- Agent-first work (separate from these PRs, not merged): Plan 1 and Plan 2 complete and
  reviewed; Plan 3 (the new goal panel) tasks 1–9 implemented, under review; Tasks 10–11
  (text/keyboard sweep; opening the in-app assistant route) and Plan 4 (two-platform
  acceptance, blind test, the owner's UX verdict INT-1549) not done. Product-owner decisions
  of 13 December: only the in-app Assistant this cycle, external MCP stays held (#194); old
  goals are not migrated, shown read-only with "create a new goal" (#196); no "cancel goal"
  this cycle (#195); the option preview stays inside the review page with rotate / zoom / pan
  (3D-view version: #197); a goal is delivered only through its acceptance page; a ticket
  that belongs to a goal is never delivered by itself.

## Do

1. In `docs/future/work-items.md` "Implementation status": rewrite the opening and the
   "Open before #145 can merge" part to the merged state above; replace the 12 December
   table with the per-platform table from #145 (label the 12 December table "historical" and
   keep it short, or move it under the historical paragraph); update "Agent-first work" and
   "Not done" with the facts above; update "Known limitations" links (#198, #200, #194–#197).
   Keep design, implemented behaviour and released behaviour explicitly separate. Do not
   claim UX acceptance or release.
2. Check `docs/system/work-items-current.md` (if it describes Client `develop`): now that the
   foundation is on `develop`, make its first paragraph say so with a link to the status
   section; do not describe the agent-first panel as current.
3. Commit the Markdown; regenerate the publication manifest exactly as README says
   (`docs_sha="$(git rev-parse HEAD)"; python3 candidate/publication.py "$docs_sha" --print >
   candidate/publication-manifest.json`), review its diff, commit it separately. Run
   `git diff HEAD --check` and the README **Local build** sequence from the clean final
   commit; log tool versions, the docs SHA and each step's exit code to
   `/home/hyjing/Code/intgral/.dev/work-items-docs69/local-build-<sha>.log` (first line SHA,
   last line `EXIT=<n>`). Disclosure check of the rendered pages: no client IDs, hosts,
   account IDs, emails, credentials, local paths.
4. Push the branch; update the PR #69 body (Change / Validation / Review notes, same
   structure as now) with `gh pr edit 69 --repo intgral-ai/intcad-doc --body-file …`.

Return in under 15 lines: commits, the build log result, what the page now says in three
lines, anything you could not verify, "Simpler alternatives:".
