# Client Trace Budget Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Remove the confirmed trace-size blocker without changing authorization or evidence acceptance.

**Architecture:** Share a fixed 2 GiB cap between tracer, strict reader and diagnostic reader, and check capture disk space before starting. Share strict outcome verification without exporting data.

**Tech Stack:** Python unittest, strace, prlimit, GitHub-hosted Jammy.

**Spec:** [Bounded trace headroom](../specs/2026-12-05-client-trace-budget-design.md).

## Global Constraints

- 2 GiB trace cap, 6 GiB free disk before capture, unchanged 64 KiB object and 512 MiB binary caps.
- No new Platform or Client writes. The rehearsal uses only the existing exact private seed and existing List/GET policy; no successful acceptance receipt can come from it.

## Review Focus

- Wrong-volume paths, insufficient disk and over-limit traces fail closed.
- Both file limit and strict reader use the new bound; no change to the smaller synthetic probe.
- A successful Cargo build that lacks both strict outcomes or byte equality is not a passed rehearsal.

## Task 1: Verified bounded read-only capture

**Files:** desktop cache launcher, trace parser, capture result, rehearsal, and their tests in `.github/scripts/`.

- [ ] Add RED tests that check the new command bound, disk/filesystem gate and strict read-only evidence.
- [ ] Wire the bounded trace and reuse strict capture validation; keep the role and workflow switches untouched.
- [ ] Run focused and full local tests, actionlint and independent review. Merge default-off and do one approved read-only rehearsal on the exact protected revision before considering another real write attempt.
