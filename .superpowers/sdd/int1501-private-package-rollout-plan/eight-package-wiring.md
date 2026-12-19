# Eight-package wiring implementation plan

> Implement task by task with red/green tests, independent task review, and final integration review.

**Goal:** After v0.1.4 is frozen and its inputs approved, the operator can manually start the existing protected packaging flow without another workflow code change. This phase does not dispatch eight-package validation.

**Architecture:** Extend the registered Client release workflow, not the dormant draft as a separate entry. Reuse the live admission binding, verified Jammy payload and tar handoff, exact-eight contract, and existing release boundary. Draft jobs that deliberately refuse execution are references, not implementation.

**Tech stack:** GitHub Actions, Python release controllers, existing native packagers and locally pinned Jammy checks.

**Approved design:** One Linux compile; independent package verification; only final aggregation waits for eight. Keep the real packaging gate disabled. No signing, notarization, publication, update changes, budget or IAM changes in this phase.

## Acceptance tasks

- [ ] **Scope and entry:** In `.github/workflows/desktop-release.yml`, `.github/workflows/desktop-build.yml`, and `.github/scripts/test_desktop_release_caller.py`, test that ordinary and qualification-only runs cannot start any format or the final aggregate, and that packaging needs protected manual entry plus same-run candidate admission and versioned approval. Keep tar policy disabled and do not wire an automatic release.
- [ ] **Linux formats:** In `.github/workflows/desktop-build.yml` and `.github/release-drafts/`, identify and replace held format steps with real existing packager invocations for DEB/RPM/AppImage and finish tar/Arch/Flatpak verification wiring. Assert that DEB/RPM/AppImage/tar consume ID- and digest-bound outputs of `linux_build_payload` only; Arch/Flatpak consume the same tar ID/hash; no consumer calls a compiler or waits for a native/sibling job. Reject tampered inputs and missing protected notices instead of substituting fixtures.
- [ ] **Native formats:** In `.github/scripts/desktop_build_native.py` and `.github/workflows/desktop-build.yml`, add private verified byte handoffs for MSI and DMG, or package in each corresponding native lane before losing its verified staged bytes. Add tests that each format binds its platform, target, source and build/run to the exact staged binary, does not recompile, and cannot accept other-run bytes.
- [ ] **Final gate:** Wire `.github/release-drafts/aggregate_release_draft.py` and its tests into the protected real graph. Assert that only the aggregate requires all eight verified format receipts; reject missing, extra, duplicate, failed, expired and wrong-candidate receipts. Use existing manual promotion checks without adding a publishing action.
- [ ] **Integration:** Run pinned-SDK `.github/scripts` discovery, network-disabled Jammy `.github/release-drafts` discovery, ShellCheck-backed `check-protected-caller-lint.py`, and `git diff --check`. Obtain task reviews and a final broad review. Verify no packaging dispatch, policy still disabled, and no cache/secret/permission regression.
- [ ] **Handoff:** Use the `intcad-doc` repository workflow's Documentation navigability standard and Writing references. Document manual start, frozen source and approved inputs, format readiness and remaining hosted acceptance. Do not label real packages as qualified or fabricate timing.

## Separate hosted cache validation

The protected cache-only retry is Client `47759162140/1`, `main@81a5b7a`, Linux switch on and tar, Windows cache and macOS cache off. Before a warm dispatch, require evidence of a real S3 write; a green fail-soft job does not establish this. Verify actual restore, materialization and compiler hit counters separately. Report runner minutes as observed, not a budget guarantee.
