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
// - atan q is exact 0 or q >= 1e-30 (otherwise refused); |delta| is in
//   [6.12e-17, 1.6e-5], so powers through d^9 stay well above underflow.
// - rapid underflow of a nonzero quotient or a non-upward half-ulp is refused.
#[cfg(test)]
mod back_trig_rigor {
    #![allow(dead_code)]
    use super::*;
    use crate::blend::fillet_section::interval::{round_up, Ivl};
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
    // arg in [1.57078, 1.57079], arg-HI is exact by Sterbenz; only the small
    // low part is combined, so the a=90 singleton keeps absolute width ~1e-32.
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
        let next = f64::from_bits(q.to_bits() + 1);
        let half = 0.5 * (next - q);
        let q_err = round_up(half);
        if !(q_err.is_finite() && q_err > 0.0) {
            return Err(Refusal::OutOfRange(
                "atan2_near_quarter: half-ulp bound is not upward representable",
            ));
        }
        let q_ivl = Ivl::checked(q - q_err, q + q_err);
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

    fn linear_height(cone: &Cone) -> core::result::Result<Ivl, Refusal> {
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
        let u = Ivl::new(fb(U_STAR), fb(U0_HI));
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

    fn position_box(
        cone: &Cone,
        angle_deg: Ivl,
        height: Ivl,
    ) -> core::result::Result<XyzBox, Refusal> {
        let (sin_u, cos_u) = sin_cos_from_degrees(angle_deg)?;
        let r = radius_zero_taper(cone, height)?;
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

    fn inside_xyz_box(cone: &Cone, q_lo: f64, q_hi: f64) -> core::result::Result<XyzBox, Refusal> {
        if !(0.0..=Q_MAX).contains(&q_lo) || !(0.0..=Q_MAX).contains(&q_hi) || q_lo > q_hi {
            return Err(Refusal::OutOfRange(
                "inside_xyz_box: q hull outside proven [0, Qmax]",
            ));
        }
        let q_ivl = Ivl::new(q_lo, q_hi);
        let angle_rad = pi_2_ivl() - atan_poly_q(q_ivl);
        if angle_rad.lo <= 0.0 {
            return Err(Refusal::Unknown(
                "inside_xyz_box: +TWO_PI branch could be taken",
            ));
        }
        if angle_rad.hi > PI_2_HI {
            return Err(Refusal::Unknown(
                "inside_xyz_box: whole-span atan upper exceeds pi/2",
            ));
        }
        let angle_deg = angle_rad * Ivl::from(DEG_PER_RAD);
        let polar = cone.rev().polar_curve().ok_or(Refusal::Unsupported(
            "inside_xyz_box: no resident polar curve",
        ))?;
        table_seam_false(
            polar,
            Ivl::new(fb(SWEEP_LO), fb(SWEEP_INSIDE_HI)),
            angle_deg,
        )?;
        let mapped = periodic_identity(polar, angle_deg)?;
        let height = linear_height(cone)?;
        let dom = cone.rev().anal_uv_domain;
        if mapped.lo < dom.min().x
            || mapped.hi > dom.max().x
            || height.lo < dom.min().y
            || height.hi > dom.max().y
        {
            return Err(Refusal::Unknown(
                "inside_xyz_box: STEP domain containment not proven",
            ));
        }
        position_box(cone, mapped, height)
    }

    fn end_band_xyz_box(k: &Kernel, cone: &Cone) -> core::result::Result<XyzBox, Refusal> {
        let polar = cone
            .rev()
            .polar_curve()
            .ok_or(Refusal::Unsupported("end_band: no resident polar curve"))?;
        let natural = polar.base().natural_interval();
        let inside_hi = fb(SWEEP_INSIDE_HI);
        let end_lo = inside_hi.next_up();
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
        // The native End branch returns the STEP end without step_inversion.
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
        position_box(cone, angle_deg, height)
    }

    fn ulp_diff(a: f64, b: f64) -> u64 {
        let ia = a.to_bits() as i64;
        let ib = b.to_bits() as i64;
        (ia - ib).unsigned_abs()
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

        let inside = inside_xyz_box(&cone, q_lo, q_hi).expect("inside xyz box");
        let end = end_band_xyz_box(&k, &cone).expect("end-band xyz box");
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
