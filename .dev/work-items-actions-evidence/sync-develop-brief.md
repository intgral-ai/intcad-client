# Bring develop c85706d into #145 (through #101) — merge the billing log lines into the sign-in guard's settlement code

## Why

`develop` moved to `c85706d6` (#175 storage-unavailable message, #181 saved sign-in
restore — the fix for #164 —, #186 billing log lines). The controller has merged it into
#101's branch without conflicts: local branch `sync/work-items-91-develop-c85706d` at
`da21c3d6ec48fa7df0d5f8b4957cf386e3d18236` in `intcad-client-wi-r17c` (tests running;
not pushed yet). #145 must contain it before its candidate is built and tested in real
windows, because the merge into `develop` will.

Merging `da21c3d` into the #145 main line `43c57e2e…` conflicts in two places:

- `desktop/crates/ui-egui/src/control.rs` — 2 hunks. `release_admission` and
  `settle_result`: #145's side (your R22 sign-in guard work: `release_operation`, the
  admission scope and billing source, `same_billing_authority`, `log_unsettled_release`)
  versus develop's #186 (one `billing_log_line(BillingEvent::…)` app-log line at every
  billing step: Admitted, Settled, Released, Deferred, Unreleased; `CommitDecision::Drop
  { code }`).
- `desktop/SOURCES.tsv` — 3 hunks.

`account/mod.rs`, `account/panel.rs` and `tests/locale_ids.rs` merged automatically —
check them anyway (#181 touches the account lifecycle that your writer sessions and
`record_writer_revoked` depend on).

## Where

Checkout `/home/hyjing/Code/intgral/intcad-client-wi-botfix` only: branch
`integration/develop-c85706d` exists there at `43c57e2e…` (clean; the controller started
and aborted the merge to read the conflicts, rerere recorded the preimages). Target
`/home/hyjing/Code/intgral/.dev/work-items-botfix-target`, `CARGO_BUILD_JOBS=4`,
`--manifest-path desktop/Cargo.toml --locked --offline`.

## Rules

1. `git merge --no-ff da21c3d6ec48fa7df0d5f8b4957cf386e3d18236` (the #101 sync commit,
   so #145's history contains #101's). Resolve so that **both** hold: every guarantee of
   the security-reviewed guard (release only under the same authority that admitted;
   deferred, never silently dropped, when the authority changed; exactly-once release)
   and every log line #186 added, at the equivalent step (an operation that is released
   logs `released`; deferred logs `deferred` with its code; a release with no billing
   source logs `unreleased` — replace `log_unsettled_release` with the #186 line if they
   say the same thing; keep one). Log lines never contain a token, credential, account or
   body (#186's rule). No behaviour change on either side beyond the logging.
2. `SOURCES.tsv`: union of rows, every working hash recomputed from the merged bytes; a
   `verbatim` row whose file changed becomes `derived`; the attribution test's full-row
   check and the inventory audit must pass.
3. Read #181's changes to the account lifecycle (`desktop/apps/solidcraft/src/account.rs`,
   `crates/account-native/src/identity*.rs`, `ui-egui/src/account/*`) against the writer
   session / `record_writer_revoked` / `signed_in_writer` rules: a restored sign-in must
   not grant a write before the restore is verified, and a "stop with a recovery choice"
   state must count as signed out for writes. If the merged code already does that, say
   how; if not, stop and report (do not change account code beyond the merge).
4. Tests: `cargo test -p solidcraft-ui-egui --test billing_log --test account_entry
   --test locale_ids --test notice_words --test work_items_recovery_guard`; the host
   groups `assistant_ticket_writes` and `tickets_`; `cargo test -p solidcraft-mcp`;
   `cargo test -p solidcraft-account-native`; `cargo test -p intcad-project` (default);
   clippy on `intcad-project --tests -D warnings`; wasm check; bundle `--check`;
   attribution; inventory audit; whole host once, failures by name (expected exactly the
   three long-known ones; #174's keyring flake named separately if it appears).

First line of every log = SHA of a clean committed tree, last line `EXIT=<n>`; logs
`sync-develop-*.log`; short report `sync-develop-report.md` in
`/home/hyjing/Code/intgral/.dev/work-items-actions-evidence/` (the resolution of each
hunk, rule 3's answer, the test table). One merge commit, plus at most one commit for the
SOURCES hashes if the merge commit could not carry them. No subagents, other checkouts,
push, CI, GUI or intcad-e2e.
