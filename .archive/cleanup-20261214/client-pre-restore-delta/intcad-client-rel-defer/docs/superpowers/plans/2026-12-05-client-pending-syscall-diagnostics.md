# Client Pending Syscall Diagnostics Implementation Plan

> **For agentic workers:** Use superpowers:executing-plans and test-driven development.

**Goal:** Identify the kind and ownership of the unpaired trace records without disclosing raw evidence.

**Scope:** Run `47580214544/1` failed with `unfinished-syscall`. The Jammy two-lane controls did not reproduce it. Keep all proof gates and the collector, workflow, credentials, and S3 behavior unchanged.

**Task:** On `unfinished-syscall` only, summarize the strict parser's pending records as grouped fixed values: syscall family, direct task terminal category, and relation to the observed build, daemon, or supervisor tree. No PIDs, names, arguments, paths, or record text. Unattributed or ambiguous does not imply benign. A diagnostic error must leave the original failure in place.

- [x] Add failing rehearsal and parser-backed tests for redaction, ambiguous ownership, reused PIDs, and split forks.
- [x] Add a bounded, read-only summary only on the existing strict refusal. Preserve fork entry and resume positions without changing the strict predicates.
- [x] Verify the Client scripts, two archived refusals, and the clean Jammy controls. Resolve task review findings.
- [ ] Complete the final branch review before integration.
