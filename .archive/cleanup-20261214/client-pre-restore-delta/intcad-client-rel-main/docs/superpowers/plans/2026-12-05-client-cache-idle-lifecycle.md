# Client Cache Daemon Lifetime Implementation Plan

> **For agentic workers:** Use superpowers:executing-plans to implement the plan. Steps use checkbox syntax for tracking.

**Goal:** Keep the two local cache daemons alive until the controlled release shutdown.

**Architecture:** The existing `_lane_env` pins the daemon idle policy. The existing supervisor retains ownership of cleanup.

**Tech Stack:** Python unittest, stock sccache 0.18.0, network-isolated local fixture.

**Spec:** [Client cache daemon lifetime](../specs/2026-12-05-client-cache-idle-lifecycle-design.md).

## Global Constraints

Keep the strict verifier, compile recipes, cache keys, trace limits, workflow defaults, and S3 permissions unchanged.

## Review Focus

Both lanes receive the pinned value despite an inherited override; Cargo does not. Existing failure and cleanup tests must still pass.

### Task 1: Pin the local lifetime

- [x] Add `test_supervisor_pins_idle_policy_to_both_local_lanes` to `.github/scripts/test_desktop_cache_release_launch.py`. Assert `0` at both start and stop calls and no idle value in Cargo.
- [x] Run the focused test and observe failure.
- [x] Add `SCCACHE_IDLE_TIMEOUT: "0"` to `_lane_env` in `.github/scripts/desktop_cache_release_worker.py`.
- [x] Run the scripts suite, actionlint and an offline stock comparison.
- [ ] Complete final branch review before default-off merge.
