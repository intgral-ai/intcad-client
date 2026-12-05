# Client Read-only Rehearsal Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Reproduce the failed release against the already verified Client seed and learn why it stopped without any S3 mutation.

**Architecture:** Admit only the known previous seed and private prefix. The new workflow mode invokes the same launcher and native checks with a read-only provider and records bounded, typed diagnostics from the private controller trace.

**Tech Stack:** Python, GitHub Actions, Jammy, ext4 fs-verity, strace, scoped AWS STS.

**Spec:** [Client read-only cache rehearsal](../specs/2026-12-05-client-readonly-rehearsal-design.md)

## Global Constraints

- Original copy run `47512873154`; real Platform and Client write switches remain false.
- Keep release runner limits and candidate pins fixed. Do not re-upload a shared/private seed, export an object, move prior prefixes or change IAM.
- Output only fixed-stage JSON and allowlisted numeric/boolean fields, including failures. Keep private logs and traces off GitHub artifacts.

## Review Focus

- Wrong seed, run, prefix or admission SHA cannot cause a provider request.
- No path accepts a writer or calls PUT, even after full build success.
- Trace parsing treats candidate text as data; output never includes arguments or paths.
- Failure before capture still produces a sanitized result; no trace fallback or false PASS.
- No diagnostic dispatch can activate the original write or no-cloud jobs.

## Task 1: Read-only runner and workflow

**Files:** `.github/scripts/desktop_cache_readonly_rehearsal.py`, `.github/scripts/test_desktop_cache_readonly_rehearsal.py`, `.github/workflows/cache-private-copy.yml`.

**Interfaces:** `trace_summary(trace, lanes) -> dict` reports bounded trace measurements and exact-argument counts. `rehearse(context, reader) -> dict` independently imports the pinned previous seed and calls the current launcher without any writer interface.

- [ ] RED tests for trace limit/argument drift, typed failure result and no-write session, strict protected admission and workflow exclusivity.
- [ ] Implement the pinned rehearsal, closed-set diagnostics and separate default-off workflow entry.
- [ ] Run offline tests, actionlint and independent review; merge default-off, dispatch exactly once on the actual protected revision and disarm. Interpret diagnostic evidence without claiming acceptance.
