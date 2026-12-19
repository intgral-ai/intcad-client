# Fix #286 (L3): the credential index must never outgrow a platform's per-credential limit

You implement ONE test-first batch in a desktop CAD app's native account crate (Rust). You have no earlier context.
English in code, comments, commits. No push, PR, CI, GUI/e2e, VMs, other checkouts or subagents. Read the repository
`AGENTS.md` first, and the account guide `docs/system/desktop-sign-in.md` in
`/home/hyjing/Code/intgral/.worktrees/doc-69-work-items` (read only).

## Where and rules
- Worktree `/home/hyjing/Code/intgral/.worktrees/client-286-credential-index`, branch
  `fix/account-credential-index-bounded`, from Client `develop` `a79f3725` (clean). Only this worktree. The code is
  `desktop/crates/account-native/src/credentials.rs` (and its tests); touch other files only if a test needs it.
- Test first: commit the tests (RED on a clean commit, every new test run by name), then the fix (GREEN). Logs
  `/home/hyjing/Code/intgral/.dev/work-items-agent-first/evidence/r5fix-index-{red,green}-<short sha>.log`: first line the full
  SHA, second `--- dirty: 0`, each sub-step `--- <name> EXIT=<n>`, last line exactly `EXIT=<n>`. Never amend a logged
  commit. GREEN contains: the new tests, the whole account-native crate's tests and the entitlement crate's tests (find the
  package names in their `Cargo.toml`; from `desktop/`: `direnv exec . build-env cargo test -p <package>`),
  `direnv exec . build-env cargo test -p solidcraft goal_tests`, `cargo check -p solidcraft-ui-egui --target
  wasm32-unknown-unknown`, a Windows type-check if the toolchain target is installed
  (`cargo check -p <account-native package> --target x86_64-pc-windows-msvc`; if the target is missing, say so — do not
  install anything), attribution (`python3 -B tests/test_product_attribution.py` from the repo root),
  `git diff --check origin/develop...HEAD`. Update `desktop/SOURCES.tsv` rows for changed listed files.
- Security floors (L3 — never weaken): no secret, token, key or credential value is ever logged, printed, put in an
  error text or a test name/output; sign-out, account change and "clear" still remove **every** credential the index
  ever named (including legacy data), and the revocation tombstone rules stay; a storage failure still fails closed
  (no action is admitted on a half-written store); nothing changes in what is admitted, billed or verified.

## Diagnosis (read fully): `/home/hyjing/Code/intgral/.dev/work-items-agent-first/evidence/r5diag-signin.md` and issue #286
(`gh issue view 286 --repo intgral-ai/intcad-client`). In short: `credentials/index` is one newline-joined secret listing
every credential key (`INDEX_KEY`, `write_index` ≈1486, read ≈1441, `MAX_INDEX_BYTES` 64 KiB); each billed operation adds
three keys (~345 chars) and nothing prunes them. Windows Credential Manager rejects a blob over 2560 bytes and the
keyring crate stores passwords as UTF-16LE, so the fourth operation after sign-in fails, `store_failure` locks the
session and the app is signed out mid-work. On an unencrypted Linux keyring the multi-line secret corrupts the keyring
file. `identity_store.rs` already handles the 2560-byte limit for tokens — look at how.

## Do (simplest correct design; say what you chose)
1. **Bounded index.** Store the index so that no single stored value can exceed a safe size on any platform (keep each
   stored value ≤ ~1000 UTF-8 bytes of ASCII → ≤ 2000 bytes as UTF-16, under 2560 with margin) — e.g. chunk it over
   `credentials/index/<n>` entries with a small count/head entry — and so that **no stored value contains a newline**
   (pick a separator the key alphabet cannot contain; check what characters keys can have). Writes must stay
   crash-consistent enough to fail closed: a torn write must be detected on read (unavailable/locked), never read as a
   shorter valid index that would orphan credentials.
2. **Legacy read and migrate.** An existing single `credentials/index` value (newline-joined, any size the old code
   wrote) is read once and rewritten in the new form; clearing removes both forms.
3. **Bounded growth.** The three per-operation keys (lease proof, execution proof, settlement) accumulate forever: find
   where they are written and when an operation is terminal (settled/released/finalized — `billing.rs`, `ledger.rs`), and
   remove a terminal operation's credentials and index entries when the existing rules allow it (if a proof must
   outlive its operation for recovery or replay protection, keep exactly that and explain it in the return). If safe
   pruning is not clear from the code, do **not** guess: leave pruning out, say why, and rely on chunking alone.
Tests first (crate tests with the existing fake/in-memory store, plus a store wrapper that enforces "value ≤ 2560 bytes
when encoded as UTF-16LE and contains no newline" to model Windows and the plain keyring): (a) 200 billed operations
after sign-in never produce a rejected write and the session stays usable (authenticated scope present); (b) legacy
single-value index (including one larger than 2560 bytes as UTF-16) is migrated and every key it named is still
removed by sign-out/clear; (c) a torn chunked write is detected and fails closed; (d) sign-out/clear/account change
leave no index entry or indexed credential behind in the store; (e) if you prune: a terminal operation's keys are gone
and a live operation's keys stay.

## Return (≤ 12 lines)
Commits; RED/GREEN log paths with last lines; the storage layout chosen and why; what pruning you did or did not do and
why; anything on Windows you could not check locally; `Simpler alternatives:`.
