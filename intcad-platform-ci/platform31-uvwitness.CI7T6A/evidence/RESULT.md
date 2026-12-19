# Platform #31: signed side of the ARC witness against live F6 trims

Status: private read-only diagnostic. Not a qualification, fix, product change,
pin, candidate install, or SSI-success claim. Instrumentation only; no UV trim
was generated. 0.01× only; 1× is out of scope.

## Identity and setup

| Item | Value |
|---|---|
| Platform | `764435cc61758ad89d38c46ae6faaf14e82cc5ed` |
| Native | `b8847093a112c576a5da026969be3a409e37cc39` |
| Record | `f5e8e9a29e0c9b7cf6c4040a5bc8878382b3c62f` |
| Toolchain | Rust/Cargo `1.99.1`, locked/offline |
| Archive | `.../platform31-uvwitness.CI7T6A` (new scratch; copied inputs) |
| Target | `.../target`, fresh, 603 MiB |

The new archive was created from copied inputs; the sealed archives, including
`platform31-uvslots.GEKKPC`, were not modified. The runner writes only into
this archive. Platform/native/record identities and unchanged test/config
match the unsuppressed scale test.

## Method

At 0.01×, the archived witness UVs

```
ARC(lambda) = (alo + lambda*s0*(ahi - alo), 1 - lambda*D)
```

were evaluated with the actual live F6 face-domain bits
`[3fd316205085c40b, 3fe674efd7bd1dfa, 0, 3ff0000000000000]`, `s0=0x3ed24e3384b4cbb1`,
`D=0x3ee4f8b588e368f1`, and band lambda `0x3e7ad7f29aa60ec0`. Cases: lambda
`0`, `1e-11` (rounded), `1e-8`, `1e-6`, band, `0.25`, `0.5`, `0.75`, `1.0`.

For each UV and at each phase, the live F6 loop trims were resolved with
`eu1::uv_trim_curve` (no creation); the nearest foot was found with the same
global projected solve, and `topology::brep::p1::find_side_of_curve(k, trim,
Point3(u,v,0), Vec3::Z, tol_uv)` was called with
`tol_uv = map_to_2d(k, face.tolerance, uv, surface)`. A local
`Curve::local_point_solve` on a window around the foot was also run; any
non-agreement, within-tolerance result, or no-solution is Unknown, never a
sign. Interior was composed per edge-use orientation and loop-use winding.

## Exact command and result

- Test/Cargo/driver exit: **101** (expected RED; not treated as passing).
- Result: 0 passed, 1 failed, 828 filtered, **8.30 s**.
- `[cci31]` stream: 64 lines, byte-identical to prior clean `cci.raw`.
- `at 0.01x` failure: byte-identical to baseline unsuppressed `test.log`.
- `[uv31]` stream: 4,615 lines; phase reached.
- Restoration: `source_readback=0 rollback=0 scratch_status=0
  original_identity=0 cci_compare=0 failure_compare=0 phase=0`.

## Per-lambda signed side (0.01×, post-insert/pre-trim)

All distances are below `tol_uv ~1.35882e-5`, so `find_side_of_curve` returns
`Err(Upstream { code: 1001 })` (within tolerance) and the result is Unknown.

| lambda | nearest edge | foot param | distance | side / result |
|---|---|---:|---:|---|
| `0` | `E20` | `0.29822547782447434` | `0.0` | Unknown / within-tol |
| `1e-11` | `E20` | `0.29822547782447434` | `1.1102230246251565e-16` | Unknown / within-tol |
| `1e-8` | `E13` | `1.0300475220154852e-14` | `8.551600499574136e-15` | Unknown / within-tol |
| `1e-6` | `E13` | `1.0297546945809847e-12` | `8.493781185416494e-13` | Unknown / within-tol |
| band | `E13` | `1.0297337783356635e-13` | `8.485532699847392e-14` | Unknown / within-tol |
| `0.25` | `E13` | `2.4130872868354513e-7` | `1.279752220889704e-7` | Unknown / within-tol |
| `0.5` | `E13` | `4.826178012152207e-7` | `2.559501417335374e-7` | Unknown / within-tol |
| `0.75` | `E13` | `7.239272176287328e-7` | `3.839247587823738e-7` | Unknown / within-tol |
| `1.0` | `E13` | `9.652369778691008e-7` | `5.118990734144624e-7` | Unknown / within-tol |

The local solve returns the same foot, but there is no signed side to compare.
At pre-merge (`post-face-classify-live` / first merge-before), `lambda=0` and
`1e-11` use `E0`; all `lambda>0` cases use `E13` with the same tiny distances.
At post-insert/pre-trim, `lambda=0`/`1e-11` use `E20`; all `lambda>0` cases
use `E13`. The actual nearest trim for the practical samples is therefore
`E13`, not `E20`/`E21`; `E20` is nearest only at the endpoint/rounded cases.

The side summary for every measured phase is:

```
witness side-summary phase=... lambda_gt0=8 interior12=0 exterior12=0 unknown12=8 all_interior12=false
```

**The replacement does not stay on the interior side for all lambda>0 samples
in this measurement: every lambda>0 sample is Unknown/within-tol, so no
interior side is established. These samples are not a whole-interval proof.**

## Offset sign-convention controls

At the in-domain loop centroid (0.01×), offsets of `100 * tol_uv` along the
trim normal at the foot were classified by `find_side_of_curve` and by
direct Prepared `contains_uv_point_with_topology`:

| Trim | sign | side | Prepared containment |
|---|---|---:|---|
| `E13`, `EU55` (FU12 Same) | `-` | `true` | `Outside` |
| `E13`, `EU55` (FU12 Same) | `+` | `false` | `Inside` |
| `E13`, `EU54` (FU13 Opposite) | `-` | `true` | `Outside` |
| `E13`, `EU54` (FU13 Opposite) | `+` | `false` | `Inside` |
| `E21`, `EU84` (FU12 Same) | `-` | `true` | `Outside` |
| `E21`, `EU84` (FU12 Same) | `+` | `false` | `Inside` |
| `E21`, `EU85` (FU13 Opposite) | `-` | `true` | `Outside` |
| `E21`, `EU85` (FU13 Opposite) | `+` | `false` | `Inside` |

This confirms the convention for the primary FU12/LU12 (`Same`) side: the
`find_side=false` side is `Inside`, `true` is `Outside`. Composing with the
edge-use orientation gives FU13/LU13 (`Opposite`) the expected sign flip
(`interior_of(false, Opposite, Same)` is the inverse of
`interior_of(false, Same, Same)`). The E20 offset controls at the centroid
were not produced (the centroid/foot/tangent path did not yield an offset pair
for E20), which is recorded as a gap; the E20 witness side remains
Unknown/within-tol.

## Caveats

The mapped witness returns Boundary in the direct Prepared walk at all lambda
samples; this run adds only the signed-side attempt, which is Unknown because
the nearest trim is within tolerance. No whole-segment or installed SSI
success is inferred. The offset controls validate sign locally for E13/E21,
not for the witness segment. No production/tolerance/CCI/policy change, no
trim creation, no candidate install, pin, Docs, commit, push, delegation, or
full suite was performed.
