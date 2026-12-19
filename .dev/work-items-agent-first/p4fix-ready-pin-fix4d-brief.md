# Assistant Work Items route — batch 4d (closing fix: a blocked design switch)

Same rules as the earlier ready-pin briefs (`p4fix-ready-pin-brief.md` … `p4fix-ready-pin-fix4c-brief.md`): worktree
`/home/hyjing/Code/intgral/.worktrees/client-154-ready-pin`, branch `fix/work-items-ready-pin`, head `1f32099d` (clean,
pushed as PR #266 — add commits, never amend or rebase). Logs
`/home/hyjing/Code/intgral/.dev/work-items-agent-first/evidence/p4fix-readypin4d-{red,green}-<short sha>.log`: first line the
full SHA, second `--- dirty: 0`, last line exactly `EXIT=<n>`, each sub-step's `--- <name> EXIT=<n>` as in your 4c log;
RED runs every new test by name on a clean commit. GREEN contains: the new tests, `goal_tests`,
`work_items_record_tests`, `window_work`, every `desktop/packages/assistant-web/tools/work-items-browser/check-*.mjs` once,
`build.mjs --check --mastra /home/hyjing/Code/intgral/.dev/work-items-tickets-evidence/mastra`, the wasm check,
attribution. Rust from `desktop/`: `direnv exec . build-env cargo test -p solidcraft <filter>`. No push, CI, GUI, VMs, other
checkouts or subagents.

Floors: no Git terms, ids, paths or raw (English-only, technical) errors in normal UI text — technical detail only in a
folded, copyable area; never tell the person something untrue (a design "did not open" when it is open, "done" when it
was not); no dead end; nothing written on refusal.

## Scoped L3 re-check 2 of 1f32099d — Request changes (both are from 4c's `open_tab` change)
1. `documents.rs:561–569,607–608` + `file_load.rs:1161–1198`: when the switch is blocked, `open_tab` has **already
   inserted a background tab**, returns a raw English error, and the loader then **continues against the previously
   active design and reports success**. Files panel, recent designs and delivery reloads share this path.
2. `dispatch.rs:1741–1753` + `documents.rs:561–569`: a blocked contribution switch reports "its design did not open"
   although the tab exists, and the recovery words tell the person to reopen a copy that is already open.
Other callers the reviewer listed (check they still behave and show plain words): import / new design / new tab busy
precheck (`documents.rs:627,660,683`); Home samples and synchronous prepare-open (`home.rs:536`, `documents.rs:708–709`).

## Do (the reviewer's simpler design)
- In `open_tab` (`documents.rs` ≈550–572) **check whether the switch is allowed before inserting the tab**. If it is not,
  insert nothing and return a refusal that carries an **existing localized, retryable** phrase key (find the words the app
  already uses when a switch is blocked, e.g. unsaved changes / busy; add a new string only if none fits — pending
  overlay en+zh + `SOURCES.tsv`).
- Propagate that refusal through `adopt` and the loader (`file_load.rs` ≈1161–1198): the load ends as **not opened**,
  shows the localized words (technical detail, if any, only in the existing folded details), and never reports success
  or acts on the previously active design.
- The Work Items contribution path (`dispatch.rs` ≈1741–1753) then truthfully says the copy could not be opened **now**
  and can be retried, with nothing left half-open; no `CopyTransition` is recorded (4c behaviour stays).
Tests first (native harness, real paths): (a) a blocked switch from the Files/recent path → no new tab, plain localized
refusal, the active design unchanged, no success notice; (b) a delivery reload while the switch is blocked → the same,
and the delivery's own result stays truthful; (c) the Assistant's contribution-copy open while the switch is blocked →
no tab, the plain retryable refusal, no transition, the turn's later calls unaffected; (d) unblocked opens still work
(one existing happy-path test per caller is enough).

## Return (≤ 10 lines)
Commits; RED/GREEN log paths with last lines; what changed (file:line); the phrase key used; `Simpler alternatives:`.
