# Work Items Third Result Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:executing-plans or superpowers:subagent-driven-development. Steps use checkbox (`- [ ]`) syntax.

**Goal:** Edit a third CAD result in the normal desktop editor, without modifying either parent or the conflicted checkout.

**Architecture:** Use a separate detached Git worktree seeded with only the validated model blob; preserve the existing comparison checkpoint. Reopen and validate the saved native file before preparation can stage its exact bytes. A later desktop host step owns the editor process and admits validation or cancellation only when that process stops writing.

**Tech Stack:** Git CLI, pinned Engine, native desktop, existing Tickets page.

**Spec:** `intcad-doc/docs/future/work-items.md`, “Integrate a contribution or deliver to a target”, #95 and #98.

## Global Constraints

- No edits to the live document or either shared ref; no Assistant/MCP mutation.
- First slice is self-contained native primitive designs. Do not hydrate embedded resources, import unreviewed dependency files, or accept browser-supplied filesystem paths.
- Do not call a changed file a new result until it has been re-opened and evaluated. Cancel/cleanup needs the owned worktree and a stopped editor.

## Review Focus

- Pending merge index stays unchanged while the editor saves.
- Unchanged, corrupt, linked or stale inputs cannot resolve a conflict.
- Cancellation leaves shared refs and the live CAD file byte-for-byte untouched.
- Import requires the initiating account. Native-incompatible containers, replaced file types and a changed scratch index must not be accepted or blindly cleaned up.

### Task 1: Native scratch and validated import

**Files:** `desktop/crates/project/src/work_items/{panel,panel_compare,panel_preview,panel_third,integrate}.rs`, `desktop/crates/project/tests/work_items_commands.rs`.

- [x] Add `panel_third_result_reopens_saved_design_and_never_moves_shared_refs`, checking unchanged save refusal, invalid file refusal, cancel and exact candidate bytes.
- [x] Run `cargo test --locked -p intcad-project --test work_items_commands panel_third_result`; expect missing native methods.
- [x] Implement `Panel::{begin_third_edit,accept_third_edit,cancel_third_edit}` bound to activation/comparison and native actor. Store the validated exact bytes until Prepare. Add owned detached scratch validation and snapshot original comparison isolation.
- [x] Run project/MCP suites and native UI compile.
- [x] Add review regressions for malformed native containers (seed and save), account changes, a directory at the model path, and index flags changed externally.
- [ ] Close independent review and record the revision.

### Task 2: Native editor process and Tickets admission

- [x] Add a real subprocess regression for running, clean exit, failed exit and a stale context. The process's exit code permits an explicit import; its exit never triggers a write.
- [x] Add a native-only `--work-item-editor` mode for the normal editor with a fixed document and private settings/recovery folder. Do not install the account runtime, Assistant bridge, or MCP/control server in the scratch editor. Do not detach an untracked replacement process.
- [x] Wire Tickets buttons to launch, cancel, and explicitly import only after the editor exits. Scope replies to checkout activation and comparison ID, and retain the original scratch path when the view goes stale.
- [x] Exercise browser controls for running, normal/failed exit and a retained stale draft.
- [x] Type-check the native desktop executable and run the standalone startup-policy test.
- [ ] Close independent review, push and record exact revisions in #98.
- [ ] Verify real Linux/Windows save, close, import and cancellation. Keep this evidence separate from the subprocess gate and browser fixture.
