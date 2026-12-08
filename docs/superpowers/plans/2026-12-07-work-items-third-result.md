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

- [ ] Add a native-only launcher for the normal editor with per-worktree document and recovery scope; keep Assistant/MCP out of the scratch editor.
- [ ] Wire Tickets buttons to launch, cancel, and explicitly import only after the editor exits. Scope replies and preserved scratch recovery to the original comparison.
- [ ] Verify browser interactions and real Linux/Windows save, close, import and cancellation; record exact revisions in #98.
