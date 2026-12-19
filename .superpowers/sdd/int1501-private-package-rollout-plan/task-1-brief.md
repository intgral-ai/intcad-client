### Task 1: Bind reusable Platform evidence to a release admission

**Files:** `.github/workflows/desktop-build.yml`, `.github/release-drafts/release_candidate_qualification.py`, `.github/release-drafts/platform_eligibility_artifact.py`, related qualification tests and `test_actual_platform_eligibility.py`.

- [ ] Add failing integration cases: the protected release admission binds `qualificationSha256`; two distinct applicable Client admissions accept one valid same-Engine record; a different context, lock, expired or replaced record fails. Offline fixtures are not the live reuse acceptance.
- [ ] Run `python3 -B -m unittest discover -s .github/release-drafts -p '*qualification*.py'` and `python3 -B -m unittest discover -s .github/release-drafts -p test_actual_platform_eligibility.py`; confirm the new assertions fail for the intended reason.
- [ ] Wire the existing by-ID readback and checkout/Engine resolution into a release-only job with narrowly scoped read authority. Ordinary private build admission remains independent. Use the owner-approved evidence channel for live pins; do not infer approval from the uploaded record or copy private logs to Git.
- [ ] Rerun tests and `actionlint`, review and commit. Demonstrate live reuse on two applicable Client admissions when available, without dispatching Platform solely for that proof.

