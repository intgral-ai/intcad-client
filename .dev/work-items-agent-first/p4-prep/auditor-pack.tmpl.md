# INT-1549 auditor pack — Work Items panel UX verdict (template)

Auditor: the **product owner** (INT-1549). This pack is prepared by the controller from
engineering and blind evidence; it contains no private pass criteria, fixture internals or
engineering diagnostics. Fill nothing in the auditor columns — they are the owner's.

## Candidate

| Field | Value |
| --- | --- |
| Client SHA (reviewed) | `TBD` |
| Branch / reviewed PR | `TBD` |
| Engine pin | `TBD` |
| Assistant pin | `TBD` |
| Linux package / artifact SHA-256 | `TBD` |
| Windows MSI SHA-256 / installed exe SHA-256 | `TBD` |
| Run IDs (Linux / Windows) | `TBD` |
| Evidence location (local) | `.dev/work-items-agent-first/evidence/p4/<sha>/<run>/` |
| Date prepared | `TBD` |
| Prepared by | `TBD` |

## Build identity, scope and limitations (state plainly)

- What each platform build is (Linux direct binary; Windows MSI, release or GUI-only —
  say which) and how it was identified.
- Locale(s) and states covered; anything not exercised.
- Known limitations recorded, not fixed here: internal builds that saved
  `part_tickets: false` are indistinguishable from an explicit off and stay hidden after
  upgrade; Linux launcher clears settings on restart, so saved-choice persistence is
  verified on Windows only; single-primitive designs only, automated checks limited to
  volume and envelope (#156, #160); any item blocked for a missing prerequisite.
- A GUI-only MSI is not a release package; label it.

## Results — one row per platform and §8 item

`Eng` = engineering pass, `Blind` = participant result, `Shots` = 1–3 representative
screenshot IDs (not links to raw local files), `Words` = unedited participant quotes,
`Issues` = open issue links. Missing evidence is marked “missing”, never inferred.

| §8 item | Linux eng | Linux blind | Linux shots | Windows eng | Windows blind | Windows shots | Participant words (both) | Open issues |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| 1. Goal with two requirements | | | | | | | | |
| 2. Partial confirmation | | | | | | | | |
| 3. Find, choose and resume | | | | | | | | |
| 4. Explain delivery and undo | | | | | | | | |
| 5. Explain and recover failed save | | | | | | | | |
| 6. No technical text | | | | | | | | |
| 7. Primary action discoverability | | | | | | | | |
| 8. Wheel, keyboard and text verdicts | | | | | | | | |

## Auditor verdict (owner only — leave blank)

| Platform | Item | Auditor verdict | Notes |
| --- | --- | --- | --- |
| Linux | 1 | | |
| Linux | 2 | | |
| Linux | 3 | | |
| Linux | 4 | | |
| Linux | 5 | | |
| Linux | 6 | | |
| Linux | 7 | | |
| Linux | 8 | | |
| Windows | 1 | | |
| Windows | 2 | | |
| Windows | 3 | | |
| Windows | 4 | | |
| Windows | 5 | | |
| Windows | 6 | | |
| Windows | 7 | | |
| Windows | 8 | | |

## Final verdict block (owner writes this; no one else may)

```
Verdict:
Candidate SHA:
Date:
Owner rationale and issue links:
```

## Rules for the controller

- Do not pre-fill or suggest the verdict, and do not summarise it as agreed before the
  owner writes it.
- If any required item lacks a valid pass, say so and recommend withholding acceptance
  with a corrected candidate and bilateral rerun of affected items.
- Keep raw screenshots and local paths out of this pack; reference sanitized evidence IDs.
  The owner may ask to see raw evidence locally.
- After the verdict, the Tickets default is a separate product-owner decision; do not
  bundle it into the UX verdict.
- If the owner requests changes: return findings to issues, repeat affected acceptance on
  both platforms (including dependent items 6–8 when relevant), and issue a new pack for
  the pinned new candidate.
