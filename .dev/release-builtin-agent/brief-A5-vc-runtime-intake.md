# Brief A5: import the Microsoft VC++ runtime materials into the client (implementation)

English in code, comments, docs, commits. Commit locally only: no push, PR, merge, workflow dispatch, or
delegation.

## Workspace
`git -C /home/hyjing/Code/intgral/intcad-client-rel-unfreeze worktree add -b release/vc-runtime-intake /home/hyjing/Code/intgral/intcad-client-rel-vcrt origin/develop`
(repo intgral-ai/intcad-client, develop = `4d7eeb30`).

## Why
Release packages carry the built-in agent (`mastra-agent/`). On Windows, two of its native modules
(`@libsql/win32-x64-msvc`, `@ast-grep/napi-win32-x64-msvc`) import `VCRUNTIME140.dll`; on a clean Windows 11
the agent cannot start without it (`ERR_DLOPEN_FAILED`; evidence
`/home/hyjing/Code/intgral/.dev/release-builtin-agent/win-agent-smoke.log`, and 28/28 with the runtime present:
`win-agent-smoke-vc.log`). The owner decided (2026-12-14) to ship the runtime app-local, using the mechanism
the client already has (`desktop/crates/ui-egui/src/runtime_terms.rs`, `desktop/apps/solidcraft/src/runtime_assent.rs`,
`desktop/assets/platforms/windows/solidcraft.wxs` lines ~70–85 and ~170: licence page, `INTCAD_RUNTIME_TERMS`,
`vc-runtime-accepted.json`). The materials that mechanism expects were never imported into the client.

## Source (read-only)
Old monorepo `/home/hyjing/Code/intgral/intcad`, private donor commit `70e6855475aa55906128f8b7fd022259fbf062a4`
(the same donor the client's `desktop/SOURCES.tsv` column `source_sha256_70e6855` refers to). The runtime work
starts at `7ea021a51f` ("Ship the Microsoft Visual C++ runtime with the Windows Assistant") and later commits
up to the donor. Read with `git -C /home/hyjing/Code/intgral/intcad show 70e6855:<path>`.

Files to import from donor `packaging/windows/` into client `desktop/packaging/windows/`, byte-for-byte:
`VC-RUNTIME-TERMS.txt`, `VC-RUNTIME-NOTICE.txt`, `INTCAD-LICENSE.rtf`, `vc-runtime-files.json`,
`vc-runtime.ps1`, `vc-runtime-compliance.md`, `agent-runtime-probe.mjs`, `agent-acp-probe.mjs` — first check
which of these exist at the donor (list `git ls-tree 70e6855 packaging/windows/`), and whether any other donor
file is required by them (e.g. `installed-check.ps1` sections, `scripts/ci/package_contents.py`). Import only what
the runtime staging/verification and the MSI licence page need; list what you left out and why.

## Required
1. Import the files verbatim (keep Git modes). Record each in `desktop/SOURCES.tsv` with the donor SHA-256 and
   working SHA-256 (equal → `verbatim`) and a rights basis naming the owner decision of 2026-12-14 (#204) and the
   2026-11-27 owner/PP confirmation recorded in `vc-runtime-compliance.md`. Follow the format and the checks in
   `tests/test_product_attribution.py` (it must pass).
2. Reconcile paths: the donor files may refer to monorepo paths (`packaging/...`, `scripts/...`, `docs/...`). Do
   not edit the imported bytes; instead add a short client note (`desktop/packaging/windows/SOURCE-INTAKE.md`,
   a new section) mapping each donor path reference to its client location or stating it is absent, and stating
   that no packaging entry point uses these files yet (the release workflow on `main` will).
3. Verify consistency with the client's existing consumers: the receipt fields `runtime_terms.rs`
   (`carried_runtime`) reads from `vc-runtime-receipt.json` and the file names it expects
   (`VC-RUNTIME-TERMS.txt`, `vc-runtime-accepted.json`); the WiX variables/properties in `solidcraft.wxs`
   (`LicenseRtf`, `INTCAD_RUNTIME_TERMS`). Report any mismatch rather than fixing it silently.
4. Run `python3 -B tests/test_product_attribution.py` and `git diff --check`.

## Report
Commit SHA; the imported files with donor/working digests; files left out and why; the path-mapping note;
any mismatch with the client's consumers (file:line). End with `Simpler alternatives:` if you saw one.
