# Read-only Work Items Panel Implementation Plan

> **For agentic workers:** Use superpowers:executing-plans or superpowers:subagent-driven-development and verify each step before publication.

**Goal:** Open one Git-backed item by stable ID in the existing right-side Tickets panel, without enabling writes.

**Architecture:** Host-owned snapshot in the existing Tickets message channel. The project reader groups refs by ID, loads activity from the exact displayed commit, and gives each project/worktree activation a new request context. Browser code renders the snapshot without loading data or keeping a private copy of the selection.

**Tech Stack:** Rust project store and egui host; existing React/Mastra embedded page.

**Spec:** [Desktop surface contracts](https://github.com/intgral-ai/intcad-doc/blob/c84f6374cc7c84a99fd7084b725f3f241fd0f594/docs/future/work-items.md#connect-the-desktop-views-to-project-operations), [Client #98](https://github.com/intgral-ai/intcad-client/issues/98), and owner-approved local refresh flow in #92.

## Global constraints

- Keep the same rail and existing page host. Do not add a new panel, remote sync, mutation action, or data source.
- Use the read-only surface for Git projects with Work Items, or Git projects with no legacy ticket store. Leave non-Git and legacy-only projects on the original surface.
- Treat Git-authored check activity as unverified. Do not pick a winner for divergent or malformed definitions.
- Keep the desktop/MCP Work Items write hold and rebuild `dist/` with the pinned toolchain rather than editing generated files.

## Tasks

- [ ] Add `work_items::panel::Panel` and a project integration regression with the same stable ID across worktrees, two refs at the same tip, a divergent tip, and a late request bearing an obsolete activation context. Run `cargo test --locked -p intcad-project --test work_items_commands panel_`.
- [ ] Mount the native snapshot in `tickets::page_state` and allow only `ticket_work_items_open`, `ticket_work_items_close` and `ticket_work_items_refresh` through the read-only route. An open carries the host's activation context and stable ID; a refresh rereads the local list and selection; a delayed request from a previous activation changes nothing.
- [ ] Render the snapshot in `tickets/View.tsx` using the existing components, with an item list, read-only detail, ref diagnostics, and explicit local refresh. Exercise the bundled page in a browser with a duplicate tip, divergent item, and replacement project snapshot.
- [ ] Run project and MCP write-hold suites, native UI check, page bundle `--check`, and `git diff --check`. Request an independent scoped review. Post revision-bound evidence to #98; do not claim final desktop acceptance.

## Review focus

- Same display key on two different items must not alias selection.
- Identical commit IDs across refs stay one row. Divergence and malformed definitions surface locations and never expose arbitrary details.
- Switching A → B → A rejects A's former context as well as B's.
- Opening a history entry must not switch the CAD model, Git ref, editor or assistant context.
