# Client Rehearsal Exit Evidence Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Identify the component behind the read-only release exit without publishing source, arguments, paths, or raw evidence.

**Architecture:** Inspect the already retained host trace in the read-only controller. Correlate the exact Cargo exec, daemon startup and stop-client socket with direct task exits, and check the existing collector completion receipt. Keep this diagnostic separate from strict proof.

**Tech Stack:** Python unittest, existing strace collector and fixed Client workflow.

**Spec:** [Read-only rehearsal](../specs/2026-12-05-client-readonly-rehearsal-design.md) and [streamed capture](../specs/2026-12-05-client-streamed-trace-design.md), with additional closed-set diagnostic fields requested after run `47556321538`.

## Global Constraints

- No S3 writer, workflow dispatch, filter adjustment, trace-limit change, or raw output change in this offline slice.
- Report unknown or ambiguous statuses, never infer a direct exit from the outer launcher or candidate output.

## Review Focus

- Padded/resumed or missing exit records do not become false success.
- Distinct daemon/stop-client exits must be tied to exact starts and lane sockets.
- Collector absence, truncation, digest-independent size mismatch or unsafe file cannot report complete.

## Task 1: Closed-set diagnostic process status

**Files:** `.github/scripts/desktop_cache_{readonly_rehearsal,rehearsal_processes,release_launch}.py` and focused tests.

- [x] Add failing tests for direct Cargo failure, daemon/stop per lane, absent and mismatched collector completion, and no raw field leakage.
- [x] Add bounded PID/lineage observation and use the launcher's common completion validation without issuing a provider request.
- [x] Verify the Client script suite and real stock trace, then independently review the task and recheck the fixes.
- [ ] Complete the final branch review. Do not dispatch under this slice.
