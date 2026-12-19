# Task 1 report — Bind reusable Platform evidence to a release admission

Status: **PASS** for the committed offline/admission contract. Live reuse on two
applicable Client admissions is **BLOCKED**: no owner-approved active pins and no
read-only Platform credential were provisioned, and no live dispatch was made.

## Identity

- Repository: `intgral-ai/intcad-client` worktree
  `/home/hyjing/Code/intgral/intcad-client-int1510-rollout`
- Branch: `int1510/private-package-rollout`
- Base: `ecdbaa97a5c0139a52c7a02d6b27fc9768c513f6`
  (`ci: carry the called control identity into every native build (#69)`)
- Current head: `5500a7638728a9631fda83763aba91344de43488`
  (`ci: harden the release admission boundary`)
- Task 1 first commit: `1fe985d1c2d9db637f4e25059911ce550a8651a2`
  (`ci: bind reusable Platform evidence to a release admission`)
- Working tree after commit: clean
- Commit identity used locally: `OpenCode <opencode@localhost>` (no persistent
  Git config change). No push, merge, or remote write was performed.

## What changed

### Reusable admission API

`.github/release-drafts/release_candidate_qualification.py`

- Added `ClientLockFacts` for the trusted release-only path where the Engine is
  resolved from the same raw approved `desktop/Cargo.lock`. The existing
  `ClientCheckoutFacts` path with full Cargo metadata is unchanged.
- Added `ClientAdmission(binding, source_pins, checkout)`.
- Added `ReleaseAdmission(qualification_sha256, engine_revision, bindings)`.
- Added `admit_release(...)`. It verifies one Platform record exactly once,
  requires distinct Client source revisions, requires every admission to resolve
  the same Engine revision, and returns an unchanged copy of each approved
  binding. Each binding must carry the verified `qualificationSha256`.
- `qualify_release_candidate(...)` keeps its previous external behavior and now
  shares the same client-binding checks.

`.github/release-drafts/release_qualification_readback.py`

- Extracted the fixed by-ID provider read once (`_provider_evidence`).
- Added `admit_from_provider(...)`: one authenticated provider readback feeds
  multiple distinct Client admissions.
- `qualify_from_provider(...)` behavior is unchanged.

### Protected release-only admission

`.github/release-drafts/release_admission.py` (new)

- Reads the owner-approved control file; no approval is inferred from the
  uploaded record, provider response, or candidate files.
- Control file starts empty at
  `.github/release-drafts/platform_eligibility_approvals.json`.
- Schema: `schemaVersion`, `kind`, and `approvals[]`; each approval contains
  exact Client `source` pins, release `version`/`contractSha256`, Platform
  `workflowId`/`gateJobId`/`artifactId`/`archiveSha256`, and the record pins
  (`controlSha`, `runId`, `policySha256`, `sourceRevision`, `sourceTree`,
  `sourceLockSha256`, `recordSha256`).
- Resolves one canonical Engine revision from the raw candidate
  `desktop/Cargo.toml` and `desktop/Cargo.lock`; verifies the raw lock digest
  against the protected policy.
- Builds a per-run binding using the current protected run context and the
  owner-approved record digest as `qualificationSha256`.
- Reads the approved archive through the existing bounded by-ID transport.
  The live transport uses the fixed `api.github.com` API host and permits only
  the GitHub signed-download redirect host
  `pipelines.actions.githubusercontent.com`. It never forwards the bearer token
  to a redirect target. It removes `PLATFORM_EVIDENCE_TOKEN` from the process
  environment before any candidate checkout measurement.
- Writes private `binding.json` and `admission.json`:
  - `binding.json` bytes are the exact bytes covered by `bindingSha256`.
  - `admission.json` binds the binding digest, `qualificationSha256`, Engine
    revision, Client source, and Platform run/gate/artifact identity.

### Workflow

`.github/workflows/desktop-build.yml`

- Added optional `workflow_call` secret `PLATFORM_EVIDENCE_TOKEN`.
- Added job `release_admission`:
  - `needs: admit`, `runs-on: ubuntu-22.04`, `timeout-minutes: 10`
  - runs only for the exact protected root
    `github.workflow_ref == intgral-ai/intcad-client/.github/workflows/desktop-release.yml@refs/heads/main`
    on attempt 1, with repository/ref/protected/actor guards; this accepts the
    caller-inherited `workflow_dispatch` event but not a direct
    `desktop-build.yml@main` dispatch
  - `permissions: contents: read`
  - checks out control at `github.workflow_sha` and candidate at
    `needs.admit.outputs.source_commit`, both with
    `persist-credentials: false`
  - passes the Platform credential and called-job control identity only to the
    trusted control script
  - outputs `approved`, `binding_sha256`, `qualification_sha256`,
    `engine_revision`, `run_id`, `run_attempt`
  - uploads private artifact `intcad-release-admission` with `binding.json` and
    `admission.json`, retention 7 days
- The outputs are **intra-workflow only**: they are not exported through
  `on.workflow_call.outputs`. A same-run consumer must use
  `needs.release_admission.outputs...`; Task 2 owns that DAG change.
- `build`, `windows`, and `macos` still need only `admit`; none references
  `release_admission` or the Platform credential, so both caller shapes retain
  their normal native builds.
- The historical Platform IDs are not hardcoded in the workflow.

### Tests

- `.github/release-drafts/test_release_candidate_qualification.py`
  - one admission binds the verified qualification digest
  - two distinct Client admissions reuse one Platform verification
  - second-admission context, lock, Engine, expiry, or record replacement fails
  - duplicate/empty admissions fail
  - static release-only job contract: exact release root, read-only,
    default-closed, no credential in ordinary build lanes
  - empty owner approval channel contains no implicit approval
- `.github/release-drafts/test_release_qualification_readback.py`
  - two admissions issue only one set of fixed by-ID provider reads
  - final run/jobs/artifact snapshots are re-read after the log/ZIP reads
  - rerun attempt, changed conclusion, running gate, expired/expired-marked or
    replaced artifact all fail deterministically
  - the clock is sampled only after the final snapshot; end-sampled expiry is
    enforced; fixed-time offline fixtures remain supported
- `.github/release-drafts/test_actual_platform_eligibility.py`
  - the actual narrowed record/archive fixture binds two distinct Client
    admissions **offline**; explicitly not live reuse acceptance
- `.github/release-drafts/test_release_admission_qualification.py` (new)
  - owner approval selection is exact and default-closed
  - missing/coerced/null pins and duplicate JSON keys fail
  - binding uses current run context and approved qualification digest
  - Engine manifest/lock resolution requires one exact revision
  - candidate checkout facts require the protected source and raw lock
  - exact release caller accepted for caller-shaped dispatch/call; ordinary
    `desktop-build.yml@main` and wrong actor/attempt/ref/control identity fail
  - redirect policy is exact host/port/userinfo-restricted and drops the token
  - both historical routes accept only the observed exact signed host; byte
    and total-deadline bounds are enforced; unsupported hosts fail closed
  - empty owner channel fails before any provider read
- `.github/scripts/test_desktop_build_native.py`
  - updated the exact job-set/interface assertions for the new release-only
    sibling and confirmed build lanes do not depend on it.

## TDD evidence

1. RED before implementation:
   - `AttributeError: module 'release_candidate_qualification' has no attribute 'ClientAdmission'`
   - `ImportError: cannot import name 'admit_from_provider'`
   - workflow static test failed because `release_admission` was absent
   - new approval file absent
2. GREEN after implementation: commands below.

## Checks (exact commands)

All run on Linux, Python `3.14.7` (host), `actionlint 1.7.12`, from the worktree
root. No GUI and no CAD compilation.

| Check | Result |
|---|---|
| `python3 -B -m unittest discover -s .github/release-drafts -p '*qualification*.py'` | **PASS**, 37 tests, 0 failures |
| `python3 -B -m unittest discover -s .github/release-drafts -p test_actual_platform_eligibility.py` | **PASS**, 4 tests, 0 failures |
| `python3 -B -m unittest discover -s .github/release-drafts -p '*.py'` | **PASS**, 214 tests, 4 skipped |
| `python3 -B -m unittest discover -s .github/scripts -p 'test_desktop_build*.py'` | **PASS**, 50 tests, 2 skipped |
| `python3 -B -m py_compile` on the changed Python modules | **PASS** |
| `actionlint` | **PASS**, exit 0 |
| `git diff --check` (before commit) | **PASS**, exit 0 |

Full `.github/scripts` discovery (`test_*.py`) reports 1 failure and 4 errors in
the unchanged `test_client_cache_pilot_session.py` under this host's Python
3.14.7; the focused desktop-build suites above pass. This is outside the changed
files and not attributed to Task 1.

## Historical evidence and active approval

- Historical narrowed Platform evidence remains
  `run 47645199779/1`, gate job `146085786682`, artifact `15988266976`.
  Its fixture record digest is
  `sha256:5033cbc17ce0f15f0bc3cd9c92f267ce467a05905f9028f80a15177dd6273f0f`;
  the fixture archive digest is
  `sha256:ffab0d90c1412fd12b324a2af078dfcbcfc0e4e40087fec16ccf578f43b0be0c`.
- That evidence is **not** an active approval. It is exercised only by offline
  fixtures in `test_actual_platform_eligibility.py`.
- `.github/release-drafts/platform_eligibility_approvals.json` is committed with
  `approvals: []`. The release job therefore fails closed before provider read
  until an owner adds a protected approval.

## Live reuse status

- Live reuse on two applicable Client admissions: **BLOCKED**.
- Missing inputs:
  1. An independently reviewed owner approval entry for each applicable Client
     source in the protected control file.
  2. An owner-provisioned read-only `PLATFORM_EVIDENCE_TOKEN` with access to the
     private Platform run/job/artifact/log endpoints.
  3. The intended release root must pass that secret; the exact protected
     `desktop-release.yml@main` root is required. Task 2 owns the caller/DAG
     wiring and the direct `needs` on `build` and `release_admission`.
- No Platform run was dispatched solely for this proof; no live read, GUI run,
  build, package, publish, push, or merge was performed.

## Remaining authority / integration requirements

1. **Owner approval**: an authorized owner must independently verify and add the
   exact approval entry or entries to
   `.github/release-drafts/platform_eligibility_approvals.json` through a
   protected review. The file is empty by design; nothing in this commit grants
   approval.
2. **Credential provisioning**: an owner must provision
   `PLATFORM_EVIDENCE_TOKEN` as a read-only secret. The current commit declares
   it as an optional reusable-workflow secret and does not provision it.
3. **Task 2 DAG wiring**: `release_admission` outputs are intra-workflow only
   and are not exported through `on.workflow_call.outputs`. Task 2 owns adding
   the package lane's direct `needs` on `build` and `release_admission` (not a
   wait on the reusable workflow as a whole) and any caller secret pass-through.
   Task 1 did not edit `desktop-release.yml`.
4. **Live transport verification**: the exact download host allowlist is
   `pipelines.actions.githubusercontent.com` and
   `productionresultssa0.blob.core.windows.net`; the latter is the observed
   historical ZIP/gate-log redirect target. Any other host, wildcard blob alias,
   port, or userinfo fails closed. If a reviewed live observation shows another
   exact host, update the allowlist; no live claim is made here.
5. **Live revalidation**: the admission re-reads current run/jobs/artifact after
   the log/ZIP reads and samples the validity clock at the end. A later provider
   change after the grant remains a point-in-time limitation; the release policy
   still owns revocation/freshness at promotion.
6. **Release authority**: the admission is not a scheduler grant, signing
   approval, package authorization, or publication approval. Task 4 still owns
   exact-eight promotion, freshness/revocation policy, and delivery evidence.

## Concerns

- The new job adds one small Ubuntu release-call job. Ordinary manual
  dispatches skip it; private build lanes remain independent.
- `release_admission` uses a lock/manifest-derived Engine revision in the
  release-only path rather than running candidate Cargo metadata. This avoids
  executing candidate tooling with a credential and is verified against the
  protected raw lock digest; the existing metadata path remains for
  `qualify_release_candidate`.
- No live proof of the redirect allowlist or the owner approval path exists yet.
  Treat both as **NOT_RUN** until an owner supplies the pins and read-only
  credential.

## Fix round 1/5 (review findings)

Fix base: `1fe985d1c2d9db637f4e25059911ce550a8651a2`
Fix head: `5500a7638728a9631fda83763aba91344de43488`
Branch/worktree: unchanged; working tree clean after commit.

### Finding 1 — intended caller skipped

- The called build inherits the caller event name (`workflow_dispatch`), so the
  previous `workflow_call`-only node skipped the intended release dispatch.
- Fixed in YAML and in the trusted Python entry:
  - YAML requires the exact root
    `github.workflow_ref == intgral-ai/intcad-client/.github/workflows/desktop-release.yml@refs/heads/main`,
    both admitted event names, protected main, fixed repository/actor, and
    attempt 1. A direct `desktop-build.yml@main` dispatch cannot match.
  - `release_admission.require_release_caller` calls the existing
    `desktop_build_policy.admit_run` and then requires the same exact caller
    root. The job now supplies `CONTROL_JOB_CONTEXT: ${{ toJSON(job) }}` so the
    called-file identity and SHA are checked by the existing policy.
  - No new workflow, input, wildcard caller, or broad caller API was added.
- Tests: caller-shaped `workflow_dispatch`/`workflow_call` passes; ordinary
  `desktop-build.yml@main`, wrong actor/attempt/ref/control SHA/event/inputs
  fail. Static checks confirm `build`, `windows`, `macos` still need only
  `admit` and retain their normal native builds for both shapes.

### Finding 2 — signed download host

- The historical artifact ZIP and gate-job logs redirect to
  `productionresultssa0.blob.core.windows.net`; the previous allowlist only had
  `pipelines.actions.githubusercontent.com`.
- The allowlist now contains only the two exact justified hosts, no wildcard.
  The bearer token is attached only to the initial `api.github.com` request; the
  redirect request has no Authorization header.
- `provider_fetch` keeps the fixed-host no-follow policy, validates the final
  URL scheme/host/port/userinfo, reads at most `limit + 1` bytes, and rejects a
  response whose read returns after 30 seconds. That elapsed check is not an
  interruptible total deadline; the job timeout remains the outer bound.
  Unsupported redirects fail closed.
- Tests cover both actual historical routes (`artifacts/15988266976/zip` and
  `jobs/146085786682/logs`), exact-host acceptance, token non-forwarding,
  rejected neighbouring blob hosts/ports/userinfo, byte overflow, and deadline
  overflow. No live calls were made.

### Finding 3 — stale snapshots and clock

- `release_qualification_readback` now re-reads the current run, attempt-jobs
  and artifact metadata after the gate-log and ZIP reads. Those final snapshots
  are the ones passed to eligibility verification, so a rerun attempt, changed
  conclusion, running gate, expired/expired-marked artifact or replaced digest
  is refused.
- `admit_from_provider` and `qualify_from_provider` now sample `now` only after
  the final snapshot; they accept either a fixed `datetime` or a callable. The
  live job passes `lambda: datetime.now(timezone.utc)`.
- Deterministic tests prove the clock is called after all eight reads, enforce
  end-sampled expiry, and change each final metadata field between readback and
  grant. Historical offline fixtures still inject the fixed `NOW` datetime.

### Fix-round RED/GREEN

- RED before fixes:
  - `require_release_caller` missing; ordinary/caller-shaped guards could not
    be exercised.
  - productionresultssa0 redirect rejected by the old allowlist; deadline test
    could not observe `time.monotonic`.
  - recheck tests saw only the five original routes; final run/job/artifact
    changes were not refused; callable clocks were passed to the verifier
    instead of being sampled.
- GREEN after fixes:
  - `python3 -B -m unittest discover -s .github/release-drafts -p '*qualification*.py'` — PASS, 37 tests.
  - `python3 -B -m unittest discover -s .github/release-drafts -p test_actual_platform_eligibility.py` — PASS, 4 tests.
  - `python3 -B -m unittest discover -s .github/release-drafts -p '*.py'` — PASS, 214 tests, 4 skipped.
  - `python3 -B -m unittest discover -s .github/scripts -p 'test_desktop_build*.py'` — PASS, 50 tests, 2 skipped.
  - `actionlint` — PASS, exit 0.
  - `git diff --check` — PASS, exit 0.

### Finding 4 — interface description

- Corrected: `release_admission` outputs are intra-workflow only. They are not
  exported through `on.workflow_call.outputs`.
- Task 2 owns the DAG change so package jobs use direct `needs` on `build` and
  `release_admission`, rather than waiting on the reusable workflow as a whole.
  Task 1 did not edit `desktop-release.yml` or the Task 2 package DAG.

### Remaining boundaries

- Still default closed: `platform_eligibility_approvals.json` has no approvals,
  and no `PLATFORM_EVIDENCE_TOKEN` was provisioned.
- Live reuse on two applicable Client admissions remains **BLOCKED** on owner
  approval and the read-only credential; no live read, dispatch, push, merge,
  GUI run, CAD build, network write, or delegation was performed.
- The signed-host allowlist is based on the stated historical redirect target;
  no live transport verification was performed in this round.
