# §8.5 one-shot record fault — concrete design (Linux + Windows)

Status: proposed, to be rehearsed on both builds before a blind run. Code facts are
from `intcad-client-work-items-t2fix` at `ec5e660a`; the working tree was not read.

## 1. How a save is recorded at this revision

1. The Engine writes the design file. The save worker then takes a snapshot on the
   save thread: `snapshot_after_save` (`desktop/crates/ui-egui/src/save_job.rs:575`) →
   `snapshot_saved` (`desktop/crates/project/src/work_items/action.rs:1600`). This
   writes a loose blob with `git hash-object -w`; it does **not** use the index.
2. `after_save` (`save_job.rs:742`) starts a background record job.
   `run_snapshot` (`save_job.rs:1124`) calls `record_saved`
   (`action.rs:2015`) → `record_adoption` (`action.rs:2381`).
3. `record_adoption` takes the private writer lock (`action.rs:2391`;
   `Lock::acquire`, `work_items/lock.rs:145`), then writes the ordinary index in the
   adoption transaction. The `git add` is at `action.rs:2666`.
4. If that `git add` fails with Git's lock refusal, the error path restores the index,
   removes the adoption journal, and returns `not_recorded(error, retryable=true)`
   (`action.rs:2837`). The window reports "Your file is saved. It has not been
   recorded as a version yet." with Retry (`Situation::NotRecorded`,
   `work_items/situation.rs`; `RecordStateView::NotRecorded`). The existing test
   `a_record_blocked_by_a_locked_index_is_busy_and_hides_the_git_command_in_details`
   (`desktop/apps/solidcraft/src/assistant_web/work_items_record_tests.rs:1856`)
   already proves the same mechanism with an empty `.git/index.lock`; it accepts either
   the "busy" or "not recorded" window state, because the mapping is conservative.

**Key consequence:** a pre-existing `.git/index.lock` affects adoption (the `git add`),
not the Engine save and not the snapshot. The file survives; no commit lands.
The historical `.git/index.lock` fixture is therefore still valid at `ec5e660a`; it is
not a test-only hook in the packaged product.

## 2. Armed state (before the participant enters)

In the disposable B5/A06b project only:

1. Verify clean: `git status --porcelain` empty; `main` at the frozen tip; design
   SHA-256 matches `expected-facts.md`.
2. Write a marker, not an empty file:
   `.git/index.lock` containing e.g.
   `p4-fault5 one-shot <UTC> <random token>`.
   Git only tests existence; the marker lets the observer prove this was the fixture
   lock.
3. Verify the marker is a regular file, not a directory, and the project is an ordinary
   checkout (not a linked worktree; a linked worktree's index is under
   `.git/worktrees/<id>/`).
4. Arm exactly one release watcher (below). The watcher starts before the participant
   and exits after one save; it never runs again.

Do **not** pre-create the lock on the base project or on any other fixture.

## 3. Release watcher (no participant terminal step)

Linux (bash; polling avoids an `inotifywait` dependency):

```bash
P=/home/intcad/p4-fixtures/b5/Box        # fixture project
D="$P/Box.sc"
LOG=/home/intcad/p4-fixtures/b5/fault5.log
start=$(stat -c '%y' "$D")
nohup bash -c '
  P=$1; D=$2; LOG=$3; start=$4; deadline=$((SECONDS+1800))
  while [ "$SECONDS" -lt "$deadline" ]; do
    now=$(stat -c "%y" "$D")
    if [ "$now" != "$start" ]; then
      sleep 5
      if [ -f "$P/.git/index.lock" ]; then
        printf "%s saved=%s lock-present before-remove\n" "$(date -u +%FT%TZ)" "$now" >> "$LOG"
        rm -f "$P/.git/index.lock"
        printf "%s released lock\n" "$(date -u +%FT%TZ)" >> "$LOG"
      else
        printf "%s saved=%s lock-already-gone\n" "$(date -u +%FT%TZ)" "$now" >> "$LOG"
      fi
      exit 0
    fi
    sleep 0.2
  done
  printf "%s TIMEOUT no save seen\n" "$(date -u +%FT%TZ)" >> "$LOG"
' _ "$P" "$D" "$LOG" "$start" >/dev/null 2>&1 &
```

Windows (PowerShell, run hidden; a scheduled task at logon or a hidden
`Start-Process` started by the controller before handoff):

```powershell
$P = 'C:\Users\intcad\p4-fixtures\b5\Box'
$D = Join-Path $P 'Box.sc'
$LOG = Join-Path (Split-Path $P) 'fault5.log'
$start = (Get-Item $D).LastWriteTimeUtc
$deadline = (Get-Date).AddMinutes(30)
while ((Get-Date) -lt $deadline) {
  $now = (Get-Item $D).LastWriteTimeUtc
  if ($now -ne $start) {
    Start-Sleep -Seconds 5
    if (Test-Path (Join-Path $P '.git\index.lock')) {
      "$((Get-Date).ToUniversalTime().ToString('o')) saved=$now removing" | Add-Content $LOG
      Remove-Item -Force (Join-Path $P '.git\index.lock')
      "$((Get-Date).ToUniversalTime().ToString('o')) released" | Add-Content $LOG
    } else {
      "$((Get-Date).ToUniversalTime().ToString('o')) saved=$now lock-already-gone" | Add-Content $LOG
    }
    break
  }
  Start-Sleep -Milliseconds 200
}
```

Use a hidden window (`-WindowStyle Hidden`) or a scheduled task; no console may appear
in the participant's session. The watcher writes only to the controller log.

### Why 5 seconds

`run_snapshot` performs one **automatic** fresh-snapshot retry when the outcome is
retryable (`save_job.rs:1124-1175`). If the lock is removed between the first and the
automatic second attempt, the participant may see no failure at all, or a successful
record. Hold the lock for ~5 s so both attempts fail and the window settles on the
one failure the participant must handle. The participant's own manual Retry happens
later and succeeds because the watcher has released the lock. One user save can
therefore produce two internal attempts; count **user-visible recording failures**, not
internal `git add` calls.

## 4. What the participant should see

- The design save succeeds (file still there).
- One banner/card: "Your file is saved. It has not been recorded as a version yet."
  (or the app's "another program is using this project" variant; both are acceptable
  under the existing test, but the owner's item-5 criterion prefers the former).
- Retry (or the normal save/retry control) succeeds after release; the version appears
  once in the panel; no second version from the same save.
- No terminal, no file picker, no "fix the lock" instruction, no raw Git text outside
  collapsed technical details.

## 5. Independent observer verification

Record these, not just a screenshot:

1. **Before** the participant's save: marker text, `test -f .git/index.lock`,
   design SHA-256, `git rev-parse HEAD`, `git status --porcelain`.
2. **After the failure, before Retry**: screenshot of the banner; `.git/index.lock`
   still present or already released per watcher timing; `git rev-parse HEAD`
   unchanged; `git status --porcelain` shows only the saved design (` M Box.sc`), not a
   commit; design SHA-256 equals the saved bytes.
3. **After release**: `test ! -e .git/index.lock`; watcher log has exactly one
   `released` line and no second event; the participant had no terminal interaction.
4. **After Retry**: exactly one new commit whose message names the save and whose author/
   trailer names the signed-in actor; commit's design blob SHA-256 equals the saved
   file; `git status --porcelain` empty; panel readback shows the version once.
5. **Cross-check the false claims**: no "recorded" state before the commit; no missing
   file; no second commit from the same user save; undo/redo of the design not needed.

Windows uses `Get-FileHash -Algorithm SHA256`, `Test-Path`, and the same Git facts.

## 6. What could not be confirmed from the code

- Whether a pre-existing `.git/index.lock` is ignored by every **read** the app performs
  at project open/refresh. The code uses `git status --no-optional-locks`
  (`work_items/git.rs:1031,1080`), which should not create or need the index lock, and
  the existing test opens a host with the lock already present. But the test host may
  not exercise the full native open path. **Rehearse**: if the panel warns before the
  participant saves, this arm is invalid.
- Whether the window will show `Busy` or `NotRecorded` for this exact Git error; the
  test explicitly allows both. If the owner requires the "saved, not recorded" wording
  specifically, confirm in rehearsal, or use a post-lock failure instead (see fallback).
- Windows Git's exact lock-error text and path form; the mapping in
  `git.rs:2398-2401` expects "Unable to create", ".lock", "File exists". Confirm with a
  Windows rehearsal.
- Whether a hidden watcher survives the guest login/session and whether the e2e wrapper
  can start it without a visible window. Use a scheduled task at logon if in doubt.
- Linked worktrees: `.git/index.lock` is not the index path there. Use an ordinary
  checkout for B5.
- Timing: a very fast participant could press Retry inside the 5 s hold and see a second
  failure. That is the same armed fault, not a second fault; log it and do not count it
  as a new injection.

## 7. Decision

The mechanism meets the product-owner requirement **if rehearsal shows no pre-save
warning**: the lock is armed in the disposable fixture, the participant's ordinary Save
triggers exactly one user-visible recording failure, the file is kept, the guest-side
watcher releases the lock by itself, and in-window Retry recovers with no terminal step
or live controller action. The observer verifies the marker, refs, file hash and watcher
log independently.

If rehearsal shows an open-time warning, a pre-save refusal, or a failure that cannot be
cleared in-window, do **not** coach around it: mark blind item 5 `BLOCKED` for the
owner's decision, as the plan requires. A fallback (a watcher that creates the same
marker on the first design write, holds it ~5 s, then removes it) removes the open-time
risk but has a race with the automatic record attempt; it is second choice, not the
default.
