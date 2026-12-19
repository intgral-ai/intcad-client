# Task 7.2 report — bind assistant artifacts to same-run inputs

**Status:** DONE (local implementation, tests and local commit; not pushed).
**Branch:** `release/same-run-inputs`
**Base:** `582c76397fc00fad0612de052b6601677fa9a30c`
**Commit:** `e8d5e71644b52ac3a14ca687b29243f25eb9b15b`
**Scope:** trusted, read-only Python intake between T7a's validated lane
(`package_inputs.LinuxInputs` / `NativeInputs`) and T6's `agent_tree` loaders.
No workflow changes, signing, candidate execution, push/PR, cloud job, policy
change or release.

## Exact API

New module `.github/release-drafts/agent_inputs.py`:

```python
@dataclass(frozen=True)
class AgentInputs:
    lane: str                         # "linux" | "msi" | "dmg"
    platform: str                     # "linux-x64" | "windows-x64" | "macos-arm64"
    target: str                       # x86_64-unknown-linux-gnu,
                                      # x86_64-pc-windows-msvc, aarch64-apple-darwin
    shared: package_inputs.SharedInputs
    agent: package_tools.AgentBuild   # independently verified/unpacked by load_tree
    tree_artifact: package_inputs.ArtifactPin
    smoke_artifact: package_inputs.ArtifactPin | None  # None for linux
    tree_sha256: str                  # locator/record archive digest
    record_sha256: str
    smoke_sha256: str | None          # None for linux

def agent_inputs.load_agent_inputs(
    lane: package_inputs.LinuxInputs | package_inputs.NativeInputs,
    reader: package_inputs.Reader,
    work: Path,                       # new/empty absolute private work directory
    *,
    control: Path,                    # checkout with the trusted control commit
    trusted_control_sha: str,         # must equal lane.shared.workflow_sha
    locators: Mapping[str, Mapping[str, str]],
    repository: Path | None = None,   # candidate Git repo; required for msi
    now: datetime | None = None,
    min_lifetime: timedelta = package_inputs.MIN_LIFETIME,
) -> AgentInputs
```

`locators` is the actual string outputs of the relevant `desktop-build.yml`
jobs, and keys are strict:

- Linux: `{"agent": {artifact_id, artifact_digest, tree_sha256, record_sha256}}`
  from `agent_linux` (`Build, check and smoke the Linux agent`). Linux has no
  separate smoke job/artifact; its in-tree `agent-record.json` smoke must be
  `PASS`.
- MSI: `{"agent": ..., "smoke": ...}` where `agent` is `agent_windows`
  (`Cross-build the Windows agent`) and `smoke` is
  `{artifact_id, artifact_digest, tree_sha256, smoke_sha256}` from
  `agent_windows_smoke` (`Smoke the Windows agent and probe its Visual C++ runtime`).
- DMG: the same two sections from `agent_macos`
  (`Cross-build the macOS agent`) and `agent_macos_smoke` (`Smoke the macOS agent`).

`package_inputs.export_candidate` and `package_inputs.read_candidate` now accept
`ReleaseInputs | SharedInputs | LinuxInputs | NativeInputs` and use the same
admitted binding checks (`_candidate_binding`). Existing `ReleaseInputs`
consumers work unchanged. Exact classes are still required (no dict/duck typing);
missing/invalid binding fields and all existing tree/lock/export checks remain.

## Implemented checks

- Derives lane/platform/target and exact run identity from the validated lane;
  revalidates shared binding/admission source and run fields, and requires the
  `trusted_control_sha` to equal the lane's workflow SHA.
- Validates the selected run is still `in_progress`, then reads bounded jobs
  metadata and requires the relevant agent build (and native smoke) jobs to be
  uniquely named, completed/successful, from run attempt 1 and at the workflow
  SHA. Rechecks the run identity/state at the end.
- Reads the tool lock only as the trusted control commit blob at
  `.github/release-drafts/package_tools.lock.json` with replacements refused and
  working-tree edits ignored; requires the lock to pin the target Node for the
  expected build/smoke runner and to describe that runner image.
- Locates tree artifact `intcad-agent-tree-<platform>` and native smoke artifact
  `intcad-agent-smoke-<platform>` by unique live same-run name, upstream ID and
  digest through shared T7a listing/by-ID/download helpers. Requires artifact
  independence from admission, payload and receipt pins. Downloads bounded
  bytes, verifies size/digest against listing and by-ID metadata before opening,
  and enforces `now`/`min_lifetime` on by-ID metadata.
- Reuses `agent_tree.read_handoff`, `load_tree`, `accept_smoke`, and the shared
  bounded ZIP reader for the single-member smoke artifact; does not duplicate
  ZIP parsing.
- Rechecks tree record exact `{runId, runAttempt: 1, workflowSha}`,
  `sourceRevision == binding.sourceRevision`, `toolLockSha256 == lock.sha256`,
  target and non-reference build host image; rejects null/reference-only run,
  source revision or host image. Requires Linux tree-record smoke `PASS`;
  requires native tree record check PASS and separate smoke PASS via
  `accept_smoke`.
- Rechecks smoke record run, target, tree/record digests, and host image against
  the lock's native runner (`windows-2025` X64 / `macos-15` ARM64), rejecting
  null/reference images and wrong image fields. Smoke remains self-attested;
  the tree is independently measured by `load_tree` regardless.
- For MSI (Windows runtime plan), requires `repository`, exports the admitted
  commit via `export_candidate(repository, shared, ...)`, re-hashes it with
  `read_candidate`, and passes that verified root to `load_tree` before the
  runtime plan is read. No candidate code is executed. Linux/DMG do not export
  or fabricate Linux facts.
- Returns typed `AgentInputs` carrying the measured `AgentBuild`, shared lane
  context and measured artifact pins for later assembly.

## Tests and commands

### TDD red evidence

Before adding `agent_inputs.py` or extending `package_inputs`, the new test
module was written and run:

```sh
python3 -B -m unittest discover -s .github/release-drafts -p 'test_agent_inputs.py'
```

Result: `FAILED (errors=1)` — `ModuleNotFoundError: No module named 'agent_inputs'`
(the test module was collected before production code existed). After
implementing the module and candidate-context extension, the same command
became green.

### Coverage (`test_agent_inputs.py`, 20 tests)

`LoadAgentInputsTests`:
- valid Linux in-tree smoke, MSI separate smoke + runtime plan, DMG separate
  macOS-image smoke (all realistic packed trees from small synthetic lock/folder
  fixtures)
- wrong artifact IDs/digests/tree/record/smoke digests and downloaded-byte
  mismatch
- duplicate/missing/expired/short-lived/foreign artifact refusals
- relevant agent job failure/foreign run/missing for each lane
- tree record run/attempt/workflow/sourceRevision/tool lock/target/host image
  refusals, including nullable reference-only records and reference host image
- tool lock from committed control blob, working-tree edit ignored, alternate
  lock refused, missing lock refused
- Linux in-tree smoke must be PASS
- native smoke failures/NOT_RUN, wrong run/target/tree/record/image/vcRuntime,
  missing smoke locators/artifacts/extra ZIP member
- wrong lane type, trusted SHA mismatch, mutated shared binding/run identity
- Windows committed candidate export used despite working-tree edit, missing
  repository refused, `read_candidate` called before runtime plan
- run changed/failed/attempt/head during load refused

`CandidateContextTests`:
- `export_candidate`/`read_candidate` accept `LinuxInputs`, `NativeInputs`,
  `SharedInputs` and still accept `ReleaseInputs`; refuse invalid context/wrong
  commit/tampered export
- waiting-run `load_release` old path unchanged and exportable/readable

### Green commands and results

All Python runs used `python3 -B`; local full suite cleared compiler/cache env
vars (`RUSTC_WRAPPER`, `RUSTC_WORKSPACE_WRAPPER`, `SCCACHE_*`).

| Environment | Command | Result |
|---|---|---|
| Local Python 3.14.7 | `python3 -B -m unittest discover -s .github/release-drafts -p 'test_agent_inputs.py'` | PASS — 20 tests, exit 0 |
| Local Python 3.14.7 | `python3 -B -m unittest discover -s .github/release-drafts -p 'test_*.py'` | PASS — 812 tests, OK (skipped=26), exit 0 |
| Local | `git diff --check` | PASS (exit 0) |
| Jammy container `intcad-t1-jammy-venv:local` (Python 3.10.12, non-root uid 1000, read-only `/work`, `HOME=/tmp`) | `python3 -B -m unittest discover -s .github/release-drafts -p 'test_agent_inputs.py'` | PASS — 20 tests, exit 0 |
| Same container (read-only `/work`, writable/exec tmpfs `/tmp`) | `python3 -B -m unittest discover -s .github/release-drafts -p 'test_*.py'` | PASS — 812 tests, OK (skipped=14), exit 0 |

Logs (machine-local): `/tmp/opencode/t72-local-release-final.log`,
`/tmp/opencode/t72-jammy-agent.log`, `/tmp/opencode/t72-jammy-release-exec.log`.
(A first container full attempt used a `noexec` tmpfs `/tmp` and failed
unrelated tests that execute temporary fake tools; the rerun with an `exec`
tmpfs passed all 812.)

## Changed files (committed in `e8d5e716`)

- `.github/release-drafts/agent_inputs.py` (new)
- `.github/release-drafts/package_inputs.py` (`_candidate_binding`, extended
  `export_candidate`/`read_candidate` context types)
- `.github/release-drafts/test_agent_inputs.py` (new)

Report file is intentionally untracked.

## Limitations / integration constraints for T7c

1. No workflow wiring yet (by brief): jobs must pass the exact agent/smoke job
   output maps under `locators["agent"]` and `locators["smoke"]` and call
   `load_agent_inputs` with a fresh private `work` directory.
2. T7c must pass the candidate Git `repository` for MSI; Linux/DMG may omit it.
   T7a's `load_inputs` now returns typed lanes with `.shared`; pass the lane or
   `.shared` to `export_candidate`/`read_candidate`.
3. The trusted control checkout must contain the committed
   `.github/release-drafts/package_tools.lock.json`; the loader ignores an
   uncommitted control working-tree lock and refuses replacement refs.
4. Smoke outcomes (in-tree Linux PASS and native separate PASS) remain
   self-attested; independent assembly still uses the measured `AgentBuild`
   and artifact pins returned here. Tree/smoke build host and native smoke
   images are locked-runner checked; no local/reference host identity is
   accepted on this release path.
5. No workflow changes, signing, package assembly or release was performed.
6. Existing waiting-run `load_release` and all previous tests remain green;
   no Linux facts are fabricated for native packages.

## Self-review

- Reused T7a shared validators/artifact helpers and T6 handoff/load/smoke
  functions; no duplicate ZIP parsing and no candidate execution.
- All locator reads are bounded; artifact bytes are digest-verified before
  opening; null/reference-only identities and wrong image/lock/run/source are
  refused; Linux and native smoke rules are distinct and enforced.
- Candidate export/read extension is type-exact and preserves existing checks;
  old path and full suite regressed cleanly on Python 3.10 and 3.14.
- No unresolved failures or concerns found in scope.

## Round 1 review fixes (P2/P3)

**Commit:** `65e11b46b123f792fb70832e3498c1cc380b1b04` on
`release/same-run-inputs` (follows `e8d5e716`; local only).
**Files:** `.github/release-drafts/agent_inputs.py`,
`.github/release-drafts/test_agent_inputs.py`. No workflow, tool lock, old
path or `package_tools.py` change.

### P2 — Windows smoke runtime evidence

`agent_inputs._require_windows_runtime_evidence` now cross-checks the accepted
self-attested Windows smoke record's `vcRuntime`:
- requires PASS status, non-empty unique standard-relative `loaded` paths and
  a well-formed `sha256`;
- resolves the reviewed runtime plan from the trusted tool lock and the
  re-verified admitted candidate source (`package_tools._vc_plan`), requiring
  every reported load path to be an exact planned standard relative path;
- independently measures the actual file at each reported location in the
  unpacked verified tree (`package_tools._file_digest`, bounded, no symlinks)
  and requires it to equal the plan pin, the verified tree inventory row, and
  the smoke's reported `sha256` (one digest across all reported copies);
- allows one or both planned copies to be reported (the producer
  `check_vc_runtime_loaded` returns standard relative paths and accepts one
  loaded copy; the fixture uses that production function);
- does not modify the smoke outcome: `selfAttested` remains `True`.

Tests added/updated in `test_agent_inputs.py`:
- `test_windows_smoke_runtime_evidence_accepts_planned_copies` (positive:
  each single planned copy and both copies; asserts `selfAttested` stays true)
- `test_windows_smoke_runtime_evidence_must_match_plan_and_measured_dll`
  (negative counterexamples: unplanned/nested/backslash/wrong-case paths,
  duplicate/empty loaded, wrong/null/missing digest, wrong status/missing
  vcRuntime)
- Fixture `make_smoke` now builds the Windows `vcRuntime` via real
  `package_tools.check_vc_runtime_loaded`.

### P3 — smoke artifact member-set refusal test

`test_native_smoke_locators_and_artifacts_are_required` now keeps the valid
smoke record bytes, adds an extra ZIP member, updates the outer artifact
metadata via `replace` and synchronizes the locator `artifact_digest`, then
asserts `package_inputs.Refused` matching `"artifact ZIP member set mismatch"`
(no longer stopping earlier at metadata/download digest checks). No production
change was needed for P3; `intake._read_zip_entries` already enforces the exact
member set.

### Red/green commands and results

| Step | Command | Result |
|---|---|---|
| Red (before P2 implementation) | `python3 -B -m unittest discover -s .github/release-drafts -p 'test_agent_inputs.py'` | FAILED — 22 tests, 7 failures in the new P2 mismatch counterexamples (unplanned/nested/backslash/case paths, duplicate path, wrong digest, null digest) proving the old intake accepted them; P3 assertion already reaches member-set refusal. Log `/tmp/opencode/t72-fix-red.log`. |
| Green focused local (Python 3.14.7) | same command | PASS — 22 tests, exit 0. Log `/tmp/opencode/t72-fix-green.log`. |
| Green focused Jammy container (Python 3.10.12, uid 1000, read-only `/work`, `HOME=/tmp`) | same command in `intcad-t1-jammy-venv:local` | PASS — 22 tests, exit 0. Log `/tmp/opencode/t72-fix-jammy-agent.log`. |
| Green local full release-drafts | `python3 -B -m unittest discover -s .github/release-drafts -p 'test_*.py'` (cache/compiler env cleared) | PASS — 814 tests, OK (skipped=26), exit 0. Log `/tmp/opencode/t72-fix-local-release.log`. |
| Green Jammy container full release-drafts | same command in `intcad-t1-jammy-venv:local` with exec tmpfs `/tmp` | PASS — 814 tests, OK (skipped=14), exit 0. Log `/tmp/opencode/t72-fix-jammy-release.log`. |
| Whitespace | `git diff --check` | PASS (exit 0). |

Report remains untracked; no push, PR, cloud run, policy/workflow/tool-lock
change or delegation.
