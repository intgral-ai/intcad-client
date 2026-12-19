# Batch C — readiness on unreadable scans and the page lifecycle (2 items)

Read `p3-batch-common.md` first. Head: the branch head the controller names. Logs: `evidence/p3-batchC-<phase>.log`.
Background: the in-app assistant may write only while a usable human entry exists — the Tickets page
loaded and activated in the current page generation of this window ("readiness",
`desktop/crates/ui-egui/src/tickets.rs` ~429–560, `tickets/work_items_inbox.rs` `goal_ready`). An
ordinary background scan only pauses (keeps the last completed value); it never revokes.

1. **Unreadable after a completed scan.** A completed scan that reports unreadable items sets `unknown`
   without touching the flags readiness checks (`tickets/work_items_inbox.rs:273,714`). Rule: if the
   human handler would not accept a response for the bound goal (incl. `unknown`), readiness is false.
   Host test: a completed scan with the bound goal unreadable → not ready, the assistant's write refused
   with the typed readiness code; a scan still running → unchanged.
2. **Page lifecycle.** (a) The legacy chat card shows Tickets without the reactivation path
   (`tickets.rs:1959`) — route it through the same path as the rail / chat-request open. (b) A late
   `ready` message from the hidden page after an explicit close restores admission
   (`desktop/apps/solidcraft/src/assistant_web.rs:719`) — accept `ready` only for a generation that was
   opened (first show / reopen); ignore it while closed. Host tests for both.

Checks after the fix: `t -p solidcraft --bin intcad panel_`, `window_work`, `goal_`;
`t -p solidcraft-ui-egui --features test-support --test window_work`; plain
`cargo check --manifest-path desktop/Cargo.toml --locked --offline -p solidcraft -p solidcraft-cli`.
