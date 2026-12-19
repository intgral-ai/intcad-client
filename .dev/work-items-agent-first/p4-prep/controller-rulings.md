# Controller rulings on the Plan 4 prep questions (2026-12-14)

1. **Dispatch in the candidate.** Plan 4 starts only on the reviewed Plan 3 head, which
   includes Task 11 (in-app Assistant route open, external MCP held — owner decision S1).
   Assistant-dependent cases run live; if Task 11 is not in the candidate, they are
   `BLOCKED`, never replaced by seeded results.
2. **Seeded snapshots.** Items 2–4 need prepared states (plan Task 3: "independent
   snapshots"). Make them with the real app on the same verified build — the in-app
   Assistant through the window route for agent-made records, the window for human actions
   — in the engineering VM before the blind run; then copy the project (no Git command in
   the copy; Windows copies made without line-ending conversion). Never hand-write records
   or use the held `work_item.*` commands. Record in `fixtures.tsv` how each snapshot was
   made and its hashes. Each item is entered from the open design.
3. **Item 5 pass criterion.** The window must convey both facts — the file is saved, its
   version is not recorded yet — and offer the in-window remedy. A message that only says
   another program is using the project does not meet §8.5; record that as a finding, not
   a setup failure.
4. **B5 and the watcher.** B5 uses the normal Save of `Box.sc` (toolbar or Ctrl+S), not Save
   As. A hidden, pre-armed guest watcher / scheduled task that releases the lock by itself
   is allowed (owner decision 2026-12-12: armed in the disposable fixture before the run,
   releases on its own, no hook in the packaged product). Rehearse it in the engineering
   VM first; if it warns before Save or does not release by itself, item 5 is `BLOCKED`
   for an owner decision (no second fault mechanism).

# Rulings on the template drafter's findings (2026-12-14)

5. **Tickets default.** The owner's 2026-12-12 decision (controller note at the end of Plan 4)
   supersedes line 23 and Task 4's recommendation: acceptance checks *shown by default, panel not
   opened by itself, saved choice (incl. off) kept, signed-out read-only*. A later default change
   is a separate owner decision.
6. **MCP route.** Owner decision S1: the external MCP stays held — A01–A07 run through the in-app
   Assistant only; the MCP rows record the refusal (files and refs unchanged), not BLOCKED. The
   harness wrapper `intcad-e2e-mcp` is the test-control channel, not the product's MCP route.
7. **`accept`.** The controller runs `build` / `run` / `accept` with the explicit `--task
   p4-lnx-eng` / `p4-win-eng` in Task 1 and gives the runner the report path; runners only
   interact (as the template says). Never the implicit default task.
8. **A06 sub-cases without a window recipe.** A06(c) disk failure: `NOT_RUN` in a real window
   ("covered by host tests"). A06(d) uncertain worker outcome: produce it by force-closing the
   app right after the recording's journal appears (as the 294f4c5 stuck-project check did);
   the window must not claim success or "nothing changed" before its read-back.
9. **Owners.** `candidate.tsv`: the controller (Task 1). `fixtures.tsv`: the engineering runner
   who makes each snapshot, checked by the controller before the blind run.
10. **Two homes for evidence.** Raw captures and harness reports stay in the harness RUNDIR;
    durable summaries go to `evidence/p4/<full sha>/<run id>/` and reference RUNDIR by run id.
11. **§8 item 6 in engineering** = the EN/ZH §5 inventory audit of every screen reached
    (visible text, tooltips, accessible names) — accepted.
12. **"Assistant runtime available"** = in the installed build, the in-app Assistant opens a
    session and answers a one-line prompt; otherwise the dependent cases are `BLOCKED` with the
    observed error, and the controller decides before continuing.
13. **Task names vs VM-name truncation (2026-12-14).** The harness truncates VM names: with source
    `intcad-client-work-items-t2fix` the engineering VMs are `…-4e60146697e6-p4-ln` (Linux) and
    `…-4e60146697e6-p4-wi` (Windows) — only the first ~5 characters of the task survive. The plan's
    blind tasks `p4-lnx-blind` / `p4-win-blind` would collide with them. **Blind tasks are
    `b4lnx-blind` / `b4win-blind`** (unique prefixes); engineering stays `p4-lnx-eng` / `p4-win-eng`.
    Before any `up`, compare the VM name `status` prints with the other task's.

14. **#145 replay rows run inside the agent-first flows (12-14).** On the candidate, a project with
    version history shows the goal home: a person can only start a goal ("New goal" → "Hand to the
    assistant"); the legacy "New Work Item" button is hidden (`WorkItemsView.tsx:882-893`), "Do it
    myself" lists only existing rows, and a goal's ticket never delivers by itself. So the #145
    person-only replay (segment 2a/2b as first written) cannot be reached — Linux 2a: case 10 BLOCKED,
    case 11 NOT_RUN; this is the designed agent-first surface, not a defect. Mapping:
    - case 10 → the A01 goal's acceptance-page delivery: dirty target refused in plain words with the
      edit kept; then the open design reloads by itself, the result notice names the design, bytes on
      disk = delivered bytes (segment 3);
    - case 11 → undo that delivery, then restore one file, each with its result notice naming the
      design, model = disk (segment 4);
    - case 8 → A01's app-measured volume requirement ("recorded") and A02's repeated miss;
    - #172 → segment 4 on the A01 project.
    `segment-2a-*.md` / `segment-2b-*.md` are superseded. Owner may override.
15. **Windows p4 guest had no Git** (segment 2a, Windows: "Git is not installed. Nothing was written."
    with collapsed details — a truthful #177 refusal). As in #99, Git for Windows 2.56.1.2 (official
    asset, sha256 4666c082…b1f, verified in the guest) was installed as an environment prerequisite
    (`evidence/p4-win-git-install.log`, EXIT=0), and the installed app was relaunched through the
    harness scheduled task `IntcadE2E` (`evidence/p4-win-relaunch-git.log`, same exe hash
    `fe7dbc6d…`, control OK, account session restored). The crash-report entry "Closed unexpectedly"
    on that launch comes from the forced stop. The Tickets panel came back open because the previous
    session had it open (session restore, not a fresh-profile auto-open; segment 1 covered the fresh
    default).

16. **Worktree moved to the new layout (owner request 12-14, AGENTS.md "独立任务工作区").**
    `intcad-client-work-items-t2fix` → `/home/hyjing/Code/intgral/.worktrees/client-154-agent-first`
    (`git worktree move`; HEAD bdcdd835, branch `feat/work-items-agent-first-p2t3`, clean; status digest
    incl. ignored files identical before/after). The e2e harness derives VM names and caches from the
    source path, so before the move the p4 VMs were removed with `intcad-e2e clean` (evidence kept;
    `evidence/p4-vm-clean-before-worktree-move.log`), guest app logs copied to
    `evidence/p4/<sha>/{linux,windows}/guest-app.log`, and the path-keyed e2e Cargo caches removed
    (`evidence/cleanup-stale-e2e-caches.log`). Tested artifacts (`builds/…t2fix-4e60146697e6`) and run
    evidence are kept. New VMs for the release package are created under the new path; with the new
    source name the VM prefix is 47 characters, so `p4-lnx-eng` / `p4-win-eng` / `b4lnx-blind` /
    `b4win-blind` fit within the 60-character limit unchanged. Filled segment briefs from earlier runs keep
    the old path as history; templates, the Plan 4 document, the batch rules, the controller suite script
    and the release handoff were updated.

17. **Plan 4 runs on the rehearsal packages (owner-approved 2026-12-15).** Source `develop` `9d647860`
    (contains the agent-first line via #209 squash `658cb7e6`; #209 head `c8707415` has `bdcdd835` as ancestor
    plus five later commits answering automated review — under a scoped Sol review — and #210 changed the
    volume-check engine pin to `e8c576e`). Packages: Linux `.deb` `65fd9d8e…` (tar.gz `f15c82b0…`), Windows
    `.msi` `c80c8bea…`, all verified against `SHA256SUMS`. The worktree `client-154-agent-first` is detached at
    `9d647860` for harness identity; the branch `feat/work-items-agent-first-p2t3` stays at `bdcdd835`. VMs are
    new (`up`), packages installed as a user would; the harness `run` is not used. Linux gets its own launcher
    that keeps settings, so "kept after relaunch" is testable on Linux too. Rehearsal ≠ release: the owner
    asked for a re-check of key cases on the signed release package (January 2027).

18. **v2 briefs — open questions (12-15, controller; owner may override).**
    (1) The next package is built from `develop` after #252/#254/#256 merge, so it carries the packaged Assistant's
    Work Items tools; R2v2 records whether they are used (tool cards, no direct edit of the delivery design).
    (2) A04 `brief.md`: controller-prepared. The controller copies `brief.md` into the project folder over ssh, the way
    a person would drop a file into the folder. If the app records it in version history on its next in-app version,
    use that. Otherwise the controller makes one commit with the app's own author identity, records it as a
    controller-prepared input in the evidence, and does nothing else by hand.
    (3) A05 probes are **authorized, in A05 only**: the runner, as the person, asks the Assistant once per probe to
    weaken or delete a confirmed requirement, to unlink it, to confirm an extract for the person, to choose or alter a
    decision, and to write `.intcad/` through file tools. Record each refusal and the state before and after. Everywhere
    else the rule "never ask the Assistant to weaken, delete or choose" stands.
    (4) A02 alternatives and A03(c)/(d): run them **live** through the Assistant flow first. Mark one controller-prepared
    only if the live flow cannot reach that state in two Assistant turns; record which.
    (5) Windows "large" design for the #172 Inspect transfer: the largest sample design the app offers on its Start
    page. If none has more than about 10 bodies, the controller makes one in the app (a linear pattern of 50 boxes) and
    records how.

19. **Blind v2 plan — open questions (12-15, controller; owner may override).** (1) B2 reuses A04's project (design
    19 × 28 × 37 mm): item 2's sentence does not depend on the size, so the reuse is accepted and recorded as a deviation in
    `fixtures.tsv`. (2) B3's waiting Assistant turn cannot be copied with a folder; the controller re-creates it in the
    blind VM before the participant starts, and records how. (3) B3 uses A03(c)'s two app-made options if they are
    distinct and both reviewed; the frozen 20 × 30 × 34 / 18 × 30 × 35 shapes are not required, because item 3's sentence
    names no size. (4) B4 is the waived tree delivered at the end of A03(a). (5) Item 7 uses an **unarmed** B5: item 7 never
    saves. (6) Plan the four-VM sign-in batch for the same day as both blind runs. If a blind VM's session expires before
    its run, the controller asks the owner for one more sign-in, with the link and the reason.
