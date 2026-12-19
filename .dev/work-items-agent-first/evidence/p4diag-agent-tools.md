# P1 diag — installed built-in Assistant: real tool list and authority (runtime)
VM `intcad-e2e-...-p4-lnx-eng`, installed 0.1.4 `/usr/bin/intcad` (develop 9d647860), 2026-12-15 09:14–09:18 UTC.
Transcribed from the app's own Mastra store `~/.local/share/intcad/mastra/mastra.db`, not guessed.
## Tool lists (asked "list the exact names of all tools you can call right now")
1. Goal chat, session opened 08:47 for G01 — 53 names: `intcad-app_{list_commands,describe_command,execute,batch,inspect_design,
measure,body_topology,set_parameter,screenshot,compare_picture,export,crash_reports,running,pending,undo,redo,new_design,open,
skill_reference,ticket_list,ticket_get,ticket_save,ticket_move,ticket_comment,goal_close,goal_round}` + `recall,submit_plan,view,
write_file,string_replace_lsp,find_files,delete_file,file_stat,mkdir,search_content,ast_smart_edit,execute_command,get_process_output,
kill_process,skill,skill_search,skill_read,task_write,task_update,task_complete,task_check,create-workflow,list-workflows,get-workflow,
run-workflow,delete-workflow,notification_inbox`.
2. Fresh New chat (thread 48376528, 09:16) — identical 53-name set (26 `intcad-app_*` + 27 runtime tools).
**Neither list contains `work_item.*`** (catalog: work_items_session/dispatch.rs:78 `work_item.list|inspect|history|gate|create|…`).
No goal-bound chat was possible: Work Items says "Sign in to make changes" and `ui.agent_chat` is refused `AuthUnavailable`
(ui-egui/src/control.rs:1706).
## measure, once, in the fresh chat (09:17)
Card `intcad-app_measure` → `{"error":"no host billing authority is installed for this charged MCP tool","errorDetails":
{"code":"OP_REFUSED","reason":"AUTH_UNAVAILABLE"}}` — mcp/src/server.rs:391-394 `Authority::Closed`, the lane built closed in
agent_chat/host_bridge.rs:614-618 because its `check()` gave no provable scope. Nothing measured, design untouched.
Earlier G01 session: `measure` → "this controlled entry needs a durable commit path that is not available yet" (control.rs:1221-1226,
non-free entry on the async path); `inspect_design`/`body_topology` → "this multi-substep call needs the durable parent admission
that Task 9 adds; nothing was sent" (server.rs:348-355 — reachable **only** with `Authority::Forwarded`); `ticket.list`/`ticket.inspect`
→ "`ticket.list` is not a command" (gate.rs:169, `resolve_command_id` has no `ticket.*`; the ticket tools go out as `engine.execute`
and mod.rs:3516-3525's `dedicated_window_work` bypass is not set on this route); `control.running`/`pending` → "not available in the
agent chat" (gate.rs:206); `screenshot` → "this method is not an exact published free helper" (control.rs:251-259); `engine.batch` →
"…did not answer (no verified safe stop bound is available)" (tools.rs:1727-1735; text account-native/src/http.rs:1460).
## Conclusion
(a) The installed built-in agent **had** provenance/forwarded authority in the G01 session (forwarded-only refusal text, plus
`billing: admitted/settled op_… mcp ok` in app.log lines 20-45, which a closed server never emits). It has **none now**: the app
cannot verify the account, so lanes open Closed and charged tools answer AUTH_UNAVAILABLE.
(b) A session created before the hand-off **never** gets `work_item.*`: `tools/list` is served once (server.rs:283-291,
`listChanged:false`), `host_tools()` (host_bridge.rs:375-386) needs `work_ready==work_expected`, same account epoch and
`provenance.is_some()` at that instant, and the hand-off starts a turn, not a session. The live goal session's fixed list has none.
## Log tail (guest `~/intcad-e2e/run/app.log`, 244 lines) and state
Last 80 lines are one line repeated (196× in the file): `account: saved sign-in check failed (identity storage could not be used)`
(identity.rs:226 via apps/solidcraft/src/account.rs:1899). Earlier key lines: `assistant web view: tickets view refused: the Work Items
selection is no longer current` ×8; `billing: admitted op_FRoLPv4zfih5cyVQ mcp ok` / `settled … Succeeded` (08:53, last billing event);
`account: authenticated commit authority installed for the verified session` (08:40). Cause seen, not caused here: gnome-keyring-daemon
restarted 09:02:50, `login.keyring` last written 08:59, only the volatile `session` collection loaded → saved credential unreachable.
Undetermined: readiness at the exact 08:47 list instant and the current dirty flag (control reads refused). I changed no design, did not
open the account menu or model settings; the earlier hand-off's edit was already undone ("1 undo step (undone)").
