### Task 4: Verify exact-eight promotion and report real timing

**Files:** `.github/release-drafts/aggregate_release_draft.py`, `.github/release-drafts/test_aggregate_release_draft.py`, `.github/release-drafts/verify_release_bytes.py`, and `intcad-doc/docs/system/testing-and-validation.md` after live evidence.

- [ ] Add acceptance checks: seven formats cannot roll forward; another SHA, altered tool/rights/qualification binding, or missing retained bytes blocks promotion; an exact valid eight can reach the existing signing/publication approval boundary without rebuilding. Confirm RED for any new behavior under test.
- [ ] Connect the existing exact-eight checks at final admission only. Keep the official matrix intact and AppImage `.zsync` handling subject to the existing release contract and explicit sidecar disposition. No automatic signing or public publishing.
- [ ] Run a protected real candidate, not a benchmark. Record candidate and controller SHAs, run/attempt, per-format readiness and acceptance times, artifact IDs/digests, critical path and runner minutes. Report both first candidate SHA → eight accepted packages and freeze → delivery, including external waits. When data is missing, report `NOT_RUN` or `BLOCKED`, not a success.
- [ ] After verification, update English Docs using current Writing references and normal Docs checks. Record the served Wiki revision or the access gap separately from the Docs commit. Complete independent final review before integration.
