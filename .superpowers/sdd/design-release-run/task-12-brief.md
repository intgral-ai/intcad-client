### Task 12: Single-platform rehearsals and the draft rehearsal

Base: the reviewed T11 head on `release/release-publish` (T11b `19822c39` reviewed PASS), after the T9–T11 branch review. New branch `release/rehearsal`, stacked on it. Design §8 “Rehearsal (I2)” and its lane table, §10 T12 and owner action 7, §6/§7 (what publication does), §3 (credentials, Rule R).

This task writes and tests the workflows. It does not run them: a hosted run needs the code on protected `main` (merges need owner approval), and the January quota reset. Cost per §8 is about 200 (`linux`), 320 (`msi`) and 1,220 (`dmg`) Linux-equivalent minutes.

**Ruling on secrets.** §8 says the rehearsal uses no environment and no secrets. Admission still needs the read-only `PLATFORM_EVIDENCE_TOKEN` to read the private Platform evidence. That token is already the single exception in `release_workflow_rules`. Allow exactly that token to be passed from `desktop-rehearsal.yml` to the reusable workflow, and extend the rule's allowlist by this one caller pair with a test. Everything else stays forbidden: no `release-signing`, no App key, no minisign key, no environment.

**Carried from the T9–T11 branch review (must be handled here):**
- `verify-release-secrets.yml:31–34,63` still installs `minisign` from apt and uses `RELEASE_APP_ID`. In 12b, move it to the locked `minisign` and `client-id: vars.RELEASE_APP_CLIENT_ID`. Then `RELEASE_APP_ID` can be deleted (owner action), without breaking the existing key check.
- `package_inputs.py:137,980–988` requires 72 hours of remaining artifact lifetime, but rehearsal artifacts are kept 3 days. Under a rehearsal binding only, use a lifetime threshold that is consistent with 3-day retention and the longest rehearsal (state the number and why). Keep the 72-hour release threshold unchanged, and test both.
- `release_publish.py:117,1449–1475` lists 100 releases per page with a 4 MiB response cap. Make the page size and cap explicit constants, record the measured response size in rehearsal evidence, and fail with a clear category rather than truncating.

#### 12a: `desktop-rehearsal.yml`

1. `workflow_dispatch` on protected `main` only, with the same caller guard as `desktop-release.yml` (repository, ref, `ref_protected`, actor ID, attempt 1). Input `lane`, one of `linux`, `msi` or `dmg`, validated strictly. It calls `desktop-build.yml` in rehearsal mode.
2. Rehearsal binding. The admission/binding marks the run as a rehearsal (for example a `purpose: rehearsal` field included in the binding digest). `release-publish.yml`/`release_publish.py` must refuse a rehearsal binding before any signing step. T13 must refuse it too. Tests cover the refusal.
3. Per lane, run only the jobs in the §8 table:
   - `linux`: Linux payload, `agent_linux`, `inputs_linux`, the Flatpak runtime check and inputs, the six Linux lanes including `.zsync`, the tar smoke and `release_stage` (Linux-only staging is allowed under a rehearsal binding; define and test what it stages).
   - `msi`: the Windows payload, `agent_windows` and its smoke, `inputs_windows` and `windows_msi`.
   - `dmg`: the macOS payload, `agent_macos` and its smoke, `inputs_macos` and `macos_dmg`.
   All other jobs skip, with correct skipped semantics: reuse the T11b `!cancelled()` and either/or pattern and the evaluator that models implicit `success()`. No publication, no `payload_record` reuse. Every build is cold with `release_env()`. The packaging policy stays `enabled: false` for real releases. Rehearsal mode must not depend on, and must not change, that switch; design and test how rehearsal enables packaging only for itself.
4. Artifacts: every artifact uploaded under a rehearsal binding is named `rehearsal-*` and kept 3 days, instead of the 7- and 90-day release retention. Change the names and retention through one helper or expression set, not 40 hand edits, and test it.
5. Collect the evidence each lane must prove (§8 “Proves” column) into one `rehearsal-evidence` artifact: cold timings per job (from the jobs API by the control job, not self-reported), the build-info check result, the DLL export and load record (`msi`), the WiX file count and decompile size (`msi`), the `hdiutil` and `codesign` identities and readback (`dmg`), the real Jammy tool use, the tar smoke, `.zsync` and Git in the Flatpak runtime (`linux`). Self-reported records stay labelled self-attested.

#### 12b: draft rehearsal in `verify-release-secrets.yml`

Add a manual draft rehearsal to the existing `verify` job (the second allowed `release-signing` reference). It uses concurrency group `intcad-releases-publish`, the App token via `client-id` (`vars.RELEASE_APP_CLIENT_ID`) and the locked `minisign`. Reuse `release_publish.py` functions instead of a second implementation. It:
1. runs the publication preflight, drafts included;
2. creates a draft with tag `rehearsal-<run_id>` and a small fixed asset set, including a signed `SHA256SUMS.txt` with trusted comment `Intcad rehearsal-<run_id>` (never `Intcad v<version>`, so the client can never accept it);
3. uploads, reads back by metadata and bytes, verifies the signature;
4. deletes the draft and the tag by ID, and confirms both are gone.
It must never PATCH `draft:false`. Add a static test that the rehearsal path has no publish call. Run this path only on manual dispatch with an explicit input. The existing key-check behaviour stays the default and unchanged.

Rules: test first, fake API only, no real network or secret, fixed error categories, strict integers, explicit env, tokens removed before subprocesses, and `release_workflow_rules` guards extended, not bypassed. Run both full suites (the Jammy read-only offline container, and the hash-locked SDK with RUSTC_WRAPPER/SCCACHE_* cleared), protected caller lint with `SHELLCHECK=/nix/store/bspf6ka6ck7dlfy00vgpgdkr81sbmi2m-shellcheck-0.11.0-bin/bin/shellcheck` and `git diff --check <base>..HEAD`. Local named commits, one or more per part. No delegation, push, PR, cloud run, secret access, enabling packaging or release. Report in `task-12a-report.md` and `task-12b-report.md` (Chinese), including the exact owner steps to run each rehearsal in January.
