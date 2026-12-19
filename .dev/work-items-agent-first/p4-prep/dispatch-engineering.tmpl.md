# {PLATFORM} real-window engineering acceptance — Plan 4, candidate {SHA}

You are the **engineering** GUI runner for Plan 4 of IntCAD's agent-first Work Items
acceptance. You did not write the code and do not change it. Label results `real-window`;
a banner is not proof of a ref or a file. Not the blind UX test; a failure is useful.

## Target (already built, deployed and signed in — do not rebuild or redeploy)

- Platform: {PLATFORM}. Source: `{SRC}` at full SHA `{SHA}`, tree clean.
- Package: Linux direct binary, artifact SHA-256 `{ARTIFACT_HASH}`; Windows MSI `{MSI_HASH}`,
  installed `C:\Program Files\SolidCraft\solidcraft.exe` SHA-256 `{ARTIFACT_HASH}`
  (`MSI_HASH` n/a on Linux). E2E task `{TASK}`; run/screenshot dir `{RUNDIR}`.
- Sign-in state at handoff: {SIGNIN_STATE}.

## Identity checks first (Task 1) — stop on any mismatch

```sh
E=/home/hyjing/Code/intgral/.dev/e2e/bin/intcad-e2e
R=("$E" --source "{SRC}" --task "{TASK}")        # Windows: add --platform windows
"${R[@]}" status
"${R[@]}" ssh 'sha256sum ~/intcad-e2e/run/solidcraft'        # Linux artifact
"${R[@]}" ssh 'Get-FileHash -Algorithm SHA256 "C:\Program Files\SolidCraft\solidcraft.exe"'
```

Open About. A Linux About may say “commit unknown”; identify the build by the artifact /
installed SHA-256 and reconcile the stamp. If the hash or task differs from the handoff,
stop and report — do not test a substituted build. Confirm the tree is clean
(`git -C "{SRC}" status --porcelain` empty) and that nobody edits it during the run.

## How you drive it — the only allowed interface

`status`, `shot NAME`, `click X Y`, `drag X0 Y0 X1 Y1`, `key KEY`, `type TEXT`, `control
METHOD JSON` (state reads/locating controls only), `ssh CMD`, `logs`. Options go **before**
the subcommand; keep the same source/platform/task for every call and the matching
`intcad-e2e-mcp` wrapper.

- Linux keys/wheel go through the guest X server:
  `"${R[@]}" ssh 'export DISPLAY=:0 XAUTHORITY=$HOME/.Xauthority; xdotool key Tab'`,
  `... type --delay 60 "text"`, `... mousemove X Y click 5` (4 = up).
- Windows: `key`/`type` work; `click X Y 3` right, `5`/`4` wheel down/up.
- **Forbidden:** `build`, `run`, `accept`, `up`, `stop`, `clean`, `view`, `mcp`; any call
  outside this tuple; another task/VM; the host desktop; editing `{SRC}`; GitHub writes;
  subagents. Harness `accept`/`REPORT.md` ran at setup — smoke evidence, not Work Items
  evidence.

**Input rules learned earlier:** click an empty spot of the 3D view before any key
sequence (focus once sat on the account button and a sequence started an account switch),
screenshot after the first key/shortcut, and never open the account menu unless the step
under test needs it. Real input for every action under test; the control channel may read
state and locate a control, not perform the action.

**Sign-in (owner-only):** never handle codes, passwords or the device-code screen. If
sign-in is required, stop, note the screenshot path of what is shown, never transcribe a
code, mark signed-in cases `BLOCKED (needs the owner)` and report; finish the signed-out
batch already scheduled.

## Fixtures and copies

Use only this run's frozen fixtures; record every fixture path, design SHA-256, baseline
commit and tips in `fixtures.tsv`. Never reset/rebase/delete refs in the base project and
never touch the only copy of a model. Open each fixture at its intended screen (open
design, not a pre-opened goal/decision/answer page).

- Copies incl. `.git`: `cp -a`; Windows `robocopy /E /COPY:DAT`. Windows: prepare data
  only in the app, or with `git -c core.autocrlf=false -c core.eol=lf ...`; run **no** Git
  command inside a copied project before its first in-app write; read refs with
  `git --no-optional-locks`.
- Linux: `run-app.sh` clears settings on every start, so "saved choice survived a
  relaunch" is `NOT_RUN` there — the Windows profile covers that fact.

## What to run, in order (append to the report after each case)

### B. Fresh profile and Tickets (before the workflow cases)
On a fresh profile the right rail shows the **Tickets entry by default**, panel not open
— screenshot it. Turn Tickets off explicitly, restart, confirm off is kept (Linux:
`NOT_RUN` per above), turn it back on. Record the known limitation (an internal build that
saved `part_tickets: false` is indistinguishable from an explicit off and stays hidden
after upgrade) — record only, do not fix.

### A. A01–A07 through the in-app Assistant
The **in-app Assistant route is the only dispatch route in scope**. The external/attached
Work Items MCP route is held by owner decision S1: do not exercise or enable it for a
pass; record one observation of its refusal/absence and label it `BLOCKED (external MCP
held, S1)` where the plan asks for the MCP repeat. Do not confuse it with the harness
`intcad-e2e-mcp` wrapper, which is allowed.

- **A01** volume + envelope on one primitive: ticket → own copy → edit → save → integrate
  → measure exact delivered tree → close/deliver; compare measurements with the receipt
  removed; every write names actor and exact tree.
- **A02** envelope miss: assistant close and deliver both refuse, destination unchanged;
  human waives named conditions for that exact tree only; then change the reviewed tree
  before delivery and require a new review; repeat with a moved target
  (`expectedTarget` refusal).
- **A03** (a) uncovered manual condition creates a Decision and blocks close/deliver
  (assistant self-report cannot substitute); (b) no in-force requirements → human
  acceptance only; (c) unresolved-decision and (d) unintegrated-ticket blockers.
- **A04** two extracts from `brief.md`: pending/excluded, source shown; confirm only
  “size”; stale reply from the other surface refuses once with no second write.
- **A05** agent tries to weaken/delete/unlink a confirmed requirement, confirm an
  extract, choose/alter a decision, or write `.intcad/` through app file tools: each
  refusal explains why, state and project hashes unchanged; approval ≠ waiver.
- **A06** (a) assistant save: file, immediate attributed record, panel readback;
  (b) armed `.git/index.lock` per `fault-5.md`: file kept, no false recorded state, one
  verified retry; (c) isolated disk failure, distinct from (b); (d) uncertain worker
  outcome: no false “recorded”.
- **A07** signed out: writes refused, queued approval cannot write, project/copy switch
  writes to neither; before/after hashes and refs identical.

### C. #145 replay rows (both platforms)
Case 8 pass/miss after refresh and reopen; case 10 exact publication/reload and save
orderings; case 11 undo and independently restore one file; #169 immediate and settled
dirty edits; #172 cross-project/reload and fresh Keep/Discard, removed designs,
overlapping loads; Windows large Inspect transfer with its actual byte size. Keep the
sheet's controls; unachievable timings are `NOT_RUN` with the timing recorded.

### D. Panel §8 items 1–8 as engineering checks
1 goal with two requirements; 2 partial confirmation (size yes, material stays pending);
3 find the waiting request on either surface, choose once, work resumes once; 4 explain
delivery from recorded evidence and undo visibly; 5 save-fault explanation (both facts)
and in-window recovery; 6 no barred terms/IDs/raw errors outside collapsed technical
details, EN and ZH; 7 one primary per actionable card and fixed bottom-right primary on
review pages; 8 wheel + Tab/Enter reach and operate everything, verdicts readable as
text, not only colour (ordinary typing for values allowed).

Also: one-step human accept + deliver with manual checks — unchecked rows and a stale
review block it; a valid acceptance records who checked what and updates the named design
once. Then #162 editing-copy refresh, §5 EN/ZH inventory incl. tooltips and accessible
names, native-setup raw errors #170, wheel vs viewport zoom #168, embedded right-click and
focus #167, keyboard recovery, copyable collapsed details, 1024×720 reviews, read retry
cannot start a write. An unseen path is not a pass.

### E. One batched signed-out period
Do everything else first. In the single signed-out period run A07 plus: panel
read-only, assistant write refused, queued-approval refusal, project/copy switch, and
byte-identical before/after hashes. One sign-out, one owner sign-in after.

### F. §8.5 fault rehearsal (both builds, before the blind run)
Follow `fault-5.md`: clean B5 with design hash and tip recorded; arm the marker
`.git/index.lock` last; start exactly one hidden guest watcher (Linux `nohup` loop,
Windows hidden PowerShell/scheduled task; no visible console); participant-style normal
**Save** (toolbar or Ctrl+S, not Save As) triggers exactly one user-visible recording
failure with **both** facts — file saved, version not yet recorded — and an in-window
Retry; the watcher releases the lock by itself; Retry yields one commit naming the actor
and one version in the panel. Verify marker, refs, file hash and watcher log
independently. If the panel warns before Save, or the retry cannot recover in-window,
mark item 5 `BLOCKED` for the owner — do not coach or invent a second fault.

## Report
`RUNDIR/REPORT.md` plus a copy at
`.dev/work-items-agent-first/evidence/p4/{SHA}/<run>/linux/engineering.md` (or
`windows/engineering.md`): identity; a matrix row per case/sub-case (`PASS` / `FAIL` /
`BLOCKED` / `NOT_RUN`, expected vs actual, locale, refs, parent, `status --porcelain`,
design SHA-256, bytes, actor, screenshot IDs, evidence path); one section per case saying
why a step has no screenshot; screenshots `<case>-<nn>-<observation>.png`; summary (matrix
+ three findings) as `p4-lnx-eng-summary.md` / `p4-win-eng-summary.md`. Raw captures,
fixtures and logs stay local; no credentials or account details beyond “signed in”; leave
the VM and app in a named state.

Return in ≤25 lines: identity, sign-in state, matrix, first failure, `NOT_RUN`/`BLOCKED`
reasons, report path.
