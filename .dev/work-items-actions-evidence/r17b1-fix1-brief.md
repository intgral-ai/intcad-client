# R17b part 1, fix round 1/5 — the named next step must be able to resolve the state

Checkout `/home/hyjing/Code/intgral/intcad-client-wi-r17c` only, branch
`feat/work-items-r17b`, clean at `cac2b87f`. Requirements, fence and process as in
`r17b1-brief.md`. Logs `r17b1-fix1-*.log`; append "Fix round 1" to `r17b1-report.md`.

## Independent task review at cac2b87 — verdicts

Item 2 MET, item 3 MET (one P3), item 4 MET; Quality passes with concerns (tests-first
commits contain tests only; real fixtures; EN/ZH; raw text only in details). Item 1 NOT
MET: one P2.

## Open findings (verbatim)

**P2** `situation.rs:1184`+`:185-188`, `git.rs:867`, `ErrorNotice.tsx:21`, `action.rs:1844`: an untracked `notes.txt`/new `New.sc`, staged file, or `UU` conflict makes any write refuse with “Use Record now”; clicking posts, but `record_current` accepts only tracked ` M` entries and returns “there are no saved project files to record” or an index-change refusal. Impact: the named next step cannot resolve the state, and a conflict sounds like a routine unrecorded save. Remedy: in `Situation::of_action(Dirty(entries))` use `RecordNow` only for recordable tracked ` M` design/container entries; otherwise give a plain “resolve or put back the other changes in the project folder” next and no Record now (or gate the page button on `unrecorded.paths`).
**P3** `ErrorNotice.tsx:21` + `WorkItemsView.tsx:483-485`: after sign-out a stale saved-change notice still shows Record now (the banner button is gated, the notice button is not); host refuses at sign-in. Impact: offers a control the host would reject. Remedy: gate the notice action on `workItemsCanComment` or clear the notice on sign-out.
**P3** `work-items-project.json:19` + `store.rs:339-342` + `new_project_baseline.rs:518`: `git checkout --detach main` (or rebase at tip) leaves the folder at latest content, yet the dialog says “earlier saved version… return it to the latest” and Check again re-reads the same detached state. Impact: asks for a fix that may already be true. Remedy: say the folder is “not on the project’s normal line of work” and ask the helper to put it back there.
**P3** `situation.rs:964`+`:630`: after a save Retry blocked by other changes, the next says “Review or commit those changes, then use Retry”; “commit” is a Git term outside Technical details and is reachable in the new journey. Remedy: “Review or put back those changes, then use Retry.”
**P3** `deliver.rs:281-286` + `work_items_git.rs:1302-1306`: the direct `DeliveryError::Undone` path (review frozen before an undo, delivery confirmed after) has no test after `2d1d6b74`. Remedy: add freeze→undo→deliver.

## Controller rulings

1. **The dirty-project refusal has more than one cause; say the one that is true and
   offer only what resolves it.** Classify from the typed status entries the refusal
   already carries (never from text):
   - only saved changes the app can record (the same eligibility `record_current`
     applies — reuse that predicate, do not duplicate it) → "saved changes that are not
     recorded yet", next step **Record now**;
   - anything else present (a file the app does not track in this project, a new
     design that was never recorded, changes prepared outside the app, an unfinished
     merge/conflict) → a different plain summary that says there are other changes in
     the project folder that IntCAD did not make or cannot record from here, and a
     next step that does not name Record now. A conflict/unfinished merge must not
     sound routine: say the project folder is in an unfinished state from outside
     IntCAD and needs whoever manages the folder to finish or undo it. No Git terms;
     file names may be shown (names, not paths) if the existing notice design has
     room, the rest in Technical details.
   - a mix → the stricter message (the "other changes" one); never offer a button that
     would then fail.
   Prove with a test per class that pressing the offered control resolves the state
   (after Record now the same write is admitted) and that no control is offered in the
   other classes.
2. The notice's action is gated exactly like the banner's: signed out → no Record now
   (the sign-in route from item 4 instead). One gate, used by both.
3. Detached state wording: do not claim the folder shows an earlier version. Say the
   folder is not on the project's normal line of work, so version history cannot be
   started or continued here, and to ask whoever set up the folder to put it back;
   "Check again" stays as the read-only re-check. EN/ZH, new keys.
4. "Review or commit those changes" → no "commit": "Review or put back those changes,
   then use Retry." (EN/ZH; new key or in-place per the existing rule for that string's
   source; add "commit"/"提交" to the forbidden vocabulary of the test that covers this
   message family if one exists.)
5. Add the freeze → undo → deliver test for the direct `DeliveryError::Undone` path.

## Tests first, handoff

Tests-only commit, then RED recorded **on that clean commit** (first line of every log
is the SHA of a clean committed tree; `test -z "$(git status --porcelain)"` before each
recorded run; a compile error or an already-passing test is not RED), then the fix;
bundle regenerated in its own commit; SOURCES hashes last and alone. From this round on
this checkout has the Cargo target `/tmp/opencode/work-items-client-target` to itself;
never run `cargo clean` there or anywhere else (it deleted another checkout's test
binaries last time — if an artifact looks stale, touch the crate's `lib.rs` and
rebuild). Re-run the checks listed in `r17b1-brief.md` (one host suite per cargo
invocation). Clean committed handoff; return status, commits, one-line test summary,
concerns.
