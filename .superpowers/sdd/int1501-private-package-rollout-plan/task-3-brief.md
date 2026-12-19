### Task 3: Enable the first authorized real formats

**Files:** `.github/workflows/desktop-build.yml`, `.github/release-drafts/make_linux_tarball.py`, `.github/release-drafts/test_make_linux_tarball.py`, `.github/scripts/verify_linux_fanout.py`, and the pinned candidate's `desktop/packaging/linux/{package.sh,nfpm.yaml}` as read-only references.

- [ ] Build the per-format approval record from the exact staged file list: Agent and assets (including permission to use/distribute them for this private stage), notices, desktop metadata, helper/dependency files, target runtime, and tools pinned by digest. Record missing approvals explicitly; engineering can pin tools but cannot confer rights.
- [ ] Add refusal tests for another format's approval, one unapproved or substituted stage member, and a changed staged binary. Verify RED before implementing.
- [ ] Stage only approved, hash-matched content in a new isolated directory from the verified Linux payload. Invoke the existing Jammy tarball producer for tar; for DEB reuse the applicable packaging recipe without its build path, with reviewed metadata and pinned tools. Keep unauthorized formats held; no diagnostic or inert package substitutes for a product package.
- [ ] Run focused packaging/unit checks, `actionlint`, and the required Jammy checks. Review and commit. On the real approved candidate, record the format's package digest and run applicable install/launch/upgrade/recovery checks as soon as that format is ready. Arch and Flatpak depend only on published, independently read-back tar bytes, not DEB; demonstrate Flatpak ABI compatibility before reuse.

