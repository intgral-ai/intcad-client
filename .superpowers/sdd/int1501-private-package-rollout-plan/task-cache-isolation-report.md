# Task cache-isolation report — isolated three-platform sccache snapshots

Status: **PASS (offline implementation, step-environment wiring and effective-permission model only; cache remains default off and is not exercised live)**
Repository: `intgral-ai/intcad-client` worktree
Worktree: `/home/hyjing/Code/intgral/intcad-client-int1510-rollout`
Branch: `int1510/private-package-rollout`
Base: `d2f1984a567ad78d211beb2a2c54e74f246db9be`
Head: `45bbfca36d56f30fbae6d92da34cd28de67e3b6d`
Commits:
- `ci: implement isolated three-platform sccache snapshots`
  (`70efa127335e53882bc2aeb213cb68d901cdbdc1`)
- `ci: extend trusted cache job timeouts`
  (`246ac221b917f47bb9835d5a6294befe28986df3`)
- `test: cover swapped sccache snapshots`
  (`f45c39d1075c57fbc1272715b34a4df520c38222`)
- `ci: pass cache switch into helper step environments`
  (`a9923c278cdf64b44cae331525d69836d5dd7eaf`)
- `ci: grant caller OIDC and bound the cache helper`
  (`578f8be4e9374388fffd64432d2d6933faf07d10`)
- `ci: bound cache steps below their job budgets`
  (`8d571b5c356b01e6c79c35c87b1373cc771c32f9`)
- `ci: share one materialize deadline and bound cache checkouts`
  (`45bbfca36d56f30fbae6d92da34cd28de67e3b6d`)
Host: Linux, Python 3.14.7 (host); `.github/release-drafts` also run on the pinned
`localhost/intcad-build-jammy:int1501` image
`2371f85261e55a41932d6688de49cb84b943ca755491f892316b1c93165e5e8b`
(digest `sha256:4a7ba9decc08ee3b0e9a649c3dfd4ff4bacd179c8bf0b62afe886a732b872578`,
Python 3.10.12), with `--network none`.

Working tree after the commit contains only the pre-existing untracked
`.github/scripts/__pycache__/` directory. It was not added, removed, cleaned,
or committed. The clean branch `int1510/protected-platform-reuse` was not
modified. Nothing was pushed; no remote branch, PR, dispatch, AWS, STS, OIDC,
GitHub write, package, release, or delegation occurred.

## Scope and structure

Implemented the plan at
`.superpowers/sdd/int1501-private-package-rollout-plan/task-cache-isolation-plan.md`
on `desktop-build.yml` and `desktop_build_cache.py`:

| Platform | Restore job | Save job | Build job | Switch |
|---|---|---|---|---|
| Linux x64 | `cache_restore_linux_x64` | `cache_save_linux_x64` | `build` | `INTCAD_DESKTOP_CACHE_LINUX` |
| Windows x64 | `cache_restore_windows_x64` | `cache_save_windows_x64` | `windows` | `INTCAD_DESKTOP_CACHE_WINDOWS` |
| macOS arm64 | `cache_restore_macos_arm64` | `cache_save_macos_arm64` | `macos` | `INTCAD_DESKTOP_CACHE_MACOS` |

Job IDs use `_` instead of the platform's `-` (`cache_restore_linux_x64`
rather than `cache_restore_linux-x64`) because the repository's workflow
parsers and GitHub expression property dereference use underscore identifiers.
The platform literal stays exact in every helper invocation
(`--platform linux-x64`), artifact name (`intcad-sccache-snapshot-linux-x64`,
`intcad-sccache-save-linux-x64`), and S3 key
(`client-private/d2/sccache/release-v1/linux-x64/snapshot.tar.gz`).

The three restore jobs and three save jobs each:

- run on the platform runner (`ubuntu-22.04`, `windows-2025`, `macos-15`) with
  a 60-minute job timeout; the helper's own 50-minute total deadline
  (`HELPER_WALL_SECONDS = 3000`, composed with the per-phase caps) returns the
  fixed fallback and exit 0 before the job timeout can fire;
- declare only `contents: read` and `id-token: write`; the caller
  `desktop-release.yml` `qualify` job grants the matching `id-token: write`
  because a called workflow cannot elevate the token it receives (round 3);
- check out only the pinned `control` revision through the fail-soft
  `*control_failsoft` anchor (`continue-on-error: true`), never `candidate`.
  The shared build/job `*control` anchor keeps its original strict semantics;
- are gated on the exact protected release caller root
  (`desktop-release.yml@refs/heads/main`), repository and repository ID,
  protected `main`, actor `61653609`, attempt 1, and the platform's
  `vars.INTCAD_DESKTOP_CACHE_* == 'true'`;
- are never reached by an ordinary direct dispatch or by an unset switch.

`cache_restore_*` has `needs: admit`, runs `restore`, and uploads the verified
snapshot artifact only when `available == 'true'`. `cache_save_*` has
`needs: [<platform build>]`, gates on `!cancelled() && build success &&
cache_materialized == 'true'`, downloads the save artifact, runs `save`, and
never checks out candidate code.

Each build lane keeps the shared `build_gate` anchor unchanged, adds only its
platform restore job to `needs`, and remains `contents: read` with no
`id-token`, OIDC request, `AWS_` variable, `SCCACHE_BUCKET`, cloud step, or
credential-bearing step environment. It gains four `continue-on-error` cache
steps:

1. `Download the verified sccache snapshot` (pinned
   `actions/download-artifact@d3f86a106a0bac45b974a628896c90dbdf5c8093`,
   gated on the restore job's `available == 'true'`, fixed runner-temp path);
2. `Materialize the local sccache cache` (gated identically, writes only the
   four local client variables to `GITHUB_ENV`);
3. `Package the local sccache snapshot` (after the existing build/evidence
   steps, gated on `enabled == 'true'` and build success);
4. `Upload the local sccache snapshot` (gated on `packed == 'true'`, pinned
   `actions/upload-artifact@ea165f8d65b6e75b540449e92b4886f43607fa02`,
   `retention-days: 1`).

All six cache artifacts use `retention-days: 1`; existing evidence/tar
artifacts keep `retention-days: 7`. `concurrency.queue: max`,
`cancel-in-progress: false`, the three-lane DAG, the Linux payload verifier,
the tar/fan-out path, and the `workflow_call` outputs are unchanged.

## Helper changes

`desktop_build_cache.py` now has four commands, all with `--platform`:

- `restore`: trusted job only. Exchanges OIDC→STS, performs one ranged signed
  GET, verifies a complete regular file inside `MAX_SNAPSHOT_BYTES`, and
  writes exactly `available`, `snapshot`, `sha256`, `bytes`. Any failure
  prints one fixed fallback line, writes `available=false`, exits 0.
- `materialize`: build job only, no credentials. Requires `RUNNER_TEMP`,
  `GITHUB_ENV`, and `GITHUB_OUTPUT`; refuses a snapshot outside
  `RUNNER_TEMP`, a pre-existing `SCCACHE_DIR`/`RUSTC_WRAPPER`, a size/digest
  mismatch, or unsafe/truncated tar members. On success it provisions and
  version-verifies the pinned wrapper, extracts into a fresh private cache
  under `RUNNER_TEMP`, and appends exactly the four `CLIENT_KEYS` lines to
  `GITHUB_ENV`. On any failure it removes the cache and wrapper, truncates
  the appended `GITHUB_ENV` bytes back to their prior length, prints
  `FALLBACK_LINE`, writes `enabled=false`, exits 0.
- `package`: build job only, no credentials. Validates the cache under
  `RUNNER_TEMP` with the existing cap, refuses an empty cache, creates one
  bounded tar.gz in a private temp directory, and writes `packed`, `path`,
  `bytes`. Failure prints `SAVE_FALLBACK_LINE`, writes `packed=false`, exits 0.
- `save`: trusted job only. Validates the artifact file (absolute, regular,
  not a link, within the cap), validates tar member structure without
  extracting, assumes the role once, performs exactly one PutObject, and
  discards the credentials. Failure prints `SAVE_FALLBACK_LINE`, exits 0.

Removed entirely: `AWS_CLI`, `_aws`, `_aws_environment`, and the AWS CLI
subprocess path. Kept: `provision`/`verify_version`, the pinned official asset
URLs/digests/members, `CLIENT_KEYS`, `CACHE_SIZE`, all existing size/member/
wall-clock limits, the OIDC token parser/claim validation, and the STS XML
parser. There is no listing, delete, HEAD-only dependency, key discovery, or
storage daemon.

### SigV4 without a CLI

The credentialed path is now a small stdlib client:

- `http.client.HTTPSConnection` to
  `intgral-intcad-ci-cache-568714296605-eu-west-2.s3.eu-west-2.amazonaws.com`,
  regional service `s3`, with `ssl.create_default_context()` (hostname and
  certificate verification enabled) and a 30 s socket timeout;
- canonical request/string-to-sign/HMAC-SHA256 signing over
  `hmac`/`hashlib`;
- ranged GET with `Range: bytes=0-<MAX_SNAPSHOT_BYTES-1>`, explicit
  `Content-Range`/`Content-Length` checks, and a 600 s per-phase wall clock;
- PutObject with SHA-256 of the exact file, a bounded streamed body, explicit
  `Content-Length`, `x-amz-security-token` for the session, and
  `x-amz-server-side-encryption: AES256`;
- 404 is `SnapshotMissing`, a normal cold-start fallback, not an error page or
  a listing;
- no subprocess on any credentialed path, no credential in argv, a child
  environment, a file, a log, `GITHUB_OUTPUT`, or `GITHUB_ENV`.

### Pinned AWS documentation vectors

The tests pin the literal S3 API Reference worked examples for GET Object and
PUT Object. Source retrieved 2026-12-06 from
`https://web.archive.org/web/2024id_/https://docs.aws.amazon.com/AmazonS3/latest/API/sig-v4-header-based-auth.html`
(the current `https://docs.aws.amazon.com/AmazonS3/latest/API/sig-v4-header-based-auth.html`
URL returned only the S3 landing title through `webfetch`, so the archived
copy of the same AWS page supplied the literals; no live signing request was
sent). The general canonicalization rules were also checked against
`https://docs.aws.amazon.com/IAM/latest/UserGuide/create-signed-request.html`
and `https://docs.aws.amazon.com/IAM/latest/UserGuide/reference_sigv-examples.html`.

| Vector | Canonical-request SHA-256 | Signature |
|---|---|---|
| GET `/test.txt`, host `examplebucket.s3.amazonaws.com`, `Range: bytes=0-9`, `20130524T000000Z` | `7344ae5b7ee6c3e7e6b0fe0640412a37625d1fbfff95c48bbb2dc43964946972` | `f0e8bdb87c964420e857bd35b5d6ed310bd44f0170aba48dd91039c6036bdb41` |
| PUT `/test%24file.text`, body `Welcome to Amazon S3.`, storage class `REDUCED_REDUNDANCY` | `9e0e90d9c76de8fa5b200d8c849cd5b8dc7a3be3951ddb7f6a76b4158342019d` | `98ad721746da40c64f1a55b78f14c238d841ea1380cd77a1b5971af0ece108bd` |

The tests assert the complete canonical-request strings, both hashes, both
signatures, that changing a header or body changes the signature, and that a
session token is both sent and included in `SignedHeaders`.

## Transfer-channel ruling (documented)

The snapshot crosses jobs only as a run-scoped GitHub Actions artifact in the
private repository, pinned to `retention-days: 1`. Repository artifact access
requires repository read access, the same boundary as the private source from
which the cache is derived. Nothing crosses to ordinary pull requests, fork
pull requests, other runs, or other repositories.

Cost if this is wrong: a repository reader could download compiled objects for
one day. The alternatives — a decryption key or AWS credentials inside
candidate-capable build jobs — are worse because they create a new usable
credential path in code that executes candidate bytes. The bounded artifact is
the approved trade.

Residual risk that is explicitly **not** claimed solved: a dependency that runs
during the build can still poison the local cache and therefore the saved
snapshot. Writes are limited to protected-main release builds, keys are fixed
per platform, and the owner can rotate the `client-private/d2/sccache/release-v1/`
prefix. The review should not treat this implementation as cache-integrity
proof.

## Controller-found wiring defect and fix (round 2)

Controller verification at `f45c39d` found a real integration defect. All four
commands call `_switch_enabled(environ, platform)` first and return `False`
silently when the switch variable is absent. The workflow passed
`vars.INTCAD_DESKTOP_CACHE_*` only inside each job's `if:` expression. Workflow
step environments do not inherit `vars`, so with a switch set to `true` in the
repository every helper still no-opped: no OIDC exchange, no S3 GET, no
`GITHUB_ENV` write, no package artifact, no save, and no fallback line. The
original unit tests set the switch themselves and therefore hid the defect.

Fix `a9923c278cdf64b44cae331525d69836d5dd7eaf` adds the platform's switch to
the step `env` of every helper invocation, sourced from the same repository
variable:

| Helper invocation | Step env added |
|---|---|
| `restore` (three restore jobs) | `INTCAD_DESKTOP_CACHE_{LINUX,WINDOWS,MACOS}: ${{ vars.INTCAD_DESKTOP_CACHE_* }}` |
| `materialize` (three build lanes) | same platform switch, alongside the existing snapshot path/digest/bytes |
| `package` (three build lanes) | same platform switch, carried into the credential-free local packer |
| `save` (three save jobs) | same platform switch, alongside `INTCAD_CACHE_ARTIFACT` |

The helper-side check is unchanged: `_switch_enabled` still requires the exact
literal string `true`, so an unset variable, empty value, `TRUE`, `1`, or any
other value remains inert. `GITHUB_ENV`, `GITHUB_OUTPUT`, and `RUNNER_TEMP`
remain runner-provided ambient values; the existing snapshot and artifact
expressions are unchanged.

## Round-3 caller OIDC grant and total helper deadline

Independent review found two gaps at `a9923c2`: the cache helper was inert under
the registered release caller, and the cache-job timeout could still fail the
job outside the helper's per-phase caps.

### Effective permission defect and fix (F1, blocking)

The release caller root `desktop-release.yml` is the only gate for the cache
jobs. Its `qualify` job granted only `actions: read` and `contents: read`. A
called reusable workflow cannot exceed the caller's grant, so the
`id-token: write` declarations on the six cache jobs were unusable: GitHub
would not export `ACTIONS_ID_TOKEN_REQUEST_URL`/`_TOKEN`, `_oidc_request` would
raise, every restore would take its fallback, and save would never run.

`578f8be` adds `id-token: write` to the caller `qualify` job permissions only.
That job has no checkout, `runs-on` or steps, so no candidate or caller code
can use the token there. The caller top-level permission stays
`contents: read`; every candidate-capable build job (`build`, `windows`,
`macos`) still declares only `contents: read` with no `id-token`, no OIDC
request variable, and no AWS variable in its job or step environment.

`test_desktop_release_caller.py` now asserts the exact caller block, that the
only caller `id-token` occurs on the step-free job, that the called workflow
grants OIDC only to the six trusted cache jobs, and that candidate jobs and
step environments gain no OIDC/AWS. `BuildOidcScopeTests` models effective
permissions as the caller/called intersection: with the caller grant present
the cache restore job builds the OIDC request and reaches the mocked
token/STS exchange; with the grant removed the same job's `_oidc_request`
raises and `restore_from_environment` writes `available=false` with the fixed
fallback line. This is an offline model, not hosted permission proof.

### Timeout and checkout fail-soft fix (F2, medium)

The six cache jobs now use `timeout-minutes: 60`. The helper adds
`HELPER_WALL_SECONDS = 50 * 60` (3000 s), below that job timeout, and composes
it with each phase cap through `_phase_check`. Restore enforces it across the
OIDC exchange, bounded download and fingerprint; save enforces it across tar
validation, OIDC exchange, fingerprint and the single PutObject. When the total
budget expires, the helper takes its existing fixed fallback line and `main`
returns 0 before GitHub's job timeout can fire.

The six cache jobs now check out `control` through `&control_failsoft`, a
checkout step with `continue-on-error: true`; a transient checkout failure
leaves the cache job green and the helper then fails soft. The original
`&control` anchor and every build-job checkout are unchanged. Tests assert the
60-minute timeout, the total deadline at each phase, and the fail-soft/strict
checkout split.

## Round-4 step timeouts (residual 5)

The final scoped re-review returned PASS with one residual: the build-job cache
steps and the cache-job artifact steps had no step timeout. Every one of those
steps is `continue-on-error: true`, but that does not cover the job timeout, so
a hung artifact action could consume the 90-minute build budget and fail the
whole build job after its evidence had already been uploaded, reddening an
otherwise successful release run. The helper deadline did not cover these
steps because they are GitHub artifact actions, not helper code.

`8d571b5` adds `timeout-minutes` to all 18 cache-related steps outside the
helper deadline:

| Step | Occurrences | Timeout | Owning job (timeout) |
|---|---|---|---|
| `Download the verified sccache snapshot` (build lane) | 3 | 4 | `build` / `windows` / `macos` (90) |
| `Materialize the local sccache cache` | 3 | 8 | same |
| `Package the local sccache snapshot` | 3 | 8 | same |
| `Upload the local sccache snapshot` (save artifact) | 3 | 4 | same |
| `Upload the verified sccache snapshot` (restore artifact) | 3 | 8 | `cache_restore_*` (60) |
| `Download the local sccache snapshot` (save input) | 3 | 8 | `cache_save_*` (60) |

The documented worst case fits every budget:

- build lanes: 65-minute observed compile + 4 + 8 + 8 + 4 = 89 <= 90;
- restore jobs: 50-minute helper deadline + 8 = 58 <= 60;
- save jobs: 8 + 50-minute helper deadline = 58 <= 60.

The helper's snapshot extraction/creation/validation phase cap is reduced from
600 s to `SNAPSHOT_WALL_SECONDS = 300`, provably below the 8-minute (480 s)
materialize and package step timeouts, so a bounded snapshot phase reaches the
existing fixed fallback instead of being canceled by the step timeout. The
50-minute `HELPER_WALL_SECONDS` deadline and every byte/member bound
(`MAX_SNAPSHOT_BYTES`, `MAX_CACHE_BYTES`, `MAX_SNAPSHOT_MEMBERS`,
`MAX_MEMBER_BYTES`, archive caps) are unchanged.

Three tests were added to `WorkflowCacheBoundaryTests`:

- `test_every_cache_step_has_an_integer_timeout_below_its_job` parses the real
  workflow, requires exactly one plain integer `timeout-minutes` per targeted
  step, pins the expected value, and requires it to be below the owning job
  timeout;
- `test_documented_cache_step_costs_fit_each_job_budget` recomputes the
  24/58/58 arithmetic from the YAML and the helper constants;
- `test_helper_snapshot_phase_cap_fits_materialize_and_package` pins
  `SNAPSHOT_WALL_SECONDS = 300` and requires it below both step timeouts.

Mutation checks in a throwaway copy of the tree: removing the build
materialize timeout failed the new tests, raising the save download timeout
from 8 to 9 failed the composition test, and setting the helper cap back to 600
failed the phase-cap test. The unmodified copy passes all three.

## Round-5 materialize deadline (narrow confirmation)

The narrow confirmation found that `materialize_from_environment` still called
`_file_fingerprint(snapshot)` with the 600 s transfer cap. The fingerprint, the
provision archive download, and the 300 s extraction were separate budgets, so
their worst case exceeded the 8-minute (480 s) materialize step timeout even
though each phase had its own bound.

`45bbfca` adds `MATERIALIZE_WALL_SECONDS = 420` and creates it once at the
start of `materialize_from_environment`. The same `check` is passed to:

- `_file_fingerprint(snapshot, check)`, which composes 600 s with the 420 s
  command deadline;
- `provision(platform, runner_temp, check)`, which forwards it to
  `download_archive(..., check=...)`; that function composes the 600 s transfer
  cap and checks the shared deadline before opening the connection and on every
  bounded 1 MiB response chunk, then once more after the read;
- `extract_snapshot_file(snapshot, cache, check)`, which composes the 300 s
  snapshot cap with the shared deadline. `extract_snapshot` accepts the same
  optional check for symmetry.

Every phase is therefore below 420 s, and a slow phase raises `CacheError`
before the helper's existing fixed fallback and exit 0, with 60 s left before
GitHub's 480 s step timeout. Existing callers that omit `check` keep the
previous per-phase behavior.

The `&control_failsoft` checkout anchor also gains `timeout-minutes: 5`, so all
six cache jobs' fail-soft `control` checkouts are bounded. The strict `&control`
anchor used by `admit` and the three build-job checkouts is unchanged and has no
step timeout. Five minutes is below each cache job's 60-minute budget.

New tests:

- `MaterializeDeadlineTests.test_materialize_passes_one_deadline_to_every_phase`
  pins one `_wall_clock(MATERIALIZE_WALL_SECONDS)` call and asserts the same
  object reaches fingerprint, provision, and extraction;
- `test_archive_download_checks_the_shared_deadline_before_network` and
  `test_extraction_checks_the_shared_deadline` show each helper refuses work
  once the shared deadline expires;
- `test_materialize_deadline_is_below_its_step_timeout` fails when the constant
  is absent or not below 480 s on all three build lanes;
- `test_fail_soft_cache_checkout_has_an_integer_timeout_below_its_job` pins the
  anchor's integer 5-minute timeout and requires it below all six cache-job
  timeouts;
- `test_strict_admit_and_build_checkouts_keep_no_step_timeout` guards the
  untouched strict checkouts.

Mutation checks in throwaway copies: `MATERIALIZE_WALL_SECONDS = 500` failed
the deadline test with `500 not less than 480`; removing `check` from the
fingerprint, provision, or extraction call each failed the pass-through test;
removing the checkout timeout failed the checkout test with `0 != 1`. The
unmodified tree passes all five.

## TDD red evidence (before implementation)

Commands were run from the worktree. Red logs were kept under
`/tmp/opencode/` (local only).

| Command | Red result |
|---|---|
| `cd .github/scripts && python3 -B -m unittest test_desktop_build_cache` | `Ran 66 tests`, `FAILED (failures=7, errors=55)` — new SigV4/restore/materialize/package/save/workflow tests failed against the pre-change AWS-CLI helper and cache-free workflow. |
| `cd .github/scripts && python3 -B -m unittest test_desktop_build_native` | `Ran 21 tests`, `FAILED (failures=3)` — old `needs` lists, build-step set, output block, and upload count contradicted the new structure. |
| `cd .github/release-drafts && PYTHONPATH=$HOME/.local/state/int1452-client-rehearsal-exit-evidence.X0OFJGJU/sdk NO_PROXY=127.0.0.1 no_proxy=127.0.0.1 python3 -B -m unittest test_release_candidate_qualification` | `Ran 16 tests`, `FAILED (failures=3)` — each ordinary lane still expected `needs: [admit, release_admission]`. |

Additional hardening test written after the first green pass, then made red
against that version:

`test_output_failure_after_environment_write_removes_the_environment` failed
with the materialized `SCCACHE_DIR`, `SCCACHE_CACHE_SIZE`,
`SCCACHE_IGNORE_SERVER_IO_ERROR`, and `RUSTC_WRAPPER` lines still present in
`GITHUB_ENV` (`FAILED (failures=1)`). The implementation was then changed to
record the prior `GITHUB_ENV` size and truncate back to it on failure; the
test is now green.

### Round-2 wiring red evidence

Before the YAML fix, the new `WorkflowHelperEnvironmentTests` ran against the
real `desktop-build.yml`:

`cd .github/scripts && python3 -B -m unittest test_desktop_build_cache.WorkflowHelperEnvironmentTests -v`

Result: `Ran 5 tests`, `FAILED (failures=12)`. Each failure was exactly
`'INTCAD_DESKTOP_CACHE_<PLATFORM>' not found in ...` for `restore`,
`materialize`, `package`, and `save` on Linux, Windows, and macOS. The
switch-off subtest passed because no switch was present anywhere, which is
precisely why live behavior was inert. Log:
`/tmp/opencode/int1510-cache-env-wiring/red.log`.

### Round-3 red evidence

The new tests were run against the pre-change tree: `git archive HEAD .github`
from `a9923c2` in a temporary directory, with only the new
`test_desktop_build_cache.py` and `test_desktop_release_caller.py` overlaid.
The old helper and workflows therefore supplied the implementation under test.

`cd <temp>/.github/scripts && PYTHONPATH=$HOME/.local/state/int1452-client-rehearsal-exit-evidence.X0OFJGJU/sdk NO_PROXY=127.0.0.1 no_proxy=127.0.0.1 python3 -B -m unittest test_desktop_build_cache test_desktop_build_native test_desktop_release_caller`

Result: `Ran 127 tests`, `FAILED (failures=10, errors=10)`. Log (local only):
`/tmp/opencode/int1510-cache-grant-red.76rx1q/red.log`. Representative
failures:

- `ProtectedReleaseCallerTests.test_caller_permissions_grant_oidc_only_to_the_step_free_job`
  found no caller `id-token`;
- `BuildOidcScopeTests.test_effective_oidc_needs_the_caller_and_called_write_grant`
  and `test_oidc_is_functional_only_with_the_caller_grant` failed because the
  caller grant was absent;
- `HelperTotalDeadlineTests` errored with
  `module 'desktop_build_cache' has no attribute 'HELPER_WALL_SECONDS'`;
- `WorkflowCacheBoundaryTests.test_trusted_cache_jobs_use_a_sixty_minute_timeout`
  found `timeout-minutes: 30`;
- `test_cache_checkout_is_fail_soft_but_build_checkout_is_not` found no
  `&control_failsoft` anchor.

### Round-4 red evidence

The three new tests were run against `578f8be` with only the new
`test_desktop_build_cache.py` overlaid (the old helper and workflow supplied the
implementation under test), in a temporary `git archive` tree:

`cd <temp>/.github/scripts && PYTHONPATH=$HOME/.local/state/int1452-client-rehearsal-exit-evidence.X0OFJGJU/sdk NO_PROXY=127.0.0.1 no_proxy=127.0.0.1 python3 -B -m unittest test_desktop_build_cache.WorkflowCacheBoundaryTests.test_every_cache_step_has_an_integer_timeout_below_its_job test_desktop_build_cache.WorkflowCacheBoundaryTests.test_documented_cache_step_costs_fit_each_job_budget test_desktop_build_cache.WorkflowCacheBoundaryTests.test_helper_snapshot_phase_cap_fits_materialize_and_package`

Result: `Ran 3 tests`, `FAILED (failures=20)` — 18 missing
`timeout-minutes:` assertions, one composition failure per build-lane shape,
and `AssertionError: 600 != 300` for the phase cap. Log (local only):
`/tmp/opencode/int1510-timeout-red/red.log`.

### Round-5 red evidence

The new tests were overlaid on an exact `git archive HEAD` (`8d571b5`) tree in
`/tmp/opencode/int1510-materialize-deadline-red`, so the old helper and workflow
supplied the implementation under test:

`cd <temp>/.github/scripts && PYTHONPATH=$HOME/.local/state/int1452-client-rehearsal-exit-evidence.X0OFJGJU/sdk NO_PROXY=127.0.0.1 no_proxy=127.0.0.1 python3 -B -m unittest test_desktop_build_cache.MaterializeDeadlineTests test_desktop_build_cache.WorkflowCacheBoundaryTests.test_materialize_deadline_is_below_its_step_timeout test_desktop_build_cache.WorkflowCacheBoundaryTests.test_fail_soft_cache_checkout_has_an_integer_timeout_below_its_job`

Result: `Ran 6 tests`, `FAILED (failures=1, errors=4)`: no
`MATERIALIZE_WALL_SECONDS`, `download_archive()`/`extract_snapshot_file()`
reject the new check argument, and the fail-soft checkout has no timeout
(`0 != 1`). The direct fingerprint test passes on the old helper because
`_file_fingerprint` already accepted an optional check; the materialize
pass-through test is what catches the missing application there. Log (local
only): `/tmp/opencode/int1510-materialize-deadline-red/red.log`.

## Green evidence (round-2 head `a9923c2`)

| Command | Result |
|---|---|
| `cd .github/scripts && python3 -B -m unittest test_desktop_build_cache test_desktop_build_native test_desktop_release_caller` | **PASS**, 115 tests |
| `cd .github/scripts && PYTHONPATH=$HOME/.local/state/int1452-client-rehearsal-exit-evidence.X0OFJGJU/sdk NO_PROXY=127.0.0.1 no_proxy=127.0.0.1 python3 -B -m unittest discover -s . -p 'test_*.py'` | **PASS**, 389 tests, 3 skipped |
| `podman run --rm --network none -v "$PWD:/work:ro" -w /work/.github/release-drafts localhost/intcad-build-jammy:int1501 python3 -B -m unittest discover -s . -p 'test_*.py'` | **PASS**, 371 tests, 7 skipped, exit 0, image `2371f852...` |
| `podman run --rm --network none -v "$PWD:/work:ro" -w /work/.github/scripts localhost/intcad-build-jammy:int1501 python3 -B -m unittest test_desktop_build_cache test_desktop_build_native test_desktop_release_caller` | **PASS**, 115 tests, exit 0, same image |
| `actionlint -shellcheck /nix/store/nv1wxm4s57407583l8c7p7gasi81cdp1-shellcheck-0.11.0-bin/bin/shellcheck .github/workflows/desktop-build.yml .github/workflows/desktop-release.yml` | **Known-only failure**, exit 1, same single `concurrency.queue` diagnostic; ShellCheck 0.11.0 ran |
| `PATH=/nix/store/nv1wxm4s57407583l8c7p7gasi81cdp1-shellcheck-0.11.0-bin/bin:$PATH python3 -B .superpowers/sdd/int1501-private-package-rollout-plan/check-protected-caller-lint.py` | **PASS**, 20 caller tests, actionlint invoked with working ShellCheck 0.11.0, only the known queue diagnostic accepted; exit 0 |
| `git diff --check` / `git diff --cached --check` | **PASS**, exit 0 |
| `PYTHONPYCACHEPREFIX=/tmp/opencode/int1510-cache-env-wiring/pycache-final python3 -B -m py_compile .github/scripts/desktop_build_cache.py .github/scripts/test_desktop_build_cache.py .github/scripts/test_desktop_build_native.py .github/scripts/test_desktop_release_caller.py` | **PASS**, exit 0 |

## Green evidence (final head `578f8be`)

| Command | Result |
|---|---|
| `cd .github/scripts && PYTHONPATH=$HOME/.local/state/int1452-client-rehearsal-exit-evidence.X0OFJGJU/sdk NO_PROXY=127.0.0.1 no_proxy=127.0.0.1 python3 -B -m unittest test_desktop_build_cache test_desktop_build_native test_desktop_release_caller` | **PASS**, 127 tests |
| `cd .github/scripts && PYTHONPATH=$HOME/.local/state/int1452-client-rehearsal-exit-evidence.X0OFJGJU/sdk NO_PROXY=127.0.0.1 no_proxy=127.0.0.1 python3 -B -m unittest discover -s . -p 'test_*.py'` | **PASS**, 401 tests, 3 skipped |
| `cd .github/release-drafts && PYTHONPATH=$HOME/.local/state/int1452-client-rehearsal-exit-evidence.X0OFJGJU/sdk NO_PROXY=127.0.0.1 no_proxy=127.0.0.1 python3 -B -m unittest discover -s . -p 'test_*.py'` | **PASS**, 371 tests, 16 skipped |
| `podman run --rm --network none -v "$PWD:/work:ro" -w /work/.github/release-drafts localhost/intcad-build-jammy:int1501 python3 -B -m unittest discover -s . -p 'test_*.py'` | **PASS**, 371 tests, 7 skipped, exit 0, image `2371f85261e5` |
| `podman run --rm --network none -v "$PWD:/work:ro" -w /work/.github/scripts localhost/intcad-build-jammy:int1501 python3 -B -m unittest test_desktop_build_cache test_desktop_build_native test_desktop_release_caller` | **PASS**, 127 tests, exit 0, same image |
| `actionlint -shellcheck /nix/store/nv1wxm4s57407583l8c7p7gasi81cdp1-shellcheck-0.11.0-bin/bin/shellcheck .github/workflows/desktop-build.yml .github/workflows/desktop-release.yml` | **Known-only failure**, exit 1, exactly one `concurrency.queue` diagnostic; ShellCheck 0.11.0 ran |
| `PATH=/nix/store/nv1wxm4s57407583l8c7p7gasi81cdp1-shellcheck-0.11.0-bin/bin:$PATH python3 -B .superpowers/sdd/int1501-private-package-rollout-plan/check-protected-caller-lint.py` | **PASS**, 24 caller tests, only the known queue diagnostic accepted; exit 0 |
| `git diff --check` | **PASS**, exit 0 |
| `PYTHONPYCACHEPREFIX=/tmp/opencode/int1510-cache-grant-pycache python3 -B -m py_compile .github/scripts/desktop_build_cache.py .github/scripts/test_desktop_build_cache.py .github/scripts/test_desktop_build_native.py .github/scripts/test_desktop_release_caller.py` | **PASS**, exit 0 |

## Green evidence (round-4 head `8d571b5`)

| Command | Result |
|---|---|
| `cd .github/scripts && PYTHONPATH=$HOME/.local/state/int1452-client-rehearsal-exit-evidence.X0OFJGJU/sdk NO_PROXY=127.0.0.1 no_proxy=127.0.0.1 python3 -B -m unittest test_desktop_build_cache test_desktop_build_native test_desktop_release_caller` | **PASS**, 130 tests |
| `cd .github/scripts && PYTHONPATH=$HOME/.local/state/int1452-client-rehearsal-exit-evidence.X0OFJGJU/sdk NO_PROXY=127.0.0.1 no_proxy=127.0.0.1 python3 -B -m unittest discover -s . -p 'test_*.py'` | **PASS**, 404 tests, 3 skipped |
| `cd .github/release-drafts && PYTHONPATH=$HOME/.local/state/int1452-client-rehearsal-exit-evidence.X0OFJGJU/sdk NO_PROXY=127.0.0.1 no_proxy=127.0.0.1 python3 -B -m unittest discover -s . -p 'test_*.py'` | **PASS**, 371 tests, 16 skipped |
| `podman run --rm --network none -v "$PWD:/work:ro" -w /work/.github/release-drafts localhost/intcad-build-jammy:int1501 python3 -B -m unittest discover -s . -p 'test_*.py'` | **PASS**, 371 tests, 7 skipped, exit 0, image `2371f85261e5` |
| `podman run --rm --network none -v "$PWD:/work:ro" -w /work/.github/scripts localhost/intcad-build-jammy:int1501 python3 -B -m unittest test_desktop_build_cache test_desktop_build_native test_desktop_release_caller` | **PASS**, 130 tests, exit 0, same image |
| `actionlint -shellcheck /nix/store/nv1wxm4s57407583l8c7p7gasi81cdp1-shellcheck-0.11.0-bin/bin/shellcheck .github/workflows/desktop-build.yml .github/workflows/desktop-release.yml` | **Known-only failure**, exit 1, exactly one `concurrency.queue` diagnostic; ShellCheck 0.11.0 ran |
| `PATH=/nix/store/nv1wxm4s57407583l8c7p7gasi81cdp1-shellcheck-0.11.0-bin/bin:$PATH python3 -B .superpowers/sdd/int1501-private-package-rollout-plan/check-protected-caller-lint.py` | **PASS**, 24 caller tests, only the known queue diagnostic accepted; exit 0 |
| `git diff --check` | **PASS**, exit 0 |
| `PYTHONPYCACHEPREFIX=/tmp/opencode/int1510-timeout-pycache python3 -B -m py_compile .github/scripts/desktop_build_cache.py .github/scripts/test_desktop_build_cache.py .github/scripts/test_desktop_build_native.py .github/scripts/test_desktop_release_caller.py` | **PASS**, exit 0 |

## Green evidence (round-5 head `45bbfca`)

| Command | Result |
|---|---|
| `cd .github/scripts && PYTHONPATH=$HOME/.local/state/int1452-client-rehearsal-exit-evidence.X0OFJGJU/sdk NO_PROXY=127.0.0.1 no_proxy=127.0.0.1 python3 -B -m unittest test_desktop_build_cache test_desktop_build_native test_desktop_release_caller` | **PASS**, 137 tests |
| `cd .github/scripts && PYTHONPATH=$HOME/.local/state/int1452-client-rehearsal-exit-evidence.X0OFJGJU/sdk NO_PROXY=127.0.0.1 no_proxy=127.0.0.1 python3 -B -m unittest discover -s . -p 'test_*.py'` | **PASS**, 411 tests, 3 skipped |
| `podman run --rm --network none -v "$PWD:/work:ro" -w /work/.github/release-drafts localhost/intcad-build-jammy:int1501 python3 -B -m unittest discover -s . -p 'test_*.py'` | **PASS**, 371 tests, 7 skipped, exit 0, image `2371f85261e5` |
| `actionlint -shellcheck /nix/store/nv1wxm4s57407583l8c7p7gasi81cdp1-shellcheck-0.11.0-bin/bin/shellcheck .github/workflows/desktop-build.yml .github/workflows/desktop-release.yml` | **Known-only failure**, exit 1, exactly one `concurrency.queue` diagnostic; ShellCheck 0.11.0 ran |
| `PATH=/nix/store/nv1wxm4s57407583l8c7p7gasi81cdp1-shellcheck-0.11.0-bin/bin:$PATH python3 -B .superpowers/sdd/int1501-private-package-rollout-plan/check-protected-caller-lint.py` | **PASS**, 24 caller tests, only the known queue diagnostic accepted; exit 0 |
| `git diff --check` / `git diff --cached --check` | **PASS**, exit 0 |
| `PYTHONPYCACHEPREFIX=/tmp/opencode/int1510-materialize-deadline-pycache python3 -B -m py_compile .github/scripts/desktop_build_cache.py .github/scripts/test_desktop_build_cache.py .github/scripts/test_desktop_build_native.py .github/scripts/test_desktop_release_caller.py` | **PASS**, exit 0 |

The local compatibility checker and ShellCheck binary are ignored local
artifacts; neither is committed. Plain actionlint remains incompatible with
`queue: max`; no global suppression or workflow exception was added.

## Behavioral coverage added

- **SigV4**: pinned GET/PUT documentation canonical strings and signatures;
  session token presence and signature change; changed header/body changes
  the signature; URI/header/query normalization; unsafe credentials refused;
  virtual-host endpoint and default TLS verification.
- **Restore**: 404 normal fallback with `available=false`; oversize,
  truncated, short, missing-length, wrong-range and trailing-body failures;
  exact success `sha256`/`bytes`; one request; no subprocess; no credential in
  outputs, files, or `GITHUB_ENV`; transfer wall-clock limit; `main` exits 0.
- **Materialize**: bad digest/size, oversize, truncated, swapped or unsafe tar,
  snapshot outside `RUNNER_TEMP`, pre-existing cache, and wrapper-provision
  failure all leave an empty cache, no client environment, `enabled=false`,
  and the fixed fallback; success writes exactly the four keys and extracts
  only validated members; output-write failure rolls back `GITHUB_ENV`.
- **Package**: empty cache and cap violations produce `packed=false`; produced
  tar passes `validate_snapshot_file` and round-trips through extraction;
  cache outside `RUNNER_TEMP` refused; no credentials or network.
- **Save**: unsafe/absolute/traversal/symlink/hardlink/fifo/duplicate/
  directory/missing/oversize artifacts refused before OIDC or HTTP; success is
  one PutObject with the exact body, key, explicit `Content-Length`,
  `x-amz-security-token`, and `x-amz-server-side-encryption: AES256`; failure
  is one fixed line and exit 0; no subprocess.
- **Workflow**: both trusted jobs per platform exist with only the pinned
  `control` checkout, exact pins/names/retention, protected
  caller/actor/attempt/switch gates, `!cancelled()` save gate with build
  success and `cache_materialized`, save impossibility on build failure,
  platform isolation, no candidate OIDC/AWS/restore/save, no credentialed
  artifact upload, and intact `queue: max` and `build_gate` anchors.
- **Workflow helper environments (round 2)**: the integration test parses the
  real `desktop-build.yml`, merges job and step `env` with only runner-provided
  ambient values, and resolves the GitHub expressions. With the switch `true`,
  all 12 helper invocations proceed: restore reaches OIDC and transfer,
  materialize writes exactly the four client variables to `GITHUB_ENV` and
  `enabled=true`, package writes a valid `packed=true` snapshot, and save
  reaches OIDC and upload. With the switch key missing, an undefined variable,
  `TRUE`, `false`, or `1`, all four commands stop before OIDC, network, cache
  extraction, packaging, stdout, `GITHUB_ENV`, or `GITHUB_OUTPUT`. The native
  lanes are also checked to resolve `INTCAD_NATIVE_PYTHON` from job-level env.
- **Effective caller permissions (round 3)**: the caller block, the six
  called cache grants, and candidate job/step environments are asserted;
  OIDC is modeled as the caller/called intersection, and removing the caller
  grant is shown to make `restore` fall back with `available=false`.
- **Total deadline (round 3)**: `HELPER_WALL_SECONDS` is below the 60-minute
  job timeout; restore is exercised at the OIDC and download boundaries, and
  save at validation, fingerprint and PutObject, each producing the fixed
  fallback line. Checkout fail-soft is asserted only for the six cache jobs;
  the shared build checkout anchor stays strict.
- **Step timeouts (round 4)**: all 18 cache artifact download/materialize/
  package/upload steps have one plain integer `timeout-minutes` below the
  owning job timeout. The documented worst case (65-minute compile + 24
  minutes of cache steps = 89 <= 90; 50-minute helper + 8 = 58 <= 60) is
  recomputed from the YAML, and the 300 s snapshot phase cap is asserted below
  the 8-minute materialize and package step timeouts. Removing or raising a
  timeout fails the tests.
- **Materialize command deadline (round 5)**: `MATERIALIZE_WALL_SECONDS = 420`
  is below the 8-minute materialize step timeout and is created once in
  `materialize_from_environment`. The same check reaches the fingerprint, the
  provision archive download, and extraction; each phase keeps its own cap.
  The six fail-soft cache checkouts have a 5-minute step timeout, while the
  strict `admit` and build checkouts have none. Removing the constant, raising
  it to 500, dropping any one check, or removing the checkout timeout fails the
  new tests.

## Residual risks and gaps

- **No live proof.** No AWS/STS/OIDC/S3 request, GitHub dispatch, runner
  scheduling, artifact upload/download, or hosted cache use was performed.
  The switch is now proven to reach each helper in an offline step-env
  reconstruction, but hosted `vars` expression evaluation, actual role
  assumption, S3 404/206/SSE behavior, Windows/macOS Python availability, and
  hosted job-gate behavior are **NOT_RUN**. The switches remain default off;
  enablement is an owner decision.
- **Cache poisoning is not solved.** Build-time dependency code can write
  arbitrary compiler objects into the local cache and therefore into the saved
  snapshot. Only protected-main release builds write, keys are per platform,
  and the prefix is rotatable; this is a bounded, documented risk.
- **Artifact read boundary.** Any repository reader can download the
  one-day snapshot artifacts. This is the approved transfer ruling; it is not
  equivalent to a decryption-key or credential boundary.
- **Snapshot TOCTOU.** `materialize` verifies the artifact digest/size and then
  extracts from the same path; a concurrent writer in the runner temp could
  race those two reads. The path is a private runner-temp artifact directory
  and candidate scripts have not run before the extraction, so the window is
  local and narrow, but it is not an atomic single-open guarantee.
- **Job timeout.** The trusted cache jobs have a 60-minute job timeout and the
  helper has a 50-minute total deadline composed with its per-phase caps;
  helper work therefore reaches the fixed fallback and exit 0 before the job
  timeout. After round 4, every cache artifact download/upload step has its own
  step timeout (4 or 8 minutes) and the documented worst case fits each job
  budget (build 89 <= 90, restore and save 58 <= 60). A runner stalled outside
  any bounded step or helper check can still hit the job timeout, which remains
  a hosted property. Checkout is fail-soft in the cache jobs; ordinary helper
  failures stay green.
- **Caller grant scope.** `id-token: write` is on the caller's step-free
  `qualify` job so the called trusted cache jobs can request OIDC. The called
  candidate build jobs declare only `contents: read` and the tests reject any
  OIDC/AWS variable in their job or step environment. Hosted permission
  intersection is modeled offline only; no hosted run was performed.
- **Actionlint compatibility.** Plain actionlint 1.7.12 rejects `queue: max`
  (an upstream limitation tracked by rhysd/actionlint#654). The local
  compatibility checker accepts only that exact diagnostic and refuses other
  actionlint output.
- **No IAM or bucket changes** were made; the existing role, bucket,
  `client-private/` grant, SSE-S3 default, and 7-day lifecycle remain the live
  authority. The implementation sends `x-amz-server-side-encryption: AES256`
  explicitly, matching the previous CLI behavior.
- **Job-ID spelling.** The plan's `cache_restore_<platform>` notation is
  realized as underscore job IDs (`cache_restore_linux_x64`) for GitHub
  expression and existing-parser compatibility; the platform literal itself is
  unchanged everywhere it crosses the helper, artifact, or key boundary.

## Commit

```text
70efa127335e53882bc2aeb213cb68d901cdbdc1 ci: implement isolated three-platform sccache snapshots
246ac221b917f47bb9835d5a6294befe28986df3 ci: extend trusted cache job timeouts
f45c39d1075c57fbc1272715b34a4df520c38222 test: cover swapped sccache snapshots
a9923c278cdf64b44cae331525d69836d5dd7eaf ci: pass cache switch into helper step environments
578f8be4e9374388fffd64432d2d6933faf07d10 ci: grant caller OIDC and bound the cache helper
8d571b5c356b01e6c79c35c87b1373cc771c32f9 ci: bound cache steps below their job budgets
45bbfca36d56f30fbae6d92da34cd28de67e3b6d ci: share one materialize deadline and bound cache checkouts
```

Combined diff from the task base `d2f1984a567ad78d211beb2a2c54e74f246db9be`:

```text
 .github/release-drafts/test_release_candidate_qualification.py |   10 +-
 .github/scripts/desktop_build_cache.py                         |  729 ++++--
 .github/scripts/test_desktop_build_cache.py                    | 2349 +++++++++++++++++---
 .github/scripts/test_desktop_build_native.py                   |   61 +-
 .github/scripts/test_desktop_release_caller.py                 |  214 +-
 .github/workflows/desktop-build.yml                            |  381 +++-
 .github/workflows/desktop-release.yml                          |   17 +-
 7 files changed, 3269 insertions(+), 492 deletions(-)
```

Round-2 fix-only diff (`f45c39d..a9923c2`):

```text
 .github/scripts/test_desktop_build_cache.py  | 380 +++++++++++++++++++++++++++
 .github/scripts/test_desktop_build_native.py |  10 +-
 .github/workflows/desktop-build.yml          |  18 ++
 3 files changed, 407 insertions(+), 1 deletion(-)
```

Round-3 fix-only diff (`a9923c2..578f8be`):

```text
 .github/scripts/desktop_build_cache.py         |  64 ++++++--
 .github/scripts/test_desktop_build_cache.py    | 168 ++++++++++++++++++++-
 .github/scripts/test_desktop_release_caller.py | 197 ++++++++++++++++++++++++-
 .github/workflows/desktop-build.yml            |  34 +++--
 .github/workflows/desktop-release.yml          |  17 ++-
 5 files changed, 437 insertions(+), 43 deletions(-)
```

Round-4 fix-only diff (`578f8be..8d571b5`):

```text
 .github/scripts/desktop_build_cache.py      |   6 +-
 .github/scripts/test_desktop_build_cache.py | 107 ++++++++++++++++++++++++++++
 .github/workflows/desktop-build.yml         |  18 +++++
 3 files changed, 130 insertions(+), 1 deletion(-)
```

Round-5 fix-only diff (`8d571b5..45bbfca`):

```text
 .github/scripts/desktop_build_cache.py      |  46 +++++++---
 .github/scripts/test_desktop_build_cache.py | 133 ++++++++++++++++++++++++++++
 .github/workflows/desktop-build.yml         |   1 +
 3 files changed, 167 insertions(+), 13 deletions(-)
```

No other tracked files changed. No remote branch, push, merge, dispatch,
release, packaging, cache enablement, AWS call, or artifact publication was
performed. The pre-existing untracked `.github/scripts/__pycache__/` remains
untouched.
