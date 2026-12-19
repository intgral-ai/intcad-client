# Task 3 hold note — upstream fix found

**State:** local branch `wip/curved-wall`, HEAD `cfac758b42179e7580f77469d033b385f76c059c`, working tree clean. No amend of `69cd43c`. A separate lane is porting the upstream fix (SolidCore `7074cf76a` + SolidCraft `6d37495a1b`, PR #16717, 2026-11-14); none of it is in this worktree. No findings 3–6 work started.

## Finding 1 — CLOSED (`62024b7`)

The `8ε` allowance is gone. `prove_join` now proves the exact stored side ordering: for an upper joined generator endpoint every terminal axial control is `>= v`; for lower every is `<= v`. The whole terminal span (Bernstein hull) then crosses the generator angle at/outside the generator's active endpoint, and the connector stays on that side. The one-ULP interior-control crossing is refused; the real outer band is accepted.

- RED: `section_clearance_refuses_a_one_ulp_interior_terminal_crossing` failed under `8ε` (`task-3-f1-red.log`, exit 101, "one-ULP noncollinear interior crossing").
- GREEN: same test passed (`task-3-f1-green.log`, exit 0); Kernel `splitface::` 59/59 (`task-3-f1-kernel.log`); unchanged Engine test 1/1 (`task-3-f1-engine.log`).
- Real outer-band drift: joined generator height `v = 22.26974838481786`; terminal axial controls are `v, v, v+1ULP, v+1ULP` (p2/p3 `22.269748384817863`). The angular generator angle `u = 78.95185711583126` lies between p0 `78.95185711583125` and p1 `79.4259428025238`; at that crossing the p2/p3 Bernstein weights are tiny positive, so the crossing is above the top endpoint, outside the active generator interval. This is exact stored-value ordering, not a tolerance.

## Finding 2 — PARTIAL (`cfac758`)

Done: planar/line lifts and physical active endpoints now carry full `I` intervals through the homogeneous subtraction; the quadratic/linear product uses interval rational binomial factors; rational corner UV is dehomogenized with interval division; the exact single clamped forms are required (`[lo,lo,hi,hi]` / `[lo,lo,lo,hi,hi,hi]`); a chart metric (planar orthonormal; full-turn cylinder circumference + affine world height) scales UV to mm; near terminal-span controls must stay strictly inside the other edge's tangent half-plane by the composed join residual (both edge errors + metric error), so an in-budget wrong-side near control is refused. Both captures and the generated fixtures pass; the one-ULP crossing control is refused (`task-3-f2-selector.log`, `task-3-f2-kernel.log` 59/59, `task-3-f2-engine.log` 1/1).

Not done: an explicit planar in-budget wrong-side/crossing RED control (the one-ULP section control covers the crossing, but no separate planar-corner control was authored); a connector-path certificate beyond the near-control hull. A strict connector-endpoint sign was tried and removed: the clean record's stored UV endpoints differ by ~1.5e-14 and the clean sign was `-4.4e-15`, so an exact endpoint-side sign rejects a valid native join; endpoint gaps/orientation need a separate sound treatment. No unrelated-contact exclusion beyond the fixed six-face/12-edge/two-use/three-face structure.

## Findings 3–6 — NOT STARTED

- 3: Doc route from `69cd43c` still computes the B-rep reach before knowing tool count/shape; `To + through_all` still skips the route; `outline_bounds` encloses edges/vertices only; cap selection is "first cap within 1e-9" not provenance/enclosure; signed travel still comes through display-mesh `height_at`. No legacy-equivalence controls or document-unchanged decline control were added.
- 4: 55 `unreachable!` test-Clippy errors remain (added test helpers); no `--tests` Clippy rerun. Lib Clippy last was clean for Kernel/Doc; the only engine lib warning is the untouched `validation/mod.rs` baseline.
- 5: cold-reopen test still asserts `whole - cut` (live) instead of `whole - rebuilt`; the private replay still swaps already over-budget points and returns immediately without `JOIN_REPLAY` (so it is counted in the 58/59 only when the env is set; the durable generated controls are separate).
- 6: no broad suites or new timing measurement. Stock per-name baseline remains `~/.cache/intcad-platform-ci/workspace-c8e43bb.log`.

## Resume (do not build until the upstream lane says so)

```sh
cd /home/hyjing/Code/intgral/platform-section-joints
export PATH=/nix/store/53z8sy6irq3kj6nn9n7f3vxnjzff6wwg-rust-default-1.99.1/bin:$PATH
export CARGO_TARGET_DIR=$HOME/.cache/intcad-platform-ci/workspace-d9d4070.YQQCO6
nice -n 10 cargo test --locked --offline --profile ci --target x86_64-unknown-linux-gnu -j 4 -p solidcraft-kernel --lib splitface::
nice -n 10 cargo test --locked --offline --profile ci --target x86_64-unknown-linux-gnu -j 4 -p solidcraft-engine --lib -- --exact extent_tests::cut_to_the_far_side_of_a_curved_wall
```

## Targets and logs

- Used target: `$HOME/.cache/intcad-platform-ci/workspace-d9d4070.YQQCO6` — **35G**.
- Read-only backup: `$HOME/.cache/intcad-platform-ci/platform31-curved-wall-backup.CpcyAq` — **328K**, untouched.
- Pre-existing shared evidence dir `workspace-e003944.aXKbaf` — 1.4M, not used.
- Ledger: `.superpowers/sdd/2026-12-06-platform-curved-wall-plan/` — 1.4M; new `task-3-f1-*.log`, `task-3-f2-*.log`.
