# Task 3 report — Stage the first independently authorized real format (tar.gz)

Status: **PASS** for the committed default-closed tar staging/producer path and
its offline/Jammy refusals. A real package is **BLOCKED** by missing owner
authorization and missing authoritative auxiliary content. No live workflow was
activated, no package was produced on a real candidate, and no package digest or
install/launch/upgrade/recovery result exists.

## Identity

- Repository: `intgral-ai/intcad-client` worktree
  `/home/hyjing/Code/intgral/intcad-client-int1510-rollout`
- Branch: `int1510/private-package-rollout`
- Base: `70ea0d755043b261e054af1dc80e2cfb68d9e0b0`
  (`ci: pin the verifier GitHub CLI without PATH`)
- Code/test commit: `5016cdedd492cf796a97613d4cd67122646e82ea`
  (`ci: stage the Linux tarball only from approved inputs`)
- Working tree after the code/test commit: clean
- Commit identity used locally: `OpenCode <opencode@localhost>` (no persistent
  Git configuration change). No push, merge, dispatch, live credential, package
  upload, AWS/GitHub write, CAD compile, GUI run, or subagent delegation was
  performed.

## Scope

- Tar.gz only. The existing low-level Jammy producer (`make_linux_tarball.produce`)
  still owns the official layout, deterministic tar and atomic publication.
- Added `produce_from_verified_payload`, the real staging entrypoint. It is
  callable only with an explicit, independently pinned format approval, the
  protected release binding, same-run verified Linux payload facts, the exact
  same-run payload ZIP, and a separately trusted auxiliary snapshot. It is
  default closed.
- Stage exactly the two pinned ELF members read back from the approved ZIP and
  exactly the owner-approved non-binary files from the auxiliary snapshot.
  `inventory.json` is validated but never extracted or staged.
- `verify_linux_fanout.py` needed no code change: it already accepts only the
  tar handoff kind, a canonical `.tar.gz` name, the independently supplied
  release binding and the independently supplied tarball digest. Added a
  dormant-graph regression that keeps the tar producer/consumers free of a DEB
  dependency.
- DEB is held independently. No DEB/RPM/AppImage/Flatpak implementation,
  recipe activation, or second compilation was added.
- No file was added for the four missing licence/notice documents, no generic
  notice was substituted, and no Agent bundle was fabricated.

## Exact interface

### Library

```python
make_linux_tarball.produce_from_verified_payload(
    *,
    payload_zip: pathlib.Path,
    verified_facts: pathlib.Path,
    expected_binding: pathlib.Path,
    approval_path: pathlib.Path,
    approval_sha256: str,          # "sha256:" + 64 lowercase hex
    auxiliary_snapshot: pathlib.Path,
    output: pathlib.Path,
) -> tuple[pathlib.Path, pathlib.Path]   # (tarball, tar-handoff.json)
```

`produce(stage, expected_binding, approval_path, approval_sha256, output)` remains
the low-level producer used by this entrypoint and by the existing tests. The
old CLI that accepted an arbitrary pre-staged `--stage` tree was removed; the
CLI now invokes the staging entrypoint.

### CLI

```sh
python3 -B .github/release-drafts/make_linux_tarball.py \
  --payload <same-run verified payload ZIP> \
  --facts <same-run verifier facts JSON> \
  --expected-binding <protected release binding.json> \
  --approval <owner-pinned tarball approval.json> \
  --approval-sha256 sha256:<independent approval pin> \
  --auxiliary-snapshot <isolated tree with exactly the approved auxiliary files> \
  --output <new directory that must not exist>
```

All seven inputs are required. There is no default approval, no approval search
inside the payload, no fallback to another format, and no digest pin computed
from the offered bytes.

### Authenticated same-run facts

`verified_facts` is the small JSON object printed by the same-run Linux payload
verifier (`linux_build_payload_github.py`). It must have exactly:

`schemaVersion`, `kind` (`intcad-client-linux-build-payload`), `repositoryId`,
`runId`, `runAttempt`, `workflowSha`, `engineRevision`, `artifactId`,
`artifactName`, `archiveSha256`, `archiveBytes`, `inventorySha256`,
`inventoryBytes`, `sourceRevision`, `sourceTree`, `lockSha256`, `target`, and
`binaries` (`intcad`, `intcad-cli`, each with `sha256` and `bytes`).

The function validates the fixed kind, repository, first attempt, Engine
revision, artifact name, target and bounds, then requires the run, attempt,
workflow, source revision, source tree and lock to equal the protected release
binding. The facts file is never read from the ZIP or the auxiliary snapshot.

### Format-specific approval

The approval document must have exactly these fields:

```json
{
  "schemaVersion": 1,
  "kind": "intcad-client-linux-tarball-approval",
  "scope": "private-linux-tarball",
  "format": "tar.gz",
  "target": "x86_64-unknown-linux-gnu",
  "binding": { "repositoryId": 0, "workflowSha": "…", "runId": 0, "runAttempt": 1,
               "version": "…", "sourceRef": "…", "sourceRevision": "…",
               "sourceTree": "…", "lockSha256": "sha256:…",
               "qualificationSha256": "sha256:…", "contractSha256": "sha256:…" },
  "evidence": {
    "releasePlatform": "sha256:…", "clientValidation": "sha256:…",
    "noticeDisposition": "sha256:…", "agentDisposition": "sha256:…",
    "toolchain": "sha256:…"
  },
  "tools": { "tar": "sha256:…", "gzip": "sha256:…" },
  "files": {
    "bin/intcad":       { "size": 0, "mode": "0755", "sha256": "sha256:…" },
    "bin/intcad-cli":   { "size": 0, "mode": "0755", "sha256": "sha256:…" },
    "lib/intcad/mastra-agent/…": { "size": 0, "mode": "0644", "sha256": "sha256:…" },
    "share/…": { "size": 0, "mode": "0644", "sha256": "sha256:…" }
  }
}
```

The approval must bind the protected source/context, the exact staged file set,
the Agent/notices dispositions and the tool dispositions. `format` must be
`tar.gz`; another format's approval (including a DEB-shaped one) is refused.
`target` must be the single approved x86_64 Linux runtime. `tools` must equal the
verified Jammy tar/gzip pins. `files` must contain exactly two `bin/` entries
(`bin/intcad`, `bin/intcad-cli`), the required desktop/MIME/AppStream metadata,
all eight icon sizes, the eight `share/doc/intcad` notices, and at least one
`lib/intcad/mastra-agent/` file. Required files must be non-empty and use modes
`0755` for the two binaries or `0644` otherwise.

The five `evidence` values are digests of the owner's written dispositions.
Engineering can verify and pin those digests but cannot confer the underlying
rights. The approval must be produced from an independent rights record, never
from the ZIP, the auxiliary snapshot, or another format's approval.

### Auxiliary snapshot

`auxiliary_snapshot` is a directory exactly equal to the approval's non-binary
file set: no extra files, no extra directories, no symlinks, no hardlinks, and
no substituted bytes. Each file must be a regular single-link file with the
approved mode, size and SHA-256. The two product ELFs must come from the ZIP;
the snapshot cannot supply or replace them. The owner-approved four missing
documents and the authoritative Agent bundle must be present in this snapshot
when a real approval is made.

### Trust and output flow

1. Refuse immediately if `output` exists.
2. Require the independently supplied approval digest, load the protected
   release binding, and validate the approval schema/format/target/binding,
   evidence, tools and exact file inventory. No approval is synthesized.
3. Load and validate the same-run facts; require them to match the release
   binding; require the approval's two ELF pins to equal the verifier's
   independent binary pins.
4. Read the ZIP as a regular no-follow file, require its size and digest to
   match the facts, and require exactly `intcad`, `intcad-cli` and
   `inventory.json` members with their independently pinned bytes using the
   existing `check_zip_members` readback. Extract only the two ELFs, require
   `\x7fELF`, and remeasure them.
5. Copy only the exact approved auxiliary files from the separate snapshot,
   remeasuring size/digest/mode.
6. Build a fresh private stage, then call the existing `produce`, which
   re-snapshots and rechecks the stage against the approval, verifies the local
   Jammy tools, creates the deterministic tar, reads it back, and publishes the
   tarball and handoff atomically without replacing an existing destination.

Any refusal before publication leaves no output directory. A concurrent writer
cannot cause replacement because publication uses `renameat2` with
`RENAME_NOREPLACE`.

## Tests and evidence

### RED before implementation

New tests were written first. The pre-implementation run produced 3 failures
and 11 errors; the staging tests failed with
`AttributeError: module 'make_linux_tarball' has no attribute
'produce_from_verified_payload'`, and the producer tests rejected the new
`format`/`target` approval fields. Local log: `/tmp/opencode/task3-red.log`.

### Focused producer/staging suite

- Host (NixOS, not Jammy; Jammy-only tests skipped as designed):
  `python3 -B -m unittest test_make_linux_tarball -v` — 22 tests, **OK**
  (skipped=5).
- Existing network-disabled Jammy image
  (`localhost/intcad-build-jammy:int1501`, Ubuntu 22.04.5, tar/gzip hashes
  equal to `JAMMY_TOOLS`, `podman run --network none`):
  `python3 -B -m unittest test_make_linux_tarball -v` — 22 tests, **OK**
  (no skips). This includes the actual deterministic tar run and the
  Arch/Flatpak fan-out readback.

New/updated coverage:

- another format's approval and a `format: "deb"` approval are refused;
- wrong target/runtime is refused;
- changed run or source is refused before staging;
- an approved-but-different ELF pin is refused;
- a changed payload archive or member is refused;
- submitted, missing, extra, symlinked or mode-mismatched auxiliary members are
  refused; the snapshot cannot replace a product ELF;
- an extra `bin/` approval member is refused;
- missing Agent/notices evidence and missing required notices are refused;
- wrong tool dispositions are refused;
- existing-output, substituted-approval and different-attempt refusals keep no
  output;
- two Jammy staging runs produce byte-identical tarballs; the tar excludes
  `inventory.json`; both fan-out consumers accept the resulting handoff;
- every refusal helper asserts that `_archive` was not started and the output
  directory does not exist.

### Full relevant suites

- Host: `python3 -B -m unittest discover -s .github/release-drafts -p 'test_*.py'`
  — 236 tests, **OK** (skipped=5).
- Jammy network-disabled: same release-drafts discovery — 236 tests, **OK**
  (no skips).
- Jammy network-disabled: `.github/scripts/test_linux_fanout.py` — 7 tests,
  **OK**.
- `actionlint` 1.7.12 on `.github/workflows/*.yml` and
  `.github/release-drafts/desktop-release.yml` — exit 0.
- `python3 -B -m py_compile` and `git diff --check` — clean.

The test fixtures are synthetic bytes in temporary directories. They are not
packages, were not uploaded, and are not counted as release evidence.

## Live blockers

A real tar.gz cannot be staged or called approved today:

1. **No owner format approval.** No independently pinned
   `intcad-client-linux-tarball-approval` exists. The approval must bind the
   exact file list and the five disposition digests, including permission to
   use and distribute the Agent/assets for this private stage. Engineering
   cannot manufacture that record or its pin.
2. **Four expected documents are absent from the frozen source.** At frozen
   candidate `628ad5cf3336213f5859f098e184078a6e1da869`, these paths are absent:
   `desktop/LICENSE-MIT`, `desktop/LICENSE-APACHE`, `desktop/NOTICE` and
   `desktop/THIRD-PARTY-LICENSES.txt`. `desktop/ATTRIBUTION.md` and
   `desktop/NOTICE-BUNDLE.md` exist, but the latter covers specific private
   desktop vendor crates, not all release components.
   The older frozen source `70e68554…` has root copies of the four names; it is a
   read-only provenance lead, not automatic redistribution approval and not a
   licence for private Client code. No generic or copied notice was added.
3. **No authoritative Agent bundle.** The candidate has Agent staging scripts
   and source records, but no approved bundled runtime at the required staging
   path. Presence of source inputs is not a distribution right.
4. **No approved auxiliary snapshot.** The exact approved non-binary tree with
   measured digests and modes does not exist. The staging path correctly refuses
   to build one from the candidate or from the ZIP.
5. **No live same-run tar job.** The dormant draft still has held nodes only.
   Activating a real job, provisioning an approval secret/control file, or
   uploading a tarball requires separate owner authorization. No workflow was
   dispatched and no tar artifact exists.

Until items 1–4 exist, no real approval can be truthfully constructed, and the
new entrypoint must not be called for a product package. A diagnostic or inert
archive is not a substitute.

## Activation requirements for the later workflow

When the owner authorization and content above exist, the tar job must:

- run only after `linux_build_payload` (which must have `verified == true`, the
  same run/attempt, the payload artifact ID, archive digest and both binary
  pins) and after the protected release admission;
- download only the exact same-run payload artifact by ID through the bounded
  transport and capture the verifier's facts JSON privately;
- take `expected_binding` from the protected release admission, not from the
  payload or approval;
- take the approval and its SHA-256 pin from a separately protected owner
  channel, and take the auxiliary snapshot from a separately trusted,
  read-only source;
- pass all seven inputs to `produce_from_verified_payload` with a new output
  directory, then upload only after the function returns;
- have no dependency on Windows, macOS, or DEB, and no second Linux compile;
- keep DEB, RPM, AppImage, Arch and Flatpak as separate siblings consuming only
  their own qualified inputs. Arch/Flatpak must consume the published,
  independently read-back tar bytes, never DEB.

After a real approved candidate produces a tarball, record the format digest and
run the applicable install/launch/upgrade/recovery checks. None of those checks
have been run here.

## DEB and fan-out disposition

- DEB remains held independently. No DEB approval, recipe activation or build
  path was added.
- `verify_linux_fanout.py` was intentionally not changed: the current verifier
  already requires the tar handoff kind, a canonical `.tar.gz` name, the
  independently supplied release binding, and the independently supplied
  tarball digest. A DEB handoff or approval cannot satisfy those checks.
- Added a dormant-graph regression in
  `.github/release-drafts/test_desktop_release_workflow.py` that keeps
  `linux_tar_input`, `linux_tar`, `linux_arch` and `linux_flatpak` free of a
  `linux_deb` dependency, in addition to the existing Windows/macOS exclusion.
- Flatpak ABI compatibility and any real Arch/Flatpak packaging remain
  **NOT_RUN**; they depend on real approved tar bytes.

## Fix round 1/5 — enforce the packaged Agent product minimum

Status: **PASS** for the fix. The Spec blocker is resolved in code and tests.
Authority and real content remain missing, so the live result is still
**BLOCKED**.

- Fix base: `5016cdedd492cf796a97613d4cd67122646e82ea`
- Fix commit: `fd48a7bc8b53835eafdfd6d5db3471d6654ee978`
  (`ci: require the packaged Agent product minimum`)
- Working tree after the fix commit: clean. Local branch only; no push, merge,
  registration, dispatch, AWS/GitHub write, live credential, package upload,
  physical archive, real Agent/notices content, GUI, CAD compile or delegation.

### Blocker and authority

The previous `_validate_files` required only the presence of any path under
`lib/intcad/mastra-agent/`. It now requires the frozen product minimum from:

- `desktop/packaging/linux/package.sh`: `node` executable,
  `agent.json`, `agent/main.mjs`,
  `licenses/THIRD-PARTY-LICENSES.txt`,
  `licenses/NODE-LICENSE.txt`; and `ATTRIBUTION.md`,
  `NOTICE-BUNDLE.md` plus the prior package attribution/licence inputs.
- `desktop/crates/ui-egui/src/agent_chat/acp_client.rs::packaged_agent`: the
  paid lane refuses a package without
  `node_modules/@mastra/code-sdk/package.json` and
  `node_modules/@agentclientprotocol/sdk/package.json`.
- `desktop/SOURCES.md`: keep product attribution and vendor notices in
  `usr/share/doc/intcad`; the prior licence/notice/Agent-notice set remains.

Required Agent minimum (all nonempty):

| Path under `lib/intcad/mastra-agent/` | Mode |
| --- | --- |
| `node` | `0755` |
| `agent.json` | `0644` |
| `agent/main.mjs` | `0644` |
| `node_modules/@mastra/code-sdk/package.json` | `0644` |
| `node_modules/@agentclientprotocol/sdk/package.json` | `0644` |
| `licenses/THIRD-PARTY-LICENSES.txt` | `0644` |
| `licenses/NODE-LICENSE.txt` | `0644` |

Additional required docs under `share/doc/intcad/`: `ATTRIBUTION.md` and
`NOTICE-BUNDLE.md`, both nonempty `0644`. All prior required metadata, icons,
licence/notice documents and the two `0755` product ELFs remain required.

Mode exceptions are only the shipped executables: the two product ELFs and the
Agent `node` runtime are `0755`. The Agent entry, manifests, licence texts,
desktop metadata and docs are `0644`, matching the frozen producer's
`required_file`/`required_executable` split.

### Implementation

- `.github/release-drafts/make_linux_tarball.py`
  - Added `AGENT_REQUIRED`, `DOC_REQUIRED` and `REQUIRED_MODES`.
  - `REQUIRED_MODES` pins the exact mode for every required member instead of
    deriving `0755` only from `BINARIES`.
  - `_validate_files` now requires the complete minimum and rejects empty or
    wrongly-moded required members. It is called by both `produce` (low-level)
    and `produce_from_verified_payload` (verified-payload path) before any
    output is prepared.
- `.github/release-drafts/test_make_linux_tarball.py`
  - Fixtures now carry the full minimum (the two ELFs, all seven Agent files,
    both new docs, prior docs/icons/metadata, plus the existing extra fixture
    file for the low-level link test).
  - New tests systematically remove every required member from both the
    approved manifest and the offered source on both paths; separately remove
    each auxiliary member from the offered snapshot and each binary from the
    offered ZIP; check executable/text modes and empty content in the approval
    and offered snapshot; and verify every refusal leaves no output.
  - Added `test_actual_task2_verifier_output_feeds_the_staged_path`: it builds
    the Task 2 inventory/artifact/producer fixture, calls the actual
    `linux_build_payload.verify_linux_build_payload`, writes the returned facts
    JSON and protected binding, and feeds that output into the staged path.
    This is an offline integration fixture, not a physical CI archive; it does
    not use real credentials, bytes or package output.

### RED and GREEN

RED before implementation (`/tmp/opencode/task3-fix1-red.log`):

```text
Ran 31 tests ... FAILED (failures=39, skipped=6)
```

The failures were the intended ones: removing a newly-required Agent/support
file did not report `missing required members`; the Agent `node` executable
mode and `ATTRIBUTION.md` text mode were not enforced by the required-mode
check; and empty required content was allowed. The extra `Task 2` integration
case was skipped on the host because it requires Jammy.

GREEN:

- Host `python3 -B -m unittest test_make_linux_tarball -v` — 31 tests, **OK**
  (6 Jammy-only skips).
- Network-disabled Jammy image `localhost/intcad-build-jammy:int1501`
  (Ubuntu 22.04.5, `podman run --network none`):
  `python3 -B -m unittest test_make_linux_tarball -v` — 31 tests, **OK**
  (no skips), including deterministic tar, Arch/Flatpak fan-out and the actual
  Task 2 verifier-output integration fixture.
- Host `.github/release-drafts` discovery — 245 tests, **OK** (6 skips).
- Jammy network-disabled `.github/release-drafts` discovery — 245 tests,
  **OK** (no skips).
- Jammy network-disabled `.github/scripts/test_linux_fanout.py` — 7 tests,
  **OK**.
- `actionlint` 1.7.12 on `.github/workflows/*.yml` and
  `.github/release-drafts/desktop-release.yml` — exit 0.
- `py_compile` and `git diff --check` — clean.

The test fixtures are synthetic bytes in temporary directories. They are not
real Agent/notices content, not packages, and were not uploaded.

### Remaining authority gaps

The stricter minimum does not grant or imply authority. A real approval still
requires:

1. An independently pinned owner approval whose `files` map includes all seven
   Agent minimum files and both new docs with the correct modes/digests.
2. Authoritative content for `LICENSE-MIT`, `LICENSE-APACHE`, `NOTICE` and
   `THIRD-PARTY-LICENSES.txt`, which remain absent from frozen `628ad5cf…`;
   legacy `70e68554…` is provenance, not automatic rights. No generic notice
   was added.
3. The authoritative Agent runtime and SDK manifests from a separately trusted
   snapshot, plus the Agent licences/notices and product attribution/vendor
   bundle.
4. A separately trusted auxiliary snapshot with the exact measured files.
5. A protected same-run tar job and workflow activation. No live registration,
   dispatch, upload, package digest or lifecycle check was performed.

DEB remains independently held. `verify_linux_fanout.py` and the dormant
workflow were not changed by this fix.
