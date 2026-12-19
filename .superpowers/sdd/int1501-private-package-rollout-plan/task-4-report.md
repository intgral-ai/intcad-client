# Task 4 report — Freeze/promotion gate for the exact-eight

Status: **PASS (code only)** for a new offline final-admission gate that runs
only after the existing exact-eight receipt, contract and byte checks pass.
A protected real candidate, real timings, retained artifact IDs/digests, Docs
updates and delivery remain **NOT_RUN / BLOCKED**: no owner authorization,
protected pin, real exact-eight candidate or package evidence exists.

The slice adds no signing or publication permission, performs no build,
signing, upload, registration, dispatch, network/AWS/GitHub write, GUI run,
CAD compile or Docs edit, and creates no new entrypoint. The dormant release
graph was not changed in the first round.

> Fix rounds 1/5 (commit `321bd8f48b0cd4c94a5ad4ee337e26db03a525ac`) and 2/5
> (commit `86a67fee9061ce521a2f801237d9c875f8284ec8`) appear at the end. They
> supersede the aggregate/authority interface below; round 1 updates the held
> graph command without registration, and round 2 adds final post-readback
> expiry evaluation. The live result is unchanged.

## Identity

- Repository: `intgral-ai/intcad-client` worktree
  `/home/hyjing/Code/intgral/intcad-client-int1510-rollout`
- Branch: `int1510/private-package-rollout`
- Base: `fd48a7bc8b53835eafdfd6d5db3471d6654ee978`
- Code/test commit: `47ecc07849812436285d307402b0646067ea8851`
  (`ci: gate exact-eight promotion on frozen authorization`)
- Working tree after the code/test commit: clean.
- Commit identity: `OpenCode <opencode@localhost>` (no persistent Git
  configuration change).

## What changed

Only the three Task 4 code files changed:

- `.github/release-drafts/verify_release_bytes.py`
- `.github/release-drafts/aggregate_release_draft.py`
- `.github/release-drafts/test_aggregate_release_draft.py`

The existing exact-eight coverage was reused, not rewritten:

- `client_release_contract.py` still owns the exact eight identities,
  canonical names, varied package/transport digests, full install/launch/upgrade
  evidence pairing and the no-supplemental rule. No AppImage `.zsync` support or
  supplemental disposition was added; the existing contract still denies it.
- `verify_release_bytes.verify_release` still measures the retained package and
  transport file sets, by-ID receipts, downloads and transport ZIP members.
- `check_release_draft` still rejects a missing/unqualified format job, wrong
  run/attempt, wrong binding digest and missing receipt or evidence digest.
- `release_controller.load_controller` still rejects a stale controller or
  wrong current context.

## Exact new interface

### Aggregate CLI

```sh
python3 -B .github/release-drafts/aggregate_release_draft.py \
  --stage <isolated read-only stage> \
  --controller <independent controller record> \
  --promotion <independent freeze/promotion authorization>
```

`--promotion` is now required. The authorization file must be outside the
offered stage and is loaded only after all existing exact-eight checks pass.

New environment requirements:

| Variable | Meaning |
| --- | --- |
| `RELEASE_PROMOTION_SHA256` | Independent SHA-256 pin of the exact authorization bytes. No default or stage fallback. |
| `RELEASE_SOURCE_REVISION` | Current frozen Client revision. |
| `RELEASE_SOURCE_TREE` | Current frozen Client tree. |
| `RELEASE_LOCK_SHA256` | Current frozen Desktop lock digest (`sha256:` form). |
| `RELEASE_ENGINE_REVISION` | Current frozen Engine commit. |
| `RELEASE_QUALIFICATION_SHA256` | Applicable verified Platform qualification digest (`sha256:` form). |

The five frozen values are expected from the protected admission evidence
channel, not from the offered stage. Missing or malformed values fail closed.

### Promotion authorization record

Exact fields, no extras:

```json
{
  "schemaVersion": 1,
  "kind": "intcad-client-release-promotion-authorization",
  "decidedAt": "2026-12-06T12:00:00Z",
  "expiresAt": "2026-12-07T12:00:00Z",
  "revoked": false,
  "producer": {
    "repositoryId": 1472230509,
    "runId": 0,
    "runAttempt": 1,
    "workflowSha": "<40 lowercase hex>"
  },
  "candidate": {
    "version": "<semver>",
    "sourceRef": "refs/heads/...",
    "sourceRevision": "<40 lowercase hex>",
    "sourceTree": "<40 lowercase hex>",
    "lockSha256": "sha256:<64 lowercase hex>",
    "engineRevision": "<40 lowercase hex>",
    "bindingSha256": "sha256:<64 lowercase hex>",
    "expectedSha256": "sha256:<64 lowercase hex>"
  },
  "approvals": {
    "qualificationSha256": "sha256:<64 lowercase hex>",
    "contractSha256": "sha256:<64 lowercase hex>"
  },
  "formats": {
    "windows_msi": {"evidenceSha256": "sha256:<64 lowercase hex>"},
    "macos_dmg": {"evidenceSha256": "sha256:<64 lowercase hex>"},
    "linux_deb": {"evidenceSha256": "sha256:<64 lowercase hex>"},
    "linux_rpm": {"evidenceSha256": "sha256:<64 lowercase hex>"},
    "linux_appimage": {"evidenceSha256": "sha256:<64 lowercase hex>"},
    "linux_tar": {"evidenceSha256": "sha256:<64 lowercase hex>"},
    "linux_arch": {"evidenceSha256": "sha256:<64 lowercase hex>"},
    "linux_flatpak": {"evidenceSha256": "sha256:<64 lowercase hex>"}
  }
}
```

`formats` must contain exactly the eight protected job names, and each
`evidenceSha256` must equal that job's protected `evidence_sha256` output. This
is the independently approved per-format tool/rights/staging/lifecycle dossier
digest; a missing row, extra row or changed digest blocks promotion, so seven
formats cannot roll forward. The digest is opaque to this gate; the underlying
tool/rights documents remain owner-controlled and are not inferred from the
stage.

### Binding and freshness checks

`verify_release_bytes.check_promotion` (called only by the aggregate after
exact-eight verification) refuses when:

- the authorization or its independent pin is missing, changed or malformed;
- the record is outside the accepted schema or misses any required field;
- the authorization is revoked, expired, future-dated, or has an invalid
  decision/expiry window;
- `producer` differs from the historical controller/admission/expected
  run, attempt, repository or workflow SHA;
- `candidate` names another source revision, tree, lock, version, Engine,
  binding digest or expectation digest, or does not match the current frozen
  `RELEASE_*` context;
- the qualification or contract approval digest differs from the admission
  binding and independent expectations;
- any per-format evidence digest differs from the protected job output;
- retained package or transport bytes are missing or changed (the existing
  byte verifier still runs first).

The producer run/attempt is a historical field. `decidedAt` is the separate
promotion decision time and is never substituted for the producer run; the
success output reports both distinctly. The gate returns no signing,
publication or release authorization; passing it reaches the existing external
approval boundary without rebuilding.

### Same-run limitation

The existing controller and aggregate model still require the current
`RELEASE_*` job context to equal the producer run context. This slice therefore
supports a final decision in the same protected release run (with a later
decision time), not a separate later promotion workflow. A later-run promotion
would need an independently supplied historical producer context and an
activation design change; it is not claimed or implemented here.

## Tests and evidence

### RED before implementation

`/tmp/opencode/task4-red.log`:
`python3 -B -m unittest test_aggregate_release_draft -v` ran 23 tests and
produced 75 subtest failures. Every aggregate invocation failed before the new
gate existed with `unrecognized arguments: --promotion`; the new authorization
input was absent. No production behavior was changed before this run.

### GREEN after implementation

- Host, focused: `python3 -B -m unittest test_aggregate_release_draft -v` —
  23 tests, **OK**.
- Network-disabled Jammy image `localhost/intcad-build-jammy:int1501`
  (Ubuntu 22.04.5, `podman run --network none`), full release-drafts discovery —
  253 tests, **OK** (no skips).
- Host, full release-drafts discovery —
  253 tests, **OK** (6 Jammy-only skips).
- `python3 -B -m unittest test_linux_fanout` from `.github/scripts` —
  7 tests, **OK**.
- `actionlint` 1.7.12 on `.github/workflows/*.yml` and the dormant
  `.github/release-drafts/desktop-release.yml` — exit 0.
- `python3 -B -m py_compile` on the three changed files and `git diff --check`
  — clean.

New/updated coverage pins:

- a valid exact eight reaches the promotion gate without rebuilding and the
  output says no signing, publication or release authorization;
- a missing/wrong pin, missing file or authorization inside the stage blocks;
- every required schema field, all eight formats and each format's protected
  evidence digest are required;
- another candidate source/tree/lock/Engine/version, binding digest,
  expectation digest, producer run/workflow or controller binding blocks;
- altered qualification/contract/format tool-rights evidence blocks;
- revoked, expired, future-dated or malformed authorization blocks;
- missing or changed frozen source/tree/lock/Engine/qualification context
  blocks;
- removing a retained package or transport still blocks before promotion.

Fixture timestamps and bytes are synthetic and no live timing is claimed.
The contract's existing exact-eight, install/launch/upgrade evidence, receipt,
stale-controller and arbitrary-stage-file coverage was deliberately not
duplicated.

## Live result and blockers

Task 4's protected real-candidate and Docs items remain open:

- **BLOCKED — no authorized real candidate.** No owner-pinned promotion
  authorization exists, and the Client control approval file and read-only
  Platform evidence credential are still absent. No protected release run was
  dispatched.
- **BLOCKED — no exact-eight package evidence.** No real MSI/DMG/Linux package
  set, retained artifact IDs/digests, per-format acceptance times, critical
  path, runner minutes, candidate/controller SHAs or freeze-to-delivery timing
  exists. These are **NOT_RUN**, not zero.
- **BLOCKED — dormant graph not activated.** The dormant aggregate still has
  a blank controller pin and does not pass `--promotion`, the promotion pin or
  the five frozen context outputs. Wiring those from a protected admission
  control channel is an activation task requiring owner approval; this slice
  intentionally did not register or dispatch it.
- **NOT_RUN — Docs.** `intcad-doc/docs/system/testing-and-validation.md` was not
  edited because there is no live evidence. The served Wiki revision was not
  read for this slice; there is no Docs commit to report.
- **Unresolved authority/design.**
  1. An owner must supply the independently pinned promotion authorization,
     including per-format tool/rights dossier digests, decision window and
     revocation state. Engineering cannot confer those rights.
  2. The protected frozen context and promotion pin need provisioned outputs
     and a control channel in the dormant graph before a real run.
  3. The gate checks the authorization's decision window and digest binding; it
     does not re-fetch the underlying Platform artifact or tool/rights records.
     The owner must set the authorization expiry no later than the applicable
     qualification/tool/rights evidence validity and must revoke it explicitly.
  4. A promotion decision made in a later workflow run needs a follow-up design
     that separates historical producer context from the current promotion
     context; the present interface assumes the same protected run.
  5. Docs timing can be recorded only after a real protected run supplies the
     missing package and delivery evidence.

No live timing is fabricated. No signing, publication, packaging, build,
artifact upload, merge, push, GitHub/AWS/network write, GUI/CAD compile or
subagent delegation was performed.

---

# Fix round 1/5 — historical producer, live decision authority, held graph

Status: **PASS (code only)** for the three findings. Fix base:
`47ecc07849812436285d307402b0646067ea8851`. Fix commit:
`321bd8f48b0cd4c94a5ad4ee337e26db03a525ac`
(`ci: separate historical promotion evidence from decision control`). Working
tree after the fix commit: clean. This section supersedes the earlier aggregate
interface; the earlier text remains as the first-round record.

## What was wrong

- The aggregate used the same `RELEASE_*` run identity for the historical
  scheduler, controller, admission binding, receipts and the final decision, so
  an already accepted prior run could not be promoted later without rebuilding.
- `RELEASE_NEEDS` was arbitrary caller environment rather than independently
  pinned historical scheduler bytes.
- The promotion authorization bound only the producer. A revoked flag was a
  historical assertion, with no live active-selection seam and no binding to
  the final decision context.
- Adding required argparse flags made the dormant aggregate step exit with an
  argparse error before its controlled held diagnostics.

## Exact fix interface

### Aggregate command

```sh
python3 -B .github/release-drafts/aggregate_release_draft.py \
  --stage <isolated read-only stage> \
  --producer <pinned historical producer snapshot> \
  --scheduler <historical scheduler bytes pinned by producer> \
  --controller <controller pinned by RELEASE_CONTROLLER_SHA256> \
  --authority <active promotion authority pinned by RELEASE_AUTHORITY_SHA256> \
  --promotion <authorization pinned by authority.activePromotionSha256>
```

All six paths must be outside the offered stage. `RELEASE_NEEDS` is no longer
read; a bogus value in that environment has no effect. `RELEASE_PROMOTION_SHA256`
is removed: the promotion pin now comes only from the current authority
selection.

### Historical producer snapshot

Pinned by `RELEASE_PRODUCER_SHA256`; exact fields, no extras:

```json
{
  "schemaVersion": 1,
  "kind": "intcad-client-release-producer",
  "repositoryId": 1472230509,
  "runId": 0,
  "runAttempt": 1,
  "workflowSha": "<40 lowercase hex>",
  "capturedAt": "2026-12-06T12:00:00Z",
  "expiresAt": "2026-12-07T12:00:00Z",
  "schedulerSha256": "sha256:<64 lowercase hex>"
}
```

The producer identity is used for the scheduler run/attempt check, controller
context, admission binding context and expected/receipt/download scope. The
scheduler bytes are read with `schedulerSha256`, not from the environment. The
snapshot has its own capture/expiry window; missing, changed, future-dated or
expired snapshots fail closed. There is no online current-availability lookup.

### Current promotion authority

Pinned by `RELEASE_AUTHORITY_SHA256`; exact fields, no extras:

```json
{
  "schemaVersion": 1,
  "kind": "intcad-client-release-promotion-authority",
  "refreshedAt": "2026-12-06T12:00:00Z",
  "expiresAt": "2026-12-06T13:00:00Z",
  "decision": {
    "repositoryId": 1472230509,
    "workflowRef": "intgral-ai/intcad-client/.github/workflows/desktop-release.yml@refs/heads/main",
    "workflowSha": "<40 lowercase hex>",
    "runId": 0,
    "runAttempt": 1
  },
  "activePromotionSha256": "sha256:<64 lowercase hex>"
}
```

The current protected final decision supplies `RELEASE_REPOSITORY_ID`,
`RELEASE_RUN_ID`, `RELEASE_RUN_ATTEMPT`, `RELEASE_WORKFLOW_SHA` and
`RELEASE_WORKFLOW_REF`. They must equal the authority decision exactly. The
authority window must be current. `activePromotionSha256` selects the exact
promotion file; a superseded or withdrawn selection refuses an old authorization
even when that authorization has not expired. An empty or malformed selection
is refused. The code cannot prove the authority record was freshly fetched; the
protected caller must attest that.

### Promotion authorization

Pinned by `authority.activePromotionSha256`. The earlier schema is retained and
gains a `decision` object with the same five fields as the authority decision:

- `producer` must equal the historical producer snapshot, controller, binding
  and expected run.
- `decision` must equal the authority and current decision context.
- `candidate`, `approvals` and all eight per-format `evidenceSha256` values are
  checked exactly as before against the verified exact-eight bytes and frozen
  Client/Engine/qualification context.
- `revoked`, `decidedAt` and `expiresAt` remain additional fail-closed fields.
  Revocation supersession is now also expressed by the live active selection.

## Held graph and regression

`.github/release-drafts/desktop-release.yml` remains dormant and unregistered.
Its aggregate command now names all six CLI paths, with
`RELEASE_PRODUCER_SHA256`, `RELEASE_CONTROLLER_SHA256` and
`RELEASE_AUTHORITY_SHA256` held blank and no `RELEASE_NEEDS` input. Held jobs
still use the deliberate `exit 78` diagnostic. A workflow-to-command regression
extracts and executes the held aggregate command with blank pins: it must reach
a controlled `Draft aggregation blocked:` refusal, never argparse's
`unrecognized arguments`. No workflow registration, secret, OIDC, permission,
network call or new entrypoint was added.

## RED / GREEN

RED before the fix (`/tmp/opencode/task4fix1-red.log`): the new tests were run
with the fix-base aggregate/workflow implementations. 46 focused tests produced
107 failures/errors; the aggregate rejected the new `--producer`, `--scheduler`
and `--authority` inputs as unrecognized, and the new historical/authority
expectations had no implementation.

GREEN after the fix:

- Focused host: `test_aggregate_release_draft` + `test_desktop_release_workflow`
  — 46 tests, **OK**.
- Host full release-drafts discovery — 262 tests, **OK** (6 Jammy-only skips).
- Network-disabled Jammy full release-drafts discovery — 262 tests, **OK**.
- `actionlint` 1.7.12 on `.github/workflows/*.yml` and the dormant release graph
  — exit 0.
- `python3 -B -m py_compile` on the changed Python files and `git diff --check`
  — clean.

New coverage includes: an old producer run promoting through a later decision
with a different workflow/run/attempt; arbitrary `RELEASE_NEEDS` ignored;
changed scheduler bytes/pin, producer identity, producer age/window, controller
pin/context, authority window, authority decision, superseded/withdrawn active
selection and promotion decision context all refused; missing retained package
or transport bytes still blocking; and the held workflow command reaching a
controlled refusal rather than argparse.

## Remaining operational dependencies

1. An owner must provision the historical producer snapshot and scheduler bytes
   with their independent pin, within a valid snapshot window.
2. The current protected decision must freshly read the authoritative control
   and supply its authority record and pin. It must attest: the control was
   refreshed immediately before use; `activePromotionSha256` is the current
   selection; superseded pins are not reused; and the authority window covers
   the decision. The code performs no online control or artifact lookup.
3. The promotion authorization must name the exact intended decision
   repository/workflow ref/workflow SHA/run/attempt and the historical producer,
   and must be selected by the current authority. The caller must not mint or
   replay a decision context after the fact.
4. Historical downloads metadata remains a producer-time observation. Current
   artifact availability/expiry must be established by the protected control
   refresh; this slice does not claim it.
5. No protected real candidate, exact-eight package, live timing, Docs update or
   delivery evidence exists. Those items remain **NOT_RUN / BLOCKED**; no live
   package is claimed. No signing, publication, build, push, merge, dispatch,
   network write, GUI, CAD compile, Docs edit or delegation was performed.

---

# Fix round 2/5 — final expiry after retained-byte readback

Status: **PASS (code only)** for the scoped expiry finding. Fix base:
`321bd8f48b0cd4c94a5ad4ee337e26db03a525ac`. Fix commit:
`86a67fee9061ce521a2f801237d9c875f8284ec8`
(`ci: recheck promotion expiry after byte readback`). Working tree after the fix
commit: clean.

## Finding addressed

The authority check ran before retained ZIP/package verification, and its
timestamp was never re-evaluated. If the authority expired during the byte
readback while the selected authorization remained valid, the aggregate could
still PASS. The producer snapshot window had the same early-evaluation shape.

## Fix

- `aggregate()` now accepts an injectable `clock` (default `utcnow`).
- Early fail-fast checks remain.
- After `verify_release` has read and measured all retained package/transport
  bytes, and after the promotion authorization file has been read, the
  aggregate samples exactly one `final_now`.
- That same instant is passed to final evaluations of:
  - the historical producer snapshot window,
  - the current promotion authority selection/window,
  - the selected promotion authorization window.
- The final authority selection must still equal the pin used to load the
  authorization. The final producer context must still equal the earlier
  context. A changed selection or snapshot is refused.
- No producer/authority/decision semantics changed. There is no online lookup,
  no registered entrypoint and no new authority source.

## RED / GREEN

RED before the fix (`/tmp/opencode/task4fix2-red.log`): the three new
deterministic tests were run against the fix-base code. All three errored with
`TypeError: aggregate() got an unexpected keyword argument 'clock'`; final
expiry evaluation did not exist.

New tests:

- a clock advances only after patched `verify_release` returns; authority
  expires during byte readback while the selected authorization is still valid
  => `Blocked: promotion authority has expired`;
- final authority timestamp exactly equal to `expiresAt` => rejected at the
  equality boundary;
- final producer-snapshot timestamp exactly equal to its independent
  `expiresAt` => rejected at the equality boundary.

GREEN after the fix:

- Focused host `test_aggregate_release_draft`: 33 tests, **OK**.
- Host full release-drafts discovery: 265 tests, **OK** (6 Jammy-only skips).
- Network-disabled Jammy full discovery: 265 tests, **OK**.
- `actionlint`, `py_compile`, `git diff --check`: clean.

## Remaining operational dependencies

Unchanged from fix round 1/5. The protected caller must still supply fresh
producer/authority control and attest freshness; no online control or artifact
availability lookup exists. Protected real candidate, live timings, exact-eight
package evidence and Docs remain **NOT_RUN / BLOCKED**. No live package, build,
signing, publication, network write, push, merge, dispatch, GUI, CAD compile,
Docs edit or delegation was performed.
