# Client Strict Trace Reason Codes Implementation Plan

> **For agentic workers:** Use superpowers:executing-plans and test-driven development for the diagnostic-only change.

**Goal:** Identify the rejecting strict check without releasing raw evidence.

**Scope:** The hosted run `47571367567/1` reached `strict-trace` after the offline build and sealed-seed readback. Archived traces reject at an unfinished syscall, but neither is the hosted trace. Do not change the strict verifier, evidence collection, workflow, or S3 behavior.

**Task:** In `.github/scripts/desktop_cache_readonly_rehearsal.py`, classify the caught exception at the strict verification call, before seed-volume cleanup. Map exact, fixed verifier errors to closed-set codes in `.github/scripts/desktop_cache_rehearsal_reasons.py`; return `unknown` for an unrecognized error. Emit no exception text, paths, or payloads.

- [x] Extend `test_successful_build_still_requires_strict_trace_and_unchanged_seed` with known and unknown errors, a path-bearing file-policy failure, simultaneous verifier and cleanup failures, success, and a different-stage failure. Observe the regressions before implementing the fixes.
- [x] Add the diagnostic-only field. Keep the result failed on refusal.
- [x] Run the script suite and check the archived sample.
- [ ] Recheck the fixes and review the exact branch before integration or a hosted run.
