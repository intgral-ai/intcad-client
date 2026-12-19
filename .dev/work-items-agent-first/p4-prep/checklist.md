# P4 controller prep checklist

Ordered; do not start a participant run until every applicable box is ticked or a
`BLOCKED` note names the missing prerequisite. Keep IDs, hashes and expected facts in
`expected-facts.md`, not in the participant's view.

## A. Identity and build

- [ ] Record the reviewed candidate full SHA, branch `feat/work-items-agent-first-p2t3`,
      `git status --porcelain` empty, Engine/Assistant pins and the exact review that
      approved them (expected `ec5e660a` or the Plan 3 reviewed head). Do not edit this
      checkout during acceptance.
- [ ] Resolve the single-platform recipe from `.dev/e2e/README.md`; build the Linux
      direct binary and the Windows MSI. Use native Linux (no `--target`); Windows `run`
      packages/installs the MSI. Do not trigger `desktop-build.yml` or
      `desktop-release.yml` without the owner's approval.
- [ ] Record in `candidate.tsv`: platform/OS, display backend, window size/scale,
      package type, builder, source path, VM, task, run path, clean SHA, artifact
      SHA-256, installed executable SHA-256 (Linux `sha256sum`; Windows
      `Get-FileHash -Algorithm SHA256` for MSI and installed `solidcraft.exe`).
- [ ] Verify the **same** artifacts in the blind VMs before handoff; if a hash cannot be
      reconciled, stop that run. A GUI-only MSI is not a release package.
- [ ] Verify Assistant runtime availability on both builds; if the GUI-only MSI omits
      a required runtime, use the supported full-MSI recipe or mark affected blind
      items `BLOCKED`.

## B. Profiles and Tickets default

- [ ] Create a fresh app profile for each platform/task before first launch; no old
      preferences, no signed-in token, no leftover fixture path.
- [ ] On the fresh profile, confirm the right rail shows the **Tickets entry by default**
      without opening the panel first. Record screenshot ID.
- [ ] Turn Tickets off explicitly; restart; confirm the saved **off** choice is kept.
      Turn it back on for the workflow fixtures; record both states.
- [ ] Recheck the known limitation: an internal build that saved
      `part_tickets: false` cannot be distinguished from an explicit off and stays
      hidden after upgrade. Record only; do not fix here.
- [ ] Confirm the project opens signed out as **read-only**: panel visible, assistant
      write refused, project files/history byte-identical. This is part of the batched
      signed-out period below.

## C. Signed-in / signed-out batching

- [ ] Owner completes **device sign-in once** before fixture creation on each platform.
      Do not record the sign-in screen, codes or credentials; pause capture.
- [ ] Do all signed-in fixture creation, engineering A01–A06 and blind runs in that
      signed-in period.
- [ ] Reserve **one signed-out period per platform** for: A07, panel read-only, assistant
      write refusal, queued-approval refusal, project/copy switch, and byte-identical
      before/after hashes. Batch them so only one sign-out and one owner sign-in are
      needed.
- [ ] Before signing out, arm A07's queued approval and record both projects' tips/hashes.
      After the signed-out checks, return to the controller; owner signs in once for the
      remaining work.
- [ ] Blind participant starts already signed in as account A; no credential handling
      during the blind session.

## D. Base project and fixture freeze

- [ ] Build P0 (`Box.sc` 20×30×40 mm, single primitive, open; Work Items baseline; Git
      ≥ 2.34; `user.name`/`user.email`; clean `main`; delivery target `refs/heads/main`).
      Record baseline commit, design SHA-256, account and identity.
- [ ] Make disposable full copies for every fixture; never reset the base. On Windows use
      `robocopy /E /COPY:DAT` (include `.git`); never `git checkout` a fixture and never
      let conversion run. If any controller Git command is unavoidable, use
      `-c core.autocrlf=false -c core.eol=lf`.
- [ ] Build B1–B5 and each A-case snapshot per `fixtures.md`; record in `fixtures.tsv`:
      fixture id, platform, guest path, design SHA-256, baseline/tips, item ids/tips,
      fault state, expected-facts line.
- [ ] Confirm every fixture opens at the intended screen from the **open design**:
      B1 blank; B2 pending requirements; B3 waiting decision; B4 delivered result;
      B5 clean editable block. No pre-opened answer page.
- [ ] Confirm B2/B3/B4 recorded evidence is real at `ec5e660a` (not a static mock):
      `work_item.list`/`inspect`/`gate` return the expected states; no stale tips.
- [ ] Confirm assistant-dispatch prerequisites (Plan 3 Task 11) for B1, B2, B3, A01,
      A02, A03(a), A04, A05, A06(a), A07. If production dispatch is not live, either
      label seeded states or mark the dependent cases `BLOCKED`; do not present a
      seeded state as a live assistant pass.
- [ ] Freeze `fixtures.tsv` and `expected-facts.md` before the participant enters;
      after that, only arm/release B5's fault (no fixture edits).

## E. B5 fault arming

- [ ] Rehearse `fault-5.md` on Linux and Windows: clean B5, arm `.git/index.lock` marker,
      start the hidden watcher, perform a normal save, observe exactly one user-visible
      record failure, confirm release, retry, one commit. If the panel warns before the
      save or the retry cannot recover, mark item 5 `BLOCKED`; do not coach.
- [ ] Arm B5 last, after its hash/tip are recorded and the app is at the open design.
      Verify the marker, watcher log path, and that no other fixture has an
      `.git/index.lock`.
- [ ] Record the watcher PID/name and its timeout; give the observer the log path. No
      terminal or visible console may appear in the participant session.

## F. E2E tuples and runs

- [ ] Use options **before** the subcommand and the same source/platform/task for all
      operations and the matching MCP wrapper. Task names are ≤20 characters:
      `p4-lnx-eng`, `p4-win-eng`, `b4lnx-blind`, `b4win-blind`.
- [ ] Engineering: `intcad-e2e --source <SRC> --task p4-lnx-eng up|run|accept|...`
      and `... --platform windows --task p4-win-eng ...`. Run `accept` on each and read
      `REPORT.md`/`report.json` as harness smoke evidence; recheck artifacts after any
      redeploy.
- [ ] Blind: two fresh GUI-capable sessions, no development context, never the
      implementer/controller. Use `b4lnx-blind`/`b4win-blind`; verified artifacts only.
- [ ] Keep the source clean and unchanged during acceptance; do not build in a blind VM.
- [ ] Store evidence under `.dev/work-items-agent-first/evidence/p4/$sha/$run/`; keep
      raw captures, configs and logs local. Index screenshots as
      `<case>-<nn>-<observation>.png` with platform, locale, full SHA and source path.

## G. Run order and closing

- [ ] Engineering: A01–A07 through the built-in Assistant, then the approved attached MCP
      route with the same live window boundary; record separately. Replay the #145
      re-test sheet and the remaining foundation workflows called out in Task 2.
- [ ] Blind: items 1–5 one at a time; record elapsed time, first action, wrong turns,
      help requests, abandonment, exact misunderstood text and screenshot IDs. Log any
      B5 fault-clearing event separately.
- [ ] Item 6 observation sentence before the journey; item 7 in a separate pass with
      reset snapshots; item 8 with reset B1–B5 and only wheel/Tab/Enter. Freeze the same
      prompts and states on both platforms.
- [ ] Invalidate and retain any run with leaked hints, a different build, unreconciled
      identity, or controller intervention after the prompt; rerun with a fresh
      participant/session/fixture.
- [ ] After the runs: verify B5 lock absent, watcher log has one release, hashes/commits
      match `expected-facts.md`; audit every case for PASS/FAIL/BLOCKED/NOT_RUN with
      evidence paths.
- [ ] Close out only your task's VM/workspace with the recorded `p4-*` tuple; do not
      delete another agent's VM, worktree or evidence. Report bytes reclaimed and what is
      intentionally kept.
