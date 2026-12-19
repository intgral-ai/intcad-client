# Focused L3 check — closing batch 3a (`385ceb6b..9e8213d7`), read-only

Committed code only: `git -C /home/hyjing/Code/intgral/.worktrees/client-154-ready-pin show|diff|log`, `git show 9e8213d7:<path>`.
No edits, builds, subagents, VMs, GUI. Context and floors: `p4fix-ready-pin-review-brief.md`; the scoped re-review that
asked for 3a: `p4fix-ready-pin-fix3-brief.md` (items 1–2). Logs: `evidence/p4fix-readypin3a-red-7dc35180.log` (EXIT=1,
3 new tests fail), `evidence/p4fix-readypin3a-green-9e8213d7.log` (EXIT=0). All paths under
`/home/hyjing/Code/intgral/.dev/work-items-agent-first/`.

What 3a did: (1) the Work Items route and the agent lease only for this package's built-in Assistant —
`start_goal_handoff`, the hand-off's Connect stage (`work_items_delegation.rs`), `dispatch.rs` capture via
`agent_chat::work_items_lane_allowed`; `9e8213d7` keeps a "test-builtin marker" out of the wasm build. (2) the packaged
lane pins the turn at its start and advances the pin only with the Assistant's own call results (`acp_client.rs`
`turn_pin`/`ours_pending`, `host_bridge.rs` work pin), so a person's edit leaves the pin behind and the save is refused
with the existing "changed" words.

Check only these invariants:
- **Built-in cannot be spoofed:** how "built-in" is decided in production (package path / bundled agent identity vs a
  display name or a setting a person or another agent can set); the test marker cannot be enabled in a release build;
  a custom/external agent, an external MCP client, or the generic chat lane gets no route and no agent lease; the app's
  own control path without a chat is unchanged and cannot be used to act as the agent.
- **Pin correctness:** a person's edit at any time during the turn (before the first call, between calls, while a call
  waits for approval, during a save) leaves the pin behind and makes the Assistant's save/write refuse, writing nothing;
  the Assistant's own edits advance it (no false refusal of its normal work, including several CAD calls in a row,
  undo by the agent, and a call that fails); a new turn re-pins; the inherited Mastra lane is unchanged.
- Refusals before capture/billing; signed-out and account-change revocations intact.

Output (≤ 20 lines): **Blocking** / **Checklist** / **Simpler** with file:line at 9e8213d7, then `Verdict:`.

---
## Scoped L3 re-check — batches 4a + 4b (`9e8213d7..5b4a7d4a`, merge `421b8c55` brings develop 2a16c393 = #268)
Your 3a check requested changes; 4a (`d9c3fb22` RED → `d20bc00b` GREEN) and 4b (`e34fbcf7` RED → `5b4a7d4a` GREEN) answer
it. Briefs: `p4fix-ready-pin-fix4-brief.md` (4a, and the "Batch 4b" section). Logs `evidence/p4fix-readypin4a-*`,
`evidence/p4fix-readypin4b-*` (GREEN 4b: goal_tests 325, record 182, window_work 16, all browser checks, build --check,
wasm, attribution).
- 4a: `host_bridge.rs` ≈305–317 advances the pin only when the command's pre-execution stamp equals the pin and the reply
  is a successful guarded result; refused/stale calls (incl. `WORK_CHANGED`) never move it; `ours_pending` and polling
  adoption removed (`acp_client.rs`).
- 4b: a successful Work Items save (`WorkSaveCompletion`) or opened contribution copy (`WindowWorkCompletion`,
  `moved_design`) advances the pin via `control::advance_work_pin` only when `req.work_document` equalled the pin; the
  Assistant's own copy open makes the running turn **follow the copy** (`ChatBackend::follow_contribution_copy`,
  `acp_client` `follow_copy` consumed on the next `set_project`/`set_document`, `turn.document_id` and `turn_pin`
  rewritten; `follow_copy_readiness` re-pins the turn's readiness once the copy's window is ready); one validated
  ≤64-char label pinned on `Binding` at bind (`work_items_session.rs`).
Check only: your two 3a findings are closed; the copy-follow cannot adopt a design the person opened or switched to
(e.g. the person switches tabs/opens another design while the copy loads; the copy open fails; two opens race) — the
`follow_copy` flag must not outlive the Assistant's own open; `follow_copy_readiness` cannot revive a revoked admission
(account change, sign-out, Tickets off, another binding); a person's edit after the save still refuses later writes;
the pinned label cannot carry a different actor than the binding's. Same output format, then `Verdict:`.

---
## Scoped L3 re-check 2 — batch 4c (`5b4a7d4a..1f32099d`)
Your re-check of 4a+4b (Astra, Request changes) had three Blocking items; Codex added one P2 (explicit `expectedDocument`
did not advance the pin → the Assistant's own save refused). Brief: `p4fix-ready-pin-fix4c-brief.md` (items 1–3, and
item 5 appended by follow-up). Logs `evidence/p4fix-readypin4c-red-cc0bc6d9.log` (EXIT=1),
`evidence/p4fix-readypin4c-green-1f32099d.log` (EXIT=0: goal_tests 331, record 182, window_work 16, 14 browser checks,
build --check, wasm, attribution).
What 4c did: `save_job.rs` captures the adopted save's exact stamp, carried on `WorkSaveCompletion.post_save`; `control.rs`
advances the pin only to that stamp when the pre-call stamp equalled the pin. Both follow booleans replaced by one
`dispatch::CopyTransition` (turn, rebinding, account epoch, destination document id+revision, pre-switch
activation/admission), recorded only after `open_tab` and rebinding both succeed with the turn's admission live; the
backend (`acp_client.rs` `set_copy_slot`/`set_document`/`set_project`) follows only that exact document;
`apply_copy_transition` re-pins readiness once; cleared on mismatch/revocation (`revoke_readiness`, page reset,
bind/end, sign-out, Tickets off). `documents::open_tab` now returns `Err` when the switch is blocked (one existing test
adapted). `host_bridge.rs` advances on the effective guarded precondition (injected or explicit) equal to the pin. The
`admit_agent`/`admit_as` override was removed.
Check only: your three findings and the Codex P2 are closed; the `open_tab` contract change does not break or mislabel
any **other caller** (list them: Files panel, recent designs, Tickets manual pages, acceptance, delivery reload…) — a
blocked switch that used to look like success must not now show a raw error or leave a dead end in plain UI; the
`CopyTransition` cannot be consumed by a document the person opened; the explicit-precondition advance cannot be
fed a person's revision. Output as before (≤ 20 lines), then `Verdict:`.

---
## Scoped L3 re-check 3 — batch 4d (`1f32099d..0cdb7b74`)
Your re-check 2 found two Blocking items from 4c's `open_tab` change. Brief: `p4fix-ready-pin-fix4d-brief.md`. Logs
`evidence/p4fix-readypin4d-red-5dea4935.log` (EXIT=1, 3 new tests), `evidence/p4fix-readypin4d-green-0cdb7b74.log`
(EXIT=0: goal_tests 334, record 182, window_work 73, 14 browser checks, build --check, wasm, attribution).
What 4d did: `documents.rs` adds `Refusal` (phrase keys `ui.window_work_action_busy` "Wait for the current project action
to finish." and new `ui.document_tab_limit` "Close a design first, then try again.", pending overlay
`assets/locales/pending/document-tabs.json`, auto-loaded by `build.rs`); `open_tab` checks `file_picker_busy()` before
inserting and removes the inserted tab if the switch still fails; `open_tab`/`adopt` return `Result<(), Refusal>`;
`file_load.rs` ≈1154–1215 stops on a refusal (localized status/answer; no success, meshing, recent entry or action on
the previous design); callers in `home.rs`, `linked_source.rs`; `dispatch.rs` ≈1719 reports `created_not_opened`, no tab,
no `CopyTransition`.
Check only: both re-check 2 findings are closed; removing the inserted tab leaves the previously active design, its
unsaved edits and the slot list exactly as before (incl. the first-tab case where slots were empty); no caller still
reports success or a raw error after a refusal (Files, recent, Home samples, linked source, delivery reload, import, new
design/new tab); the busy words are true in each refusing case. Output as before (≤ 20 lines), then `Verdict:`.
