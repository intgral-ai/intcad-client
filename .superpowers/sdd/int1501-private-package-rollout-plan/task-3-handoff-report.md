# Task 3 handoff report — registered default-closed Linux tar consumer

Status: **PASS (code and offline/Jammy checks only)** for the remaining
registered `desktop-build.yml` tar consumer. A real protected run, package,
installation, signing, publication and Docs work remain **NOT_RUN / BLOCKED**.
No owner approval, auxiliary snapshot, release caller, protected pin or package
bytes exist.

## Identity

- Repository: `intgral-ai/intcad-client`
- Worktree: `/home/hyjing/Code/intgral/intcad-client-int1510-rollout`
- Branch: `int1510/private-package-rollout`
- Base: `aea474a940191276f9d4bc986f0349773e86492e`
  (`ci: require first-attempt historical release producer`)
- Commit: `a34652e203df2366c8f323252695ef5be5588f8a`
  (`ci: consume owner-authorized Linux tarball inputs`)
- Working tree after commit: only the pre-existing untracked
  `.github/scripts/__pycache__/`, left untouched. No remote operation, push,
  merge, dispatch, caller registration, live credential, AWS/GitHub write,
  package upload, real package output, GUI run, CAD compile or subagent
  delegation was performed.

## What changed

Only the tar consumer and the verified-facts output contract needed for it:

- `.github/workflows/desktop-build.yml`
  - Added the registered `linux_tar_input` job. It is release-only
    (`desktop-release.yml@main` caller context), `needs:
    [linux_build_payload, release_admission]`, and has no dependency on
    `build`, Windows, macOS or DEB. It performs no compile.
  - Added `artifact_id`/`artifact_digest` outputs to `release_admission` from
    the authoritative upload step (`id: upload`). The tar consumer binds the
    downloaded admission ZIP by that ID and digest, and by the independently
    emitted `binding_sha256`.
  - Exposed the verifier's existing `workflowSha` fact as a job output
    (`workflow_sha`) so the rebuilt facts file is complete.
  - Token scope: `INTCAD_LINUX_TAR_GH_TOKEN: ${{ github.token }}` appears only
    in the acquisition step. The authorization step, pinned `gh` provisioning
    step and post-upload readback step use no token. Authorization runs before
    any tool or artifact download; an absent authorization exits 78 without
    downloads, outputs or secrets.
- `.github/release-drafts/linux_tarball_workflow.py` (new)
  - `authorize`: selects exactly one owner entry from the versioned control
    file for the current protected binding. It reads no artifact and uses no
    token. Missing file, empty list, no matching format/target/binding or an
    unapproved release hold with exit 78. Malformed, duplicated or ambiguous
    controls refuse with exit 1.
  - `acquire`: revalidates the private selection against the control file,
    validates the same-run verifier outputs and current context, downloads the
    admission artifact by ID/digest, validates its exact two members
    (`binding.json`, `admission.json`) and its run/source/context/binding, then
    downloads the owner-pinned approval and auxiliary artifacts by ID/digest.
    It rebuilds only canonical facts from the verified outputs and bounded
    payload archive read, stages exactly the approved auxiliary files, and
    calls the existing
    `make_linux_tarball.produce_from_verified_payload`.
  - `publish`: after upload, re-reads the produced tar bytes and
    `tar-handoff.json`, checks the handoff binding/digest, and only then emits
    `verified=true`.
  - Reuses the pinned `gh` transport (`linux_build_payload_github.make_reader`),
    existing by-ID route and size helpers, `check_zip_members`, and the strict
    Jammy producer. There is no second transport, compile, extraction of
    candidate code, secret printing or self-pinned approval.
- `.github/release-drafts/linux_tarball_approvals.json` (new, default closed)
  - Schema `intcad-client-linux-tarball-authorizations`, schemaVersion 1, empty
    `authorizations` list.
  - A future entry must pin `format`, `target`, `bindingSha256`, the approval
    artifact ID + archive SHA-256 + approval JSON SHA-256, and the auxiliary
    artifact ID + archive SHA-256. No engineering-selected pin was added.
- `.github/release-drafts/test_linux_tarball_workflow.py` (new)
  - Refusal tests for absent/unmatched authorization, malformed/duplicate
    entries, wrong release context, wrong run/attempt/workflow/source/lock/
    Engine/binding/qualification, wrong artifact identity or digest, wrong
    admission binding, changed approval/auxiliary/payload bytes, unavailable
    metadata, another format, approval substitution, and wrong upload identity.
    Every refusal leaves no published output and does not invoke the producer.
  - One authorized synthetic offline acquisition with a fake producer checks
    the exact by-ID route order, private facts, admission binding, approval pin,
    auxiliary tree and step outputs.
  - One Jammy-only authorized handoff uses the real
    `produce_from_verified_payload` and existing `tar-handoff.json`, then the
    existing Arch and Flatpak fan-out verifier.
  - Static tests on the actual registered workflow assert the tar job waits
    only on the verified Linux payload and protected admission, has no native
    or DEB dependency, adds no dispatch entry or reusable caller, does not
    duplicate the one Linux compile, authorizes before downloads, and keeps the
    token scoped to acquisition.
- `.github/release-drafts/linux_build_payload_github.py`
  - `_write_facts` now emits the already-verified `workflowSha` as
    `workflow_sha`. This is the missing small-output field needed by the tar
    consumer; the verifier's accepted facts and checks are unchanged.
- `.github/release-drafts/test_linux_build_payload_github.py`
  - Regression that the facts output exposes `workflow_sha`, `run_id` and
    `verified=true`.
- `.github/scripts/test_desktop_build_native.py`
  - The registered-lane set now includes `linux_tar_input`; all prior lane
    assertions remain.

## Behavior and trust boundaries

- Ordinary direct `desktop-build.yml` dispatch is unchanged: the tar job's
  caller guard skips it. The dormant `desktop-release.yml` was not edited and
  no caller was registered.
- The tar job consumes the same-run verifier outputs, the protected admission
  artifact by ID/digest, one owner approval artifact, one owner auxiliary
  artifact and the exact payload artifact by ID. It never derives an approval
  or auxiliary content from the payload, the admission or another format.
- `produce_from_verified_payload` remains the authority for the format/target,
  exact file set, evidence/tool dispositions, ELF pins, deterministic archive,
  local Jammy tool hashes, atomic no-replace publication and archive readback.
- The new output is `verified=true` only after the upload step succeeded and
  the produced tar and handoff were re-read. It is not a release, signing or
  publication authorization.

## Tests and evidence

RED before the implementation (`/tmp/opencode/task3-handoff-red.log`): the new
test module could not import the absent `linux_tarball_workflow` module. The
workflow DAG/contract assertions also failed before the job and admission
outputs existed.

GREEN after the implementation (all exit 0 unless noted):

```sh
# Host, focused
python3 -B -m unittest test_linux_tarball_workflow
# Ran 21 tests ... OK (skipped=1, Jammy-only)

# Host, full release-draft suites
python3 -B -m unittest discover -s .github/release-drafts -p 'test_*.py'
# Ran 290 tests ... OK (skipped=7)

# Host, affected verifier/native tests
python3 -B -m unittest test_linux_tarball_workflow test_linux_build_payload_github test_release_candidate_qualification
# Ran 68 tests ... OK (skipped=1)
cd .github/scripts && python3 -B -m unittest test_desktop_build_native
# Ran 21 tests ... OK

# Network-disabled Jammy image localhost/intcad-build-jammy:int1501
podman run --rm --network none -v "$PWD":/work:ro -w /work/.github/release-drafts \
  localhost/intcad-build-jammy:int1501 \
  python3 -B -m unittest test_linux_tarball_workflow.JammyAuthorizedHandoffTests -v
# Ran 1 test ... OK

podman run --rm --network none -v "$PWD":/work:ro -w /work/.github/release-drafts \
  localhost/intcad-build-jammy:int1501 python3 -B -m unittest discover -s . -p 'test_*.py'
# Ran 290 tests ... OK (no skips)

podman run --rm --network none -v "$PWD":/work:ro -w /work/.github/scripts \
  localhost/intcad-build-jammy:int1501 python3 -B -m unittest test_linux_fanout
# Ran 7 tests ... OK

# Script suite with the already-present pinned SDK
PYTHONPATH=/tmp/opencode/client-cache-remote-sdk.L6sxXK \
  python3 -B -m unittest discover -s .github/scripts -p 'test_*.py'
# Ran 295 tests ... OK (skipped=3)

actionlint .github/workflows/*.yml .github/release-drafts/desktop-release.yml
# exit 0
PYTHONPYCACHEPREFIX=/tmp/opencode/pycache-check python3 -B -m py_compile \
  .github/release-drafts/linux_tarball_workflow.py \
  .github/release-drafts/test_linux_tarball_workflow.py \
  .github/release-drafts/linux_build_payload_github.py \
  .github/release-drafts/test_linux_build_payload_github.py \
  .github/scripts/test_desktop_build_native.py
# exit 0
git diff --check
# exit 0
```

The default interpreter without the pinned SDK still fails the existing
cache-pilot session tests because `botocore` is absent; this is unchanged from
the base and is unrelated to the tar consumer. The pinned-SDK run is green.
All fixtures are synthetic bytes in private temporary directories. They are not
packages, were not uploaded, and are not release evidence.

## Missing operational inputs

The code can consume independently approved inputs, but none exist. A real
tar.gz remains blocked on:

1. **Owner tar approval.** No independently produced
   `intcad-client-linux-tarball-approval` artifact exists. It must contain
   exactly `approval.json`, match the existing producer schema, bind the exact
   protected release binding (repository/run/attempt/workflow SHA, version,
   source ref/revision/tree, lock, qualification and contract digests), and
   carry the five owner disposition digests, the Jammy `tar`/`gzip` pins, the
   two ELF pins and the exact complete file inventory. The repository control
   must pin its artifact ID, archive SHA-256 and approval JSON SHA-256.
2. **Authoritative auxiliary snapshot.** No owner-approved
   `intcad-client-linux-tarball-auxiliary` artifact exists. It must contain
   exactly the approved non-binary files (desktop/MIME/AppStream metadata, all
   eight icons, the eight notices, the packaged Agent minimum, and the four
   missing documents plus authoritative Agent content when rights exist). Its
   artifact ID and archive SHA-256 must be pinned in the control file.
3. **Rights and content.** The four absent documents
   (`desktop/LICENSE-MIT`, `desktop/LICENSE-APACHE`, `desktop/NOTICE`,
   `desktop/THIRD-PARTY-LICENSES.txt`) and an authoritative Agent runtime/SDK
   bundle are still missing. Legacy/public copies are provenance leads, not
   distribution approval.
4. **Run-bound provisioning sequence.** The approval and producer binding are
   bound to one protected run/attempt/workflow SHA. The versioned control file
   is read from the trusted workflow revision, so an owner must provision the
   exact run-bound approval/auxiliary artifacts and their pins before that
   protected run reaches the tar job. No code path fills or amends the binding
   from downloaded data; if the owner cannot provision the run-bound record in
   advance, a separate protected approval design is required and was not
   invented here.
5. **Protected caller and evidence credential.** The registered workflow still
   has no `desktop-release.yml` caller and no `PLATFORM_EVIDENCE_TOKEN`
   repository secret. The existing release admission remains default-closed.
   This task did not register a caller, create an approval pin or grant any
   format.

## Explicitly NOT_RUN

- Real protected release run and first-attempt tar job.
- Real package bytes, tar digest, artifact upload/readback, install, launch,
  upgrade or recovery checks.
- Signing, publication, release notes and Docs.
- Any Arch/Flatpak packaging from real read-back tar bytes; only the existing
  offline fan-out verifier consumed the synthetic Jammy handoff.
- DEB or any other format; they remain independently held.

No missing item above is inferred from a public/legacy asset or counted as zero.

---

# Fix round 1/5 — protected runtime pin, token split and uploaded-byte readback

Status: **PASS (code and offline/Jammy checks only)** for the four review
findings. No environment, secret, approval, caller, protected run, package,
installation, signing, publication or Docs item was created or performed.

## Fix identity

- Base: `a34652e203df2366c8f323252695ef5be5588f8a`
- Fix commit: `1fbdf9261fef5699a67f6db87d9fd15b2a9b66a5`
  (`ci: gate tar consumer on protected runtime pin`)
- Working tree after commit: only the pre-existing untracked
  `.github/scripts/__pycache__/`, left untouched.
- No remote operation, push, merge, dispatch, caller registration, environment
  creation, secret provisioning, live credential, package output, AWS/GitHub
  write, GUI run, CAD compile or delegation was performed.

## Finding 1 — run-bound values no longer live in the versioned file

The previous static `linux_tarball_approvals.json` entry was removed. The
versioned file is now
`.github/release-drafts/linux_tarball_policy.json`:

```json
{
  "schemaVersion": 1,
  "kind": "intcad-client-linux-tarball-policy",
  "enabled": false,
  "environment": "intcad-linux-tarball-approval"
}
```

It carries no run ID, workflow SHA, binding digest, artifact ID, approval or
auxiliary pin. The checked-in state is disabled.

The registered workflow now has:

- `linux_tar_policy`: no environment, no `secrets`, no artifact token and no
  artifact read. It checks out the trusted workflow revision, reads only the
  versioned switch and emits `enabled=true|false`. With the checked-in policy,
  it emits `false`.
- `linux_tar_input`: waits on the policy job, the verified Linux payload and
  protected admission. Its job-level
  `environment: intcad-linux-tarball-approval` is reached only when
  `needs.linux_tar_policy.outputs.enabled == 'true'`. A disabled policy skips
  the job, so the protected environment is not scheduled or resolved and its
  secret is not read.

The owner runtime pin is the environment-scoped secret
`INTCAD_LINUX_TAR_ENVIRONMENT_PIN`. It is passed only to the token-free
`authorize` step. Its exact schema is:

```json
{
  "schemaVersion": 1,
  "kind": "intcad-client-linux-tarball-runtime-pin",
  "environment": "intcad-linux-tarball-approval",
  "repositoryId": 1472230509,
  "runId": 0,
  "runAttempt": 1,
  "workflowSha": "<40 lowercase hex>",
  "bindingSha256": "sha256:<64 lowercase hex>",
  "approval": {
    "artifactId": 0,
    "archiveSha256": "sha256:<64 lowercase hex>",
    "sha256": "sha256:<64 lowercase hex>"
  },
  "auxiliary": {
    "artifactId": 0,
    "archiveSha256": "sha256:<64 lowercase hex>"
  }
}
```

`authorize` requires the current first attempt, repository, workflow SHA and
payload/admission binding, and validates the exact environment, binding,
approval and auxiliary pins before writing a private selection. An approved
environment without this pin holds (exit 78); the environment approval alone is
never evidence. The token-bearing step revalidates the selection, the
versioned policy digest, the admission artifact and the same binding.

Owners must provision the protected environment before enabling the policy:

- required reviewers, with self-review prevented for the submitter/deployer;
- deployment restricted to protected `main`;
- the `INTCAD_LINUX_TAR_ENVIRONMENT_PIN` secret scoped only to that environment;
- operations policy must forbid a repository or organization secret with the
  same name. GitHub resolves environment secrets when the referencing job
  starts; this code cannot prove provenance after resolution.

The workflow comment and module docstring record these prerequisites. The
workflow does not create or configure the environment.

## Finding 2 — uploaded bytes are verified by ID

`readback` now downloads the actual uploaded artifact through the same pinned
bounded reader using the upload step's `artifact-id` and `artifact-digest`. It
requires:

- metadata `id`, exact artifact name
  `intcad-client-linux-tarball-x86_64`, non-expired state, run ID, repository,
  `main` branch and current workflow SHA;
- upload digest equal to the metadata digest and downloaded ZIP digest;
- exact metadata/body size and the shared 256 MiB bound;
- strict ZIP member set exactly the produced tar name and
  `tar-handoff.json`, with the stage's exact member sizes and SHA-256 values;
- the uploaded handoff's exact schema, binding equal to the independently
  loaded release binding, and tar name/digest equal to the produced result.

Only after all checks does it write `verified=true`; the job's `verified` output
comes from this post-upload readback, not from local files. A wrong upload ID,
name, run, controller, digest, size, member set, substituted tar bytes or
handoff/binding fails with no `verified` output.

## Finding 3 — token boundaries split

- `acquire` is the token-bearing read/measure step. It validates and downloads
  the admission, owner approval, auxiliary and payload artifacts into private
  staging and writes an acquisition manifest. It never calls the producer.
- `stage` is token-free. It revalidates the policy, selection, manifest and
  staged hashes, then calls `produce_from_verified_payload` and reads back the
  local result.
- `readback` is the separate token-bearing post-upload step described above.
- `policy`, `authorize` and pinned `gh` provisioning use no artifact token.

There are exactly two `INTCAD_LINUX_TAR_GH_TOKEN` references in the tar job:
`acquire` and `readback`. The runtime-pin secret appears only in `authorize`.

## Finding 4 — one bounded by-ID helper and shared bounds

- Every artifact download, including the uploaded tar readback, uses
  `_download_artifact`, which validates metadata before download, bounds the
  body through the shared reader and re-hashes the downloaded bytes.
- The auxiliary archive bound now equals `transport.MAX_PAYLOAD_BYTES`
  (256 MiB), not a separate 512 MiB declaration.
- Where a trusted length exists, it is checked before the ZIP route is read.
  The same-run verifier's `archive_bytes` is passed as `expected_size` for the
  payload; a mismatch fails after payload metadata and before the payload ZIP
  request.
- The unused duplicate member-name helper was removed. Admission/approval
  small ZIPs use one bounded member reader; the upload readback uses
  `check_zip_members` plus a bounded handoff-member read instead of loading the
  tar into memory.

## TDD and evidence

Genuine RED was captured against base `a34652e` by running the new test module
with the base implementation, new policy file and base workflow
(`/tmp/opencode/task3-fix1-red-base.log`):

```text
Ran 28 tests ... FAILED (failures=3, errors=23)
```

The failures are the intended missing policy/runtime-pin/stage/readback
interfaces; the base module has no `policy`, `stage` or `readback` modes, no
runtime pin schema and no upload readback.

GREEN after the fix (all exit 0):

```sh
# Focused host
python3 -B -m unittest test_linux_tarball_workflow
# Ran 28 tests ... OK (skipped=1, Jammy-only)

# Full host release-draft suites
python3 -B -m unittest discover -s .github/release-drafts -p 'test_*.py'
# Ran 297 tests ... OK (skipped=7)

# Network-disabled Jammy image localhost/intcad-build-jammy:int1501
podman run --rm --network none -v "$PWD":/work:ro -w /work/.github/release-drafts \
  localhost/intcad-build-jammy:int1501 python3 -B -m unittest discover -s . -p 'test_*.py'
# Ran 297 tests ... OK (no skips)

# Focused registered-workflow and fan-out scripts
cd .github/scripts && python3 -B -m unittest test_desktop_build_native test_linux_fanout
# Ran 28 tests ... OK

podman run --rm --network none -v "$PWD":/work:ro -w /work/.github/scripts \
  localhost/intcad-build-jammy:int1501 python3 -B -m unittest test_linux_fanout
# Ran 7 tests ... OK

# Full script suite with the existing locally cached AWS SDK
PYTHONPATH=/home/hyjing/.local/state/int1452-client-rehearsal-exit-evidence.X0OFJGJU/sdk \
  python3 -B -m unittest discover -s .github/scripts -p 'test_*.py'
# Ran 295 tests ... OK (skipped=3)

actionlint .github/workflows/*.yml .github/release-drafts/desktop-release.yml
# exit 0
PYTHONPYCACHEPREFIX=/tmp/opencode/pycache-check2 python3 -B -m py_compile \
  .github/release-drafts/linux_tarball_workflow.py \
  .github/release-drafts/test_linux_tarball_workflow.py \
  .github/release-drafts/linux_build_payload_github.py \
  .github/scripts/test_desktop_build_native.py
# exit 0
git diff --check
# exit 0
```

The earlier session-local SDK path was removed by the server restart. The full
script suite was rerun with the existing local cached SDK listed above
(`botocore 1.43.79`, `jmespath 1.1.0`, `python-dateutil 2.9.0.post0`,
`urllib3 2.7.0`, `six 1.17.0`) and passed. The default interpreter without that
SDK still has the pre-existing `botocore` gap.

New regression coverage includes: disabled/missing/malformed policy; missing
runtime pin; wrong pin run/attempt/workflow/repository/environment/binding and
pin shape; pin artifact identities checked by the token step; disabled policy
holds without downloads; trusted payload length rejected before ZIP download;
changed admission/approval/auxiliary/payload bytes; tampered staging refused
before the producer; upload readback wrong ID/name/run/controller/digest/size/
members/tar/handoff/binding; exactly two token steps and one runtime-pin step;
no environment/secret/token in the policy job; no repository/org declaration
of the runtime-pin secret; and shared auxiliary/reader bounds.

## Remaining operational inputs and NOT_RUN

The following are still required and were **not** created or inferred:

1. A protected owner deployment of environment
   `intcad-linux-tarball-approval` with required reviewers, self-approval
   disabled, protected `main` deployment policy and unique
   `INTCAD_LINUX_TAR_ENVIRONMENT_PIN` secret; no repo/org secret of that name.
2. A protected owner change enabling `linux_tarball_policy.json` only after
   that environment exists.
3. For each approved run, after the verifier and admission exist, the exact
   runtime pin for that first attempt's binding plus the independent approval
   artifact (`intcad-client-linux-tarball-approval`, exactly `approval.json`)
   and auxiliary artifact (`intcad-client-linux-tarball-auxiliary`, exactly the
   approved non-binary tree), both pinned by ID/digest/JSON digest. The owner
   sets the environment secret with those exact values while the protected job
   waits for approval. No future IDs are guessed or generated by this code.
4. The owner approval content/rights, the four absent licence/notice documents,
   the authoritative Agent runtime/SDK bundle and the auxiliary snapshot
   content remain missing as before.
5. The registered workflow still has no `desktop-release.yml` caller and no
   `PLATFORM_EVIDENCE_TOKEN` repository secret. No release root was registered.

Real protected run, real tar bytes/digest, installation, launch/upgrade/
recovery, signing, publication and Docs remain **NOT_RUN / BLOCKED**. No
environment, secret or approval was created; no live dispatch, package,
remote change, GUI, build, sign, publish or delegation was performed.

---

# Fix round 2/5 — phase-specific stdout and readback-derived identity

Status: **PASS (code and offline/Jammy checks only)**. No environment, secret,
approval, caller, protected run, package, installation, signing, publication or
Docs item was created or performed.

## Fix identity

- Base: `1fbdf9261fef5699a67f6db87d9fd15b2a9b66a5`
- Fix commit: `bb91f47bf9ea2fa763590ea012a59f9b98eb12bc`
  (`ci: reserve tar verification claims for upload readback`)
- Working tree after commit: only the pre-existing untracked
  `.github/scripts/__pycache__/`, left untouched.

## Finding 1 — only readback may claim uploaded-byte verification

`linux_tarball_workflow.py` now prints a phase-specific stdout line:

- `policy`: default-closed policy read; no artifact or secret access.
- `authorize`: owner runtime pin selected; no artifact or token access.
- `acquire`: exact approved inputs acquired and measured privately; no tar
  produced.
- `stage`: private tarball produced and local readback complete; no upload
  verification.
- `readback` only: uploaded tar bytes, handoff and binding read back; no
  release authorization.

`acquirer` and `stage` no longer print the previous `PUBLISHED` upload claim.
The tests capture the real `main(["acquire"])`, `main(["stage"])`,
`main(["policy"])`, `main(["authorize"])` and `main(["readback"])` stdout. The
fake GitHub CLI and fake producer are used only at those external boundaries.

## Finding 2 — job identity is derived only from post-upload readback

`desktop-build.yml` `linux_tar_input` job outputs are now:

```yaml
outputs:
  verified: ${{ steps.readback.outputs.verified }}
  artifact_id: ${{ steps.readback.outputs.artifact_id }}
  tarball_sha256: ${{ steps.readback.outputs.tarball_sha256 }}
  binding_sha256: ${{ needs.release_admission.outputs.binding_sha256 }}
  run_id: ${{ needs.linux_build_payload.outputs.run_id }}
  run_attempt: ${{ needs.linux_build_payload.outputs.run_attempt }}
```

The previous `steps.upload.outputs.artifact-id` and
`steps.stage.outputs.tarball_sha256` exports were removed. The literal-YAML test
asserts the readback-only expressions and their absence. If the readback step
fails or is skipped, it provides no artifact ID, tar digest or `verified` value,
so the job cannot present a verified-looking package identity. The existing
closed policy, protected runtime pin, token boundaries, first-attempt context
and dependency graph are unchanged.

## TDD evidence

A genuine RED was captured against base `1fbdf92` with the new test file and
base implementation (`/tmp/opencode/task3-fix2-red-clean.log`):

```text
Ran 5 tests ... FAILED (failures=3)

FAIL: test_acquire_stdout_never_claims_post_upload_readback
AssertionError: 'acquired and measured' not found in
'pass: uploaded tar bytes, handoff and binding were read back; no release authorization.'

FAIL: test_stage_stdout_never_claims_post_upload_readback
AssertionError: 'local readback' not found in
'pass: uploaded tar bytes, handoff and binding were read back; no release authorization.'

FAIL: test_verified_identity_comes_only_from_the_post_upload_readback
AssertionError: 'artifact_id: ${{ steps.readback.outputs.artifact_id }}' not found
```

GREEN after the fix (all exit 0):

```sh
cd .github/release-drafts
python3 -B -m unittest test_linux_tarball_workflow.PhaseOutputTests \
  test_linux_tarball_workflow.RegisteredWorkflowContractTests.test_verified_identity_comes_only_from_the_post_upload_readback
# Ran 5 tests ... OK

python3 -B -m unittest test_linux_tarball_workflow
# Ran 33 tests ... OK (skipped=1, Jammy-only)

cd ../.. && python3 -B -m unittest discover -s .github/release-drafts -p 'test_*.py'
# Ran 302 tests ... OK (skipped=7)

podman run --rm --network none -v "$PWD":/work:ro -w /work/.github/release-drafts \
  localhost/intcad-build-jammy:int1501 python3 -B -m unittest discover -s . -p 'test_*.py'
# Ran 302 tests ... OK (no skips)

cd .github/scripts
PYTHONPATH=/home/hyjing/.local/state/int1452-client-rehearsal-exit-evidence.X0OFJGJU/sdk \
  python3 -B -m unittest discover -s . -p 'test_*.py'
# Ran 295 tests ... OK (skipped=3)

actionlint .github/workflows/*.yml .github/release-drafts/desktop-release.yml
# exit 0
git diff --check
# exit 0
```

The RED log's initial run also exposed a test-helper placement error in the new
test class; the shared upload helper was moved into the fixture before the
clean RED above was captured. The three behavioral failures are the intended
ones.

## Remaining operational inputs and NOT_RUN

Unchanged from fix round 1/5: no environment, protected runtime pin, owner
approval, auxiliary snapshot, protected caller, credential, real run, package,
installation, signing, publication or Docs evidence exists. The policy remains
disabled. No live dispatch, remote change, package, GUI, build, sign, publish or
delegation was performed.
