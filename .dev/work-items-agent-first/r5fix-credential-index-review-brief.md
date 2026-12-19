# Review brief — PR #287 credential index (`a79f3725..9ab932ad`), read-only

Committed code only: `git -C /home/hyjing/Code/intgral/.worktrees/client-286-credential-index show|diff|log`,
`git show 9ab932ad:<path>`; `gh pr view 287 --repo intgral-ai/intcad-client`, `gh issue view 286 …`. No edits, builds,
pushes, GitHub comments, subagents, VMs or GUI. Never print a secret value.

## Context
IntCAD desktop app; `desktop/crates/account-native/src/credentials.rs` keeps account/billing credentials in the OS
keychain (keyring crate 3.6: Windows Credential Manager, macOS Keychain, Secret Service). Diagnosis with file:line and
real-window evidence: `/home/hyjing/Code/intgral/.dev/work-items-agent-first/evidence/r5diag-signin.md`; issue #286. The
implementer's brief: `/home/hyjing/Code/intgral/.dev/work-items-agent-first/r5fix-credential-index-brief.md`. Logs:
`…/evidence/r5fix-index-red-cc0f67f5.log` (EXIT=101, 4 new tests fail), `…/evidence/r5fix-index-green-9ab932ad.log` (EXIT=0;
its "windows_typecheck EXIT=0" line is a **skip** — the msvc target is not installed).
The fix: index stored as comma-separated keys in `credentials/index/chunk/<n>` (≤ 900 ASCII bytes each, keys limited to
`[A-Za-z0-9/_-]`), committed by `credentials/index/head` (count + SHA-256) written last; old tail chunks deleted before
the head write; torn/malformed state reads as unavailable and refuses writes/cleanup; legacy newline-joined
`credentials/index` is read, merged and migrated on the next index write; sign-out/account change/clear remove both forms.
No pruning of per-operation credentials.

## Two separate conclusions
**Task review (Spec + Quality):** does it fix #286 for real stores (not only the test wrapper) — e.g. are there other
values that can exceed 2560 bytes as UTF-16 or contain newlines; is the key alphabet restriction true for every key the
crate writes (a rejected key must not lock the session); is migration correct when the legacy value cannot even be read
back on Windows (it was never written past the limit — what state is a user in who already hit the failure: locked
store, partial index?) and does such a user recover by signing in again; simplest correct change; tests meaningful.
**L3 (invariants):** (a) crash consistency — enumerate the write order (chunks, tail deletion, head) and say for a crash
at each point whether the next start is usable, fails closed, or orphans credentials; fail-closed must not become a
permanent lock-out the person cannot leave by signing out/in (sign-out/clear must still be able to wipe a torn index —
check "refuses cleanup"); (b) sign-out, account switch, clear, revocation tombstone still remove every indexed
credential incl. legacy and stray chunks, and never delete another account's or the identity store's entries; (c) no
secret in logs/errors/test output; the SHA-256 in `head` covers key names only (no secret values); (d) concurrency: two
writers/processes (app + CLI) on the same store; (e) nothing changes in admission, billing or verification.

## Output (≤ 30 lines): **Blocking** / **Checklist** / **Simpler** with file:line at 9ab932ad and one-line reasons
(Blocking only for a broken security floor, credential loss/orphaning, a lock-out with no way out, an untrue statement,
or #286 not actually fixed). End with `Verdict: Approve` or `Verdict: Request changes`.

---
## Scoped re-review (`9ab932ad..baf4eb7f`)
Your review requested changes (Blocking: a torn index refused cleanup → permanent lock-out). Closing fix: tests
`9104680a` (RED EXIT=101, 5 tests), fix `baf4eb7f` (GREEN EXIT=0; Windows type-check logged SKIPPED). Wiping (sign-out,
clear, account switch, fresh sign-in) now always resets a torn/unreadable index (lenient per-chunk parse for deletion
only, probing past the committed count; head, chunks, legacy, fixed keys); strict reads still refuse use and index
writes. Unnameable leftovers are said to be dead because the commit is revoked and product session, binding, account
label, installation id/credential are deleted (new installation identity on the next sign-in). New
`MAX_STORED_SECRET_BYTES = 1200` bounds every non-index `set_password` value (≤ 2400 bytes UTF-16, no control chars),
validated before any index write. Controller measurement on a real signed-in test VM (lengths only): the longest stored
values are 842 chars (`auth/product_session`, `provider/access_token`); everything else ≤ 443.
Check: (1) the Blocking item is closed at every tear point and the lenient deletion parse cannot delete a key outside
this store's own namespace (another account's, the identity store's `identity/…`, or the Assistant's `mastra/…` keys);
(2) the "leftovers are dead" claim — trace that no path accepts a leftover proof/settlement after the reset; (3) the
1200 bound: a legitimately longer server value now fails on every platform instead of only Windows — is the failure
clean (plain sign-in failure, fail closed, no partial state) and is 1200 a sound number; (4) the two points you could
not assess before, as far as code reading allows: two processes (desktop app + `intcad-cli`) writing the same index
concurrently — can they interleave chunk/head writes into a state read as valid but missing keys (orphaned credentials)
or as torn (now recoverable only by sign-out)? Say what was true before this PR for the single-value index, so only a
regression is Blocking. Same output format (≤ 25 lines), then `Verdict:`.
