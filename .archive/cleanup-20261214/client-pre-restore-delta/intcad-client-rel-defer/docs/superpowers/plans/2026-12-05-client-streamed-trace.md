# Client Streamed Trace Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Keep the real stash of evidence below the existing hard disk bound without weakening capture authority.

**Architecture:** A trusted collector reads strace through its output pipe, retains complete evidence events in order, and issues completion only after successful drain. The existing parser still decides all proof outcomes.

**Tech Stack:** Python unittest, Jammy strace, existing read-only Client workflow.

**Spec:** [Stream the Client host trace](../specs/2026-12-05-client-streamed-trace-design.md).

## Global Constraints

- No full raw capture online, no increases to file/object/ELF caps, no writer sessions, no raw or private evidence publication.
- Retain unknown events; reject malformed framing, ambiguous dropped syscall pairs, and missing completion.

## Review Focus

- Never filter out an event used by the strict parser or its negative guards.
- Never mix a dropped write with another process or syscall's resume.
- Tracer success alone must not admit an incomplete collector output.
- File permissions and trusted path selection must remain unchanged.

## Task 1: Host pipe and collector

**Files:** `.github/scripts/desktop_cache_trace_filter.py`, release launcher, tracer launcher, and focused tests.

**Interfaces:** `collect(raw, destination, *, line_limit, file_limit)` copies retained original bytes; the CLI writes completion only after close. Only `record_store=True` with an explicit trusted collector changes the release output destination.

- [ ] Add and run RED tests for unrelated paired writes, all evidence-preserving paths, limits, and missing completion.
- [ ] Wire the pipe without changing candidate execution. Run unit tests, compare archived evidence before/after, and verify a physical small stock daemon trace via a pipe with no raw file.
- [ ] Run full checks and independent review. Merge default-off and dispatch one no-writer rehearsal on the protected commit.
