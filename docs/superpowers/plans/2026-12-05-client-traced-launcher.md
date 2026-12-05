# Client Traced Desktop Launcher Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Connect Client's sealed seed and full desktop checks to trace-derived, novel-only private export, with offline verification before any hosted work.

**Architecture:** A hosted-capable but dormant controller wraps exactly the existing release step using the existing bubblewrap boundary. A trusted sandbox supervisor owns two stock daemon lifetimes. After the sandbox and native checks finish, the controller binds the private trace and inventory to the existing qualification gate.

**Tech Stack:** Python `unittest`, Ubuntu 22.04 x86-64, bubblewrap, strace, fs-verity, stock sccache `0.18.0`.

**Spec:** [Approved launcher design](../specs/2026-12-05-client-traced-launcher-design.md).

## Global Constraints

- Base: private `int1452/client-traced-build` at `3d7a3f779ab41f845164bcd56498f8171018c874`. Do not update Client PR #29 or Platform PR #12.
- Keep `DESKTOP_RELEASE_ARGV` and the pinned checkout unchanged; retain the ordinary desktop entry point, artifact membership, and CLI evidence. No release workflow edits.
- Release sandbox: no network, fetch proxy socket, GitHub/AWS credentials, or host daemon socket. No unsealed seed fallback. Keep raw trace, cache objects and build output private.
- Run no hosted qualification, live S3 or historic full desktop rebuild. No IAM changes. Use only simulated providers for this plan.
- Keep the 64 KiB traced-object and 512 MiB parser trace limits. Capture must stop on overflow rather than consuming unbounded host storage. Do not use the currently space-constrained local `/tmp` for full trace verification.

## Review Focus

- Imported `0700`/`0600` seed is inaccessible to `nobody` as-is: prove effective worker access and actual nested guards without making it controller-external evidence or relaxing the protections (Task 1).
- Wrapper near-matches or a third sccache client must not enter a tracked lane; allow ordinary untracked rustc only where the trace policy allows it (Task 1).
- Wrong cache key, reused evidence or a same-shape Cargo invocation from another run must not substitute for the completed invocation's trace (Task 2).
- A nonzero exit, capture overflow, or surviving daemon must not produce a reusable receipt (Task 2).
- Native checks may fail after valid trace capture; no writer, PUT, or artifact promotion for the failed qualification (Task 2).

## Task 1: Isolated release execution

**Files:** `.github/scripts/desktop_build_isolation.py`; new `.github/scripts/desktop_cache_release_worker.py`, `.github/scripts/desktop_cache_release_launch.py`, and `.github/scripts/test_desktop_cache_release_launch.py`.

**Interfaces:** `launch_traced_release(sandbox, argv, offline, *, seed, inputs, trace, novel_cache) -> None`. `seed` is `SealedBuildSeed`; `inputs` is the controller-verified `ReleaseInputs` record defined in `desktop_cache_release_launch.py` containing the stock binary and the two independently pinned `TraceLane` recipes. The worker receives only read-only recipes, the fixed Cargo argv and sandbox-local paths. The caller owns fresh controller paths; no dispatch input specifies any of them.

- [ ] Add `test_traced_release_mounts_only_approved_inputs` asserting a preserved network/UID/seccomp boundary, a fresh novel cache, parent-first `/cache` and nested seed binds, no external sockets, no fetch proxy, no credential environment, and unchanged Cargo argv. Add a negative case for wrong mount shape and unreadable imported seed; do not accept a mocked permissions check as a physical mount proof.
- [ ] Add `test_worker_routes_exactly_two_pinned_invocations` asserting distinct sandbox-local sockets, exact match routing, no partial match to a tracked lane, verbatim forwarding for ordinary rustc, one Cargo launch, and both daemons stopped on build failure.
- [ ] Run `python3 -B -m unittest discover -s .github/scripts -p test_desktop_cache_release_launch.py -v`; record RED.
- [ ] Implement `ReleaseInputs` and `launch_traced_release(...)`. Use the existing `Sandbox` command construction with ordered nested mounts and the trusted store-recording tracer. Keep root-only capture outside the worker; preserve worker rights by staging only the verified cache tree for worker access under a controller-private parent. Prove the effective mount controls in isolation before accepting a result. Verify the stock binary by a repository-controlled SHA-256 and version; derive recipe pins from independent fixed-input evidence, not candidate output or the trace being admitted. Stop rather than substituting a guessed novel recipe if the fixed-input evidence is unavailable.
- [ ] Implement the sandbox PID-1 worker lifecycle and thin `RUSTC_WRAPPER` mode in `desktop_cache_release_worker.py`. Start both daemons with separate `/tmp` sockets and bounded caches. Wait for Cargo and daemon completion; propagate failure and let namespace teardown finish before returning. Keep the trace output path absent from sandbox mounts.
- [ ] Rerun the focused command; obtain PASS and request the scoped review before committing. If physical launcher verification is unavailable locally, report that result as `NOT_RUN`.

## Task 2: Bind same-run results before granting write

**Files:** `.github/scripts/desktop_build_run.py`; new `.github/scripts/desktop_cache_desktop_controller.py` and `.github/scripts/test_desktop_cache_desktop_controller.py`.

**Interfaces:** Extract `build_inventory(*, run, runner, toolchain, native_dependencies, qualification, build_result) -> dict` from the existing controller; keep the ordinary entry point using it. Add `qualify_traced_desktop(*, make_reader, make_writer, ledger, ledger_sha256, run, prefix, cache_parent, context) -> dict`; `context` is a controller-only `DesktopBuildContext` containing the verified candidate, toolchain, sandbox, fresh private scratch, fixed build facts and Task 1 `ReleaseInputs`.

- [ ] Add `test_controller_binds_one_run_and_writes_only_novel_key`: call the controller with simulated providers, a real strict two-lane trace fixture written only at launcher invocation, same-run inventory and temporary cache readback. Assert one fixed Cargo launch, both native-check phases before writer creation, unchanged seed, and exactly one conditional PUT of the trace-derived novel bytes.
- [ ] Add `test_controller_never_requests_writer_on_failure` for trace overflow/truncation, launcher failure or stale paths, wrong run or recipe, cache readback mismatch, and ELF/CLI failure. Assert zero writer calls and no retained publishable build output. No compatibility mode in the strict trace path.
- [ ] Run `python3 -B -m unittest discover -s .github/scripts -p test_desktop_cache_desktop_controller.py -v`; record RED.
- [ ] Share `build_inventory(...)` without changing ordinary build behavior. Implement `qualify_traced_desktop(...)` by passing a controller closure to `qualify_and_export`. Allocate fresh controller-owned trace and output; invoke `build_and_test` with only the release callback replaced. Construct `TracedDesktop` only after the callback has returned and ELF/CLI checks passed. Bind it to the inventory through `bind_traced_desktop`; do not publish staged binaries from this path. Leave all workflow dispatch gates untouched.
- [ ] Rerun focused tests, then all Client script tests with the pinned SDK, `actionlint .github/workflows/cache-private-copy.yml`, `git diff --check`, and the workflow no-diff check. Require scoped review, then an independent final branch review. Record full SHA and separate offline simulation evidence from hosted Jammy, live S3 and full desktop acceptance (`NOT_RUN`).
