# Client Cache Workflow Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Connect the default-off Client proof workflow to its existing sealed full-desktop controller with three separately scoped sessions.

**Architecture:** Preserve the existing shared-to-private copy. Bind its verified receipt directly to the traced controller, issuing seed-only and novel-write sessions lazily around the offline build. Require a fresh versioned authority digest before trusted host setup; keep the no-OIDC lane and ordinary desktop release workflow unchanged.

**Tech Stack:** Python unittest, pinned botocore, GitHub Actions Ubuntu 22.04, stock sccache 0.18.0.

**Spec:** [Client cache proof workflow](../specs/2026-12-05-client-cache-workflow-design.md).

## Global Constraints

- Existing Client role, exact prefixes and unchanged release workflow; no IAM changes, retries after a PUT attempt, or public/private raw artifact uploads.
- Protected `main`, exact workflow SHA and actor, attempt 1 only. Existing `trusted-setup-v1` does not approve the larger job.
- The no-OIDC lane stays synthetic and must be disarmed after its one run. Before live switches can be enabled, verify the landed revisions, physical runner, effective authority, prefix exclusivity and receipt handoff.

## Review Focus

- V1 digest must not admit the V2 job; no-OIDC and live paths remain mutually exclusive.
- Foreign prefix, wrong seed, seed-as-novel and additional novel keys must fail before minting STS.
- Copy, seed import and novel export must not reuse a credential session.
- Failure after a copy or export attempt must not produce a success receipt or issue another write.
- Candidate/private output, GitHub tokens and AWS credentials must not cross the release sandbox boundary.

## Task 1: Scoped controller bridge

**Files:** `.github/scripts/desktop_cache_copy_runner.py`, `desktop_cache_proof_sessions.py`, `desktop_cache_workflow_proof.py`, the launcher/controller seed-volume integration, and focused Client tests.

**Interfaces:** `private_session_policy(private, seeds, novel, run) -> str` for one pinned seed and at most one novel key; share the existing stock endpoint checks and single-PUT transport guard. `run_desktop_proof(ledger, *, run, private, context, mint) -> dict` calls the existing `qualify_traced_desktop` controller with distinct lazy reader/writer factories on the verified dedicated ext4 seed volume; validate exact key sets before calling the provider. `mint(phase, policy)` creates a fresh session.

- [x] Write and run RED tests for exact private session permissions, denied scopes, and lazy writer creation after proof.
- [x] Implement policy generation and orchestration; existing copy policy remains unchanged.
- [ ] Run the same focused tests GREEN, then the Client script suite and independent review.

## Task 2: Default-off workflow entry

**Files:** `.github/workflows/cache-private-copy.yml`, `.github/scripts/desktop_cache_copy_runner.py` and existing protected desktop preparation helpers.

**Interfaces:** `--desktop-proof --ledger PATH` runs only after successful versioned admission and exact safe checkout, reusing the original copy and desktop controllers. It produces the private ledger at `PATH` and `desktop-proof.json` alongside it on success. Use a fresh controller-owned scratch directory, pinned source checkout with no persisted credentials, bounded official stock binary acquisition and artifact allowlist.

- [ ] Add RED checks for the V2 authority digest, immutable actor/SHA and artifact pins, unchanged no-OIDC job, candidate checkout ordering, and upload allowlist with only structured private receipts.
- [ ] Implement entry workflow and trusted preparation with no candidate shell execution outside the existing sandbox; preserve empty input as the no-OIDC condition. Do not arm either live lane.
- [ ] Verify with simulated GitHub/STS/S3, Python suite, `actionlint`, and a fresh review. Record the exact landed SHAs and runner qualification separately before a real run.
