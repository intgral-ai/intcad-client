// Test-only native UV excursion and terminal-derivative diagnostic on the exact
// recorded BACK/ARC pcurves emitted by the archived lower-level two-point replay.
// No production geometry, tolerance, branch, endpoint or snap change.
#[cfg(test)]
mod native_uv_excursion {
    #![allow(dead_code)] // the archived recorded-constant set is kept whole for review
    use super::*;
    use crate::intersect::surface_intersector::p3::{SnapKind, TerminalSnap};
    use crate::intersect::surface_intersector::SurfaceIntersector;
    use crate::nurbs::b_spline_surface::BSplineSurface;
    use crate::nurbs::math::CPoint;
    use crate::surface::cone::p1::Cone;
    use crate::surface::surface::SurfaceKind;

    const fn fb(bits: u64) -> f64 {
        f64::from_bits(bits)
    }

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

    const BACK_VALS: [u64; 4] = [
        0x3f947ae147ae147b,
        0x0000000000000000,
        0x0000000000000000,
        0x3ff3e4b17e4b17e5,
    ];

    const BACK_CP: [[u64; 4]; 6] = [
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
        [
            0xbfd3e4b17e4b17e4,
            0xbf947ae147ae147b,
            0x3fb9999999999997,
            0x3ff0000000000000,
        ],
        [
            0xbfcc2227ee5f0c0e,
            0x3c42a2473ddad306,
            0x3fb21a1851ff6309,
            0x3fe6a09e667f3bcd,
        ],
        [
            0xbfd3e4b17e4b17e4,
            0x3c50000000000000,
            0x3fb47ae147ae1478,
            0x3ff0000000000000,
        ],
    ];

    const BACK_U: [u64; 4] = [
        0x0000000000000000,
        0x0000000000000000,
        0x3ff0000000000000,
        0x3ff0000000000000,
    ];

    const BACK_V: [u64; 6] = [
        0x0000000000000000,
        0x0000000000000000,
        0x0000000000000000,
        0x3ff0000000000000,
        0x3ff0000000000000,
        0x3ff0000000000000,
    ];

    const ARC_CP: [[u64; 4]; 9] = [
        [
            0x3fe3e4b17e4b17e4,
            0x3f947ae147ae1460,
            0x3fb9999999999999,
            0x3ff0000000000000,
        ],
        [
            0x3fdc2227ee5f0c14,
            0xbc96a09e667f3bd2,
            0x3fb21a1851ff630d,
            0x3fe6a09e667f3bd2,
        ],
        [
            0x3fe3e4b17e4b17e4,
            0x0000000000000000,
            0x3fb47ae147ae147c,
            0x3ff0000000000000,
        ],
        [
            0x3fd1b98d259f6650,
            0x3f8cf68d4fff045d,
            0x3fb21a1851ff630a,
            0x3fe6a09e667f3bcd,
        ],
        [
            0x3fca58bf258bf261,
            0xbca8000000000006,
            0x3fa999999999999e,
            0x3fe0000000000004,
        ],
        [
            0x3fd2a141901f5e76,
            0xbca6a09e667f3bcd,
            0x3facf68d4fff04df,
            0x3fe6a09e667f3bcd,
        ],
        [
            0x3fd9111111111116,
            0xbfcae147ae147ae7,
            0x3fb999999999999b,
            0x3ff0000000000000,
        ],
        [
            0x3fd2a141901f5e7e,
            0xbfc301ccbc7f5b3a,
            0x3fb21a1851ff630e,
            0x3fe6a09e667f3bd2,
        ],
        [
            0x3fda58bf258bf25c,
            0xbfcae147ae147ae8,
            0x3fb47ae147ae147e,
            0x3ff0000000000000,
        ],
    ];

    const ARC_U: [u64; 6] = [
        0x3fd316205085c40b,
        0x3fd316205085c40b,
        0x3fd316205085c40b,
        0x3fe674efd7bd1dfa,
        0x3fe674efd7bd1dfa,
        0x3fe674efd7bd1dfa,
    ];

    const ARC_V: [u64; 6] = [
        0x0000000000000000,
        0x0000000000000000,
        0x0000000000000000,
        0x3ff0000000000000,
        0x3ff0000000000000,
        0x3ff0000000000000,
    ];

    const START: [u64; 3] = [0x3fdf7dc70dd1af06, 0xbf947ae147ae1480, 0x3fb9999999999998];

    const END: [u64; 3] = [0x3fe3e4b17e4b17e6, 0x0000000000000000, 0x3fb47ae147ae1479];

    const DIR: [u64; 3] = [0x3fc09737dd89018c, 0x3f947ae147ae1480, 0xbf947ae147ae147c];

    const TOL: u64 = 0x3f04f8b588e368f1;
    const SEEDS: [u64; 8] = [
        0x3fd6abff217f291d,
        0x0000000000000000,
        0x3fcffffffffffffe,
        0x3ff0000000000000,
        0x3fdd14ac3afe2c0e,
        0x3dc051f5987c0000,
        0x3fd316205085c40b,
        0x3ff0000000000000,
    ];

    const RIB3_TRIM: [u64; 2] = [0x0000000000000000, 0x3fc10fb222694fdc];

    const RIB3_KNOTS: [u64; 17] = [
        0x0000000000000000,
        0x0000000000000000,
        0x0000000000000000,
        0x0000000000000000,
        0x3f9ed315ce883262,
        0x3f9ed315ce883262,
        0x3f9ed315ce883262,
        0x3fb8aa5870920126,
        0x3fb8aa5870920126,
        0x3fb8aa5870920126,
        0x3fc029762d1dc930,
        0x3fc029762d1dc930,
        0x3fc029762d1dc930,
        0x3fc10fb222694fdc,
        0x3fc10fb222694fdc,
        0x3fc10fb222694fdc,
        0x3fc10fb222694fdc,
    ];

    const RIB3_CP: [[u64; 4]; 13] = [
        [
            0x3fdf7dc70dd1bfad,
            0xbf947ae147af9b0a,
            0x3fb9999999999998,
            0xffefffffffffffff,
        ],
        [
            0x3fe00d6eb5507f77,
            0xbf91733a885a4f7e,
            0x3fb9999999999998,
            0xffefffffffffffff,
        ],
        [
            0x3fe05cd3090511de,
            0xbf8d738fb0600c28,
            0x3fb96fb835cd5fea,
            0xffefffffffffffff,
        ],
        [
            0x3fe0ac5b7bb99b8c,
            0xbf88b00819e20656,
            0x3fb92dba32d9a12e,
            0xffefffffffffffff,
        ],
        [
            0x3fe15b63b751cb57,
            0xbf7c684e6e3a762e,
            0x3fb89c7eb8da607b,
            0xffefffffffffffff,
        ],
        [
            0x3fe20c7bb0c21f02,
            0xbf6bdf83d7d8adff,
            0x3fb796eac26c14f6,
            0xffefffffffffffff,
        ],
        [
            0x3fe2bd0faa2b9700,
            0xbf5966dabe05c799,
            0x3fb674e07ff3282c,
            0xffefffffffffffff,
        ],
        [
            0x3fe30cccfa041ee1,
            0xbf4765c4c99dd5ba,
            0x3fb5f1e666bd127a,
            0xffefffffffffffff,
        ],
        [
            0x3fe35ca5ed07248e,
            0xbf2c396426924c16,
            0x3fb568048ea69039,
            0xffefffffffffffff,
        ],
        [
            0x3fe3ac7548d2afca,
            0xbf0d698414a2020a,
            0x3fb4dcfbbb97fabf,
            0xffefffffffffffff,
        ],
        [
            0x3fe3bf33de1a521b,
            0xbef39bff6b127b42,
            0x3fb4bc5445cf21c8,
            0xffefffffffffffff,
        ],
        [
            0x3fe3d1f2c1cd9fdc,
            0x3bd20c61b3ada849,
            0x3fb45a27eb4c072c,
            0xffefffffffffffff,
        ],
        [
            0x3fe3e4b17e4b17e5,
            0x0000000000000000,
            0x3fb47ae147ae147a,
            0xffefffffffffffff,
        ],
    ];

    const RIB_BACK_TRIM: [u64; 2] = [0x0000000000000000, 0x3fc10fb222694fdc];

    const RIB_BACK_KNOTS: [u64; 17] = [
        0x0000000000000000,
        0x0000000000000000,
        0x0000000000000000,
        0x0000000000000000,
        0x3f9ed315ce883262,
        0x3f9ed315ce883262,
        0x3f9ed315ce883262,
        0x3fb8aa5870920126,
        0x3fb8aa5870920126,
        0x3fb8aa5870920126,
        0x3fc029762d1dc930,
        0x3fc029762d1dc930,
        0x3fc029762d1dc930,
        0x3fc10fb222694fdc,
        0x3fc10fb222694fdc,
        0x3fc10fb222694fdc,
        0x3fc10fb222694fdc,
    ];

    const RIB_BACK_CP: [[u64; 4]; 13] = [
        [
            0x3fd6abff217f291d,
            0x0000000000000000,
            0x0000000000000000,
            0xffefffffffffffff,
        ],
        [
            0x3fd62da723b83770,
            0x3fbac7daab863730,
            0x0000000000000000,
            0xffefffffffffffff,
        ],
        [
            0x3fd5adf1da27e343,
            0x3fc863d5a4e8bc56,
            0x0000000000000000,
            0xffefffffffffffff,
        ],
        [
            0x3fd52e02760fc5f7,
            0x3fd144b5213d2b25,
            0x0000000000000000,
            0xffefffffffffffff,
        ],
        [
            0x3fd41474dffab62b,
            0x3fdc6f04cb536d13,
            0x0000000000000000,
            0xffefffffffffffff,
        ],
        [
            0x3fd2f7965fe540be,
            0x3fe2cc3012ff4cf5,
            0x0000000000000000,
            0xffefffffffffffff,
        ],
        [
            0x3fd1db8c34f597bf,
            0x3fe79c42556b5092,
            0x0000000000000000,
            0xffefffffffffffff,
        ],
        [
            0x3fd15b47c7bcf992,
            0x3fe9c8a40137500a,
            0x0000000000000000,
            0xffefffffffffffff,
        ],
        [
            0x3fd0dad6e58d8fac,
            0x3febfe2493fedbee,
            0x0000000000000000,
            0xffefffffffffffff,
        ],
        [
            0x3fd05a7570c72c9e,
            0x3fee5477d732eb24,
            0x0000000000000000,
            0xffefffffffffffff,
        ],
        [
            0x3fd03c4e8a4219cb,
            0x3feee0fe33317294,
            0x0000000000000000,
            0xffefffffffffffff,
        ],
        [
            0x3fd01e272597b988,
            0x3ff0484f86f1c10f,
            0x0000000000000000,
            0xffefffffffffffff,
        ],
        [
            0x3fcffffffffffffe,
            0x3ff0000000000000,
            0x0000000000000000,
            0xffefffffffffffff,
        ],
    ];

    const RIB_ARC_TRIM: [u64; 2] = [0x0000000000000000, 0x3fc10fb222694fdc];

    const RIB_ARC_KNOTS: [u64; 17] = [
        0x0000000000000000,
        0x0000000000000000,
        0x0000000000000000,
        0x0000000000000000,
        0x3f9ed315ce883262,
        0x3f9ed315ce883262,
        0x3f9ed315ce883262,
        0x3fb8aa5870920126,
        0x3fb8aa5870920126,
        0x3fb8aa5870920126,
        0x3fc029762d1dc930,
        0x3fc029762d1dc930,
        0x3fc029762d1dc930,
        0x3fc10fb222694fdc,
        0x3fc10fb222694fdc,
        0x3fc10fb222694fdc,
        0x3fc10fb222694fdc,
    ];

    const RIB_ARC_CP: [[u64; 4]; 13] = [
        [
            0x3fdd14ac3afe2c0e,
            0x3dc051f5987c0000,
            0x0000000000000000,
            0xffefffffffffffff,
        ],
        [
            0x3fdc6cdcfc367b5e,
            0x3fbac7daaba4db13,
            0x0000000000000000,
            0xffefffffffffffff,
        ],
        [
            0x3fdbbefff935ac85,
            0x3fc863d5a4e8bc9e,
            0x0000000000000000,
            0xffefffffffffffff,
        ],
        [
            0x3fdb0c1f86f4a168,
            0x3fd144b5213d2b40,
            0x0000000000000000,
            0xffefffffffffffff,
        ],
        [
            0x3fd98275da755657,
            0x3fdc6f04cb536d1c,
            0x0000000000000000,
            0xffefffffffffffff,
        ],
        [
            0x3fd7dd65058fc7f8,
            0x3fe2cc3012ff4cff,
            0x0000000000000000,
            0xffefffffffffffff,
        ],
        [
            0x3fd61defbef0d9e1,
            0x3fe79c42556b509e,
            0x0000000000000000,
            0xffefffffffffffff,
        ],
        [
            0x3fd553df53d222ed,
            0x3fe9c8a401375017,
            0x0000000000000000,
            0xffefffffffffffff,
        ],
        [
            0x3fd483e9c949cdfe,
            0x3febfe2493fedbf4,
            0x0000000000000000,
            0xffefffffffffffff,
        ],
        [
            0x3fd3adecf286db61,
            0x3fee5477d732eb2b,
            0x0000000000000000,
            0xffefffffffffffff,
        ],
        [
            0x3fd37baaeba39212,
            0x3feee0fe3331729c,
            0x0000000000000000,
            0xffefffffffffffff,
        ],
        [
            0x3fd349118e24175a,
            0x3ff0484f86f1c110,
            0x0000000000000000,
            0xffefffffffffffff,
        ],
        [
            0x3fd316205085c40b,
            0x3ff0000000000000,
            0x0000000000000000,
            0xffefffffffffffff,
        ],
    ];

    const BEFORE_UV: [[u64; 2]; 2] = [
        [0x3fd0000000000002, 0x3feffffce8dba8c5],
        [0x3fd316205085c40b, 0x3feffffce8dba8d2],
    ];

    const BEFORE_DUV: [[u64; 2]; 2] = [
        [0xbfe9bcbd6d2041e4, 0x3e4342c7cf763ea8],
        [0xbff5bdba5e6f2487, 0x3e4342c7cf763ebc],
    ];

    const BEFORE_XYZ: [u64; 3] = [0x3fe3e4b17e4b17e4, 0x3c0f632538d80000, 0x3fb47ae1fab1efe2];
    const BEFORE_DXYZ: [u64; 3] = [0x3ff0000000000000, 0x3cc30c30c3a1cc6d, 0xbdf16ed64071e999];
    const BEFORE_NORMALS: [[u64; 3]; 2] = [
        [0x39b26df66433fd2d, 0xbfefffffffffb398, 0xbec17b606d49f51b],
        [0x3cd30c30c30c005c, 0xbfefffffffffb399, 0x3ec17b606c3750c3],
    ];

    const SNAPPED_UV: [[u64; 2]; 2] = [
        [0x3fcffffffffffffe, 0x3ff0000000000000],
        [0x3fd316205085c40b, 0x3ff0000000000000],
    ];

    const SNAPPED_DUV: [[u64; 2]; 2] = [
        [0xbfe925412111df7a, 0xc01e26b0bf7172bf],
        [0xbff53dc35c59d8c2, 0xc01e26b0bf7172d3],
    ];

    const SNAPPED_XYZ: [u64; 3] = [0x3fe3e4b17e4b17e5, 0x0000000000000000, 0x3fb47ae147ae147a];
    const SNAPPED_DXYZ: [u64; 3] = [0x3fef43a729f85afb, 0xbc5e1a2e62f02d7d, 0x3fcb4a293c1d9555];
    const SNAPPED_NORMALS: [[u64; 3]; 2] = [
        [0x8000000000000000, 0xbff0000000000000, 0xbc81a62633145c0a],
        [0x3cd30c30c30c30c5, 0xbff0000000000000, 0xbcf900000000000a],
    ];

    const BEFORE_VALS: [u64; 3] = [0x3fc10fb20f5789aa, 0x3ed17b606cc0b0d9, 0x3d287307edba44b7];

    const SNAPPED_VALS: [u64; 3] = [0x3fc10fb222694fdc, 0x3cf95064e5f171c2, 0x3ca07e0f66afed07];

    const BACK_NAT: [[u64; 2]; 2] = [
        [0x0000000000000000, 0x0000000000000000],
        [0x3ff0000000000000, 0x3ff0000000000000],
    ];
    const BACK_STEP: [[u64; 2]; 2] = [
        [0x0000000000000000, 0x0000000000000000],
        [0x4056800000000000, 0x3ff3e4b17e4b17e5],
    ];
    const ARC_NAT: [[u64; 2]; 2] = [
        [0x3fd316205085c40b, 0x0000000000000000],
        [0x3fe674efd7bd1dfa, 0x3ff0000000000000],
    ];

    fn point3(bits: &[u64; 3]) -> Point3 {
        Point3::new(fb(bits[0]), fb(bits[1]), fb(bits[2]))
    }

    /// The recorded BACK support is the stock fillet cylinder patch: `class_cylinder`
    /// (`CreateConePatch` equal radii, swapped UV) then `Reparameterize` onto the patch
    /// natural domain `[0,1]^2`.  This reproduces the archived (1,2) rational net,
    /// canonical frame/radius/height and STEP domain exactly.
    fn archived_back_cone(k: &Kernel) -> Cone {
        let mut cone = Cone::new_bounded(
            point3(&[BACK_FRAME[0], BACK_FRAME[1], BACK_FRAME[2]]),
            Vec3::new(fb(BACK_FRAME[3]), fb(BACK_FRAME[4]), fb(BACK_FRAME[5])),
            Vec3::new(fb(BACK_FRAME[6]), fb(BACK_FRAME[7]), fb(BACK_FRAME[8])),
            fb(BACK_VALS[0]),
            fb(BACK_VALS[0]),
            0.0,
            90.0,
            fb(BACK_VALS[3]),
            true,
            false,
            false,
        );
        cone.reparameterize(k, &Extent2d::from_bounds(0.0, 0.0, 1.0, 1.0))
            .unwrap();
        cone
    }

    /// The recorded ARC support is an ownerless rational `SmBSplineSurface` with its
    /// stored (2,2) net.  The archived owner is a bare `Face` handle (type 16002, key
    /// 17179869191); its B-rep face zone tolerance is not in the raw.
    fn archived_arc() -> Surface {
        let net: Vec<Vec<CPoint>> = ARC_CP
            .chunks(3)
            .map(|row| {
                row.iter()
                    .map(|p| CPoint::new(fb(p[0]), fb(p[1]), fb(p[2]), fb(p[3])))
                    .collect()
            })
            .collect();
        let u: Vec<f64> = ARC_U.iter().copied().map(fb).collect();
        let v: Vec<f64> = ARC_V.iter().copied().map(fb).collect();
        let bs = BSplineSurface::from_data(2, 2, 2, 2, 5, 5, &net, &u, &v).unwrap();
        Surface::from(bs)
    }

    fn domain_bits(d: Extent2d) -> [[u64; 2]; 2] {
        [
            [d.min().x.to_bits(), d.min().y.to_bits()],
            [d.max().x.to_bits(), d.max().y.to_bits()],
        ]
    }

    type NetBits = (usize, usize, bool, Vec<u64>, Vec<u64>, Vec<[u64; 4]>);

    fn nurb_bits(s: &Surface) -> NetBits {
        let base = match s.kind() {
            SurfaceKind::Cone(c) => c.rev().base(),
            SurfaceKind::BSpline(b) => b,
            other => panic!("unexpected surface kind {other:?}"),
        };
        let n = base.nurb.as_ref().expect("a stored NURB");
        let u: Vec<u64> = n.u_knots().iter().copied().map(f64::to_bits).collect();
        let v: Vec<u64> = n.v_knots().iter().copied().map(f64::to_bits).collect();
        let cp: Vec<[u64; 4]> = n
            .cpts()
            .iter()
            .flat_map(|row| row.iter().map(|p| [p.x, p.y, p.z, p.w].map(f64::to_bits)))
            .collect();
        (n.degrees().0, n.degrees().1, n.is_rational(), u, v, cp)
    }

    fn curve_bits(c: &Curve, label: &str) -> (Vec<u64>, Vec<u64>, Vec<[u64; 4]>) {
        let interval = c.natural_interval();
        let trim: Vec<u64> = vec![interval.min().to_bits(), interval.max().to_bits()];
        let base = match c.kind() {
            crate::curve::curve::CurveKind::BSpline(b) => b,
            other => panic!("{label}: unexpected curve kind {other:?}"),
        };
        let n = base.nurb.as_ref().expect("curve NURB");
        let knots: Vec<u64> = n.knots().iter().copied().map(f64::to_bits).collect();
        let cp: Vec<[u64; 4]> = n
            .cpts()
            .iter()
            .map(|p| [p.x, p.y, p.z, p.w].map(f64::to_bits))
            .collect();
        (trim, knots, cp)
    }

    // --- native UV excursion / terminal-derivative diagnostic (test only) ---

    /// The stored NURB of an emitted UV curve:
    /// (degree, rational, knots, control points).
    fn stored_curve(c: &Curve) -> (usize, bool, Vec<f64>, Vec<CPoint>) {
        let base = match c.kind() {
            crate::curve::curve::CurveKind::BSpline(b) => b,
            other => panic!("unexpected curve kind {other:?}"),
        };
        let n = base.nurb.as_ref().expect("curve NURB");
        (
            n.degree(),
            n.is_rational(),
            n.knots().to_vec(),
            n.cpts().to_vec(),
        )
    }

    /// The value in the second coordinate of one cubic Bezier span at local `s`.
    fn bezier_v(v0: f64, v1: f64, v2: f64, v3: f64, s: f64) -> f64 {
        let m = 1.0 - s;
        m * m * m * v0 + 3.0 * m * m * s * v1 + 3.0 * m * s * s * v2 + s * s * s * v3
    }

    /// The exact local parameter and value of the maximum of the last cubic span's
    /// second coordinate, from the derivative quadratic (no sampled interval).
    fn last_span_v_max(cpts: &[CPoint]) -> (f64, f64) {
        let n = cpts.len() - 1;
        let v0 = cpts[n - 3].y;
        let v1 = cpts[n - 2].y;
        let v2 = cpts[n - 1].y;
        let v3 = cpts[n].y;
        let a = v1 - v0;
        let b = v2 - v1;
        let c = v3 - v2;
        let qa = a - 2.0 * b + c;
        let qb = 2.0 * (b - a);
        let qc = a;
        let mut candidates = vec![0.0_f64, 1.0_f64];
        let disc = qb * qb - 4.0 * qa * qc;
        if qa != 0.0 && disc >= 0.0 {
            let sq = disc.sqrt();
            candidates.push((-qb + sq) / (2.0 * qa));
            candidates.push((-qb - sq) / (2.0 * qa));
        }
        let mut best = (0.0_f64, bezier_v(v0, v1, v2, v3, 0.0));
        for s in candidates {
            if (0.0..=1.0).contains(&s) {
                let v = bezier_v(v0, v1, v2, v3, s);
                if v >= best.1 {
                    best = (s, v);
                }
            }
        }
        best
    }

    fn uv_of(p: Point3) -> Point2 {
        Point2::new(p.x, p.y)
    }

    /// One emitted pcurve's native UV excursion and its relation to the projected 3D
    /// curve. Each surface is checked against its own exact natural domain and the
    /// recorded tolerance; the curve's natural interval is never cut.
    fn analyze_pcurve(
        k: &Kernel,
        label: &str,
        surf: &Surface,
        uv_cur: &Curve,
        nat: &Extent2d,
        tol: f64,
        crv3d: &Curve,
    ) {
        let interval = uv_cur.natural_interval();
        assert_eq!(
            interval.min().to_bits(),
            0,
            "{label}: the natural interval starts at 0"
        );
        let (degree, rational, knots, cpts) = stored_curve(uv_cur);
        assert_eq!(degree, 3, "{label}: the stored UV curve is cubic");
        assert!(
            !rational,
            "{label}: the stored UV curve is non-rational (control difference is the derivative numerator)"
        );
        let n = cpts.len() - 1;
        assert!(n >= 3, "{label}: at least one cubic span");
        let kl = knots.get(n).copied().expect("knot U[n]");
        let kh = knots.get(n + 1).copied().expect("knot U[n+1]");
        let kp = knots.get(n + degree).copied().expect("knot U[n+p]");
        assert!(
            kl > 0.0 && kh > kl,
            "{label}: the final knot span is positive"
        );
        assert_eq!(
            kh.to_bits(),
            kp.to_bits(),
            "{label}: the final span is clamped"
        );
        assert_eq!(
            kh.to_bits(),
            interval.max().to_bits(),
            "{label}: the natural interval ends at the final knot"
        );

        let p_n = cpts[n];
        let p_prev = cpts[n - 1];
        let v_hi = nat.max().y;
        assert_eq!(
            p_n.y.to_bits(),
            v_hi.to_bits(),
            "{label}: the endpoint stores the exact upper v bound"
        );
        assert!(
            p_prev.y > v_hi,
            "{label}: the previous handle is above the upper v bound"
        );

        let span = kh - kl;
        let delta_u = p_n.x - p_prev.x;
        let delta_v = p_n.y - p_prev.y;
        let d_u = degree as f64 * delta_u / span;
        let d_v = degree as f64 * delta_v / span;
        assert!(
            delta_v < 0.0,
            "{label}: the actual control difference in v is negative"
        );
        assert!(
            d_v < 0.0,
            "{label}: the exact terminal v derivative is negative"
        );
        // Sign is independent of the positive width: the numerator is fixed negative,
        // so no positive span can flip it (shrinking merely makes it more negative).
        let half_span_d_v = degree as f64 * delta_v / (0.5 * span);
        assert!(
            half_span_d_v < 0.0,
            "{label}: shrinking the span cannot flip the derivative sign"
        );
        // With the same derivative and a shorter span the control difference scales
        // down proportionally; its sign is unchanged too.
        let same_derivative_half_span_delta_v = d_v * (0.5 * span) / degree as f64;
        assert!(
            same_derivative_half_span_delta_v < 0.0,
            "{label}: keeping the derivative cannot flip the handle sign"
        );

        // The terminal polynomial derivative is the recorded snapped UV derivative
        // (the Hermite handle is `pt4 - drv2/3`, so it reproduces that tangent).
        let recorded_dv = fb(if label == "BACK" {
            SNAPPED_DUV[0][1]
        } else {
            SNAPPED_DUV[1][1]
        });
        assert!(
            (d_v - recorded_dv).abs() <= 1e-12 * recorded_dv.abs(),
            "{label}: formula d_v {} vs recorded snapped v derivative {}",
            d_v,
            recorded_dv
        );

        // The rule is per coordinate: at the upper bound the left derivative must be
        // >= 0; at the lower bound it must be <= 0; an interior endpoint is unconstrained.
        let u_lo = nat.min().x;
        let u_hi = nat.max().x;
        let at_u_lo = p_n.x.to_bits() == u_lo.to_bits();
        let at_u_hi = p_n.x.to_bits() == u_hi.to_bits();
        if at_u_hi {
            assert!(
                d_u >= 0.0,
                "{label}: upper u bound needs a non-negative left u derivative"
            );
        }
        if at_u_lo {
            assert!(
                d_u <= 0.0,
                "{label}: lower u bound needs a non-positive left u derivative"
            );
        }
        eprintln!(
            "[excursion] {label}: handle delta_v={delta_v:.17} (v_prev={pv:.17} -> v_end={pnv:.17}); \
             d_v={d_v:.17}; recorded_dv={rec:.17}; d_u={d_u:.17} at_u_lo={at_u_lo} at_u_hi={at_u_hi}",
            pv = p_prev.y,
            pnv = p_n.y,
            rec = recorded_dv,
        );

        let end_eval = uv_cur
            .evaluate(k, interval.max(), 1, true, false)
            .expect("native terminal evaluation");
        let native_end = end_eval
            .get(1)
            .copied()
            .expect("native terminal derivative");
        assert!(
            native_end.y < 0.0,
            "{label}: the native evaluator agrees on the sign"
        );
        assert!(
            (native_end.y - d_v).abs() <= 1e-9 * d_v.abs(),
            "{label}: native derivative {} vs exact formula {}",
            native_end.y,
            d_v
        );

        // Exact polynomial extremum of v in the final span (not a sampled fake interval).
        let (s_star, v_bezier_max) = last_span_v_max(&cpts);
        let t_star = kl + s_star * span;
        assert!(
            t_star >= interval.min() && t_star <= interval.max(),
            "{label}: the extremum lies inside the natural interval"
        );
        let uv_star = uv_of(
            uv_cur
                .evaluate_point(k, t_star)
                .expect("native UV evaluation at the extremum"),
        );
        assert!(
            (uv_star.y - v_bezier_max).abs() <= 1e-9,
            "{label}: native UV {} vs exact cubic max {}",
            uv_star.y,
            v_bezier_max
        );
        // The excursion is in v only: the u coordinate at the same point stays inside
        // its own natural interval (the ARC ends at its lower u bound and approaches
        // it from above, the correct side).
        assert!(
            uv_star.x >= u_lo && uv_star.x <= u_hi,
            "{label}: the extremum u {} stays inside its natural interval [{u_lo},{u_hi}]",
            uv_star.x
        );
        let excess = uv_star.y - v_hi;
        assert!(
            excess > 0.0,
            "{label}: a real native UV excursion above the upper v bound"
        );
        assert!(
            excess > tol,
            "{label}: the excursion {} exceeds the recorded tolerance {}",
            excess,
            tol
        );

        // Native classification witness at the extremum: a pointwise result, not the
        // whole-span proof (the exact formula above supplies the sign proof).
        assert!(
            !surf
                .is_in_domain(k, nat, uv_star, Some(tol))
                .expect("native in-domain test"),
            "{label}: the native classifier places the extremum outside the owning domain"
        );

        let uv_end = Point2::new(p_n.x, p_n.y);
        let (on_end, side_end, _, _) = surf
            .is_on_boundary(k, nat, uv_end, Some(tol))
            .expect("endpoint boundary test");
        assert!(on_end, "{label}: the endpoint lies on the owning boundary");

        // Whole-interval native classification scan: a first enter and a later
        // Outside/re-entry can coexist, so the sequence is reported, never reduced to
        // "the endpoint is the only End".
        let steps = 512usize;
        let t0 = interval.min();
        let t1 = interval.max();
        let mut inside = true;
        let mut transitions: Vec<(f64, bool)> = Vec::new();
        let mut outside_count = 0usize;
        for i in 0..=steps {
            let t = t0 + (t1 - t0) * i as f64 / steps as f64;
            let uv = uv_of(uv_cur.evaluate_point(k, t).expect("native sweep"));
            let now = surf
                .is_in_domain(k, nat, uv, Some(tol))
                .expect("native sweep in-domain");
            if now != inside {
                transitions.push((t, now));
                inside = now;
            }
            if !now {
                outside_count += 1;
            }
        }
        eprintln!(
            "[excursion] {label}: natural t=[{t0},{t1}] samples={} outside={} transitions={:?} endpoint_side={side_end:?}",
            steps + 1,
            outside_count,
            transitions
        );
        assert!(
            outside_count > 0,
            "{label}: the exact natural interval contains Outside samples"
        );
        assert!(
            !transitions.is_empty(),
            "{label}: the classification changes inside the natural interval"
        );
        // The last sample is the endpoint (exactly the boundary value), so the scan
        // ends in-domain after an Outside stretch: a re-entry, never endpoint-only.
        assert_eq!(
            uv_of(uv_cur.evaluate_point(k, t1).expect("endpoint sample"))
                .y
                .to_bits(),
            v_hi.to_bits(),
            "{label}: the terminal sample is exactly the boundary value"
        );

        // Projected/clamped 3D: the 3D curve at the same parameter, dropped with the
        // recorded tolerance, stays in the owning domain.
        let p3 = crv3d
            .evaluate_point(k, t_star)
            .expect("3D evaluation at the extremum parameter");
        let solutions = surface_drop_point(k, surf, Some(SurfaceHandle(surf)), p3, tol)
            .expect("native drop of the 3D point");
        let uv_drop = solution_uv(&solutions, 0);
        assert!(
            surf.is_in_domain(k, nat, uv_drop, Some(tol))
                .expect("drop in-domain"),
            "{label}: the projected 3D UV is inside the owning domain"
        );
        assert!(
            uv_drop.y <= v_hi + 1e-12,
            "{label}: the projected 3D v {} is clamped at the upper bound {}",
            uv_drop.y,
            v_hi
        );
        let drop_dist = surf
            .evaluate_point(k, uv_drop)
            .expect("surface at the dropped UV")
            .distance(p3);
        // The owning surface's normal-evaluation path clamps an out-of-domain v to its
        // boundary; report where the excursion UV lands, to show the 3D image cannot expose
        // the excursion.
        let excursion_image = surf
            .evaluate_point(k, uv_star)
            .expect("surface at the excursion UV");
        let boundary_image = surf
            .evaluate_point(k, uv_end)
            .expect("surface at the boundary UV");
        let excursion_to_boundary = excursion_image.distance(boundary_image);

        eprintln!(
            "[excursion] {label}: t*={t_star:.17} uv*=(u={u:.17}, v={v:.17}) excess_v={ex:.6e} ({ratio:.2} tol); \
             terminal d_v={dv:.17} d_u={du:.17} span={sp:.17}; \
             3D@t*->drop uv=(u={duv:.17}, v={dvv:.17}) drop_dist={dd:.6e}; \
             surface(uv*)->surface(boundary)={eb:.6e}",
            u = uv_star.x,
            v = uv_star.y,
            ex = excess,
            ratio = excess / tol,
            dv = d_v,
            du = d_u,
            sp = span,
            duv = uv_drop.x,
            dvv = uv_drop.y,
            dd = drop_dist,
            eb = excursion_to_boundary,
        );
    }

    #[test]
    fn emitted_pcurves_native_uv_excursion_vs_3d_projection() {
        // The same reconstructed archived context as the binding replay: the full
        // opt-in fix set reproduces the recorded bits; this is not a default change.
        let k = Kernel {
            fixes: crate::kernel::UpstreamFixes::all(),
            ..Kernel::default()
        };

        let cone = archived_back_cone(&k);
        let back = Surface::from(cone);
        let arc = archived_arc();
        let back_nat = back.natural_uv_domain_with_nurb(&k).unwrap();
        let arc_nat = arc.natural_uv_domain_with_nurb(&k).unwrap();

        // The supports themselves are the recorded ones, bit for bit.
        assert_eq!(
            nurb_bits(&back),
            (
                1,
                2,
                true,
                BACK_U.to_vec(),
                BACK_V.to_vec(),
                BACK_CP.to_vec()
            ),
            "BACK support net bits"
        );
        assert_eq!(
            nurb_bits(&arc),
            (2, 2, true, ARC_U.to_vec(), ARC_V.to_vec(), ARC_CP.to_vec()),
            "ARC support net bits"
        );
        assert_eq!(domain_bits(back_nat), BACK_NAT, "BACK natural domain bits");
        assert_eq!(domain_bits(arc_nat), ARC_NAT, "ARC natural domain bits");

        let start = point3(&START);
        let end = point3(&END);
        let mut direction = point3(&DIR);
        let tol = fb(TOL);

        let mut hook_kinds = Vec::new();
        let result = two_pnts_intersection_recording_snaps(
            &k,
            start,
            Some(end),
            &mut direction,
            None,
            &back,
            &arc,
            tol,
            Some(&mut |_si: &SurfaceIntersector<'_>, snap: TerminalSnap| {
                hook_kinds.push(snap.kind);
                Ok(())
            }),
        )
        .unwrap();
        assert_eq!(
            hook_kinds,
            vec![SnapKind::End],
            "the replay's actual handoff is End"
        );

        // Bit-match the emitted pcurves against the durable recorded nets.
        let back_uv = result.surface1_uv_curve.as_ref().expect("BACK UV curve");
        let (trim_b, knot_b, cp_b) = curve_bits(back_uv, "BACK uv");
        assert_eq!(trim_b, RIB_BACK_TRIM.to_vec(), "BACK UV trim bits");
        assert_eq!(knot_b, RIB_BACK_KNOTS.to_vec(), "BACK UV knot bits");
        assert_eq!(cp_b, RIB_BACK_CP.to_vec(), "BACK UV control bits");
        let arc_uv = result.surface2_uv_curve.as_ref().expect("ARC UV curve");
        let (trim_a, knot_a, cp_a) = curve_bits(arc_uv, "ARC uv");
        assert_eq!(trim_a, RIB_ARC_TRIM.to_vec(), "ARC UV trim bits");
        assert_eq!(knot_a, RIB_ARC_KNOTS.to_vec(), "ARC UV knot bits");
        assert_eq!(cp_a, RIB_ARC_CP.to_vec(), "ARC UV control bits");
        let crv3d = result.curve_3d.as_ref().expect("3D curve");
        let (trim3, knot3, _cp3) = curve_bits(crv3d, "3D");
        assert_eq!(trim3, RIB3_TRIM.to_vec(), "3D trim bits");
        assert_eq!(knot3, RIB3_KNOTS.to_vec(), "3D knot bits");

        // Each pcurve is checked independently, against its own owning surface's exact
        // natural domain and the recorded tolerance.
        analyze_pcurve(&k, "BACK", &back, back_uv, &back_nat, tol, crv3d);
        analyze_pcurve(&k, "ARC", &arc, arc_uv, &arc_nat, tol, crv3d);
    }
}
