# Task 2 report — Start Linux acceptance without waiting for Windows or macOS

Status: **PASS** for the committed offline DAG/wiring contract.
Live protected gated-run timing: **NOT_RUN** (no owner approval, no
`PLATFORM_EVIDENCE_TOKEN`, no dispatch). Package authorization: **BLOCKED by
design** and still owned by Task 3.

## Identity

- Repository: `intgral-ai/intcad-client` worktree
  `/home/hyjing/Code/intgral/intcad-client-int1510-rollout`
- Branch: `int1510/private-package-rollout`
- Base: `5500a7638728a9631fda83763aba91344de43488`
  (`ci: harden the release admission boundary`)
- Head: `555a1515d15a7ad61dcb18d9f56478cd40f95ed7`
  (`ci: start Linux payload verification without native siblings`)
- Working tree after commit: clean
- Commit identity used locally: `OpenCode <opencode@localhost>` (no persistent
  Git configuration change). No push, merge, dispatch, package, publish, cache,
  AWS, GUI, CAD compile, or subagent delegation was performed.

## What changed

### Registered graph — `.github/workflows/desktop-build.yml`

- Added job `linux_build_payload` with exactly
  `needs: [build, release_admission]`.
  - `runs-on: ubuntu-22.04`, release-only through the release admission result,
    first attempt only, same-run `run_id`/`run_attempt` checks for both
    predecessors, and non-empty exact upload/measurement outputs.
  - Job permissions are only `actions: read` and `contents: read`.
  - Checks out only the trusted control revision
    (`ref: ${{ github.workflow_sha }}`, `persist-credentials: false`). It never
    checks out the candidate.
  - Uses `${{ github.token }}` only for the fixed by-ID artifact reads. It does
    not read `PLATFORM_EVIDENCE_TOKEN` or any external credential.
- Extended the existing Jammy `build` job with a `build` step id and job outputs
  for the trusted controller's pre-upload measurements:
  `engine_revision`, `source_revision`, `source_tree`, `lock_sha256`,
  `inventory_sha256`, `inventory_bytes`, `intcad_sha256`, `intcad_bytes`,
  `intcad_cli_sha256`, `intcad_cli_bytes`, and `workflow_sha`.
  - The existing upload outputs remain the source of `artifact_id`,
    `receipt_artifact_id`, and the normalized `archive_sha256`.
- Extended `release_admission` outputs with `source_revision`, `source_tree`,
  `lock_sha256`, and `workflow_sha`; the admission record already carried them.
- No new build step, no second Linux compile, no new dispatch entrypoint, and
  no change to the uploaded artifact membership
  (`intcad`, `intcad-cli`, `inventory.json`). Ordinary direct dispatch remains
  unchanged because `release_admission` and therefore the verifier are skipped.

### Verifier wiring

The verifier job has two steps:

1. `prepare` calls
   `linux_build_payload_github.prepare_from_environment()` with:
   - protected admission facts (`RELEASE_*`): approved flag, binding and
     qualification digests, Engine revision, source revision/tree/lock, run,
     attempt, workflow SHA;
   - authenticated Jammy job outputs (`BUILD_*`): payload/receipt IDs, archive
     digest, run/attempt/workflow, source/Engine facts, inventory and both
     binary SHA/size measurements.
   It refuses missing values, attempt 2, different run/workflow, different
   source/tree/lock, different Engine, identical payload/receipt IDs, malformed
   digests, and invalid sizes. It writes private mode-0600 `pins.json` and
   `receipt.json` under `$RUNNER_TEMP/intcad-linux-build-payload/` (mode 0700)
   and emits their absolute paths as step outputs.
2. `verify` runs the existing `linux_build_payload_github.py` by-ID transport
   with `INTCAD_LINUX_BUILD_GH_PATH` resolved to an absolute `gh` executable,
   `INTCAD_LINUX_BUILD_GH_TOKEN: ${{ github.token }}`, and the prepared pins
   and receipt. On success it appends only fixed payload facts to
   `$GITHUB_OUTPUT`; `verified=true` is emitted only after full verification.

The verifier job exposes only small fixed facts:
`verified`, `artifact_id`, `archive_sha256`, `archive_bytes`,
`inventory_sha256`, `inventory_bytes`, `intcad_sha256`, `intcad_bytes`,
`intcad_cli_sha256`, `intcad_cli_bytes`, `engine_revision`, `source_revision`,
`source_tree`, `lock_sha256`, `run_id`, `run_attempt`, `binding_sha256`, and
`qualification_sha256`.

### Payload/receipt hardening — `linux_build_payload.py` and `_github.py`

- Removed the caller-supplied `archive_bytes` pin. The authenticated by-ID
  metadata is the only archive length authority; it is bounded by
  `MAX_PAYLOAD_BYTES`, must match the job-output archive digest, and the offered
  ZIP must match both that length and digest. The download is limited to the
  metadata length, not a fixed offered-ZIP bound.
- Added independent `inventory_bytes` to the pins. The inventory bytes must
  match that size, their own digest, and the archive member size before JSON
  parsing.
- Added `prepare_from_environment(environ=None)` to build the pins and producer
  receipt from job outputs only. The receipt is reconstructed from those
  outputs and is checked again against the separately uploaded receipt
  artifact.
- Added the optional `INTCAD_LINUX_BUILD_FACTS_OUTPUT` path for fixed
  `key=value` facts only. No archive bytes, raw provider data, or credentials
  are written there.
- The receipt serialization matches the existing protected receipt emitter
  exactly (compact, sorted, trailing newline), so the uploaded receipt artifact
  bytes and the job-output reconstruction compare byte-for-byte.

### Trusted controller — `.github/scripts/desktop_build_run.py`

- Added `staged_measurements(out)` to read the exact staged `inventory.json`,
  `intcad`, and `intcad-cli` before upload and return their SHA-256 and sizes.
  It also validates the staged inventory's candidate/run/Engine context and
  emits source, tree, lock, Engine, run, and workflow identity facts.
- Added `write_outputs()` and call it after the inventory is written and before
  the existing evidence upload step. A missing `GITHUB_OUTPUT` fails closed.

### Dormant graph — `.github/release-drafts/desktop-release.yml`

- Replaced the outer reusable call job `linux_x64` with a held local `build`
  job. The draft no longer contains `uses: ./.github/workflows/...`.
- `linux_build_payload` now needs `[build, admit]` (the draft's release
  admission) and gates on same-run/attempt, approved admission, and non-empty
  exact build facts. It exposes only held verified facts.
- Linux DEB/RPM/AppImage/tar consumers depend only on that verifier and require
  the new inventory/Engine/source facts.
- The draft remains unregistered under `.github/release-drafts`, still
  `workflow_call`-only, and every build/package/verification node remains a
  held step (`exit 78`). No packaging command or approval was added.

## TDD evidence

### RED before implementation

- `python3 -B -m unittest discover -s .github/scripts -p 'test_desktop_build_native.py'`
  — **FAILED**, 21 tests: 2 failures, 4 errors. The verifier job was absent
  (`KeyError: 'linux_build_payload'`), the build output block lacked the staged
  measurements, and the job set did not match.
- `python3 -B -m unittest discover -s .github/release-drafts -p 'test_desktop_release_workflow.py'`
  — **FAILED**, 14 tests: 45 failures, 2 errors. The draft still used
  `linux_x64`/`needs.linux_x64`, had the outer reusable call, and lacked the
  local verifier facts and transitive no-native assertions.
- `python3 -B -m unittest discover -s .github/release-drafts -p 'test_linux_build_payload_github.py'`
  — **FAILED**, 28 tests: 36 failures, 46 errors. `PINS_FIELDS` still required
  `archive_bytes`, the prepared-input function did not exist, and the metadata
  length was not the accepted authority.
- `python3 -B -m unittest discover -s .github/scripts -p 'test_desktop_build_scratch.py'`
  — **FAILED**, 1 error: the controller did not emit staged measurement outputs.
- The focused new assertion
  `test_archive_length_is_not_a_caller_supplied_pin` failed against the old
  `LinuxBuildPayloadPins` field of the same name by construction; it passed
  after the interface change.

### GREEN after implementation

| Check | Result |
|---|---|
| `python3 -B -m unittest discover -s .github/scripts -p 'test_desktop_build*.py'` | **PASS**, 54 tests, 2 skipped |
| `python3 -B -m unittest discover -s .github/release-drafts -p 'test_desktop_release_workflow.py'` | **PASS**, 14 tests |
| `python3 -B -m unittest discover -s .github/release-drafts -p 'test_linux_build_payload.py'` | **PASS**, 27 tests |
| `python3 -B -m unittest discover -s .github/release-drafts -p 'test_linux_build_payload_github.py'` | **PASS**, 30 tests |
| `python3 -B -m unittest discover -s .github/release-drafts -p '*.py'` | **PASS**, 222 tests, 4 skipped |
| `python3 -B -m unittest discover -s .github/release-drafts -p '*qualification*.py'` | **PASS**, 37 tests |
| `python3 -B -m unittest discover -s .github/release-drafts -p 'test_actual_platform_eligibility.py'` | **PASS**, 4 tests |
| `actionlint` | **PASS**, exit 0 |
| `actionlint .github/release-drafts/desktop-release.yml` | **PASS**, exit 0 |
| `git show --check --oneline HEAD` / `git diff --check` | **PASS**, exit 0 |
| `python3 -B -m py_compile` on changed Python files | **PASS**, exit 0 |

The full `.github/scripts` discovery (`test_*.py`) reports 283 tests with 1
failure and 4 errors in the unchanged `test_client_cache_pilot_session.py`
under host Python 3.14.7. This is the same pre-existing failure reported for
Task 1 and is outside Task 2's changed files.

## Requirement mapping

- **Verifier depends directly on Jammy `build` and release admission only**:
  `needs: [build, release_admission]`; static tests assert the exact list and
  gate tokens.
- **No transitive Windows/macOS Linux dependency**: registered workflow
  closure from `linux_build_payload` is `build`, `admit`; draft Linux closure is
  `build`, `admit`; no native jobs. Both suites assert it, and the draft has no
  reusable-workflow call.
- **Missing same-run outputs / another attempt refused**: gate checks run,
  attempt, exact non-empty IDs/digests; `prepare_from_environment` refuses
  missing/cross-run/cross-attempt values; transport and payload tests refuse a
  different run, attempt 2, changed receipt, and cross-attempt metadata.
- **Payload/receipt IDs and archive digest from upload outputs**: build job
  outputs come from `steps.evidence`/`steps.receipt_upload`; no candidate or
  inventory field selects them.
- **Release identity from protected admission**: `prepare` uses release
  admission source/Engine/workflow/run facts and refuses disagreements.
- **Independent inventory/binary SHA/size from controller staging**: build
  controller emits them from the staged files before upload.
- **Archive length from authenticated metadata, bound by job-output digest**:
  no length pin; metadata size bounded and digest-bound; download limited to
  that size.
- **Caller provenance over uploaded receipt alone**: receipt is reconstructed
  from job outputs and compared byte-for-byte to the uploaded receipt artifact.
- **Scoped permissions/credential**: verifier has only `actions: read` and
  `contents: read`; token is `github.token`; no new external credential.
- **Preserved upload membership, one Linux compile, manual entry, ordinary
  dispatch**: all asserted by existing and new tests.
- **Dormant graph held**: every build/package/verification node is `[*hold]`
  with `exit 78`; no packaging command; no new workflow.

## Unresolved activation and next owner

1. **Live admission still blocked.** The owner approval file
   `.github/release-drafts/platform_eligibility_approvals.json` remains empty
   and no `PLATFORM_EVIDENCE_TOKEN` exists in the repository. `release_admission`
   therefore fails closed before any provider read; the verifier remains
   skipped for ordinary dispatch and for an unauthorized release call.
2. **First real gated-run timing is NOT_RUN.** There is no protected release
   run with an approved admission. Structural evidence establishes the intended
   order: the verifier's only prerequisites are `build` and
   `release_admission`, while `windows` and `macOS` have no path into it. The
   first real gated run must record the verifier start time and a still-running
   native sibling, or use the job dependency and timestamps to show no sibling
   was required.
3. **Live transport not exercised.** The by-ID `gh` transport and signed
   artifact reads were tested only with the existing offline fake CLI. The
   first gated run is the live check.
4. **Package authorization remains out of scope.** DEB/RPM/AppImage/tar/Arch/
   Flatpak/MSI/DMG jobs remain held. Task 3 owns real per-format rights,
   staging, packaging, and acceptance. This task grants no package, signing,
   or publication authorization.
5. **No caller secret pass-through was added.** The dormant graph no longer
   calls the reusable build; format jobs will live in the same workflow so they
   cannot wait on an outer reusable result. If a future activation reintroduces
   a caller, it must not use the whole reusable result as a Linux readiness
   signal.

## Review notes

- The verifier deliberately checks out only control; candidate source identity
  arrives through protected admission and staged controller facts, not through
  a verifier-side candidate checkout.
- `linux_build_payload_github` remains the only production caller of
  `verify_linux_build_payload` in this draft.
- No raw archive bytes, provider response bodies, tokens, or private logs were
  written to Git or the report.

## Fix round 1/5 — pin the verifier GitHub CLI

Fix base: `555a1515d15a7ad61dcb18d9f56478cd40f95ed7`.
Fix head: `70ea0d755043b261e054af1dc80e2cfb68d9e0b0`
(`ci: pin the verifier GitHub CLI without PATH`). Working tree clean.

### Blocker addressed

The credentialed verifier previously resolved `gh` with `command -v gh` and
accepted whatever executable PATH supplied. That is removed. The verifier now
uses only the absolute path emitted by a separate, no-token provisioning step.

### New trusted provisioner

`.github/scripts/desktop_build_gh.py`:

- Fixed public identity:
  - official repository `cli/cli`, version `2.102.0`;
  - URL
    `https://github.com/cli/cli/releases/download/v2.102.0/gh_2.102.0_linux_amd64.tar.gz`;
  - archive SHA-256
    `bb766f710eef8ede859c18578c72c327597cd4c8a85b06001b1f3843c6019386`;
  - member `gh_2.102.0_linux_amd64/bin/gh`;
  - binary SHA-256
    `7469124f706944133d6a169691dd1c6c3511b12e85878d255e044e2948df4c9b`.
- Downloads without a token, with an empty proxy handler and HTTPS-only
  credential-free redirects. No `Authorization` header is constructed.
- Bounds the archive at 32 MiB and the binary at 64 MiB.
- Verifies the archive SHA-256 before opening the tar. It reads only the exact
  regular target member; missing, duplicate, symlink, hardlink, directory, and
  differently-named members are refused.
- Verifies the binary SHA-256 before writing it into
  `$RUNNER_TEMP/intcad-gh-cli/` (directory 0700, file 0700) and re-reads the
  written file for the same digest. It emits only `path=<absolute executable>`
  to `$GITHUB_OUTPUT`.
- The module is trusted control code in the protected checkout. It reads no
  token, does not search PATH, and does not use `shutil.which`.

`.github/workflows/desktop-build.yml`:

- Added a separate `provision_gh` step (no `env`, no token, no secret) that runs
  `control/.github/scripts/desktop_build_gh.py` before the credentialed verify
  step.
- The verify step now receives
  `INTCAD_LINUX_BUILD_GH_PATH: ${{ steps.provision_gh.outputs.path }}` and
  retains `INTCAD_LINUX_BUILD_GH_TOKEN: ${{ github.token }}` only there.
- Removed `command -v gh`, the shell `gh_path=...` fallback, and the PATH case
  check. The job permissions are unchanged: only `actions: read` and
  `contents: read`.
- The verifier module's existing `make_reader` requirement (absolute existing
  executable, never a bare PATH name) remains the second boundary.

### Nonblocking regression

`test_linux_build_payload_github.py` now extracts the exact literal producer
receipt emitter from `.github/workflows/desktop-build.yml`, runs it offline with
the fixture's authenticated facts, and compares its emitted receipt bytes with
`prepare_from_environment`'s reconstructed receipt. This catches field,
serialization, or ordering drift between the workflow emitter and receipt
preparation.

### Fix-round RED/GREEN

- RED before the fix:
  - `test_desktop_build_gh.py` failed to import because
    `desktop_build_gh` did not exist.
  - `test_desktop_build_native.py` failed 2 tests because the verifier still
    used `command -v gh` and had no `provision_gh` step/path output.
  - The actual local archive check initially exposed a bare-hex versus
    `sha256:`-prefixed comparison mismatch in the new provisioner; the
    production constants were normalized to the bare official digests and the
    actual fixture then passed.
  - The new receipt-emitter drift test passed with the current shared
    serialization, confirming the existing emitter and preparation contract
    already agree.
- GREEN after the fix:
  - `python3 -B -m unittest discover -s .github/scripts -p 'test_desktop_build*.py'`
    — **PASS**, 66 tests, 2 skipped (includes 12 new provisioner tests).
  - `python3 -B -m unittest discover -s .github/release-drafts -p '*.py'`
    — **PASS**, 223 tests, 4 skipped.
  - `actionlint` — **PASS**, exit 0.
  - `actionlint .github/release-drafts/desktop-release.yml` — **PASS**, exit 0.
  - `git show --check --oneline HEAD` / `git diff --check` — **PASS**, exit 0.
  - Full `.github/scripts` discovery remains 294 tests with the same
    pre-existing 1 failure / 4 errors in unchanged
    `test_client_cache_pilot_session.py` under host Python 3.14.7.

### Actual offline provisioning evidence

Using the controller's downloaded official archive read-only at
`/tmp/opencode/int1510-gh-pin.4SERGf/gh.tar.gz` (not committed, not vendored):

- archive SHA-256:
  `bb766f710eef8ede859c18578c72c327597cd4c8a85b06001b1f3843c6019386`;
- extracted binary SHA-256:
  `7469124f706944133d6a169691dd1c6c3511b12e85878d255e044e2948df4c9b`;
- binary size: `42,086,560` bytes;
- file mode `0700`, private parent mode `0700`, only member `gh`;
- `gh --version` exit 0: `gh version 2.102.0 (2026-09-30)`.

No network was used for this check; the archive bytes were read from the local
fixture and only the provisioner/extraction path ran.

### Remaining activation status

- Live protected gated-run timing remains **NOT_RUN**: no owner approval, no
  `PLATFORM_EVIDENCE_TOKEN`, and no dispatch. The DAG/wiring and offline
  extraction are verified; the first real run must still show the verifier
  starting while a native sibling is running, or establish from dependency and
  timestamps that no sibling was required.
- The official download and HTTPS redirect behavior is implemented and
  offline-tested with a fake opener, but not exercised against the live release
  host in this fix round.
- Package jobs remain held; Task 3 still owns real per-format authorization,
  staging, packaging, and acceptance.
