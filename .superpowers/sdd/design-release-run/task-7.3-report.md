# Task 7.3 report — per-lane assembly from verified same-run inputs

**Status:** DONE (local implementation, tests and local commits; not pushed).
**Branch:** `release/same-run-inputs`
**Base:** `65e11b46b123f792fb70832e3498c1cc380b1b04`
**Initial commit:** `c0e78301c13a65a8e31bd399ec120fce50512c37`
**Round 1 fix commit:** `272727fd1cd321ba57afe95a69c787cd5cf26d64`
**Scope:** `.github/release-drafts/package_assemble.py`,
`package_assemble_fanout.py`, `package_assemble_native.py` and the new
`test_package_assemble_same_run.py`. No change to `agent_inputs.py`,
workflows, policy, tool lock, candidate execution, signing, push/PR, cloud job,
secret access or delegation. Report is intentionally untracked.

## Exact API

`package_assemble` now accepts either the existing waiting-run pair
`(ReleaseInputs, AgentBuild)` or the verified T7a/T7.2 pair
`(LinuxInputs|NativeInputs, agent_inputs.AgentInputs)`:

```python
package_assemble.stage(release, agent, work, *, source, local_reference=False)
package_assemble.assemble(
    kind, release, agent, tools, work, *, source, staged=None, opener=None,
    image=None, zstd=None, local_reference=False, tarball=None,
    runtime_check=None, git_tree=None, dmg_manifest=None,
)
```

- Linux kinds `tar`, `deb`, `rpm`, `appimage`: require
  `(LinuxInputs, AgentInputs(lane="linux"))` on the same-run path; reuse the
  existing `Staged` tree and shared auxiliary archive.
- Fan-out kinds `arch`, `flatpak`: through `assemble_fanout`; require
  `(LinuxInputs, AgentInputs(lane="linux"))`; keep the Flatpak runtime-record
  requirement and verified Git tree; `predict_tarball(artifacts, release, work)`
  now accepts `ReleaseInputs` or `LinuxInputs`.
- `msi`: through `assemble_native`; require
  `(NativeInputs(kind="msi"), AgentInputs(lane="msi"))`; prepare the verified
  WiX kit with the existing Linux fixture/tool path.
- Same-run `dmg` is deliberately split; `assemble("dmg", ...)` without
  `dmg_manifest` refuses and never plans/fetches Apple tools:

```python
package_assemble_native.stage_dmg(lane, agent, tools, work, *, source) -> DmgStage
package_assemble_native.assemble_dmg(
    manifest, lane, agent, tools, work, *, source, opener=None, image=None,
) -> NativeArtifacts
# Thin generic entries also exist:
package_assemble.assemble("dmg", ..., dmg_manifest=<abs manifest path>)
```

`DmgStage` (`kind`, `root`, `stage`, `manifest`, `manifest_sha256`, `files`,
`origins`) writes `<work>/dmg/stage/` and `<work>/dmg/stage-manifest.json`.
`stage_dmg` calls neither `_kit_plan` nor `_fetch_kit`. `assemble_dmg`
reconstructs the stage freshly from the verified lane, agent and candidate,
requires byte equality with the supplied manifest **before** calling
`_kit_plan`/`_fetch_kit` for Apple's tools, then emits the final approval,
toolchain evidence and lane intake/readback.

Shared internals split cleanly:

- `ReleaseContext` + `_context(release)`: shared binding/run/admission checks
  for `ReleaseInputs`, `LinuxInputs` and `NativeInputs`; no Linux facts.
- `_linux_facts(release, context)`: Linux facts validation/pin checks only,
  called only for Linux consumers and the legacy `ReleaseInputs` path;
  native new path never fabricates Linux facts. `_release(release)` remains a
  compatibility wrapper for old callers.
- `_require_selected_lane(context, kind)`: exact lane type/kind check.
- `_verify_artifact_file(path, pin, label)` /
  `_require_pin_independence`: measured `ArtifactPin` validation and file bytes
  compared to pin digest/size; staging/evidence uses the measured pin digest,
  not a freshly computed digest alone.
- `_prepare_agent`: exact `AgentInputs` lane/platform/target/shared equality,
  tree/smoke pin shape/name independence, and refusal of any
  `local_reference=True` (or non-bool) on the same-run path.
- `_check_stage_build_info(context, kind, stage)`: rechecks the shipped GUI
  build-info record from staged bytes with the expected record built from
  `shared.source_date_epoch` and the committed production account config
  (`native.release_build_info` / `desktop_build_policy.account_config()`),
  before evidence and approval on Linux, MSI and both DMG phases.
- New same-run evidence records `artifactPins` (admission, payload, receipt,
  agent tree, native smoke) in `toolchain.json`/inventory (Linux releasePlatform;
  fan-out toolchain; native releasePlatform, toolchain and inventory). No old
  path fields were removed.

### DMG manifest contents

`stage-manifest.json` is canonical deterministic JSON with:
`schemaVersion`, `kind` (`intcad-client-dmg-stage-manifest`), `format`,
`target`, `binding`, `bindingSha256`, `admission`, `admissionArtifact`,
`run` (`id`, `attempt`, `workflowSha`, `createdAt`), `sourceDateEpoch`,
`source` (`revision`, `tree`), `payload` pin, `receipt` pin, `agent`
(lane/platform/target, tree and smoke pins, tree/record/smoke digests,
agent.json digest, inventory digest, tool-lock SHA-256), and `files` mapping
every staged path to `{sha256, size, mode}`. `assemble_dmg` records the
verified manifest SHA-256 in `client-validation.json` (`stageManifestSha256`)
and inventory; final approval kit pins the actual Apple tool bytes and
`toolchain.json` carries their Apple-platform trust evidence when the lock
declares them.

## TDD evidence

Tests were written before production changes. The focused test module was run
first and failed against the then-missing same-run API:

| Step | Command | Result |
|---|---|---|
| Red (before implementation) | `env -u RUSTC_WRAPPER -u RUSTC_WORKSPACE_WRAPPER -u SCCACHE_DIR -u SCCACHE_BASEDIR python3 -B -m unittest discover -s .github/release-drafts -p 'test_package_assemble_same_run.py'` | `FAILED (failures=4, errors=6)` — `Ran 10 tests`; refusals hit `invalid release inputs`, DMG split API missing, fixture setup errors exposed before API existed. Log `/tmp/opencode/t73-red.log`. |
| Green focused local | same command (final 11-test file; added explicit simulated Apple-trust evidence case after implementation) | PASS — `Ran 11 tests`, OK, exit 0. Log `/tmp/opencode/t73-green6.log`. |
| Green focused Jammy | same command inside `intcad-t1-jammy-venv:local` (Python 3.10.12, uid 1000, read-only `/work`, `HOME=/tmp`, `--network none`, exec tmpfs `/tmp`) | PASS — `Ran 11 tests`, OK, exit 0. Log `/tmp/opencode/t73-jammy-focused.log`. |
| Old assemble regression subset | `python3 -B -m unittest discover -s .github/release-drafts -p 'test_package_assemble*.py'` | PASS — `Ran 76 tests`, OK (skipped=3), exit 0. Log `/tmp/opencode/t73-assemble-old.log`. |

## Full suites and exact results

All local runs cleared compiler/cache env vars and used `python3 -B`.

| Environment | Command | Result |
|---|---|---|
| Local Python 3.14.7 | `python3 -B -m unittest discover -s .github/release-drafts -p 'test_*.py'` | PASS — `Ran 825 tests`, OK (skipped=26), exit 0. Log `/tmp/opencode/t73-local-release-final.log`. |
| Local Python 3.14.7 | `python3 -B -m unittest discover -s .github/scripts -p 'test_*.py'` | PASS — `Ran 562 tests`, OK (skipped=11), exit 0. Log `/tmp/opencode/t73-local-scripts-final.log`. |
| Jammy container `intcad-t1-jammy-venv:local` (no network, read-only `/work`, uid 1000, `HOME=/tmp`) | `python3 -B -m unittest discover -s .github/release-drafts -p 'test_*.py'` | PASS — `Ran 825 tests`, OK (skipped=14), exit 0. Log `/tmp/opencode/t73-jammy-release.log`. |
| Same Jammy container | `python3 -B -m unittest discover -s .github/scripts -p 'test_*.py'` | PASS — `Ran 562 tests`, OK (skipped=11), exit 0. Log `/tmp/opencode/t73-jammy-scripts.log`. |
| Local | `git diff --check` before commit | PASS (exit 0). |

## Test coverage in `test_package_assemble_same_run.py` (11 tests)

All lane/agent inputs are loaded by the real `package_inputs.load_inputs` and
`agent_inputs.load_agent_inputs` from private synthetic same-run fixtures;
candidate sources are exported via `package_inputs.export_candidate`.

- Linux shared stage + tar/DEB/RPM/AppImage validation, shared auxiliary
  archive, and measured `artifactPins` in evidence.
- Linux fan-out Arch and Flatpak round trips with existing fixture kits,
  runtime-record subject check, required Git tree, and `predict_tarball` with
  `LinuxInputs` (real run on Jammy, Jammy-required refusal otherwise).
- Same-run Linux payload pin drift, staged-tree drift, and pin-consistent but
  wrong GUI build-info record refusal.
- MSI same-run WiX kit round trip through `workflow.extract_materials`,
  `native.stage_native_payload` and `verify_installer_tree`, plus wrong
  build-info record refusal with pin-consistent payload.
- DMG split: Linux `stage_dmg` proves `_kit_plan`/`_fetch_kit` are never
  called; manifest checks binding/admission/source/payload/files; simulated
  macOS `assemble_dmg` emits final approval with toolchain evidence and passes
  lane extract plus DMG seal/readback stand-in.
- DMG changed/missing manifest refused before any `_kit_plan`/`_fetch_kit`.
- DMG simulated Apple-platform signature evidence case: fixture bytes labeled
  explicitly as simulated Apple behavior, no real Apple binary or signature
  claimed.
- Refusals: wrong selected lane, agent lane mismatch, mutated shared binding /
  lane binding, candidate source drift, mixed legacy/same-run objects,
  `local_reference=True` on Linux/MSI/DMG paths, incomplete smoke evidence on
  Linux/MSI, and malformed/missing measured agent pins.

**Explicit simulation note:** `hdiutil`, `codesign`, `wix.exe` and packaging
programs in tests are fixture bytes and stand-ins. No macOS host, Apple
signature, actual MSI/DMG build, installer execution or real Windows/macOS
runner is claimed. No candidate script or smoke executable is run by
assembly tests or production assembly code.

## Limitations and unresolved workflow interfaces for T7.4

1. **No workflow wiring** (by brief). `inputs_linux`, `inputs_windows`,
   `inputs_macos`, `flatpak_runtime_check` and `inputs_flatpak` still need to
   pass the actual workflow outputs to `load_inputs`/`load_agent_inputs`, export
   the admitted candidate tree, and call the assembly APIs. Native receipt
   upload IDs/digests are still not exported by workflows (reserved from T7a);
   T7.4 must bind the checked receipt pin.
2. **DMG split wiring.** Linux `inputs_macos` must call
   `package_assemble_native.stage_dmg` (or `package_assemble.assemble` split
   path), upload `stage-manifest.json` as an artifact with explicit ID/digest,
   and not acquire Apple tools. `macos_dmg` must reconstruct from the same
   verified lane/agent/candidate and committed tool lock, download/verify the
   manifest artifact, and call `assemble_dmg` with the macOS runner image before
   sealing/readback. Both hosts must use the same committed tool lock: the
   manifest includes `agent.toolLockSha256`.
3. **DMG generic entry.** Calling `package_assemble.assemble("dmg", ...)` on
   same-run inputs without `dmg_manifest` refuses with an explicit split
   message; callers must use `stage_dmg`/`assemble_dmg` or pass
   `dmg_manifest`.
4. **Stage manifest transport.** `stage_dmg` intentionally writes only the
   staged tree and manifest (no `approval.json`, kit or evidence). T7.4 must
   preserve the manifest artifact digest/identity through upload and macOS
   download; `assemble_dmg` reads a local absolute manifest path.
5. **Old waiting-run path** (`load_release`, `ReleaseInputs`, rehearsal
   fixtures) remains supported and green; it still carries Linux facts in
   `ReleaseInputs` as before.
6. **No cloud/real-platform evidence.** No workflow run, real Apple/Windows
   packaging, signing or publication was performed; all Apple behavior in the
   new tests is labeled simulated.

## Changed files committed in `c0e78301`

- `.github/release-drafts/package_assemble.py`
- `.github/release-drafts/package_assemble_fanout.py`
- `.github/release-drafts/package_assemble_native.py`
- `.github/release-drafts/test_package_assemble_same_run.py`

Report file is intentionally uncommitted. No push, PR, cloud run, secret
access, policy/workflow/tool-lock change, candidate execution or delegation.


## Round 1 review fixes (commit `272727fd`)

Base for this round: `c0e78301`. Only
`.github/release-drafts/package_assemble_fanout.py`,
`package_assemble_native.py` and `test_package_assemble_same_run.py` changed.
No workflow, policy, tool lock, candidate execution, push, cloud job or
delegation was touched. The report file remains untracked.

### Fix 1 — same-run Flatpak requires a matching staged-tree RuntimeCheck

`package_assemble_fanout.assemble_fanout` now distinguishes the same-run
`LinuxInputs`/`AgentInputs` path from the old rehearsal path. The old path
retains its previous behavior (optional record; if supplied it must still name
this staged tree and pinned runtime). On the new same-run Flatpak path a valid
`RuntimeCheck` is mandatory and is validated **after** the staged tree is
verified, before the approval is written:

- `subject == "staged-tree"` and `bundle_sha256 is None` (no bundle record);
- `staged_identity == staged.identity` and
  `runtime_commit == FLATPAK_RUNTIME_COMMITS["runtime"]`;
- `flatpak_sha256 == tools.tool("flatpak").executable_sha256` (locked flatpak
  program digest);
- the actual staged agent manifest (`lib/intcad/mastra-agent/agent.json`) is
  re-read with its digest checked against the staged inventory, its `node`
  value must be present, and `runtime_check.node_version` must equal
  `"v" + manifest["node"]`;
- `runtime_check.native_addons` is a non-zero integer equal to the actual
  `.node` add-on count under `lib/intcad/mastra-agent/node_modules/` in the
  staged inventory; zero or mismatched counts are refused;
- `arch` on the new path still refuses any runtime check.

`Git --version` execution/wiring in the runtime is intentionally left for
7.4c; this task validates the existing staged-tree RuntimeCheck contract.

### Fix 2 — DMG full tree measurement before manifest or kit

`package_assemble_native.stage_dmg` and `assemble_dmg` now call
`_lane(native.verify_installer_tree, stage, files)` after staging and before
writing the Linux manifest or comparing the manifest on the macOS path, and in
both cases before `_kit_plan`/`_fetch_kit`. This verifies every staged file's
actual bytes, size, regular/link status and mode in addition to the planned
inventory summary. Content drift and mode drift both refuse before a manifest
is written or any Apple kit is planned/fetched.

### New / updated test names

`test_package_assemble_same_run.py` (now 13 tests):

- `SameRunLinuxTests.test_linux_fanout_and_tar_prediction_uses_verified_linux_lane`
  — updated to supply a valid staged-tree RuntimeCheck for the same-run
  Flatpak round trip.
- `SameRunLinuxTests.test_linux_fanout_requires_git_tree_runtime_check_and_tar_prediction`
  — updated valid record built from the staged tree; arch runtime refusal and
  tar prediction retained.
- `SameRunLinuxTests.test_flatpak_same_run_requires_matching_staged_runtime_check`
  — new refusal cases: missing record, bundle record, wrong subject, wrong
  staged identity, wrong runtime commit, wrong node version, zero add-ons,
  mismatched add-on count, wrong locked flatpak digest, wrong record type.
- `SameRunNativeTests.test_dmg_stage_and_final_verify_full_tree_before_manifest_or_kit`
  — new content-drift and mode-drift cases for both `stage_dmg` (no manifest
  written) and `assemble_dmg` (no `_kit_plan`/`_fetch_kit`; no kit/tools
  directory), with the existing simulated Apple fixtures.
- Existing 11 tests retained (Linux shared stage/four lanes, fanout, MSI,
  DMG split/simulated Apple trust/changed manifest, pin/stage/GUI refusals,
  lane/binding/candidate/local_reference/smoke refusals). Old-path coverage
  remains in `test_package_assemble*.py`.

### Red/green commands and results

| Step | Command | Result |
|---|---|---|
| Red before production fix | `python3 -B -m unittest discover -s .github/release-drafts -p 'test_package_assemble_same_run.py'` (cache/compiler env cleared) | `FAILED (failures=10)`, `Ran 13 tests`: same-run Flatpak missing/bundle/node-version/zero-addon/addon-count/digest cases were accepted, and DMG content/mode drift reached manifest/kit instead of being refused. Log `/tmp/opencode/t73-r1-red.log`. |
| Green focused local | same command | PASS — `Ran 13 tests`, OK, exit 0. Log `/tmp/opencode/t73-r1-green-focused.log`. |
| Green focused Jammy container (uid 1000, read-only `/work`, `HOME=/tmp`, `--network none`, exec tmpfs `/tmp`) | same command in `intcad-t1-jammy-venv:local` | PASS — `Ran 13 tests`, OK, exit 0. Log `/tmp/opencode/t73-r1-jammy-focused.log`. |
| Old-path assemble regression | `python3 -B -m unittest discover -s .github/release-drafts -p 'test_package_assemble*.py'` | PASS — `Ran 79 tests`, OK (skipped=3), exit 0. Log `/tmp/opencode/t73-r1-assemble.log`. |
| Local full release-drafts | `python3 -B -m unittest discover -s .github/release-drafts -p 'test_*.py'` | PASS — `Ran 827 tests`, OK (skipped=26), exit 0. Log `/tmp/opencode/t73-r1-local-release.log`. |
| Local full scripts | `python3 -B -m unittest discover -s .github/scripts -p 'test_*.py'` | PASS — `Ran 562 tests`, OK (skipped=11), exit 0. Log `/tmp/opencode/t73-r1-local-scripts.log`. |
| Jammy full release-drafts | same release-drafts command in `intcad-t1-jammy-venv:local` (offline, read-only `/work`, uid 1000, `HOME=/tmp`) | PASS — `Ran 827 tests`, OK (skipped=14), exit 0. Log `/tmp/opencode/t73-r1-jammy-release.log`. |
| Jammy full scripts | same scripts command in the same container | PASS — `Ran 562 tests`, OK (skipped=11), exit 0. Log `/tmp/opencode/t73-r1-jammy-scripts.log`. |
| Whitespace | `git diff --check` | PASS (exit 0). |

### Round 1 changed files (committed in `272727fd`)

- `.github/release-drafts/package_assemble_fanout.py`
- `.github/release-drafts/package_assemble_native.py`
- `.github/release-drafts/test_package_assemble_same_run.py`

No cloud run, real Apple/Windows packaging, signing, publication, push, PR or
delegation was performed; all Apple behavior remains explicitly simulated in
fixtures.
