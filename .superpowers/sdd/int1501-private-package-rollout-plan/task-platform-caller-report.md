# Task: protected Client qualification entry (platform caller)

Status: **PASS for local code, static/behavioral graph checks, and offline
tests**. Hosted scheduler and permission behavior remain **NOT_RUN**.

- Repository: `intgral-ai/intcad-client`
- Worktree: `/home/hyjing/Code/intgral/intcad-client-int1510-rollout`
- Branch: `int1510/private-package-rollout`
- Original base: `f70d3a02ce3970e7e152e61d427158e0480dee9d`
- First local commit: `6f3361223d67a0ec03d7c278ba497d6e425ff96a`
- Fix-round commit: `d2f1984a567ad78d211beb2a2c54e74f246db9be`
  (`ci: queue protected builds without replacing pending runs`)
- Working tree: clean except the pre-existing untracked
  `.github/scripts/__pycache__/`, which was not touched or staged.
- No push, merge, dispatch, pin activation, remote write, cloud/AWS action,
  OIDC request, credential value, or delegation.

## Implemented scope

### Registered thin caller

`.github/workflows/desktop-release.yml` is the manual release root:

- `on: workflow_dispatch` only, with **zero dispatch inputs**.
- Exact protected context: `workflow_dispatch`, exact
  `desktop-release.yml@refs/heads/main` workflow ref, repository
  `intgral-ai/intcad-client`, repository ID `1472230509`, protected
  `refs/heads/main`, actor ID `61653609`, and `run_attempt == 1`.
- One same-revision local call:
  `uses: ./.github/workflows/desktop-build.yml`; no steps, no `runs-on`, no
  alternate dispatch or `with:` inputs.
- One explicit secret:
  `PLATFORM_EVIDENCE_TOKEN: ${{ secrets.PLATFORM_EVIDENCE_TOKEN }}`; no
  `secrets: inherit`.
- Read-only token only: `contents: read` plus job-level `actions: read` and
  `contents: read`. The actions read grant preserves the nested by-ID artifact
  verifier instead of downgrading it.
- No environment, OIDC, write permission, packaging, signing, or publishing.

### Shared build admission gate

`build`, `windows`, and `macos` each need
`[admit, release_admission]` and remain independent siblings. Their gate is now
defined once with the existing YAML anchor pattern:

```yaml
# build
if: &build_gate >-
  ...
# windows and macos
if: *build_gate
```

The shared gate:

- runs the ordinary direct path only when the direct build ref is present and
  the release-only admission job is skipped;
- runs from the release root only when admission succeeded, `approved` is
  `true`, run ID/attempt and caller workflow SHA match, and the admitted source
  revision equals the `admit` source commit;
- uses `!cancelled()` with explicit state checks, so a direct dispatch can run
  past the skipped release-only job without overriding cancellation, while
  missing/failed/skipped/unapproved/stale/rerun admissions fail closed;
- preserves three-way parallelism because no builder depends on another.

### Concurrency queue

The one shared protected-build concurrency group now has:

```yaml
queue: max
cancel-in-progress: false
```

Per the reviewer-cited GitHub documentation
(https://docs.github.com/en/actions/how-tos/write-workflows/choose-when-workflows-run/control-workflow-concurrency),
`queue: max` permits up to 100 pending runs. A manual release dispatch now
queues behind an already-pending ordinary build instead of replacing it, while
`cancel-in-progress: false` still serializes runner use to one running build.
The group expression itself was not split; ineligible runs still use their own
run-scoped group.

### Packaging hold

The existing default-off `package_linux_tarball` reusable-workflow input is
required by both `linux_tar_policy` and `linux_tar_input`. The registered
caller never passes it, so this caller cannot create a package even if the
checked-in policy or a repository variable were later enabled. The gate does
not use `vars.*`, and there is no direct dispatch input for it.

## Root vs job workflow context

- In the called workflow, `github.*` follows the caller. The release root is
  therefore visible as `github.workflow_ref == desktop-release.yml@main`, and
  the nested job receives the caller's inherited `workflow_dispatch` event.
- `desktop_build_policy.py` receives `CONTROL_JOB_CONTEXT: ${{ toJSON(job) }}`
  and requires the called file's `job.workflow_ref` to be
  `desktop-build.yml@main` with the same workflow SHA, while allowing only the
  direct build ref or the exact release caller ref.
- `release_admission.py` additionally requires the exact release caller ref,
  so ordinary direct dispatch cannot perform release admission.

## TDD and behavioral coverage

The fix-round tests were written first. At `6f33612` they failed for exactly
the intended missing behavior:

- `test_all_three_builder_gates_share_one_yaml_anchor` -> `None !=
  'build_gate'` (duplicated gates, no shared anchor);
- `test_concurrency_keeps_pending_runs_in_one_serialized_group` -> `queue:
  max` missing.

After the fix, the new suite evaluates the actual guard expressions instead of
only checking text tokens:

- root caller guard accepts the real `workflow_dispatch` context and rejects
  each single failing fact: event, workflow ref, repository, repository ID,
  ref, protected flag, actor, and attempt;
- nested `admit` and `release_admission` guards accept the same inherited
  `workflow_dispatch` event and release-root ref that the caller supplies, and
  reject each single failing fact;
- an accidental `&&` -> `||` mutation is evaluated for the root, nested, and
  shared builder gates; each mutation accepts the invalid single-fact context,
  proving the real-gate rejection tests would catch an accidental OR;
- direct-dispatch, approved-release, missing/failed/skipped/stale admission,
  rerun, source mismatch, cancellation, and no-reuse-of-direct-admission paths
  remain covered for all three builders;
- candidate SHA fixtures are now synthetic (`"c" * 40`), not a real Client
  candidate revision.

These are text-evaluation tests. They do **not** claim to enforce hosted
permissions, hosted event inheritance, or the hosted scheduler. The
concurrency test checks configuration only.

## Verification

- Host focused:
  `python3 -B -m unittest test_desktop_release_caller test_desktop_build_native test_desktop_build_policy`
  -> **51 tests OK**.
- Host focused release drafts:
  `test_desktop_release_workflow test_release_candidate_qualification test_linux_tarball_workflow`
  -> **65 tests OK (1 skipped)**.
- Offline Jammy focused (podman `localhost/intcad-build-jammy:int1501`,
  `--network none`) -> **51 tests OK**.
- Offline Jammy full release-drafts discovery -> **371 tests OK (7 skipped)**.
- Host full scripts suite with the pinned SDK and proxy bypass:
  `PYTHONPATH=$HOME/.local/state/int1452-client-rehearsal-exit-evidence.X0OFJGJU/sdk
  NO_PROXY=127.0.0.1 no_proxy=127.0.0.1 python3 -B -m unittest discover -s .github/scripts -p 'test_*.py'`
  -> **355 tests OK (3 skipped)**.
- `python3 -B -m py_compile` for the changed Python test files -> PASS.
- `git diff --check` -> PASS.
- Actionlint:
  - `actionlint .github/workflows/desktop-release.yml` -> **PASS**.
  - `actionlint .github/workflows/desktop-build.yml` -> **FAIL only on**
    `unexpected key "queue" for "concurrency" section. expected one of
    "cancel-in-progress", "group" [syntax-check]`.
    The pinned actionlint is **1.7.12** and predates the docs-supported
    `queue` key. No ignore directive or suppression was added, and no
    separate-group workaround was substituted.
  - A temporary copy of `desktop-build.yml` with **only** the single
    `queue: max` line removed passes actionlint, confirming no other lint
    issue and that the shared YAML anchor parses.

Full logs are local only under
`/tmp/opencode/int1510-platform-caller-fix-*.log`.

## Live behavior not verified

- No protected workflow was dispatched; the caller is not on `main`.
- Hosted evaluation of `queue: max`, caller-token inheritance, inherited
  `workflow_dispatch` context, and actual host permissions was **not
  exercised live**. The static/behavioral tests cover configuration and guard
  logic only.
- `platform_eligibility_approvals.json` remains empty; a real run would stop
  at release admission until an owner pin, repository secret, and authorized
  run exist.
- No tar/package, environment deployment, OIDC exchange, upload, or release
  was created.

## Files changed

- `.github/workflows/desktop-release.yml` (new thin caller)
- `.github/workflows/desktop-build.yml` (queue, shared anchor, default-off tar
  input/gates, three builder gates)
- `.github/scripts/test_desktop_release_caller.py` (behavioral graph tests)
- `.github/scripts/test_desktop_build_native.py` (shared-gate and
  workflow_call contract)
- `.github/release-drafts/test_desktop_release_workflow.py` (thin registered
  caller coexists with dormant draft)
- `.github/release-drafts/test_release_candidate_qualification.py` (updated
  shared-gate expectations)

The pre-existing untracked pycache was left untouched.
