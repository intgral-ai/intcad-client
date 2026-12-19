# Task: standalone protected Platform admission PR preparation

Status: **PASS for local source, behavioral tests, offline suites, and the
repeatable lint compatibility check**. Hosted scheduler, live admission, and
protected-caller behavior remain **NOT_RUN**.

- Repository: `intgral-ai/intcad-client`
- Worktree: `/home/hyjing/Code/intgral/intcad-client-int1510-rollout`
- Branch: `int1510/protected-platform-reuse`
- Base: protected `origin/main` `ecdbaa97a5c0139a52c7a02d6b27fc9768c513f6`
- Admission commit: `e32b1e629241a97df4421effa10f10ac52e2ee93`
  (`ci: admit reused Platform evidence for protected builds`)
- Fix-round commit: `0924e0b2861e83d3b14bf539e9e528e50b8602f2`
  (`test: require ShellCheck and pin shared queue behavior`)
- Working tree: clean except the pre-existing untracked
  `.github/scripts/__pycache__/client_cache_pilot_policy.cpython-314.pyc`,
  which was neither staged nor removed.
- Original rollout branch `int1510/private-package-rollout` remains at
  `d2f1984a567ad78d211beb2a2c54e74f246db9be`; it was not moved or deleted.
- No push, remote write, dispatch, merge, workflow activation, pin activation,
  cloud/AWS call, OIDC request, credential value, package operation, release
  upload, or delegation.

## Scope

The branch adds only the Platform admission readback and the existing three
compile lanes:

- `.github/release-drafts/release_admission.py`: default-closed owner approval
  loader, exact protected `desktop-release.yml@main` caller check, bounded
  provider transport with approved redirect hosts, raw manifest/lock Engine
  resolution, admission record, and private `binding.json` / `admission.json`
  output.
- `.github/release-drafts/release_candidate_qualification.py` and
  `release_qualification_readback.py`: one verified Platform record bound to
  distinct applicable Client admissions, with final snapshots re-read after
  the slow log/ZIP reads and the clock sampled after those snapshots.
- `.github/release-drafts/platform_eligibility_approvals.json`: active control
  file, byte-identical to the reviewed empty file. `approvals` is `[]`.
- `.github/workflows/desktop-release.yml`: manual-only, zero-input same-revision
  caller. Exact protected predicates, one local `desktop-build.yml` call, one
  explicit `PLATFORM_EVIDENCE_TOKEN` secret, `contents: read` only. No
  `actions: read` because this slice has no by-ID artifact download; no
  environment, OIDC, write permission, package lane, or secret inheritance.
- `.github/workflows/desktop-build.yml`: adds the release-only
  `release_admission` job, one shared `build_gate` anchor for all three builder
  siblings, and `queue: max` with `cancel-in-progress: false`. The ordinary
  direct `desktop-build.yml` dispatch still runs all three compile lanes
  without release admission. The existing `admit` job, evidence upload, and
  authenticated producer upload receipt are unchanged.
- `.github/scripts/check-protected-caller-lint.py`: repeatable local check, not
  CI policy. It requires a working ShellCheck, resolves it through
  `SHELLCHECK` or PATH, passes that exact path to actionlint with
  `-shellcheck`, verifies the exact queue preset, runs the 22 caller guard and
  queue-behavior tests, and accepts only the single known actionlint `1.7.12`
  `concurrency.queue` syntax diagnostic. It fails closed on queue-policy
  changes, missing workflows, a missing or non-working ShellCheck, a missing
  `actionlint`, unexpected stderr, any other diagnostic, or a different
  actionlint version. No global suppression, empty `-shellcheck`, or silent
  skip exists.

Deliberately absent: Linux payload verification, tar policy/input/producer,
DEB/RPM/AppImage/Flatpak/MSI/DMG lanes, package inputs, draft promotion changes,
cache changes and their ancestry, OIDC/AWS, signing, and release-byte upload.

## Ancestry and file allowlist

`git merge-base HEAD ecdbaa97a5c0139a52c7a02d6b27fc9768c513f6` is
`ecdbaa97a5c0139a52c7a02d6b27fc9768c513f6`; `git rev-list --count
ecdbaa97..HEAD` is `2` (`e32b1e6` admission slice, `0924e0b` scoped test
hardening). The branch starts at protected main and contains no cache, tar,
payload, promotion, or launcher commit ancestry. The fix round changed only
the three test/check files below; workflow behavior is unchanged.

| File | Status | Source |
|---|---|---|
| `.github/release-drafts/platform_eligibility_approvals.json` | added | exact `1fe985d` empty control file |
| `.github/release-drafts/release_admission.py` | added | exact `d2f1984`, including `5500a76`, `555a151`, `aea474a` refinements |
| `.github/release-drafts/release_candidate_qualification.py` | modified | exact `5500a76` |
| `.github/release-drafts/release_qualification_readback.py` | modified | exact `5500a76` |
| `.github/release-drafts/test_actual_platform_eligibility.py` | modified | exact `d2f1984` / `5500a76` |
| `.github/release-drafts/test_release_admission_qualification.py` | added | exact `d2f1984` |
| `.github/release-drafts/test_release_candidate_qualification.py` | modified | exact `d2f1984` |
| `.github/release-drafts/test_release_qualification_readback.py` | modified | exact `d2f1984` / `5500a76` |
| `.github/release-drafts/test_desktop_release_workflow.py` | modified | `ecdbaa97` plus the reviewed `6f33612` thin-caller expectation only |
| `.github/workflows/desktop-release.yml` | added | `6f33612`, with unused `actions: read` and its payload-read comment removed |
| `.github/workflows/desktop-build.yml` | modified | `ecdbaa97` plus `5500a76` admission job and `6f33612`/`d2f1984` shared gate and queue; no package input |
| `.github/scripts/test_desktop_release_caller.py` | added | `d2f1984`, with the tar-package test replaced by a no-packaging-path regression and caller permissions reduced to the slice |
| `.github/scripts/test_desktop_build_native.py` | modified | `ecdbaa97` plus shared-gate/release-admission expectations; package lanes and inputs explicitly asserted absent |
| `.github/scripts/check-protected-caller-lint.py` | added | validated temporary check, adapted to repository-root paths, explicit fail-closed errors, and a required resolved ShellCheck passed to actionlint |
| `.github/scripts/test_check_protected_caller_lint.py` | added | fail-closed regression suite for the check, including missing/non-working ShellCheck and explicit path passing |

No file from `6f33612`, `d2f1984`, or the rollout ancestry other than the
allowlist above was copied. The later Linux payload job, tar policy/jobs,
aggregate/promotion changes, cache commits, and launcher files are not present.

## TDD and regression coverage

- The copied hook tests evaluate the actual caller, `admit`, `release_admission`,
  and shared `build_gate` expressions. They cover direct-dispatch ordinary
  builds, approved release reuse, missing/failed/skipped/unapproved/stale
  admission, different run/attempt/workflow/source, failed base admission,
  cancellation, rerun, and accidental `&&` -> `||` mutations.
- New assertions check the actual sibling dependencies
  (`needs: [admit, release_admission]`), the one shared YAML anchor, the exact
  protected predicates, one explicit read-only secret, and no packaging path
  or package input.
- The queue behavior test evaluates the actual `concurrency.group` expression:
  the direct build root and release caller root both resolve to the one shared
  `int1501-protected-desktop-build` group, while each individually ineligible
  fact resolves to `int1501-ineligible-<run_id>-<run_attempt>`. A second test
  mutates the expression into split direct/release groups without changing the
  literal count; the behavioral assertions catch it while a literal-count-only
  check still passes on the mutation.
- The lint suite covers acceptance of the exact known diagnostic and refusal of
  queue-policy mutations, missing files, missing actionlint, unexpected stderr,
  other diagnostics, empty/mismatched versions, and non-diagnostic failures.
  It also covers missing ShellCheck, non-executable/non-working ShellCheck,
  missing version output, an environment override, and asserts actionlint is
  called with `-shellcheck <resolved path>` rather than an empty/disabling
  value.
- The admission file is checked to remain empty; historical Platform IDs are
  asserted absent as active pins.

## Verification

All commands ran in the worktree above.

| Check | Result |
|---|---|
| Host focused scripts: `python3 -B -m unittest test_check_protected_caller_lint test_desktop_release_caller test_desktop_build_native test_desktop_build_policy` from `.github/scripts` | **PASS**, 61 tests OK |
| Host full scripts with pinned SDK: `PYTHONPATH=$HOME/.local/state/int1452-client-rehearsal-exit-evidence.X0OFJGJU/sdk NO_PROXY=127.0.0.1 no_proxy=127.0.0.1 python3 -B -m unittest discover -s .github/scripts -p 'test_*.py'` | **PASS**, 313 tests OK (3 skipped) |
| Host full release drafts: `python3 -B -m unittest discover -s .github/release-drafts -p 'test_*.py'` | **PASS**, 214 tests OK (4 skipped) |
| Network-disabled Jammy release drafts: `podman run --rm --network none -v "$PWD":/work:ro -w /work/.github/release-drafts localhost/intcad-build-jammy:int1501 python3 -B -m unittest discover -s . -p 'test_*.py'` | **PASS**, 214 tests OK (no skips) |
| Network-disabled Jammy focused scripts: same image, `.github/scripts`, four focused modules | **PASS**, 61 tests OK |
| Check with working ShellCheck: `SHELLCHECK=/nix/store/nv1wxm4s57407583l8c7p7gasi81cdp1-shellcheck-0.11.0-bin/bin/shellcheck python3 -B .github/scripts/check-protected-caller-lint.py` | **PASS**, exit 0; 22 caller/queue tests OK; only the exact actionlint 1.7.12 queue diagnostic accepted; actionlint received `-shellcheck` with that path |
| Check without ShellCheck: `env -u SHELLCHECK python3 -B .github/scripts/check-protected-caller-lint.py` | **FAIL as required**, exit 1, `ShellCheck is required but was not found` |
| Check with a non-working ShellCheck: `SHELLCHECK=/tmp/opencode/fake-shellcheck-nonworking ...` | **FAIL as required**, exit 1, `ShellCheck is not working` |
| `actionlint .github/workflows/desktop-release.yml` | **PASS**, exit 0 |
| `actionlint .github/workflows/desktop-build.yml` | **FAIL as expected**, exit 1, only `concurrency.queue` syntax-check at line 42 |
| `actionlint` on every other workflow plus the dormant release draft | **PASS**, exit 0 |
| `python3 -B -m py_compile` on changed Python files | **PASS** |
| `git diff --check` / `git diff HEAD --check` | **PASS** |

The trusted ShellCheck used for the host check is
`/nix/store/nv1wxm4s57407583l8c7p7gasi81cdp1-shellcheck-0.11.0-bin/bin/shellcheck`
(version `0.11.0`, SHA-256
`93bb1ad09c74fa7ba0dafda29427eaa4b9acaed52d81285d3ddad0edd7af872d`,
deriver `hd814hx2a7jvcfyw5bx1i0nvd5ls9dbb-shellcheck-0.11.0.drv`).
ShellCheck is not on the host PATH and the pinned Jammy image does not contain
it; no package or system configuration was installed or changed. The Jammy
release-drafts and focused scripts suites do not invoke the host check script,
and their ShellCheck tests use an isolated fake executable.

Full local logs are under `/tmp/opencode/int1510-pr-*.log`.

## Live behavior not verified

- The caller is not registered on `main`; no protected workflow was dispatched.
- Hosted evaluation of `queue: max`, caller secret inheritance, inherited
  `workflow_dispatch` context, and host permissions was **NOT_RUN**.
- `platform_eligibility_approvals.json` remains empty, so a real run would stop
  before provider readback until an owner pin, the repository secret, and an
  authorized protected run exist.
- actionlint 1.7.12 still rejects the documented `concurrency.queue` key in
  plain form. The checked-in check accepts exactly that one diagnostic for
  review purposes; it does not suppress or reinterpret it for CI.
- The repeatable check now hard-requires working ShellCheck. This host has no
  ShellCheck on PATH, so verification used the trusted Nix store binary above;
  the pinned Jammy image lacks ShellCheck and was not modified. A reviewer
  must supply a working ShellCheck via `SHELLCHECK` or PATH; the check fails
  rather than skipping the integration.
- No package, tar, payload, environment deployment, OIDC exchange, AWS call,
  signature, or release artifact was created.
