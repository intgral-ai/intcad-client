# R23 fix round 1/5 — signed out, nothing writes: not the observer, not a worker started earlier

Checkout `/home/hyjing/Code/intgral/intcad-client-wi-p2t3` only, branch
`feat/work-items-r23`, clean at `c67386a5`. Same implementer; requirements, fence,
private target and process as in `r23-brief.md`. Logs `r23-fix1-*.log`; append "Fix
round 1" to `r23-report.md`.

## Security task review at c67386a — what stands

Direct signed-out mutations are blocked: the gate precedes delegation, checkout
verification, forms and legacy `act`; unknown kinds fail closed; 39 read/navigation
and 43 write kinds match the page sources; the writer rule is the fail-closed one
(`record_writer_revoked`); the legacy store rejects blank Person accounts in every
person mutator; file pickers and immediate screenshots re-check; legacy part
follow-up, closure-autosave starts and screenshots pause; transitions keep drafts;
File → New Project still works signed out; a form opened from Tickets cannot confirm
after sign-out; the six-language line is accurate; tests drive the real `receive` on
both fixtures for every write kind with the byte/ref/index/config/private snapshot.

## Open findings (verbatim)

**P2 — Reachable today: automatic recovery writes signed out.** Open a Work Items checkout with an interrupted adoption journal or stale lock while signed out. Project-open admission survives without a writer; the Tickets observer can remove the lock/journal or restore index entries (`tickets.rs:528–550`; `tickets/work_items_record.rs:808–816,1145–1234`; `project/src/work_items/action.rs:2882–2909`). Preserve the recovery admission and defer consuming it until a writer exists, or explicitly exempt crash recovery from the byte-identity rule.
**P2 — Reachable today: legacy closure autosave can land after sign-out.** With a dirty saved design, mark a ticket Done signed in; let the frame spawn its autosave, then sign out before the worker writes. The captured `file.save` writes the design without consulting revocation (`tickets.rs:1910–1924,2448–2455`; `save_job.rs:200–222`). Bind this autosave to the initiating writer and serialize its write start with revocation. Already-admitted Work Items contribution/publication/recovery jobs likewise retain their existing completion semantics; do not interrupt a transaction halfway through.
**P3 — Reachable today: enabled Git-identity button while signed out.** Save a Work Items design with no Git identity; its failure notice renders an enabled “Set Git name and email” that posts `ticket_work_items_identity` and is refused. `GitIdentity.tsx` is gated, but `ErrorNotice.tsx:31–34,50–60` omits `identity` from its write actions (`WorkItemsView.tsx:414–419`; `work_items_record_tests.rs:1000–1010`). Include `identity` in that check.
**P3 — Reachable race: known refusal appears as an uncertain write.** Submit `ticket_work_items_create`, `_edit` or `_requirement_add` from stale signed-in UI after host revocation. The door rejects it before any write, but the form waits for its operation receipt and reports missing/uncertain after 10 seconds (`WorkItemDefinitionForm.tsx:65–96,119–131`; `WorkItemRequirementForm.tsx:25–46,79–84`). Correlate the door refusal with the operation request and settle it as refused.
**P3 — Reachable today: missing sign-in line in open Work Items subviews.** Sign out in history or comparison: the early returns bypass `readOnlyNotice` (`WorkItemsView.tsx:369–396`). Render it above those views too.
**P3 — Latent cross-project handoff.** If a queued legacy `ticket_comment` for A drains after B is activated under a signed-in account, a matching ID in B receives the comment; delayed setup/identity opens similarly resolve the current root (`tickets.rs:3355–3369,3633–3643`). Bind legacy IPC and deferred callbacks to the originating activation and writer.
Quality: the drift test compares quoted lowercase `ticket_*` literals in selected sources, not dispatch arms; it misses `goal_*`, non-matching literals and computed or delegated kinds. Signed-in acceptance is sampled, not a valid-payload matrix for every route.
Store writers without a signed-in requirement (UI import/capture helpers and App bookkeeping, no CLI/Assistant/MCP route): `take_in`, `record_parts`, `store_view`, `comment_view`, `attach_view`, `attach_round_picture`.

## Rulings

1. **Automatic recovery waits for a writer.** The owner's rule is that a signed-out
   window does not change the project. Recovery on open is a write. So: with no
   signed-in writer (same fail-closed rule as everywhere), the observer performs no
   recovery write of any kind — no journal replay, no lock removal, no index
   restore, no archive creation. The admission that project-open earned is **kept**,
   not consumed and not dropped, and is used the first time a writer exists for that
   root (sign-in in this window), exactly once, under the existing rules of the single
   entry point (`read_again` / `write_finished` / `project_opened|closed`; private
   fields; guard test). Until then the page shows, in plain words, that an earlier
   change to this project did not finish and that signing in lets IntCAD finish
   checking it (new EN/ZH keys in the signed-out overlay; no Git terms), the existing
   holds and save guards for that project stay in force, and reads keep working.
   Explicit Recover and every recovery decision are already writes at the door.
   Tests on a real fixture with (a) an interrupted adoption journal and (b) a stale
   lock: opened signed out → project byte-identical across many frames, page shows the
   line, save guard holds; sign in → recovery runs once and the page settles; sign in
   as a different account than the one that left the journal → state what happens and
   why it is right (the existing account-epoch rule applies to write-earned
   admissions, not to project-open ones — keep that distinction and test it).
2. **A write started for one writer never starts after that writer is gone.** The
   legacy closure autosave (and any other deferred or worker-backed write this task's
   gate admits: attachment import, screenshot/picture capture, part follow-up)
   captures the initiating writer and re-checks the fail-closed writer rule at the
   moment it would begin writing; if the writer is gone it does not write and reports
   the typed signed-out refusal. A transaction that has already begun writing is not
   interrupted (existing completion semantics for contribution / publication /
   recovery stay). Test the autosave race deterministically through a test gate at
   the worker's start, plus one sibling.
3. **Queued work belongs to the activation that queued it.** Legacy page messages and
   deferred callbacks (setup/identity opens, pickers) carry the project/activation
   they were issued for; if another project is active when they drain, they are
   refused before any lookup by id. Test A-queued / B-active with the same ticket id
   in both projects: B unchanged.
4. Page: `identity` joins the write actions in `ErrorNotice` (no enabled control the
   host refuses); the door's refusal settles a waiting create/edit/requirement form as
   **refused, nothing written** immediately — never "uncertain" (correlate by the
   form's operation id); the sign-in line shows in history and comparison subviews
   too.
5. Drift test by construction: enumerate the dispatch itself (one table that the
   dispatch matches on, so a kind cannot be handled without being in the table; or a
   test that walks the `match` arms from the source with a parser-free but arm-exact
   scan including `goal_*` and delegated modules) and fail on any kind the page
   sources can post that the table lacks. Add a signed-in valid-payload acceptance row
   for every write kind (a table-driven test may share fixtures).
6. The six store writers without a signed-in requirement: for each, state the callers
   and prove by test that every caller path is behind the gate or the re-check of
   ruling 2 when signed out; if one is reachable signed out, gate it.

## Tests first, checks, handoff

Per ruling: tests-only commit, RED on that clean commit (first line of every recorded
log = SHA of a clean committed tree), then the fix; regenerated bundle in its own
commit; SOURCES hashes last and alone. One host suite per cargo invocation. Final
checks as in `r23-brief.md`, including `assistant_web::work_items_record_tests` and
the recovery guard test (ruling 1 touches the entry point: keep the guard meaningful),
and the whole host binary once with failures listed by name (expected: the three
long-known ones and the two base failures named in `r23-brief.md`). Clean committed
handoff; return status, commits, one-line test summary, concerns. If a ruling cannot
be met inside this scope, implement the safe subset, do not weaken a test, and report
precisely what remains.
