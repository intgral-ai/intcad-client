# F6 — four small closing fixes from the seat A2 and C confirmations of F5

Owner's standing instruction: keep the engineering simple. Four items, each the size of
its sentence. Everything else the two seats raised was ruled P3 (see
`final-review-rulings.md` / `final-review-deferred.md`).

## Where

Checkout `/home/hyjing/Code/intgral/intcad-client-wi-p2t3` (free again; the actions
worktree is running the formal suite on 7ce7bf6 and must not be touched). Create
`feat/work-items-f6` at `7ce7bf6f5aa69630690b645099d13231d516cd10`
(`git switch -c feat/work-items-f6 7ce7bf6f5aa69630690b645099d13231d516cd10`; the
checkout is clean). Target `/home/hyjing/Code/intgral/.dev/work-items-r22-target`
(it will rebuild — that is fine), `CARGO_BUILD_JOBS=4`,
`--manifest-path desktop/Cargo.toml --locked --offline`. Page fixture base:
`/home/hyjing/Code/intgral/.dev/work-items-actions-evidence/browser-final/` (shared +
f3 + f2 + f5 patches) — copy it to a private folder if you need to change it and hand
back a patch relative to it.

## Items (findings verbatim, then the ruling)

1. **Seat C — "P2 — Open-task guidance is a dead end. `work_items_publish_open_task`: File → Open (`toolbar.rs:730–734`) can open another copy, and Tickets can launch a contribution in a new window (`tickets/contribution.rs:512–528`). Neither releases the task in the original folder. `action.rs:696–702,870–877` then refuses it as open in another copy."**
   Ruling: the sentence must not promise a route the app does not have. Find out from the
   code whether anything in the app makes the task no longer open in this window (closing
   the design? opening another design of the same project? something else) and whether
   publishing then succeeds. If there is such a route, name it in plain words. If there is
   not, say only what is true: this task is open in this window, so the compared result
   cannot be published to it here — and stop there (no instruction). EN and ZH, same key,
   no Git vocabulary ("branch", "checkout" and the like are refused by the scan).
2. **Seat C — "P2 — A safe filename can get the rename warning. `save_job.rs:410` maps every path refusal to `work_items_saved_design_name`; `action.rs:1260–1286,1508–1516` checks the entire relative path. … renaming `Box.sc` inside a folder named `A:B` cannot help. Say to save under a different name or in a different folder."**
   Ruling: reword the same key so it is true for a file name and for a folder name, EN and
   ZH, e.g. "The design was saved, but its name or the name of a folder it is in cannot be
   kept in version history because it would not open on every computer; save it under
   another name or in another folder." Keep it one sentence; no Retry (unchanged).
3. **Seat C — "P2 — Definition can still be submitted twice. `WorkItemDefinitionForm.tsx:75–93,100–105,136–146` and `WorkItemsView.tsx:407–415`: while a request is waiting, rather than timed out, Back can unmount the form and discard the request. Reopen and submit while the first result is outstanding; a new request ID can create a second item on the same base. Block Back while waiting, and keep request identity across a reread until its outcome is resolved."**
   Ruling: taken as written — the header Back is withheld while a create/edit is waiting
   exactly as it is while uncertain (you restored that for the uncertain state), and the
   pending request id survives a reread until a matching receipt or a verified reread
   settles it. Page scenario: submit, press Back while waiting → not possible; receipt
   arrives → form settles, Back available; no second submission with a new id while the
   first is outstanding.
4. **Seat A2 — "P2 — Record now can still get stuck on “Check and recover.” `src/save_job.rs:851–859,975–977`: Record now stores no design path. If recovery verifies its landed journal but the follow-up status read briefly fails, the journal is already gone and later successful Checks have no `Cleaned` outcome; each leaves the same warning. Retain the verified checkout-wide outcome for the next check, and cover this case alongside the named-Save test."**
   Ruling, simplest truthful form: for a checkout-wide (no path) unverified record, a
   Check that finds no journal left settles from the checkout itself, with or without a
   `Cleaned` outcome in this pass — status read with no tracked saved change left and a
   stable tip → recorded; tracked saved changes still present → saved, not recorded, with
   its normal action; a read that fails → the retryable "could not check" warning (never a
   blind clear). No stored outcome needed. Test next to the named-Save one: first Check's
   status read fails, second Check settles.

5. **Seat A1 — "P2 — a failed definition read can unlock an unverified submission.** `store.rs:658–674,717–724` returns successful discovery with per-item read errors; `panel.rs:2445–2456` still advances `readVersion` in the create view because there is no selected detail. Refresh after an unverified create can therefore unlock Submit while the possibly created item is still unreadable (`desktop/packages/assistant-web/src/tickets/WorkItemDefinitionForm.tsx:79–105`). Advance the counter only once the relevant definitions were verified, or settle that request from its own verified receipt."**
   Ruling: the simpler of the two — the reread counter advances only for a read in which
   every item definition was read without error (a partial discovery leaves it where it
   was; the form stays waiting/uncertain and Refresh can be tried again). Host test:
   one unreadable definition → counter unchanged; next clean read → advances.

## Process and checks

Per item: tests-only commit (host or page scenario), RED on that clean commit, then the
change; bundle in its own commit; `desktop/SOURCES.tsv` hashes last and alone. First line
of every recorded log = SHA of a clean committed tree, last line `EXIT=<n>`; logs
`f6-*.log`, report `f6-report.md` (final EN/ZH of the two sentences). One host suite per
cargo invocation: `record_`, `tickets_`, `assistant_web::goal_tests`,
`assistant_web::work_items_record_tests`; ui-egui `locale_ids`, `notice_words`,
`web_text_order`; `page_error_summary`; bundle `--check`; shared fixtures via
`WI_BROWSER_FIXTURES=<private copy of browser-final> run-browser.sh`; `r23-browser.mjs`,
`f2-browser-activation.mjs`, `f5-f4-browser.mjs`, `f5-browser.mjs` (export `CHROMIUM` as
`run-browser.sh` does); whole host once, failures by name (exactly the three long-known
ones expected). No subagents, other checkouts, push, merge, CI, GUI or intcad-e2e; never
hand-edit `dist/`; do not edit the shared fixtures.
