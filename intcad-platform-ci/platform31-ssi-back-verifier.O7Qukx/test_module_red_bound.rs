// RED composed outward-bound control: cosine bound replaced by zero.
// Certified-path floating-point model (explicit preconditions):
// - IEEE-754 binary64, round-to-nearest-even, gradual underflow.
// - No FMA/contraction, no fast-math/reassociation; SSE2/NEON binary64 (x87
//   extended precision is excluded).
// - Every certified interval is an `Ivl` outward interval: each operation widens
//   by |x|*2.3e-16 + 1e-300, which encloses the binary64 RNE result.
// - No double-double, no Dekker splitter, no two_prod, no quick_two_sum in this
//   certified path; the budget is the derived outward interval width.
// - Coefficients are the actual f64 values enclosed as [c - 0.5ulp(c), c +
//   0.5ulp(c)]; the exact rational coefficient lies in that interval.
// - pi/2 is [HI+LO-RES, HI+LO+RES] with HI=0x3ff921fb54442d18,
//   LO=0x3c91a62633145c07 and the offline residual RES=1.5e-33.
// - atan q is exact 0 or q >= 1e-30 (otherwise refused); in the scalar checked
//   path |delta| is in [6.12e-17, 1.6e-5], and the band interval endpoints are
//   within the same guarded range, so powers through d^9 stay normal.  This is a
//   scalar-path magnitude guard, not a claim that an interval delta excludes zero.
// - rapid underflow of a nonzero quotient or a non-upward half-ulp is refused.
#[cfg(test)]
mod back_trig_rigor {
    #![allow(dead_code)]
    use super::*;
    use crate::blend::fillet_section::interval::round_up;
    use crate::geom::extent1d::ExtentPointType;
    use crate::math::{EFF_ZERO, EFF_ZERO_DEG};
    use crate::surface::cone::p1::Cone;

    #[derive(Debug, Clone, Copy, PartialEq)]
    struct Checked {
        value: f64,
        err: f64,
        iv: Ivl,
    }

    impl Checked {
        fn from_ivl(iv: Ivl) -> Self {
            let value = Ivl::mid(iv);
            let raw = (iv.hi - value).max(value - iv.lo).max(0.0);
            Checked {
                value,
                err: round_up(raw),
                iv,
            }
        }

        fn interval(self) -> Ivl {
            self.iv
        }

        fn contains(self, x: f64) -> bool {
            x >= self.iv.lo && x <= self.iv.hi
        }
    }

    #[derive(Debug, Clone, Copy, PartialEq)]
    struct CheckedSinCos {
        sin: Checked,
        cos: Checked,
    }

    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    enum Refusal {
        NotFinite,
        Unsupported(&'static str),
        OutOfRange(&'static str),
        Unknown(&'static str),
    }

    /// Monotone outward interval: every op rounds its two endpoints by exactly one
    /// `next_down`/`next_up`.  Unlike the relative-plus-floor `Ivl`, this padding is
    /// monotone even at adjacent inputs and has no 1e-300 floor.
    #[derive(Debug, Clone, Copy, PartialEq)]
    struct Ivl {
        lo: f64,
        hi: f64,
    }

    impl Ivl {
        const fn new(lo: f64, hi: f64) -> Self {
            Self { lo, hi }
        }

        fn checked(a: f64, b: f64) -> Self {
            if a.is_nan() || b.is_nan() {
                Self::whole()
            } else {
                Self::new(a.next_down(), b.next_up())
            }
        }

        const fn whole() -> Self {
            Self::new(f64::NEG_INFINITY, f64::INFINITY)
        }

        fn mid(self) -> f64 {
            0.5 * (self.lo + self.hi)
        }
    }

    impl From<f64> for Ivl {
        fn from(x: f64) -> Self {
            Self::new(x, x)
        }
    }

    impl core::ops::Add for Ivl {
        type Output = Self;
        fn add(self, b: Self) -> Self {
            Self::new((self.lo + b.lo).next_down(), (self.hi + b.hi).next_up())
        }
    }

    impl core::ops::Sub for Ivl {
        type Output = Self;
        fn sub(self, b: Self) -> Self {
            Self::new((self.lo - b.hi).next_down(), (self.hi - b.lo).next_up())
        }
    }

    impl core::ops::Mul for Ivl {
        type Output = Self;
        fn mul(self, b: Self) -> Self {
            let p = [
                self.lo * b.lo,
                self.lo * b.hi,
                self.hi * b.lo,
                self.hi * b.hi,
            ];
            if p.iter().any(|x| x.is_nan()) {
                return Self::whole();
            }
            let lo = p.iter().copied().fold(f64::INFINITY, f64::min);
            let hi = p.iter().copied().fold(f64::NEG_INFINITY, f64::max);
            Self::new(lo.next_down(), hi.next_up())
        }
    }

    impl core::ops::Div for Ivl {
        type Output = Self;
        fn div(self, b: Self) -> Self {
            if !(b.lo > 0.0 || b.hi < 0.0) {
                return Self::whole();
            }
            let q = [
                self.lo / b.lo,
                self.lo / b.hi,
                self.hi / b.lo,
                self.hi / b.hi,
            ];
            if q.iter().any(|x| x.is_nan()) {
                return Self::whole();
            }
            let lo = q.iter().copied().fold(f64::INFINITY, f64::min);
            let hi = q.iter().copied().fold(f64::NEG_INFINITY, f64::max);
            Self::new(lo.next_down(), hi.next_up())
        }
    }

    const PI: f64 = std::f64::consts::PI;
    const PI_2_HI: f64 = std::f64::consts::FRAC_PI_2;
    const PI_2_LO: f64 = f64::from_bits(0x3c91a62633145c07);
    const PI_2_RESIDUAL: f64 = 1.5e-33;
    const DEG_PER_RAD: f64 = 180.0 / PI;
    const Q_MAX: f64 = 1.41422e-5;
    const Q_MIN_NORMAL: f64 = 1.0e-30;
    const A_MIN_DEG: f64 = 89.9991;
    const A_MAX_DEG: f64 = 90.0;
    const ARG_MIN: f64 = f64::from_bits(0x3ff921eadbb128e8);
    const U_STAR: u64 = 0x3fcffffffffffffe;
    const U0_HI: u64 = 0x3fd000045f5b1e73;
    const SWEEP_LO: u64 = 0x3fefffeb074a770b;
    const SWEEP_INSIDE_HI: u64 = 0x3fefffffffffdcd0;
    const SWEEP_END_LO: u64 = 0x3fefffffffffdcd1;
    const BACK_RADIUS: u64 = 0x3f947ae147ae147b;
    const NINETY_BITS: u64 = 0x4056800000000000;

    const fn fb(bits: u64) -> f64 {
        f64::from_bits(bits)
    }

    // The exact pi/2 is HI+LO+residual.  HI+LO is not representable in one f64
    // (LO is below half an ulp of HI), so the sum's rounding is included explicitly.
    fn pi_2_ivl() -> Ivl {
        let half = 0.5 * ulp(PI_2_HI);
        Ivl::checked(
            PI_2_HI - PI_2_LO - PI_2_RESIDUAL - half,
            PI_2_HI + PI_2_LO + PI_2_RESIDUAL + half,
        )
    }

    // delta = arg - pi/2 = (arg - HI) - LO - residual.  On the guarded range
    // arg in [ARG_MIN, PI_2_HI] and PI_2_HI/2 < ARG_MIN, so arg-PI_2_HI is exact
    // by Sterbenz.  The low part -LO +/- RES is combined separately and
    // Ivl::checked rounds each endpoint outward; no single f64 HI+LO is formed,
    // so the a=90 singleton keeps absolute width ~1e-32.
    fn delta_from_arg(arg: Ivl) -> Ivl {
        let d_lo = arg.lo - PI_2_HI;
        let d_hi = arg.hi - PI_2_HI;
        Ivl::checked(
            d_lo - PI_2_LO - PI_2_RESIDUAL,
            d_hi - PI_2_LO + PI_2_RESIDUAL,
        )
    }

    fn ulp(x: f64) -> f64 {
        if x == 0.0 {
            return f64::MIN_POSITIVE;
        }
        let a = x.abs();
        f64::from_bits(a.to_bits() + 1) - a
    }

    // ONE shared interval-input policy for the scalar point path and the band
    // evaluation: a fixed uniform half-ulp bound (the half-ulp at Qmax, upward),
    // so every scalar q expansion is a subset of the band q input.
    fn q_half_ulp() -> f64 {
        round_up(0.5 * ulp(Q_MAX))
    }

    fn q_input_scalar(q: f64) -> Ivl {
        if q == 0.0 {
            Ivl::new(0.0, 0.0)
        } else {
            let e = q_half_ulp();
            Ivl::checked(q - e, q + e)
        }
    }

    fn q_input_band(lo: f64, hi: f64) -> Ivl {
        let e = q_half_ulp();
        Ivl::checked(lo - e, hi + e)
    }

    fn subset(a: Ivl, b: Ivl) -> bool {
        a.lo >= b.lo && a.hi <= b.hi
    }

    const TWO_M68: f64 = f64::from_bits(0x3bb0000000000000);

    fn ulp_abs(x: f64) -> f64 {
        let a = x.abs();
        if a == 0.0 {
            f64::MIN_POSITIVE
        } else {
            f64::from_bits(a.to_bits() + 1) - a
        }
    }

    fn atan_allow(x: Ivl, k: f64) -> f64 {
        if k == 0.0 {
            0.0
        } else {
            k * ulp_abs(x.lo.abs().max(x.hi.abs()))
        }
    }

    fn model_trig_allow(x: Ivl, k: f64) -> f64 {
        if k == 0.0 {
            0.0
        } else {
            let u = ulp_abs(x.lo.abs().max(x.hi.abs()));
            let floor = TWO_M68;
            k * if u > floor { u } else { floor }
        }
    }

    fn trig_allow(x: Ivl, k: f64) -> f64 {
        if k == 0.0 {
            0.0
        } else {
            let u = ulp_abs(x.lo.abs().max(x.hi.abs()));
            let floor = TWO_M68;
            k * if u > floor { u } else { floor }
        }
    }

    fn inflate(x: Ivl, a: f64) -> Ivl {
        if a == 0.0 {
            x
        } else {
            Ivl::checked(x.lo - a, x.hi + a)
        }
    }

    // Native order: step_inversion maps the angle through
    // contains_periodic_value (first branch: contained -> periodic_value = v;
    // extent1d.rs 490-492 and 815-824), then evaluate_step_into clamps if the
    // UV is outside anal_uv_domain with tolerance 0 (cone/p1.rs evaluate_step_into).
    fn clamp_step(angle: Ivl, dom: Extent1d) -> core::result::Result<Ivl, Refusal> {
        let zero = EFF_ZERO_DEG;
        if angle.lo < dom.min() - zero || angle.hi > dom.max() + zero {
            return Err(Refusal::Unknown(
                "clamp: angle outside the periodic-contains range",
            ));
        }
        let lo = if angle.lo > dom.max() {
            dom.max()
        } else {
            angle.lo.max(dom.min())
        };
        let hi = if angle.hi < dom.min() {
            dom.min()
        } else {
            angle.hi.min(dom.max())
        };
        if lo > hi {
            return Err(Refusal::Unknown("clamp: inverted effective interval"));
        }
        Ok(Ivl::new(lo, hi))
    }

    /// The exact rational coefficient is within 0.5 ulp of its f64 value.
    fn coeff_ivl(c: f64) -> Ivl {
        let e = 0.5 * ulp(c);
        Ivl::checked(c - e, c + e)
    }

    fn pow_ivl(x: Ivl, n: usize) -> Ivl {
        let mut p = Ivl::from(1.0);
        let mut i = 0;
        while i < n {
            p = p * x;
            i += 1;
        }
        p
    }

    fn abs_upper(x: Ivl) -> f64 {
        let a = x.lo.abs();
        let b = x.hi.abs();
        if a < b {
            b
        } else {
            a
        }
    }

    /// `atan(q)` over the whole q hull: `q - q^3/3 + q^5/5 - q^7/7` with coefficient
    /// intervals and the alternating remainder [0, |q|^9/9].
    fn atan_poly_q(q: Ivl) -> Ivl {
        let q3 = pow_ivl(q, 3);
        let q5 = pow_ivl(q, 5);
        let q7 = pow_ivl(q, 7);
        let q9 = pow_ivl(q, 9);
        let mut p = q - coeff_ivl(1.0 / 3.0) * q3;
        p = p + coeff_ivl(1.0 / 5.0) * q5;
        p = p - coeff_ivl(1.0 / 7.0) * q7;
        let rem_hi = round_up(abs_upper(q9) * coeff_ivl(1.0 / 9.0).hi);
        p + Ivl::checked(0.0, rem_hi)
    }

    /// `sin(arg)=cos(delta)`, `cos(arg)=-sin(delta)` over the whole `delta` hull, with
    /// coefficient intervals and the alternating remainders |d|^8/8!, |d|^9/9!.
    fn sin_cos_poly_delta(delta: Ivl) -> (Ivl, Ivl) {
        let d2 = pow_ivl(delta, 2);
        let d3 = pow_ivl(delta, 3);
        let d4 = pow_ivl(delta, 4);
        let d5 = pow_ivl(delta, 5);
        let d6 = pow_ivl(delta, 6);
        let d7 = pow_ivl(delta, 7);
        let d8 = pow_ivl(delta, 8);
        let d9 = pow_ivl(delta, 9);
        let mut sin_delta = delta - coeff_ivl(1.0 / 6.0) * d3;
        sin_delta = sin_delta + coeff_ivl(1.0 / 120.0) * d5;
        sin_delta = sin_delta - coeff_ivl(1.0 / 5040.0) * d7;
        let mut cos_delta = Ivl::from(1.0) - coeff_ivl(0.5) * d2;
        cos_delta = cos_delta + coeff_ivl(1.0 / 24.0) * d4;
        cos_delta = cos_delta - coeff_ivl(1.0 / 720.0) * d6;
        let rem_s = round_up(abs_upper(d9) * coeff_ivl(1.0 / 362_880.0).hi);
        let rem_c = round_up(abs_upper(d8) * coeff_ivl(1.0 / 40_320.0).hi);
        let sin_delta = sin_delta + Ivl::checked(-rem_s, rem_s);
        let cos_delta = cos_delta + Ivl::checked(-rem_c, rem_c);
        let cos_ivl = Ivl::new(-sin_delta.hi, -sin_delta.lo);
        (cos_delta, cos_ivl)
    }

    /// `atan2_near_quarter(y,x)` = pi/2 - atan(x/y), x>=0, y>0, 0<=x/y<=Qmax.
    fn atan2_near_quarter(y: f64, x: f64) -> core::result::Result<Checked, Refusal> {
        if !(y.is_finite() && x.is_finite()) {
            return Err(Refusal::NotFinite);
        }
        if y <= 0.0 {
            return Err(Refusal::Unsupported(
                "atan2_near_quarter: finite y > 0 is required",
            ));
        }
        if x < 0.0 {
            return Err(Refusal::Unsupported(
                "atan2_near_quarter: negative nonzero x is refused before division",
            ));
        }
        let q = x / y;
        if !q.is_finite() {
            return Err(Refusal::NotFinite);
        }
        if !(0.0..=Q_MAX).contains(&q) {
            return Err(Refusal::OutOfRange(
                "atan2_near_quarter: q outside proven [0, Qmax]",
            ));
        }
        if q == 0.0 {
            if x != 0.0 {
                return Err(Refusal::OutOfRange(
                    "atan2_near_quarter: nonzero x rounded to zero q",
                ));
            }
            return Ok(Checked::from_ivl(pi_2_ivl() - atan_poly_q(Ivl::from(0.0))));
        }
        if q < Q_MIN_NORMAL {
            return Err(Refusal::OutOfRange(
                "atan2_near_quarter: q below underflow/normal-magnitude guard",
            ));
        }
        let q_ivl = q_input_scalar(q);
        if !(q_ivl.lo.is_finite() && q_ivl.hi.is_finite()) {
            return Err(Refusal::NotFinite);
        }
        Ok(Checked::from_ivl(pi_2_ivl() - atan_poly_q(q_ivl)))
    }

    /// `sin_cos_near_quarter(arg)`, arg native fl(fl(a*PI)/180), a in [89.9991, 90].
    fn sin_cos_near_quarter(arg: f64) -> core::result::Result<CheckedSinCos, Refusal> {
        if !arg.is_finite() {
            return Err(Refusal::NotFinite);
        }
        if !(ARG_MIN..=PI_2_HI).contains(&arg) {
            return Err(Refusal::OutOfRange(
                "sin_cos_near_quarter: arg outside proven [arg(89.9991), pi/2]",
            ));
        }
        let delta = delta_from_arg(Ivl::from(arg));
        let (sin_ivl, cos_ivl) = sin_cos_poly_delta(delta);
        Ok(CheckedSinCos {
            sin: Checked::from_ivl(sin_ivl),
            cos: Checked::from_ivl(cos_ivl),
        })
    }

    fn tan_zero_taper(semi_angle_deg: f64) -> core::result::Result<Checked, Refusal> {
        if semi_angle_deg.to_bits() == 0x0000_0000_0000_0000 {
            Ok(Checked {
                value: 0.0,
                err: 0.0,
                iv: Ivl::new(0.0, 0.0),
            })
        } else {
            Err(Refusal::Unsupported(
                "tan_zero_taper: nonzero taper is refused",
            ))
        }
    }

    // ---- composition over the whole span ------------------------------------
    #[derive(Debug, Clone, Copy, PartialEq)]
    struct XyzBox {
        x: Ivl,
        y: Ivl,
        z: Ivl,
    }

    impl XyzBox {
        fn widths(self) -> [f64; 3] {
            [
                self.x.hi - self.x.lo,
                self.y.hi - self.y.lo,
                self.z.hi - self.z.lo,
            ]
        }

        fn contains(self, p: Point3) -> bool {
            p.x >= self.x.lo
                && p.x <= self.x.hi
                && p.y >= self.y.lo
                && p.y <= self.y.hi
                && p.z >= self.z.lo
                && p.z <= self.z.hi
        }

        fn excess(self, p: Point3) -> f64 {
            let ex = (self.x.lo - p.x).max(p.x - self.x.hi).max(0.0);
            let ey = (self.y.lo - p.y).max(p.y - self.y.hi).max(0.0);
            let ez = (self.z.lo - p.z).max(p.z - self.z.hi).max(0.0);
            ex.max(ey).max(ez)
        }
    }

    fn periodic_identity(
        polar: &crate::curve::ellipse::p2::Ellipse,
        angle_deg: Ivl,
    ) -> core::result::Result<Ivl, Refusal> {
        let domain = polar.step_interval();
        let zero = EFF_ZERO_DEG;
        // Extent1d::contains_value (extent1d.rs:490-492) is
        // v >= min-zero && v <= max+zero; the hull inequality proves it for every
        // v.  Extent1d::contains_periodic_value (extent1d.rs:815-824) then takes
        // its first branch and returns `periodic_value = v` unchanged.
        if angle_deg.lo < domain.min() - zero || angle_deg.hi > domain.max() + zero {
            return Err(Refusal::Unknown(
                "periodic mapping: contains_value fails on the hull",
            ));
        }
        // Ellipse seam-to-min conjunct (ellipse/p2.rs around 1320-1328) requires
        // domain length 360; the BACK STEP domain is 90.
        if (domain.length() - 360.0).abs() <= EFF_ZERO_DEG {
            return Err(Refusal::Unknown(
                "periodic mapping: ellipse 360 seam conjunct could be taken",
            ));
        }
        Ok(angle_deg)
    }

    /// The separate `PolarConversion` table seam (ellipse/p1.rs around 295-340):
    /// both move flags are false for the whole band hull, so `is_closed_base` is
    /// short-circuited and no +/-360 move occurs.
    fn table_seam_false(
        polar: &crate::curve::ellipse::p2::Ellipse,
        nurbs_hull: Ivl,
        angle_hull: Ivl,
    ) -> core::result::Result<(), Refusal> {
        if polar.inside_out {
            return Err(Refusal::Unknown(
                "PolarConversion seam: inside-out table not modeled",
            ));
        }
        let table = polar.polar_converter();
        let knots = table.natural_knots();
        let angles = table.angles();
        let (Some(&k0), Some(&k1), Some(&a0), Some(&a1)) =
            (knots.first(), knots.last(), angles.first(), angles.last())
        else {
            return Err(Refusal::Unknown("PolarConversion seam: table shape"));
        };
        if knots.len() != 2
            || angles.len() != 2
            || k0.to_bits() != 0
            || k1.to_bits() != 0x3ff0_0000_0000_0000
            || a0.to_bits() != 0
            || a1.to_bits() != NINETY_BITS
        {
            return Err(Refusal::Unknown(
                "PolarConversion seam: unexpected natural_knots/angles",
            ));
        }
        let scaled_zero = (k1 - k0) / 360.0 * EFF_ZERO_DEG;
        // move_to_min needs same(nurbs, k0, scaled_zero) for some band v; the
        // hull is entirely above k0+scaled_zero, so that conjunct is false.
        if nurbs_hull.lo <= k0 + scaled_zero {
            return Err(Refusal::Unknown(
                "PolarConversion seam: move_to_min not discharged",
            ));
        }
        // move_to_max needs same(angle, a0, EFF_ZERO_DEG) for some band angle;
        // the hull is entirely above a0+EFF_ZERO_DEG, so that conjunct is false.
        if angle_hull.lo <= a0 + EFF_ZERO_DEG {
            return Err(Refusal::Unknown(
                "PolarConversion seam: move_to_max not discharged",
            ));
        }
        Ok(())
    }

    fn linear_height_interval(cone: &Cone, u: Ivl) -> core::result::Result<Ivl, Refusal> {
        if !cone
            .rev()
            .is_bounded()
            .map_err(|_| Refusal::Unknown("generator: is_bounded failed"))?
        {
            return Err(Refusal::Unknown(
                "generator: unbounded map branch not modeled",
            ));
        }
        let step_v = cone.rev().anal_uv_domain.v_interval();
        let nurb_u = cone.rev().base().natural_uv_domain().u_interval();
        if !(step_v.length() > 0.0 && nurb_u.length() > 0.0) {
            return Err(Refusal::Unsupported("degenerate generator domain"));
        }
        let fraction = (u - Ivl::from(nurb_u.min())) / Ivl::from(nurb_u.length());
        let height = Ivl::from(step_v.min()) + fraction * Ivl::from(step_v.length());
        if !(height.lo.is_finite() && height.hi.is_finite()) {
            return Err(Refusal::NotFinite);
        }
        if height.lo < step_v.min() || height.hi > step_v.max() {
            return Err(Refusal::Unknown(
                "generator: linear height outside STEP v domain",
            ));
        }
        Ok(height)
    }

    fn linear_height(cone: &Cone) -> core::result::Result<Ivl, Refusal> {
        linear_height_interval(cone, Ivl::new(fb(U_STAR), fb(U0_HI)))
    }

    fn linear_height_at(cone: &Cone, u: f64) -> core::result::Result<Ivl, Refusal> {
        linear_height_interval(cone, Ivl::from(u))
    }

    fn radius_zero_taper(cone: &Cone, height: Ivl) -> core::result::Result<Ivl, Refusal> {
        let tan = tan_zero_taper(cone.canonical().semi_angle_deg)?;
        let base = cone.canonical().radius;
        if !(base.is_finite() && base > 0.0) {
            return Err(Refusal::Unknown(
                "radius: base radius is not finite positive",
            ));
        }
        if !(height.lo.is_finite() && height.hi.is_finite()) || height.lo < 0.0 {
            return Err(Refusal::Unknown("radius: height is not finite nonnegative"));
        }
        if tan.value.to_bits() != 0 || tan.err != 0.0 {
            return Err(Refusal::Unknown("radius: tan(+0) is not exact"));
        }
        // tan=+0, +0*height=+0, base+0=base: radius is exactly base_radius.
        Ok(Ivl::from(base))
    }

    fn sin_cos_from_degrees(angle_deg: Ivl) -> core::result::Result<(Ivl, Ivl), Refusal> {
        if !(angle_deg.lo.is_finite() && angle_deg.hi.is_finite()) {
            return Err(Refusal::NotFinite);
        }
        if !(A_MIN_DEG..=A_MAX_DEG).contains(&angle_deg.lo)
            || !(A_MIN_DEG..=A_MAX_DEG).contains(&angle_deg.hi)
        {
            return Err(Refusal::Unknown(
                "sin/cos: angle outside proven [89.9991, 90]",
            ));
        }
        let arg = (angle_deg * Ivl::from(PI)) / Ivl::from(180.0);
        let delta = delta_from_arg(arg);
        let (sin_ivl, _cos_ivl) = sin_cos_poly_delta(delta);
        // RED composed outward-bound mutation: drop the cosine bound.
        Ok((sin_ivl, Ivl::from(0.0)))
    }

    fn position_from_stages(
        cone: &Cone,
        sin_u: Ivl,
        cos_u: Ivl,
        r: Ivl,
        height: Ivl,
    ) -> core::result::Result<XyzBox, Refusal> {
        let frame = cone.rev().position();
        let o = frame.origin();
        let x_axis = frame.x_axis();
        let y_axis = frame.y_axis();
        let z_axis = frame.z_axis();
        let term_x = cos_u * Ivl::from(x_axis.x) + sin_u * Ivl::from(y_axis.x);
        let term_y = cos_u * Ivl::from(x_axis.y) + sin_u * Ivl::from(y_axis.y);
        let term_z = cos_u * Ivl::from(x_axis.z) + sin_u * Ivl::from(y_axis.z);
        let radial_x = r * term_x;
        let radial_y = r * term_y;
        let radial_z = r * term_z;
        let vx = height * Ivl::from(z_axis.x);
        let vy = height * Ivl::from(z_axis.y);
        let vz = height * Ivl::from(z_axis.z);
        let x = (Ivl::from(o.x) + radial_x) + vx;
        let y = (Ivl::from(o.y) + radial_y) + vy;
        let z = (Ivl::from(o.z) + radial_z) + vz;
        if !(x.lo.is_finite()
            && x.hi.is_finite()
            && y.lo.is_finite()
            && y.hi.is_finite()
            && z.lo.is_finite()
            && z.hi.is_finite())
        {
            return Err(Refusal::NotFinite);
        }
        Ok(XyzBox { x, y, z })
    }

    fn position_box(
        cone: &Cone,
        angle_deg: Ivl,
        height: Ivl,
    ) -> core::result::Result<XyzBox, Refusal> {
        let (sin_u, cos_u) = sin_cos_from_degrees(angle_deg)?;
        let r = radius_zero_taper(cone, height)?;
        position_from_stages(cone, sin_u, cos_u, r, height)
    }

    #[derive(Debug, Clone, Copy, PartialEq)]
    struct BandEnclosure {
        q: Option<Ivl>,
        atan: Option<Ivl>,
        q_hull: Option<Ivl>,
        angle_rad: Ivl,
        angle_deg: Ivl,
        sin: Ivl,
        cos: Ivl,
        radius: Ivl,
        height: Ivl,
        xyz: XyzBox,
        k: f64,
    }

    #[derive(Debug, Clone, Copy, PartialEq)]
    struct PointEnclosure {
        point: Point3,
        q: Option<Ivl>,
        atan: Option<Ivl>,
        angle_rad: Ivl,
        angle_deg: Ivl,
        sin: Ivl,
        cos: Ivl,
        radius: Ivl,
        height: Ivl,
        xyz: XyzBox,
        end: bool,
    }

    fn inside_band(
        cone: &Cone,
        q_lo: f64,
        q_hi: f64,
        k: f64,
    ) -> core::result::Result<BandEnclosure, Refusal> {
        if !(0.0..=Q_MAX).contains(&q_lo) || !(0.0..=Q_MAX).contains(&q_hi) || q_lo > q_hi {
            return Err(Refusal::OutOfRange(
                "inside_band: q hull outside proven [0, Qmax]",
            ));
        }
        let q_hull = Ivl::new(q_lo, q_hi);
        let q_ivl = q_input_band(q_lo, q_hi);
        let atan0 = atan_poly_q(q_ivl);
        let atan = inflate(atan0, atan_allow(atan0, k));
        let angle_rad0 = pi_2_ivl() - atan;
        let angle_rad = inflate(angle_rad0, atan_allow(angle_rad0, k));
        if angle_rad.lo <= 0.0 {
            return Err(Refusal::Unknown(
                "inside_band: +TWO_PI branch could be taken",
            ));
        }
        let angle_deg = angle_rad * Ivl::from(DEG_PER_RAD);
        let polar = cone
            .rev()
            .polar_curve()
            .ok_or(Refusal::Unsupported("inside_band: no resident polar curve"))?;
        table_seam_false(
            polar,
            Ivl::new(fb(SWEEP_LO), fb(SWEEP_INSIDE_HI)),
            angle_deg,
        )?;
        let mapped = periodic_identity(polar, angle_deg)?;
        let dom = cone.rev().anal_uv_domain;
        let clamped = clamp_step(mapped, dom.u_interval())?;
        let height = linear_height(cone)?;
        let radius = radius_zero_taper(cone, height)?;
        if clamped.lo < dom.min().x
            || clamped.hi > dom.max().x
            || height.lo < dom.min().y
            || height.hi > dom.max().y
        {
            return Err(Refusal::Unknown(
                "inside_band: STEP domain containment not proven",
            ));
        }
        let (sin0, cos0) = sin_cos_from_degrees(clamped)?;
        let sin = inflate(sin0, trig_allow(sin0, k));
        let cos = inflate(cos0, trig_allow(cos0, k));
        let xyz = position_from_stages(cone, sin, cos, radius, height)?;
        Ok(BandEnclosure {
            q: Some(q_ivl),
            atan: Some(atan),
            q_hull: Some(q_hull),
            angle_rad,
            angle_deg: clamped,
            sin,
            cos,
            radius,
            height,
            xyz,
            k,
        })
    }

    fn inside_xyz_box(cone: &Cone, q_lo: f64, q_hi: f64) -> core::result::Result<XyzBox, Refusal> {
        Ok(inside_band(cone, q_lo, q_hi, 0.0)?.xyz)
    }

    fn end_band(
        k: &Kernel,
        cone: &Cone,
        k_pow: f64,
    ) -> core::result::Result<BandEnclosure, Refusal> {
        let polar = cone
            .rev()
            .polar_curve()
            .ok_or(Refusal::Unsupported("end_band: no resident polar curve"))?;
        let natural = polar.base().natural_interval();
        let inside_hi = fb(SWEEP_INSIDE_HI);
        let end_lo = inside_hi.next_up();
        let tol = EFF_ZERO;
        // Classification argument: the support is bit-bound [0,1] and the
        // distance-to-end 1-v is monotone.  Far from Start, 1-v > tol up to
        // ...dcd0 (Inside) and 1-v <= tol from ...dcd1 = ...dcd0.next_up() (End);
        // these adjacent bit-bound checks establish both bands.
        if !(1.0 - inside_hi > tol && inside_hi > tol) {
            return Err(Refusal::Unknown(
                "end_band: Inside bit-bound classification not proven",
            ));
        }
        if !(1.0 - end_lo <= tol && end_lo > tol) {
            return Err(Refusal::Unknown(
                "end_band: End bit-bound classification not proven",
            ));
        }
        if end_lo.to_bits() != SWEEP_END_LO
            || natural.classify_point(inside_hi, EFF_ZERO) != ExtentPointType::Inside
            || natural.classify_point(end_lo, EFF_ZERO) != ExtentPointType::End
        {
            return Err(Refusal::Unknown(
                "end_band: adjacent Inside/End classification not proven",
            ));
        }
        let step = polar.step_interval();
        if step.max().to_bits() != NINETY_BITS {
            return Err(Refusal::Unknown(
                "end_band: STEP end is not the proven 90 degrees",
            ));
        }
        let angle = polar
            .convert_t_from_nurbs_to_step(k, end_lo)
            .map_err(|_| Refusal::Unknown("end_band: End conversion failed"))?;
        if angle.to_bits() != NINETY_BITS {
            return Err(Refusal::Unknown(
                "end_band: End conversion is not exactly 90 degrees",
            ));
        }
        let angle_deg = Ivl::from(angle);
        table_seam_false(polar, Ivl::new(end_lo, 1.0), angle_deg)?;
        let height = linear_height(cone)?;
        let radius = radius_zero_taper(cone, height)?;
        let dom = cone.rev().anal_uv_domain;
        if angle_deg.lo < dom.min().x
            || angle_deg.hi > dom.max().x
            || height.lo < dom.min().y
            || height.hi > dom.max().y
        {
            return Err(Refusal::Unknown(
                "end_band: STEP domain containment not proven",
            ));
        }
        let (sin0, cos0) = sin_cos_from_degrees(angle_deg)?;
        let sin = inflate(sin0, trig_allow(sin0, k_pow));
        let cos = inflate(cos0, trig_allow(cos0, k_pow));
        let xyz = position_from_stages(cone, sin, cos, radius, height)?;
        Ok(BandEnclosure {
            q: None,
            atan: None,
            q_hull: None,
            angle_rad: pi_2_ivl(),
            angle_deg,
            sin,
            cos,
            radius,
            height,
            xyz,
            k: k_pow,
        })
    }

    fn end_band_xyz_box(k: &Kernel, cone: &Cone) -> core::result::Result<XyzBox, Refusal> {
        Ok(end_band(k, cone, 0.0)?.xyz)
    }

    fn band_is_end(v: f64) -> core::result::Result<bool, Refusal> {
        let tol = EFF_ZERO;
        let inside_hi = fb(SWEEP_INSIDE_HI);
        let end_lo = inside_hi.next_up();
        if fb(SWEEP_LO) <= tol {
            return Err(Refusal::Unknown(
                "classification: Start distance not proven",
            ));
        }
        if !(1.0 - inside_hi > tol && inside_hi > tol) {
            return Err(Refusal::Unknown(
                "classification: Inside bit-bound not proven",
            ));
        }
        if !(1.0 - end_lo <= tol && end_lo > tol) {
            return Err(Refusal::Unknown("classification: End bit-bound not proven"));
        }
        if v >= fb(SWEEP_LO) && v <= inside_hi && 1.0 - v > tol && v > tol {
            Ok(false)
        } else if v >= end_lo && v <= 1.0 && 1.0 - v <= tol && v > tol {
            Ok(true)
        } else {
            Err(Refusal::Unknown(
                "classification: UV outside the two certified bands",
            ))
        }
    }

    fn scalar_position(cone: &Cone, r: f64, cos_u: f64, sin_u: f64, height: f64) -> Point3 {
        let frame = cone.rev().position();
        let o = frame.origin();
        let x_axis = frame.x_axis();
        let y_axis = frame.y_axis();
        let z_axis = frame.z_axis();
        o + r * (cos_u * x_axis + sin_u * y_axis) + height * z_axis
    }

    fn point_enclosure(
        cone: &Cone,
        inside: &BandEnclosure,
        end: &BandEnclosure,
        u: f64,
        v: f64,
        k_point: f64,
    ) -> core::result::Result<PointEnclosure, Refusal> {
        if !(fb(U_STAR) <= u && u <= fb(U0_HI)) {
            return Err(Refusal::Unknown(
                "point: generator u outside certified [u*, u0]",
            ));
        }
        let polar = cone
            .rev()
            .polar_curve()
            .ok_or(Refusal::Unsupported("point: no resident polar curve"))?;
        let end_band_selected = band_is_end(v)?;
        let band = if end_band_selected { end } else { inside };
        if k_point != band.k {
            return Err(Refusal::Unknown("point k mismatch"));
        }
        let height_pt = linear_height_at(cone, u)?;
        let radius_pt = radius_zero_taper(cone, height_pt)?;
        let dom = cone.rev().anal_uv_domain;

        let (q_opt, atan_opt, angle_rad_pt, angle_deg_pt, sin_pt, cos_pt) = if end_band_selected {
            let angle_deg = Ivl::from(90.0);
            table_seam_false(polar, Ivl::from(v), angle_deg)?;
            let (sin0, cos0) = sin_cos_from_degrees(angle_deg)?;
            let sin = inflate(sin0, trig_allow(sin0, k_point));
            let cos = inflate(cos0, trig_allow(cos0, k_point));
            (None, None, pi_2_ivl(), angle_deg, sin, cos)
        } else {
            let p = polar
                .base()
                .evaluate_point(v)
                .map_err(|_| Refusal::Unknown("point: polar evaluation failed"))?;
            let frame = polar.position();
            let c = frame.origin();
            let xa = frame.x_axis();
            let ya = frame.y_axis();
            let ratio = polar.x_radius() / polar.y_radius();
            let dx = (p.x - c.x) * xa.x + (p.y - c.y) * xa.y + (p.z - c.z) * xa.z;
            let dy = (p.x - c.x) * ya.x + (p.y - c.y) * ya.y + (p.z - c.z) * ya.z;
            let y = ratio * dy;
            if y <= 0.0 {
                return Err(Refusal::Unknown("point: nonpositive atan denominator"));
            }
            let q_scalar = dx / y;
            if !q_scalar.is_finite() || !(0.0..=Q_MAX).contains(&q_scalar) {
                return Err(Refusal::Unknown(
                    "point: scalar q outside the certified hull",
                ));
            }
            let q_hull = inside
                .q_hull
                .ok_or(Refusal::Unknown("point: missing q hull"))?;
            if q_scalar < q_hull.lo || q_scalar > q_hull.hi {
                return Err(Refusal::Unknown(
                    "point: scalar q outside the reviewed q hull",
                ));
            }
            let q_pt = q_input_scalar(q_scalar);
            let atan0 = atan_poly_q(q_pt);
            let atan = inflate(atan0, atan_allow(atan0, k_point));
            let angle_rad0 = pi_2_ivl() - atan;
            let angle_rad = inflate(angle_rad0, atan_allow(angle_rad0, k_point));
            let angle_deg = angle_rad * Ivl::from(DEG_PER_RAD);
            table_seam_false(polar, Ivl::from(v), angle_deg)?;
            let mapped = periodic_identity(polar, angle_deg)?;
            let clamped = clamp_step(mapped, dom.u_interval())?;
            let (sin0, cos0) = sin_cos_from_degrees(clamped)?;
            let sin = inflate(sin0, trig_allow(sin0, k_point));
            let cos = inflate(cos0, trig_allow(cos0, k_point));
            (Some(q_pt), Some(atan), angle_rad, clamped, sin, cos)
        };

        if let (Some(q), Some(qb)) = (q_opt, band.q) {
            if !subset(q, qb) {
                return Err(Refusal::Unknown("point q policy inclusion"));
            }
        }
        if let (Some(a), Some(ab)) = (atan_opt, band.atan) {
            if !subset(a, ab) {
                return Err(Refusal::Unknown("point atan stage inclusion"));
            }
        }
        if !subset(angle_rad_pt, band.angle_rad) {
            return Err(Refusal::Unknown("point angle_rad stage inclusion"));
        }
        if !subset(angle_deg_pt, band.angle_deg) {
            return Err(Refusal::Unknown("point angle_deg stage inclusion"));
        }
        if !subset(sin_pt, band.sin) {
            return Err(Refusal::Unknown("point sin stage inclusion"));
        }
        if !subset(cos_pt, band.cos) {
            return Err(Refusal::Unknown("point cos stage inclusion"));
        }
        if !subset(height_pt, band.height) {
            return Err(Refusal::Unknown("point height stage inclusion"));
        }
        if !subset(radius_pt, band.radius) {
            return Err(Refusal::Unknown("point radius stage inclusion"));
        }
        let xyz_pt = position_from_stages(cone, sin_pt, cos_pt, radius_pt, height_pt)?;
        if !subset(xyz_pt.x, band.xyz.x)
            || !subset(xyz_pt.y, band.xyz.y)
            || !subset(xyz_pt.z, band.xyz.z)
        {
            return Err(Refusal::Unknown("point xyz stage inclusion"));
        }
        let point = scalar_position(
            cone,
            radius_pt.mid(),
            cos_pt.mid(),
            sin_pt.mid(),
            height_pt.mid(),
        );
        if !xyz_pt.contains(point) {
            return Err(Refusal::Unknown(
                "point: midpoint outside its per-input xyz interval",
            ));
        }
        if !band.xyz.contains(point) {
            return Err(Refusal::Unknown("point: midpoint outside the band box"));
        }
        Ok(PointEnclosure {
            point,
            q: q_opt,
            atan: atan_opt,
            angle_rad: angle_rad_pt,
            angle_deg: angle_deg_pt,
            sin: sin_pt,
            cos: cos_pt,
            radius: radius_pt,
            height: height_pt,
            xyz: xyz_pt,
            end: end_band_selected,
        })
    }

    // Runtime-witness helper: the unchanged std-backed point must lie in the
    // K-inflated per-input XYZ interval; otherwise typed refusal.
    fn witness_std(
        cone: &Cone,
        inside: &BandEnclosure,
        end: &BandEnclosure,
        u: f64,
        v: f64,
        k: f64,
        std_point: Point3,
    ) -> core::result::Result<Point3, Refusal> {
        let pt = point_enclosure(cone, inside, end, u, v, k)?;
        if pt.xyz.contains(std_point) {
            Ok(pt.point)
        } else {
            Err(Refusal::Unknown(
                "std point outside K-inflated per-input interval",
            ))
        }
    }

    fn ordered_key(x: f64) -> i64 {
        let i = x.to_bits() as i64;
        if i < 0 {
            i64::MIN - i
        } else {
            i
        }
    }

    fn ulp_diff(a: f64, b: f64) -> u64 {
        // Bit distance across zero or from an exact zero is not an ulp count
        // (the exponent field changes); report those cases as 0 and use max_abs.
        if a == 0.0 || b == 0.0 || a.is_sign_negative() != b.is_sign_negative() {
            0
        } else {
            (ordered_key(a) - ordered_key(b)).unsigned_abs()
        }
    }

    #[derive(Default)]
    struct TrigStats {
        samples: usize,
        max_ulp: u64,
        inside: usize,
    }

    impl TrigStats {
        fn record(&mut self, checked: Checked, std_value: f64) {
            self.samples += 1;
            self.max_ulp = self.max_ulp.max(ulp_diff(checked.value, std_value));
            if checked.contains(std_value) {
                self.inside += 1;
            }
        }
    }

    fn native_arg(degrees: f64) -> f64 {
        (degrees * PI) / 180.0
    }

    fn archived_generator_and_sweep() -> (f64, f64, f64, f64) {
        (fb(U_STAR), fb(U0_HI), fb(SWEEP_LO), fb(SWEEP_INSIDE_HI))
    }

    #[test]
    fn checked_trig_whole_span_enclosure_and_native_order_composition() {
        // ---- constants vs offline high precision ----------------------------
        assert_eq!(PI_2_HI.to_bits(), 0x3ff921fb54442d18, "pi/2 hi bits");
        assert_eq!(PI_2_LO.to_bits(), 0x3c91a62633145c07, "pi/2 lo bits");
        let residual_bound = 2.0e-33_f64;
        assert!(
            PI_2_RESIDUAL < residual_bound,
            "pi/2 dd residual below bound"
        );
        assert_eq!(ARG_MIN.to_bits(), 0x3ff921eadbb128e8, "arg(89.9991) bits");

        // ---- guards / refusals ---------------------------------------------
        assert!(matches!(
            atan2_near_quarter(0.0, 1.0),
            Err(Refusal::Unsupported(_))
        ));
        assert!(matches!(
            atan2_near_quarter(-1.0, 1.0),
            Err(Refusal::Unsupported(_))
        ));
        assert!(matches!(
            atan2_near_quarter(1.0, -1.0e-12),
            Err(Refusal::Unsupported(_))
        ));
        assert!(matches!(
            atan2_near_quarter(1.0, 2.0e-5),
            Err(Refusal::OutOfRange(_))
        ));
        // positive x whose quotient rounds to zero must refuse, not get zero error
        assert!(matches!(
            atan2_near_quarter(1.0e308, 1.0e-300),
            Err(Refusal::OutOfRange(_))
        ));
        // positive q below the 1e-30 underflow/normal-magnitude floor must refuse
        assert!(matches!(
            atan2_near_quarter(1.0, 1.0e-40),
            Err(Refusal::OutOfRange(_))
        ));
        assert!(matches!(
            atan2_near_quarter(f64::NAN, 1.0),
            Err(Refusal::NotFinite)
        ));
        assert!(matches!(
            sin_cos_near_quarter(ARG_MIN - 1.0e-4),
            Err(Refusal::OutOfRange(_))
        ));
        assert!(matches!(
            sin_cos_near_quarter(PI_2_HI + 1.0e-3),
            Err(Refusal::OutOfRange(_))
        ));
        assert!(matches!(
            tan_zero_taper(1.0e-9),
            Err(Refusal::Unsupported(_))
        ));
        assert_eq!(tan_zero_taper(0.0).expect("tan(+0)").value.to_bits(), 0);

        // ---- remainder controls (derived interval bounds) -------------------
        let q = Ivl::from(Q_MAX);
        let q3 = pow_ivl(q, 3);
        let q5 = pow_ivl(q, 5);
        let q7 = pow_ivl(q, 7);
        let q9 = pow_ivl(q, 9);
        let p3 =
            q - coeff_ivl(1.0 / 3.0) * q3 + coeff_ivl(1.0 / 5.0) * q5 - coeff_ivl(1.0 / 7.0) * q7;
        let rem_hi = round_up(abs_upper(q9) * coeff_ivl(1.0 / 9.0).hi);
        assert!(rem_hi > 0.0, "atan remainder bound is positive");
        assert!(
            rem_hi >= abs_upper(q9) * coeff_ivl(1.0 / 9.0).lo,
            "atan remainder covers the next term"
        );
        let atan_full = p3 + Ivl::checked(0.0, rem_hi);
        assert!(
            p3.lo >= atan_full.lo && p3.hi <= atan_full.hi,
            "atan truncation inside the full remainder interval"
        );
        let delta = delta_from_arg(Ivl::from(ARG_MIN));
        let d3 = pow_ivl(delta, 3);
        let d5 = pow_ivl(delta, 5);
        let d7 = pow_ivl(delta, 7);
        let d8 = pow_ivl(delta, 8);
        let d9 = pow_ivl(delta, 9);
        let sin_trunc = delta - coeff_ivl(1.0 / 6.0) * d3 + coeff_ivl(1.0 / 120.0) * d5
            - coeff_ivl(1.0 / 5040.0) * d7;
        let sin_rem = round_up(abs_upper(d9) * coeff_ivl(1.0 / 362_880.0).hi);
        assert!(sin_rem > 0.0, "sin remainder bound is positive");
        assert!(
            sin_rem >= abs_upper(d9) * coeff_ivl(1.0 / 362_880.0).lo,
            "sin remainder covers the next term"
        );
        let cos_trunc = Ivl::from(1.0) - coeff_ivl(0.5) * pow_ivl(delta, 2)
            + coeff_ivl(1.0 / 24.0) * pow_ivl(delta, 4)
            - coeff_ivl(1.0 / 720.0) * pow_ivl(delta, 6);
        let cos_rem = round_up(abs_upper(d8) * coeff_ivl(1.0 / 40_320.0).hi);
        assert!(cos_rem > 0.0, "cos remainder bound is positive");
        assert!(
            cos_rem >= abs_upper(d8) * coeff_ivl(1.0 / 40_320.0).lo,
            "cos remainder covers the next term"
        );
        let _ = sin_trunc;
        let _ = cos_trunc;

        // ---- offline f64 reference containment -----------------------------
        let atan_refs = [
            (2.56739074444566977e-14, 0x3ff921fb54442ca5u64),
            (7.071100012836953722e-6, 0x3ff921f3ea21e222u64),
            (1.41422e-5, 0x3ff921ec7fff97a2u64),
        ];
        for (q, ref_bits) in atan_refs {
            let c = atan2_near_quarter(1.0, q).expect("atan2 ref");
            assert!(
                c.contains(f64::from_bits(ref_bits)),
                "atan2 reference {ref_bits:#x} inside {c:?}"
            );
        }
        let trig_refs = [
            (A_MIN_DEG, 0x3fefffffffef0b4du64, 0x3ef07893042d5ddau64),
            (89.99955, 0x3feffffffffbc2d3u64, 0x3ee07893042fd301u64),
            (90.0, 0x3ff0000000000000u64, 0x3c91a62633145c07u64),
        ];
        for (a, sin_bits, cos_bits) in trig_refs {
            let sc = sin_cos_near_quarter(native_arg(a)).expect("trig ref");
            assert!(
                sc.sin.contains(f64::from_bits(sin_bits)),
                "sin reference {sin_bits:#x} inside {:?}",
                sc.sin
            );
            assert!(
                sc.cos.contains(f64::from_bits(cos_bits)),
                "cos reference {cos_bits:#x} inside {:?}",
                sc.cos
            );
        }
        let sc90 = sin_cos_near_quarter(PI_2_HI).expect("a=90 exact");
        assert!(sc90.sin.contains(1.0), "sin(90) contains 1");
        assert!(
            sc90.cos.iv.lo > 0.0 && sc90.cos.iv.hi < 1.0e-16,
            "cos(90) small"
        );
        assert!(
            sc90.cos.contains(f64::from_bits(0x3c91a62633145c07u64)),
            "cos(90) contains 6.123e-17"
        );

        // ---- monotonic sanity ----------------------------------------------
        let a = atan2_near_quarter(1.0, 1.0e-9).expect("a small");
        let b = atan2_near_quarter(1.0, 1.0e-6).expect("a larger");
        assert!(a.value > b.value, "atan2 decreasing in q");
        let s1 = sin_cos_near_quarter(native_arg(A_MIN_DEG)).expect("s1");
        let s2 = sin_cos_near_quarter(native_arg(89.99955)).expect("s2");
        let s3 = sin_cos_near_quarter(PI_2_HI).expect("s3");
        assert!(
            s1.sin.value < s2.sin.value && s2.sin.value < s3.sin.value,
            "sin increasing"
        );
        assert!(
            s1.cos.value > s2.cos.value && s2.cos.value > s3.cos.value,
            "cos decreasing"
        );

        // ---- native-order whole-span composition ---------------------------
        let k = Kernel {
            fixes: crate::kernel::UpstreamFixes::all(),
            ..Kernel::default()
        };
        let cone = q_reviewed::archived_back_cone(&k);
        assert!(cone.canonical().swap_uv && !cone.canonical().inside_out);
        assert_eq!(cone.canonical().radius.to_bits(), BACK_RADIUS);
        assert_eq!(cone.canonical().semi_angle_deg.to_bits(), 0);
        let polar = cone.rev().polar_curve().expect("resident polar");
        assert!(polar.circle && !polar.inside_out);
        assert_eq!(polar.x_radius().to_bits(), 0x3f947ae147ae147c);
        assert_eq!(polar.y_radius().to_bits(), 0x3f947ae147ae147c);

        // The q proof is bound to this exact resident cone/polar.
        let (q_lo, q_hi) = q_reviewed::inside_q_hull(&cone).expect("reviewed q hull");
        assert!((0.0..=Q_MAX).contains(&q_lo) && (0.0..=Q_MAX).contains(&q_hi) && q_lo <= q_hi);
        eprintln!("[rigor] reviewed q hull=[{q_lo:.17e},{q_hi:.17e}]");

        // A: Start distance (the widened q input is far from the Start seam) and
        // the End/Low-T argument: 90 -> pi/2 lies in the Sterbenz range (the two
        // are within a factor of two, so the delta subtraction is exact); the
        // scalar guard [A_MIN_DEG, A_MAX_DEG] is a different range and is not
        // used by the End path (its angle is the discrete 90).
        assert!(fb(SWEEP_LO) > EFF_ZERO, "SWEEP_LO distance to Start");
        let end_arg = 90.0 * PI / 180.0;
        assert!(
            (0.5 * PI_2_HI..=2.0 * PI_2_HI).contains(&end_arg),
            "End argument in the Sterbenz range"
        );
        let inside_enc = inside_band(&cone, q_lo, q_hi, 0.0).expect("inside band");
        let end_enc = end_band(&k, &cone, 0.0).expect("end band");
        let inside = inside_enc.xyz;
        let end = end_enc.xyz;
        let (iw, ew) = (inside.widths(), end.widths());
        let [iw0, iw1, iw2] = iw;
        let [ew0, ew1, ew2] = ew;
        let tol = 4.0e-5;
        eprintln!(
            "[rigor] inside widths=[{iw0:.6e},{iw1:.6e},{iw2:.6e}] end widths=[{ew0:.6e},{ew1:.6e},{ew2:.6e}] tol={tol:.1e}"
        );
        assert!(iw0 > 1.0e-7, "composed generator branch/order");
        assert!(
            iw.iter()
                .chain(ew.iter())
                .all(|w| w.is_finite() && *w >= 0.0 && *w < tol),
            "composed box width"
        );
        let (_, end_cos) = sin_cos_from_degrees(Ivl::from(90.0)).expect("composed end cos");
        let end_cos_ref = f64::from_bits(0x3c91a62633145c07);
        assert!(
            end_cos.lo <= end_cos_ref && end_cos_ref <= end_cos.hi,
            "composed cos(90) bound"
        );

        // ---- native x/y and std diagnostics ---------------------------------
        let frame = polar.position();
        let center = frame.origin();
        let x_axis = frame.x_axis();
        let y_axis = frame.y_axis();
        let ratio = polar.x_radius() / polar.y_radius();
        let (u_star, u0, sweep_lo, sweep_hi) = archived_generator_and_sweep();

        // ---- composed checked POINT evaluator ------------------------------
        let mut us = vec![u_star, u0, 0.5 * (u_star + u0)];
        let mut t = 0u32;
        while t <= 8 {
            us.push(u_star + (u0 - u_star) * f64::from(t) / 8.0);
            t += 1;
        }
        let mut vs_inside = vec![sweep_lo, sweep_hi];
        let mut vs_end = vec![fb(SWEEP_END_LO), 1.0];
        let mut t = 0u32;
        while t <= 8 {
            vs_inside.push(sweep_lo + (sweep_hi - sweep_lo) * f64::from(t) / 8.0);
            vs_end.push(fb(SWEEP_END_LO) + (1.0 - fb(SWEEP_END_LO)) * f64::from(t) / 8.0);
            t += 1;
        }
        let mut point_total = 0usize;
        let mut point_inside = 0usize;
        let mut std_inside_xyz = 0usize;
        let mut max_abs = 0.0f64;
        let mut max_ulp = 0u64;
        let mut max_q_width = 0.0f64;
        let mut max_angle_width = 0.0f64;
        let mut max_sin_width = 0.0f64;
        let mut max_cos_width = 0.0f64;
        let mut max_height_width = 0.0f64;
        let mut max_xyz_width = 0.0f64;
        for u in &us {
            for v in vs_inside.iter().chain(vs_end.iter()) {
                let pt = point_enclosure(&cone, &inside_enc, &end_enc, *u, *v, 0.0)
                    .unwrap_or_else(|e| panic!("point enclosure: {e:?}"));
                let band = if pt.end { &end_enc } else { &inside_enc };
                if !pt.end {
                    assert!(
                        subset(pt.q.expect("inside q"), inside_enc.q.expect("band q")),
                        "point q policy inclusion"
                    );
                }
                assert!(band.xyz.contains(pt.point), "point in band box");
                point_total += 1;
                if band.xyz.contains(pt.point) {
                    point_inside += 1;
                }
                if let Some(q) = pt.q {
                    max_q_width = max_q_width.max(q.hi - q.lo);
                }
                max_angle_width = max_angle_width.max(pt.angle_deg.hi - pt.angle_deg.lo);
                max_sin_width = max_sin_width.max(pt.sin.hi - pt.sin.lo);
                max_cos_width = max_cos_width.max(pt.cos.hi - pt.cos.lo);
                max_height_width = max_height_width.max(pt.height.hi - pt.height.lo);
                let w = pt.xyz.widths();
                max_xyz_width = max_xyz_width.max(w[0]).max(w[1]).max(w[2]);

                let std_p = cone
                    .evaluate_point(&k, Point2::new(*u, *v))
                    .expect("native point");
                let d = (pt.point.x - std_p.x)
                    .abs()
                    .max((pt.point.y - std_p.y).abs())
                    .max((pt.point.z - std_p.z).abs());
                max_abs = max_abs.max(d);
                max_ulp = max_ulp
                    .max(ulp_diff(pt.point.x, std_p.x))
                    .max(ulp_diff(pt.point.y, std_p.y))
                    .max(ulp_diff(pt.point.z, std_p.z));
                if pt.xyz.contains(std_p) {
                    std_inside_xyz += 1;
                }
            }
        }
        let expected_total = us.len() * (vs_inside.len() + vs_end.len());
        assert_eq!(point_total, expected_total, "composed point count");
        assert_eq!(point_inside, point_total, "every checked point in band box");
        eprintln!(
            "[rigor] point samples={point_total} inside_band={point_inside} std_inside_xyz={std_inside_xyz} max_abs={max_abs:.6e} max_ulp={max_ulp}"
        );
        eprintln!(
            "[rigor] point max per-input widths q={max_q_width:.6e} angle_deg={max_angle_width:.6e} sin={max_sin_width:.6e} cos={max_cos_width:.6e} height={max_height_width:.6e} xyz={max_xyz_width:.6e}"
        );

        // ---- K-ulp verifier boxes (k=0,1,10; K=2^k) -------------------------
        let checked_i = inside_enc.xyz;
        let checked_e = end_enc.xyz;
        // k=0 is the exact-rounded reference (allowance 0); for k>=1 the
        // allowance is K=2^k ulp, so k=10 uses 1024 ulp.
        let k_runs = [(0u32, 0.0f64), (1u32, 2.0f64), (10u32, 1024.0f64)];
        for (kbits, kpow) in k_runs {
            let bi = inside_band(&cone, q_lo, q_hi, kpow).expect("verifier inside");
            let be = end_band(&k, &cone, kpow).expect("verifier end");
            let iw = bi.xyz.widths();
            let ew = be.xyz.widths();
            let d_i = [
                (bi.xyz.x.lo - checked_i.x.lo)
                    .abs()
                    .max((bi.xyz.x.hi - checked_i.x.hi).abs()),
                (bi.xyz.y.lo - checked_i.y.lo)
                    .abs()
                    .max((bi.xyz.y.hi - checked_i.y.hi).abs()),
                (bi.xyz.z.lo - checked_i.z.lo)
                    .abs()
                    .max((bi.xyz.z.hi - checked_i.z.hi).abs()),
            ];
            let d_e = [
                (be.xyz.x.lo - checked_e.x.lo)
                    .abs()
                    .max((be.xyz.x.hi - checked_e.x.hi).abs()),
                (be.xyz.y.lo - checked_e.y.lo)
                    .abs()
                    .max((be.xyz.y.hi - checked_e.y.hi).abs()),
                (be.xyz.z.lo - checked_e.z.lo)
                    .abs()
                    .max((be.xyz.z.hi - checked_e.z.hi).abs()),
            ];
            let delta = d_i.iter().chain(d_e.iter()).fold(0.0f64, |a, b| a.max(*b));
            let maxw = iw.iter().chain(ew.iter()).fold(0.0f64, |a, b| a.max(*b));
            let margin = 4.0e-5 - maxw;
            let clamp_margin_deg = if kpow > 0.0 {
                // Reviewer's clamp question: can the K-ulp atan allowance cross 90
                // at the Inside edge?  The band's upper q is 1.414e-5, so the
                // angle sits ~1.4e-5 deg below 90, vastly more than the allowance.
                // Prove the margin here; clamp_step remains the typed guard if an
                // allowance ever did reach it, mirroring
                // ellipse/p2.rs:1232-1237 (contains_periodic_value, tol -1 ->
                // EFF_ZERO_DEG) and cone/p1.rs:2917-2942 (evaluate_step_into
                // clamp when contains_point(uv, 0.0) fails).
                let q_ivl = q_input_band(q_lo, q_hi);
                let a0 = atan_poly_q(q_ivl);
                let at = inflate(a0, atan_allow(a0, kpow));
                let rad0 = pi_2_ivl() - at;
                let rad = inflate(rad0, atan_allow(rad0, kpow));
                let deg = rad * Ivl::from(DEG_PER_RAD);
                let mapped = periodic_identity(
                    cone.rev().polar_curve().expect("polar for clamp margin"),
                    deg,
                )
                .expect("periodic for clamp margin");
                if mapped.hi > 90.0 {
                    // The allowance does cross 90 at k>=10: contains_periodic_value
                    // admits up to max+EFF_ZERO_DEG, then the native clamp pulls the
                    // STEP angle back to the domain end.  Assert exactly that.
                    assert_eq!(
                        bi.angle_deg.hi, 90.0,
                        "atan allowance crossed 90 but was not clamped"
                    );
                } else {
                    assert!(
                        bi.angle_deg == mapped,
                        "clamp moved an in-range widened angle"
                    );
                }
                90.0 - mapped.hi
            } else {
                0.0
            };
            eprintln!(
                "[verifier] k={kbits} K={kpow} inside widths=[{:.6e},{:.6e},{:.6e}] end widths=[{:.6e},{:.6e},{:.6e}] delta_i=[{:.6e},{:.6e},{:.6e}] delta_e=[{:.6e},{:.6e},{:.6e}] delta={delta:.6e} margin={margin:.6e} clamp_margin_deg={clamp_margin_deg:.6e}",
                iw[0], iw[1], iw[2], ew[0], ew[1], ew[2], d_i[0], d_i[1], d_i[2], d_e[0], d_e[1], d_e[2]
            );
            assert!(
                iw.iter()
                    .chain(ew.iter())
                    .all(|w| w.is_finite() && *w >= 0.0 && *w < 4.0e-5),
                "verifier width"
            );
            assert!(delta < 2.0e-14, "verifier delta");
            assert!(bi.angle_deg.hi <= 90.0, "clamp propagation");
            let sin_allow = model_trig_allow(inside_enc.sin, kpow);
            assert!(
                bi.sin.lo <= inside_enc.sin.lo - sin_allow
                    && bi.sin.hi >= inside_enc.sin.hi + sin_allow,
                "verifier stage inflation"
            );
            let cos_allow = model_trig_allow(end_enc.cos, kpow);
            assert!(
                be.cos.lo <= end_enc.cos.lo - cos_allow && be.cos.hi >= end_enc.cos.hi + cos_allow,
                "verifier stage inflation"
            );
        }

        // Runtime witness at K=10 over the 264 UVs, plus a fake-result refusal.
        let bi10 = inside_band(&cone, q_lo, q_hi, 1024.0).expect("verifier inside K10");
        let be10 = end_band(&k, &cone, 1024.0).expect("verifier end K10");
        let mut witness_count = 0usize;
        let mut witness_ok = 0usize;
        for u in &us {
            for v in vs_inside.iter().chain(vs_end.iter()) {
                let std_p = cone
                    .evaluate_point(&k, Point2::new(*u, *v))
                    .expect("native point");
                witness_std(&cone, &bi10, &be10, *u, *v, 1024.0, std_p)
                    .unwrap_or_else(|e| panic!("std witness: {e:?}"));
                witness_count += 1;
                witness_ok += 1;
            }
        }
        eprintln!("[verifier] K=10 std witness {witness_ok}/{witness_count}");
        assert_eq!(witness_ok, witness_count, "std witness count");

        let (u0p, v0p) = (us[0], vs_inside[0]);
        let ptk = point_enclosure(&cone, &bi10, &be10, u0p, v0p, 1024.0)
            .unwrap_or_else(|e| panic!("point k mismatch: {e:?}"));
        assert!(ptk.xyz.contains(ptk.point));
        let std0 = cone
            .evaluate_point(&k, Point2::new(u0p, v0p))
            .expect("native point");
        let fake = Point3::new(std0.x + 1.0e-3, std0.y, std0.z);
        assert!(
            matches!(
                witness_std(&cone, &bi10, &be10, u0p, v0p, 1024.0, fake),
                Err(Refusal::Unknown(
                    "std point outside K-inflated per-input interval"
                ))
            ),
            "std witness refusal"
        );

        let mut atan_stats = TrigStats::default();
        let mut trig_stats = TrigStats::default();
        let mut native_inside = 0usize;
        let mut native_samples = 0usize;
        let mut max_excess = 0.0f64;
        let steps = 256usize;
        for i in 0..=steps {
            let f = i as f64 / steps as f64;
            let v = sweep_lo + (sweep_hi - sweep_lo) * f;
            let p = polar.base().evaluate_point(v).expect("polar point");
            let dx = (p.x - center.x) * x_axis.x
                + (p.y - center.y) * x_axis.y
                + (p.z - center.z) * x_axis.z;
            let dy = (p.x - center.x) * y_axis.x
                + (p.y - center.y) * y_axis.y
                + (p.z - center.z) * y_axis.z;
            let y = ratio * dy;
            let checked = atan2_near_quarter(y, dx).expect("actual atan2");
            atan_stats.record(checked, y.atan2(dx));
        }
        for i in 0..=steps {
            let f = i as f64 / steps as f64;
            let a = A_MIN_DEG + (A_MAX_DEG - A_MIN_DEG) * f;
            let arg = native_arg(a);
            let sc = sin_cos_near_quarter(arg).expect("dense trig");
            trig_stats.record(sc.sin, arg.sin());
            trig_stats.record(sc.cos, arg.cos());
        }
        for u in [u_star, u0] {
            for v in [sweep_lo, sweep_hi] {
                let p = cone
                    .evaluate_point(&k, Point2::new(u, v))
                    .expect("native point");
                native_samples += 1;
                if inside.contains(p) {
                    native_inside += 1;
                }
                max_excess = max_excess.max(inside.excess(p));
            }
        }
        let mut end_inside = 0usize;
        let mut end_samples = 0usize;
        let mut end_excess = 0.0f64;
        for u in [u_star, u0] {
            for v in [fb(SWEEP_END_LO), 1.0] {
                let p = cone
                    .evaluate_point(&k, Point2::new(u, v))
                    .expect("native end point");
                end_samples += 1;
                if end.contains(p) {
                    end_inside += 1;
                }
                end_excess = end_excess.max(end.excess(p));
            }
        }
        assert_eq!(atan_stats.samples, steps + 1, "atan2 sample count");
        assert_eq!(atan_stats.inside, steps + 1, "atan2 std containment count");
        assert_eq!(trig_stats.samples, 2 * (steps + 1), "trig sample count");
        assert_eq!(
            trig_stats.inside,
            2 * (steps + 1),
            "trig std containment count"
        );
        assert_eq!(native_samples, 4, "inside corner sample count");
        assert_eq!(native_inside, 4, "native corner containment");
        assert_eq!(end_samples, 4, "end corner sample count");
        assert_eq!(end_inside, 4, "native End corner containment");
        let (asamp, aulp, ainside) = (atan_stats.samples, atan_stats.max_ulp, atan_stats.inside);
        let (tsamp, tulp, tinside) = (trig_stats.samples, trig_stats.max_ulp, trig_stats.inside);
        let (nicount, nsamples, nexcess) = (native_inside, native_samples, max_excess);
        let (eicount, esamples, eexcess) = (end_inside, end_samples, end_excess);
        eprintln!("[rigor] atan2 std samples={asamp} max_ulp={aulp} inside={ainside}");
        eprintln!("[rigor] trig std samples={tsamp} max_ulp={tulp} inside={tinside}");
        eprintln!("[rigor] native corners inside inside-box={nicount}/{nsamples} max_excess={nexcess:.6e}");
        eprintln!("[rigor] native End corners inside end-box={eicount}/{esamples} max_excess={eexcess:.6e}");

        let cos90_std = PI_2_HI.cos();
        let cos90_checked = sin_cos_near_quarter(PI_2_HI).expect("cos90 checked").cos;
        assert!(
            cos90_checked.contains(cos90_std),
            "host std cos(pi/2) inside checked"
        );
    }
}
