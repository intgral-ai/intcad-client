# Blind §8 run on the v2 rehearsal package — fixture production, provisioning, run plan

Acceptance preparation only. No product code, commits, VMs or GUI are produced by this file.
Everything below assumes the next rehearsal package built from `develop` `<SOURCE_SHA>`,
installed executable `<EXE_SHA>` per platform, verified against `SHA256SUMS`, with the
built-in Assistant's Work Items tools (rulings 17–18).

Fixed tuples (ruling 13 — never a bare `up`, never the default `accept` task):

| Role | Linux | Windows |
| --- | --- | --- |
| Engineering (fixtures + §8 eng) | `p4-lnx-eng` | `p4-win-eng` |
| Blind (participant only) | `b4lnx-blind` | `b4win-blind` |

`E=/home/hyjing/Code/intgral/.dev/e2e/bin/intcad-e2e`, harness source `<HARNESS_SOURCE>`
(detached at `<SOURCE_SHA>`). Before any `up`, compare the VM name `status` prints with the other
task's. The engineering tuples run `up/status/...`; the blind tuples run **only** `up`, `status`,
`ssh`, `shot`, `click`, `key`, `type`, `control`, `logs` — never `run`, `accept` or `build` (those
rebuild and redeploy instead of installing the package).

Privacy boundary (fixtures.md §0, §7): the participant sees only the app. Ids, hashes, tips,
titles used for scoring, the waiver and the lock mechanism stay in `fixtures.tsv` /
`expected-facts.md`, never in a folder name, window title or prompt.

---

## 1. Snapshot map — what is made, from what, by whom

The blind fixtures are **B1–B5** as in `fixtures.md` §3. "Maker" is the engineering runner of
that platform (ruling 9: the runner who makes a snapshot owns its `fixtures.tsv` row; the
controller checks it). Snapshots that reuse an engineering project are copied by the controller
at a named moment of that segment, because the runner is inside the app then.

| Snapshot | Starting state (blind) | Made by | Source / reuse | Copy to blind VM | Controller check before the run |
| --- | --- | --- | --- | --- | --- |
| **B1** | P0: `Box.sc` 20 × 30 × 40 mm, one primitive, open; baseline, clean `main`, no goals/requirements/decisions/deliveries | runner | new short step **P0-v2** (§2.1); no engineering project is blank at its end, so this one is fresh | archive copy of P0 | design hash, `main`, empty panel, Tickets default |
| **B2** | P0 + goal "Slim the mounting block" + two **pending** agent requirements (size envelope 20 × 30 × 35, source `brief.md`; material manual, source `brief.md`); gate excludes both | runner | **A04 Session 1 step 2** (`segment-a04a05.md`): controller snapshots `A04-Brief` right after both proposals are pending and **before** the runner confirms size | archive copy | both `pending`, source quote shown, gate count 0, one goal |
| **B3** | P0 + goal "Choose the mounting block" + ticket + **open** decision with two reviewed alternatives ("Lighter, 20 × 30 × 34 mm", "Stronger, 18 × 30 × 35 mm") | runner | **A03 Session 2 part (c)** if the controller accepts its two app-made options; otherwise one short extra sequence (§2.3) from a P0 copy | archive copy | decision open, two alternatives with review ids, preview or "open in window" |
| **B4** | P0 + **delivered** block: one measured pass (volume ≤ 20,000 mm³, e.g. 20 × 30 × 30 = 18,000) + one manual requirement waived for the exact tree; receipt into `main`; result page shows who/when/why and Undo | runner | **A03 Session 2 part (a)** project, after its blocker evidence is recorded: person waives the manual condition for the exact tree, then accepts/delivers on the acceptance page (§2.4). Fallback: fresh §5.3 sequence | archive copy | delivered receipt/tree, `waived` + `pass` rows, Undo present, design on disk = delivered bytes |
| **B5** | P0 clean and editable, normal Save available; fault **not** in the copy | runner (copy) + controller (arm) | copy of **B1/P0**; the mechanism is rehearsed in **A06b** (`segment-a06.md`), which supplies the fault-5 rehearsal evidence item 5 depends on | archive copy, **armed in the blind VM only** | hash/tip/`git status` recorded, marker text private, one watcher, no `.git/index.lock` anywhere else |

Items 6 and 7 add no state. Item 8 reuses reset copies of B1–B5 (§4).

If a reuse is refused (A03(c)/A04 fail, or the frozen shapes/titles are required), the fallback is
always one short **app-made** sequence from a P0 copy by the same runner — never a seeded record,
never a hand-made repository, never `work_item.*` (ruling 2).

---

## 2. Making each snapshot through the app (both platforms)

Common rules for every step: close any sample tab → File › New (empty design) → one Box → set
its size **in the app** → while it is active, **New Project** in a new folder → set up version
history when offered (name/email, line of work `main`). No Save As. `New goal › "Which design?"`
must list this project's own design (#251); if it does not, stop and record the selector.
Never open the account menu; never open or change the Assistant model connection. Linux typing
in the Assistant/Tickets web pages goes through xdotool over
`"${R[@]}" ssh 'DISPLAY=:0 XAUTHORITY=$HOME/.Xauthority xdotool …'`; on Linux a grey area over
the right rail is #207 — screenshot it, then restart with the documented recipe. Windows `type`
cannot produce `:` (types `;`) — use the IntcadClip paste helper. Click an empty spot of the 3D
view before key sequences; screenshot after the first key/shortcut.

### 2.1 P0-v2 and B1 (main/platform: `p4-lnx-eng` / `p4-win-eng`)

1. Fresh empty design, one Box, set **20 × 30 × 40 mm**. Inspect: volume `24,000.00 mm³`,
   bounding box `20.00 × 30.00 × 40.00 mm`.
2. New Project — Linux `/home/intcad/Mounting Block`, Windows `C:\Users\intcad\Mounting-Block`
   (the app saves the active design as the project's own design; its file name follows the folder,
   not `Box.sc` — record the actual name).
3. Version history when offered; confirm "The first version is saved." and `main`.
4. Record: design path and SHA-256, `.intcad/project.toml` hash, baseline commit, `main` tip,
   file list excluding `.git` internals, Tickets shows "No goals yet.".
5. B1 **is** this project; nothing else is added.

### 2.2 B2 — reuse A04's pending moment

Do not build B2 separately if A04 reaches both pending proposals. At A04 Session 1 step 2, the
runner tells the controller "both pending, not yet confirmed"; the controller copies the
`A04-Brief` folder to the master stagers (§3) immediately. The runner then confirms size in the
original project as A04 requires — the copy is already taken and must not be touched again.

If A04 cannot produce pending proposals, B2 is `BLOCKED` (ruling 1: never replaced by a seeded
state). The controller may instead drop the same `brief.md` into a fresh P0 copy (ruling 18.2)
and let the runner ask the Assistant for the two proposals; record which path was used.

Deviation to record: A04's design is 19 × 28 × 37 mm (volume 19,684 mm³), not P0's
20 × 30 × 40 mm. It changes nothing in item 2 (no measurement is scored) — put it in
`fixtures.tsv` and get the controller's confirmation (§9, Q1).

### 2.3 B3 — waiting decision with two reviewed options

Preferred: take **A03 Session 2 part (c)** (`…/A03-Decision`) if its two app-made options are
acceptable; record the titles, dimensions, candidate and review ids.

Otherwise, on a P0 copy (Linux `/home/intcad/B3 Block`, Windows `C:\Users\intcad\B3-Block`),
as the person in the app:
1. New goal `Choose the mounting block`, design = the project's design; one ticket under it.
2. **Do it myself** › Start a contribution; edit the copy to **20 × 30 × 34 mm**; save;
   integrate it into a review (`Review`/`Integrate` in the panel). Record candidate + review.
3. Repeat for **18 × 30 × 35 mm** ("Stronger").
4. Open the decision for the exact two candidate/review pairs, resolving goal and ticket; do
   **not** choose. Record the decision id/tip, titles, notes, and that both alternatives show a
   preview or an "open in window" action.

The waiting Assistant conversation is **not** part of the project folder, so it cannot be
carried by a copy. Two options (§9, Q2): (a) after the copy lands in the blind VM, the
controller re-creates the waiting turn there with the in-app Assistant and then leaves the card
open for the participant; or (b) the blind item 3 is scored on the panel surface only and the
"both surfaces agree / work resumes once" half is `NOT_RUN` for the blind run and carried by
engineering A03(c). Default: (a), because item 3's pass criterion names both surfaces.

### 2.4 B4 — delivered with measured and waived evidence

Use **A03 Session 2 part (a)** (`…/A03-Uncovered`) after the uncovered/block refusal has been
recorded. In the app, as the person:
1. Choose the option that keeps the exact reviewed tree and waives the manual condition
   ("surface finish per drawing"), with a reason. Record who is named (you, not the Assistant),
   the exact `candidate_tree`, and that the measured volume evidence is unchanged.
2. Make the delivered design meet the measured limit (e.g. 20 × 30 × 30 mm = 18,000 mm³) through
   the normal ticket → own copy → save → integrate path, so the receipt carries that tree.
3. Accept and deliver on the goal's acceptance page; record receipt commit/tree, design
   SHA-256 on disk and `main` before/after; the result page must show the measured `pass` row,
   the `waived` row with who/when/why, and Undo.
4. Fill the B4 rows of `expected-facts.md` (`TBD` → actual) **before** the master is frozen.

If A03(a) cannot reach this, run `fixtures.md` §5.3 as a short dedicated sequence on a P0 copy;
record it as controller-approved extra work, not as a silent substitution.

### 2.5 B5 — clean editable copy, armed later

B5 is a byte copy of B1/P0. Nothing is armed on the engineering VM: the marker and the watcher
must live where the participant saves. The **mechanism** is rehearsed in A06b (`fault-5.md`):
clean project, marker `.git/index.lock` with `p4-fault5 one-shot <UTC> <token>`, one hidden
release watcher that holds ~5 s, normal Save → exactly one user-visible "saved, not recorded" (or
the "another program is using" variant) with in-window Retry, one release, one commit. If the
rehearsal warns before Save or cannot recover in-window, item 5 is `BLOCKED` for the owner
(ruling 4) and no blind fault is armed.

---

## 3. Copying to the blind VMs without Git commands inside the project

**Masters** (host, outside both guests):
`/home/hyjing/Code/intgral/.dev/work-items-agent-first/p4-blind-masters/<SOURCE_SHA>/<platform>/b1 … b5/`
— written once, hash-frozen, never opened by the app, never edited.

Staging uses the harness key and the guest port from `status`
(`ssh -o IdentitiesOnly=yes -o BatchMode=yes -o StrictHostKeyChecking=no -o UserKnownHostsFile=/dev/null -p <port> intcad@<host>`).

Engineering VM → host (controller):
- Linux: `ssh eng 'tar -C "/home/intcad/<project>" -cf - .' | tar -C <master> -xf -`
  (preserves modes and `.git`; no Git command).
- Windows: `scp -r intcad@<host-eng>:C:/Users/intcad/<project> <master>`; no `git checkout`,
  no archive/export, no line-ending conversion anywhere.

Host → blind VM (controller, per item, §4):
- Linux: `tar -C <master> -cf - . | ssh blind 'mkdir -p "/home/intcad/Mounting Block" && tar -C "/home/intcad/Mounting Block" -xf -'`.
- Windows: `scp -r <master> intcad@<host-blind>:C:/Users/intcad/Mounting-Block`; inside a guest a
  local copy is `robocopy /E /COPY:DAT` (include `.git`) only.
- If any controller Git command is unavoidable, use
  `git -c core.autocrlf=false -c core.eol=lf --no-optional-locks …`; read-only ref reads use
  `--no-optional-locks` and never take the index lock.

Do **not** create a repository, `git add`, `checkout`, `reset`, `gc`, `commit` or `status` that
writes, in a copied project before its first in-app write.

Controller check **in the blind VM, before the run** (both platforms):
1. `sha256sum` / `Get-FileHash -Algorithm SHA256` of the design and of `.intcad/project.toml`;
   file list excluding `.git` internals; compare with `fixtures.tsv`.
2. `git --no-optional-locks for-each-ref`, `rev-parse HEAD`, and
   `git --no-optional-locks status --porcelain` **empty** (only the editor lock may differ after
   the app opens).
3. `test ! -e .git/index.lock` / `Test-Path .git\index.lock` false, except B5 when armed on
   purpose.
4. Open the project in the assistant's own app and screenshot the panel: B1 "No goals yet.";
   B2 goal + two pending, gate excludes both; B3 waiting decision with two options; B4 delivered
   result page with measured/waived rows and Undo; B5 clean block, Save enabled, **no warning**.
5. Confirm the entry screen is the open design, not a pre-opened goal/decision/acceptance page,
   and that Tickets entry is shown.
6. Freeze the master again (hash before and after the copy) and mirror the row into
   `fixtures.tsv`: id, platform, guest path, design hash, baseline, tips, item ids/tips, fault
   state, expected-facts line, how the state was made.

A mismatch anywhere stops that blind run before the participant enters; do not repair a running
fixture.

---

## 4. Reset copies for items 7 and 8

Masters are immutable; a reset is always `master → fresh copy`, never an in-place edit.

Per platform, per pass:

| Pass | Copies needed | B5 state |
| --- | --- | --- |
| items 1–5 (main) | B1, B2, B3, B4, B5 | armed just before item 5 (§2.5) |
| item 7 | B1, B2, B3, B4, B5 | **unarmed** — item 7 only asks "what would you do next"; no Save is expected, and an armed fault could fire on an accidental save |
| item 8 | B1, B2, B3, B4, B5 | armed again from the pristine master, after hash/tip are recorded |

- Only the current item's project exists on the blind VM under one neutral path
  (`/home/intcad/Mounting Block` / `C:\Users\intcad\Mounting-Block`). Between items the observer
  closes the project/app during the pause, the controller replaces the folder, re-opens it, checks
  the panel, then the next sentence is given. Retired copies go to `~/prep/retired/` on the guest
  and are deleted after their evidence is copied; the participant never opens a file manager.
- B5 after each use: copy the watcher log and marker state to the host, verify the design hash,
  refs and that exactly one release happened, then retire the copy. An arm is never reused.
- For any substitution (a fallback recipe, an unarmed item-7 B5) record it in `fixtures.tsv` and
  in the observer note; it is a documented difference, not a pass.

---

## 5. Provisioning the two blind VMs (`b4lnx-blind`, `b4win-blind`)

Controller only, before the sign-in batch; nobody builds in a blind VM.

1. **Names.** `"$E" --source <HARNESS_SOURCE> --task b4lnx-blind status` and the Windows twin;
   compare with `p4-lnx-eng` / `p4-win-eng` VM names (ruling 13). Then `up` each.
2. **Linux install, as a user would.** Login keyring prepared as in `r1-provision-brief.md`
   (keyring file + `default`, restart `gnome-keyring-daemon`, confirm `Locked b false`), copy the
   `.deb`, check its SHA-256 in the guest, `apt-get install -y ./intcad-<ver>-linux-x86_64.deb git`.
   Record `dpkg -L`, `/usr/bin/intcad` SHA-256, `intcad-cli`, `mastra-agent/agent.json`,
   `intcad --version`, `git --version`.
3. **Windows install.** Git for Windows 2.56.1.2 (ruling 15; sha256 `4666c082…b1f`, verified in
   the guest, `/VERYSILENT /NORESTART`) **before** the app; then the MSI exactly as `WINDOWS.md`
   says (`msiexec /i … /qn /norestart INTCAD_RUNTIME_TERMS=1 /l*v …`), exit 0. Record
   `Get-FileHash` of the MSI, `C:\Program Files\Intcad\intcad.exe`, `intcad-cli.exe`,
   `mastra-agent\agent.json` and `git --version`.
4. **Launch with the control channel.** Linux: `~/intcad-e2e/run/` with `control.py` and a
   `run-app.sh` modelled on the harness but starting the **installed** binary with
   `--control 7878`, settings kept (no `XDG_DATA_HOME` wipe), unit `intcad-e2e`. Windows:
   `control.ps1`, `run-app.ps1`, `run-app.vbs` in `C:\intcad-e2e\`, scheduled task `IntcadE2E`,
   interactive user `intcad`, plus the `IntcadClip` paste helper. Wait for
   `control ui.inspect '{}'`, record the running `/proc/<pid>/exe` or process path hash.
5. **Identity.** Installed executable and `agent.json` hashes must equal the engineering ones;
   About, locale (EN), window size/scale and package type recorded. Any mismatch → stop.
6. **Fresh profile.** No old preferences, tokens, fixture paths or recent projects. Confirm the
   right rail shows the **Tickets entry by default** on this fresh profile and screenshot it
   (Tickets off by default is a finding, not a setup fix).
7. **Assistant.** Runtime availability check with one neutral one-line prompt on a scratch
   empty design (not on a fixture project), then a **New chat** so no test text stays in view.
   Set the model connection ("Using CommandCode") once, record that it is set, and do not
   open or change it again. Never open the account menu afterwards.
8. **Artifact parity.** `status` per blind tuple, hashes, and `candidate.tsv` rows copied from the
   engineering entry with the blind VM/task fields; a reconciliation failure stops the run.

---

## 6. One sign-in batch for all four VMs

The owner handles device sign-in only; the controller stages everything else. Capture (screens,
logs, `shot`) is paused for the whole batch, and nothing from it is recorded except the time and
"signed in".

1. Controller brings all four VMs to the sign-in state on a fresh profile, app open:
   `p4-lnx-eng`, `b4lnx-blind`, `p4-win-eng`, `b4win-blind` (fixed order, one at a time).
2. Owner signs in each VM in person, in that order, on the host browser; after each, confirm only
   the account chip is shown, then move on. No codes, passwords or screenshots of the sign-in
   screen. Mark `[sign-in batch <UTC>]` in each VM's log.
3. Controller verifies afterwards, chip only: all four signed in as the same account A, app
   reachable over `control`, no account menu opened, no connection changed.
4. Batch the sign-out with it at the end: the engineering signed-out round (A07 + condition 2 /
   #244, `segment-signout.md`) is the **last** engineering step, after blind fixtures are made and
   after the blind runs. Then no second owner sign-in is needed. If the blind runs are a day later
   and a session expired, pause and ask the owner for a second batch — do not sign in yourself.

Checklist `C` and `B` are ticked against this batch; the blind VMs stay signed in from the batch
until their run ends.

---

## 7. Run plan

**Roles.** *Participant*: a fresh GUI-capable session with no project context, never the
implementer, controller or an engineering runner; drives only the app. *Host/observer*: reads the
frozen sentences exactly, records, never coaches; may pause the session. *Controller*: owns the
harness tuple, fixture copies, B5 arming, evidence assembly; not in the room while a sentence is
being answered. Two platforms may run in parallel with separate participants, separate VMs and
separate observers; a participant must not do both platforms.

**Order.** 6 (standing instruction) → 1 → 2 → 3 → 4 → 5 → 7 (separate pass, reset copies) → 8
(reset copies, wheel/Tab/Enter only, typing values allowed). Each item starts from its own copy.
Between items the observer closes the project, the controller swaps the folder and checks the
panel, then the observer gives the next sentence.

**Timing.** No time limit is implied by §8. Budget 90–120 min per platform for the three passes
(≈ 10–18 min per item); record elapsed time to outcome, first action, wrong turns/backtracking,
help requests, abandonment and exact misunderstood text. The sign-in batch and both blind runs
should be the same day so no session expires.

**Evidence kept.** Harness screenshots per item in the RUNDIR, IDs `<item>-<nn>-<observation>.png`
(no fixture id in the name), an observer note per platform under
`evidence/p4/<SOURCE_SHA>/<platform>/blind.md`, participant words verbatim, locale, source SHA,
installed hashes, VM/task; `fixtures.tsv` and `expected-facts.md` frozen before the run. B5:
marker before/after, watcher log (one release), refs and design hash, one commit after Retry.
Raw captures and paths stay local; the auditor pack gets IDs and quotes only.

**Privacy.** Nothing from `expected-facts.md`, `fixtures.md`, this plan, `fault-5.md` or the
engineering evidence reaches the participant. No ids, hashes, fixture names, item numbers or
engineering notes on screen; screenshots are stored outside the guest.

**Stop rules.** Stop the session (retain and mark the run) if the app crashes, the build identity
cannot be reconciled, the participant sees engineering notes or a fixture name, a prompt was
paraphrased or hinted, the controller intervened after a prompt, or the participant uses a
terminal, file manager or leaves the app. Stop **item 5** and mark it `BLOCKED` if the save
failure appears before the participant saves, if the watcher does not release by itself, or if
Retry cannot recover in-window — then continue with the remaining items. If the participant asks
whether something is "right", answer only "What do you think it means?" and record the question.
Never repair or discuss results afterwards.

**Invalidation.** Any invalidated run is kept with its reason and repeated with a fresh
participant, session and reset copies; a new candidate repeats affected items on **both**
platforms, including items 6–8 when relevant.

---

## 8. What the controller hands the owner as auditor (INT-1549)

Fill `auditor-pack.tmpl.md` from engineering and blind evidence; no private criteria, no fixture
internals, no local paths.

| Pack field | Source |
| --- | --- |
| Candidate: client SHA, branch/PR, engine pin, assistant pin | Task 1 `candidate.tsv`; pinned `develop` head and engine/assistant pins |
| Linux artifact SHA-256 / Windows MSI + installed exe SHA-256 | `candidate.tsv`, re-verified in all four VMs |
| Run IDs (Linux / Windows) | the RUNDIRs of the engineering and blind tuples |
| Build identity and limitations | package types; locale; Tickets default-on with saved off kept; **v2: the Linux launcher now keeps settings, so saved-choice persistence is testable on both platforms**; single-primitive designs, automated checks limited to volume/envelope (#156, #160); any `BLOCKED` item with its named prerequisite (e.g. item 5 if the fault rehearsal failed); a GUI-only MSI labelled if used |
| Results rows per platform × §8 item | engineering `PASS/FAIL/BLOCKED/NOT_RUN` from `REPORT.md` / evidence; blind result from the observer note |
| Shots | 1–3 sanitized screenshot IDs per item; "missing" where none exists |
| Participant words | verbatim quotes, both languages if both ran |
| Open issues | one link per finding, with platform and exact build |
| Verdict block and auditor column | **blank** — owner only |

Then: if any required item lacks a valid pass, say so plainly and recommend withholding
acceptance with a corrected candidate and a bilateral rerun; discuss the Tickets default only
after the verdict.

---

## 9. Open questions for the controller

1. **B2 reuse.** A04's project design is 19 × 28 × 37 mm, not P0's 20 × 30 × 40 mm; the frozen
   item 2 prompt does not measure it. Accept the reuse (cheap), or require a dedicated B2 on a P0
   copy with the same `brief.md`?
2. **B3 waiting surface.** Copying a folder cannot carry the Assistant conversation. Approve
   re-creating the waiting turn in the blind VM before hand-off (default), or score item 3's
   second surface as `NOT_RUN` for the blind run and rely on engineering A03(c)?
3. **B3 shapes.** Accept A03(c)'s two app-made options, or require the frozen titles/dimensions
   (20 × 30 × 34 / 18 × 30 × 35) as a short extra app sequence?
4. **B4 source.** Deliver the waived tree at the end of A03(a) (default), or a fresh §5.3
   sequence?
5. **Item 7 B5.** Confirm the unarmed B5 for item 7 (recommended: item 7 never saves) or arm it as
   for items 5 and 8.
6. **Blind run day.** Is the sign-in batch the same day as both blind runs (no session expiry),
   and is a second owner batch acceptable if a blind VM expires?

**Controller answers (ruling 19 in `controller-rulings.md`):** B2 reuse accepted, with the deviation recorded; the controller
re-creates B3's waiting turn in the blind VM; A03(c)'s options are fine; B4 comes from the end of A03(a); item 7 uses an
unarmed B5; the sign-in batch is on the same day as the blind runs, with one more owner sign-in only if a session expires.
