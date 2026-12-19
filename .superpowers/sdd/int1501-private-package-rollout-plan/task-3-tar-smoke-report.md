# Task 3 tar smoke report — bounded offline install and installed-binary smoke

Status: **PASS (code and offline/Jammy checks only)** for the callable tar
install/smoke helper slice. A real package, real trusted runner, installation
of candidate bytes and lifecycle/release acceptance remain **NOT_RUN /
BLOCKED**. No workflow/YAML was edited.

## Identity

- Repository: `intgral-ai/intcad-client`
- Worktree: `/home/hyjing/Code/intgral/intcad-client-int1510-rollout`
- Branch: `int1510/private-package-rollout`
- Base: `b6f828fe946c6db9320a6a5ad6c2eba06db5cf0b`
  (`ci: remove same-job cache identity from candidate builds`)
- Local commit: `3f93b9e91bf3624f452e40070dea778f29238ff9`
  (`ci: smoke exact installed Linux tar offline`)
- Working tree after commit: only the pre-existing untracked
  `.github/scripts/__pycache__/`, left untouched. Local commit only; no push,
  merge, dispatch, workflow registration, live credential, package upload,
  cloud/AWS write, candidate build, Cargo invocation, GUI/CAD run or
  subagent delegation.

## Scope

Added one token-free `smoke` mode to the existing
`.github/release-drafts/linux_tarball_workflow.py` plus an offline contract test
module. The mode is only a callable future helper; it is not wired into
`desktop-build.yml`, Arch, Flatpak, the aggregate, or any new entry point.

It does not produce a package, run package or third-party build hooks, execute a
candidate checkout, compile Rust/CAD code, or grant install/launch/release
authority.

## Exact interface

### Invocation

```sh
python3 -B linux_tarball_workflow.py smoke tar
```

`INTCAD_LINUX_TAR_CONSUMER=tar` may replace the positional consumer. Other
consumers are refused before staging. Required local inputs:

- `INTCAD_LINUX_TAR_INTAKE`, `INTCAD_LINUX_TAR_INTAKE_SHA256`
- `RELEASE_BINDING_SHA256`, `INTCAD_LINUX_TAR_BINDING_SHA256`
- `INTCAD_LINUX_TAR_SMOKE_CONTROL`, `INTCAD_LINUX_TAR_SMOKE_CONTROL_SHA256`
- `INTCAD_LINUX_TAR_INSTALL_ROOT` (must equal
  `$RUNNER_TEMP/intcad-linux-tar-install` and must not exist)
- `RUNNER_TEMP`, `GITHUB_REPOSITORY`, `GITHUB_REPOSITORY_ID`,
  `GITHUB_RUN_ID`, `GITHUB_RUN_ATTEMPT`, `GITHUB_WORKFLOW_SHA`
- `INTCAD_LINUX_TAR_OUTPUT`

The mode reuses `_load_intake`; therefore it revalidates the exact tar receipt,
receipt digest, trusted release binding, run/workflow, staged binding, tar and
handoff bytes and `verify_linux_fanout._verify_inputs` before install.

It refuses `INTCAD_LINUX_TAR_GH_TOKEN`, `INTCAD_LINUX_TAR_GH_PATH`, `GH_TOKEN`,
`GITHUB_TOKEN`, `ACTIONS_RUNTIME_TOKEN`, `AWS_ACCESS_KEY_ID`,
`AWS_SECRET_ACCESS_KEY` and `AWS_SESSION_TOKEN`. No remote credential is passed
to the runner.

### Trusted runner control

The separately pinned control document has exactly:

```json
{
  "schemaVersion": 1,
  "kind": "intcad-client-linux-tarball-smoke-control",
  "target": "x86_64-unknown-linux-gnu",
  "runnerProtocol": 1,
  "runner": {
    "path": "/absolute/path/to/trusted-runner",
    "sha256": "sha256:<64 lowercase hex>",
    "bytes": 0
  }
}
```

The control bytes must equal `INTCAD_LINUX_TAR_SMOKE_CONTROL_SHA256`, the
target must equal the pinned build ABI, and the runner must be a regular
single-link file whose exact size/digest match the control. The runner may not
live inside the consumer intake workspace. Its verified bytes are copied with
mode `0700` into the private smoke workspace before use.

Protocol 1 is:

```text
RUNNER --protocol 1 --root INSTALL_ROOT --work WORK -- RELATIVE_BINARY [ARG...]
```

The runner is trusted to execute the relative binary in its isolated Linux
boundary with the install prefix read-only, the work directory writable, no
network and no inherited credentials. The controller verifies the runner bytes,
passes a four-key credential-free environment (`PATH`, `HOME`, `TMPDIR`,
`LANG`), bounds stdout and applies a 60-second timeout per command. It never
executes an installed binary directly. The smoke work/home/tmp directories are
`0755`/`0777` to match the existing isolated build pattern where the sandbox
uses a dedicated UID; the controller re-measures installed bytes afterwards.

### Bounded install

`_install_tarball` streams the exact receipt-bound bytes through a hashing
reader and extracts into the fresh prefix with directory file descriptors,
`O_NOFOLLOW` and `O_EXCL`. It requires:

- exactly one canonical `intcad-<product>-linux-x86_64` archive root;
- only `bin/`, `lib/` and `share/` canonical relative paths, bounded to 1,024
  path bytes and 32 components;
- only regular files and directories, modes `0644`/`0755`, uid/gid/mtime zero,
  50,000 members, 1 GiB total and 1 GiB per file;
- no absolute paths, `..`, duplicate members, backslashes, control characters,
  symlinks, hardlinks, devices or other member types;
- declared directories exactly equal to the parents of the installed files;
- both `bin/intcad` and `bin/intcad-cli` present and `0755`;
- a second filesystem measurement equal to the extracted inventory;
- the compressed archive digest/size equal to the intake receipt.

Any refusal leaves no evidence file and no step outputs.

### Checks and evidence

Successful checks, in order:

1. `intcad --version` equals `intcad <pinned product version>`.
2. `intcad-cli --version` equals `intcad-cli <pinned product version>`.
3. The existing offline `intcad-cli` save/reopen check:
   `run box.json --save part.solidcraft --json-out first.json`, then
   `eval part.solidcraft --json-out reopened.json`, with both measurements
   validated through the existing `CLI_VOLUMES["cli-native-save-reopen"]`
   contract and the saved model bytes unchanged by reopen.

The installed tree is re-measured after the checks; a runner that mutates it
fails closed.

Only after all checks does it write `intcad-linux-tarball-smoke-evidence`:

```json
{
  "schemaVersion": 1,
  "kind": "intcad-client-linux-tarball-smoke-evidence",
  "consumer": "tar",
  "inputVerified": true,
  "qualified": false,
  "lifecycle": "PARTIAL",
  "productAcceptance": "NOT_RUN",
  "repositoryId": 0,
  "runId": 0,
  "runAttempt": 1,
  "workflowSha": "<40 lowercase hex>",
  "bindingSha256": "sha256:<64 lowercase hex>",
  "tarball": {"name": "…", "sha256": "sha256:…", "bytes": 0},
  "target": "x86_64-unknown-linux-gnu",
  "controlSha256": "sha256:<64 lowercase hex>",
  "runner": {"protocol": 1, "sha256": "sha256:…"},
  "install": {
    "verified": true, "root": "intcad-<version>-linux-x86_64",
    "files": 0, "directories": 0, "bytes": 0,
    "inventorySha256": "sha256:…"
  },
  "checks": [
    {"id": "desktop-version", "status": "PASS", "value": "intcad <version>"},
    {"id": "cli-version", "status": "PASS", "value": "intcad-cli <version>"},
    {"id": "cli-save-reopen", "status": "PASS", "…": "…"}
  ],
  "notRun": ["gui", "login", "agent", "update", "recovery", "formal-acceptance"]
}
```

Step outputs are `install_verified=true`, `smoke_verified=true`,
`qualified=false`, `lifecycle=PARTIAL`, `product_acceptance=NOT_RUN`,
`evidence`, `evidence_sha256`, `installed_files` and `installed_bytes`. The
stdout says the checks passed but explicitly remains not qualified and lists
GUI/login/Agent/update/recovery/formal acceptance as `NOT_RUN`.

## TDD and evidence

### RED before implementation

`/tmp/opencode/task3-tar-smoke-red.log`:

```text
python3 -B -m unittest test_linux_tarball_smoke -v
Ran 14 tests ... FAILED (errors=33, skipped=1)
```

The intended missing interfaces were `SMOKE_CONTROL_KIND`,
`SMOKE_EVIDENCE_KIND`, `INSTALL_NAME`, install bounds, `_install_tarball` and
the `smoke` mode.

### GREEN

All commands exited 0:

```sh
# Host focused
cd .github/release-drafts
python3 -B -m unittest test_linux_tarball_smoke -v
# Ran 15 tests ... OK (skipped=1, Jammy-only)

# Host full release-draft suite
python3 -B -m unittest discover -s .github/release-drafts -p 'test_*.py'
# Ran 344 tests ... OK (skipped=9)

# Network-disabled Jammy image localhost/intcad-build-jammy:int1501
podman run --rm --network none -v "$PWD":/work:ro \
  -w /work/.github/release-drafts localhost/intcad-build-jammy:int1501 \
  python3 -B -m unittest test_linux_tarball_smoke -v
# Ran 15 tests ... OK (no skips)

podman run --rm --network none -v "$PWD":/work:ro \
  -w /work/.github/release-drafts localhost/intcad-build-jammy:int1501 \
  python3 -B -m unittest discover -s . -p 'test_*.py'
# Ran 344 tests ... OK (no skips)

podman run --rm --network none -v "$PWD":/work:ro \
  -w /work/.github/scripts localhost/intcad-build-jammy:int1501 \
  python3 -B -m unittest test_linux_fanout
# Ran 7 tests ... OK

actionlint .github/workflows/*.yml .github/release-drafts/desktop-release.yml
# exit 0 (workflow files unchanged)
PYTHONPYCACHEPREFIX=/tmp/opencode/pycache-task3-tar-smoke3 \
  python3 -B -m py_compile \
  .github/release-drafts/linux_tarball_workflow.py \
  .github/release-drafts/test_linux_tarball_smoke.py
# exit 0
git diff --check
# exit 0
```

The Jammy focused run includes the real strict tar producer test:
`consumer.produce_from_verified_payload` builds an actual deterministic
tar.gz from synthetic fixture bytes, the tar consumer intake authenticates and
stages it, the bounded installer installs it, and the pinned fake runner
performs the version/save-reopen checks. It asserts the installed
`bin/intcad`/`bin/intcad-cli` bytes equal the produced fixture bytes and that
evidence remains `qualified: false`.

Coverage added:

- other consumer, missing/wrong control, control digest, target/ABI,
  runner protocol, runner digest/size/path, missing/ambient/existing install
  root and remote credential refusals;
- wrong run/attempt/binding/receipt and changed staged tar bytes;
- symlink, hardlink, absolute path, `..`, backslash, wrong root, extra
  top-level, unexpected branch, root-as-file, wrong mode, owner/time,
  duplicate, missing binaries, undeclared directory, member count and byte
  bounds;
- archive digest/size differing from the verified receipt;
- version mismatch, CLI version mismatch, save/reopen volume mismatch, runner
  failure, missing reopen output, runner timeout, and runner mutation of the
  installed tree;
- subprocess isolation: exact protocol argv, no shell, stdin closed, positive
  timeout, controller runner path only, work-directory cwd, four-key
  credential-free environment, and absence of all listed credential names;
- exact installed bytes/modes, evidence provenance, per-check records and all
  `NOT_RUN` items.

## Remaining blockers / NOT_RUN

1. **No approved real tar.** There is no owner
   `intcad-client-linux-tarball-approval`, no authoritative auxiliary snapshot,
   no approved candidate tar and no real remote tar bytes. The smoke mode was
   not invoked on a real package.
2. **No provisioned trusted runner control.** No separately pinned isolated
   Linux runner/control document exists in the repository or protected
   environment. The Jammy integration uses a pinned fake runner at the external
   execution boundary; this is not candidate execution or release evidence.
3. **No workflow activation.** `desktop-build.yml` was intentionally not
   edited. The policy remains default-disabled, no workflow calls `smoke`, and
   Arch/Flatpak are unaffected.
4. **No lifecycle or release claim.** GUI, login, Agent, update/recovery,
   signing, publication, formal acceptance and real install/launch evidence
   remain **NOT_RUN**. `qualified` is always false; `lifecycle` is only
   `PARTIAL`.

If the eventual trusted runner needs a different mount layout, output UID
policy or protocol revision, only the pinned runner control/protocol needs to
be adapted; the archive receipt/binding and installed-byte checks must remain
independently pinned. This is an expected provisioning gap, not a code pass for
a real package.

---

# Fix round 1/5 — output, mutable-work, streaming and drop-UID boundaries

Status: **PASS (code and offline/Jammy checks only)** for the five review
findings. The helper remains callable/offline only: no real package, production
runner, workflow activation, AWS, signing, push or release authorization was
added or used.

## Fix identity

- Base: `3f93b9e91bf3624f452e40070dea778f29238ff9`
  (`ci: smoke exact installed Linux tar offline`)
- Fix commit: `197778df356c1b23ccaba082e355112d7bfd4585`
  (`ci: harden offline tar smoke boundaries`)
- Working tree after commit: only the pre-existing untracked
  `.github/scripts/__pycache__/`, left untouched.
- No workflow/YAML change, production runner, remote operation, push, merge,
  dispatch, package execution against real bytes, candidate build, GUI, AWS or
  delegation.

## Findings addressed

### 1. Output path is validated before staging/runner work

- `_smoke_output_path` runs before control loading, intake loading, install or
  any runner call. It requires:
  - an absolute `INTCAD_LINUX_TAR_OUTPUT`;
  - a non-empty basename;
  - an existing, non-symlink, writable parent directory;
  - a path that does not already exist (no stale output append).
- If evidence writing fails after partially creating the evidence file, the
  evidence path is unlinked. If the final output write fails, the already
  written PASS evidence is unlinked before the refusal propagates. An
  evidence-write failure likewise leaves no evidence or output.
- Tests assert no runner invocation, no install root, no evidence and no
  output for missing/relative/missing-parent/directory/existing output paths;
  separate tests force evidence-write and output-write failures.

### 2. Version checks and save/reopen have separate mutable work

- `version-work` is distinct from the save/reopen `work` directory. Each has
  its own `home` and `tmp`; the two phases share only the read-only install
  root.
- Immediately before `run`, `first.json` and `part.solidcraft` must not exist.
  Immediately before `eval`, `reopened.json` must not exist. A stale file is
  refused at that boundary, not overwritten.
- The saved model is hashed by bounded, no-follow I/O after save, again before
  `eval`, and again after `eval`. The model must be a regular single-link file
  within `MAX_CLI_MODEL_BYTES`, and its size/digest must stay identical.
- Tests make the version invocation create stale `first.json`,
  `part.solidcraft` or `reopened.json`. Stale save inputs refuse after two
  version checks; stale reopen output refuses after the save call and before
  `eval`. Additional tests cover symlinked models, models mutated during
  reopen, and models over the bound.

### 3. Streaming, process cleanup and decompression bounds

- `_bounded_runner` now uses `Popen` with `stdout=PIPE`, `select` and
  `os.read`, rather than a temporary file plus `subprocess.run`.
  - It enforces the stdout bound while data arrives.
  - It enforces one wall-clock deadline across reading and wait.
  - It starts the runner in a new session and kills the whole process group on
    timeout, output overflow or nonzero exit, then waits with a bounded
    fallback `kill`.
  - It closes the pipe and never lets candidate output reach the workflow
    parser. Installed binaries are still only executed by the trusted runner.
- Model hashing uses `_bounded_file_digest`: `O_NOFOLLOW`, fstat before
  reading, a bounded read loop, and an exact size check after reading.
- Installed member paths are limited by **UTF-8 byte length**, not Python
  character count.
- The tar stack now decompresses with `gzip.GzipFile` and passes a
  `_BudgetReader` to `tarfile.open(mode="r|")`, so `MAX_INSTALL_STREAM_BYTES`
  covers tar headers, pax/GNU metadata and file data below tarfile parsing.
  The compressed byte reader still hashes and counts the exact receipt-bound
  archive.
- Tests cover an infinite stdout writer returning before the timeout, a runner
  that leaves an orphan child on timeout, multibyte path bytes over the limit,
  and a tar whose header metadata alone exceeds a lowered decompression budget.

### 4. Drop-UID traversal without weakening private intake

- Smoke runtime directories now live directly under `RUNNER_TEMP` as
  `intcad-linux-tar-smoke`, outside the private `intcad-linux-fanout-tar`
  intake workspace.
- The private intake remains mode `0700`; it is never chmodded. The smoke root
  is `0755`, with separate `work`/`version-work` trees and per-tree
  `home`/`tmp` at `0777` for the existing drop-UID runner pattern. Evidence is
  still written inside the private intake workspace, so the runner cannot
  alter it.
- The source comment records the contract: `RUNNER_TEMP` must be traversable
  by the drop UID, or the trusted runner must stage/mount the runtime
  directories before dropping privileges.
- A test asserts the intake mode is unchanged, the smoke root is outside the
  intake, runtime modes are as above, and the runner copy is not in intake.

## TDD evidence

### RED against base `3f93b9e`

A read-only archive of base `3f93b9e` was extracted to
`/tmp/opencode/task3-tar-smoke-fix1-red-base`, the new test module was copied in,
and the focused suite was run (`/tmp/opencode/task3-tar-smoke-fix1-red-clean3.log`):

```text
Ran 26 tests ... FAILED (failures=15, skipped=1)
```

The 15 failures were the intended missing interfaces/behaviors: output-path
early validation and evidence cleanup, stale save/reopen outputs, separate
version work, streaming stdout bound, timeout process-group cleanup, UTF-8 path
bytes, and the decompression budget. Three guard tests already passed against
base because base already had an lstat model check or refused before evidence
creation; they remain regression guards for the new bounded path.

### GREEN after the fix

All commands exited 0:

```sh
# Host focused
cd .github/release-drafts
python3 -B -m unittest test_linux_tarball_smoke -v
# Ran 26 tests ... OK (skipped=1, Jammy-only)

# Host full release-draft suite
python3 -B -m unittest discover -s .github/release-drafts -p 'test_*.py'
# Ran 355 tests ... OK (skipped=9)

# Network-disabled Jammy image localhost/intcad-build-jammy:int1501
podman run --rm --network none -v "$PWD":/work:ro \
  -w /work/.github/release-drafts localhost/intcad-build-jammy:int1501 \
  python3 -B -m unittest test_linux_tarball_smoke -v
# Ran 26 tests ... OK (no skips)

podman run --rm --network none -v "$PWD":/work:ro \
  -w /work/.github/release-drafts localhost/intcad-build-jammy:int1501 \
  python3 -B -m unittest discover -s . -p 'test_*.py'
# Ran 355 tests ... OK (no skips)

podman run --rm --network none -v "$PWD":/work:ro \
  -w /work/.github/scripts localhost/intcad-build-jammy:int1501 \
  python3 -B -m unittest test_linux_fanout
# Ran 7 tests ... OK

actionlint .github/workflows/*.yml .github/release-drafts/desktop-release.yml
# exit 0 (workflow files unchanged)
PYTHONPYCACHEPREFIX=/tmp/opencode/pycache-task3-fix1-final2 \
  python3 -B -m py_compile \
  .github/release-drafts/linux_tarball_workflow.py \
  .github/release-drafts/test_linux_tarball_smoke.py
# exit 0
git diff --check
# exit 0
```

## Remaining scope

This round hardens the same callable helper only. It does not create a real
owner tar approval, auxiliary snapshot, production runner control, protected
caller or package bytes. The smoke mode is still not wired into any workflow.
GUI, login, Agent, update/recovery, signing, publication and formal acceptance
remain **NOT_RUN**, and the evidence remains `qualified: false`,
`lifecycle: PARTIAL`.
