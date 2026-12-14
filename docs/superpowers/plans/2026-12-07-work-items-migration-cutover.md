# Work Items Migration Preview and Writer Cutover Plan

> **For agentic workers:** Use test-driven development and independently review the complete change.

**Goal:** Show what a legacy migration would import before writing, then preserve the legacy store as read-only after successful publication.

**Architecture:** Preview and apply share the legacy input parser and plan builder. Preview hashes inputs without writing Git objects and shows the pinned baseline, source counts, generated payload bytes, and unresolved evidence. Publish a versioned read-only marker with the import receipt and with every imported task. Legacy mutation boundaries consult the committed marker under the project writer lock; history stays readable.

**Spec:** [Approved migration](https://github.com/intgral-ai/intcad-doc/blob/c84f6374cc7c84a99fd7084b725f3f241fd0f594/docs/future/work-items.md#move-a-project-between-machines), [Client #94](https://github.com/intgral-ai/intcad-client/issues/94).

## Test and delivery checklist

- [ ] Red: preview reports fixture schema, item and event counts, unresolved links, missing evidence and logical byte estimate without creating Git objects, modifying the index, or updating refs. Verify CLI apply refuses a stale preview.
- [ ] Red: failed migration leaves the legacy writer available; successful migration refuses legacy changes to records, events, and attachment files, but keeps legacy reading and new Work Items writes available. Check an imported task checkout as well as the base.
- [ ] Use the committed receipt/marker as the cutover proof, not the existence of an uncommitted file. Keep the old baseline available in a separate checkout. Do not enable desktop or MCP mutation routes.
- [ ] Journal checked-out publication using the existing action protocol. Publish task refs and receipt ref atomically. In a subprocess, stop before installation, after checkout, and after ref publication. Recover unchanged state without duplicating receipts or task refs on retry; preserve external edits for manual recovery.
- [ ] Run the Linux project and MCP hold suites and `git diff --check`, request fresh review, then update #94.
