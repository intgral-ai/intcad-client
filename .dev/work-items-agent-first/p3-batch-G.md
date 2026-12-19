# Batch G — a stale page handshake must not make a new page ready (1 item)

Read `p3-batch-common.md` first. Head: `19ceb2ce`. Logs:
`evidence/p3-batchG-<phase>.log`.
Background: the in-app assistant may write only while the Tickets page is loaded and activated in the
current page generation ("readiness"). Reopening Tickets (rail, chat request or legacy card) starts a new
generation and asks the host to recreate the page; readiness returns only on the page's own `ready`
handshake (`page_open` flag, Batch C).

**Step 0 (own `chore:` commit, no test):** remove the now-unused key `ui.work_items_accept_ask_assistant_prompt`
(EN + ZH) from `desktop/assets/locales/pending/` (no code path references it since Batch F), update
`desktop/SOURCES.tsv`, run `t -p solidcraft-ui-egui --features test-support --test locale_ids` and the
attribution script.

**The item.** The host accepts `ready` based on the open flag without checking **which page instance**
sent it. A chat-triggered reopen sets the flag before the old view's messages are drained and before the
host destroys it, so the old view's late `ready` can mark the replacement generation ready
(`desktop/crates/ui-egui/src/tickets.rs:552`; `desktop/apps/solidcraft/src/assistant_web.rs:719`;
`desktop/apps/solidcraft/src/main.rs:301,345`). Rule (simplest): each page instance the host creates gets
the current generation number (e.g. in its init / URL / first message), the page echoes it in `ready`, and
the host accepts `ready` only when the echoed number equals the current generation; anything else is
ignored. Host test: reopen while the old view still has a queued `ready` → not ready until the new view's
`ready`; then ready.

Checks after the fix: `t -p solidcraft --bin intcad panel_`, `goal_`, `tickets_`; `t -p solidcraft-ui-egui
--features test-support --test window_work`; bundle `--check` and the browser fixtures if the page
changed; `python3 -B tests/test_product_attribution.py`.
