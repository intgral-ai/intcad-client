### Task 7: Envelope measurement

**Files:** Modify `work_items/check.rs` (beside `single_box_volume` at 471 and `measure_box` at 514); tests beside the existing volume check tests.

**Interfaces — Produces:**
```rust
pub const ENVELOPE_METHOD: &str = "intcad.engine.single_box_envelope";
pub fn measure_constraint(git: &Git, candidate: &str, goal: &str, requirement: &str) -> Result<Check, CheckError>;
```
`measure_constraint` dispatches on `kinds::requirement(bytes).constraint`: `VolumeLimit` → the existing volume path unchanged; `Envelope` → same pins and the same `require_single_box` admission, reads the single body's axis-aligned bounding box from the same `inspect.measure` reply, leaves `measured: None` and stores the three extents in a new `Check` member `extents_mm: Option<[f64; 3]>` (`#[serde(default, skip_serializing_if = "Option::is_none")]`); `Pass` when every extent ≤ its limit on the same design axis (X, Y, Z; never sort extents or limits), `Miss` otherwise; `Manual` → `CheckResult::Manual` with `uncovered: ["no measurable constraint"]`. If the bbox is absent from the Engine reply, return `NotChecked` with `uncovered: ["bounding box unavailable"]` and report this in the task summary (code map §7 says the reply shape must be confirmed by reading `inspect.measure` at the Engine pin).

- [ ] Step 1 — failing tests with the existing single-box fixture (20×30×40): `an_envelope_that_fits_passes` (limits `[20,30,40]`), `an_envelope_miss_on_one_axis_misses` (`[20,29,40]`), `axes_are_not_reordered` (`[40,30,20]` misses), `a_manual_requirement_is_uncovered`, `a_sketch_design_is_not_checked` (same refusal class as volume).
- [ ] Steps 2–5; commit "Measure an outer envelope requirement".

