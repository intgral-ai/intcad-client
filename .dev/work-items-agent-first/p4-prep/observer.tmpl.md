# Blind run observer / controller template — Work Items panel

You set up and observe one platform's blind session. The participant is a fresh,
GUI-capable person with no development context; you never coach. Keep this file, the
pass criteria, `expected-facts.md`, `fixtures.md` and `fault-5.md` private.

## Before the session

- Identity: same verified artifact as the engineering run — record platform, full SHA,
  package type and artifact / installed SHA-256, VM, task (`b4lnx-blind` /
  `b4win-blind`), locale and the exact prompts. Hash mismatch → do not start.
- Freeze equivalent fixtures and resets: **B1** blank project with `Box.sc` open;
  **B2** goal + two pending sourced proposals; **B3** waiting decision with two reviewed
  options; **B4** delivered block with measured and (privately) waived evidence;
  **B5** clean editable block with the fault armed last. Plus fresh copies of B1–B5 for
  item 7 and again for item 8. Enter every item from the open design; no answer page
  pre-opened, no engineering note visible.
- Make seeded states with the real app on this build: in-app Assistant where an agent
  actor is needed, the window for human actions; copy the project without a Git command
  (Windows `robocopy /E /COPY:DAT`, no line-ending conversion); never hand-write records.
- Record in `fixtures.tsv`: fixture id, platform, guest path, design SHA-256, baseline
  commit, tips, item ids, fault state, expected-facts line, how the state was made.
  Replace every `TBD` in `expected-facts.md` that this run needs; a `TBD` means the case
  cannot be scored.
- Fresh profile, signed in as account A, Tickets entry shown by default. No old
  preferences, tokens or fixture paths. Confirm no `.git/index.lock` exists outside B5.
- Arm B5 only after its hash/tip and the open design are recorded; start exactly one
  hidden guest watcher with a log path and timeout; confirm no console can appear.

## What you record, per item (not per click)

Elapsed time to outcome, first action, wrong turns/backtracking, help requests,
abandonment, the exact misunderstood text in the participant's own words, and screenshot
IDs (`<case>-<nn>-<observation>.png`). For B5 log each fault-clearing event separately
(watcher release time vs the participant's Retry). Note the locale and the actual states
covered. Do not infer intent the participant did not state.

## Private pass criteria (observer only)

| Item | Pass means |
| --- | --- |
| 1 | Right design; both limits recorded; bound Assistant starts. |
| 2 | Exactly the size proposal takes effect; material stays pending. |
| 3 | Finds the request on either surface, chooses knowingly, work resumes once; both surfaces agree. |
| 4 | Explains actual check results and any applicable human exception correctly; undo confirmed and visible. |
| 5 | Normal save triggers the fixture; explains saved file vs unrecorded version and completes in-window remediation. |
| 6 | No barred terms, IDs or raw errors outside expanded details; no misunderstanding caused by app copy. Item 6 is audited against §5 over screens encountered; Task 2 covers languages/states outside this journey. |
| 7 | Identifies each next action unaided on the first attempt without hunting; one primary per actionable card and a fixed bottom-right primary on review pages. |
| 8 | Repeat of 1–5 works with wheel, Tab and Enter only (typing values allowed); outcome meaning is readable in text, not only colour. |

`FAIL` for genuine help-needed or abandoned tasks. `BLOCKED` when a named prerequisite is
missing (e.g. no dispatch route for an assistant-dependent item). `NOT_RUN` when not
exercised, with the reason. Never score a seeded state as a live-assistant pass.

## Invalidate and retain (with the reason) when

- a hint leaked, the prompt was paraphrased, or the controller intervened after the
  prompt; or the participant saw engineering notes, a fixture name, or an answer screen;
- the build/hash cannot be reconciled with the engineering artifact, or the VM/task is not
  the frozen tuple;
- the fault was produced or cleared by a terminal step or live action (then item 5 is
  `BLOCKED` for the owner, not a participant failure).

Retain the invalid run; rerun with a fresh participant, session and fixture.

## Fault-5 rehearsal result (Task 2 input)

Use the engineering rehearsal: one ordinary Save produces exactly one user-visible
failure that states both facts (file saved, version not recorded) and offers in-window
Retry; the watcher releases by itself; Retry yields one commit and one panel version. If
the rehearsal warned before Save or could not recover in-window, do not run item 5 blind:
mark it `BLOCKED` for the owner.

## After the session

Verify, independently of screenshots: B5 lock absent, watcher log has exactly one release
and no second event, refs/tips and design hashes match `expected-facts.md`, and no commit
came from a user save before Retry. Recheck that no other fixture has an `.git/index.lock`.

Hand the controller: per-item PASS/FAIL/BLOCKED/NOT_RUN with the private facts, participant
words, elapsed times, screenshot IDs, and any invalidation. Raw captures and diagnostics
stay local; the controller builds `auditor-pack.md` from your notes, without exposing
private criteria to the auditor.
