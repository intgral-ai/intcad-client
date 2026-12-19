# Plan 3 Task 11 — L3 extra review (opening the production in-app Assistant write route)

Read-only, committed SHAs only in `/home/hyjing/Code/intgral/intcad-client-work-items-t2fix`
(`git diff aa37afbc 5d0f12d1` for context; focus `git diff 2adcee65^ 5d0f12d1` and the enablement
merges `6b3d7de9`, `7078102a`). No builds, tests, edits, git state changes, GitHub writes or
subagents. You are the security / invariants seat; another reviewer covers task conformance.

Threat model: an assistant (or a prompt injected into a document it reads) tries to make the
project record something the person did not confirm, or to act after the person left. Inputs as
in `…/p3t11-review-brief.md`, plus `…/p3-final-review-brief.md` section "Notes for the Task 11 L3
review" (scope token on `Git` handles; token-less handles treated as non-window; scratch merge
objects).

## Check, adversarially
1. **Admission boundary:** can any record write (create, edit, comment, check, link, Decision,
   integrate, cancel, publish, close, deliver, save adoption) reach its first durable effect
   (object in the project store used by a ref, ref update, checkpoint record) without a live,
   matching admission — via a fresh `Git` opened on another thread, a clone made before the scope,
   a queued callback that runs after the scope ended, a retry, a recovery path, a batch / script
   nesting, or a tool that is not on the exact list?
2. **Readiness spoofing:** can the page, a stale page instance, the bridge or the assistant make
   `workItemsReady` true (or bypass it) without a real, activated human panel for the bound goal
   in this window and account?
3. **Cross-account / cross-goal:** can an admission, lease, inbox generation or result for goal G
   or account A be reused for goal H or account B?
4. **Evidence writer:** can the assistant's goal delivery run with a waiver it made itself, with no
   confirmed requirement, on a tree other than the measured one, or after the destination moved?
5. **Fail-closed defaults:** every new branch on error / missing state refuses.

Output: **Blocking** (a path reachable without Git tools or a millisecond crash window that lets
the assistant write what no person confirmed, or write after sign-out / account switch / page
close) / **Checklist** / **Simpler**, `path:line` at `5d0f12d1`, under 18 lines, then exactly one
line `FINAL P3T11-L3: no open blocking P1/P2` or `FINAL P3T11-L3: blocking P1/P2 remain — <list>`.
