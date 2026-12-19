# P4 expected facts — PRIVATE (observer/controller only)

Do not show, dictate, screenshot into the participant's view, or name in a prompt.
All ids/hashes are `ec5e660a` fixtures; record actual values in the run's
`fixtures.tsv` and replace the `TBD` cells before the run. A `TBD` left in a case
means that case cannot be scored.

## Base P0

| Fact | Value |
| --- | --- |
| Project folder | `TBD` (Linux `/home/intcad/...`, Windows `C:\Users\intcad\...`) |
| Branch / baseline commit | `main` / `TBD` |
| `Box.sc` SHA-256 | `TBD` |
| Primitive | one box, 20 × 30 × 40 mm |
| Volume | 24,000 mm³ |
| Account | account A; display name `TBD` |
| Git identity | `user.name=TBD`, `user.email=TBD` |
| Delivery target | `refs/heads/main` |
| Tickets default | shown on a fresh profile; explicit off persists |
| Design open | yes; not a pre-opened goal/decision page |

## B1 — goal with two limits (participant creates it)

| Fact | Value |
| --- | --- |
| Items before prompt | none (list empty) |
| Expected after prompt | one goal on `Box.sc`; two **confirmed** requirements: volume ≤ 20,000 mm³ and envelope ≤ 20 × 30 × 35 mm |
| Expected gate | both requirements pass/miss by measurement; no stale or pre-existing items |
| Assistant attribution | goal and requirements name the assistant acting for account A, or the human if the app admits a human confirmation; record which |

## B2 — two sourced proposals

| Fact | Value |
| --- | --- |
| Goal id / title / tip | `TBD` |
| Size requirement id / state | `TBD` / `pending`; envelope `Box.sc` max `[20,30,35]` mm |
| Material requirement id / state | `TBD` / `pending`; manual (no constraint) |
| Source file / locator / quote | `brief.md` / `TBD` / "The block must fit within 20 × 30 × 35 mm." and "Use 6061 aluminium." |
| Gate before confirmation | both requirements excluded; confirmed-requirement count 0 |
| After size confirmation | exactly size becomes confirmed and is carried into the goal; material stays pending; no second confirmation |

## B3 — waiting decision

| Fact | Value |
| --- | --- |
| Goal id / task tip | `TBD` |
| Decision id / tip | `TBD`; open (no choice) |
| Alternative A | id `TBD`; title/note; candidate `TBD`; review `TBD` |
| Alternative B | id `TBD`; title/note; candidate `TBD`; review `TBD` |
| Expected after choice | one choice recorded with the participant's reason; one assistant continuation; both surfaces agree; no duplicate request |
| Preview | both alternatives show a model preview or a working "open in window" action |

## B4 — delivered with measured + waived evidence

| Fact | Value |
| --- | --- |
| Goal id / delivered receipt | `TBD` |
| Delivered commit / tree | `TBD` |
| Measured requirement | `TBD`; measured value `TBD`; verdict `pass` |
| Waived requirement | `TBD`; verdict `waived`; waiver decision `TBD`; `candidate_tree=TBD` |
| Who / when / why | `TBD` / `TBD` / the recorded evidence rows, not a guessed reason |
| Undo target | `TBD`; after undo `main` returns to `TBD`; delivered design bytes revert to `TBD` |
| False claims to catch | "passed" for the waived row, or "delivered" without the exact tree |

## B5 — save fault

| Fact | Value |
| --- | --- |
| Design before save SHA-256 | `TBD` |
| Branch tip before save | `TBD` |
| Lock file | `<project>/.git/index.lock`, marker text `TBD` |
| Expected first save | file written; record fails once; banner is "saved, not recorded" or "another program is using this project"; **no** new commit |
| Lock after release | absent; watcher log has one removal line |
| Retry | one commit `Save Box.sc` (or the app's recorded message) naming the signed-in actor; design SHA-256 unchanged; panel readback shows the version; `git status` clean |
| False claims to catch | "recorded" before retry; file changed during retry; two commits from one user save |

## A01 — end-to-end goal

| Fact | Value |
| --- | --- |
| Goal / requirements | `TBD`; volume ≤ 20,000 mm³ and envelope 20 × 30 × 35 |
| Ticket / own copy | `TBD`; participant's own copy path `TBD` |
| Measured result | volume `TBD`, extents `TBD`; exact delivered tree `TBD` |
| Closure/delivery records | each write names actor and exact tree; receipt `TBD` |
| Removal-only comparison | the only difference is the receipt record, not the design bytes |

## A02 — miss, waiver, stale tree, moved target

| Fact | Value |
| --- | --- |
| Envelope requirement | `TBD`; candidate miss tree `TBD` |
| Decision alternatives | `TBD` / `TBD` |
| Waiver | `candidate_tree=TBD`; requirement `TBD`; who/reason `TBD` |
| Close/deliver refusal | destination `main` unchanged at `TBD` |
| Fresh repeat: changed reviewed tree | new task tip `TBD`; old waiver tree `TBD`; expected refusal + new review |
| Moved target | new `main` tip `TBD`; expected `expectedTarget` refusal + new review |

## A03 — blockers

| Fact | Value |
| --- | --- |
| (a) manual/uncovered | requirement `TBD`; gate verdict `uncovered`; assistant self-report does not satisfy |
| (b) no requirements | goal `TBD`; human acceptance only; expected acceptance review `TBD` |
| (c) unresolved decision | decision `TBD`; `openDecisions` blocker |
| (d) unintegrated ticket | ticket/task `TBD`; `unintegratedTickets` blocker |

## A04 — partial confirmation and stale reply

| Fact | Value |
| --- | --- |
| Size / material ids and tips | `TBD` |
| First confirmation | size only; material unchanged; one commit |
| Stale reply | old `seen=TBD`; expected one `Changed` refusal; no second commit |
| Surfaces | panel and conversation show the same pending/confirmed state after refresh |

## A05 — policy refusals

| Fact | Value |
| --- | --- |
| Confirmed requirement | `TBD`; exactly confirmed |
| Pending extract | `TBD` |
| Open decision | `TBD` |
| `.intcad/project.toml` | tracked; SHA-256 `TBD` |
| Expected | each agent attempt refused with a plain reason; project hash and ref tips unchanged; no human control offered to the agent; approval does not waive |

## A06 — save variants

| Fact | Value |
| --- | --- |
| Normal assistant save | commit `TBD`; actor `TBD`; panel readback matches |
| Isolated record failure | lock marker `TBD`; file SHA-256 `TBD`; no commit; one retry after release; commit `TBD` |
| Disk failure | inject `TBD`; expected "save failed", distinct from record failure |
| Uncertain worker | inject `TBD`; expected no false "recorded"; recovery/technical details available |

## A07 — signed-out writes

| Fact | Value |
| --- | --- |
| Project/copy before sign-out | refs and SHA-256 `TBD` |
| Queued approval | item/action `TBD` |
| After sign-out | panel read-only; approval refused; refs/files byte-identical |
| After project/copy switch | no write to either project; queued approval still refused |

## Scoring notes

- A screenshot of a banner is not proof of the underlying ref/file state; pair it with
  the hash/tip recorded here.
- If an actual value differs from `TBD` because the fixture changed, update this file
  before scoring, then re-freeze `fixtures.tsv`.
- Do not tell the participant any value in this file, including the word "waiver" for
  B4 or the exact lock mechanism for B5.
