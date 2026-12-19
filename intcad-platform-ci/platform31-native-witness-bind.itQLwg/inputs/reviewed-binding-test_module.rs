// Exact stock SSI binding replay: recorded starting supports (BACK cone, ARC),
// the two-point/point-SSI dispatches, the actual End snap and the p2 direct selection.
// Test-only: no installed topology, tolerance, branch or admission change.
#[cfg(test)]
mod stock_binding {
    use super::*;
    use crate::geom::attribute::ObjectKey;
    use crate::geom::object::ObjectRef;
    use crate::intersect::surface_intersector::p3::{SnapKind, TerminalSnap};
    use crate::intersect::surface_intersector::SurfaceIntersector;
    use crate::nurbs::b_spline_surface::BSplineSurface;
    use crate::nurbs::math::CPoint;
    use crate::surface::cone::p1::{Cone, PathDirection, TerminalBand};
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

    fn invalid_reason(error: &SolidError) -> &'static str {
        match error {
            SolidError::InvalidInput { reason, .. } => reason,
            other => panic!("unexpected error {other:?}"),
        }
    }

    fn uv_bits(p: &TsectPnt) -> [[u64; 2]; 2] {
        [
            [
                p.uv_pos(SrfIndex::First).x.to_bits(),
                p.uv_pos(SrfIndex::First).y.to_bits(),
            ],
            [
                p.uv_pos(SrfIndex::Second).x.to_bits(),
                p.uv_pos(SrfIndex::Second).y.to_bits(),
            ],
        ]
    }

    fn duv_bits(p: &TsectPnt) -> [[u64; 2]; 2] {
        [
            [
                p.uv_deriv(SrfIndex::First).x.to_bits(),
                p.uv_deriv(SrfIndex::First).y.to_bits(),
            ],
            [
                p.uv_deriv(SrfIndex::Second).x.to_bits(),
                p.uv_deriv(SrfIndex::Second).y.to_bits(),
            ],
        ]
    }

    fn normal_bits(p: &TsectPnt) -> [[u64; 3]; 2] {
        [
            p.srf_norm(SrfIndex::First).to_array().map(f64::to_bits),
            p.srf_norm(SrfIndex::Second).to_array().map(f64::to_bits),
        ]
    }

    #[test]
    fn recorded_ssi_operands_replay_with_actual_end_snap() {
        // The raw records the result bits, not the runtime kernel flags.  The full
        // opt-in fix set reproduces every recorded bit below; the default kernel does
        // not (it steps differently past the tangent end).  This is the reconstructed
        // archived context, not an output or tolerance override.
        let k = Kernel {
            fixes: crate::kernel::UpstreamFixes::all(),
            ..Kernel::default()
        };

        // --- exact recorded starting supports ---
        let cone = archived_back_cone(&k);
        assert!(cone.canonical().swap_uv);
        assert!(!cone.canonical().inside_out);
        assert!(!cone.is_cylinder_class());
        assert_eq!(cone.canonical().radius.to_bits(), BACK_VALS[0]);
        assert_eq!(cone.canonical().semi_angle_deg.to_bits(), 0);
        let back = Surface::from(cone.clone());
        let (p, q, rational, u, v, cp) = nurb_bits(&back);
        assert_eq!((p, q, rational), (1, 2, true), "BACK degree/rational");
        assert_eq!(u, BACK_U.to_vec(), "BACK u knots");
        assert_eq!(v, BACK_V.to_vec(), "BACK v knots");
        assert_eq!(cp, BACK_CP.to_vec(), "BACK control net");
        assert_eq!(
            domain_bits(back.natural_uv_domain_with_nurb(&k).unwrap()),
            BACK_NAT
        );
        assert_eq!(domain_bits(back.step_uv_domain()), BACK_STEP);

        let mut arc = archived_arc();
        let (p, q, rational, u, v, cp) = nurb_bits(&arc);
        assert_eq!((p, q, rational), (2, 2, true), "ARC degree/rational");
        assert_eq!(u, ARC_U.to_vec(), "ARC u knots");
        assert_eq!(v, ARC_V.to_vec(), "ARC v knots");
        assert_eq!(cp, ARC_CP.to_vec(), "ARC control net");
        assert_eq!(
            domain_bits(arc.natural_uv_domain_with_nurb(&k).unwrap()),
            ARC_NAT
        );
        // Attach the recorded face identity for the metadata assertion, then leave the
        // replay surface ownerless: a bare face handle cannot supply
        // `SmFace::GetTolerance` (its B-rep zone tolerance is not in the raw).
        arc.set_owner(Some(ObjectRef {
            type_code: 16002,
            key: ObjectKey(17179869191),
        }));
        assert_eq!(
            arc.owner(),
            Some(ObjectRef {
                type_code: 16002,
                key: ObjectKey(17179869191)
            }),
            "ARC face owner"
        );
        arc.set_owner(None);

        // --- exact recorded two-points inputs and operand order ---
        let start = point3(&START);
        let end = point3(&END);
        let mut direction = point3(&DIR);
        let tol = fb(TOL);

        // --- the actual native drops: the point-SSI dispatch's two seeds per surface ---
        let drop = |s: &Surface, on: Point3| -> Point2 {
            let solutions = surface_drop_point(&k, s, Some(SurfaceHandle(s)), on, tol).unwrap();
            solution_uv(&solutions, 0)
        };
        let seed_back_start = drop(&back, start);
        let seed_back_end = drop(&back, end);
        let seed_arc_start = drop(&arc, start);
        let seed_arc_end = drop(&arc, end);
        assert_eq!(
            [seed_back_start.x.to_bits(), seed_back_start.y.to_bits()],
            [SEEDS[0], SEEDS[1]],
            "BACK start seed"
        );
        assert_eq!(
            [seed_back_end.x.to_bits(), seed_back_end.y.to_bits()],
            [SEEDS[2], SEEDS[3]],
            "BACK end seed"
        );
        assert_eq!(
            [seed_arc_start.x.to_bits(), seed_arc_start.y.to_bits()],
            [SEEDS[4], SEEDS[5]],
            "ARC start seed"
        );
        assert_eq!(
            [seed_arc_end.x.to_bits(), seed_arc_end.y.to_bits()],
            [SEEDS[6], SEEDS[7]],
            "ARC end seed"
        );

        // --- faithful two-points + point-SSI dispatch, with the actual End hook ---
        let mut hook_kinds = Vec::new();
        let mut trial_before: Option<TsectPnt> = None;
        let mut snapped_after: Option<TsectPnt> = None;
        let result = two_pnts_intersection_recording_snaps(
            &k,
            start,
            Some(end),
            &mut direction,
            None,
            &back,
            &arc,
            tol,
            Some(&mut |si: &SurfaceIntersector<'_>, snap: TerminalSnap| {
                hook_kinds.push(snap.kind);
                trial_before = Some(snap.trial.clone());
                snapped_after = Some(si.point(snap.snapped)?.clone());
                eprintln!(
                    "[binding] hook kind={:?} prior={:?} snapped={:?}",
                    snap.kind, snap.prior, snap.snapped
                );
                Ok(())
            }),
        )
        .unwrap();
        assert_eq!(hook_kinds, vec![SnapKind::End], "the observed hook is End");
        let before = trial_before.expect("trial");
        let snapped = snapped_after.expect("snapped");
        assert_eq!(
            before.point_type,
            crate::intersect::surface_intersector::p1::IntersectionPointType::Crossing,
            "trial before is Crossing"
        );
        assert_eq!(
            [
                before.curve_parameter,
                before.tangent_plane_angle_rad,
                before.deviation
            ]
            .map(f64::to_bits),
            BEFORE_VALS,
            "trial before curve parameter/tangent/deviation"
        );
        assert_eq!(uv_bits(&before), BEFORE_UV, "trial before UV");
        assert_eq!(duv_bits(&before), BEFORE_DUV, "trial before UV derivatives");
        assert_eq!(
            before.crv_pos().to_array().map(f64::to_bits),
            BEFORE_XYZ,
            "trial before 3D"
        );
        assert_eq!(
            before.crv_deriv().to_array().map(f64::to_bits),
            BEFORE_DXYZ,
            "trial before 3D derivative"
        );
        assert_eq!(normal_bits(&before), BEFORE_NORMALS, "trial before normals");
        assert_eq!(
            snapped.point_type,
            crate::intersect::surface_intersector::p1::IntersectionPointType::TangentCurve,
            "snapped point is TangentCurve"
        );
        assert_eq!(
            [
                snapped.curve_parameter,
                snapped.tangent_plane_angle_rad,
                snapped.deviation
            ]
            .map(f64::to_bits),
            SNAPPED_VALS,
            "snapped curve parameter/tangent/deviation"
        );
        assert_eq!(uv_bits(&snapped), SNAPPED_UV, "snapped UV");
        assert_eq!(duv_bits(&snapped), SNAPPED_DUV, "snapped UV derivatives");
        assert_eq!(
            snapped.crv_pos().to_array().map(f64::to_bits),
            SNAPPED_XYZ,
            "snapped 3D"
        );
        assert_eq!(
            snapped.crv_deriv().to_array().map(f64::to_bits),
            SNAPPED_DXYZ,
            "snapped 3D derivative"
        );
        assert_eq!(normal_bits(&snapped), SNAPPED_NORMALS, "snapped normals");

        // --- the actual p2 direct selection: trim and both endpoints ---
        let crv = result.curve_3d.as_ref().expect("a 3D curve");
        let trim = crv.natural_interval();
        assert_eq!(trim.min().to_bits(), 0, "selected trim min");
        assert_eq!(trim.max().to_bits(), RIB3_TRIM[1], "selected trim max");
        let direct_start = crv.evaluate_point(&k, trim.min()).unwrap();
        let direct_end = crv.evaluate_point(&k, trim.max()).unwrap();
        assert_eq!(
            direct_start.to_array().map(f64::to_bits),
            [0x3fdf7dc70dd1bfad, 0xbf947ae147af9b0a, 0x3fb9999999999998]
        );
        assert_eq!(direct_end.to_array().map(f64::to_bits), SNAPPED_XYZ);
        assert!(
            direct_start.distance(start) < 100.0 * tol,
            "p2 direct start"
        );
        assert!(direct_end.distance(end) < 100.0 * tol, "p2 direct end");

        // --- exact recorded 3D + both UV results ---
        let (trim3, knot3, cp3) = curve_bits(crv, "3D");
        assert_eq!(trim3, RIB3_TRIM.to_vec(), "3D trim");
        assert_eq!(knot3, RIB3_KNOTS.to_vec(), "3D knots");
        assert_eq!(cp3, RIB3_CP.to_vec(), "3D controls");
        let back_uv = result.surface1_uv_curve.as_ref().expect("BACK uv");
        let (trim_b, knot_b, cp_b) = curve_bits(back_uv, "BACK uv");
        assert_eq!(trim_b, RIB_BACK_TRIM.to_vec(), "BACK uv trim");
        assert_eq!(knot_b, RIB_BACK_KNOTS.to_vec(), "BACK uv knots");
        assert_eq!(cp_b, RIB_BACK_CP.to_vec(), "BACK uv controls");
        let arc_uv = result.surface2_uv_curve.as_ref().expect("ARC uv");
        let (trim_a, knot_a, cp_a) = curve_bits(arc_uv, "ARC uv");
        assert_eq!(trim_a, RIB_ARC_TRIM.to_vec(), "ARC uv trim");
        assert_eq!(knot_a, RIB_ARC_KNOTS.to_vec(), "ARC uv knots");
        assert_eq!(cp_a, RIB_ARC_CP.to_vec(), "ARC uv controls");

        // --- scoped piecewise helper applicability on the actual support ---
        assert_eq!(cone.canonical().semi_angle_deg, 0.0);
        assert!(
            !cone.is_cylinder_class(),
            "actual is analytic Cone, cylinder=false"
        );
        let err = cone
            .partition_ordered_terminal_band(
                &k,
                &[0.0, 0.5, 1.0],
                PathDirection::Increasing,
                TerminalBand::End,
            )
            .unwrap_err();
        assert_eq!(
            invalid_reason(&err),
            "unsupported swapped sweep axis",
            "partition helper refuses the actual swapped BACK cone"
        );
        let err = cone
            .adjacent_evaluated_position_fact(&k, 0.0, f64::from_bits(1), 0.0, tol)
            .unwrap_err();
        assert_eq!(
            invalid_reason(&err),
            "unsupported swapped sweep axis",
            "adjacent fact refuses the actual swapped BACK cone"
        );
        // The ARC is a rational B-spline chart, not a Cone: the reduced helper cannot
        // apply to it at all.
        assert!(
            matches!(arc.kind(), SurfaceKind::BSpline(_)),
            "ARC chart kind"
        );
        assert!(!arc.is_kind_of(Cone::TYPE).unwrap(), "ARC is not a Cone");
        assert!(rational, "ARC chart is rational");

        eprintln!(
            "[binding] exact replay: End snap, direct trim, 3D+UV nets match; helper scope BACK swap_uv={} cylinder_class={} ARC_rational_bspline=true",
            cone.canonical().swap_uv,
            cone.is_cylinder_class(),
        );
    }
}
