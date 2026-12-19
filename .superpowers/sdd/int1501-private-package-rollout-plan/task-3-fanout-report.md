# Task 3 fan-out report — independent verified-tar consumers

Status: **PASS (code and offline/Jammy checks only)** for the registered
`linux_tar`, `linux_arch` and `linux_flatpak` readiness edges and their bound
verified-input intake. Real lifecycle acceptance, Arch/Flatpak packaging and
product qualification remain **BLOCKED / NOT_RUN**. No real run, package,
installation, signing, publication, Docs, GUI or CAD work was performed.

## Identity

- Repository: `intgral-ai/intcad-client` worktree
  `/home/hyjing/Code/intgral/intcad-client-int1510-rollout`
- Branch: `int1510/private-package-rollout`
- Base: `bb91f47bf9ea2fa763590ea012a59f9b98eb12bc`
  (`ci: reserve tar verification claims for upload readback`)
- Local commit: `9a9ca8b4e8d434ebc7620fd15d5b5ff53ce0f46a`
  (`ci: fan out verified tar input to held consumers`)
- Working tree after the commit: only the pre-existing untracked
  `.github/scripts/__pycache__/`, left untouched.
- No push, merge, dispatch, caller registration, environment or secret
  creation, live credential, remote/artifact mutation, package output,
  signing, publication, GUI, CAD compile or subagent delegation was performed.

## What changed

### Registered workflow — `.github/workflows/desktop-build.yml`

Added three independent jobs after `linux_tar_input`:

| Job | Purpose | `needs` |
| --- | --- | --- |
| `linux_tar` | Hold the tar lifecycle on the verified input | `[linux_tar_input, release_admission]` |
| `linux_arch` | Hold Arch packaging on the verified input | `[linux_tar_input, release_admission]` |
| `linux_flatpak` | Hold Flatpak packaging on the verified input | `[linux_tar_input, release_admission]` |

Each job:

- has the same release-only caller guard as the tar producer (protected
  `desktop-release.yml@main`, repository/ref/actor/first attempt);
- requires the same-run `linux_tar_input.verified == 'true'` and the separate
  `release_admission.approved == 'true'`;
- requires matching `run_id`, `run_attempt` and `workflow_sha` for both jobs,
  and `linux_tar_input.binding_sha256 == release_admission.binding_sha256`;
- requires non-empty remote readback identities (`artifact_id`,
  `archive_sha256`, `archive_bytes`, `tarball_name`, `tarball_sha256`,
  `tarball_bytes`, `handoff_sha256`, `handoff_bytes`) and non-empty admission
  `artifact_id`/`artifact_digest`;
- has no dependency on DEB/RPM/AppImage, Windows/macOS, another consumer or
  the dormant final aggregate, and contains no build command;
- has no job `outputs:` block, no environment and no upload step;
- reads only fixed by-ID artifacts in the token-bearing `intake` step. The
  token and pinned `gh` path appear only in that step. The `track` step is
  token-free.

No dispatch entry, reusable-workflow caller, second Linux compile or second
transport was added. Ordinary direct `desktop-build.yml` dispatch and the
default-disabled tar policy still skip the whole path. The dormant
`.github/release-drafts/desktop-release.yml` exact-eight aggregate was not
edited.

### New producer readback outputs

`linux_tar_input` now exposes only post-readback remote facts:

```yaml
archive_sha256:   ${{ steps.readback.outputs.archive_sha256 }}
archive_bytes:    ${{ steps.readback.outputs.archive_bytes }}
tarball_name:     ${{ steps.readback.outputs.tarball_name }}
tarball_sha256:   ${{ steps.readback.outputs.tarball_sha256 }}
tarball_bytes:    ${{ steps.readback.outputs.tarball_bytes }}
handoff_sha256:   ${{ steps.readback.outputs.handoff_sha256 }}
handoff_bytes:    ${{ steps.readback.outputs.handoff_bytes }}
workflow_sha:     ${{ needs.linux_build_payload.outputs.workflow_sha }}
```

`readback` measures the downloaded upload ZIP again and emits the ZIP digest
and size only after the upload identity, digest, strict member set and handoff
binding checks pass. `verified`, `artifact_id` and `tarball_sha256` remain
readback-derived.

### Consumer intake and acceptance — `.github/release-drafts/linux_tarball_workflow.py`

Two new modes:

```sh
python3 -B control/.github/release-drafts/linux_tarball_workflow.py intake [tar|arch|flatpak]
python3 -B control/.github/release-drafts/linux_tarball_workflow.py track  [tar|arch|flatpak]
```

The consumer may also be supplied as `INTCAD_LINUX_TAR_CONSUMER`; the workflow
uses that form.

`intake` is the only consumer step with an artifact token. It:

1. validates the current first-attempt repository/run/workflow context;
2. requires the exact same-run `linux_tar_input` facts and the same separately
   supplied release binding;
3. downloads the separate `intcad-release-admission` artifact by ID/digest,
   validates its exact `binding.json`/`admission.json` members, run, source,
   Engine, qualification, lock and binding digest;
4. downloads the exact `intcad-client-linux-tarball-x86_64` artifact by ID,
   expected digest and size, with metadata checks for repository, controller
   (`head_sha`), run, `main` branch, name, expiry and digest;
5. validates the strict ZIP member set (exact tar name and
   `tar-handoff.json`), member sizes and digests with the shared
   `check_zip_members` helper;
6. extracts only those two members into
   `RUNNER_TEMP/intcad-linux-fanout-<consumer>/tar/`, remeasures them, and
   rechecks the binding, handoff and tar bytes through the existing
   `verify_linux_fanout._verify_inputs`;
7. writes a private intake receipt and emits intake-only step facts.

No approval, auxiliary snapshot, package or lifecycle input is inferred from
the archive. There is no second downloader or transport.

`track` is token-free. It reloads the private receipt, requires the exact
consumer, current run/workflow and `inputVerified: true`, `qualified: false`,
`lifecycle: NOT_RUN`, `productAcceptance: NOT_RUN`, then re-hashes the binding,
tar and handoff and requires exactly the expected files in the isolated
workspace. It then writes a `BLOCKED` acceptance record and exits **78** with
the format-specific missing-reason message. It never starts Arch/Flatpak
tooling, a lifecycle recipe or a package build.

### Exact intake receipt

```json
{
  "schemaVersion": 1,
  "kind": "intcad-client-linux-tarball-intake",
  "consumer": "tar|arch|flatpak",
  "inputVerified": true,
  "qualified": false,
  "lifecycle": "NOT_RUN",
  "productAcceptance": "NOT_RUN",
  "repositoryId": 1472230509,
  "runId": 0,
  "runAttempt": 1,
  "workflowSha": "<40 lowercase hex>",
  "bindingSha256": "sha256:<64 lowercase hex>",
  "artifact": {
    "id": 0,
    "archiveSha256": "sha256:<64 lowercase hex>",
    "archiveBytes": 0
  },
  "tarball": {
    "name": "intcad-<version>-linux-x86_64.tar.gz",
    "sha256": "sha256:<64 lowercase hex>",
    "bytes": 0
  },
  "handoff": {
    "sha256": "sha256:<64 lowercase hex>",
    "bytes": 0
  }
}
```

The receipt has no package, eligibility, install, run, update, login or Agent
acceptance field.

### Exact acceptance record

```json
{
  "schemaVersion": 1,
  "kind": "intcad-client-linux-tarball-acceptance",
  "consumer": "tar|arch|flatpak",
  "status": "BLOCKED",
  "inputVerified": true,
  "qualified": false,
  "lifecycle": "NOT_RUN",
  "package": "NOT_RUN",
  "notAccepted": ["install", "run", "update", "login", "agent"],
  "bindingSha256": "sha256:<64 lowercase hex>",
  "blocked": ["<exact missing recipe/tooling/permission reason>"]
}
```

The three blockers are distinct: tar lifecycle; Arch recipe/tooling/approval;
Flatpak recipe/pinned SDK/runtime/ABI evidence/approval. A Flatpak SDK build is
not an automatic fallback.

### Verifier

`.github/scripts/verify_linux_fanout.py` now accepts
`--consumer tar|arch|flatpak`; its checks are unchanged and it still only
verifies an independently supplied binding, digest, handoff and local tar
bytes. It does not package, install, run or authorize anything.

## Tests and evidence

### RED before implementation

`/tmp/opencode/task3-fanout-red.log`:

```text
python3 -B -m unittest test_linux_fanout_consumers
Ran 17 tests ... FAILED (failures=11, errors=38, skipped=1)
```

The failures/errors were the absent consumer jobs, readback outputs, intake and
track modes, receipt/acceptance interfaces and Jammy integration; the base
module had no `intake`/`track`. The RED run was before the module and workflow
implementation.

### GREEN

Host (NixOS) and the existing network-disabled Jammy image
`localhost/intcad-build-jammy:int1501` (Ubuntu 22.04) were both used. All exit
0:

```sh
# Host, focused fan-out
python3 -B -m unittest test_linux_fanout_consumers
# Ran 20 tests ... OK (skipped=1, Jammy-only)

# Host, full release-draft suite
python3 -B -m unittest discover -s .github/release-drafts -p 'test_*.py'
# Ran 322 tests ... OK (skipped=8)

# Jammy network-disabled, full release-draft suite
podman run --rm --network none -v "$PWD":/work:ro \
  -w /work/.github/release-drafts localhost/intcad-build-jammy:int1501 \
  python3 -B -m unittest discover -s . -p 'test_*.py'
# Ran 322 tests ... OK (no skips)
# includes test_real_tar_bytes_reach_all_three_consumers_unchanged

# Host, full script suite with the existing local AWS SDK cache
PYTHONPATH=/home/hyjing/.local/state/int1452-client-rehearsal-exit-evidence.X0OFJGJU/sdk \
  python3 -B -m unittest discover -s .github/scripts -p 'test_*.py'
# Ran 295 tests ... OK (skipped=3)

# Jammy network-disabled, fan-out CLI
podman run --rm --network none -v "$PWD":/work:ro \
  -w /work/.github/scripts localhost/intcad-build-jammy:int1501 \
  python3 -B -m unittest test_linux_fanout
# Ran 7 tests ... OK

actionlint .github/workflows/*.yml .github/release-drafts/desktop-release.yml
# exit 0
python3 -B -m py_compile <changed Python files>
# exit 0
git diff --check
# exit 0
```

The Jammy integration uses the actual strict tar producer, actual uploaded-tar
readback facts, actual `verify_linux_fanout._verify_inputs`, and all three
consumer intakes. It asserts the three consumers stage identical tar, handoff
and archive digests, and that each track exits 78. The fixtures are synthetic
bytes in private temporary directories; they are not packages and were not
uploaded.

Coverage added:

- exact registered DAG: three jobs, exact `needs`, no native/DEB/sibling/
  aggregate dependency, no build or package tool command;
- consumer gate exactness for verified flag, run, attempt, workflow, binding,
  remote identities and admission identity;
- token only in intake, token-free track, no job outputs/upload/environment;
- wrong consumer, wrong verified flag, wrong run/attempt/workflow/binding;
- wrong artifact ID, archive digest/bytes, member name/digest/bytes, handoff
  digest/bytes and admission ID/digest;
- wrong qualification/Engine/source/lock;
- substituted tar bytes with forged metadata and a mutated admission binding;
- missing receipt, changed post-intake bytes, unexpected workspace member and
  receipt for another consumer;
- intake stdout saying input-only / not qualified and no lifecycle claim;
- track exit 78 with distinct `BLOCKED` messages and distinct acceptance
  records;
- Jammy real producer-to-three-consumer byte equality.

## What still needs approval or implementation

The code is default closed and cannot produce a real package today.

1. **Owner tar activation:** an owner-provisioned protected environment
   `intcad-linux-tarball-approval`, the runtime pin secret, the versioned
   policy enable change, the independent tar approval artifact and the
   authoritative auxiliary snapshot. The existing tar producer still requires
   the five owner disposition digests, exact complete file inventory,
   Jammy `tar`/`gzip` pins and both ELF pins.
2. **Rights/content:** the four missing licence/notice documents, the
   authoritative packaged Agent runtime/SDK and the approved auxiliary tree.
   Engineering pins do not confer distribution rights. No generic or legacy
   notice was substituted.
3. **Protected release caller:** no `desktop-release.yml` caller and no
   `PLATFORM_EVIDENCE_TOKEN` repository secret exists. No release admission
   can approve a real run yet.
4. **Tar lifecycle track:** no lifecycle recipe or install/run/update/login/
   Agent acceptance evidence exists. `track` therefore writes `BLOCKED` and
   exits 78.
5. **Arch track:** no Arch packaging recipe, independently pinned tooling/
   runtime or format approval exists. `track` holds; it does not invoke
   `makepkg` or any other Arch tool.
6. **Flatpak track:** no Flatpak recipe, independently pinned SDK/runtime,
   ABI compatibility evidence or format approval exists. `track` holds; a
   necessary Flatpak SDK build still requires separate evidence and approval.
7. **Exact-eight promotion:** the dormant aggregate remains a draft and was
   not connected to these registered consumers. Its real historical producer,
   controller, authority, promotion and per-format receipt evidence remain
   outstanding.
8. **Live evidence:** real protected run, package digests, install/launch/
   upgrade/recovery/login/Agent checks, signing and publication are
   **NOT_RUN**. No consumer may be described as `qualified` from this code.

## Disposition

- `linux_tar`, `linux_arch` and `linux_flatpak` are registered and independently
  gated; each can authenticate and stage the exact same verified tar bytes.
- Their intake result is explicitly **input verified, not qualified**.
- Their lifecycle/format tracks fail closed with explicit `BLOCKED`/78 and no
  success, eligibility or package output.
- Real tar activation, format recipes/rights and the exact-eight release
  remain blocked on the owner inputs listed above.
