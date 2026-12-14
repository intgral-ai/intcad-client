# Work Items Local Measurement Implementation Plan

> **For agentic workers:** Use test-driven development and verify the pinned candidate evidence before review.

**Goal:** Recompute a typed result from immutable candidate inputs without trusting caller-supplied measurements.

**Architecture:** Run the existing Engine in a fresh session over exact Git blob bytes, without a saved model cache. The initial method checks volume for a single self-contained box; the requirement names the file and typed upper limit. Store one evidence event under a private ref rooted at the measured candidate, without advancing the candidate or task. Evidence read from Git is not authenticated; recompute before using it for decisions.

**Tech Stack:** Rust project and Engine crates at the Client's existing Platform revision; local Git.

**Spec:** [Approved check semantics](https://github.com/intgral-ai/intcad-doc/blob/c84f6374cc7c84a99fd7084b725f3f241fd0f594/docs/future/work-items.md#read-results-without-a-state-database), [Client #96](https://github.com/intgral-ai/intcad-client/issues/96).

## Constraints

- Require an exact commit containing the named item and linked requirement. Ignore replacement refs and never use live model files or the active editor session to measure.
- Reject caller-provided numbers and outcomes. Missing or unsupported inputs never earn a passing result. Use a fresh Engine session and only support document shapes whose dependencies are fully contained.
- Keep the new command local and under the MCP write hold. No goal closure, transport trust, broad CAD support, or T14/BOM acceptance in this slice.

## Task 1: Engine source and result freshness

**Files:** `desktop/crates/project/src/work_items/check.rs`, `desktop/crates/project/src/command/work_items.rs`, `desktop/crates/project/tests/work_items_commands.rs`, and the MCP write hold.

- [ ] Add a headless regression using a saved 2 × 3 × 4 mm box, a pinned volume requirement, and a forged 1 mm³ result. Assert the actual 24 mm³ from Engine, a miss for a 20 mm³ bound, and unchanged task ref. Assert a comment preserves applicability and model or requirement changes invalidate it.
- [ ] Add `work_item.measure_volume` taking `item`, `candidate` and `requirement`. Use an explicit typed limit in the pinned requirement, and return the Engine result and evidence commit. Refuse fabricated result fields, unsupported documents, and missing pins.
- [ ] Run the project and MCP hold suites and `git diff --check`. Independently review the provenance boundary, push the candidate, and update #96 with the exact evidence and remaining gaps.
