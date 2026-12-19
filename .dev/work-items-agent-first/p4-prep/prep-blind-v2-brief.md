# Prep — blind §8 run on the next rehearsal package: fixture production and provisioning plan (v2)

Acceptance preparation only: write Markdown. No product code, no commits, no VMs, no GUI, no subagents.

## Context
IntCAD (desktop CAD) Work Items, Plan 4 Task 3: a participant who did not take part in development does the panel
design's §8 items 1–8 in real windows on Linux and Windows, without instructions, on the installed rehearsal package.
In our setup the participant is a fresh runner with no project context; a separate host/observer reads the
fixed task sentences. Blind tasks use their own VMs: `b4lnx-blind` (Linux) and `b4win-blind` (Windows), separate from
the engineering VMs `p4-lnx-eng` / `p4-win-eng`. The next package is built from a new `develop` that fixes what the
first engineering runs found (the built-in Assistant now has the Work Items tools; hand-off is safe; Linux grey-area
fix).

Read:
1. `/home/hyjing/Code/intgral/.dev/work-items-agent-first/p4-prep/dispatch-blind.tmpl.md`, `observer.tmpl.md`,
   `auditor-pack.tmpl.md`, `checklist.md`, `expected-facts.md`.
2. `/home/hyjing/Code/intgral/.dev/work-items-agent-first/p4-prep/fixtures.md` (§0 rule, §1 P0, §3 blind fixtures
   B1–B5, §5 composite recipes, §7 what the observer keeps private) and `controller-rulings.md` (all, esp. 14–18).
3. `/home/hyjing/Code/intgral/.dev/work-items-agent-first/2026-12-12-agent-first-plan-4-acceptance.md` Task 3, Task 4
   and the "Panel design §8 result matrix".
4. The engineering v2 briefs for how things are done on an installed package:
   `p4-prep/segment-r2v2.md`, `segments-v2-index.md` and the lessons in
   `/home/hyjing/Code/intgral/.dev/work-items-agent-first/evidence/p4/9d647860361da0f3bded69f4e073897f864d9446/{linux,windows}/r2-a01.md`
   (fixtures must use the project's own design; New goal lists only project designs, #251; never open the account
   menu; Linux restart recipe for #207; Windows paste helper).

## Write (in `/home/hyjing/Code/intgral/.dev/work-items-agent-first/p4-prep/`)
- `blind-v2-plan.md`:
  - **Fixture production:** for each blind snapshot (B1–B5 or whatever fixtures.md §3 needs), how it is made **through
    the app** on the engineering VM of that platform (which engineering segment's project it can reuse, or which short
    extra steps), who makes it (engineering runner vs controller), how it is copied to the blind VM without Git
    commands inside the project (archive the project folder over ssh/scp, then the blind VM opens it), how the
    controller checks it before the run (file hashes, refs, what the panel shows), and how a "reset copy" for items 7
    and 8 is made.
  - **Provisioning:** the steps to make the two blind VMs ready on the new package (VM `up` by the controller, package
    install as a user would, Git for Windows on Windows per ruling 15, the built-in Assistant's model connection set by
    the controller, Tickets entry default, owner sign-in), and a **single sign-in batch** so the owner signs in the four
    VMs (two engineering + two blind) at once.
  - **Run plan:** host/participant/observer roles, the order of items, timing, what evidence is kept, privacy (§7), and
    the stop rules; what the controller hands the owner as auditor for INT-1549 (fill-in plan for `auditor-pack.tmpl.md`).
- Update `dispatch-blind.tmpl.md` **only** where it is now wrong for the v2 package (say what you changed in a short
  "v2 changes" note at its end); do not reword the frozen task sentences.

## Return (≤ 12 lines)
Files written/changed; which snapshots reuse which engineering segment; anything that must be controller-prepared;
open questions for the controller.
