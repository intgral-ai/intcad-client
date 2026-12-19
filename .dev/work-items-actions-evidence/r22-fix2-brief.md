# R22 fix round 2/5 — release wherever authority still exists

Checkout `/home/hyjing/Code/intgral/intcad-client-wi-p2t3` only, branch
`feat/work-items-r22`, clean at `e710475f`. Same implementer as round 1; fence, private
target (`/home/hyjing/Code/intgral/.dev/work-items-r22-target`) and process as in
`r22-fix1-brief.md`. Logs `r22-fix2-*.log`; append "Fix round 2" to `r22-report.md`.

## Controller disposition of round 1

Rulings 2 (one hold at the desktop command door, no-credit classification), 3 (account
transition flags) and 4 (snapshot helper, exact MCP read outcomes) are accepted for
review as handed off (logs on clean SHAs; RED at `1225672` 3 failed, `64cd466` 1
failed, `d7ca658` 3 failed; final assistant 20, prefs 13, tickets 93, goal 117, record
89 (+1 ignored), read 10, mcp 8, account-native 19, wasm, inventory).

Ruling 1 was correctly stopped: a release after sign-out cannot be settled with what
the client has (sign-out deletes the operation's settlement credential; replay needs
the original installation and session binding). That part is now Client issue #180
for the account and billing owners and is **out of scope here**.

What remains in scope is the part of your own table where authority is still present
and the admission is nevertheless dropped without a release.

## Required

1. Every path that disposes of an admitted, unstarted request while the installed
   billing source is the one that admitted it must release exactly once through the
   existing helpers. From your table at `2450ebcd`:
   - the held queue at capacity (`lib.rs` ≈3767–3784): overflow replies but does not
     release;
   - early `admit_once` refusals (entry, async, multistep, capture, deadline, binding)
     that return before the stored-admission check that would release;
   - an already-admitted request that meets an early refusal in the preview copy
     (`agent_chat/mod.rs` ≈2830–2908);
   - anything else you find by searching for every site that drops, replaces or
     overwrites `req.admission` / a `ControlRequest` holding one.
   For each: a test that an admitted request taking that path ends with the operation
   terminal and one release, a never-admitted request is unaffected, a started one is
   not released, and nothing is released twice.
2. **Never release under the wrong account.** Today the helper "only calls the
   currently installed source" and "a replacement scope is not checked". After an
   account switch the installed source belongs to someone else. The helper must
   compare the admission's own account/scope with the installed source and, on a
   mismatch or an absent source, not call it. In that case nothing can be settled
   (issue #180); make the gap visible instead of silent: the person gets the existing
   recovery/unsettled notice if one exists for the bridge path that can be reused
   without a new wording sweep, and a single log line names the operation id. If no
   reusable notice exists, add the log line only and say so in the report. Test:
   admitted under X, switch to Y, refusal → Y's source is not called.
3. Update the disposal table in the report to the final state: path → authority →
   release / deferred to #180, with the test that covers each row.

Out of scope: journaling, credentials, server contracts, the sign-out flow itself,
anything in `account-native`. Do not change the order in which the desktop processes
account actions and lifecycle events.

## Tests first, checks, handoff

Tests-only commit, RED on that clean commit (first line of every log = SHA of a clean
committed tree), then the fix; SOURCES hashes last and alone. Same final check list as
round 1. Clean committed handoff; return status, commits, one-line test summary,
concerns.
