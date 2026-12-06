# Seeded Cache Worker Ownership Implementation Plan

> **For agentic workers:** Use superpowers:executing-plans and test-driven development.

**Goal:** Let stock sccache update the seed entry's timestamps without weakening the sandbox or verity.

**Spec:** [Seeded cache worker ownership](../specs/2026-12-05-client-seed-worker-ownership-design.md).

## Global Constraints

Keep the strict verifier, cache keys, trace limits, workflow admission, and cloud permissions unchanged. Do not make the seed root or directories worker-owned. Fail closed on ownership or mode errors.

## Review Focus

The controller must still read the seed digest and bytes after the build; only the leaf changes owner. The worker must not gain content-write ability beyond fs-verity's protection. The exact commands must run before the sandbox probe and release.

### Task 1: Transfer only the leaf ownership

- [x] Add a failing `_allow_worker` test that requires directory ACLs, leaf ACL removal, worker ownership, and mode `640`, plus a failure path.
- [x] Change `desktop_cache_release_launch.py` to remove any leaf ACL, chown the leaf to `65534:<controller gid>` with `sudo`, apply mode `640`, and verify controller readback before the probe.
- [x] Update the probe to request explicit timestamps. Verify group read and worker explicit-time ownership in an offline container, plus the stock miss/hit reproduction.
- [ ] Obtain task review, scoped re-review after fixes, and final branch review. Do not dispatch under this task.

### Task 2: Return the novel object to the controller

- [x] Add failing tests for the exact chown/chmod commands and for a symlinked parent.
- [x] Hand back only the expected regular single-link novel file and its two real parent directories after the sandbox exits; leave malformed, symlinked, or missing paths for strict rejection.
- [x] Run the full scripts suite and preserve actionlint/diff checks.
- [ ] Include both ownership fixes in task review, scoped re-review, and final branch review.
