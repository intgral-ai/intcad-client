# Final-review fix wave — first-attempt producer and deferred test minors

Status: **PASS**. One scoped commit on branch `int1510/private-package-rollout`.

- Base: `86a67fee9061ce521a2f801237d9c875f8284ec8`
- Head: `aea474a940191276f9d4bc986f0349773e86492e`
- Commit: `ci: require first-attempt historical release producer`
- Host: Linux; focused/full release-draft suites on Python 3.14.7. Full script suite
  used the already-present pinned SDK at
  `/tmp/opencode/client-cache-remote-sdk.L6sxXK` (`botocore 1.43.79`, `jmespath 1.1.0`,
  `python-dateutil 2.9.0.post0`, `urllib3 2.7.0`, `six 1.17.0`).
- Working tree after commit: only the pre-existing untracked
  `.github/scripts/__pycache__/`, left untouched.

## Finding and fix

`verify_release_bytes.check_producer_snapshot` previously accepted any positive
historical `runAttempt`. It now requires exactly `1` and refuses with:

```text
historical producer run attempt must be the first attempt
```

The check is on the historical producer record itself, before the scheduler,
controller, receipt, byte or promotion checks. The later decision context is not
part of this decision. The existing success path remains a different decision run
(`9200/1`) using a first-attempt historical producer (`9101/1`).

Regression coverage:

- `test_second_attempt_producer_blocks_even_with_coherent_metadata` rebuilds the
  complete aggregate fixture at attempt 2: `expected.json`, `inventory.json`,
  upload receipts, REST artifact names, controller, admission binding, producer
  snapshot, scheduler outputs and promotion producer all agree on attempt 2.
  The aggregate exits `1`, writes **nothing** to stdout, and reports the
  first-attempt refusal.
- `test_old_first_attempt_producer_promotes_after_a_later_decision` keeps the
  successful old-producer/new-decision path with producer `9101/1`.
- `ProducerSnapshotTests.test_producer_must_be_the_first_attempt_without_a_promotion_context`
  checks the invariant directly with no decision context; attempts 2 and 3 are
  refused.

TDD RED was observed before the implementation:

```text
FAIL: test_second_attempt_producer_blocks_even_with_coherent_metadata
AssertionError: 0 != 1

FAIL: test_producer_snapshot_identity_and_age_block (identity='runAttempt')
AssertionError: 'historical producer run attempt must be the first attempt'
not found in 'Draft aggregation blocked: admit run_attempt mismatch'

FAIL: test_producer_must_be_the_first_attempt_without_a_promotion_context
(attempt=2, attempt=3)
AssertionError: Blocked not raised
```

## Deferred test-only minors

- `test_final_authority_timestamp_equality_is_expired` and
  `test_final_producer_timestamp_equality_is_expired` now truncate the injected
  clock base to an exact whole second. The final sample equals the formatted
  expiry exactly instead of being fractionally after it.
- `test_final_clock_is_sampled_once_after_promotion_read` records the pinned
  `promotion authorization` read and asserts the clock callback fires exactly
  once, after that read.
- The old "30-second total deadline" shorthand was clarified without transport
  logic changes. `release_admission.provider_fetch` now documents that 30 seconds
  bounds individual socket operations and rejects a late response only after the
  read returns; it is not an interruptible total wall-clock deadline, and the job
  timeout remains the outer bound. The test name now says
  `...refuses_a_late_response`; the prior task-1 report wording was corrected.

## Commands and evidence

Focused (all exit 0):

```sh
python3 -B -m unittest discover -s .github/release-drafts -p 'test_aggregate_release_draft.py'
# Ran 35 tests ... OK
python3 -B -m unittest discover -s .github/release-drafts -p 'test_verify_release_bytes.py'
# Ran 27 tests ... OK
python3 -B -m unittest discover -s .github/release-drafts -p 'test_release_admission_qualification.py'
# Ran 11 tests ... OK
```

Full (all exit 0):

```sh
python3 -B -m unittest discover -s .github/release-drafts -p 'test_*.py'
# Ran 268 tests ... OK (skipped=6)

PYTHONPATH=/tmp/opencode/client-cache-remote-sdk.L6sxXK \
  python3 -B -m unittest discover -s .github/scripts -p 'test_*.py'
# Ran 295 tests ... OK (skipped=3)

actionlint .github/workflows/*.yml .github/release-drafts/desktop-release.yml
# exit 0, no output

git diff --check
# exit 0
```

The default interpreter without the pinned SDK fails the cache-pilot session
module because `botocore` is absent; the same 1 failure and 4 errors reproduce at
base `86a67fe`. With the pinned SDK the complete script suite is green. Logs:
`/tmp/opencode/int1501-fix-aggregate.log`,
`/tmp/opencode/int1501-fix-verify.log`,
`/tmp/opencode/int1501-fix-admission.log`,
`/tmp/opencode/int1501-fix-full-release.log`,
`/tmp/opencode/int1501-fix-full-scripts.log`,
`/tmp/opencode/int1501-fix-actionlint.log`.

## Files changed

```text
.github/release-drafts/aggregate_release_draft.py
.github/release-drafts/release_admission.py
.github/release-drafts/test_aggregate_release_draft.py
.github/release-drafts/test_release_admission_qualification.py
.github/release-drafts/test_verify_release_bytes.py
.github/release-drafts/verify_release_bytes.py
```

## Scope boundaries

No approval, release activation, payment, live packaging, CAD, dispatch, network
write, push, merge, or Docs change. No delegation. The existing untracked
`.github/scripts/__pycache__/` was not touched. Tar consumer wiring remains a
tracked operational gap and is not part of this fix.
