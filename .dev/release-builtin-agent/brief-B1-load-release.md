# Brief B1: read and verify a waiting protected release run (implementation)

English in code, comments, commits. Commit locally only: no push, PR, merge, workflow dispatch, or delegation.
Read the root `AGENTS.md` of the worktree first and follow it.

## Workspace
Worktree `/home/hyjing/Code/intgral/intcad-client-rel-main`, branch `release/package-inputs` (= origin/main
`e74d5282`, the release control plane of intgral-ai/intcad-client). Baseline:
`python3 -B -m unittest discover -s .github/release-drafts -p 'test_*.py'` → 402 OK (17 skipped).

## Context
Design: `/home/hyjing/Code/intgral/.dev/release-builtin-agent/design-package-inputs.md` — read it whole; this
task is its "Ordered implementer tasks" item 1 and the "Read / inferred discovery" paragraph of "Run and
implementation". A new producer (later tasks) runs while a protected release run of
`.github/workflows/desktop-release.yml` waits at the `intcad-linux-tarball-approval` environment gate. It must
first load that run's inputs and prove they are the protected run's own, unexpired, exact artifacts.

## What to build
New module `.github/release-drafts/package_inputs.py` (stdlib only, same style and helpers as
`linux_tarball_workflow.py` — reuse its `_artifact_record`, `_download_artifact`, ZIP member readers, `_require`,
redirect handling and limits rather than duplicating them; import, do not copy) with:

- `@dataclass(frozen=True) class ReleaseInputs`: `run_id: int`, `run_attempt: int`, `workflow_sha: str`,
  `binding: dict`, `binding_sha256: str` (`sha256:` form, over the exact bytes the lanes hash — find how
  `linux_tarball_workflow`/`make_linux_tarball` compute `bindingSha256`), `admission: dict`,
  `linux_payload: Path` (downloaded ZIP), `linux_facts: dict` (exactly the `FACTS_FIELDS` of
  `make_linux_tarball.py`, reconstructed from the authenticated payload archive + upload receipt as the
  design describes, then accepted by the existing pure verifier in `linux_build_payload.py`),
  `native_payloads: dict[str, Path]` and `native_facts: dict[str, dict]` for `"msi"`/`"dmg"` (keys per
  `native_package_workflow.LANES`), each in the shape the native lane's validators expect.
- `load_release(run_id: int, reader: Reader, work: Path) -> ReleaseInputs` where `Reader` is the same
  GitHub API reader abstraction the existing modules use (find it; if there is none, define a minimal
  protocol with `get_json(path)` and `download(url, destination)` and an `urllib` implementation using the
  existing redirect handler). Checks: the run is `desktop-release.yml` on `refs/heads/main` of repository id
  1472230509, `run_attempt == 1`, actor id 61653609, head SHA = workflow SHA; jobs `release_admission`,
  `build`/`linux_build_payload`, `windows`, `macos` succeeded (look up their exact job names in
  `.github/workflows/desktop-build.yml`); each required artifact exists exactly once by exact name, is
  unexpired, belongs to this run and head SHA, and has the expected digest/members; binding and admission
  parse and agree with each other and with the run.

## Tests (write first)
`.github/release-drafts/test_package_inputs.py`, offline, with a fake reader and fixture ZIPs built in the
test (follow the fixture style of `test_linux_tarball_workflow.py` / `test_native_package_workflow.py`).
Cover: happy path; wrong workflow path; attempt 2; wrong actor; another run's artifact; expired artifact;
duplicate or missing artifact name; digest mismatch; extra/missing ZIP member; binding/admission
disagreement; Linux facts rejected by the existing verifier when a binary byte changes.

## Report
Commit SHA(s); public functions and their signatures; which existing helpers you reused; test counts
(new module and full release-drafts suite); every place you had to infer a contract (with file:line of what
you read). End with `Simpler alternatives:` if you saw one.
