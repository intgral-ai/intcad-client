# CCI candidate-admission preflight (private, read-only)

## 0. Identities and governing ledger lines

- Private tree: `/home/hyjing/.cache/intcad-platform-ci/platform31-cci-red.x3rwzt/native`; base `b8847093a112c576a5da026969be3a409e37cc39`; current tracked diff `ff2ce60b17d7e14ea68ede070fccfb90db055fae5eeb3d216085626f114e53f2`; untracked `/…/blend/fillet_section/cci_separation.rs` module `fbe62b3cbaa6c176fd2d462ad46e89451346aa9f368920acb7b989ab9feb0b48`. Current `p9.rs` hash `8dac92da…`.
- Ledger: `/home/hyjing/Code/intgral/platform-014-wire/.superpowers/sdd/platform31-ssi-terminal-trim-implementation-plan/progress.md:56–83`; seam ruling `:70`; provenance/stage `:63,:66,:69`; pair-1 certificate `:62`; prepass `:60`; helper `:67`; pcurve excursion `:91`; owner capture `:96`.
- Contract: `…/cci-linked-staging-approved.md:11` (true endpoints/crossings/tangencies/nearby roots preserved; missing provenance unresolved; needed unresolved relation exits existing failure path; no candidate-index/fixture/short-edge/isolated-leaf heuristic); `:18` (complete provenance, not one local leaf); `:23` seam; `:43` Platform boundary already drops the working copy on `Err`, so native-internal staging is not needed for this regression.

---

## 1. The admission predicate at `p9.rs::intersect_edges_mut`

Seam today: `…/intersect/curve_class/p9.rs:315–346`. It creates `SortedLineage` at `:316`, calls `edge_solutions` at `:322`, then **drops the lineage at `:336` before `insert_solutions_mut` at `:340`**. Admission must retain the row-aligned lineage through the decision.

### General predicate

For a linked native 3D pair `(C_s, C_t)` and a surviving solution row `i`, define the row’s ordered leaf set `L_i` from its `SolutionLineage`:

> A row `i` is **certified non-topological** (drop from topology insertion, record as private contact evidence) iff:
> 1. it came through the linked native 3D-pair path (`track_linked_cci && native_pair`, not `SharedCurve`/`NonNativePair`/untracked);
> 2. its provenance is **leaf-complete for separation**: every `SolutionOrigin` carries `bounds = Some([I_s, I_t])` ordered to the final `[C_s, C_t]` operands, no reset/`UntrackedSeed`/`SharedCurve`/`NonNativePair` marker is present, and every `SolutionLineage.spans` rectangle is contained in the union of those `bounds`;
> 3. for **every distinct rectangle** in `L_i`, `prove_evaluated_pair_separation(k, [C_s, C_t], &[R])` returns `PairSeparation::EvaluatedDisjoint`. An `Err` (cancellation) propagates; any `Unknown` keeps the row.

The optional strengthening “tolerance-connected to an admitted true endpoint/vertex contact on both curves” is **not currently implementable from the retained evidence** and should not be a necessary conjunct: the retained lineage has pair-1 and pair-3 origins but **no pair-2 origin**, so the ordered leaf chain is not provably contiguous; the reviewed exact-real certificate gives only a lower separation bound (`>3.22e-6`), not tolerance-band connectivity. The root-free leaf proof alone is sufficient to know the candidate is not a topological cut. If the connection clause is required by the user, it needs a separately certified adjacency/upper-tolerance-band fact.

`P` stays a `Vertex` because its row’s leaf set contains pair 3, whose rectangle contains the true shared endpoint. The helper returns `Unknown` there (common evaluated point; also unsupported cubic domain end), so P is not dropped; the unchanged `edge_end_vertex_snap` (`…/intersect/curve_class/p5.rs:1676–1760`) inserts the Vertex.

### Forbidden heuristics: how each is avoided

| Forbidden | Avoidance in the predicate |
|---|---|
| candidate index | iterate every row; no `i == 0`/first/last. The causal suppression used “index zero” (`platform31-cci-causal.D1WRbB/READBACK.md`), which is **not** production-admissible. |
| short-edge | no edge length, parameter width, or interval-width threshold; only ordered provenance rectangles. |
| fixture | production reads live `working`/`edge.curve`; fixtures are tests only. The archived pair-1 certificate is evidence that the live helper can reproduce, not the production input. |
| result-order | all rows independently checked; removed set invariant under row permutation; helper is symmetric. |
| local no-root box | require **all** leaf rectangles and coverage of all `spans`; one proven local box is insufficient. |
| nonzero-residual | never read `solution_value`; Q’s `4.8114000405527715e-6` is not a filter. A zero-residual row in a certified root-free leaf would also be non-topological. |
| tolerance change | no CCI/Boolean/format/tolerance change; existing `xsect_tolerance` is used only for the optional connection check. |

### Positive controls

| Control | Result under predicate | Evidence |
|---|---|---|
| true shared endpoint P | pair 3 contains shared endpoint → helper `Unknown` → kept; Vertex via existing snap | `cci_separation.rs` test `paired_helper_keeps_crossings_tangencies_and_shared_boundaries_unknown`; causal trace `classification p9-before-insertion` Vertex at t=0.13329 (`platform31-cci-causal.D1WRbB/evidence/test.log:1209–1221`). |
| transversal crossing | helper `Unknown` | same test (`crossing_cubics`) |
| tangency | helper `Unknown` | same test (`tangent_cubics`) |
| two independent near roots | root rectangles `Unknown`; root-free neighbour `EvaluatedDisjoint` | `paired_helper_keeps_two_close_roots_and_proves_a_root_free_neighbor` |
| operand reversal | helper symmetric; provenance `swap_operands` keeps ordered pairs; seam test to add | `paired_helper_is_symmetric_under_operand_and_interval_reversal`; `SolutionOrigin::swap_operands` in `global_solver.rs` |
| cancellation | helper `Err`; seam propagates before insertion | `paired_helper_propagates_cancellation_as_err`; `prove_evaluated_pair_separation` polls `k.check_cancelled` |

---

## 2. Q at 0.01×: leaves, origins, certificates

Source of the tables: `platform31-cci-prepass-review.WqsrjY/evidence/RESULT.amended.md` (three captured prepass pairs, 12 replay hits in four equal groups) and `platform31-cci-ancestry-review-reseal.A2nFQT/evidence/RESULT.amended.md` (origins and counts).

| Pair | Ordered leaf (Q = source, P = target) | Leaf attempts / unique keys | Retained origins | Certificate |
|---|---|---|---|---|
| 1 | Q `[0.12977840367884513, 0.13153495131415263]` bits `[3fc09c9427c38c86,3fc0d62325166e31]`; P `[0.29822547782447434, 0.3333333333333333]` bits `[3fd316205085c40b,3fd5555555555555]` | 6 / 2 | `RefinedLocalCoincidencePoint`, `Newton`; all bounds pair 1. This is Q’s row: **2 source keys**. Candidate Q `0.13123416418111658` (`3fc0cc47f5a34d19`), P `0.3007471815663561` (`3fd33f711b4c4461`), gap `4.8114000405527715e−6`. | **Yes, reviewed evaluated-box certificate**: `platform31-cci-pair1-diag.3jmPhd/evidence/RESULT.md`: primary 775 final / 1549 work, alternate 13,697 final / 27,393 work, 0 unresolved, 1.5M ceiling not hit; tightest primary y gap `3.7327407030570737e−10`, alternate `6.750653070159015e−12`; candidate cell separated on y by `1.58101644088657e−6`. Exact-real lower bound `>3.22e−6` over the smaller Q box: `platform31-offline-cci.kEke7P/REPORT.md`. |
| 2 | Q `[0.13153495131415263, 0.13241322513180637]` bits `[3fc0d62325166e31,3fc0f2eaa3bfdf06]`; same P leaf | 0 / 0 | none | **Missing**. “No surviving candidate in bounds and no retained origin; emission unknown”; production coincidence returned one point but `filter_solution` returned `keep=0` before `emit_leaf_candidate`; zero submissions **in this replay only** (ancestry RESULT). No reviewed separation certificate. The pair helper could be run on the captured pair-2 rectangle, but no result exists; if the rectangle contains a root/tangency it returns `Unknown`. Cost unknown, bounded by `PAIR_MAX_CELLS = 1_500_000` but unmeasured. This pair is not a provenance leaf for Q or P. |
| 3 | Q `[0.13241322513180637, 0.13329149894946013]` bits `[3fc0f2eaa3bfdf06,3fc10fb222694fdc]`; same P leaf | 5 / 4 | `LocalCoincidencePoint`, `Newton`, two distinct `EndpointDrop` bounds (`[Qmax,Qmax]×leaf`, `leaf×[Pmin,Pmin]`). This is P’s row: **4 source keys**. Candidate P at Q max / P min (`7.683787241778704e−17`). | **Impossible by separation**: the closed rectangle contains the true shared endpoint, so the helper returns `Unknown` (and the cubic wrapper refuses the natural-domain end). P is correctly kept as the true endpoint/Vertex. |

Q’s row is marked `unresolved=true` in the current lineage because the winning seed/refinement and full nested producer chain are not recorded; the ancestry review says the **leaf-level origin union is complete for this replay** but the nested chain is not. That is the central completeness gap for admission (see §5).

Helper reproduction cost: `paired_helper_proves_the_archived_pair_one_rectangle_at_diagnostic_cost` asserts `work <= 4096` for the archived pair 1 (primary diagnostic 1549); realistic live cost is not benchmarked (`progress.md:67` explicitly says 1.5M is a diagnostic ceiling, not approved live cost).

---

## 3. If Q is not inserted: classification and the next failures

**Does classification still need a relation at Q? No.** The causal suppression run (`platform31-cci-causal.D1WRbB/READBACK.md`, `evidence/test.log:1209–1227`) shows:

- `p9-before-insertion`: `[(Vertex at t=0), (Unknown at 1e20), (Vertex at t=0.13329149894946013)]`; face-final middle becomes `Face(FaceId(6))`, not an Edge.
- Only the true endpoint P remains as the topological transition.
- trim result `bad_trim=false`, discard candidates `[F4,F6,F8,F2]`, arc present; the walk no longer crosses E20 into outside Face7.
- The suppression was a **fixture-only candidate-index/result-order/exact-bits filter**, forbidden for production; it establishes causality, not an admission design.

**What “unresolved needed → fail” means here.** If a row’s leaf set is not certifiably root-free and the classification needs a boundary at that parameter, the seam must not insert or silently drop it; it should return the existing `Err` path before `insert_solutions_mut`. Concretely, `intersect_edges_mut` returns `Err`; `FilletSession` propagates; Platform `Brep::fillet` operates on a working copy and drops it on `Err` (`cci-linked-staging-approved.md:43`). No partial topology is published at the Platform boundary. For Q this case does not arise: Q is certified root-free, so no relation is needed. A blanket “fail on unresolved provenance” would incorrectly reject true crossings/tangencies, whose leaf rectangles necessarily return `Unknown`.

**Next failures after admission** (chain to GREEN):

1. **Immediate test failure: scaled volume at 0.01×**, not a pcurve validity assertion.
   - `72.74273219673096` vs `72.71296137773061`; delta `0.029770819`, allowed `0.007271296137773061` (≈4.09×). `platform31-cci-causal.D1WRbB/evidence/test.log:1242`; `platform31-stage-volume.SpZM1W/READBACK.md` and `evidence/volume-verify.log`.
   - Stage volume localizes nearly all delta to the final BACK output (`+0.029776`), ARC contribution `−5.54e−6`; the readback explicitly does **not** distinguish a B-rep geometry difference from tessellation (`READBACK.md`).
2. **Proximate F5 tessellation mechanism**: face 5 (rational spline) strict planner refuses “boundary crosses itself: edges [0] run closer together than their chords can follow after 16 halvings”; lenient-CDT fallback is selected, with `missed_fixed=[5,547,548,549,550,551,552,553,554,555]`; mesh 40,543 → 80,543 triangles. Evidence: `platform31-f5-replay.YufT4R/evidence/test.log:10059, 10623, 11187–11194, 22259–22266`; `evidence/mesh-identity.log`, `compare.py`.
3. **Likely upstream cause: SSI terminal pcurve excursion**: stored BACK/ARC cubic pcurve ends at `v=1.0` exactly with negative terminal derivative; an interior stretch has `v*=1.003569…` (`89.23 tol` above the upper bound), leaving the domain at `t≈0.131729` and re-entering at the endpoint; the 3D drop saturates at `v=1` with residual `1.005037e−4`. `platform31-native-uv-excursion.0K3pqo/REPORT.md` and `test.log:33–38`. The source interval of that excursion lies in prepass pair 2, which has no CCI candidate. The causal link pcurve→F5 face-5 refusal→volume is **inferred, not proved**; the stage-volume readback says the discrepancy source is not distinguished.
4. **100× not reached**: the final “arc, then back” case failed at 0.01× before its 100× iteration (`platform31-stage-volume.SpZM1W/READBACK.md`); what fails at 100× is **unknown**.

Explicit chain: CCI admission → closure at 0.01×; F5/UV-tail or CDT constraint repair → volume within `full × 1e−4`; then 100× and all cases; then unchanged Platform regression plus full workspace/qualification.

---

## 4. Minimal production change set and TDD

### Already in the private tree (load-bearing unless marked)

- `/…/native/crates/solidcore/src/geom/global_solver.rs`: `OriginKind`, `CoincidenceStage`, `CoincidenceRequest`, `CoincidenceProvenance`, `SolutionOrigin` (`bounds`, `constraint`, `coincidence`), `SolutionLineage`, `SortedLineage`, `SortWithLineage`, `swap_operands`, `mark_unresolved`, absorb/split. **Load-bearing**: `bounds` and `spans` feed admission; alignment/unresolved markers enforce conservatism.
- `/…/curve/curve/p6.rs`: `CoincidenceConstraints`, stage-labeled recorder, `output_provenance`, `simple_coincidence_checker_with_constraints`. Stage labels are **telemetry for the root-free decision** (bounds alone suffice) but load-bearing for diagnostics/positive-control attribution.
- `/…/curve/curve/p7.rs`: leaf-emission origins (`LocalCoincidencePoint`, `RefinedLocalCoincidencePoint`, `EndpointDrop`, `Newton`, `ProjectedNewton`, `EndpointChord`), `solver_constraint`, `emit_leaf_candidate`. **Load-bearing** for leaf rectangles.
- `/…/curve/curve/p8.rs`: `History`, `PointLineageMerge`, `global_curve_intersect_cached_with_zone_tols(..., lineage)`, coalescing/absorption. **Load-bearing** for row alignment/provenance continuity.
- `/…/intersect/curve_class/p1.rs`: `track_linked_cci`; `p3.rs`: sets it true for linked CCI. **Load-bearing gate**.
- `/…/intersect/curve_class/p9.rs`: `edge_solutions(..., lineage)`, `native_pair` detection, `reset_unknown`, alignment. **Load-bearing plumbing**; currently drops lineage before insertion.
- `/…/blend/fillet_section/cci_separation.rs`: `prove_evaluated_pair_separation`, `prove_evaluated_pair_separation_with`, `pair_side_enclosure_with`, `pair_split`, separation predicate, tests. **Load-bearing only once called**; currently only `pub(crate) mod cci_separation` with `expect(dead_code)` (`fillet_section.rs:93`). Exact-real rational range/public refinement helpers are auxiliary/verification, not needed by the pair proof.
- `/…/blend/fillet_executive/session/insertion/geometry.rs:976–1062`: RED test. **Test-only**.

The stage-transaction diff (`platform31-cci-stage.pAVFGg` production.patch, 641 lines/10 files) is **not** minimal admission and is shelved per `cci-linked-staging-approved.md:43`.

### To write

1. `p9.rs`: a private `admit_linked_contacts`/`LinkedContactDecision` at the seam; extract ordered leaf rectangles from `lineage.rows[i]`; require all-origins-bounds/no-reset/spans-covered; call `prove_evaluated_pair_separation` per rectangle; filter only certified rows out of the insertion slice; record private `ContactRecord` (rectangles/outcome) local to the call; propagate `Err`; add test-only decision accessors. Keep `source_cache` reset only when accepted solutions will actually be inserted.
2. `global_solver.rs`: `SolutionLineage::separation_rectangles()` (or equivalent) returning all origin bounds and checking span coverage; a conservative `is_untracked/reset` predicate.
3. `cci_separation.rs`: possibly a batch wrapper that returns `EvaluatedDisjoint` only if all supplied rectangles prove; remove/replace the `expect(dead_code)` once used. Cancellation polling already exists.
4. Tests (TDD):
   - Existing RED `shared_tip_is_a_vertex_but_near_contact_is_not_an_interior_edge` currently fails, but it **does not set `track_linked_cci`**. A linked-only admission will not affect it unless the test is changed test-only to set `cc.track_linked_cci = true`, or a new linked RED is added and the old test is retained as the untracked control.
   - Add seam REDs: `linked_cci_drops_only_leaf_complete_root_free_near_contact`; `linked_cci_admits_true_shared_endpoint_as_vertex`; `linked_cci_keeps_crossing_and_tangency`; `linked_cci_keeps_two_independent_near_roots`; `linked_cci_is_symmetric_under_operand_reversal`; `linked_cci_propagates_cancellation_without_insertion`; `linked_cci_requires_all_leaf_rectangles` (one proven + one `Unknown` → keep); `linked_cci_does_not_change_untracked_path`.
   - GREEN controls already present in `cci_separation.rs`: archived pair-1 cost/symmetry/crossing/tangency/shared-boundary/two-close-roots/cancellation tests.
   - Acceptance is not a unit RED: run the unchanged Platform test with a path override and report closure/validity/volume separately.

---

## 5. Risks, unknowns, and approval gates

1. **Provenance completeness is the main soundness gap.** Q’s row is `unresolved=true`; only the **leaf-level union for this replay** is claimed complete. Global-coincidence internals, trim-wide/range stages, and coalesced winner are not proved captured (`ancestry RESULT`; `progress.md:63`). A production admission must either (a) make leaf-completeness a checked invariant at the seam, or (b) treat rows with incomplete/non-leaf origins as unresolved and never drop them. This definition needs user approval because it relaxes “complete provenance” from the nested chain to the separation leaf set.
2. **Pair 2 is unresolved and has no certificate.** It contains the SSI pcurve excursion region, has zero retained origins/candidates in this replay, and emission is unknown. If a future run needs a relation there, admission cannot supply it; the existing failure path must handle it. No proof that pair 2 is root-free exists.
3. **The “tolerance-connected to endpoint” clause is not evidenced.** Retained lineage has no pair-2 origin, so the ordered chain pair1–pair3 is not provably contiguous; the exact-real certificate gives a lower separation bound, not an upper/tolerance-band connection. Recommend omitting this conjunct from the necessary predicate.
4. **Live reproduction/cost.** The pair-1 certificate is for archived exact operands, not live B-rep identity. Running the helper on live curves is sound if it returns `EvaluatedDisjoint`, but live cost is unmeasured (diagnostic 1,549 cells; ceiling 1.5M not an approved production budget). Cancellation polling and a production cap need review. If live curves were edited by prior edge insertion and unsupported, the helper returns `Unknown` and Q is not dropped → original failure persists.
5. **The existing RED bypasses the linked gate.** As written, `cc.track_linked_cci` is false. A test-only opt-in or a new linked RED is required; this changes test semantics but not the Platform test.
6. **Downstream causality is not proved.** Stage-volume localizes the volume delta to final BACK output but does not distinguish geometry from tessellation; the pcurve excursion → F5 face-5 strict refusal → lenient-CDT `missed_fixed` → volume chain is inferred. A targeted A/B is needed. 100× is unreached and unknown.
7. **Native internal atomicity.** Not needed for Platform correctness (`cci-linked-staging-approved.md:43`); relying on the Platform working-copy boundary is the minimal path. If native publication atomicity is later required, the shelved stage remains a much larger, previously review-failing change.
8. **User approval needed for:** production wiring of the proof on the linked hot path; the leaf-completeness definition vs `unresolved=true`; test-only opt-in/edit of the existing RED; production cost/cap; keeping pair 2 unresolved; any Platform path-override/qualification run and eventual pin/lock/Docs action.