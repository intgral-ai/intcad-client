# Real-window retest of #145, round 2 — candidate fb34ac24

Shared by the Linux and Windows runners. Read after your dispatch file and before
`retest-final-common.md` (that file's order, rules and report format still apply).

## What changed since 11d9d68 (fix package W11, all reviewed)

- **R19 / #172 cancellation:** if the person switches to another design after
  confirming a delivery, undo or one-file restore but **before the write starts**, the
  operation is stopped and, on returning to A (Tickets or Files panel), A shows a notice
  that switching designs stopped the change, designs and history are unchanged, and how
  to confirm again. Only A's design and the same account show it; Dismiss, a new
  confirmation or an account change clear it. If the switch comes **after the write
  started**, the write finishes and A reloads by itself with the R18 result notice.
  To produce both: watch A's journal over ssh (`.git\intcad-work-items\journal` /
  `.git/intcad-work-items/journal` gets an entry when the write starts; the ref moves when
  it lands). Variant 1: switch to B immediately after Confirm (before any journal entry).
  Variant 2: switch to B only after the journal entry appears. Record which you got with
  the ssh facts and times. Never confirm the same operation twice without first checking
  the facts.
- **Save As during "Recording…":** Ctrl+Shift+S (and File › Save As) now refuse before
  the native picker opens while a write or reload owns the design; outside that, Save As
  opens normally and the chosen path is checked afterwards (a protected/held destination
  is refused, a safe copy elsewhere saves).
- **Quit right after Save:** the window closes by itself once recording (and any
  delivery/undo/restore write) has finished; record the time from the close click to the
  window disappearing. A second close click must never be needed.
- **Delivery notice** names the changed designs (EN "Changed designs: Box.sc.", ZH
  "涉及的设计：Box.sc。").

## Not failures (user decisions)

Inline technical labels on the goal review, history, Inspect and New Work Item form
("Local goal ref", "Goal commit reviewed", "Committed blob", "Draft base", reviewer
account id) belong to Plan 3 (`DEFERRED_KEYS`). Record the surface once as "deferred
(Plan 3)", not as a FAIL. Errors and refusals must still be plain (#162).

## Account steps (Part B) — how they work this round

- **Signing out:** you do it yourself with real input (account menu › Sign out) at the
  moment the case needs it. That is part of the action under test.
- **Signing in** needs the owner (a browser approval). Never handle codes or
  credentials. When you need a sign-in: open the account menu, press "Sign in with
  browser", expand "Use another device or browser", take a screenshot, and **stop and
  return to the controller** with: which account (A = the account signed in at
  deployment; B = a second account), what you will do right after, and the screenshot
  path. The controller relays the link to the owner and resumes you when the window
  shows the account.
- **Minimise sign-ins:** stage everything first, then batch. Plan the order so that one
  signed-out period covers S2, S4, S5, S6, S7/F13 and the signed-out halves of F3/F5,
  and a single sign-in as A follows (S3 re-enable, F3 explicit Recover, F5 results).
  F2 is the only case that needs account B; do it last, ask once whether B is
  available, and mark it BLOCKED if not. For F5 (sign out right after a confirmation),
  stage the three disposable confirmations in separate copies and run them in one
  signed-out period if the timing allows; otherwise one sign-in between them.
- Before every sign-out, write the case's "before" facts (refs, hashes, journal) to the
  report; after it, the "after" facts.
