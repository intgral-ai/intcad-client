# Plan 2 Task 7 — In-app Work Items tools

The test-ready in-app Assistant advertises exactly these `work_item.` tools:

| Effect | Suffixes |
| --- | --- |
| Read | `list`, `inspect`, `history`, `gate`, `open_decisions` |
| Project write | `create`, `comment`, `edit`, `link_requirement`, `open_decision`, `check`, `integrate`, `integrate_publish`, `integrate_cancel`, `close_goal`, `deliver_goal` |
| Save | `save` |
| Start copy | `start_contribution` |

Paths below are relative to the checkout.

- `desktop/crates/ui-egui/src/work_items_session/dispatch.rs:77` supplies the catalog and decoder from the same list. Access comes from `desktop/crates/project/src/command/mod.rs:79`, also used by the external MCP hold (`desktop/crates/mcp/src/document_guard.rs:104`) and generic desktop hold (`desktop/crates/ui-egui/src/execution_guard.rs:330`).
- The in-app bridge sends calls into the existing chat queue (`desktop/crates/ui-egui/src/agent_chat/host_bridge.rs:371`). Sign-in is checked before prompting or admitting (`desktop/crates/ui-egui/src/execution_guard.rs:311`). Writes prompt per call (`desktop/crates/ui-egui/src/agent_chat/mod.rs:3234`), including in Allow All mode.
- The decoder rejects caller-supplied authority fields, takes a native lease, and pins the document and relevant review before approval (`desktop/crates/ui-egui/src/work_items_session/dispatch.rs:148`, `:360`, `:388`). A check using repository paths takes its revision from the bound copy (`:737`). Human choices and raw operations are outside the catalog.
- The original bridge worker owns admission and settlement (`desktop/crates/ui-egui/src/control.rs:1486`); the owner thread resumes dedicated work with that receipt (`desktop/crates/ui-egui/src/agent_chat/mod.rs:3045`). Save reuses the existing save completion path (`desktop/crates/ui-egui/src/control.rs:2779`).
- Production readiness is off (`desktop/crates/ui-egui/src/agent_chat/host_bridge.rs:568`). No external MCP attachment, external native identity, `control_server` route, or second settlement transport was added.

`window_work_tool_matrix` is in `desktop/apps/solidcraft/src/assistant_web/work_items_record_tests.rs:4571`.
On clean test commit `230aa1af`, the existing generic, headless, and external MCP hold assertions passed before the matrix failed behaviorally: the ready Assistant advertised none of the 18 tools (`p2-7-red-matrix.log`). The earlier `d4fd48a1` test commit had an import error; that run is not the behavioral RED.

On clean `c90aacd2`, the matrix passed (`p2-7-green.log`). It verifies the catalog, the production-off listing, typed replies through the chat pump, the named and generic refusal paths, and journal settlement once per admitted operation. Declining the comment did not admit a charge; approving it recorded one comment and one successful settlement.

Before enablement, the shared approval card needs to hide “Always allow” for Work Items: the pump requires approval for each write even if that shared button was used.

The clean verification run passed `window_work` (50), the live-pump sign-in regression (1), the Task 4 save filter (16), and the Task 5 inbox (16), human-only (2) and budget (5) filters. Inbox checks measured 64 Git spawns for 12 goals and 218 for 50. Record (180, one ignored), assistant guards (58), Tickets (128), bundle `--check`, attribution, and inventory passed.

Work Items (197, one ignored), MCP's `ticket_write_hold` suite (13), and the seven formal UI suites (119) passed. The full project crate passed in default mode (737) and with `test-support` (746), each with 27 ignored. Strict project Clippy and the wasm check passed.

Whole host ran once on `c90aacd2`: 865 passed, one ignored, and the same three baseline failures—navigation motion, the MSAA theme preference, and fullscreen chrome/undo/redo (`p2-7-whole-host.log`, exit 101). #174 and #193 passed. The branch is clean and `git diff --check f7d6ab11..HEAD` passed.
