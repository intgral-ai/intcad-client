# Final review of #145 at 635513f — controller rulings (2026-12-13)

Findings verbatim: `final-review-findings.md` (IDs A1-n, A2-n, Bn, Cn). All four seats:
not merge-ready. Rating rule used here: P1/P2 = a floor broken, data lost or hidden, a
false statement to the person, or a dead end, **reachable by a person who does not use Git
tools and without a crash in a millisecond window**; everything else is P3 and gets an
issue. Owner's instruction: keep the engineering simple.

## Taken — four fix packages, all cut from 635513f

| Package | Checkout / branch | Implementer | Items |
|---|---|---|---|
| F1 project layer | `intcad-client-work-items-actions` / `feat/work-items-f1` | Sol ses_d9316bd44ffehwZBxPicDtLjxg | A1-2; A1-3 + outside-operation half of A1-1 (one shared post-lock check); A1-5 + project half of C1 (setup self-heals / verifies the index); A1-11 (test first) |
| F2 host | `intcad-client-wi-p2t3` / `feat/work-items-f2` | Sol ses_d92c26a08ffegIIpObQAGC8DFe | B1; B2; B3 host half; A2-3 last sentence = C6 last sentence (recovery resolves the unverified status) + C16; A2-5; A2-6 (record of the final Save); A2-8 |
| F3 dialog + wording | `intcad-client-wi-botfix` / `feat/work-items-f3` | DeepSeek ses_d9373b720ffeZwXUoBTscYdnV7 | C1 window half; C8 + A2-10; C10 (push/推送, the two EN/ZH mismatches); C11 spelling + unused keys; C12 doc list |
| F4 page | `intcad-client-wi-r17c` / `feat/work-items-f4` | DeepSeek (new session) | C2; C3 (smallest truthful form); C4; C5; C14; C15; B3 page half |

## Not taken — rulings

- **A2-1 (rated P1) — by design, owner decision (a).** A project opened in this window
  earns one automatic recovery, used by the first signed-in person; it belongs to the
  checkout, not to an account (R23 ruling 1, tested with a different account). What never
  crosses an account switch is an admission earned by a *write* started under the old
  account — unchanged. Distinguishing "waiting for first sign-in" from "carried across a
  switch" adds machinery for the same outcome as closing and reopening the project.
  Told to the owner because their approved sentence "after an account switch … no
  automatic recovery" can be read more broadly.
- **A1-1 index half, A1-4, A1-6 — P3.** Need an outside Git tool staging a different
  version between a crash and recovery; a hand-made or older manifest that lists a design
  inside a records folder; or a second linked checkout recovering first (A's journal stays
  in A's private folder and is still recovered there; the stale-marker notice has its own
  Recover). Issues.
- **A1-7, A2-3 first half — P3.** Crash between two renames; account switch during a record
  that also fails verification (and an unreadable manifest on top). Issues.
- **A1-8 — P3, issue.** Read count grows with the number of items; the 250-call target was
  set and tested at project sizes of about a dozen items. Scale work, with #178.
- **A1-9 — taken after the F1 re-review** (the reviewer showed the sequence: recorded and
  delivered, it can never be undone or restored). One Windows-safe name rule for record
  and for undo / restore; in F1 fix round 2.
- **A1-10, A2-9, C11 duplicate identity button, C12 ledger coverage — P3.**
- **A2-2 — P3.** The app-wide owner slot serializes page-level writes (publication,
  recovery, record now); a Save during its own record is by design (the newest snapshot
  supersedes the queued one) and the project layer's writer lock and journals are what
  keep concurrent writers safe. No wrong outcome was shown.
- **A2-4 — stays P3 (R17a ruling), issue.** Needs a project whose folder is unreadable at
  the moment a write finishes; restart clears it.
- **A2-7 — stays P3.** Cost of the owner-approved simplification (d); legacy part
  follow-up only.
- **B4 — P3 for #145, bound into plan 2 tasks 6–7.** The desktop has no route that runs
  record commands yet (#154); the chat gate answers "not a command" before the sign-in
  rule for every account state, and nothing is written. The #154 route's end-to-end
  refusal test must enter at the live chat pump, not downstream.
- **C6 first two sentences, C7 — P3.** Composition of several blockers into one sentence;
  no false statement or dead end shown. For the new panel (plan 3).
- **C9, C13, C10 "Detached" / "Committed blob" — stay deferred to plan 3.** These are the
  ~45 `DEFERRED_KEYS` labels and the raw review reasons of the current panel's goal,
  history and change views, which the new panel replaces; plan 3's acceptance must end
  with an empty allow-list. **Owner decision point** (floor: no Git terms in the
  interface): recommended to keep the deferral rather than reword views that are about to
  be replaced; #145 merges to `develop`, not to `main`.
- **#179, #180** — no seat overruled the controller: they do not block #145.
