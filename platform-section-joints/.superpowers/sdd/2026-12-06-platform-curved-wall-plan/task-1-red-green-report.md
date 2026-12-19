# Task 1 — Cylindrical inner-loop refusal (private)

**RED → GREEN for the refusal only.** The existing hole control failed on the baseline because the command returned `Ok` for the selected cylindrical wall with a pocket opening. With the guard, the same unchanged test passed: the command refused and exact target volume was unchanged. The original unperforated-wall test still failed for the known volume discrepancy. Task 1's trim certification remains open.

## Implementation

In `crates/doc/src/eval.rs`, the untapered extrusion branch keeps the already-resolved `(body, face)` and reads that face's B-rep carrier and actual loops. For a straight, one-sided, non-thin Cut ending at that face, an exact cylindrical carrier on a closed, non-mesh, non-sheet-metal target with more than one loop returns `DocError::Invalid` before legacy curved trimming. The error offers a different face or a fixed cut distance. The explicit gates exclude Through All, authored Symmetric/Two Sides, and a To offset (which would not end at the face). A From pick or start offset still defines the start of a straight one-sided cut. No changes to selection, naming, format, schema, kernel, or dependencies. The single-loop case still reaches the existing path; no trim certificate is claimed.

## Exact checks

Worktree `/home/hyjing/Code/intgral/platform-section-joints`, detached at `c8e43bb6456660199f7604bf14c17dba07eb12af`. Linux x86_64, Rust/Cargo 1.99.1, committed lock, exclusive target `/home/hyjing/.cache/intcad-platform-ci/workspace-d9d4070.YQQCO6`.

```sh
cargo test --locked --offline --profile ci --target x86_64-unknown-linux-gnu -j 4 -p solidcraft-engine --lib -- --exact extent_tests::cut_to_a_cylindrical_wall_refuses_a_section_crossing_its_hole --nocapture
```

- `task-1-hole-green.log`: exit 0, one test passed, 3572 filtered.
- `task-1-original-red-after-guard.log`: ran the same binary directly with `--exact extent_tests::cut_to_the_far_side_of_a_curved_wall --nocapture` (no rebuild). Exit 101, one test failed with `removed 0, a 20 mm cut 48.20229278227089`. The failure is at the original first volume assertion, not command refusal.
- `git diff --check`, a scoped formatting comparison, and byte comparison of the Engine diff against `task-1-red.diff` passed. No tests changed in this slice. No broad suite, qualification, or independent review run; no commit or push.

`task-1-hole-guard.diff` contains only production implementation; `task-1-red-green.diff` contains the combined worktree diff. The only tracked modifications are `crates/doc/src/eval.rs` and the pre-existing Task 1 addition in `crates/engine/src/extent_tests.rs`. The target is retained.

Read-only Docs context: source `3eebfde3f5a97bfb67eb681359e4502affd5c09d`, `docs/index.md`, the Fast/Spec-driven path sections of `docs/system/repository-workflow.md`, “Extrusion and references” in `docs/system/parametric-modeling.md`, and the supersession notice in `docs/proposals/documentation-wiki-v1-design.md`. No Docs PR or hosted revision was consulted; no maintained Docs changes or Wiki compliance claims.

## Scoped re-review: round 1

The authored-flag exclusions above describe the initial guard, not the final code. The untapered To evaluator already uses a signed one-sided reach for a resolved To without `distance2`, regardless of raw `direction` or `through_all`. The guard now follows that effective extent. It reuses the offset returned by the existing To distance calculation and treats an evaluated `0.0` as no offset. Nonzero offsets, `distance2`, tapered/thin extrusions, and other out-of-scope cases retain their prior route. The error identifies unsupported **multiple trim loops**, without inferring perforation.

The existing hole test runs the plain command and four syntactic variants from separate sessions built from the same fixture document. It checks a feature error mentioning `trim loops` and exact unchanged mass properties, without matching the full message.

| Public command input | Before fix | After fix |
|---|---|---|
| Plain To | Trim-loop refusal, unchanged volume | Same |
| `direction: "symmetric"` | Incorrect `Ok` | Trim-loop refusal, unchanged volume |
| `through_all: true` | Incorrect `Ok` | Trim-loop refusal, unchanged volume |
| `to_offset: 0` | Incorrect `Ok` | Trim-loop refusal, unchanged volume |
| `to_offset: "2 mm - 2 mm"` | Incorrect `Ok` | Trim-loop refusal, unchanged volume |

All four inputs were accepted by the public command before the fix, with unchanged volume `4771.183779573703 mm³`; no API-level substitute was needed. The exact locked/offline Rust 1.99.1 command above ran in the same worktree and target:

- `task-1-review-r1-red.log`: exit 101, one test ran and failed on the four accepted variants. The earlier test compile diagnostic (`task-1-review-r1-compile-diagnostic.log`, `Arc<Document>` versus `Document` when creating isolated sessions) is not RED evidence.
- `task-1-review-r1-green.log`: exit 0, one test passed, all five cases confirmed, 3572 filtered.
- `task-1-review-r1-fix.diff`: scoped diff versus the previous checkpoint; `task-1-review-r1-final-worktree.diff`: final diff versus HEAD. The worktree still contains only `eval.rs` and `extent_tests.rs` changes. `git diff --check` passed and the original positive test is byte-for-byte unchanged. It was not rerun this round; no other test, independent review, commit, or push.
