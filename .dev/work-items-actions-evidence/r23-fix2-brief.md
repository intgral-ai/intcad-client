# R23 fix round 2/5 — page callbacks belong to the project that queued them; a refusal never contradicts a write that landed

Checkout `/home/hyjing/Code/intgral/intcad-client-wi-p2t3` only, branch
`feat/work-items-r23`, clean at `fe82481e7b0e45659b38fc676f9264f194ddaaea`. Same
implementer; requirements, fence, private target and process as in `r23-brief.md`.
Logs `r23-fix2-*.log`; append "Fix round 2" to `r23-report.md`. Keep it small.

## Scoped security re-review at fe82481 — what stands

Automatic recovery: ADDRESSED — no signed-out replay, lock removal, index restore or
archive creation through open, observation, refresh, retry or Inspect; the
project-open admission survives `read_again`, scans and account changes, is spent
once by a writer, retired on close/replacement; A's write-earned admission is never
usable by B; the entry-point guard is unchanged. Git identity button, read-only
subviews: ADDRESSED. Writer sessions have distinct identity per writer; pickers,
pictures, parts and autosave carry them; unknown kinds are refused in both account
states; no handled kind lost; R22 files untouched; the adapted stale-Inspect test is
legitimate; the six-language strings are accurate.

## Open findings (verbatim)

**P2 — Reachable race: closure save can start writing after revocation.** Pause the worker after `may_start()` returns true but before `copy.execute`; sign out, then resume. The old writer’s design save proceeds. Move the revocation/start handshake to the first filesystem mutation and let only an already-started transaction finish. The current test parks before the check (`save_job.rs:226–235`; `tickets_signed_out_tests.rs:172–193`).
**P2 — Reachable race: queued edit resolves against the next project.** Queue a second field save behind one awaiting its answer in A; let B’s state arrive with the answer and a matching ticket ID. `hear` installs B before draining the callback; `save` uses B’s revision and `post` uses B’s token, so the old edit writes B. Delete/decline Undo has the same late-token problem. Capture activation when queuing or creating the callback and reject stale work before lookup (`tickets/steps.tsx:33–39,82–103`; `host.ts:1136–1141,1183–1189`).
**P2 — Reachable with outstanding picture work: project switching revives retired work.** Observe A’s pending pictures signed out, switch to B and sign in, then return to A. Root changes clear all three seen sets; the replacement writer can write attachments, goal pictures and associated events for A’s retired requests. Keep retirement keyed by checkout and request across tab switches (`tickets.rs:349–355,2501–2524`).
**P3 — Latent replay: a landed write can appear refused.** Record request R signed in, let another same-family request replace its visible receipt, then replay R signed out in the same context. The new refusal can settle R as refused despite its cached recorded outcome. Suppress synthesized no-write outcomes for previously admitted IDs and prefer authoritative cached outcomes (`tickets.rs:3044–3056`; `desktop/crates/project/src/work_items/panel.rs:1853–1885,1908–1937`; `tickets/WorkItemDefinitionForm.tsx:66–74`).
**P3 — Latent same-path replacement; reachable misleading recovery copy.** Replacing A in place leaves the activation unchanged even after checkout retirement; an old identity form can write the replacement’s Git config. Bind activation to verified checkout identity (`tickets.rs:369–377,403–410`; `tickets/work_items_record.rs:919–946`; `new_project_baseline.rs:277–286`). Separately, an unreadable journal directory sets the waiting flag without proof of interruption, and the line can persist after sign-in while scanning is deferred; separate unreadable from confirmed interruption and condition the line on current writer absence (`tickets/work_items_record.rs:1137–1149,1205–1210`; `tickets/WorkItemsView.tsx:370–373`).
Quality gaps: no post-check save race test; no browser callback handoff test; no successful third-result IPC launch/import row (accepted: needs a native editor; covered in the real-window run).

## Rulings (controller read `save_job.rs:218-262`, `tickets.rs:344-358,2499-2526`, `steps.tsx:28-104` at fe82481)

1. **Page callbacks (second P2): accepted — fix.** A queued field save, and any
   callback that posts later (the delete / decline Undo toast, which lives for
   seconds; any other `ask`/`post` created in one render and fired later), captures
   the host activation when it is queued or created and is dropped without a lookup by
   id if the activation has changed when it fires; the person sees the existing plain
   "this no longer belongs to the active Tickets session" line or nothing for a toast
   action, never a write. Do it once in the helper that queues/posts, not per call
   site, and audit `desktop/packages/assistant-web/src/tickets/**` for other late
   posts (list them in the report). Browser test in the private fixture: A queued
   save + B state with the same ticket id → no post carrying B's token for A's edit;
   Undo toast created in A, clicked in B → nothing posted.
2. **Replay (first P3): fix — it touches a baseline.** "Never claim nothing changed
   when that cannot be verified": the door must not synthesize "refused, nothing
   written" for an operation id whose outcome the host already holds. A refused
   replay of a known id answers with the authoritative cached outcome (or, if that is
   not available at the door, with the neutral signed-out refusal that makes no claim
   about what was written and does not settle the form as "not written"). Test: R
   recorded signed in, receipt displaced, R replayed signed out → the page never
   shows "not written" for R.
3. **Recovery line (second P3, reachable half): fix.** The "sign in to let IntCAD
   finish checking" line shows only while (a) no writer exists and (b) an interruption
   is confirmed (a journal or stale lock was actually read). An unreadable private
   folder shows the existing "cannot be read" wording, not the recovery line, and
   never sets the waiting-for-writer fact. After sign-in the line is gone on the next
   state even if the scan is still deferred. Tests for both.
4. **Same-path replacement (second P3, latent half):** bind the activation to the
   verified checkout identity (the `RootKey` the recovery work already maintains) if
   that is a local change; if it is not, leave it and say exactly why in the report.
5. **Closure save after the check (first P2): not accepted as a defect — pin it.** The
   worker's `may_start()` immediately before `copy.execute` is the point at which the
   write begins; a sign-out that arrives after it meets an already-begun write of the
   person's own design, which ruling 2 of round 1 deliberately lets finish. Making
   sign-out wait for disk I/O would block the window (a confirmed write takes ~30 s on
   Windows, issue #178) for no observable difference in outcome. Add the test the
   reviewer asked for with the intended result: parked after the check, revoked,
   resumed → the design save completes, is reported truthfully as saved, no record is
   made under the departed writer, and nothing else writes. If the code between the
   check and the first byte can do anything other than that one design save (a second
   file, a record, a ticket event), stop and report it — that would change this ruling.
6. **Picture work revived by a project switch (third P2): not accepted as a defect —
   document it.** These requests (a ticket or comment that wants a view, a closed
   round missing its picture, part follow-up) are stored in the project and are not a
   person's pending decision; the owner's rule is that nothing is written while signed
   out, and that holds. When a signed-in writer exists and the project is shown, the
   App completes them — after a tab switch exactly as after closing and reopening the
   app. No code change. State in the report, in one paragraph a product owner can
   read, when such bookkeeping runs and under whose session, and make sure the test
   names and comments do not promise more than that ("retired" within one activation,
   not for ever). If any of these writes is attributed to a named person rather than
   to the App, say so — that would change this ruling.

## Tests first, checks, handoff

Per ruling: tests-only commit, RED on that clean commit (first line of every recorded
log = SHA of a clean committed tree), then the fix; regenerated bundle in its own
commit; SOURCES hashes last and alone. One host suite per cargo invocation. Final
checks as in `r23-brief.md`; whole host binary once at the end with failures listed by
name against the expected five. Clean committed handoff; return status, commits,
one-line test summary, concerns.
