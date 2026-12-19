# Plan 4 — Windows engineering, the one signed-out period — short

One short segment; do only it and return. Read only the sections "How you drive it — the only allowed
interface", "Input rules learned earlier" and "Sign-in (owner-only)" of
`/home/hyjing/Code/intgral/.dev/work-items-agent-first/p4-prep/dispatch-engineering.tmpl.md`.

## Target
`R=("$E" --source /home/hyjing/Code/intgral/intcad-client-work-items-t2fix --platform windows --task p4-win-eng)`, SHA
`bdcdd835b614fa000da6d7f2aa2ae9b8044aa818`, run dir `/home/hyjing/.local/state/intcad-e2e/windows/runs/intcad-win-intcad-client-work-items-t2fix-4e60146697e6-p4-wi/20261214T113925Z-193435`. The app is signed in as account A. Project with records: `C:\Users\intcad\Documents\Box`
(`Box.sc` open, already has goal G01 with two requirements from segment 3 — skip the creation in step 0, only take the manifest. Git over ssh only with `git -c core.autocrlf=false -c core.eol=lf --no-optional-locks`). An external agent (OpenCode) is installed in the guest; it is not the built-in agent.

## Steps
0. Before signing out: if the project has no goal yet, create one as the person with **New goal** (design
   Box, two requirement lines "Volume at most 20,000 cubic millimeters" and "Fits in 20 x 30 x 35 mm") →
   **Hand to the assistant**; confirm the goal card appears. Do not send any Assistant message. Record a
   manifest of the project folder (every file incl. `.git` refs: path + SHA-256, and `git
   --no-optional-locks for-each-ref`) over ssh.
1. Sign out with the app's own account menu (this is the only time you may open it).
2. **Panel read-only with records:** open Tickets on that project: the goal and its requirements are
   readable; every control that would write (New goal, confirm, edit, deliver, restore, Do it myself
   actions) is absent or disabled, and the panel says in plain words that signing in is needed. Try each
   visible control once. Screenshot.
3. **Assistant write refused:** open the Assistant: it shows the sign-in gate (not a working composer). If
   a composer is usable, send once "Add a requirement to this goal: weight under 1 kg" and record the
   refusal. Also run the control-channel probe from segment 1 check 4 (`engine.execute`
   `work_item.create`) and record the refusal code.
4. Take the manifest again: it must be identical except the editor's own lock file. List any difference.
5. Leave the app signed out and report — the owner signs in again afterwards.

Write `…/evidence/p4/bdcdd835b614fa000da6d7f2aa2ae9b8044aa818/windows/segment-signed-out.md` (PASS / FAIL / BLOCKED / NOT_RUN per
step, visible texts quoted, screenshot names, both manifests' paths). Return under 12 lines.
