# Batch D — last-moment rechecks for contribution and delivery (2 items)

Read `p3-batch-common.md` first. Head: the branch head the controller names. Logs: `evidence/p3-batchD-<phase>.log`.
Background: an assistant write carries a revocable admission (scope token on the `Git` handle,
`with_write_admission`); it must be rechecked immediately before each durable effect (object a ref
will use, ref update, worktree creation, file installation). After a durable effect, an outcome is
Recorded or Uncertain via read-back — never "no effect".

0. **First, a bookkeeping fix (own `chore:` commit, no test needed):** Batch A changed
   `desktop/crates/ui-egui/src/agent_chat/mod.rs` without updating its working hash in
   `desktop/SOURCES.tsv`, so `python3 -B tests/test_product_attribution.py` fails. Update that row's
   working hash and confirm the script passes (log `evidence/p3-batchD-attribution.log`).

1. **Contribution.** A published contribution ref can remain after a revocation and the refusal is
   settled as "no effect" (`desktop/crates/project/src/work_items/contribution.rs:468`;
   `desktop/crates/ui-egui/src/work_items_session/dispatch.rs:1254,1466`) — recheck immediately before
   publishing the ref; if anything durable happened, read back instead of "no effect". Also planning
   rejects a valid selected design when the manifest's primary design is missing (`contribution.rs:259`)
   — plan with the selected (goal's) design. Project tests for both.
2. **Delivery.** The delivery commit is created after tree construction without a recheck
   (`project/src/work_items/deliver.rs:479,494`); the checked-out path checks admission before a
   possibly long verification rather than right before installing (`project/src/work_items/action.rs:1200,1243`).
   Recheck immediately before the delivery commit object and immediately before installation (after
   verification). Private staging / backup files before that are fine. Project tests: revocation just
   before the commit / just before install → no commit / nothing installed, refs unchanged.

Checks after the fix: `t -p intcad-project` and `t -p intcad-project --features test-support`; strict
`cargo clippy --manifest-path desktop/Cargo.toml --locked --offline -p intcad-project --tests -- -D warnings`;
`t -p solidcraft --bin intcad work_items_`, `window_work`.
