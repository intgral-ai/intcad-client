# Pinned Comparison Preview Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:executing-plans or superpowers:subagent-driven-development. Steps use checkbox (`- [ ]`) syntax.

**Goal:** Show native CAD geometry under the exact ancestor, current, or incoming comparison stage in Tickets.

**Architecture:** Resolve only a recorded path and stage under the active comparison/checkout token. A single background worker builds a detached, pathless Engine session from bounded document metadata and renders one on-demand isometric PNG. Accept the completion only for the still-open comparison.

**Tech Stack:** Rust, Git CLI, pinned Engine, existing React Tickets page.

**Spec:** `intcad-doc/docs/future/work-items.md`, “Integrate a contribution”; #95/#98 and accepted comparison flow in #92.

## Global Constraints

- No worktree reads for geometric inputs, no active session mutation, no new Assistant/MCP actions or source bytes in the webview.
- Only self-contained supported feature kinds in this slice. Missing, unsupported or unreadable inputs and missing renderer give explicit errors; no substituted viewport picture.
- For CAD containers read only the supported version descriptor and at most 2 MiB of expanded document metadata. Do not hydrate embedded payloads or read caches. A renamed stage is unpreviewable when its object cannot be matched at the conflict path.
- Native real-window evidence is separate from a headless Engine and a browser fixture.

## Review Focus

- An externally moved source and a different live model must not retarget a previously opened comparison.
- A late request, unknown path, or absent comparison stage must not select some other model.
- No linked model may accidentally resolve against the live project.

### Task 1: On-demand pinned geometry

**Files:** `project/src/work_items/{panel,panel_compare,panel_preview}.rs`, `project/tests/work_items_commands.rs`, `ui-egui/src/tickets.rs`, `assistant-web/src/{host.ts,tickets/WorkItemsComparisonView.tsx}`.

- [x] Add `panel_geometry_preview_is_bound_to_comparison_commits`: use three box models and a different working copy, move source after opening, assert the pinned identities and fitted cameras, reject obsolete context/path/stage.
- [x] Run `cargo test --locked -p intcad-project --test work_items_commands panel_geometry_preview` in `desktop`; expect missing preview method before implementation.
- [x] Implement `Panel::comparison_geometry` for headless scene verification, and `Panel::preview_comparison` for a single PNG snapshot. Add the distinct Tickets IPC path and original-stage button; rebuild the bundle.
- [x] Run full project tests, MCP holds, UI check, browser fixture, pinned bundle and diff check.
- [x] Add review regressions for the expanded metadata budget, linked files, rename/delete and absent-stage handling, single in-flight work, missing renderer, and dropping a result after cancellation.
- [ ] Close independent review, push the revision and record evidence in #98. Native renderer and real-window acceptance remain separate.
