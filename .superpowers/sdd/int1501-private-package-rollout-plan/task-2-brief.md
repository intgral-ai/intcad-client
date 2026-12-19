### Task 2: Start Linux acceptance without waiting for Windows or macOS

**Files:** `.github/workflows/desktop-build.yml`, `.github/scripts/test_desktop_build_native.py`, `.github/release-drafts/desktop-release.yml`, `.github/release-drafts/test_desktop_release_workflow.py`, and the existing `linux_build_payload{,_github}.py` modules and tests.

- [ ] Add a registered-DAG regression asserting that the Linux payload verifier needs the Jammy `build` job and release admission only, and that Linux formats have no transitive Windows/macOS dependency. Add rejection cases for missing same-run outputs and another attempt's artifact.
- [ ] Run both workflow-focused suites and confirm RED on the active graph.
- [ ] Take payload/receipt IDs and archive digest from authenticated upload outputs. Supply release identity pins from protected admission and independent inventory/binary measurements from the trusted controller's staged output before upload, not from the downloaded ZIP. Connect the by-ID verifier and pass its fixed facts to the format jobs. Preserve the one Linux compilation, existing manual entry, and existing artifact scope.
- [ ] Run workflow/payload suites and `actionlint`, review and commit. The first real gated run must show the Linux verifier able to start while a native sibling is still running; if timings are reversed, use the job dependency and timestamps to establish that no sibling was required.

