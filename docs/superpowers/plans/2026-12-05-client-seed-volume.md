# Client Seed Volume Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Qualify a small dedicated verity seed volume on protected hosted Jammy without cloud access.

**Architecture:** Provision one 64 MiB ext4 loop image under fresh scratch. Verify backing path and mount flags before allowing the existing no-OIDC host probe to test real filesystem and trace controls.

**Tech Stack:** Python, e2fsprogs, util-linux, Jammy, fs-verity.

**Spec:** [Client seed volume](../specs/2026-12-05-client-seed-volume-design.md).

## Global Constraints

- No AWS permissions or credentials for qualification. Live switches stay off. No fallback and no release workflow changes.
- Only a new run-owned image and mount may be formatted, mounted or unmounted. Use normal unmount, never force or lazy cleanup.

## Review Focus

- Wrong mount point, source, backing file, filesystem or flags deny use.
- Failed creation never unmounts an existing unrelated device; failed probe still unmounts the verified image.
- No mounted-seed test may report success on the default `/tmp` filesystem.

## Task 1: Qualify the dedicated volume

**Files:** `.github/scripts/desktop_cache_seed_volume.py`, `.github/scripts/test_desktop_cache_seed_volume.py`, `.github/scripts/desktop_cache_trace_probe.py`, `.github/workflows/cache-private-copy.yml`.

**Interface:** `seed_volume(scratch) -> context manager[Path]` creates and verifies the run-owned seed parent and performs normal cleanup.

- [ ] Write RED tests for successful isolated mount, wrong backing/flags, mount failure and probe failure cleanup.
- [ ] Implement the bounded volume and invoke it only in the no-OIDC job with pinned runner tools. Preserve the existing real seed/pid/socket predicates.
- [ ] Run focused and full tests, `actionlint`, diff checks, and fresh review; land default-off, then dispatch one new no-OIDC qualification at the exact protected revision and disarm.
