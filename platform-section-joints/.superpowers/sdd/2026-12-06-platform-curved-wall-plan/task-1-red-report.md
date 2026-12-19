# Task 1 — Engine RED checkpoint (private)

**Behavioral RED verified.** The exact test compiled and ran alone. All fixture checks passed; the test failed at the final command assertion (`extent_tests.rs:310`). The command returned `Ok` (`Extrude3`, no warning) when it should have refused. Exact B-rep volume was unchanged at `4771.183779573703 mm³` before and after. Exit 101; 0 passed, 1 failed, 3572 filtered. This is the missing-refusal behavior, not a fixture failure.

- Repository: `https://github.com/intgral-ai/intcad-platform.git`. Worktree: `/home/hyjing/Code/intgral/platform-section-joints`, initially clean and detached at `c8e43bb6456660199f7604bf14c17dba07eb12af`.
- Test: `extent_tests::cut_to_a_cylindrical_wall_refuses_a_section_crossing_its_hole`. The mutation this test catches is bypassing the cylindrical trim refusal and taking the legacy path (even a successful no-op is wrong).
- The fixture builds the original r20/r18, z0–20 tube and cuts a blind pocket from inside the bore, using an ordinary fixed-depth command. The pick on the inner wall is outside the pocket. The test checks both the resolved face and the re-resolved named pick, the cylinder label/radius on the solid's B-rep, and the pocket loop's four recorded corners. All lie strictly inside the window footprint and between the rims. Exact B-rep classification confirms that the window's center ray meets the supporting cylinder at a point outside the bounded face, in the pocket.
- The command must return an error and leave the Tube volume unchanged with no comparison tolerance, using SMLib mass properties before and after. The test does not pin error wording.
- The original positive test is byte-for-byte unchanged. There is no implementation, commit, push, or change to Docs or pins. No broad run or original-test rerun was requested.

## Evidence

Linux x86_64, Rust/Cargo 1.99.1, committed `Cargo.lock`, and the released exclusive `CARGO_TARGET_DIR=/home/hyjing/.cache/intcad-platform-ci/workspace-d9d4070.YQQCO6`:

```sh
cargo test --locked --offline --profile ci --target x86_64-unknown-linux-gnu -j 4 -p solidcraft-engine --lib -- --exact extent_tests::cut_to_a_cylindrical_wall_refuses_a_section_crossing_its_hole --nocapture
```

The private test diff is `task-1-red.diff`. The exact command and combined output are in `task-1-exact-red.log`. The first compile diagnosed a missing test-only `Vec3Geom` trait import (`task-1-compile-diagnostic.log`). The second compile exceeded a 120-second harness timeout (`task-1-timeout-diagnostic.log`). Neither preliminary attempt is RED evidence. The final run used a longer harness timeout and compiled in 2m 07s.

Final worktree: still detached at the base, with only the intended unstaged `crates/engine/src/extent_tests.rs` modification. `git diff --check` and the byte comparison against the original file prefix passed. The exclusive target is idle and retained for the parent session.
