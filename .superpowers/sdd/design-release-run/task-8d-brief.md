### Task 8d: Remove the approval environment and the waiting-run path

Base: `ec8549c80644528b288520347433e36b9506b48f` (8c.2, reviewed PASS). After this task, every package consumer reads same-run pins and nothing in the release graph waits on an environment. Packaging stays disabled (`enabled: false`); enabling it is a separate owner decision after T10–T12.

Current references at ec8549c8 (non-test):
- `desktop-build.yml` `release_readiness` @3324: `environment: intcad-linux-tarball-approval`, `ACCEPTANCE_PIN_NAME: INTCAD_RELEASE_ACCEPTANCE_PIN`, `secrets[env.ACCEPTANCE_PIN_NAME]`, runs `active_release_aggregate.py`.
- `active_release_aggregate.py`: `check_product_records` (72) and the acceptance-pin download (122–138).
- `package_inputs.py`: module docstring (4, 61), `GATE_ENVIRONMENT` (124), `load_release` (355) with `_require_gate` (390, 912), `_pending_environments` (880), `PENDING_ROUTE`.
- Docstrings that name `load_release`: `agent_inputs.py:26`, `package_assemble.py:3`.
- `release_workflow_rules.py` already encodes the `release-signing` job allowlist (37–38, 406).

Required:
1. Delete `release_readiness` from `desktop-build.yml` (T10 adds `release_stage`). Delete `check_product_records`, the acceptance download and every acceptance-pin name. If `active_release_aggregate.py` has no remaining caller, delete it and its tests; otherwise keep only what a caller still needs and say why.
2. Delete `load_release`, `_require_gate`, `_pending_environments`, `GATE_ENVIRONMENT`, `PENDING_ROUTE` and the `pending_deployments` route from `package_inputs.py` and the readers' route allowlists. Audit every user of `ReleaseInputs` and the waiting-run fixtures: keep `ReleaseInputs` and the old assembly entry points only if a remaining caller in the repository (not a local rehearsal script outside it) still needs them; otherwise remove them and the now-dead branches in `package_assemble*.py` (the `context.legacy` paths) so only the same-run path remains. Report what you kept and why.
3. Carried P3s from the 8c.2 review:
   - `native_package_workflow.py:304–310,373,410–415,571`: take the read token out of the process environment before any subprocess (tool-lock check, Git object export) and hand it only to the `Reader`, as `package_inputs_workflow.py:1351–1353` does.
   - `native_package_workflow.py:457–460,493–495,518–546`: remove the DMG fallback to the old flat `approval.zip`, admission and payload layout; a missing new-layout file is refused. Migrate the old tests.
4. Guard tests: no job in `desktop-build.yml` or `desktop-release.yml` declares `environment`; no workflow mentions `intcad-linux-tarball-approval`, `*_ENVIRONMENT_PIN` or `INTCAD_RELEASE_ACCEPTANCE_PIN`; `release-signing` is referenced only by the pairs `release_workflow_rules.py` allows (extend that rule instead of adding a parallel one; `release-publish.yml` does not exist yet, keep it in the allowlist as designed). No secret is read by any job in `desktop-build.yml`.
5. Update the design-referenced docstrings and comments that describe the approval gate or the waiting run. Do not change GitHub settings; the owner deletes the environment and its secrets after merge (§10 owner action 5).

Test first. Run both full suites (the Jammy read-only offline container, and the hash-locked SDK with RUSTC_WRAPPER/SCCACHE_* cleared), protected caller lint with `SHELLCHECK=/nix/store/bspf6ka6ck7dlfy00vgpgdkr81sbmi2m-shellcheck-0.11.0-bin/bin/shellcheck` and `git diff --check`. Report test-count changes from deleted tests explicitly. Local named commits only (deletions and the guard may be separate commits). No delegation, push, PR, cloud run, secret access, enabling packaging or release. Report in `task-8d-report.md` (Chinese): what was removed, what was kept and why, red and green commands and results, limits and commits.
