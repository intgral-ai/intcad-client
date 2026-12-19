# Final broad review of PR #145 (`feat/work-items-desktop-actions`) before it is pushed and merged

You are one of four final reviewers with **non-overlapping scopes** (seats A1, A2, B, C). This is an ordinary code review of
our own desktop application before a merge.
This is the integration-and-delivery review of the whole branch, not a re-run of the
task reviews: every task on it already had its own independent review and scoped
re-reviews, and the controller's full test suite passes on the head. Your job is to
judge whether the branch **as a whole** is safe to merge: invariants that span tasks,
interactions between tasks that were reviewed separately, and anything that only
shows up when the pieces are together.

Read-only. No edits, builds, tests, git state changes, network, GitHub writes or
subagents. Committed revisions only, in
`/home/hyjing/Code/intgral/intcad-client-work-items-actions`:
`git show <rev>:<path>`, `git grep -n <pat> <rev> -- <path>`, `git diff <a> <b> -- <path>`,
`git log`.

## Revisions

- Base: `76ad7a912df28d42ea032ca170ccb263d8e332c0` — the head of PR #101
  (`feat/work-items-91`), which #145 targets. `git diff 76ad7a91..<head>` is exactly
  what #145 adds (142 files, about 47,500 insertions / 3,700 deletions without the
  generated `desktop/packages/assistant-web/dist`).
- Head: given in your dispatch message (the full SHA).
- Your files: `final-seat-<seat>.txt` in
  `/home/hyjing/Code/intgral/.dev/work-items-actions-evidence/` (one path per line).
  You may read any other file to follow a call chain; findings belong to the seat that
  owns the file, so if you find something outside your list, report it in one line
  under "For another seat".

## What the product is, in two paragraphs

IntCAD is a desktop CAD application. A project folder keeps its version history and
its "Work Items" (goals, tickets, requirements, deliveries) with Git underneath, but
the person using it is a CAD user who does not know Git: they save designs, hand goals
to an in-app Assistant, confirm requirements, make decisions and accept results in the
application window. #101 is the project layer (store, actions, checks, delivery).
#145 completes the local workflow from the window: saving records a version, the
Tickets/Work Items panel reads and writes items, deliveries can be confirmed, undone
and single files restored, interrupted writes are recovered, a New Project dialog sets
up version history, and everything is explained in plain language.

The owner's floors, which no change may weaken: the Assistant may not weaken a
requirement in force, choose for the person, or close/deliver without an application
measurement or a human waiver for the exact candidate; the Assistant's and MCP's
general write hold stays closed, and signed out the Assistant cannot write tickets,
goals or Work Items; the interface exposes no Git terms and no raw errors in what the
person reads, and never claims "nothing changed" when a write cannot be verified.

## Rules decided on this branch that you should hold the code to

1. **Recovery admission (#93).** Only `read_again`, `write_finished(WriteReport)` and
   `project_opened` / `project_closed` may change whether automatic recovery is
   admitted; the fields are module-private with a guard test; "started" comes from
   typed thread facts; a write that never started leaves no trace; roots are compared
   by one `RootKey`; "replaced" needs positive evidence and an unreadable project is
   "unknown", never dropped; a deferred started write still owns its project;
   completions are ordered; a worker checks project identity before it writes.
2. **Ownership.** While a publication, recovery or record owns a checkout, no save or
   other write starts in it; one app-wide owner slot; the page disables every write
   control and names what is running.
3. **Record truth.** A record that may have landed but cannot be verified is reported
   as unverified with a recovery route — never as "not recorded, save again". A record
   never lands on a project with an unfinished outside operation or an unfinished
   Work Items write; a live writer is "busy", a stale one "interrupted".
4. **Sign-in boundary.** One deny-by-default classification of record commands
   (`command::RECORD_COMMANDS`), used by the window guard, the runner backstop and the
   MCP hold. Signed out: the Assistant's record writes are refused and the project is
   byte-identical; the Tickets/Work Items page is read-only (one table of page
   messages, unknown kinds refused in both account states, legacy store mutators
   require a signed-in person); queued or deferred page work belongs to the
   activation that queued it.
5. **Owner decisions of 2026-12-13 — not open questions; check the code matches:**
   (a) signed out, a stuck project is not recovered automatically; the project-open
   admission is kept and used once after sign-in; (b) after an account switch the
   person now signed in may press "Check and recover" themselves, no automatic
   recovery; (c) a ticket-closure save that passed its writer check before a sign-out
   is allowed to finish; (d) stored picture/part bookkeeping paused while signed out
   is completed by the App once someone is signed in; (e) a person's own Save is
   recorded in the project's history with the project's local name and email whether
   or not they are signed in (pending the owner's explicit confirmation; treat as
   current behaviour); (f) standing instruction: keep the engineering simple — a
   finding that only adds machinery with no user-visible or safety effect is P3.
6. **Designs do not go into the project's own records** (`.intcad/work-items`,
   `.intcad/tickets`, `.intcad/rounds`): refused before saving and never adopted by a
   record.
7. **New Project dialog.** At any moment exactly one next step (`dialog_step`,
   `assert_dialog_step`); a Git that is missing, too old or of unknown version means
   "install and restart", with nothing written first; refusals are typed in the
   project layer and explained by type.
8. **Wording.** New or changed EN/ZH text lives in
   `desktop/assets/locales/pending/work-items-*.json`; a rule-based scan
   (`crates/ui-egui/tests/locale_ids.rs`) forbids Git vocabulary in what the person
   reads; raw text only inside "Technical details".

## Already known — do not re-report, but do overrule if you think one is wrong

`/home/hyjing/Code/intgral/.dev/work-items-actions-evidence/final-review-deferred.md`
lists every P3 that task reviews left, the controller's rulings where a reviewer had
rated something P2, and two judgements awaiting your confirmation:

- **#179** — a Work Items read in a partial clone may fetch from the network on a Git
  that ignores `GIT_NO_LAZY_FETCH`. Controller: does not block #145 (the app never
  creates a partial clone, every write refuses one, no route offers these reads to an
  assistant yet); must be solved before the desktop command route of issue #154 opens.
- **#180** — an operation admitted before sign-out cannot release its billing
  reservation after it (the settlement credential is deleted); also a bridge-thread
  handoff race at exit. Controller: outside this branch; needs the account/billing
  owners.

Read the part of that file that concerns your seat. If you agree an item is P3, say
nothing. If you think an item is really P1/P2 **for the branch as a whole**, say so
with the sequence that makes it so. Out of scope and already filed: #156, #157, #159,
#160, #178 (a confirmed write takes about 30 s on Windows), #174 (a keyring test that
flakes under load), #64 (`solidcraft-ui-egui --lib` tests do not compile on the base).

## What to look for (all seats)

- An invariant above that holds inside each task but breaks across two of them
  (e.g. a path added by one task that does not go through a check added by another; a state added
  by one task that another task's reset does not clear; two tasks disabling the same
  control for different reasons where one re-enables it).
- A write that can start without passing the gate that its class of write must pass;
  a state from which the person has no way forward; a message that is untrue in a
  state that can reach it.
- Dead or duplicated machinery left by the integration (two helpers for one rule, a
  flag nobody reads) — report as P3 "simpler would do", briefly.
- Windows: path spelling, case, separators, file locking and replace-on-write
  assumptions in code that only has Linux test evidence. Real-window acceptance on
  Linux and Windows follows this review; name the things you most want exercised
  there.

## Evidence the controller holds for the head

Full suite on the head (project crate in both feature modes, the host test groups,
MCP, UI catalog/vocabulary/guard tests, account, clippy, CLI, wasm, the generated
bundle check, two headless-browser fixture sets, attribution incl. a full inventory
check, repository script tests, diff check): all pass; the whole host binary has
exactly three failures, all long-known and unrelated
(`nav_bridge::tests::each_frame_hands_the_view_the_motion_and_passes_the_preferences_on`,
`msaa_tests::a_fresh_install_starts_in_black_and_saved_preferences_keep_their_theme`,
`viewport_tests::fullscreen_bar_clears_native_chrome_and_undo_redo_keep_working`).
No real-window or Windows run exists for this head yet.

## Output

Under 45 lines:

1. **Verdict for your seat**: `merge-ready` or `not merge-ready`.
2. **Findings**, most severe first: `P1` (data loss, a write that happens although one of the owner's floors says it must not, a
   false claim to the person about their data), `P2` (a reachable wrong outcome or a
   dead end without one of those), `P3`. Each with `path:line` at the head, the exact
   sequence, what is written or shown, why the pieces together cause it, and the
   smallest remedy. Say for each whether it is reachable today or latent.
3. **Deferred items you overrule** (item → your rating → why), or "none".
4. **For another seat** (one line each), or "none".
5. **Real-window checks you most want** (up to five lines).
6. **What you did not cover** in your file list, honestly.

End with exactly one line: `FINAL <seat>: no open P1/P2` or
`FINAL <seat>: open P1/P2 remain — <one-line list>`.
