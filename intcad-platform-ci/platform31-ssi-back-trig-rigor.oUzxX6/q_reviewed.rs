// Reviewed native-order q module from platform31-ssi-back-trig-q-crossover.R7vN2s,
// reused verbatim except the module name and the exported inside_q_hull helper.
#[cfg(test)]
mod q_reviewed {
    #![allow(dead_code)]
    use super::*;
    use crate::blend::fillet_section::interval::Ivl;
    use crate::geom::extent1d::ExtentPointType;
    use crate::math::{EFF_ZERO, EFF_ZERO_SQ};
    use crate::nurbs::b_spline_curve::BSplineCurve;
    use crate::nurbs::math::{CPoint, NOW, NOZ};
    use crate::surface::cone::p1::{Cone, PathDirection, TerminalBand};

    const IZ: Ivl = Ivl::new(0.0, 0.0);
    const ONE: Ivl = Ivl::new(1.0, 1.0);
    const ONE_BITS: u64 = 0x3ff0000000000000;
    const NINETY_BITS: u64 = 0x4056800000000000;

    const fn fb(bits: u64) -> f64 {
        f64::from_bits(bits)
    }

    // Sealed actual BACK construct, copied from the surviving exact raw/module in
    // platform31-ssi-binding.kUBQ3M/test_module.rs.  The overwritten replay log is
    // not used.  class_cylinder -> Cone::new_bounded -> Reparameterize [0,1]^2.
    const BACK_FRAME: [u64; 9] = [
        0x3fedd70a3d70a3d8,
        0xbf947ae147ae147b,
        0x3fb47ae147ae1478,
        0x0000000000000000,
        0x0000000000000000,
        0x3ff0000000000000,
        0x0000000000000000,
        0x3ff0000000000000,
        0x8000000000000000,
    ];
    const BACK_RADIUS: u64 = 0x3f947ae147ae147b;
    const BACK_HEIGHT: u64 = 0x3ff3e4b17e4b17e5;

    // Actual resident polar Ellipse bits, from
    // platform31-polar-scratch.8N9gph/observation.raw lines 4/5.  Frame, radii and
    // the one-dimensional rational net are bound here; no ideal radius/real tensor
    // is substituted.
    const POLAR_ORIGIN: [u64; 3] = [0x3fedd70a3d70a3d8, 0xbf947ae147ae147b, 0x3fb47ae147ae1478];
    const POLAR_X_AXIS: [u64; 3] = [0x0000000000000000, 0x0000000000000000, 0x3ff0000000000000];
    const POLAR_Y_AXIS: [u64; 3] = [0x0000000000000000, 0x3ff0000000000000, 0x8000000000000000];
    const POLAR_RX: u64 = 0x3f947ae147ae147c;
    const POLAR_RY: u64 = 0x3f947ae147ae147c;
    const POLAR_KNOTS: [u64; 6] = [
        0x0000000000000000,
        0x0000000000000000,
        0x0000000000000000,
        0x3ff0000000000000,
        0x3ff0000000000000,
        0x3ff0000000000000,
    ];
    const POLAR_CP: [[u64; 4]; 3] = [
        [
            0x3fedd70a3d70a3d8,
            0xbf947ae147ae147b,
            0x3fb9999999999997,
            0x3ff0000000000000,
        ],
        [
            0x3fe5199df2c7490c,
            0x3c42a2473ddad306,
            0x3fb21a1851ff6309,
            0x3fe6a09e667f3bcd,
        ],
        [
            0x3fedd70a3d70a3d8,
            0x3c50000000000000,
            0x3fb47ae147ae1478,
            0x3ff0000000000000,
        ],
    ];
    const POLAR_STEP: [u64; 2] = [0x0000000000000000, 0x4056800000000000];

    // Archived native BACK sweep: low = 1 - p0 with the witness p0; the reviewed
    // native Inside side ends at the outside-band endpoint ...dcd0.  ...dcd1 is its
    // next_up and is natively End (the End band never calls step_inversion).
    const SWEEP_LO: u64 = 0x3fefffeb074a770b;
    const SWEEP_INSIDE_HI: u64 = 0x3fefffffffffdcd0;
    const SWEEP_END_BAND_LO: u64 = 0x3fefffffffffdcd1;
    const Q_TARGET: f64 = 1.41422e-5;
    const Q_TARGET_BITS: u64 = 0x3eeda8892af465e7;
    // Split budget counted in splits, not evaluations.  The initial probe is one
    // evaluation charged separately; each split then adds exactly two evaluations,
    // and the split is refused before it can overshoot.
    const SPLIT_BUDGET: usize = 1 << 14;
    const NONNEG_SPLIT_BUDGET: usize = 1 << 12;
    const SMALL_SPLIT_BUDGET: usize = 1 << 9;

    #[derive(Debug, Clone, Copy, PartialEq)]
    enum Failure {
        NetMismatch(&'static str),
        Unsupported(&'static str),
        OutsideDomain {
            lo: f64,
            hi: f64,
        },
        NotFinite(&'static str),
        BadTarget {
            lo: f64,
            hi: f64,
        },
        KnotGuard {
            lo: f64,
            hi: f64,
        },
        NonPositiveDenominator {
            lo: f64,
            hi: f64,
        },
        NonPositiveY {
            lo: f64,
            hi: f64,
        },
        SplitGap {
            lo: f64,
            hi: f64,
            q_lo: f64,
            q_hi: f64,
            stage: &'static str,
        },
        Budget {
            splits: usize,
            evals: usize,
            lo: f64,
            hi: f64,
            q_lo: f64,
            q_hi: f64,
            stage: &'static str,
        },
    }

    #[derive(Clone, Copy)]
    struct Frame {
        origin: Point3,
        x_axis: Vec3,
        y_axis: Vec3,
        radius_x: f64,
        radius_y: f64,
    }

    impl Frame {
        fn ratio(self) -> f64 {
            self.radius_x / self.radius_y
        }
    }

    struct Net {
        knots: [f64; 6],
        pts: [CPoint; 3],
    }

    #[derive(Clone, Copy)]
    struct CellQ {
        x: Ivl,
        y: Ivl,
        q: Ivl,
    }

    #[derive(Debug, Clone, Copy, PartialEq)]
    struct Bound {
        lo: f64,
        hi: f64,
        cells: usize,
        splits: usize,
        evals: usize,
    }

    fn finite(i: Ivl) -> bool {
        i.lo.is_finite() && i.hi.is_finite() && i.lo <= i.hi
    }

    fn scalar_eq(a: f64, b: f64) -> bool {
        a.partial_cmp(&b) == Some(core::cmp::Ordering::Equal)
    }

    /// Outward direct-division interval: the four endpoint quotients of `a / b`,
    /// widened outward.  This models the native scalar divisions in
    /// `nurbs_crv::crv_eval`/`to_euclid`, which divide rather than multiply by a
    /// reciprocal.
    fn div_direct(a: Ivl, b: Ivl) -> Ivl {
        if !(b.lo > 0.0 || b.hi < 0.0) {
            return Ivl::whole();
        }
        let quotients = [a.lo / b.lo, a.lo / b.hi, a.hi / b.lo, a.hi / b.hi];
        if quotients.iter().any(|q| q.is_nan()) {
            return Ivl::whole();
        }
        let lo = quotients.iter().copied().fold(f64::INFINITY, f64::min);
        let hi = quotients.iter().copied().fold(f64::NEG_INFINITY, f64::max);
        Ivl::checked(lo, hi)
    }

    /// Native `KnotVector::basis_eval_into` rejects every interior division whose
    /// scalar `delta = r + lf` is `< EFF_ZERO_SQ` (`nurbs_crv.rs` `knot_tol`).
    /// `delta.lo` is a rigorous lower bound over the cell; the straddling case is
    /// decided by the native scalar only for a singleton cell, else it is refused.
    fn guard_delta(delta: Ivl, scalar: Option<f64>) -> core::result::Result<(), Failure> {
        if !finite(delta) {
            return Err(Failure::NotFinite("basis delta"));
        }
        if delta.lo >= EFF_ZERO_SQ {
            return Ok(());
        }
        if delta.hi < EFF_ZERO_SQ {
            return Err(Failure::KnotGuard {
                lo: delta.lo,
                hi: delta.hi,
            });
        }
        let Some(value) = scalar else {
            return Err(Failure::NotFinite("basis delta straddles EFF_ZERO_SQ"));
        };
        if !value.is_finite() {
            return Err(Failure::NotFinite("basis delta"));
        }
        if value < EFF_ZERO_SQ {
            Err(Failure::KnotGuard {
                lo: delta.lo,
                hi: delta.hi,
            })
        } else {
            Ok(())
        }
    }

    /// `nurbs_crv::basis_eval_into(2, u, Side::Left, n)` for the exact clamped
    /// quadratic span `[0,0,0,1,1,1]`: the direct native recurrence only.  Native
    /// `basis_eval_into` refuses the exact domain ends, so the `u = 1` shortcut is
    /// handled separately in `cell_q` and hulled into the terminal cell.
    fn quad_basis(u: Ivl) -> core::result::Result<[Ivl; 3], Failure> {
        if !finite(u) {
            return Err(Failure::NotFinite("basis parameter"));
        }
        let singleton = if scalar_eq(u.lo, u.hi) {
            Some(u.lo)
        } else {
            None
        };
        let scalar_delta = singleton.map(|value| (1.0 - value) + value);

        let ua = Ivl::from(0.0);
        let ub = Ivl::from(1.0);
        let mut n = [IZ; 3];
        n[0] = ONE;

        // k = 1: left[1] = u - U[2], right[1] = U[3] - u.
        let left1 = u - ua;
        let right1 = ub - u;
        let delta = right1 + left1;
        guard_delta(delta, scalar_delta)?;
        let mut saved = IZ;
        let temp = n[0];
        n[0] = saved + temp * div_direct(right1, delta);
        saved = temp * div_direct(left1, delta);
        n[1] = saved;

        // k = 2: left[2] = u - U[1], right[2] = U[4] - u.
        let left2 = u - ua;
        let right2 = ub - u;
        let delta0 = right1 + left2;
        guard_delta(delta0, scalar_delta)?;
        let mut saved = IZ;
        let temp0 = n[0];
        n[0] = saved + temp0 * div_direct(right1, delta0);
        saved = temp0 * div_direct(left2, delta0);
        let delta1 = right2 + left1;
        guard_delta(delta1, scalar_delta)?;
        let temp1 = n[1];
        n[1] = saved + temp1 * div_direct(right2, delta1);
        saved = temp1 * div_direct(left1, delta1);
        n[2] = saved;

        if n.iter().all(|x| finite(*x)) {
            Ok(n)
        } else {
            Err(Failure::NotFinite("basis value"))
        }
    }

    /// `nurbs_crv::crv_eval`'s `MAC_A_updcpt` branches: skip an exactly zero basis
    /// weight, add the control directly for an exactly unit weight, else multiply.
    fn blend_control(
        cw: &mut [Ivl; 4],
        alpha: Ivl,
        cp: CPoint,
    ) -> core::result::Result<(), Failure> {
        if !(cp.x.is_finite() && cp.y.is_finite() && cp.z.is_finite() && cp.w.is_finite()) {
            return Err(Failure::NotFinite("control"));
        }
        if cp.z == NOZ || cp.w == NOW {
            return Err(Failure::Unsupported("missing control z/w"));
        }
        if alpha.lo == 0.0 && alpha.hi == 0.0 {
            return Ok(());
        }
        if alpha.lo == 1.0 && alpha.hi == 1.0 {
            for (slot, value) in cw.iter_mut().zip([cp.x, cp.y, cp.z, cp.w]) {
                *slot = *slot + Ivl::from(value);
            }
        } else {
            for (slot, value) in cw.iter_mut().zip([cp.x, cp.y, cp.z, cp.w]) {
                *slot = *slot + alpha * Ivl::from(value);
            }
        }
        Ok(())
    }

    /// `nurbs_crv::to_euclid`: three direct divisions by `w` (no reciprocal).
    fn dehomog(cw: [Ivl; 4]) -> core::result::Result<(Ivl, Ivl, Ivl), Failure> {
        let [xw, yw, zw, w] = cw;
        if w.lo <= 0.0 {
            return Err(Failure::NonPositiveDenominator { lo: w.lo, hi: w.hi });
        }
        let px = div_direct(xw, w);
        let py = div_direct(yw, w);
        let pz = div_direct(zw, w);
        if !(finite(px) && finite(py) && finite(pz)) {
            return Err(Failure::NotFinite("euclid point"));
        }
        Ok((px, py, pz))
    }

    /// `BSplineCurve::evaluate_point`'s endpoint shortcut: direct dehomogenisation
    /// of the first/last control (the NURB domain ends never reach `crv_eval`).
    fn endpoint_point(net: &Net, index: usize) -> core::result::Result<(Ivl, Ivl, Ivl), Failure> {
        let cp = net
            .pts
            .get(index)
            .copied()
            .ok_or(Failure::NetMismatch("endpoint control"))?;
        if !(cp.x.is_finite() && cp.y.is_finite() && cp.z.is_finite() && cp.w.is_finite()) {
            return Err(Failure::NotFinite("endpoint control"));
        }
        if cp.z == NOZ || cp.w == NOW {
            return Err(Failure::Unsupported("missing endpoint control z/w"));
        }
        let w = Ivl::from(cp.w);
        if w.lo <= 0.0 {
            return Err(Failure::NonPositiveDenominator { lo: w.lo, hi: w.hi });
        }
        Ok((
            div_direct(Ivl::from(cp.x), w),
            div_direct(Ivl::from(cp.y), w),
            div_direct(Ivl::from(cp.z), w),
        ))
    }

    fn point_q(frame: &Frame, px: Ivl, py: Ivl, pz: Ivl) -> core::result::Result<CellQ, Failure> {
        if !(finite(px) && finite(py) && finite(pz)) {
            return Err(Failure::NotFinite("euclid point"));
        }
        let dx = px - Ivl::from(frame.origin.x);
        let dy = py - Ivl::from(frame.origin.y);
        let dz = pz - Ivl::from(frame.origin.z);
        // Native `Vec3::dot` order: (dx*Xx) + (dy*Xy) + (dz*Xz).
        let dot_x = (dx * Ivl::from(frame.x_axis.x))
            + (dy * Ivl::from(frame.x_axis.y))
            + (dz * Ivl::from(frame.x_axis.z));
        let dot_y = (dx * Ivl::from(frame.y_axis.x))
            + (dy * Ivl::from(frame.y_axis.y))
            + (dz * Ivl::from(frame.y_axis.z));
        let x = dot_x;
        let y = Ivl::from(frame.ratio()) * dot_y;
        if !(finite(x) && finite(y)) {
            return Err(Failure::NotFinite("frame dot"));
        }
        if y.lo <= 0.0 {
            return Err(Failure::NonPositiveY { lo: y.lo, hi: y.hi });
        }
        let q = div_direct(x, y);
        if !finite(q) {
            return Err(Failure::NotFinite("q = x/y"));
        }
        Ok(CellQ { x, y, q })
    }

    /// One closed cell of the actual path: for an interior cell, the native
    /// `crv_eval` recurrence/blend/direct-division dehomogenisation; for any cell
    /// whose upper end is `1`, the `evaluate_point(1.0)` endpoint shortcut is hulled
    /// in; for the singleton `u = 1`, only the shortcut is used.
    fn cell_q(
        net: &Net,
        frame: &Frame,
        cell_lo: f64,
        cell_hi: f64,
    ) -> core::result::Result<CellQ, Failure> {
        if !(cell_lo.is_finite() && cell_hi.is_finite() && cell_lo <= cell_hi) {
            return Err(Failure::NotFinite("cell bounds"));
        }
        if !(cell_lo > 0.0 && cell_hi <= 1.0) {
            return Err(Failure::OutsideDomain {
                lo: cell_lo,
                hi: cell_hi,
            });
        }
        if cell_lo == cell_hi && cell_hi == 1.0 {
            let (px, py, pz) = endpoint_point(net, 2)?;
            return point_q(frame, px, py, pz);
        }

        let basis = quad_basis(Ivl::new(cell_lo, cell_hi))?;
        let mut homogeneous = [IZ; 4];
        for (alpha, cp) in basis.iter().zip(net.pts.iter()) {
            blend_control(&mut homogeneous, *alpha, *cp)?;
        }
        let (mut px, mut py, mut pz) = dehomog(homogeneous)?;
        if cell_hi == 1.0 {
            let (ex, ey, ez) = endpoint_point(net, 2)?;
            px = px.hull(ex);
            py = py.hull(ey);
            pz = pz.hull(ez);
        }
        point_q(frame, px, py, pz)
    }

    /// Diagnostic label only: it names the coordinate bound that left the requested
    /// box; it is not a proof of an "earliest operation".
    fn diagnostic_stage(cell: &CellQ, q_lower: f64, q_upper: f64) -> &'static str {
        if cell.q.hi > q_upper {
            "diagnostic: q = x/y upper (final direct division)"
        } else if cell.q.lo < q_lower {
            if cell.x.lo < 0.0 {
                "diagnostic: x = dot(P-C,X) lower (dehomog/subtract/dot)"
            } else {
                "diagnostic: q = x/y lower (final direct division)"
            }
        } else {
            "diagnostic: unclassified"
        }
    }

    /// Outward native-order bound of `q = x/y` over the closed sweep.  The split
    /// budget is counted in splits; the initial probe is one evaluation charged
    /// separately, and each accepted split adds exactly two evaluations.  A split
    /// is refused before it can overshoot, and a nonfinite/inverted target box is
    /// refused before the probe.
    fn bound_q(
        net: &Net,
        frame: &Frame,
        sweep_lo: f64,
        sweep_hi: f64,
        q_lower: f64,
        q_upper: f64,
        max_splits: usize,
    ) -> core::result::Result<Bound, Failure> {
        if !(sweep_lo.is_finite() && sweep_hi.is_finite()) {
            return Err(Failure::NotFinite("sweep bounds"));
        }
        if sweep_lo > sweep_hi {
            return Err(Failure::OutsideDomain {
                lo: sweep_lo,
                hi: sweep_hi,
            });
        }
        if !(q_lower.is_finite() && q_upper.is_finite() && q_lower <= q_upper) {
            return Err(Failure::BadTarget {
                lo: q_lower,
                hi: q_upper,
            });
        }

        let first = cell_q(net, frame, sweep_lo, sweep_hi)?;
        let mut cells: Vec<(f64, f64, CellQ)> = vec![(sweep_lo, sweep_hi, first)];
        let mut splits = 0usize;
        let mut evals = 1usize; // the initial probe is one evaluation.

        loop {
            let mut max_hi = 0usize;
            let mut min_lo = 0usize;
            for i in 1..cells.len() {
                if cells[i].2.q.hi > cells[max_hi].2.q.hi {
                    max_hi = i;
                }
                if cells[i].2.q.lo < cells[min_lo].2.q.lo {
                    min_lo = i;
                }
            }
            let upper_over = cells[max_hi].2.q.hi > q_upper;
            let lower_under = cells[min_lo].2.q.lo < q_lower;
            if !upper_over && !lower_under {
                let lo = cells
                    .iter()
                    .map(|cell| cell.2.q.lo)
                    .fold(f64::INFINITY, f64::min);
                let hi = cells
                    .iter()
                    .map(|cell| cell.2.q.hi)
                    .fold(f64::NEG_INFINITY, f64::max);
                if !(lo.is_finite() && hi.is_finite()) {
                    return Err(Failure::NotFinite("q hull"));
                }
                return Ok(Bound {
                    lo,
                    hi,
                    cells: cells.len(),
                    splits,
                    evals,
                });
            }

            let index = if upper_over { max_hi } else { min_lo };
            let (cell_lo, cell_hi, cell) = cells[index];
            let stage = diagnostic_stage(&cell, q_lower, q_upper);
            let mid = cell_lo + 0.5 * (cell_hi - cell_lo);
            if !(cell_lo < mid && mid < cell_hi) {
                return Err(Failure::SplitGap {
                    lo: cell_lo,
                    hi: cell_hi,
                    q_lo: cell.q.lo,
                    q_hi: cell.q.hi,
                    stage,
                });
            }
            if splits >= max_splits {
                return Err(Failure::Budget {
                    splits,
                    evals,
                    lo: cell_lo,
                    hi: cell_hi,
                    q_lo: cell.q.lo,
                    q_hi: cell.q.hi,
                    stage,
                });
            }
            let left = cell_q(net, frame, cell_lo, mid)?;
            let right = cell_q(net, frame, mid, cell_hi)?;
            cells[index] = (cell_lo, mid, left);
            cells.insert(index + 1, (mid, cell_hi, right));
            splits += 1;
            evals += 2;
        }
    }

    /// The archived actual BACK cone: stock `class_cylinder` frame/radius/height,
    /// reparameterised onto the patch natural domain `[0,1]^2`.
    pub(crate) fn archived_back_cone(k: &Kernel) -> Cone {
        let mut cone = Cone::new_bounded(
            Point3::new(fb(BACK_FRAME[0]), fb(BACK_FRAME[1]), fb(BACK_FRAME[2])),
            Vec3::new(fb(BACK_FRAME[3]), fb(BACK_FRAME[4]), fb(BACK_FRAME[5])),
            Vec3::new(fb(BACK_FRAME[6]), fb(BACK_FRAME[7]), fb(BACK_FRAME[8])),
            fb(BACK_RADIUS),
            fb(BACK_RADIUS),
            0.0,
            90.0,
            fb(BACK_HEIGHT),
            true,
            false,
            false,
        );
        cone.reparameterize(k, &Extent2d::from_bounds(0.0, 0.0, 1.0, 1.0))
            .unwrap();
        cone
    }

    /// Read the actual resident one-dimensional rational net and bind every stored
    /// bit to the archived polar net.  A changed/regenerated net is a refusal.
    fn resident_net(base: &BSplineCurve) -> core::result::Result<Net, Failure> {
        let Some(nurb) = base.nurb.as_ref() else {
            return Err(Failure::NetMismatch("resident net missing"));
        };
        if nurb.degree() != 2 || !nurb.is_rational() {
            return Err(Failure::NetMismatch("degree/rational"));
        }
        let knots = nurb.knots();
        if knots.len() != 6 {
            return Err(Failure::NetMismatch("knot count"));
        }
        let knot_bits: Vec<u64> = knots.iter().map(|x| x.to_bits()).collect();
        if knot_bits != POLAR_KNOTS.to_vec() {
            return Err(Failure::NetMismatch("knot bits"));
        }
        let cpts = nurb.cpts();
        if cpts.len() != 3 {
            return Err(Failure::NetMismatch("control count"));
        }
        let mut pts = [CPoint::default(); 3];
        for (i, cp) in cpts.iter().enumerate() {
            let bits = [
                cp.x.to_bits(),
                cp.y.to_bits(),
                cp.z.to_bits(),
                cp.w.to_bits(),
            ];
            if bits != POLAR_CP[i] {
                return Err(Failure::NetMismatch("control bits"));
            }
            if !(cp.x.is_finite() && cp.y.is_finite() && cp.z.is_finite() && cp.w.is_finite()) {
                return Err(Failure::NotFinite("control"));
            }
            if cp.z == NOZ || cp.w == NOW {
                return Err(Failure::Unsupported("missing control z/w"));
            }
            pts[i] = *cp;
        }
        let natural = base.natural_interval();
        if natural.min().to_bits() != 0 || natural.max().to_bits() != ONE_BITS {
            return Err(Failure::NetMismatch("natural interval"));
        }
        Ok(Net {
            knots: [
                fb(POLAR_KNOTS[0]),
                fb(POLAR_KNOTS[1]),
                fb(POLAR_KNOTS[2]),
                fb(POLAR_KNOTS[3]),
                fb(POLAR_KNOTS[4]),
                fb(POLAR_KNOTS[5]),
            ],
            pts,
        })
    }

    fn scalar_q(frame: &Frame, p: Point3) -> (f64, f64, f64) {
        let dx = p.x - frame.origin.x;
        let dy = p.y - frame.origin.y;
        let dz = p.z - frame.origin.z;
        let dot_x = (dx * frame.x_axis.x) + (dy * frame.x_axis.y) + (dz * frame.x_axis.z);
        let dot_y = (dx * frame.y_axis.x) + (dy * frame.y_axis.y) + (dz * frame.y_axis.z);
        let x = dot_x;
        let y = frame.ratio() * dot_y;
        (x, y, x / y)
    }

    fn assert_frame_bits(polar: &crate::curve::ellipse::p2::Ellipse) {
        let frame = polar.position();
        assert_eq!(polar.x_radius().to_bits(), POLAR_RX, "resident rx");
        assert_eq!(polar.y_radius().to_bits(), POLAR_RY, "resident ry");
        let origin = frame.origin();
        assert_eq!(
            [origin.x.to_bits(), origin.y.to_bits(), origin.z.to_bits()],
            POLAR_ORIGIN,
            "resident frame origin"
        );
        let x_axis = frame.x_axis();
        assert_eq!(
            [x_axis.x.to_bits(), x_axis.y.to_bits(), x_axis.z.to_bits()],
            POLAR_X_AXIS,
            "resident frame X"
        );
        let y_axis = frame.y_axis();
        assert_eq!(
            [y_axis.x.to_bits(), y_axis.y.to_bits(), y_axis.z.to_bits()],
            POLAR_Y_AXIS,
            "resident frame Y"
        );
    }

    /// The reviewed Inside-side q hull of the *passed* resident cone, reused by the
    /// checked-trig prototype.  Binding the proof to the evaluated cone (rather than
    /// rebuilding another) keeps it on the resident polar actually used.
    pub(crate) fn inside_q_hull(cone: &Cone) -> core::result::Result<(f64, f64), &'static str> {
        let polar = cone.rev().polar_curve().ok_or("resident polar missing")?;
        let base = polar.base();
        let net = resident_net(base).map_err(|_| "resident net mismatch")?;
        let frame = Frame {
            origin: polar.position().origin(),
            x_axis: polar.position().x_axis(),
            y_axis: polar.position().y_axis(),
            radius_x: polar.x_radius(),
            radius_y: polar.y_radius(),
        };
        let bound = bound_q(
            &net,
            &frame,
            fb(SWEEP_LO),
            fb(SWEEP_INSIDE_HI),
            0.0,
            Q_TARGET,
            SPLIT_BUDGET,
        )
        .map_err(|_| "reviewed q bound refused")?;
        Ok((bound.lo, bound.hi))
    }

    #[test]
    fn resident_back_polar_q_inside_side_is_nonnegative_and_within_target() {
        assert_eq!(Q_TARGET.to_bits(), Q_TARGET_BITS, "design target bits");

        // The archived replay context; the resident supports are then bit-bound.
        let k = Kernel {
            fixes: crate::kernel::UpstreamFixes::all(),
            ..Kernel::default()
        };
        let cone = archived_back_cone(&k);
        assert!(cone.canonical().swap_uv, "BACK natural u/v swap");
        assert!(!cone.canonical().inside_out, "BACK not inside-out");
        assert_eq!(
            cone.canonical().radius.to_bits(),
            BACK_RADIUS,
            "BACK radius"
        );
        assert_eq!(
            cone.canonical().semi_angle_deg.to_bits(),
            0,
            "BACK zero semi-angle"
        );

        let polar = cone
            .rev()
            .polar_curve()
            .expect("resident polar Ellipse of the sealed BACK cone");
        assert!(polar.circle, "resident polar is a circle");
        assert!(!polar.inside_out, "resident polar is not inside-out");
        assert_frame_bits(polar);
        assert_eq!(
            [
                polar.step_interval().min().to_bits(),
                polar.step_interval().max().to_bits()
            ],
            POLAR_STEP,
            "resident polar STEP interval"
        );

        let base = polar.base();
        let net = resident_net(base).expect("resident net bit-binds the archived polar net");
        assert_eq!(net.knots.len(), 6);
        let frame = Frame {
            origin: polar.position().origin(),
            x_axis: polar.position().x_axis(),
            y_axis: polar.position().y_axis(),
            radius_x: polar.x_radius(),
            radius_y: polar.y_radius(),
        };
        assert_eq!(frame.ratio().to_bits(), ONE_BITS, "rx/ry is exactly 1");

        // ---- native classes and adjacency, from the actual classifier used by
        // `PolarConversion::convert_to_polar_parameter` (`classify_point(..., EFF_ZERO)`).
        let nurb_ivl = base.natural_interval();
        let sweep_lo = fb(SWEEP_LO);
        let inside_hi = fb(SWEEP_INSIDE_HI);
        let end_band_lo = inside_hi.next_up();
        assert_eq!(
            end_band_lo.to_bits(),
            SWEEP_END_BAND_LO,
            "next_up adjacency"
        );
        assert_eq!(
            nurb_ivl.classify_point(sweep_lo, EFF_ZERO),
            ExtentPointType::Inside,
            "sweep low is native Inside"
        );
        assert_eq!(
            nurb_ivl.classify_point(inside_hi, EFF_ZERO),
            ExtentPointType::Inside,
            "outside-band endpoint ...dcd0 is native Inside"
        );
        assert_eq!(
            nurb_ivl.classify_point(end_band_lo, EFF_ZERO),
            ExtentPointType::End,
            "...dcd1 is native End"
        );
        assert!(0.0 < sweep_lo && sweep_lo < inside_hi && inside_hi < 1.0);

        // The reduced partition helper takes an ordered interior -> End-band path.
        // The supplied stations are the actual Inside side, the reviewed endpoint
        // ...dcd0, its End next_up ...dcd1, and the domain end 1.0; it returns the
        // certified adjacent Inside/End crossover and the adjacent End/Outside pair.
        let partition = cone
            .partition_ordered_terminal_band(
                &k,
                &[sweep_lo, inside_hi, end_band_lo, 1.0],
                PathDirection::Increasing,
                TerminalBand::End,
            )
            .expect("native partition helper returns the End-band crossover");
        assert_eq!(partition.band, TerminalBand::End);
        assert_eq!(partition.direction, PathDirection::Increasing);
        assert_eq!(partition.inner.low.to_bits(), SWEEP_INSIDE_HI);
        assert_eq!(partition.inner.high.to_bits(), SWEEP_END_BAND_LO);
        assert_eq!(partition.inner.low_class, ExtentPointType::Inside);
        assert_eq!(partition.inner.high_class, ExtentPointType::End);
        assert_eq!(partition.inner.high, partition.inner.low.next_up());
        let outside_boundary = 1.0_f64 + EFF_ZERO;
        assert_eq!(partition.outer.high, outside_boundary);
        assert_eq!(partition.outer.low, outside_boundary.next_down());
        assert_eq!(partition.outer.low_class, ExtentPointType::End);
        assert_eq!(partition.outer.high_class, ExtentPointType::Outside);
        assert_eq!(partition.outer.high, partition.outer.low.next_up());
        eprintln!(
            "[back-trig] native partition crossover inner=({:.17e},{:.17e}) outer=({:.17e},{:.17e})",
            partition.inner.low,
            partition.inner.high,
            partition.outer.low,
            partition.outer.high
        );

        // The End band's own conversion branch returns the STEP end directly and
        // never calls `evaluate_point`/`step_inversion`.
        let (end_angle, exact) = polar
            .polar_converter()
            .convert_to_polar_parameter(&k, polar, end_band_lo)
            .expect("native End conversion");
        assert!(exact, "native End conversion is exact");
        assert_eq!(end_angle.to_bits(), NINETY_BITS, "native End angle");
        eprintln!(
            "[back-trig] native classes: ...dcd0=Inside, ...dcd1=End(next_up); End angle={end_angle}"
        );

        // ---- target-box validation (new behavior; refused before any probe).
        assert!(matches!(
            bound_q(&net, &frame, sweep_lo, inside_hi, f64::NAN, Q_TARGET, 0),
            Err(Failure::BadTarget { .. })
        ));
        assert!(matches!(
            bound_q(&net, &frame, sweep_lo, inside_hi, Q_TARGET, -Q_TARGET, 0),
            Err(Failure::BadTarget { .. })
        ));

        // ---- split-budget refusal: zero splits still charges the initial probe and
        // refuses without a false bound or an overshoot.
        let red = bound_q(&net, &frame, sweep_lo, inside_hi, 0.0, Q_TARGET, 0);
        eprintln!("[back-trig] zero-split refusal: {red:?}");
        assert!(
            matches!(
                red,
                Err(Failure::Budget {
                    splits: 0,
                    evals: 1,
                    ..
                })
            ),
            "zero split budget refuses after the charged probe: {red:?}"
        );

        // ---- GREEN: the native Inside side (reviewed partition endpoint ...dcd0).
        let inside = bound_q(
            &net,
            &frame,
            sweep_lo,
            inside_hi,
            0.0,
            Q_TARGET,
            SPLIT_BUDGET,
        )
        .expect("outward native-order q bound on the reviewed Inside side");
        eprintln!(
            "[back-trig] inside q=[{:.17e},{:.17e}] cells={} splits={} evals={} target={:.17e}",
            inside.lo, inside.hi, inside.cells, inside.splits, inside.evals, Q_TARGET
        );
        assert!(
            inside.lo >= 0.0,
            "0 <= q on the Inside side; outward lower {:e}",
            inside.lo
        );
        assert!(
            inside.hi <= Q_TARGET,
            "safe Q bound {:e} <= target {:e}",
            inside.hi,
            Q_TARGET
        );

        // Native containment witnesses through the actual `crv_eval` evaluator.
        for t in [
            sweep_lo,
            sweep_lo + 0.25 * (inside_hi - sweep_lo),
            sweep_lo + 0.5 * (inside_hi - sweep_lo),
            sweep_lo + 0.75 * (inside_hi - sweep_lo),
            inside_hi,
        ] {
            let p = base.evaluate_point(t).expect("native polar point");
            let (x, _y, q) = scalar_q(&frame, p);
            assert!(x >= 0.0, "native x at t={t:.17e} is nonnegative: {x:e}");
            assert!(
                inside.lo <= q && q <= inside.hi,
                "native q {q:e} at t={t:.17e} outside [{:e},{:e}]",
                inside.lo,
                inside.hi
            );
        }

        // ---- Pre-atan2 hypothetical extension of the evaluate_point arithmetic into
        // the End band.  This is NOT a native End-band q claim: the native End branch
        // returns the STEP end without calling step_inversion.  The negative lower
        // bound only shows the enclosure cannot certify q >= 0 there.
        let hypothetical = bound_q(
            &net,
            &frame,
            sweep_lo,
            1.0,
            -Q_TARGET,
            Q_TARGET,
            SPLIT_BUDGET,
        )
        .expect("outward bound on the hypothetical pre-atan2 extension");
        eprintln!(
            "[back-trig] hypothetical pre-atan2 extension (not native End band) q=[{:.17e},{:.17e}] cells={} splits={} evals={}",
            hypothetical.lo, hypothetical.hi, hypothetical.cells, hypothetical.splits, hypothetical.evals
        );
        assert!(
            hypothetical.hi <= Q_TARGET,
            "hypothetical extension upper {:e} <= target {:e}",
            hypothetical.hi,
            Q_TARGET
        );
        assert!(
            hypothetical.lo >= -Q_TARGET,
            "hypothetical extension enclosure lower {:e} >= -target",
            hypothetical.lo
        );

        let hypothetical_nonneg = bound_q(
            &net,
            &frame,
            sweep_lo,
            1.0,
            0.0,
            Q_TARGET,
            NONNEG_SPLIT_BUDGET,
        );
        match hypothetical_nonneg {
            Err(Failure::SplitGap {
                lo,
                hi,
                q_lo,
                q_hi,
                stage,
            }) => {
                // Diagnostic only: the corrected native direct-division/endpoint order
                // reaches this last unsplittable binary64 cell.  It is not a q claim.
                assert_eq!(
                    lo.to_bits(),
                    0x3feffffffffffffe,
                    "diagnostic corrected terminal cell lo"
                );
                assert_eq!(
                    hi.to_bits(),
                    0x3fefffffffffffff,
                    "diagnostic corrected terminal cell hi"
                );
                eprintln!(
                    "[back-trig] hypothetical pre-atan2 nonnegative enclosure refuses at diagnostic terminal cell [{lo:.17e},{hi:.17e}] q=[{q_lo:.17e},{q_hi:.17e}] ({stage}); this is an enclosure limitation, not native q<0"
                );
            }
            other => panic!(
                "hypothetical pre-atan2 nonnegative enclosure must reach the diagnostic SplitGap, not certify: {other:?}"
            ),
        }

        // ---- Too-small target: the target is below a rigorous singleton lower bound
        // and below an actual native point, so the refusal is a proven target
        // violation, not merely a budget limitation.
        let too_small = 1.41421e-5;
        let singleton = cell_q(&net, &frame, sweep_lo, sweep_lo).expect("singleton low cell");
        let native_low = base.evaluate_point(sweep_lo).expect("native low point");
        let (_nx, _ny, native_low_q) = scalar_q(&frame, native_low);
        eprintln!(
            "[back-trig] too-small target {too_small:.17e}: singleton lower={:.17e} native={:.17e}",
            singleton.q.lo, native_low_q
        );
        assert!(
            singleton.q.lo > too_small,
            "singleton lower bound {:e} > target {:e}",
            singleton.q.lo,
            too_small
        );
        assert!(
            native_low_q > too_small,
            "native point q {native_low_q:e} > target {too_small:e}"
        );
        let forced = bound_q(
            &net,
            &frame,
            sweep_lo,
            inside_hi,
            0.0,
            too_small,
            SMALL_SPLIT_BUDGET,
        );
        eprintln!("[back-trig] below-target refusal: {forced:?}");
        assert!(
            matches!(
                forced,
                Err(Failure::SplitGap { .. } | Failure::Budget { .. })
            ),
            "a target below the proven singleton lower refuses: {forced:?}"
        );
    }
}
