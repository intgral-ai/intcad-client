# Client Daemon Outcome Diagnostics Implementation Plan

> **For agentic workers:** Use superpowers:executing-plans and test-driven development.

**Goal:** Identify the observed seed and novel lane outcomes without disclosing raw evidence.

**Scope:** Run `47586159118/1` failed at `daemon-outcome-mismatch`. The prior unfinished-syscall did not recur. Keep strict verification, workflow, collector, credentials, and S3 behavior unchanged.

**Task:** On that exact refusal only, report each lane's fixed lookup state and terminal state. Report no keys, crate arguments, PIDs, paths, or messages. An error in the diagnostic leaves the original failure intact. Do not treat a diagnostic outcome as acceptance.

- [x] Add failing tests for matching, absent, multiple, different-key, other-outcome, and unrecognized states, plus receipt integration and redaction.
- [x] Add the bounded diagnostic and only emit it on the existing refusal.
- [x] Verify the Client scripts and archived samples, then obtain independent scoped review before the final branch review.
- [x] Complete the final branch review after the seed and novel ownership fixes.
