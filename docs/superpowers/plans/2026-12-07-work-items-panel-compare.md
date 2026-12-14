# Work Items Panel Conflict Comparison

**Goal:** Inspect and resolve a pinned local contribution in the existing Tickets surface without implicitly advancing a task or delivering to the target.

**Spec:** #95, #98, and the agreed T01 walkthrough in #92. Reuse the existing detached integration workspace and private candidate. Do not open an Assistant/MCP write path, fetch remote branches, send CAD bytes to the page, or pretend to offer the third-result CAD editor.

- [ ] Regression: start with named task/contribution tips and two conflicts. A premature freeze is refused. Selecting one file is not enough. Cancel leaves both refs and the CAD checkout unchanged. A stale tip is refused before a new comparison.
- [ ] Native view: bind one comparison to the checkout activation, stable item ID, exact listed source and target tips. Keep stage metadata and path choices; gate preparation on all choices both at host admission and in the native merge index. Produce a private frozen candidate only.
- [ ] Existing Tickets page: show current, incoming and ancestor revisions, named file choices, an unresolved count, Cancel, and private result. Remain on the same model and return focus to the comparison opener after Cancel.
- [ ] Verify project/MCP suites, native UI compile, deterministic bundle, browser interactions, and diff check. Request scoped review and post evidence to #98. Actual CAD replay and real-window acceptance are separate.
