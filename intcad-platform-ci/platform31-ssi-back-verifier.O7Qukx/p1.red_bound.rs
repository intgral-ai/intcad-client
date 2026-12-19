//! Fillet geometry, part 1: the fillet vertex use, fillet vertex, fillet edge use,
//! fillet edge, fillet geometry and pseudo B-rep records with their accessors, and the
//! static helpers of `SmFilletGeom.cpp` (surface point drops, two-point surface/surface
//! intersection, seam handling, end-point/tangent interpolation, capping, rail/B-rep
//! edge matching, fillet-surface boundary repair).
//!
//! Upstream: `source/SMLib/inc/SmFilletGeom.h`, `source/SMLib/src/SmFilletGeom.cpp`.
//!
//! | Rust                                            | Upstream                                   |
//! |-------------------------------------------------|--------------------------------------------|
//! | [`FilletErrorType`], [`FilletCornerType`], [`FilStatus`], [`FilletVertexType`], [`BoundaryTrimmingType`], [`FilletEdgeType`], [`FilletGeomType`] | the enums of `SmFilletGeom.h` |
//! | [`FilletBrep`]                                  | `SmFilletBrep` (`SmFilletBrep()` CO-PORTED from `blend.fillet_geom_p6`; `~SmFilletBrep` is `Drop`) |
//! | [`FilletBrep::add_edge`], [`FilletBrep::remove_edge`] | `SmFilletBrep::AddEdge`, `RemoveEdge`  |
//! | [`CornerLookup`]                                | a vertex's / edge's `GetFilletCorner()` dereferenced (the executive's `m_vFilletCorners`, or the running corner's `this`) and the executive's `m_vExtendedSurfacesMap` |
//! | [`FilletVertexuse`], [`FilletVertexuse::new`]   | `SmFilletVertexuse` members, `SmFilletVertexuse()` (`~SmFilletVertexuse` is `Drop`) |
//! | [`FilletVertexuse::tsect_pnt`], [`FilletVertexuse::tsect_pnt_mut`], [`FilletVertexuse::uv_point`], [`FilletVertexuse::set_uv_point`], [`FilletVertexuse::set_tsect_pnt`] | `GetTsectPnt`, `GetUVPoint`, `SetUVPoint`, `SetTsectPnt` |
//! | [`FilletBrep::set_vertexuse_property`]          | `SmFilletVertexuse::SetProperty`           |
//! | [`fillet_vertexuse_is_kind_of`], [`FILLET_VERTEXUSE_TYPE`], [`FILLET_VERTEXUSE_CLASS_STRING`], [`FILLET_VERTEXUSE_TYPE_STRING`] | `SmFilletVertexuse::IsKindOf`, `GetType`, `GetClassString`, `GetTypeString` |
//! | [`FilletVertex`], [`FilletVertex::new`]         | `SmFilletVertex` members, `SmFilletVertex(SmFilletCorner*)` (CO-PORTED from `blend.fillet_geom_p2`) |
//! | [`FilletBrep::delete_fillet_vertex`]            | `SmFilletVertex::~SmFilletVertex`          |
//! | [`FilletVertex::copy_point_class`], [`FilletVertex::mate`], [`FilletVertex::status`], [`FilletVertex::point_classification`], [`FilletVertex::point_classification_mut`], [`FilletVertex::original_t_param`], [`FilletVertex::original_uv`], [`FilletVertex::point_class`], [`FilletVertex::point_class_object`], [`FilletVertex::fillet_corner`], [`FilletVertex::fillet_vertex_type`], [`FilletVertex::is_processed`] | `CopyPointClass`, `GetMate`, `GetStatus`, `GetPointClassification`, `GetOriginalTParam`, `GetOriginalUV`, `GetPointClass`, `GetPointClassObject`, `GetFilletCorner`, `GetFilletVertexType`, `IsProcessed` |
//! | [`FilletBrep::vertex_point`]                    | `SmFilletVertex::GetPoint`                 |
//! | [`FilletVertex::set_mate`], [`FilletVertex::set_status`], [`FilletVertex::set_fillet_corner`], [`FilletVertex::set_fillet_vertex_type`], [`FilletVertex::set_original_t_param`], [`FilletVertex::set_original_uv`], [`FilletVertex::set_point_class`] | `SetMate`, `SetStatus`, `SetFilletCorner`, `SetFilletVertexType`, `SetOriginalTParam`, `SetOriginalUV`, `SetPointClass` |
//! | [`FilletBrep::calc_vert_on_vert`]               | `SmFilletVertex::CalcVertOnVert`           |
//! | [`FilletBrep::calc_cliff_rail_int_edge`]        | `SmFilletVertex::CalcCliffRailIntEdge`     |
//! | [`FilletBrep::update_split_face`]               | `SmFilletVertex::UpdateSplitFace`          |
//! | [`FilletBrep::vertex_fillet_geoms`]             | `SmFilletVertex::GetFilletGeoms`           |
//! | [`FilletBrep::vu_at_rail_end`]                  | `SmFilletVertex::GetVUAtRailEnd`           |
//! | [`fillet_vertex_is_kind_of`], [`FILLET_VERTEX_TYPE`], [`FILLET_VERTEX_CLASS_STRING`], [`FILLET_VERTEX_TYPE_STRING`] | `SmFilletVertex::IsKindOf`, `GetType`, `GetClassString`, `GetTypeString` |
//! | [`FilletEdgeuse`], [`FilletBrep::new_fillet_edgeuse`] | `SmFilletEdgeuse` members, `SmFilletEdgeuse(SmFilletBrep*)` (`~SmFilletEdgeuse` is `Drop`) |
//! | [`FilletEdgeuse::fillet_geom`], [`FilletBrep::set_edgeuse_fillet_geom`], [`FilletBrep::set_edgeuse_fillet_vertexuse`], [`FilletBrep::set_edgeuse_uv_curve`] | `GetFilletGeom`, `SetFilletGeom`, `SetFilletVertexuse`, `SetUVCurve` |
//! | [`fillet_edgeuse_is_kind_of`], [`FILLET_EDGEUSE_TYPE`], [`FILLET_EDGEUSE_CLASS_STRING`], [`FILLET_EDGEUSE_TYPE_STRING`] | `SmFilletEdgeuse::IsKindOf`, `GetType`, `GetClassString`, `GetTypeString` |
//! | [`FilletEdge`], [`FilletBrep::new_fillet_edge`] | `SmFilletEdge` members, `SmFilletEdge(SmFilletBrep*, SmFilletCorner*)` (CO-PORTED from `blend.fillet_geom_p2`) |
//! | [`FilletBrep::delete_fillet_edge`]              | `SmFilletEdge::~SmFilletEdge`              |
//! | [`FilletEdge::curve_class`], [`FilletEdge::fillet_brep_edge`], [`FilletEdge::fillet_brep_edges`], [`FilletEdge::fillet_corner`], [`FilletEdge::fillet_edge_type`], [`FilletEdge::name`], [`FilletEdge::original_edge`], [`FilletEdge::original_face`], [`FilletEdge::split_faces`], [`FilletEdge::status`] | `GetCurveClass`, `GetFilletBrepEdge`, `GetFilletBrepEdges`, `GetFilletCorner`, `GetFilletEdgeType`, `GetName`, `GetOriginalEdge`, `GetOriginalFace`, `GetSplitFaces`, `GetStatus` |
//! | [`FilletBrep::original_uv_curve`]               | `SmFilletEdge::GetOriginalUVCurve`         |
//! | [`FilletEdge::set_curve_class`], [`FilletEdge::set_fillet_edge_type`], [`FilletEdge::set_fillet_corner`], [`FilletEdge::set_original_edge`], [`FilletEdge::set_original_face`], [`FilletEdge::add_split_face`], [`FilletEdge::set_status`] | `SetCurveClass`, `SetFilletEdgeType`, `SetFilletCorner`, `SetOriginalEdge`, `SetOriginalFace`, `AddSplitFace`, `SetStatus` |
//! | [`FilletEdge::clear_fillet_brep_edges`]         | `SmFilletEdge::ClearFilletBrepEdges`       |
//! | [`FilletBrep::find_fillet_brep_edge`]           | `SmFilletEdge::FindFilletBrepEdge`         |
//! | [`fillet_edge_is_kind_of`], [`FILLET_EDGE_TYPE`], [`FILLET_EDGE_CLASS_STRING`], [`FILLET_EDGE_TYPE_STRING`] | `SmFilletEdge::IsKindOf`, `GetType`, `GetClassString`, `GetTypeString` |
//! | [`FilletGeom`], [`FilletGeom::new`]             | `SmFilletGeom` members, `SmFilletGeom(SmFilletSolver*, SmFilletGeomType)` (CO-PORTED from `blend.fillet_geom_p5`) |
//! | [`FilletGeom::add_referenced_fillet_edgeuse`], [`FilletGeom::add_side_fillet_edgeuse`] | `AddReferencedFilletEdgeuse`, `AddSideFilletEdgeuse` |
//! | [`FilletGeom::fillet_geom_type`], [`FilletGeom::fillet_solver`], [`FilletGeom::status`], [`FilletGeom::split_flag`], [`FilletGeom::fillet_edges`], [`FilletGeom::center_line_curve`], [`FilletGeom::center_line_geometry`], [`FilletGeom::fillet_surface`], [`FilletGeom::rail`] | `GetFilletGeomType`, `GetFilletSolver`, `GetStatus`, `GetSplitFlag`, `GetFilletEdges`, `GetCenterLineCurve`, `GetFilletSurface`, `GetRail` |
//! | [`FilletGeom::offset_surface`], [`FilletGeom::set_offset_surface`] | `GetOffsetSurface`, `SetOffsetSurface` |
//! | [`FilletSurfaceOwner`], [`FilletSurfaceStorage`] | the B-rep owning `m_pFilletSurface` once `MakeFaceBrep` transferred it to a face |
//! | [`FilletBrep::rail_vertexuse`]                  | `SmFilletGeom::GetRailVertexuse`           |
//! | [`FilletGeom::set_fillet_surface`], [`FilletGeom::set_fillet_geom_type`], [`FilletGeom::set_rail`] | `SetFilletSurface`, `SetFilletGeomType`, `SetRail` |
//! | [`FilletBrep::trim_geom`]                       | `SmFilletGeom::Trim`                       |
//! | [`evaluate_mate`]                               | `sm_EvaluateMate`                          |
//! | [`surface_drop_point`]                          | `sm_SurfaceDropPoint`                      |
//! | [`two_pnts_intersection`]                       | `sm_TwoPntsIntersection`                   |
//! | [`SurfaceHandle`] (private `CliffHandle` for `CalcCliffRailIntEdge`) | the surface object `SmSolution` names in a surface point solve |
//! | [`find_stepoff_uv`]                             | `sm_FindStepoffUV`                         |
//! | [`classify_face_point`]                         | `sm_ClassifyFacePoint`                     |
//! | [`interpolate_endpts_and_tangents`]             | `sm_InterpolateEndptsAndTangents`          |
//! | [`adjust_uv_on_seam`]                           | `sm_AdjustUVOnSeam`                        |
//! | [`create_cubic_rail_rail_interpolant`]          | `sm_CreateCubicRailRailInterpolant`        |
//! | [`cleanup_noise`], [`clean_up_noise`]           | `sm_CleanupNoise`, `smos_CleanUpNoise` (`SmMath.cpp`, no owning unit) |
//! | [`examine_n_fix_fillet_geoms`], [`examine_n_fix_fillet_geoms_with_solvers`] | `sm_ExamineNFixFilletGeoms` |
//! | [`join_verts_by_capping`]                       | `JoinVertsByCapping`                       |
//! | [`check_seam_out`], [`check_seam_on`]           | `sm_CheckSeamOut`, `sm_CheckSeamOn`        |
//! | [`is_order_correct`]                            | `sm_IsOrderCorrect`                        |
//! | [`set_surface_closure`]                         | `sm_SetSurfaceClosure`                     |
//! | [`find_mark_for_context2`]                      | `sm_FindMarkForContext2`                   |
//!
//! Deviations:
//! - **Object model.** Upstream's `SmFilletVertexuse`, `SmFilletVertex`,
//!   `SmFilletEdgeuse` and `SmFilletEdge` derive from the topology classes and live in
//!   the pseudo B-rep `SmFilletBrep` (an `SmBrep`). Here [`FilletBrep`] owns a
//!   [`topology::Brep`](crate::topology::Brep) holding the topology records of the pseudo B-rep and keeps the
//!   fillet-specific members in side tables keyed by the topology ids
//!   ([`FilletBrep::fillet_vertex`], ...); every pseudo-B-rep vertex, edge, edge use and
//!   vertex use made by the fillet code has an entry. `m_pEdgeListHead` is
//!   [`FilletBrep::edge_list`]. The `SmFilletGeom` objects referenced from the pseudo
//!   B-rep's edge uses (upstream: owned by the fillet solvers) are stored in the
//!   [`FilletBrep`] as well and addressed by [`FilletGeomId`]. `SmFilletSolver*`,
//!   `SmFilletCorner*` and `SmFilletGeom*` pointers are the opaque [`FilletSolverId`],
//!   [`FilletCornerId`] and [`FilletGeomId`] (identity only, never dereferenced here).
//!   `m_pOrigEdge`, `m_pOrigFace` and `m_apSplitFaces` are ids into the *target*
//!   B-rep, `m_pFilletBrepEdge1/2` ids into the *fillet* B-rep; callers pass those
//!   B-reps explicitly.
//! - **Destructors.** The topology arenas are append-only, so `~SmFilletVertex` and
//!   `~SmFilletEdge` ([`FilletBrep::delete_fillet_vertex`],
//!   [`FilletBrep::delete_fillet_edge`]) unlink the deleted uses from their owners'
//!   lists (`SmTopology::~SmTopology`), drop the fillet side-table entries, and for an
//!   edge drop its curve and remove it from [`FilletBrep::edge_list`]; the unlinked
//!   topology records stay in the arenas, unreferenced. As upstream, a deleted vertex's
//!   edge uses keep their (dangling) vertex use id.
//! - **Constructors.** `SmFilletEdgeuse(SmFilletBrep*)` needs the pseudo B-rep's
//!   infinite region and its first shell (`SmBrep::GetInfiniteRegion`,
//!   `SmBrep::MakeShellVertexTopology`, `SmRegion::GetShells`): `GetShells` is
//!   `topology.shell`'s, with no attribute filter as upstream's default;
//!   `GetInfiniteRegion` is `topology.brep_p1`'s accessor. `SmFilletBrep()` runs
//!   `SmBrep()`, which creates that region: [`FilletBrep::new`] makes it as
//!   `topology.brep_p3`'s constructor does ([`Brep::new_with_infinite_region`]).
//!   It has no kernel, so the rest of `SmBrep()` (the context's zone tolerance and size
//!   settings, and the `SM_NO_CONSTRUCTION` notification) is not applied to the pseudo
//!   B-rep; it keeps `Brep::new`'s tolerance. `MakeShellVertexTopology` is
//!   `topology.brep_p2`'s; the rest of the edge use constructor (the shell-owned edge
//!   use with no fillet geometry) is ported behind them. `SmFilletGeom(pFilletSolver, eType)` copies the
//!   solver's offset surfaces with `SmOffsetSurface::Copy` (the kernel stands for the
//!   solver's creation context; its status is ignored upstream, so a failed copy leaves
//!   `NULL`, and only [`SolidError::Unported`] propagates). That constructor leaves `m_dOrientations` and `m_bCapped`
//!   uninitialised; they start as `0.0` and `false` here.
//! - **Transferred fillet surface.** After `MakeFaceBrep` the surface belongs to a face of
//!   the intermediate fillet B-rep and upstream's `GetFilletSurface()` keeps returning the
//!   pointer. [`FilletGeom::fillet_surface`] / [`FilletGeom::fillet_surface_mut`] take
//!   that B-rep ([`FilletSurfaceOwner`]) and resolve the face's surface in it; callers
//!   that run before any face is made pass `None`, and a transferred surface without
//!   (or with another) owner is refused with `InvalidInput`.
//! - **Trim failures (#483).** With `Kernel::fixes.fillet_trim_status` enabled,
//!   `trim_geom` propagates curve/surface trim and interval-intersection errors.
//!   Default behaviour drops ordinary statuses and installs unset intersections,
//!   as pinned C++ does. Earlier successful edits and parameter snapping remain;
//!   the operation is not transactional.
//! - **Arguments.** Out-params become return values; `SmContext` arguments are the
//!   [`Kernel`]; `int iDebugLevel` arguments and debug drawing are dropped.
//!   `sm_TwoPntsIntersection` takes the start and end *points* of its `SmVertex`
//!   arguments. The `SmFilletSolver` of `sm_FindStepoffUV` is the co-ported
//!   [`ConstantRadiusAssistedFs`] (its edge uses and `GetThisApproxTol3d`);
//!   [`FilletGeom::new`] and [`FilletGeom::offset_surface`] take the solver base
//!   ([`FilletSolver`]) they copy from or fall back to explicitly.
//!   `SmSurfParamType` closures are [`SurfParamType`]. `sm_IsOrderCorrect` indexes a
//!   slice of [`TsectPnt`] values (upstream: an array of pointers) and fails on an index
//!   out of range. `sm_FindMarkForContext2` searches a slice of [`MarkLock`] for a
//!   context index and returns the position of the first match.
//!   `sm_ExamineNFixFilletGeoms` takes the two geometries' solvers (upstream:
//!   `GetFilletSolver()`, an opaque id here) as co-ported [`ConstantRadiusAssistedFs`]
//!   values; a geometry whose adjusting path needs a solver it does not have is a
//!   null-pointer error (upstream dereferences it). Upstream's `pAdjustFS` is any
//!   `SmFilletSolver` and only base members are read (`GetSurface(k)`, `m_pSurfaces`);
//!   the signature commits to the one solver kind; it could take the
//!   [`crate::blend::fillet_solver::p1::FilletSolver`] base that every solver of
//!   `blend.fillet_standard_solver_p1` and `blend.fillet_custom_solver` now holds.
//! - **Surface cache flags.** `sm_SurfaceDropPoint` and `sm_FindStepoffUV` temporarily
//!   turn off the surface cache's point test (`m_bPointTestEnabled`) and turn on its
//!   boundary-curve processing around `GlobalPointSolve`, so every solution is kept
//!   unclassified. The port solves with
//!   [`Surface::global_point_solve_point_test_off`] (the same switch for this solve,
//!   so a face-owned surface's solutions are not classified against the trim
//!   boundaries); `m_bProcessBoundaryCurves` defaults to `TRUE`, so its switch changes
//!   nothing. `sm_SurfaceDropPoint`'s
//!   own cache fetch (`smsurf_GetSurfaceCache` + `NER`) is ported: a surface whose
//!   cache cannot be built (its Bezier decomposition fails, as for UB-166's u direction)
//!   returns `SM_ERR_NULL_POINTER` before any solve; the solve then fetches the cache
//!   again (there is no cache manager yet), which costs time, not results.
//! - **Statuses.** Ignored upstream statuses (`Unitize` in
//!   `sm_InterpolateEndptsAndTangents`, `Trim` and `Intersect` in `SmFilletGeom::Trim`)
//!   are ignored here too (`Unitize` of a zero vector yields `(0, 0, 1)`, a failed
//!   interval intersection the "inside out" interval), except that an
//!   [`SolidError::Unported`] is always propagated. Null dereferences upstream
//!   (missing rails, curves, uses) are [`SolidError::Upstream`] with
//!   `SM_ERR_NULL_POINTER`; a point classification object of the wrong kind where
//!   upstream casts blindly is [`SolidError::InvalidInput`].
//! - **Record writes.** `SmVertex::SetPoint` (in `CalcVertOnVert`,
//!   `CalcCliffRailIntEdge`) and `pRail->SetCurve(pIsoCrv, TRUE)` (in
//!   `sm_ExamineNFixFilletGeoms`) notify `SM_NO_CHANGE_GEOMETRY`; the pseudo B-rep has
//!   no notification environment, so the port applies the resets that notification
//!   performs directly: the cached gaps of the vertex's uses, and for the edge the UV
//!   trim curve, drop-curve record and cached edge/face gap of each edge use (its
//!   mate's gap too) and the cached gaps of their vertex uses. The examine routine
//!   then drops the new rail onto the solver's offset surface with its offset distance
//!   at `0` over its `GetNaturalUVDomain`: `SmSurface::DropCurve`
//!   (`intersect.surface_drop_lib_p3`, the general drop on a copy of the offset surface)
//!   then runs; a failed drop skips the rail and a single UV curve becomes the mate
//!   edge use's UV curve through `SetUVCurve` with its defaults.
//! - **Difftest coverage.** The shim builds plain `SmBSplineSurface` / `SmBSplineCurve`
//!   geometry, except for [`evaluate_mate`], which is also compared on a real `SmPlane`
//!   (with and without its NURB) and a canonical `SmSurfOfRevolution` of a line (an
//!   `SmCylinder` / `SmCone` cannot be a [`Surface`] yet: the cone kind's dispatch gap
//!   in `surface.cone_p1`); analytic-kind paths inside the other surface callees are
//!   never compared.
//! - **Tolerance classes.** A `double` handed to an `SmZoneTol3d` / `SmApproxTol3d`
//!   parameter is converted exactly there ([`zone_tol3d`], [`approx_tol3d`]:
//!   `USE_DEFAULT` substitution, then `fabs`): `sm_SurfaceDropPoint` and
//!   `sm_FindStepoffUV` (`GlobalPointSolve`), `sm_ClassifyFacePoint` (the face
//!   tolerance returned as an `SmZoneTol3d`), `JoinVertsByCapping` (`LiftCurve`) and the
//!   examine path (`DropCurve`). `sm_TwoPntsIntersection` hands its tolerance to
//!   `PointBasedSurfaceIntersect` through `SM_CAST_APPROXTOL3D_PTR` (a pointer cast, no
//!   conversion), so it stays raw there.
//! - **Unported callees.** `SmSurface::GlobalCurveIntersect` (in
//!   [`FilletBrep::calc_cliff_rail_int_edge`]) stops at the unwired
//!   `SmSurfaceDropCurve::DoTrace` call of `intersect.surface_drop_lib_p1` (its stub
//!   carries the label `intersect.surface_drop_curve`);
//!   `SmFace::CreateUVTrimCurves` (`topology.face_p3`, reached through the wired
//!   `SmFace::CalculateUVDomainFromUVTrimCurves` of `topology.face_p1`) and the
//!   unported callees of `SmFace::Point3DClassify` (wired to `query::face::p1`) in
//!   `sm_ClassifyFacePoint`;
//!   `SmTemporaryRadiusChange` (`blend.fillet_executive_p2`) inside the wired
//!   `SmFilletSolver::RailRailIntersect` of `sm_CreateCubicRailRailInterpolant` (the
//!   cubic built from its result is ported behind it; the solvers are `SmFilletSolver*`
//!   upstream, here `&mut` [`FilletSolver`]s because its virtual callees may change
//!   them). Every stub replaces only its call.
//! - **Bounds.** `sm_ExamineNFixFilletGeoms` copies at most the smaller control net
//!   row; indices are checked. No input-driven recursion.

use std::collections::BTreeMap;

use crate::blend::fillet_classification::FilletClassObject;
use crate::blend::fillet_corner::p3::{FilletCorner, FilletExecutiveData};
use crate::blend::fillet_custom_solver::{ConstantRadiusAssistedFs, OffsetSurface};
use crate::blend::fillet_solver::p1::{FilletSolver, FilletSolverOps};
use crate::curve::curve::p1::GlobalPointSolveOptions;
use crate::curve::curve::Curve;
use crate::curve::hermite_curve::HermiteCurve;
use crate::error::{EntityRef, Result, SolidError};
use crate::geom::context::MarkLock;
use crate::geom::extent1d::Extent1d;
use crate::geom::extent2d::Extent2d;
use crate::geom::geom_utility::p1::line_line_closest_point;
use crate::geom::global_solver::{SolutionRequested, SolverOperation};
use crate::geom::solution_array::{ObjectKind, SolutionArray, SolutionObject};
use crate::geom::tol::{approx_tol3d, zone_tol3d, USE_DEFAULT};
use crate::geom::vector2d::{Point2, Vec2};
use crate::intersect::curve_class::p1::CurveClassification;
use crate::intersect::point_class::{PointClassType, PointClassification};
use crate::intersect::surface_intersector::p1::{SrfIndex, TsectPnt};
use crate::intersect::surface_intersector::p4::SnapHook;
use crate::kernel::Kernel;
use crate::math::{Point3, Vec3, BIG_DOUBLE, EFF_ZERO, EFF_ZERO_SQRT, PI, UNDEF_DOUBLE};
use crate::nurbs::b_spline_curve::p1::{BSplineCurveForm, CanonicalData, KnotType};
use crate::nurbs::b_spline_curve::BSplineCurve;
use crate::nurbs::b_spline_curve_n_lib::TrimMode;
use crate::nurbs::b_spline_surface::p1::SurfParamType;
use crate::nurbs::b_spline_surface::BSplineSurface;
use crate::nurbs::b_spline_surface_n_lib::p2::OrientType;
use crate::nurbs::knots::Side;
use crate::nurbs::math::CPoint;
use crate::surface::surface::p1::get_surface_cache;
use crate::surface::surface::p2::PointIntersection;
use crate::surface::surface::p4::NoObject;
use crate::surface::surface::p5::DropPointOptions;
use crate::surface::surface::p7::drop_vectors_at;
use crate::surface::surface::{Surface, SurfaceKind};
use crate::topology::edge::{self as edge_unit, set_interval};
use crate::topology::edgeuse::p1::{self as eu1, face as edgeuse_face, mate, primary_edgeuse};
use crate::topology::edgeuse::p2::{evaluate_binormal_step_off, StepOffOptions};
use crate::topology::face::p1::calculate_uv_domain_from_uv_trim_curves;
use crate::topology::face::p2 as face2;
use crate::topology::vertex::vertexuses;
use crate::topology::vertexuse as vertexuse_unit;
use crate::topology::{
    Brep, EdgeId, Edgeuse, EdgeuseId, EdgeuseOwner, FaceId, RegionId, ShellId, VertexId,
    VertexuseId, VertexuseOwner,
};

const OP_EVALUATE_MATE: &str = "blend::fillet_geom::p1::evaluate_mate";
const OP_SURFACE_DROP_POINT: &str = "blend::fillet_geom::p1::surface_drop_point";
const OP_TWO_PNTS: &str = "blend::fillet_geom::p1::two_pnts_intersection";
const OP_STEPOFF: &str = "blend::fillet_geom::p1::find_stepoff_uv";
const OP_CLASSIFY: &str = "blend::fillet_geom::p1::classify_face_point";
const OP_EXAMINE: &str = "blend::fillet_geom::p1::examine_n_fix_fillet_geoms";
const OP_ORDER: &str = "blend::fillet_geom::p1::is_order_correct";
const OP_VERTEX: &str = "blend::fillet_geom::p1::FilletBrep::fillet_vertex";
const OP_EDGE: &str = "blend::fillet_geom::p1::FilletBrep::fillet_edge";
const OP_EDGEUSE: &str = "blend::fillet_geom::p1::FilletBrep::fillet_edgeuse";
const OP_VERTEXUSE: &str = "blend::fillet_geom::p1::FilletBrep::fillet_vertexuse";
const OP_GEOM: &str = "blend::fillet_geom::p1::FilletBrep::geom";
const OP_VERT_ON_VERT: &str = "blend::fillet_geom::p1::FilletBrep::calc_vert_on_vert";
const OP_CLIFF: &str = "blend::fillet_geom::p1::FilletBrep::calc_cliff_rail_int_edge";
const OP_FIND_EDGE: &str = "blend::fillet_geom::p1::FilletBrep::find_fillet_brep_edge";
const OP_RAIL_VU: &str = "blend::fillet_geom::p1::FilletBrep::rail_vertexuse";
const OP_TRIM: &str = "blend::fillet_geom::p1::FilletBrep::trim_geom";
const OP_OFFSET: &str = "blend::fillet_geom::p1::FilletGeom::offset_surface";
const OP_SET_OFFSET: &str = "blend::fillet_geom::p1::FilletGeom::set_offset_surface";

/// `SM_ERR_BAD_INTERSECTIONS`.
pub use crate::error::SM_ERR_BAD_INTERSECTIONS;
fn upstream(operation: &'static str, code: i32) -> SolidError {
    SolidError::Upstream {
        operation,
        code,
        entity: None,
    }
}

/// `SM_DEG2RAD`.
fn deg2rad(deg: f64) -> f64 {
    deg * (PI / 180.0)
}

// ---- enums --------------------------------------------------------------------------

/// `SmFilletErrorType`: where a fillet failed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum FilletErrorType {
    /// `SM_FILERR_OK`.
    #[default]
    Ok = 0,
    /// `SM_FILERR_EXEC_UNINITIALIZED`.
    ExecUninitialized = 1,
    /// `SM_FILERR_INVALID_INPUT`.
    InvalidInput = 2,
    /// `SM_FILERR_VERTEX_PROBLEM`.
    VertexProblem = 3,
    /// `SM_FILERR_EDGE_PROBLEM`.
    EdgeProblem = 4,
    /// `SM_FILERR_BAD_INT`.
    BadInt = 5,
    /// `SM_FILERR_BAD_TRIM`.
    BadTrim = 6,
    /// `SM_FILERR_BAD_MERGE`.
    BadMerge = 7,
    /// Not an upstream code (the pin's enum ends at `SM_FILERR_BAD_MERGE`). The "blend does not
    /// fit its faces" refusal of the SolidCraft opt-ins (the `fixes.fillet_refuse_*` flags that
    /// refuse a blend larger than its faces). Only those opt-ins record it; with them off the port
    /// reports pin codes only.
    NoRoom = 8,
    /// `SM_FILERR_CORNER_UNSUPPORTED` (SolidCraft change, tangency-labs/smlib@a73cf5e): a
    /// filleted vertex no `SmFilletCorner` type handles. This port keeps its existing codes
    /// 0..=8 (pinned 0..=7 plus `NoRoom` = 8) and gives the new code 9; the fork's enum has
    /// `SM_FILERR_NOT_EXACT` = 9 and its
    /// `SM_FILERR_CORNER_UNSUPPORTED` = 10, but this port defines no `NOT_EXACT` code. It is
    /// not the C API's `SMLIB_ERR_CORNER_UNSUPPORTED` (-1111), which is a capi status and has
    /// no mapping here. Only `fixes.fillet_vertex_error_diagnostics` records it (#1469); with
    /// it off the port reports pin codes only.
    CornerUnsupported = 9,
    /// `SM_FILERR_NOT_EXACT` (SolidCraft change, tangency-labs/smlib@8ba4667, WR-631): a cliff
    /// overflow whose removal region cannot be closed exactly (a boundary edge on no single
    /// face's surface, a side edge that is not a line). The fork numbers it 9 (and
    /// `SM_FILERR_CORNER_UNSUPPORTED` 10); this port, whose code 9 is already
    /// [`FilletErrorType::CornerUnsupported`], gives it 10. Only `fixes.fillet_cliff_overflow`
    /// records it.
    NotExact = 10,
    /// `SM_FILERR_OVERFLOW_FIRST` (SolidCraft change, tangency-labs/smlib@241f7ba, WR-634):
    /// `CreateFilletBrep` stopped after classifying the rails, building nothing
    /// (`SetClassifyOnly`, or `SetOverflowFirst` when blends of several edges overflow
    /// across cliffs); `GetOverflowEdges` holds the edges whose blends overflow. The fork
    /// numbers it one past its `SM_FILERR_CORNER_UNSUPPORTED` (11); this port gives it 11,
    /// after its own [`FilletErrorType::NotExact`]. Only the session's
    /// `set_overflow_first`/`set_classify_only` record it.
    OverflowFirst = 11,
}

/// `SmFilletCornerType`: the kind of corner where fillets meet.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum FilletCornerType {
    /// `SM_FCR_UNKNOWN`.
    #[default]
    Unknown = 0,
    /// `SM_FCR_OPEN`.
    Open = 1,
    /// `SM_FCR_DEGENERATE`.
    Degenerate = 2,
    /// `SM_FCR_1_x_1`.
    OneByOne = 3,
    /// `SM_FCR_2_x_2`.
    TwoByTwo = 4,
    /// `SM_FCR_3_x_2_MIXED`.
    ThreeByTwoMixed = 5,
    /// `SM_FCR_4_x_3`.
    FourByThree = 6,
    /// `SM_FCR_N_x_1_CLOSED`.
    NByOneClosed = 7,
    /// `SM_FCR_N_x_1`.
    NByOne = 8,
    /// `SM_FCR_N_x_2`.
    NByTwo = 9,
    /// `SM_FCR_N_x_N`.
    NByN = 10,
    /// `SM_FCR_N_x_N_CONVEX`.
    NByNConvex = 11,
    /// `SM_FCR_N_x_N_CONCAVE`.
    NByNConcave = 12,
}

/// `SmFilStatus`: the state of a fillet computation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum FilStatus {
    /// `SM_FIL_UNPROCESSED`.
    #[default]
    Unprocessed = 0,
    /// `SM_FIL_PROCESSED`.
    Processed = 1,
    /// `SM_FIL_FAILURE`.
    Failure = 2,
    /// `SM_FIL_SURF_INT_FAILURE`.
    SurfIntFailure = 3,
    /// `SM_FE_END_PNT_DROP_FAILURE`.
    EndPntDropFailure = 4,
    /// `SM_FE_TO_BE_SQUEEZED`.
    ToBeSqueezed = 5,
    /// `SM_FE_CUBIC_RAIL_RAIL_INTERPOLATE`.
    CubicRailRailInterpolate = 6,
    /// `SM_FV_NO_INT_RAIL_EU`: unable to intersect the fillet rail curve with a side
    /// edge.
    NoIntRailEu = 7,
    /// `SM_FV_SOLVER_NOT_CONVERGE`.
    SolverNotConverge = 8,
    /// `SM_FV_TO_BE_DELETED`.
    ToBeDeleted = 9,
    /// `SM_FS_SURF_TRACING_FAILURE`.
    SurfTracingFailure = 10,
    /// `SM_FS_SELF_INT_HANDLING_FAILURE`.
    SelfIntHandlingFailure = 11,
    /// `SM_FS_SURF_SKINNING_FAILURE`.
    SurfSkinningFailure = 12,
}

impl FilStatus {
    /// The status with upstream's enum value `code`, if any.
    #[must_use]
    pub const fn from_code(code: i64) -> Option<Self> {
        Some(match code {
            0 => Self::Unprocessed,
            1 => Self::Processed,
            2 => Self::Failure,
            3 => Self::SurfIntFailure,
            4 => Self::EndPntDropFailure,
            5 => Self::ToBeSqueezed,
            6 => Self::CubicRailRailInterpolate,
            7 => Self::NoIntRailEu,
            8 => Self::SolverNotConverge,
            9 => Self::ToBeDeleted,
            10 => Self::SurfTracingFailure,
            11 => Self::SelfIntHandlingFailure,
            12 => Self::SurfSkinningFailure,
            _ => return None,
        })
    }
}

/// `SmFilletVertexType`: how a fillet vertex's position is computed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum FilletVertexType {
    /// `SM_FV_FILLET_X_EDGEUSE`.
    FilletXEdgeuse = 0,
    /// `SM_FV_FILLET_X_FILLET`.
    FilletXFillet = 1,
    /// `SM_FV_FILLET_X2_FILLETS`.
    FilletX2Fillets = 2,
    /// `SM_FV_MATE`.
    Mate = 3,
    /// `SM_FV_ON_VERTEX`.
    OnVertex = 4,
    /// `SM_FV_ON_CROSS_SECTION`.
    OnCrossSection = 5,
    /// `SM_FV_CLIFF_RAIL_X_EDGE`.
    CliffRailXEdge = 6,
    /// `SM_FV_RAIL_END`.
    RailEnd = 7,
    /// `SM_FV_RAIL_X_RAIL`.
    RailXRail = 8,
    /// `SM_FV_RAIL_X_EDGEUSE`.
    RailXEdgeuse = 9,
    /// `SM_FV_RAIL_X_VERTEX`.
    RailXVertex = 10,
    /// `SM_FV_RAIL_X_EXTENDED_EDGEUSE`.
    RailXExtendedEdgeuse = 11,
    /// `SM_FV_SETBACK`.
    Setback = 12,
    /// `SM_FV_UNKNOWN`.
    #[default]
    Unknown = 13,
    /// The fork's `SM_FV_JOIN_SECTION` (543d25a; WR-697): a Join's shared section, its end
    /// on the first blend's side (`CalcJoinSection`). Fork `SM_FV_JOIN_SECTION` = 13;
    /// renumbered to 16 because 13 is the pinned `SM_FV_UNKNOWN`. Not in the pinned enum,
    /// so it has no upstream code ([`Self::from_code`]).
    JoinSection = 16,
    /// = fork `SM_FV_PRECOMPUTED` (61547af; smlib#104; fork value 14): placed by its
    /// corner's own build (a setback fill's base point). Not in the pinned enum, so it has
    /// no upstream code ([`Self::from_code`]).
    Precomputed = 14,
}

impl FilletVertexType {
    /// The type with upstream's enum value `code`, if any.
    #[must_use]
    pub const fn from_code(code: i64) -> Option<Self> {
        Some(match code {
            0 => Self::FilletXEdgeuse,
            1 => Self::FilletXFillet,
            2 => Self::FilletX2Fillets,
            3 => Self::Mate,
            4 => Self::OnVertex,
            5 => Self::OnCrossSection,
            6 => Self::CliffRailXEdge,
            7 => Self::RailEnd,
            8 => Self::RailXRail,
            9 => Self::RailXEdgeuse,
            10 => Self::RailXVertex,
            11 => Self::RailXExtendedEdgeuse,
            12 => Self::Setback,
            13 => Self::Unknown,
            _ => return None,
        })
    }
}

/// How a fillet surface is trimmed (`SmBoundaryTrimmingType`); discriminants are the
/// upstream values. `blend.fillet_standard_solver_p1` (PR #168) re-exports it at
/// `blend::fillet_standard_solver::p1::BoundaryTrimmingType`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum BoundaryTrimmingType {
    /// `SM_BT_NONE`.
    #[default]
    None = 0,
    /// `SM_BT_MINIMAL`.
    Minimal = 1,
    /// `SM_BT_MAXIMAL`.
    Maximal = 2,
    /// `SM_BT_BEVEL`.
    Bevel = 3,
    /// `SM_BT_BLEND`.
    Blend = 4,
}

/// `SmFilletEdgeType`: what a fillet edge is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum FilletEdgeType {
    /// `SM_FE_BLENDING_RAIL`.
    BlendingRail = 0,
    /// `SM_FE_CROSS_SECTION`.
    CrossSection = 1,
    /// `SM_FE_CLIFF_RAIL`.
    CliffRail = 2,
    /// `SM_FE_FILLET_END`.
    FilletEnd = 3,
    /// `SM_FE_FILLET_X_FILLET`.
    FilletXFillet = 4,
    /// `SM_FE_FILLET_X_SIDE_FACE`.
    FilletXSideFace = 5,
    /// `SM_FE_ON_EDGE`.
    OnEdge = 6,
    /// `SM_FE_ON_EXTEND_EDGE`.
    OnExtendEdge = 7,
    /// `SM_FE_PRECOMPUTED`.
    Precomputed = 8,
    /// `SM_FE_RAIL`.
    Rail = 9,
    /// `SM_FE_RAIL_EXTENSION`.
    RailExtension = 10,
    /// `SM_FE_RAIL_RAIL_INTERPOLATION`.
    RailRailInterpolation = 11,
    /// `SM_FE_SETBACK_RAIL`.
    SetbackRail = 12,
    /// `SM_FE_SPLIT_FACE`.
    SplitFace = 13,
    /// `SM_FE_UNKNOWN`.
    #[default]
    Unknown = 14,
}

impl FilletEdgeType {
    /// The type with upstream's enum value `code`, if any.
    #[must_use]
    pub const fn from_code(code: i64) -> Option<Self> {
        Some(match code {
            0 => Self::BlendingRail,
            1 => Self::CrossSection,
            2 => Self::CliffRail,
            3 => Self::FilletEnd,
            4 => Self::FilletXFillet,
            5 => Self::FilletXSideFace,
            6 => Self::OnEdge,
            7 => Self::OnExtendEdge,
            8 => Self::Precomputed,
            9 => Self::Rail,
            10 => Self::RailExtension,
            11 => Self::RailRailInterpolation,
            12 => Self::SetbackRail,
            13 => Self::SplitFace,
            14 => Self::Unknown,
            _ => return None,
        })
    }
}

/// `SmFilletGeomType`: what a fillet geometry is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum FilletGeomType {
    /// `SM_FG_DEFAULT`.
    #[default]
    Default = 0,
    /// `SM_FG_BLENDS`.
    Blends = 1,
    /// `SM_FG_CLIFF_ROLLOVER`.
    CliffRollover = 2,
    /// `SM_FG_TANGENT_ROLLOVER`.
    TangentRollover = 3,
    /// `SM_FG_CLIFF_SIDE_PATCH`.
    CliffSidePatch = 4,
    /// `SM_FG_GAP_FILLER`.
    GapFiller = 5,
    /// `SM_FG_CORNER_FILLET`.
    CornerFillet = 6,
}

impl FilletGeomType {
    /// The type with upstream's enum value `code`, if any.
    #[must_use]
    pub const fn from_code(code: i64) -> Option<Self> {
        Some(match code {
            0 => Self::Default,
            1 => Self::Blends,
            2 => Self::CliffRollover,
            3 => Self::TangentRollover,
            4 => Self::CliffSidePatch,
            5 => Self::GapFiller,
            6 => Self::CornerFillet,
            _ => return None,
        })
    }
}

// ---- opaque identities ---------------------------------------------------------------

/// The identity of an `SmFilletSolver*` (unit `blend.fillet_solver_p1`): a back
/// pointer that is never dereferenced here.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct FilletSolverId(pub u32);

/// The identity of an `SmFilletCorner*` (unit `blend.fillet_corner_p1`): a back
/// pointer that is never dereferenced here.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct FilletCornerId(pub u32);

const OP_CORNER: &str = "blend::fillet_geom::p1::CornerLookup::corner";

/// How the fillet geometry calculators reach the `SmFilletCorner` a [`FilletCornerId`]
/// names (upstream's `GetFilletCorner()` pointer, dereferenced) and the executive
/// members a corner reads (`GetExtendedSurface`).
///
/// [`CornerLookup::default`] is a caller without an executive (a standalone entry
/// point): an empty corner table and an empty extended-surface map.
#[derive(Debug, Clone, Copy, Default)]
pub struct CornerLookup<'c> {
    /// The executive's corner table (`m_vFilletCorners`), indexed by the id (`id.0`);
    /// `None`: the caller has none.
    pub table: Option<&'c [FilletCorner]>,
    /// The corner whose method is running and its id (`SmFilletCorner::CalcCornerVertGeom`
    /// / `CalcCornerEdgeGeom` on its own vertices and edges, while it is borrowed out of
    /// any table): an id equal to it resolves to it before the table.
    pub this: Option<(Option<FilletCornerId>, &'c FilletCorner)>,
    /// The executive's members the corners read; `None`: the caller has none.
    pub exec: Option<&'c FilletExecutiveData>,
}

impl<'c> CornerLookup<'c> {
    /// The executive's corner table `corners`, without executive data.
    #[must_use]
    pub const fn table(corners: &'c [FilletCorner]) -> Self {
        Self {
            table: Some(corners),
            this: None,
            exec: None,
        }
    }

    /// Only the running corner `corner` (with its id `id`) and the executive data it
    /// reads: another corner's id is `SM_ERR_NULL_POINTER` (upstream's corner methods
    /// only reach their own vertices and edges).
    #[must_use]
    pub const fn of_corner(
        id: Option<FilletCornerId>,
        corner: &'c FilletCorner,
        exec: &'c FilletExecutiveData,
    ) -> Self {
        Self {
            table: None,
            this: Some((id, corner)),
            exec: Some(exec),
        }
    }

    /// Lookup backed by [`FilletExecutiveData::corners`] (`SmFilletExecutive` routines).
    #[must_use]
    pub const fn of_executive(exec: &'c FilletExecutiveData) -> Self {
        Self {
            table: None,
            this: None,
            exec: Some(exec),
        }
    }

    /// The corner `id` (`GetFilletCorner()`, dereferenced).
    ///
    /// # Errors
    ///
    /// `SM_ERR_NULL_POINTER` for an id neither the running corner nor in the table (a
    /// caller without a corner store holds an empty table).
    pub fn corner(&self, id: FilletCornerId) -> Result<&'c FilletCorner> {
        if let Some((this_id, this)) = self.this {
            if this_id == Some(id) {
                return Ok(this);
            }
        }
        if let Some(exec) = self.exec {
            if let Some(c) = exec.corners.get(&id) {
                return Ok(c);
            }
        }
        // upstream dereferences the corner pointer; one this caller cannot resolve is
        // the NULL its NER would return for
        self.table
            .and_then(|table| usize::try_from(id.0).ok().and_then(|i| table.get(i)))
            .ok_or_else(|| SolidError::null_pointer(OP_CORNER))
    }

    /// `pCorner->GetExtendedSurface(pOriginalFace)`
    /// ([`FilletCorner::extended_surface`]): the extended surface the executive holds
    /// for `face`, `None` when it has none.
    ///
    /// # Errors
    ///
    /// None: a caller without executive data holds an empty map (`None` for every
    /// face).
    pub fn extended_surface(
        &self,
        corner: &FilletCorner,
        face: FaceId,
    ) -> Result<Option<&'c Surface>> {
        match self.exec {
            Some(exec) => Ok(corner.extended_surface(exec, face)),
            // a caller without an executive holds an empty m_vExtendedSurfacesMap
            None => Ok(None),
        }
    }
}

/// A fillet geometry stored in a [`FilletBrep`] (an `SmFilletGeom*`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct FilletGeomId(pub u32);

// ---- type codes ----------------------------------------------------------------------

/// `SmFilletEdgeuse_TYPE` (`TOPO_BASE_TYPE + 31`).
pub const FILLET_EDGEUSE_TYPE: i64 = 16031;
/// `SmFilletVertexuse_TYPE` (`TOPO_BASE_TYPE + 32`).
pub const FILLET_VERTEXUSE_TYPE: i64 = 16032;
/// `SmFilletEdge_TYPE` (`TOPO_BASE_TYPE + 33`).
pub const FILLET_EDGE_TYPE: i64 = 16033;
/// `SmFilletVertex_TYPE` (`TOPO_BASE_TYPE + 34`).
pub const FILLET_VERTEX_TYPE: i64 = 16034;
/// `SmFilletGeom_TYPE` (`TOPO_BASE_TYPE + 35`).
pub const FILLET_GEOM_TYPE: i64 = 16035;
/// `SmFilletBrep_TYPE` (`CONT_BASE_TYPE + 94`).
pub const FILLET_BREP_TYPE: i64 = 12094;

/// `SmFilletEdgeuse::GetClassString`.
pub const FILLET_EDGEUSE_CLASS_STRING: &str = "SmFilletEdgeuse";
/// `SmFilletEdgeuse::GetTypeString`.
pub const FILLET_EDGEUSE_TYPE_STRING: &str = "SmFilletEdgeuse_TYPE";
/// `SmFilletVertexuse::GetClassString`.
pub const FILLET_VERTEXUSE_CLASS_STRING: &str = "SmFilletVertexuse";
/// `SmFilletVertexuse::GetTypeString`.
pub const FILLET_VERTEXUSE_TYPE_STRING: &str = "SmFilletVertexuse_TYPE";
/// `SmFilletEdge::GetClassString`.
pub const FILLET_EDGE_CLASS_STRING: &str = "SmFilletEdge";
/// `SmFilletEdge::GetTypeString`.
pub const FILLET_EDGE_TYPE_STRING: &str = "SmFilletEdge_TYPE";
/// `SmFilletVertex::GetClassString`.
pub const FILLET_VERTEX_CLASS_STRING: &str = "SmFilletVertex";
/// `SmFilletVertex::GetTypeString`.
pub const FILLET_VERTEX_TYPE_STRING: &str = "SmFilletVertex_TYPE";

/// `SmFilletVertexuse::IsKindOf`: [`FILLET_VERTEXUSE_TYPE`], then the `SmVertexuse`
/// chain.
#[must_use]
pub const fn fillet_vertexuse_is_kind_of(t: i64) -> bool {
    t == FILLET_VERTEXUSE_TYPE || crate::topology::vertexuse::is_kind_of(t)
}

/// `SmFilletVertex::IsKindOf`: [`FILLET_VERTEX_TYPE`], then the `SmVertex` chain.
#[must_use]
pub const fn fillet_vertex_is_kind_of(t: i64) -> bool {
    t == FILLET_VERTEX_TYPE || crate::topology::vertex::is_kind_of(t)
}

/// `SmFilletEdgeuse::IsKindOf`: [`FILLET_EDGEUSE_TYPE`], then the `SmEdgeuse` chain.
#[must_use]
pub const fn fillet_edgeuse_is_kind_of(t: i64) -> bool {
    t == FILLET_EDGEUSE_TYPE || eu1::is_kind_of(t)
}

/// `SmFilletEdge::IsKindOf`: [`FILLET_EDGE_TYPE`], then the `SmEdge` chain.
#[must_use]
pub const fn fillet_edge_is_kind_of(t: i64) -> bool {
    t == FILLET_EDGE_TYPE || edge_unit::is_kind_of(t)
}

// ---- records -------------------------------------------------------------------------

/// The fillet members of a pseudo-B-rep vertex use (`SmFilletVertexuse`): the UV
/// parameter of the use on the fillet surface and the fillet solver's result.
#[derive(Debug, Clone, PartialEq)]
pub struct FilletVertexuse {
    /// `m_vUVPoint`: the UV parameter on the fillet surface.
    pub uv_point: Point2,
    /// `m_vTsectPnt`: the computed result of the fillet solver.
    pub tsect_pnt: TsectPnt,
}

impl Default for FilletVertexuse {
    fn default() -> Self {
        Self::new()
    }
}

impl FilletVertexuse {
    /// `SmFilletVertexuse()`: both surfaces' UV positions and derivatives of the
    /// intersection point set to `(-SM_BIG_DOUBLE, -SM_BIG_DOUBLE)`; the UV point is
    /// `SmPoint2d()`'s `(SM_UNDEF_DOUBLE, SM_UNDEF_DOUBLE)`.
    #[must_use]
    pub fn new() -> Self {
        let mut tsect_pnt = TsectPnt::new();
        for srf in [SrfIndex::First, SrfIndex::Second] {
            *tsect_pnt.uv_pos_mut(srf) = Point2::new(-BIG_DOUBLE, -BIG_DOUBLE);
            *tsect_pnt.uv_deriv_mut(srf) = Vec2::new(-BIG_DOUBLE, -BIG_DOUBLE);
        }
        Self {
            uv_point: Point2::UNDEF,
            tsect_pnt,
        }
    }

    /// `GetTsectPnt`.
    #[must_use]
    pub const fn tsect_pnt(&self) -> &TsectPnt {
        &self.tsect_pnt
    }

    /// `GetTsectPnt` (the reference upstream returns, for writing).
    pub fn tsect_pnt_mut(&mut self) -> &mut TsectPnt {
        &mut self.tsect_pnt
    }

    /// `GetUVPoint`.
    #[must_use]
    pub const fn uv_point(&self) -> Point2 {
        self.uv_point
    }

    /// `SetUVPoint`.
    pub fn set_uv_point(&mut self, uv_point: Point2) {
        self.uv_point = uv_point;
    }

    /// `SetTsectPnt`.
    pub fn set_tsect_pnt(&mut self, tsect_pnt: &TsectPnt) {
        self.tsect_pnt = tsect_pnt.clone();
    }
}

/// The fillet members of a pseudo-B-rep vertex (`SmFilletVertex`).
#[derive(Debug, Clone, PartialEq)]
pub struct FilletVertex {
    /// `m_eType`.
    pub vertex_type: FilletVertexType,
    /// `m_vPointClass`: the map to the original (target) B-rep.
    pub point_class: PointClassification<EntityRef>,
    /// `m_pMate[2]`: the matching vertices on the other rail curves.
    pub mates: [Option<VertexId>; 2],
    /// `m_eStatus`.
    pub status: FilStatus,
    /// `m_cpCorner`: the corner this vertex belongs to.
    pub corner: Option<FilletCornerId>,
    /// `m_bTangentEnd` (the fork's tangency-labs/smlib@856b54e, under WR-600's
    /// `fillet_nx1_tangent_side_edge_same_convexity`): a rail's tangent end, where it
    /// crosses a tangent seam into the end face. Always `false` without the fix.
    pub tangent_end: bool,
}

impl FilletVertex {
    /// `SmFilletVertex(SmFilletCorner*)` (CO-PORTED from `blend.fillet_geom_p2`): type
    /// unknown, an empty classification with the system zone tolerance
    /// (`SmTol::GetZoneTol3d()`), no mates, unprocessed.
    #[must_use]
    pub fn new(k: &Kernel, corner: Option<FilletCornerId>) -> Self {
        Self {
            vertex_type: FilletVertexType::Unknown,
            point_class: PointClassification::new(zone_tol3d(k, USE_DEFAULT)),
            mates: [None, None],
            status: FilStatus::Unprocessed,
            corner,
            tangent_end: false,
        }
    }

    /// `IsTangentEnd` (the fork's tangency-labs/smlib@856b54e).
    #[must_use]
    pub const fn is_tangent_end(&self) -> bool {
        self.tangent_end
    }

    /// `SetTangentEnd` (the fork's tangency-labs/smlib@856b54e).
    pub fn set_tangent_end(&mut self, tangent_end: bool) {
        self.tangent_end = tangent_end;
    }

    /// `CopyPointClass`.
    pub fn copy_point_class(&mut self, pc: &PointClassification<EntityRef>) {
        self.point_class = *pc;
    }

    /// `GetMate(lIndex)`; `None` for an index past the two mates (upstream reads out
    /// of bounds).
    #[must_use]
    pub fn mate(&self, index: usize) -> Option<VertexId> {
        self.mates.get(index).copied().flatten()
    }

    /// `GetStatus`.
    #[must_use]
    pub const fn status(&self) -> FilStatus {
        self.status
    }

    /// `GetPointClassification`.
    #[must_use]
    pub const fn point_classification(&self) -> &PointClassification<EntityRef> {
        &self.point_class
    }

    /// `GetPointClassification` (the reference upstream returns, for writing).
    pub fn point_classification_mut(&mut self) -> &mut PointClassification<EntityRef> {
        &mut self.point_class
    }

    /// `GetOriginalTParam`.
    #[must_use]
    pub const fn original_t_param(&self) -> f64 {
        self.point_class.t_param()
    }

    /// `GetOriginalUV`.
    #[must_use]
    pub const fn original_uv(&self) -> Point2 {
        self.point_class.uv_param()
    }

    /// `GetPointClass`.
    #[must_use]
    pub const fn point_class(&self) -> PointClassType {
        self.point_class.point_class()
    }

    /// `GetPointClassObject`: the target B-rep object the classification maps to.
    #[must_use]
    pub const fn point_class_object(&self) -> Option<EntityRef> {
        self.point_class.object()
    }

    /// `GetFilletCorner`.
    #[must_use]
    pub const fn fillet_corner(&self) -> Option<FilletCornerId> {
        self.corner
    }

    /// `GetFilletVertexType`.
    #[must_use]
    pub const fn fillet_vertex_type(&self) -> FilletVertexType {
        self.vertex_type
    }

    /// `IsProcessed`.
    #[must_use]
    pub fn is_processed(&self) -> bool {
        self.status == FilStatus::Processed
    }

    /// `SetMate(lIndex, pMate)`; an index past the two mates is ignored (upstream
    /// writes out of bounds).
    pub fn set_mate(&mut self, index: usize, mate: Option<VertexId>) {
        if let Some(slot) = self.mates.get_mut(index) {
            *slot = mate;
        }
    }

    /// `SetStatus`.
    pub fn set_status(&mut self, status: FilStatus) {
        self.status = status;
    }

    /// `SetFilletCorner`.
    pub fn set_fillet_corner(&mut self, corner: Option<FilletCornerId>) {
        self.corner = corner;
    }

    /// `SetFilletVertexType`.
    pub fn set_fillet_vertex_type(&mut self, vertex_type: FilletVertexType) {
        self.vertex_type = vertex_type;
    }

    /// `SetOriginalTParam` (`SetTParam(dT)` without snapping).
    pub fn set_original_t_param(&mut self, t: f64) {
        self.point_class.set_t_param(t, false);
    }

    /// `SetOriginalUV`.
    pub fn set_original_uv(&mut self, uv: Point2) {
        self.point_class.set_uv_param(uv);
    }

    /// `SetPointClass`.
    pub fn set_point_class(&mut self, point_class: PointClassType, object: Option<EntityRef>) {
        self.point_class.set_class_object(point_class, object);
    }
}

/// The fillet members of a pseudo-B-rep edge use (`SmFilletEdgeuse`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct FilletEdgeuse {
    /// `m_pFilletGeom`: the fillet geometry owning this use.
    pub fillet_geom: Option<FilletGeomId>,
}

impl FilletEdgeuse {
    /// `GetFilletGeom`.
    #[must_use]
    pub const fn fillet_geom(&self) -> Option<FilletGeomId> {
        self.fillet_geom
    }
}

/// The fillet members of a pseudo-B-rep edge (`SmFilletEdge`).
#[derive(Debug, Clone, PartialEq)]
pub struct FilletEdge {
    /// `m_eType`.
    pub edge_type: FilletEdgeType,
    /// `m_dDeviation`: deviation of the curve.
    pub deviation: f64,
    /// `m_pOrigEdge`: the target B-rep edge this curve is on.
    pub orig_edge: Option<EdgeId>,
    /// `m_pOrigFace`: the target B-rep face this curve attaches to.
    pub orig_face: Option<FaceId>,
    /// `m_apSplitFaces`: the new target B-rep faces when `orig_face` was split by this
    /// edge.
    pub split_faces: Vec<FaceId>,
    /// `m_pCurveClass`: the classification of the rail.
    pub curve_class: Option<CurveClassification<FilletClassObject>>,
    /// `m_cpCorner`: the fillet corner that made this edge.
    pub corner: Option<FilletCornerId>,
    /// `m_eStatus`.
    pub status: FilStatus,
    /// `m_pFilletBrepEdge1`: the fillet B-rep edge matching this edge geometrically.
    pub fillet_brep_edge1: Option<EdgeId>,
    /// `m_pFilletBrepEdge2`: a second fillet B-rep edge, when this edge was split.
    pub fillet_brep_edge2: Option<EdgeId>,
}

impl FilletEdge {
    /// The members `SmFilletEdge(SmFilletBrep*, SmFilletCorner*)` initialises
    /// (CO-PORTED from `blend.fillet_geom_p2`); the constructor itself is
    /// [`FilletBrep::new_fillet_edge`].
    #[must_use]
    pub const fn with_corner(corner: Option<FilletCornerId>) -> Self {
        Self {
            edge_type: FilletEdgeType::Unknown,
            deviation: 0.0,
            orig_edge: None,
            orig_face: None,
            split_faces: Vec::new(),
            curve_class: None,
            corner,
            status: FilStatus::Unprocessed,
            fillet_brep_edge1: None,
            fillet_brep_edge2: None,
        }
    }

    /// `GetCurveClass`.
    #[must_use]
    pub const fn curve_class(&self) -> Option<&CurveClassification<FilletClassObject>> {
        self.curve_class.as_ref()
    }

    /// `GetFilletBrepEdge`.
    #[must_use]
    pub const fn fillet_brep_edge(&self) -> Option<EdgeId> {
        self.fillet_brep_edge1
    }

    /// `GetFilletBrepEdges`: the non-null fillet B-rep edges, first then second.
    #[must_use]
    pub fn fillet_brep_edges(&self) -> Vec<EdgeId> {
        let mut edges = Vec::new();
        if let Some(e) = self.fillet_brep_edge1 {
            edges.push(e);
        }
        if let Some(e) = self.fillet_brep_edge2 {
            edges.push(e);
        }
        edges
    }

    /// `GetFilletCorner`.
    #[must_use]
    pub const fn fillet_corner(&self) -> Option<FilletCornerId> {
        self.corner
    }

    /// `GetFilletEdgeType`.
    #[must_use]
    pub const fn fillet_edge_type(&self) -> FilletEdgeType {
        self.edge_type
    }

    /// `GetName`: the type's name, or `None` for the types `GetName` leaves the buffer
    /// untouched for.
    #[must_use]
    pub const fn name(&self) -> Option<&'static str> {
        Some(match self.edge_type {
            FilletEdgeType::CrossSection => "SM_FE_CROSS_SECTION",
            FilletEdgeType::FilletXFillet => "SM_FE_FILLET_X_FILLET",
            FilletEdgeType::FilletXSideFace => "SM_FE_FILLET_X_SIDE_FACE",
            FilletEdgeType::RailRailInterpolation => "SM_FE_RAIL_RAIL_INTERPOLATION",
            FilletEdgeType::OnEdge => "SM_FE_ON_EDGE",
            FilletEdgeType::OnExtendEdge => "SM_FE_ON_EXTEND_EDGE",
            FilletEdgeType::FilletEnd => "SM_FE_FILLET_END",
            FilletEdgeType::SetbackRail => "SM_FE_SETBACK_RAIL",
            FilletEdgeType::RailExtension => "SM_FE_RAIL_EXTENSION",
            FilletEdgeType::Rail => "SM_FE_RAIL",
            _ => return None,
        })
    }

    /// `GetOriginalEdge`.
    #[must_use]
    pub const fn original_edge(&self) -> Option<EdgeId> {
        self.orig_edge
    }

    /// `GetOriginalFace`.
    #[must_use]
    pub const fn original_face(&self) -> Option<FaceId> {
        self.orig_face
    }

    /// `GetSplitFaces`.
    #[must_use]
    pub fn split_faces(&self) -> &[FaceId] {
        &self.split_faces
    }

    /// `GetStatus`.
    #[must_use]
    pub const fn status(&self) -> FilStatus {
        self.status
    }

    /// `SetCurveClass`.
    pub fn set_curve_class(&mut self, curve_class: Option<CurveClassification<FilletClassObject>>) {
        self.curve_class = curve_class;
    }

    /// Install an indexed classification with its explicit legacy namespace.
    ///
    /// # Errors
    /// Handle-conversion errors; no existing record is replaced on failure.
    pub fn set_indexed_curve_class(
        &mut self,
        class: Option<&CurveClassification<EntityRef>>,
    ) -> Result<()> {
        self.curve_class = class
            .map(|class| class.map_objects(&mut |o| Ok(FilletClassObject::Legacy(o))))
            .transpose()?;
        Ok(())
    }

    /// `SetFilletEdgeType`.
    pub fn set_fillet_edge_type(&mut self, edge_type: FilletEdgeType) {
        self.edge_type = edge_type;
    }

    /// `SetFilletCorner`.
    pub fn set_fillet_corner(&mut self, corner: Option<FilletCornerId>) {
        self.corner = corner;
    }

    /// `SetOriginalEdge`.
    pub fn set_original_edge(&mut self, edge: Option<EdgeId>) {
        self.orig_edge = edge;
    }

    /// `SetOriginalFace`.
    pub fn set_original_face(&mut self, face: Option<FaceId>) {
        self.orig_face = face;
    }

    /// `AddSplitFace` (`AddUnique`).
    pub fn add_split_face(&mut self, face: FaceId) {
        if !self.split_faces.contains(&face) {
            self.split_faces.push(face);
        }
    }

    /// `SetStatus`.
    pub fn set_status(&mut self, status: FilStatus) {
        self.status = status;
    }

    /// `ClearFilletBrepEdges`: clears each fillet B-rep edge pointer that is in
    /// `edges` (called when those edges were deleted).
    pub fn clear_fillet_brep_edges(&mut self, edges: &[EdgeId]) {
        for &e in edges {
            if self.fillet_brep_edge1 == Some(e) {
                self.fillet_brep_edge1 = None;
            }
            if self.fillet_brep_edge2 == Some(e) {
                self.fillet_brep_edge2 = None;
            }
        }
    }
}

/// The one physical storage location of a fillet surface.
#[derive(Debug, Clone)]
pub enum FilletSurfaceStorage {
    /// The geometry still owns the original surface before face installation.
    Owned(Box<Surface>),
    /// The actual face owns the original surface after installation.
    ManagedFace {
        /// The issued identity of the owning body (not an arena-offset namespace).
        body: crate::geom::object::ObjectRef,
        /// The face containing the actual surface, including a failed partial face.
        face: FaceId,
    },
}

/// The intermediate fillet B-rep that owns a transferred fillet surface, with the
/// identity `MakeFaceBrep` recorded for it in [`FilletSurfaceStorage::ManagedFace`]
/// (upstream reaches the face's surface through the retained pointer).
#[derive(Debug, Clone, Copy)]
pub struct FilletSurfaceOwner<B> {
    /// The issued identity of `body` (`key_of(EntityRef::Brep(..))` at installation).
    pub identity: crate::geom::object::ObjectRef,
    /// The body (`&Brep` or `&mut Brep`).
    pub body: B,
}

const OP_FILLET_SURFACE: &str = "blend::fillet_geom::fillet_surface";

/// The owning body of a transferred surface recorded as `body`, or an error when the
/// caller passed none or another body.
fn managed_owner<B>(
    owner: Option<FilletSurfaceOwner<B>>,
    body: crate::geom::object::ObjectRef,
) -> Result<B> {
    let owner = owner.ok_or_else(|| {
        SolidError::invalid_input(
            OP_FILLET_SURFACE,
            "transferred fillet surface needs its owning body",
        )
    })?;
    if owner.identity != body {
        return Err(SolidError::invalid_input(
            OP_FILLET_SURFACE,
            "fillet surface names a foreign managed body",
        ));
    }
    Ok(owner.body)
}

/// The geometry of one fillet surface (`SmFilletGeom`): two rails, the optional centre
/// line, the fillet surface and the records of the topology built on it.
#[derive(Debug, Clone)]
pub struct FilletGeom {
    /// `m_eType`.
    pub geom_type: FilletGeomType,
    /// `m_pFilletSolver`: the solver defining the implicit geometry.
    pub solver: Option<FilletSolverId>,
    /// `m_vRails[2]`: the 3D rails (pseudo-B-rep edges).
    pub rails: [Option<EdgeId>; 2],
    /// `m_vOtherRails1`: rail edges appended to rail 0.
    pub other_rails1: Vec<EdgeId>,
    /// `m_vOtherRails2`: rail edges appended to rail 1.
    pub other_rails2: Vec<EdgeId>,
    /// `m_pCenterLineCurve`.
    pub center_line_curve: Option<Curve>,
    /// `m_pFilletSurface` (`SM_FILLETSURF_TYPE` is `SmSurface`).
    pub fillet_surface: Option<FilletSurfaceStorage>,
    /// `m_pOffSurfs[2]`: this geometry's own offset surfaces (may differ from the
    /// solver's).
    pub off_surfs: [Option<OffsetSurface>; 2],
    /// `m_dOrientations[2]`: offset directions, `+-1.0`.
    pub orientations: [f64; 2],
    /// `m_dDeviations[2]`: deviation of each 3D rail from its surface.
    pub deviations: [f64; 2],
    /// `m_bCapped[2]`: whether each end required capping.
    pub capped: [bool; 2],
    /// `m_bNeedSplit`.
    pub need_split: bool,
    /// `m_eStatus`.
    pub status: FilStatus,
    /// `m_vEdges`: the edges this geometry owns (other than rails).
    pub edges: Vec<EdgeId>,
    /// `m_vVertices`: the vertices this geometry owns.
    pub vertices: Vec<VertexId>,
    /// `m_vRefEUs`: every referenced edge use.
    pub ref_eus: Vec<EdgeuseId>,
    /// `m_vSideEUs`: the side curves' edge uses (excluding rails).
    pub side_eus: Vec<EdgeuseId>,
}

impl FilletGeom {
    /// `SmFilletGeom(pFilletSolver, eType)` (CO-PORTED from `blend.fillet_geom_p5`):
    /// no rails, curves or surface, unprocessed; with a solver, copies of its offset
    /// surfaces. The solver is its `SmFilletSolver` base (the constructor reads only
    /// `GetSurface(i)`), so any solver class passes its base.
    ///
    /// # Errors
    ///
    /// [`SolidError::Unported`] from copying a solver offset surface
    /// (`SmOffsetSurface::Copy`); any other failed copy leaves that slot `None`.
    pub fn new(
        k: &Kernel,
        solver: Option<(FilletSolverId, &FilletSolver)>,
        geom_type: FilletGeomType,
    ) -> Result<Self> {
        let mut off_surfs = [None, None];
        for (slot, i) in off_surfs.iter_mut().zip(0..2usize) {
            if let Some((_, fs)) = solver {
                *slot = match fs.surface(i)?.map(|slot| &slot.surface) {
                    // SmOffsetSurface::Copy() returns an SmSurface*, not SmOffsetSurface*;
                    // its status is ignored, so a failed copy leaves NULL
                    Some(off_srf) => match offset_surface_copy(k, off_srf) {
                        Ok(new_surf) => Some(new_surf),
                        Err(e) if e.is_unported_or_cancelled() => return Err(e),
                        Err(_) => None,
                    },
                    None => None,
                };
            }
        }
        Ok(Self {
            geom_type,
            solver: solver.map(|(id, _)| id),
            rails: [None, None],
            other_rails1: Vec::new(),
            other_rails2: Vec::new(),
            center_line_curve: None,
            fillet_surface: None,
            off_surfs,
            orientations: [0.0, 0.0],
            deviations: [0.0, 0.0],
            capped: [false, false],
            need_split: false,
            status: FilStatus::Unprocessed,
            edges: Vec::new(),
            vertices: Vec::new(),
            ref_eus: Vec::new(),
            side_eus: Vec::new(),
        })
    }

    /// `AddReferencedFilletEdgeuse` (`AddUnique`).
    pub fn add_referenced_fillet_edgeuse(&mut self, eu: EdgeuseId) {
        if !self.ref_eus.contains(&eu) {
            self.ref_eus.push(eu);
        }
    }

    /// `AddSideFilletEdgeuse` (`AddUnique`).
    pub fn add_side_fillet_edgeuse(&mut self, eu: EdgeuseId) {
        if !self.side_eus.contains(&eu) {
            self.side_eus.push(eu);
        }
    }

    /// `GetFilletGeomType`.
    #[must_use]
    pub const fn fillet_geom_type(&self) -> FilletGeomType {
        self.geom_type
    }

    /// `GetFilletSolver`.
    #[must_use]
    pub const fn fillet_solver(&self) -> Option<FilletSolverId> {
        self.solver
    }

    /// `GetStatus`.
    #[must_use]
    pub const fn status(&self) -> FilStatus {
        self.status
    }

    /// `GetSplitFlag`.
    #[must_use]
    pub const fn split_flag(&self) -> bool {
        self.need_split
    }

    /// `GetFilletEdges`: appends the owned edges to `edges`.
    pub fn fillet_edges(&self, edges: &mut Vec<EdgeId>) {
        edges.extend_from_slice(&self.edges);
    }

    /// The B-spline base of the actual retained centerline, for base-only callers.
    /// Virtual operations must use [`Self::center_line_geometry`] to retain analytic state.
    #[must_use]
    pub fn center_line_curve(&self) -> Option<&BSplineCurve> {
        use crate::curve::curve::CurveKind;
        match self.center_line_curve.as_ref()?.kind() {
            CurveKind::BSpline(curve) => Some(curve),
            CurveKind::Line(curve) => Some(curve.base()),
            CurveKind::Ellipse(curve) => Some(curve.base()),
            CurveKind::Hyperbola(curve) => Some(curve.base()),
            CurveKind::Parabola(curve) => Some(curve.base()),
            _ => None,
        }
    }

    /// `GetCenterLineCurve`: the actual object, including its analytic derived type.
    #[must_use]
    pub const fn center_line_geometry(&self) -> Option<&Curve> {
        self.center_line_curve.as_ref()
    }

    /// `GetFilletSurface() != NULL`: whether the geometry has a fillet surface, owned
    /// here or already transferred into a face (the pointer upstream keeps either way).
    #[must_use]
    pub const fn has_fillet_surface(&self) -> bool {
        self.fillet_surface.is_some()
    }

    /// `GetFilletSurface()`: the fillet surface, owned here or, after `MakeFaceBrep`
    /// transferred it, the surface of its face in the intermediate fillet B-rep.
    ///
    /// `owner` is that B-rep with the identity `MakeFaceBrep` recorded for it. Callers
    /// that run before any face is made pass `None` (no owning body exists yet).
    ///
    /// # Errors
    /// [`SolidError::InvalidInput`] for a transferred surface when `owner` is `None` or
    /// names another body; the face's own lookup errors, and `SM_ERR_NULL_POINTER` for a
    /// face without a surface.
    pub fn fillet_surface<'a>(
        &'a self,
        owner: Option<FilletSurfaceOwner<&'a Brep>>,
    ) -> Result<Option<&'a Surface>> {
        match self.fillet_surface.as_ref() {
            None => Ok(None),
            Some(FilletSurfaceStorage::Owned(surface)) => Ok(Some(surface)),
            Some(FilletSurfaceStorage::ManagedFace { body, face }) => {
                let owner = managed_owner(owner, *body)?;
                Ok(Some(owner.face(*face)?.surface.as_ref().ok_or_else(
                    || SolidError::null_pointer(OP_FILLET_SURFACE),
                )?))
            }
        }
    }

    /// `GetFilletSurface()` for writing: the surface owned here or, once transferred,
    /// the surface of its face in `owner` (see [`Self::fillet_surface`]).
    ///
    /// # Errors
    /// As [`Self::fillet_surface`].
    pub fn fillet_surface_mut<'a>(
        &'a mut self,
        owner: Option<FilletSurfaceOwner<&'a mut Brep>>,
    ) -> Result<Option<&'a mut Surface>> {
        match self.fillet_surface.as_mut() {
            None => Ok(None),
            Some(FilletSurfaceStorage::Owned(surface)) => Ok(Some(surface)),
            Some(FilletSurfaceStorage::ManagedFace { body, face }) => {
                let owner = managed_owner(owner, *body)?;
                Ok(Some(owner.face_mut(*face)?.surface.as_mut().ok_or_else(
                    || SolidError::null_pointer(OP_FILLET_SURFACE),
                )?))
            }
        }
    }

    /// `GetRail(lRailIndex)`; `None` for an index past the two rails (upstream reads
    /// out of bounds).
    #[must_use]
    pub fn rail(&self, rail_index: usize) -> Option<EdgeId> {
        self.rails.get(rail_index).copied().flatten()
    }

    /// `GetOffsetSurface(lRailIndex)`: this geometry's offset surface for the rail,
    /// else the solver's (`SmFilletSolver::GetSurface`, read from the co-ported
    /// `solver`, the geometry's [`FilletSolver`]).
    ///
    /// # Errors
    ///
    /// [`SolidError::Upstream`] (`SM_ERR_NULL_POINTER`) when the fallback is needed and
    /// `solver` is `None` (upstream dereferences `NULL`); [`SolidError::InvalidInput`]
    /// for a rail index past the two rails (upstream reads out of bounds).
    pub fn offset_surface<'a>(
        &'a self,
        rail_index: usize,
        solver: Option<&'a FilletSolver>,
    ) -> Result<Option<&'a OffsetSurface>> {
        let own = self
            .off_surfs
            .get(rail_index)
            .ok_or_else(|| SolidError::invalid_input(OP_OFFSET, "rail index past 1"))?;
        if let Some(s) = own {
            return Ok(Some(s));
        }
        let fs = solver.ok_or_else(|| SolidError::null_pointer(OP_OFFSET))?;
        Ok(fs.surface(rail_index)?.map(|slot| &slot.surface))
    }

    /// `SetOffsetSurface(lWhichSrf, pNewOffSrf)`: replaces (deleting) the rail's offset
    /// surface.
    ///
    /// # Errors
    ///
    /// [`SolidError::Upstream`] (`SM_ERR_INVALID_INPUT`) for a rail index past 1.
    pub fn set_offset_surface(
        &mut self,
        which: usize,
        new_off_srf: Option<OffsetSurface>,
    ) -> Result<()> {
        let slot = self.off_surfs.get_mut(which).ok_or_else(|| {
            SolidError::invalid_input(OP_SET_OFFSET, "offset surface index above 1")
        })?;
        *slot = new_off_srf;
        Ok(())
    }

    /// `SetFilletSurface`.
    pub fn set_fillet_surface(&mut self, surface: Option<Surface>) {
        self.fillet_surface = surface.map(|surface| FilletSurfaceStorage::Owned(Box::new(surface)));
    }

    /// `SetFilletGeomType`.
    pub fn set_fillet_geom_type(&mut self, geom_type: FilletGeomType) {
        self.geom_type = geom_type;
    }

    /// `SetRail(lIndex, pRailE)`; an index past the two rails is ignored (upstream
    /// writes out of bounds).
    pub fn set_rail(&mut self, index: usize, rail: Option<EdgeId>) {
        if let Some(slot) = self.rails.get_mut(index) {
            *slot = rail;
        }
    }
}

// ---- the pseudo B-rep ----------------------------------------------------------------

/// The pseudo B-rep holding the fillet edges and vertices (`SmFilletBrep`), with the
/// fillet members of its topology records and the fillet geometries referenced from
/// them.
#[derive(Debug, Clone)]
pub struct FilletBrep {
    /// The topology records (`SmBrep`).
    brep: Brep,
    /// `m_pEdgeListHead`'s list, in list order.
    edge_list: Vec<EdgeId>,
    vertices: BTreeMap<VertexId, FilletVertex>,
    edges: BTreeMap<EdgeId, FilletEdge>,
    edgeuses: BTreeMap<EdgeuseId, FilletEdgeuse>,
    vertexuses: BTreeMap<VertexuseId, FilletVertexuse>,
    geoms: Vec<FilletGeom>,
    /// `m_bEditingEnabled`.
    editing_enabled: bool,
}

impl Default for FilletBrep {
    /// [`FilletBrep::new`] (editing enabled, as `SmFilletBrep()` leaves it).
    fn default() -> Self {
        Self::new()
    }
}

impl FilletBrep {
    /// `SmFilletBrep()` (CO-PORTED from `blend.fillet_geom_p6`): an empty B-rep with
    /// editing enabled and `SmBrep()`'s infinite void region
    /// ([`Brep::new_with_infinite_region`]; see the module's Constructors).
    #[must_use]
    pub fn new() -> Self {
        // (cannot fail on an empty B-rep; were it to, the region stays missing and
        // `new_fillet_edgeuse` refuses it as the null upstream never has)
        let brep = Brep::new_with_infinite_region().unwrap_or_else(|_| Brep::new());
        Self {
            brep,
            edge_list: Vec::new(),
            vertices: BTreeMap::new(),
            edges: BTreeMap::new(),
            edgeuses: BTreeMap::new(),
            vertexuses: BTreeMap::new(),
            geoms: Vec::new(),
            editing_enabled: true,
        }
    }

    /// `m_bEditingEnabled`.
    #[must_use]
    pub const fn editing_enabled(&self) -> bool {
        self.editing_enabled
    }

    /// The topology records.
    #[must_use]
    pub const fn brep(&self) -> &Brep {
        &self.brep
    }

    /// The topology records, for the friend writes of construction (the fillet corner
    /// and solver units build the pseudo B-rep's topology).
    pub fn brep_mut(&mut self) -> &mut Brep {
        &mut self.brep
    }

    /// `m_pEdgeListHead`'s edges in list order.
    #[must_use]
    pub fn edge_list(&self) -> &[EdgeId] {
        &self.edge_list
    }

    /// The fillet vertices in id order.
    pub fn fillet_vertices(&self) -> impl Iterator<Item = (VertexId, &FilletVertex)> + '_ {
        self.vertices.iter().map(|(&id, v)| (id, v))
    }

    /// The fillet edge uses in id order.
    pub fn fillet_edgeuses(&self) -> impl Iterator<Item = (EdgeuseId, &FilletEdgeuse)> + '_ {
        self.edgeuses.iter().map(|(&id, e)| (id, e))
    }

    /// The fillet vertex uses in id order.
    pub fn fillet_vertexuses(&self) -> impl Iterator<Item = (VertexuseId, &FilletVertexuse)> + '_ {
        self.vertexuses.iter().map(|(&id, v)| (id, v))
    }

    /// The fillet geometries in id order.
    #[must_use]
    pub fn geoms(&self) -> &[FilletGeom] {
        &self.geoms
    }

    /// Records the fillet members of the pseudo-B-rep vertex `v` (a friend write of
    /// construction: `new (pPseudoBrep) SmFilletVertex(..)`).
    pub fn insert_fillet_vertex(&mut self, v: VertexId, record: FilletVertex) {
        self.vertices.insert(v, record);
    }

    /// Records the fillet members of the pseudo-B-rep edge `e` without adding it to
    /// [`FilletBrep::edge_list`] (a friend write of construction).
    pub fn insert_fillet_edge(&mut self, e: EdgeId, record: FilletEdge) {
        self.edges.insert(e, record);
    }

    /// Records the fillet members of the pseudo-B-rep edge use `eu` (a friend write of
    /// construction).
    pub fn insert_fillet_edgeuse(&mut self, eu: EdgeuseId, record: FilletEdgeuse) {
        self.edgeuses.insert(eu, record);
    }

    /// Records the fillet members of the pseudo-B-rep vertex use `vu` (a friend write
    /// of construction).
    pub fn insert_fillet_vertexuse(&mut self, vu: VertexuseId, record: FilletVertexuse) {
        self.vertexuses.insert(vu, record);
    }

    /// Stores a fillet geometry and returns its id.
    pub fn add_geom(&mut self, geom: FilletGeom) -> FilletGeomId {
        let id = FilletGeomId(self.geoms.len() as u32);
        self.geoms.push(geom);
        id
    }

    /// `SmFilletEdge(SmFilletBrep*, SmFilletCorner*)` (CO-PORTED from
    /// `blend.fillet_geom_p2`): a new pseudo-B-rep edge between `start` and `end`
    /// (`SmEdge()`: no curve, no uses), its fillet members, added to the edge list
    /// (`pPseudoBrep->AddEdge(this)`).
    ///
    /// # Errors
    ///
    /// Those of [`Brep::add_edge`].
    pub fn new_fillet_edge(
        &mut self,
        start: VertexId,
        end: VertexId,
        corner: Option<FilletCornerId>,
    ) -> Result<EdgeId> {
        let e = self.brep.add_edge(start, end)?;
        // SmEdge(): m_sZoneTol3d(0.0)
        self.brep.edge_mut(e)?.tolerance = 0.0;
        self.edges.insert(e, FilletEdge::with_corner(corner));
        self.add_edge(e);
        Ok(e)
    }

    /// `SmFilletEdgeuse(SmFilletBrep*)`: a new edge use connected to the first shell of
    /// the pseudo B-rep's infinite region (made with `MakeShellVertexTopology` when the
    /// region has none).
    ///
    /// # Errors
    ///
    /// The errors of `SmBrep::MakeShellVertexTopology` when the region has no shell;
    /// [`SolidError::Upstream`] (`SM_ERR_NULL_POINTER`) without an infinite region
    /// (upstream dereferences it; `SmBrep()` always makes one); [`SolidError::Upstream`]
    /// (`SM_ERR_NULL_POINTER`) when the region still has no shell (upstream reads
    /// `sShells[0]` of an empty array).
    pub fn new_fillet_edgeuse(&mut self) -> Result<EdgeuseId> {
        // upstream dereferences m_pInfiniteRegion unchecked: SmFilletBrep() runs SmBrep(),
        // which always creates the infinite region, so it is never NULL there
        let Some(reg) = infinite_region(&self.brep) else {
            return Err(SolidError::null_pointer(OP_EDGEUSE));
        };
        let mut shells = region_shells(&self.brep, reg)?;
        if shells.is_empty() {
            // Just an artifact vertex
            let (_shell, _new_v) = make_shell_vertex_topology(&mut self.brep, reg)?;
            shells = region_shells(&self.brep, reg)?;
        }
        let shell = *shells
            .first()
            .ok_or_else(|| SolidError::null_pointer(OP_EDGEUSE))?;
        // SmEdgeuse(), then m_pSorLU = sShells[0], m_tEdgeuseType = SmShell_TYPE
        let eu = self.brep.add_edgeuse_record(Edgeuse {
            owner: EdgeuseOwner::Shell(Some(shell)),
            ..Edgeuse::default()
        })?;
        // m_pFilletGeom(NULL)
        self.edgeuses.insert(eu, FilletEdgeuse::default());
        Ok(eu)
    }

    /// `SmFilletBrep::AddEdge`: appends the edge to the edge list (`PostInsert`).
    pub fn add_edge(&mut self, e: EdgeId) {
        self.edge_list.push(e);
    }

    /// `SmFilletBrep::RemoveEdge`: unlinks the edge from the edge list (the record is
    /// kept).
    pub fn remove_edge(&mut self, e: EdgeId) {
        self.edge_list.retain(|&x| x != e);
    }

    /// The fillet members of vertex `v`.
    ///
    /// # Errors
    ///
    /// [`SolidError::NotFound`] when `v` is not a fillet vertex.
    pub fn fillet_vertex(&self, v: VertexId) -> Result<&FilletVertex> {
        self.vertices.get(&v).ok_or(SolidError::NotFound {
            operation: OP_VERTEX,
            entity: EntityRef::Vertex(v),
        })
    }

    /// The fillet members of vertex `v`, for writing.
    ///
    /// # Errors
    ///
    /// [`SolidError::NotFound`] when `v` is not a fillet vertex.
    pub fn fillet_vertex_mut(&mut self, v: VertexId) -> Result<&mut FilletVertex> {
        self.vertices.get_mut(&v).ok_or(SolidError::NotFound {
            operation: OP_VERTEX,
            entity: EntityRef::Vertex(v),
        })
    }

    /// The fillet members of edge `e`.
    ///
    /// # Errors
    ///
    /// [`SolidError::NotFound`] when `e` is not a fillet edge.
    pub fn fillet_edge(&self, e: EdgeId) -> Result<&FilletEdge> {
        self.edges.get(&e).ok_or(SolidError::NotFound {
            operation: OP_EDGE,
            entity: EntityRef::Edge(e),
        })
    }

    /// The fillet members of edge `e`, for writing.
    ///
    /// # Errors
    ///
    /// [`SolidError::NotFound`] when `e` is not a fillet edge.
    pub fn fillet_edge_mut(&mut self, e: EdgeId) -> Result<&mut FilletEdge> {
        self.edges.get_mut(&e).ok_or(SolidError::NotFound {
            operation: OP_EDGE,
            entity: EntityRef::Edge(e),
        })
    }

    /// Lend actual pseudo topology and its attached rail classification separately.
    ///
    /// # Errors
    /// Missing rail/classification, or the callback's error with partial writes retained.
    pub fn with_rail_classification<T>(
        &mut self,
        rail: EdgeId,
        call: impl FnOnce(&Brep, &mut CurveClassification<FilletClassObject>) -> Result<T>,
    ) -> Result<T> {
        let record = self.edges.get_mut(&rail).ok_or_else(|| {
            SolidError::invalid_input(
                "blend::fillet_geom::with_rail_classification",
                "fillet edge is not live",
            )
        })?;
        let class = record.curve_class.as_mut().ok_or_else(|| {
            SolidError::null_pointer("blend::fillet_geom::with_rail_classification")
        })?;
        call(&self.brep, class)
    }

    /// The fillet members of edge use `eu`.
    ///
    /// # Errors
    ///
    /// [`SolidError::NotFound`] when `eu` is not a fillet edge use.
    pub fn fillet_edgeuse(&self, eu: EdgeuseId) -> Result<&FilletEdgeuse> {
        self.edgeuses.get(&eu).ok_or(SolidError::NotFound {
            operation: OP_EDGEUSE,
            entity: EntityRef::Edgeuse(eu),
        })
    }

    /// The fillet members of vertex use `vu`.
    ///
    /// # Errors
    ///
    /// [`SolidError::NotFound`] when `vu` is not a fillet vertex use.
    pub fn fillet_vertexuse(&self, vu: VertexuseId) -> Result<&FilletVertexuse> {
        self.vertexuses.get(&vu).ok_or(SolidError::NotFound {
            operation: OP_VERTEXUSE,
            entity: EntityRef::Vertexuse(vu),
        })
    }

    /// The fillet members of vertex use `vu`, for writing.
    ///
    /// # Errors
    ///
    /// [`SolidError::NotFound`] when `vu` is not a fillet vertex use.
    pub fn fillet_vertexuse_mut(&mut self, vu: VertexuseId) -> Result<&mut FilletVertexuse> {
        self.vertexuses.get_mut(&vu).ok_or(SolidError::NotFound {
            operation: OP_VERTEXUSE,
            entity: EntityRef::Vertexuse(vu),
        })
    }

    /// The fillet geometry `g`.
    ///
    /// # Errors
    ///
    /// [`SolidError::InvalidInput`] for an unknown id.
    pub fn geom(&self, g: FilletGeomId) -> Result<&FilletGeom> {
        self.geoms
            .get(g.0 as usize)
            .ok_or_else(|| SolidError::invalid_input(OP_GEOM, "unknown fillet geometry"))
    }

    /// The fillet geometry `g`, for writing.
    ///
    /// # Errors
    ///
    /// [`SolidError::InvalidInput`] for an unknown id.
    pub fn geom_mut(&mut self, g: FilletGeomId) -> Result<&mut FilletGeom> {
        self.geoms
            .get_mut(g.0 as usize)
            .ok_or_else(|| SolidError::invalid_input(OP_GEOM, "unknown fillet geometry"))
    }

    // ---- SmFilletVertexuse ----------------------------------------------------------

    /// `SmFilletVertexuse::SetProperty(pEU)`: the vertex use becomes the use at the
    /// start of edge use `eu` (`m_tVertexuseType = SmEdgeuse_TYPE`, `m_pSorLUorEU`).
    ///
    /// # Errors
    ///
    /// [`SolidError::NotFound`] for a dangling vertex use id.
    pub fn set_vertexuse_property(&mut self, vu: VertexuseId, eu: EdgeuseId) -> Result<()> {
        self.brep.vertexuse_mut(vu)?.owner = VertexuseOwner::Edgeuse(Some(eu));
        Ok(())
    }

    // ---- SmFilletVertex -------------------------------------------------------------

    /// `SmFilletVertex::GetPoint` (`m_vPoint`).
    ///
    /// # Errors
    ///
    /// [`SolidError::NotFound`] for a dangling id.
    pub fn vertex_point(&self, v: VertexId) -> Result<Point3> {
        Ok(self.brep.vertex(v)?.point)
    }

    /// `SmFilletVertex::~SmFilletVertex`: deletes the vertex's vertex uses (unlinking
    /// them from the vertex, `SmTopology::~SmTopology`) and clears the mate pointers
    /// pointing back at it; then drops the fillet members (the `SmVertex` record stays
    /// in the arena, unreferenced).
    ///
    /// # Errors
    ///
    /// [`SolidError::NotFound`] when `v` is not a fillet vertex.
    pub fn delete_fillet_vertex(&mut self, v: VertexId) -> Result<()> {
        let record = self.fillet_vertex(v)?.clone();

        // delete all vertexuses
        let uses = vertexuses(&self.brep, v)?;
        for vu in uses {
            self.vertexuses.remove(&vu);
            // ~SmTopology: m_pListOwner->Remove(this)
            self.brep.vertex_mut(v)?.vertexuses.retain(|&x| x != vu);
        }

        // clear mate pointers
        for mate in record.mates.into_iter().flatten() {
            if let Some(m) = self.vertices.get_mut(&mate) {
                if m.mates.first().copied().flatten() == Some(v) {
                    m.set_mate(0, None);
                } else if m.mates.get(1).copied().flatten() == Some(v) {
                    m.set_mate(1, None);
                }
            }
        }

        self.vertices.remove(&v);
        Ok(())
    }

    /// `SmFilletVertex::CalcVertOnVert`: a vertex of type `SM_FV_ON_VERTEX` takes the
    /// position of the target B-rep vertex its classification maps to and is
    /// processed.
    ///
    /// # Errors
    ///
    /// [`SolidError::InvalidInput`] when the classification object is not a vertex
    /// (upstream casts blindly); [`SolidError::NotFound`] for dangling ids.
    pub fn calc_vert_on_vert(&mut self, v: VertexId, target: &Brep) -> Result<()> {
        let point = match self.fillet_vertex(v)?.point_class_object() {
            Some(EntityRef::Vertex(tv)) => target.vertex(tv)?.point,
            Some(_) => {
                return Err(SolidError::invalid_input(
                    OP_VERT_ON_VERT,
                    "classification object is not a vertex",
                ))
            }
            None => return Err(SolidError::null_pointer(OP_VERT_ON_VERT)),
        };
        self.set_vertex_point(v, point)?;
        self.fillet_vertex_mut(v)?.set_status(FilStatus::Processed);
        Ok(())
    }

    /// `SmVertex::SetPoint`: `Notify(SM_NO_CHANGE_GEOMETRY)` resets the cached gaps of
    /// every vertex use of the vertex, then the point is stored.
    pub(crate) fn set_vertex_point(&mut self, v: VertexId, point: Point3) -> Result<()> {
        for vu in self.brep.vertex(v)?.vertexuses.clone() {
            let vu = self.brep.vertexuse_mut(vu)?;
            vu.vertex_edge_gap.reset();
            vu.vertex_face_gap.reset();
        }
        self.brep.vertex_mut(v)?.point = point;
        Ok(())
    }

    /// `SmFilletVertex::CalcCliffRailIntEdge`: sets the vertex to the intersection of
    /// the fillet surface with the target B-rep curve of the edge use its
    /// classification maps to, within `this_approx_tol_3d`, and marks it processed.
    ///
    /// # Errors
    ///
    /// [`SolidError::InvalidInput`] when the classification object is not an edge use
    /// (upstream casts blindly); [`SolidError::Upstream`] (`SM_ERR_NULL_POINTER`) for
    /// an edge without a curve; `SM_ERR` when no intersection is found; those of
    /// [`Surface::global_curve_intersect`].
    pub fn calc_cliff_rail_int_edge(
        &mut self,
        k: &Kernel,
        v: VertexId,
        target: &Brep,
        fillet_surface: &Surface,
        this_approx_tol_3d: f64,
    ) -> Result<()> {
        // get origBrep object mapping to this FilletVertex - known to be an Edgeuse
        let eu = match self.fillet_vertex(v)?.point_class_object() {
            Some(EntityRef::Edgeuse(eu)) => eu,
            Some(_) => {
                return Err(SolidError::invalid_input(
                    OP_CLIFF,
                    "classification object is not an edge use",
                ))
            }
            None => return Err(SolidError::null_pointer(OP_CLIFF)),
        };
        let edge = target
            .edgeuse(eu)?
            .edge
            .ok_or_else(|| SolidError::null_pointer(OP_CLIFF))?;
        let curve_3d = target
            .edge(edge)?
            .curve
            .as_ref()
            .ok_or_else(|| SolidError::null_pointer(OP_CLIFF))?;
        let ivl = curve_3d.natural_interval();

        // get FilletSurface/OrigBrepCurve intersection marking this FilletVertex Position3d
        let solutions = fillet_surface.global_curve_intersect(
            k,
            [
                CliffHandle::Curve(curve_3d),
                CliffHandle::Surface(fillet_surface),
            ],
            &fillet_surface.natural_uv_domain_with_nurb(k)?,
            curve_3d,
            &ivl,
            this_approx_tol_3d,
        )?;
        let first = solutions
            .get(0)
            .ok_or_else(|| SolidError::sm_err(OP_CLIFF))?;

        // side effect: Set SmFilletVertex::m_vPoint = XSectPoint(FilletSurface, Orig BrepCurve)
        let t = first
            .start
            .parameters
            .first()
            .copied()
            .ok_or_else(|| SolidError::sm_err(OP_CLIFF))?;
        let pnt = curve_3d.evaluate_point(k, t)?;
        self.set_vertex_point(v, pnt)?;
        self.fillet_vertex_mut(v)?.set_status(FilStatus::Processed);
        Ok(())
    }

    /// `SmFilletVertex::UpdateSplitFace`: when the target face `orig_face` was split
    /// into it and `new_face`, moves this vertex's classification to `new_face` if the
    /// vertex now lies in it ([`classify_face_point`] returns `2`).
    ///
    /// # Errors
    ///
    /// Those of [`classify_face_point`] (deferred: `topology.face_p3` and the unported
    /// callees of `SmFace::Point3DClassify`);
    /// [`SolidError::NotFound`] for dangling ids.
    pub fn update_split_face(
        &mut self,
        k: &Kernel,
        v: VertexId,
        target: &mut Brep,
        orig_face: FaceId,
        new_face: FaceId,
    ) -> Result<()> {
        let pos = self.vertex_point(v)?;
        let fv = self.fillet_vertex_mut(v)?;
        let pc = &mut fv.point_class;
        let mut which_face: i32 = -1; // Unset. values: 0: neither Face; 1: 1st Face; 2: 2nd Face; 3: both.

        if pc.face_object() == Some(EntityRef::Face(orig_face)) {
            which_face = classify_face_point(k, target, pos, orig_face, new_face)?;
            if which_face == 2 {
                pc.set_class_object(PointClassType::Face, Some(EntityRef::Face(new_face)));
            }
        }

        // It also has another Face pointer:
        if pc.face() == Some(EntityRef::Face(orig_face)) {
            if which_face < 0 {
                which_face = classify_face_point(k, target, pos, orig_face, new_face)?;
            }
            if which_face == 2 {
                pc.set_face(Some(EntityRef::Face(new_face)));
            }
        }

        Ok(())
    }

    /// `SmFilletVertex::GetFilletGeoms`: the fillet geometries of the `SM_FE_RAIL`
    /// edges connected to the vertex, in vertex use order.
    ///
    /// # Errors
    ///
    /// [`SolidError::NotFound`] for dangling ids or a use that is not a fillet record;
    /// [`SolidError::Upstream`] (`SM_ERR_NULL_POINTER`) for a vertex use without an
    /// edge use or an edge use without an edge.
    pub fn vertex_fillet_geoms(&self, v: VertexId) -> Result<Vec<FilletGeomId>> {
        let mut geoms = Vec::new();
        for vu in vertexuses(&self.brep, v)? {
            let eu = eu1::vertexuse_edgeuse(&self.brep, vu)?
                .ok_or_else(|| SolidError::null_pointer(OP_VERTEX))?;
            let e = self
                .brep
                .edgeuse(eu)?
                .edge
                .ok_or_else(|| SolidError::null_pointer(OP_VERTEX))?;

            // skip edges not of type SM_FE_RAIL
            if self.fillet_edge(e)?.fillet_edge_type() != FilletEdgeType::Rail {
                continue;
            }

            // accumulate all the FilletEdgeuse->FilletGeoms
            if let Some(g) = self.fillet_edgeuse(eu)?.fillet_geom() {
                geoms.push(g);
            }
        }
        Ok(geoms)
    }

    /// `SmFilletVertex::GetVUAtRailEnd`: the first vertex use of `v` attached to an
    /// `SM_FE_RAIL` or `SM_FE_CLIFF_RAIL` edge, skipping `opt_exclude_vu`, uses whose
    /// edge use's fillet geometry is not `opt_fillet_geom` (when given) and uses on
    /// rails other than `opt_fillet_rail` (when given); `None` when there is none.
    ///
    /// # Errors
    ///
    /// As [`FilletBrep::vertex_fillet_geoms`].
    pub fn vu_at_rail_end(
        &self,
        v: VertexId,
        opt_fillet_geom: Option<FilletGeomId>,
        opt_exclude_vu: Option<VertexuseId>,
        opt_fillet_rail: Option<EdgeId>,
    ) -> Result<Option<VertexuseId>> {
        for vu in vertexuses(&self.brep, v)? {
            let eu = eu1::vertexuse_edgeuse(&self.brep, vu)?
                .ok_or_else(|| SolidError::null_pointer(OP_VERTEX))?;
            let e = self
                .brep
                .edgeuse(eu)?
                .edge
                .ok_or_else(|| SolidError::null_pointer(OP_VERTEX))?;
            let edge_type = self.fillet_edge(e)?.fillet_edge_type();

            // when edge is a RAIL or CLIFF_RAIL type
            if edge_type == FilletEdgeType::Rail || edge_type == FilletEdgeType::CliffRail {
                // skip excluded filletVertices
                if opt_exclude_vu == Some(vu) {
                    continue;
                }

                // skip excluded filletGeoms
                let fg = self.fillet_edgeuse(eu)?.fillet_geom();
                if opt_fillet_geom.is_some() && fg != opt_fillet_geom {
                    continue;
                }

                // skip excluded fillet Rails
                if opt_fillet_rail.is_some_and(|rail| rail != e) {
                    continue;
                }

                return Ok(Some(vu));
            }
        }
        Ok(None) // Could not find it!
    }

    // ---- SmFilletEdgeuse ------------------------------------------------------------

    /// `SmFilletEdgeuse::SetFilletGeom`: sets the back pointer, adding the use to the
    /// geometry's referenced edge uses.
    ///
    /// # Errors
    ///
    /// [`SolidError::NotFound`] when `eu` is not a fillet edge use;
    /// [`SolidError::InvalidInput`] for an unknown geometry.
    pub fn set_edgeuse_fillet_geom(
        &mut self,
        eu: EdgeuseId,
        fillet_geom: Option<FilletGeomId>,
    ) -> Result<()> {
        if !self.edgeuses.contains_key(&eu) {
            return Err(SolidError::NotFound {
                operation: OP_EDGEUSE,
                entity: EntityRef::Edgeuse(eu),
            });
        }
        if let Some(g) = fillet_geom {
            self.geom_mut(g)?.add_referenced_fillet_edgeuse(eu);
        }
        if let Some(rec) = self.edgeuses.get_mut(&eu) {
            rec.fillet_geom = fillet_geom;
        }
        Ok(())
    }

    /// `SmFilletEdgeuse::SetFilletVertexuse` (`m_pVU`).
    ///
    /// # Errors
    ///
    /// [`SolidError::NotFound`] for a dangling edge use id.
    pub fn set_edgeuse_fillet_vertexuse(
        &mut self,
        eu: EdgeuseId,
        vu: Option<VertexuseId>,
    ) -> Result<()> {
        self.brep.edgeuse_mut(eu)?.vertexuse = vu;
        Ok(())
    }

    /// `SmFilletEdgeuse::SetUVCurve(pUVTrimCurve, bDeleteOldCurve, bDbgWarnLeaks)`:
    /// replaces the edge use's UV trim curve (an old curve that is not deleted is
    /// leaked upstream and only warned about; here it is always dropped).
    ///
    /// # Errors
    ///
    /// [`SolidError::NotFound`] for a dangling edge use id.
    pub fn set_edgeuse_uv_curve(
        &mut self,
        eu: EdgeuseId,
        uv_trim_curve: Option<Curve>,
        delete_old_curve: bool,
        dbg_warn_leaks: bool,
    ) -> Result<()> {
        let _ = (delete_old_curve, dbg_warn_leaks);
        self.brep.edgeuse_mut(eu)?.uv_trim_curve = uv_trim_curve;
        Ok(())
    }

    // ---- SmFilletEdge ---------------------------------------------------------------

    /// `SmFilletEdge::~SmFilletEdge`: deletes the curve classification, every edge use
    /// of the edge and its vertex use (unlinked from the vertex, `SmVertex::Remove`),
    /// then (`~SmEdge`, `~SmTopology`) the edge's curve and its place in the edge
    /// list; the fillet members are dropped (the topology records stay in the arena,
    /// unreferenced).
    ///
    /// # Errors
    ///
    /// [`SolidError::NotFound`] when `e` is not a fillet edge or an id dangles;
    /// [`SolidError::Upstream`] (`SM_ERR_NULL_POINTER`) for an edge use without a
    /// vertex use or a vertex use without a vertex.
    pub fn delete_fillet_edge(&mut self, e: EdgeId) -> Result<()> {
        self.fillet_edge(e)?;

        // delete all connected edgeuses and the edgeuses' connected vertexuses
        let uses = edge_unit::edgeuses(&self.brep, e, None, None)?;
        for eu in uses {
            let vu = self
                .brep
                .edgeuse(eu)?
                .vertexuse
                .ok_or_else(|| SolidError::null_pointer(OP_EDGE))?;
            let v = self
                .brep
                .vertexuse(vu)?
                .vertex
                .ok_or_else(|| SolidError::null_pointer(OP_EDGE))?;
            self.brep.vertex_mut(v)?.vertexuses.retain(|&x| x != vu);
            // delete pEU (~SmTopology: unlinked from the edge's list)
            self.brep.edge_mut(e)?.edgeuses.retain(|&x| x != eu);
            self.edgeuses.remove(&eu);
            // delete pVU
            self.vertexuses.remove(&vu);
        }

        // ~SmEdge: the owned curve; ~SmTopology: the edge list
        self.brep.edge_mut(e)?.curve = None;
        self.edge_list.retain(|&x| x != e);
        self.edges.remove(&e);
        Ok(())
    }

    /// `pFilletEdge->GetBrep()->DeleteEdge(pFilletEdge)` on this pseudo-B-rep: the wire
    /// edge is deleted by `SmBrep::DeleteEdge` ([`crate::topology::brep::p4::delete_edge`],
    /// which unlinks its edge uses and vertex uses, keeps a vertex use as a shell
    /// vertex use where its vertex would be left without any, and splits the shell as
    /// needed); `~SmFilletEdge` then finds no edge uses left. The fillet records of the
    /// edge, of its edge uses and of the vertex uses `DeleteEdge` deleted go with them.
    ///
    /// # Errors
    /// `SM_ERR` when editing is disabled or the edge is not a wire edge
    /// (`SmBrep::DeleteEdge`'s checks); those of the deletion.
    pub fn delete_wire_fillet_edge(&mut self, k: &mut Kernel, e: EdgeId) -> Result<()> {
        // check state - m_bEditingEnabled must be on
        if !self.editing_enabled {
            return Err(SolidError::sm_err(OP_EDGE));
        }
        self.fillet_edge(e)?;
        let uses = edge_unit::edgeuses(&self.brep, e, None, None)?;
        let mut vus = Vec::new();
        for &eu in &uses {
            if let Some(vu) = self.brep.edgeuse(eu)?.vertexuse {
                vus.push(vu);
            }
        }
        // The pseudo-B-rep's m_bEditingEnabled is this record's flag (checked above).
        let inner_editing = self.brep.editing_enabled();
        self.brep.set_editing_enabled(true);
        let deleted = crate::topology::brep::p4::with_local_env(|d| {
            crate::topology::brep::p4::delete_edge(k, &mut self.brep, d, e, None)
        });
        self.brep.set_editing_enabled(inner_editing);
        deleted?;
        for eu in uses {
            self.edgeuses.remove(&eu);
        }
        for vu in vus {
            if self.brep.vertexuse(vu).is_err() {
                self.vertexuses.remove(&vu);
            }
        }
        self.edge_list.retain(|&x| x != e);
        self.edges.remove(&e);
        Ok(())
    }

    /// `SmFilletEdge::GetOriginalUVCurve`: the UV trim curve of the primary edge use's
    /// mate.
    ///
    /// # Errors
    ///
    /// [`SolidError::Upstream`] (`SM_ERR_NULL_POINTER`) for an edge without a primary
    /// edge use or a primary use without a mate.
    pub fn original_uv_curve(&self, e: EdgeId) -> Result<Option<&Curve>> {
        let primary =
            primary_edgeuse(&self.brep, e)?.ok_or_else(|| SolidError::null_pointer(OP_EDGE))?;
        let mate_eu =
            mate(&self.brep, primary)?.ok_or_else(|| SolidError::null_pointer(OP_EDGE))?;
        Ok(self.brep.edgeuse(mate_eu)?.uv_trim_curve.as_ref())
    }

    /// `SmFilletEdge::FindFilletBrepEdge`: matches this fillet edge's curve to an edge
    /// of `fillet_brep` among `edges` (the fillet B-rep's edges) and records it as the
    /// fillet B-rep edge. Without `find_multiple_edges`, the first edge whose midpoint
    /// is within the edge tolerance of the curve midpoint (exactly, else the closest
    /// such); with it, the first two edges whose midpoints lie on the curve within the
    /// edge tolerance (exactly, else the two closest).
    ///
    /// # Errors
    ///
    /// [`SolidError::Upstream`] (`SM_ERR_NULL_POINTER`) for an edge without a curve,
    /// `SM_ERR` when no edge matches; those of the curve evaluations and point solve.
    pub fn find_fillet_brep_edge(
        &mut self,
        k: &Kernel,
        e: EdgeId,
        fillet_brep: &Brep,
        edges: &[EdgeId],
        find_multiple_edges: bool,
    ) -> Result<()> {
        self.fillet_edge(e)?;

        // get this Fillet Edge's curve
        let curve_3d = self
            .brep
            .edge(e)?
            .curve
            .as_ref()
            .ok_or_else(|| SolidError::null_pointer(OP_FIND_EDGE))?;
        if curve_3d.is_degenerate(k, EFF_ZERO, None)? {
            return Ok(());
        }

        // let sPnt = curve's midPoint
        let ivl = curve_3d.natural_interval();
        let pnt = curve_3d.evaluate_point(k, ivl.evaluate(0.5))?;

        // These values are for checking tolerance slop.
        let mut best_edge1: Option<EdgeId> = None;
        let mut best_edge2: Option<EdgeId> = None;
        let mut best_dist1 = BIG_DOUBLE;
        let mut best_dist2 = BIG_DOUBLE;
        let scaled_zero = 10.0 * EFF_ZERO * (1.0 + pnt.max_dimension());

        let record = self.edges.get_mut(&e).ok_or(SolidError::NotFound {
            operation: OP_EDGE,
            entity: EntityRef::Edge(e),
        })?;

        // First just look for a matching midpoint.
        for &pe in edges {
            let edge = fillet_brep.edge(pe)?;
            let edge_curve = edge
                .curve
                .as_ref()
                .ok_or_else(|| SolidError::null_pointer(OP_FIND_EDGE))?;

            // let sEdgePnt = edge midPoint
            let edge_pnt = edge_curve.evaluate_point(k, edge.interval.evaluate(0.5))?;

            if find_multiple_edges {
                // Drop the point onto p3DCurve
                let solutions = curve_3d.global_point_solve::<NoObject>(
                    k,
                    &ivl,
                    SolverOperation::Intersect,
                    edge_pnt,
                    edge.tolerance,
                    SolutionRequested::Single,
                    &GlobalPointSolveOptions::default(),
                )?;

                // when EdgePnt is within tolerance of FilletEdge->Curve
                if let Some(first) = solutions.get(0) {
                    let dist = first.start.solution_value;
                    if dist < scaled_zero {
                        if record.fillet_brep_edge1.is_none() {
                            record.fillet_brep_edge1 = Some(pe);
                        } else if record.fillet_brep_edge2.is_none() {
                            record.fillet_brep_edge2 = Some(pe);
                            break; // Found two good ones, all done.
                        }
                        // else: "Unexpected branch" (debug warning only)
                    } else {
                        // Close, but not a great result.
                        if dist < best_dist1 {
                            best_dist2 = best_dist1;
                            best_dist1 = dist;
                            best_edge2 = best_edge1;
                            best_edge1 = Some(pe);
                        } else if dist < best_dist2 {
                            best_dist2 = dist;
                            best_edge2 = Some(pe);
                        }
                    }
                }
            } else {
                // when distance between midpoints is less than tolerance
                let dist = edge_pnt.distance(pnt);
                if dist < edge.tolerance {
                    if dist < scaled_zero {
                        // Remember that this edge maps to this fillet edge.
                        record.fillet_brep_edge1 = Some(pe);
                        return Ok(());
                    }

                    // Close, but not a great result.
                    if dist < best_dist1 {
                        best_edge1 = Some(pe);
                        best_dist1 = dist;
                    }
                }
            }
        }

        // With `fillet_split_edge_keeps_near_half` (WR-612, fork ceb3272): looking for both
        // edges of a fillet edge split in two, one half's midpoint can lie on the curve to
        // scaled zero while the other's lies on it only to the edges' tolerance. The close
        // one is the other half: kept as the second edge, not dropped, when its ends lie on
        // the curve too (a different curve passing near the midpoint [B332] is not taken).
        if k.fixes.fillet_split_edge_keeps_near_half
            && find_multiple_edges
            && record.fillet_brep_edge1.is_some()
            && record.fillet_brep_edge2.is_none()
        {
            if let Some(best) = best_edge1.filter(|&b| Some(b) != record.fillet_brep_edge1) {
                let edge = fillet_brep.edge(best)?;
                let edge_curve = edge
                    .curve
                    .as_ref()
                    .ok_or_else(|| SolidError::null_pointer(OP_FIND_EDGE))?;
                let mut on_curve = true;
                for end in 0..2 {
                    if !on_curve {
                        break;
                    }
                    let t = if end == 0 {
                        edge.interval.min()
                    } else {
                        edge.interval.max()
                    };
                    let end_pnt = edge_curve.evaluate_point(k, t)?;
                    let ends = curve_3d.global_point_solve::<NoObject>(
                        k,
                        &ivl,
                        SolverOperation::Intersect,
                        end_pnt,
                        edge.tolerance,
                        SolutionRequested::Single,
                        &GlobalPointSolveOptions::default(),
                    )?;
                    on_curve = ends.get(0).is_some();
                }
                if on_curve {
                    record.fillet_brep_edge2 = Some(best);
                }
            }
        }

        // every filletEdge should map to a Brep edge
        if record.fillet_brep_edge1.is_some() {
            return Ok(());
        }

        // Didn't set it.  See if we have a close approach.
        record.fillet_brep_edge1 = best_edge1;
        if find_multiple_edges {
            record.fillet_brep_edge2 = best_edge2;
        }

        // If that got it, we're done.
        if record.fillet_brep_edge1.is_some() {
            return Ok(());
        }

        Err(SolidError::sm_err(OP_FIND_EDGE))
    }

    // ---- SmFilletGeom ---------------------------------------------------------------

    /// `SmFilletGeom::GetRailVertexuse(lRailIndex, lEndIndex)`: the vertex use of the
    /// rail's edge use at the given end (the primary edge use's, or its mate's when the
    /// primary use is reversed; the other mate for the end `1`).
    ///
    /// # Errors
    ///
    /// [`SolidError::InvalidInput`] for an index past 1; [`SolidError::Upstream`]
    /// (`SM_ERR_NULL_POINTER`) for a missing rail, primary edge use or mate (upstream
    /// asserts); [`SolidError::NotFound`] for dangling ids.
    pub fn rail_vertexuse(
        &self,
        g: FilletGeomId,
        rail_index: usize,
        end_index: usize,
    ) -> Result<Option<VertexuseId>> {
        if rail_index >= 2 || end_index >= 2 {
            return Err(SolidError::invalid_input(OP_RAIL_VU, "index past 1"));
        }
        let rail = self
            .geom(g)?
            .rail(rail_index)
            .ok_or_else(|| SolidError::null_pointer(OP_RAIL_VU))?;
        let mut eu = primary_edgeuse(&self.brep, rail)?
            .ok_or_else(|| SolidError::null_pointer(OP_RAIL_VU))?;
        if self.brep.edgeuse(eu)?.orientation == OrientType::Opposite {
            eu = mate(&self.brep, eu)?.ok_or_else(|| SolidError::null_pointer(OP_RAIL_VU))?;
        }
        if end_index != 0 {
            eu = mate(&self.brep, eu)?.ok_or_else(|| SolidError::null_pointer(OP_RAIL_VU))?;
        }
        Ok(self.brep.edgeuse(eu)?.vertexuse)
    }

    /// `SmFilletGeom::Trim(rTrimInterval)`: trims the rails and other rails (curve and
    /// edge interval), the centre line and the fillet surface's U domain to
    /// `trim_interval` (the curve trims may snap it to existing knots).
    ///
    /// # Errors
    ///
    /// [`SolidError::Upstream`] (`SM_ERR_NULL_POINTER`) for a missing rail;
    /// [`SolidError::Unported`] from a trim; [`SolidError::NotFound`] for dangling ids.
    /// With [`crate::kernel::UpstreamFixes::fillet_trim_status`] (or
    /// [`crate::kernel::UpstreamFixes::fillet_statuses_pass_on`]) enabled, every
    /// curve/surface trim and interval-intersection error is propagated. Earlier
    /// successful edits and parameter snapping remain when a later step fails.
    pub fn trim_geom(
        &mut self,
        k: &Kernel,
        g: FilletGeomId,
        trim_interval: &mut Extent1d,
    ) -> Result<()> {
        // fork 9b7cd48 passes these on (SER), as `fillet_trim_status` does
        let pass_on = k.fixes.fillet_trim_status || k.fixes.fillet_statuses_pass_on;
        let geom = self.geom(g)?;
        let mut rails: Vec<EdgeId> = Vec::new();
        for rail in geom.rails {
            rails.push(rail.ok_or_else(|| SolidError::null_pointer(OP_TRIM))?);
        }
        rails.extend_from_slice(&geom.other_rails1);
        rails.extend_from_slice(&geom.other_rails2);

        // Rails and OtherRails:
        for rail in rails {
            // `Trim` reads `SmTol::GetZoneTol3d(pRailCurve)`: the rail edge's tolerance
            let rail_tol = super::p5::held_curve_zone_tol_3d(k, &self.brep, Some(rail))?;
            let edge = self.brep.edge_mut(rail)?;
            if let Some(curve) = edge.curve.as_mut() {
                // may snap sIvl by tol to existing knots
                let trimmed =
                    curve.trim_with_zone_tol(k, trim_interval, TrimMode::Notify, rail_tol);
                if pass_on {
                    trimmed?;
                } else {
                    ignore_non_unported(trimmed)?;
                }
                let intersection = edge.interval.intersect(trim_interval);
                let temp = if pass_on {
                    intersection?
                } else {
                    intersection.unwrap_or_else(|_| Extent1d::new())
                };
                set_interval(&mut self.brep, rail, &temp)?;
            }
        }

        let geom = self.geom_mut(g)?;

        // Spine curve:
        if let Some(center) = geom.center_line_curve.as_mut() {
            let trimmed = center.trim(k, trim_interval, TrimMode::Notify);
            if pass_on {
                trimmed?;
            } else {
                ignore_non_unported(trimmed)?;
            }
        }

        // Fillet Surface:
        if let Some(surface) = geom.fillet_surface_mut(None)? {
            let mut domain = surface.natural_uv_domain_with_nurb(k)?;
            // Trimming is in the u-direction.
            let u_domain = domain.u_interval();
            let intersection = u_domain.intersect(trim_interval);
            let temp = if pass_on {
                intersection?
            } else {
                intersection.unwrap_or_else(|_| Extent1d::new())
            };
            domain.set_u_interval(&temp);

            // trim to domain
            let trimmed = surface.trim_with_domain(k, &mut domain);
            if pass_on {
                trimmed?;
            } else {
                ignore_non_unported(trimmed)?;
            }
        }

        Ok(())
    }
}

/// Ignores a status upstream does not check, but never a missing dependency.
fn ignore_non_unported<T>(result: Result<T>) -> Result<()> {
    match result {
        Err(error) if error.is_unported_or_cancelled() => Err(error),
        _ => Ok(()),
    }
}

/// The solution handles of `SmFilletVertex::CalcCliffRailIntEdge`'s intersection:
/// upstream's solutions point at the target curve and the fillet surface, whose
/// natural domains the solver reads back (`SmSolution::GetParameterInterval`).
#[derive(Clone, Copy)]
pub(crate) enum CliffHandle<'a> {
    Curve(&'a Curve),
    Surface(&'a Surface),
}

impl PartialEq for CliffHandle<'_> {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Curve(a), Self::Curve(b)) => std::ptr::eq(*a, *b),
            (Self::Surface(a), Self::Surface(b)) => std::ptr::eq(*a, *b),
            _ => false,
        }
    }
}

impl SolutionObject for CliffHandle<'_> {
    fn kind(&self) -> ObjectKind {
        match self {
            Self::Curve(_) => ObjectKind::Curve,
            Self::Surface(_) => ObjectKind::Surface,
        }
    }

    fn natural_interval(&self) -> Option<Extent1d> {
        match self {
            Self::Curve(c) => Some(c.natural_interval()),
            Self::Surface(_) => None,
        }
    }

    fn natural_uv_domain(&self) -> Option<Extent2d> {
        match self {
            Self::Curve(_) => None,
            // (kernel-free: a lazy analytic answers its NURB-less base's empty domain)
            Self::Surface(s) => Some(s.natural_uv_domain_if_built()),
        }
    }
}

/// The surface the point solves of `sm_SurfaceDropPoint` (and so of
/// `sm_TwoPntsIntersection`) name: upstream's solutions point at `pSurface`
/// (`SmSurface::GlobalPointSolve`, `this`, SmFilletGeom.cpp:161), whose natural UV domain
/// `SmSolution::GetParameterInterval` reads back. `SmGlobalSolver::IdenticalSolutions`
/// (SmGlobalSolver.cpp:1910-1931) merges two solutions whose parameters differ by less
/// than `1e-4` of that domain's sides, so a seam point dropped onto a closed surface keeps
/// exactly the solutions upstream keeps (`sm_TwoPntsIntersection` branches on
/// `GetSize() == 2`, SmFilletGeom.cpp:286). Compares by identity, like a pointer.
#[derive(Debug, Clone, Copy)]
pub struct SurfaceHandle<'a>(pub &'a Surface);

impl PartialEq for SurfaceHandle<'_> {
    fn eq(&self, other: &Self) -> bool {
        std::ptr::eq(self.0, other.0)
    }
}

impl SolutionObject for SurfaceHandle<'_> {
    fn kind(&self) -> ObjectKind {
        ObjectKind::Surface
    }

    fn natural_uv_domain(&self) -> Option<Extent2d> {
        // (kernel-free: a lazy analytic answers its NURB-less base's empty domain)
        Some(self.0.natural_uv_domain_if_built())
    }
}

/// The curve object a curve solve's solutions name (upstream the curve itself, `this`
/// of `SmCurve::GlobalPointSolve` / `GlobalCurveIntersect`, or the analytic replacement
/// its curve cache may make of it), with the natural interval
/// `SmSolution::GetParameterInterval` reads back from it. `SmGlobalSolver::IdenticalSolutions`
/// (SmGlobalSolver.cpp:1910-1931) merges two solutions whose parameters differ by less
/// than `1e-4` of that interval, so the solutions must name the curve, as upstream's do.
///
/// `id` tells the objects of one solve apart (two curves, and their analytic
/// replacements). Assumption: an analytic replacement carries the same interval as its
/// curve (`ivl` of the handle for it is the curve's own). That holds only if the curve
/// cache's analytic replacement keeps the B-spline's parameterisation; upstream reads the
/// replacement's own `GetNaturalInterval()`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CurveObjectHandle {
    /// Which object of the solve this is.
    pub id: u8,
    /// Its natural parameter interval.
    pub ivl: Extent1d,
}

impl SolutionObject for CurveObjectHandle {
    fn kind(&self) -> ObjectKind {
        ObjectKind::Curve
    }

    fn natural_interval(&self) -> Option<Extent1d> {
        Some(self.ivl)
    }
}

// ---- static helpers ---------------------------------------------------------------------

/// The UV point of a surface point-solve solution.
fn solution_uv<O: SolutionObject>(solutions: &SolutionArray<O>, index: usize) -> Point2 {
    solutions.get(index).map_or(Point2::new(0.0, 0.0), |s| {
        Point2::new(
            s.start.parameters.first().copied().unwrap_or(0.0),
            s.start.parameters.get(1).copied().unwrap_or(0.0),
        )
    })
}

/// `sm_EvaluateMate`: the point of a `SM_FV_MATE` vertex on `face`'s surface at `uv`,
/// using the surface's extension when `uv` is outside its natural domain.
///
/// # Errors
///
/// [`SolidError::Upstream`] (`SM_ERR_NULL_POINTER`) for a face without a surface or one
/// that is not a B-spline surface (the `SM_CAST_PTR` upstream); those of the
/// evaluations.
pub fn evaluate_mate(k: &Kernel, brep: &Brep, face: FaceId, uv: Point2) -> Result<Point3> {
    let surface =
        face2::surface(brep, face)?.ok_or_else(|| SolidError::null_pointer(OP_EVALUATE_MATE))?;
    // SM_CAST_PTR(SmBSplineSurface, ..) and NER before the domain test: B-spline surfaces
    // and the kinds deriving from them (planes, surfaces of revolution, cones, spheres,
    // tori); the other kinds fail the cast
    if !matches!(
        surface.kind(),
        SurfaceKind::BSpline(_)
            | SurfaceKind::Plane(_)
            | SurfaceKind::SurfOfRevolution(_)
            | SurfaceKind::SurfOfExtrusion(_)
            | SurfaceKind::Cone(_)
            | SurfaceKind::Sphere(_)
            | SurfaceKind::Torus(_)
            | SurfaceKind::ProceduralBlend(_)
            | SurfaceKind::BallPatch(_)
    ) {
        return Err(SolidError::null_pointer(OP_EVALUATE_MATE));
    }
    let natural_uv_domain = surface.natural_uv_domain_with_nurb(k)?;
    if natural_uv_domain.contains_point(uv, 0.0) {
        surface.evaluate_point(k, uv)
    } else {
        match surface.kind_with_nurb(k)? {
            SurfaceKind::BSpline(s) => s.evaluate_point_on_extended_surface(uv),
            SurfaceKind::Plane(p) => p.base_for_query().evaluate_point_on_extended_surface(uv),
            SurfaceKind::SurfOfRevolution(s) => s.base().evaluate_point_on_extended_surface(uv),
            SurfaceKind::SurfOfExtrusion(s) => s.base().evaluate_point_on_extended_surface(uv),
            SurfaceKind::Cone(c) => c.rev().base().evaluate_point_on_extended_surface(uv),
            SurfaceKind::Sphere(s) => s.base().base().evaluate_point_on_extended_surface(uv),
            SurfaceKind::Torus(s) => s.base().base().evaluate_point_on_extended_surface(uv),
            // (the fork's SmProceduralBlend: the net's extension, NLib on its NURB)
            SurfaceKind::ProceduralBlend(pb) => pb.net().evaluate_point_on_extended_surface(uv),
            // (the fork's SmBallPatch is an SmBSplineSurface too: its net)
            SurfaceKind::BallPatch(pb) => pb.net().evaluate_point_on_extended_surface(uv),
            _ => Err(SolidError::null_pointer(OP_EVALUATE_MATE)),
        }
    }
}

/// `sm_SurfaceDropPoint`: drops a point known to be on the surface onto it
/// (`GlobalPointSolve` with `SM_SO_INTERSECT`, every solution kept) with a tolerance
/// starting at `approx_tol / 100` and multiplied by 10 up to four times until a solution
/// is found.
///
/// # Errors
///
/// [`SolidError::Upstream`] (`SM_ERR`) when no tolerance finds a solution; those of the
/// point solve.
///
/// `handle` names `surface` in the solutions (upstream's solutions point at it).
pub fn surface_drop_point<O: SolutionObject>(
    k: &Kernel,
    surface: &Surface,
    handle: Option<O>,
    pnt: Point3,
    approx_tol: f64,
) -> Result<SolutionArray<O>> {
    // the surface cache the solves below use; a surface whose cache cannot be built
    // (its Bezier decomposition fails, UB-166's u direction) is a null pointer here
    if let Err(e) = get_surface_cache(k, surface, handle) {
        return Err(if e.is_unported_or_cancelled() {
            e
        } else {
            SolidError::null_pointer(OP_SURFACE_DROP_POINT)
        });
    }
    let domain = surface.natural_uv_domain_with_nurb(k)?;

    // for a sequence of intersection tolerance distances
    let mut dropping_tol = approx_tol / 100.0;
    for _ in 0..5 {
        // intersect the point with the surface; the double converts to the solve's
        // SmZoneTol3d parameter (USE_DEFAULT -> zone tolerance, then fabs)
        // with point testing off (`m_bPointTestEnabled = FALSE` around the solves), so
        // every solution is kept without classifying it against the trim boundaries
        let solutions = surface.global_point_solve_point_test_off::<O>(
            k,
            handle,
            &domain,
            SolverOperation::Intersect,
            pnt,
            zone_tol3d(k, dropping_tol),
            None,
            SolutionRequested::All,
        )?;
        if !solutions.is_empty() {
            return Ok(solutions);
        }
        dropping_tol *= 10.0;
    }

    // Unable to drop point
    Err(SolidError::sm_err(OP_SURFACE_DROP_POINT))
}

/// Whether the surface is closed in `param` over `domain` (`IsClosed`).
fn is_closed(
    k: &Kernel,
    surface: &Surface,
    domain: &Extent2d,
    param: SurfParamType,
) -> Result<bool> {
    Ok(surface.is_closed(k, domain, param, None, false)?.0)
}

/// `sm_TwoPntsIntersection`: the surface/surface intersection curve through a start
/// point (and optionally an end point) known to be on both surfaces, headed along
/// `direction`. The points are dropped onto both surfaces (on a closed surface, the
/// seam copy on the side `direction` points to), then `PointBasedSurfaceIntersect` traces
/// the curve at `tol_3d` with a 30 degree angle tolerance.
///
/// The drops' solutions name their surface ([`SurfaceHandle`]), as upstream's do
/// (`sm_SurfaceDropPoint`, SmFilletGeom.cpp:161): `SmGlobalSolver::IdenticalSolutions`
/// then merges seam near-duplicates within `1e-4` of the surface's UV domain, and the
/// `solutions.len() == 2` seam test (cpp:286) counts what upstream counts (review of
/// #264; with the object-less handle the tolerance was only `100 * EFF_ZERO * (1 + |s|)`).
///
/// # Errors
///
/// Those of the point drops ([`surface_drop_point`]) and of
/// [`Surface::point_based_surface_intersect`]; [`SolidError::InvalidInput`] for a zero
/// direction. `direction` is unitised in place before the intersection (upstream
/// `pDirection->Unitize()`).
pub fn two_pnts_intersection(
    k: &Kernel,
    start_pnt: Point3,
    opt_end_pnt: Option<Point3>,
    direction: &mut Vec3,
    opt_end_direction: Option<Vec3>,
    surf1: &Surface,
    surf2: &Surface,
    tol_3d: f64,
) -> Result<PointIntersection> {
    two_pnts_intersection_recording_snaps(
        k,
        start_pnt,
        opt_end_pnt,
        direction,
        opt_end_direction,
        surf1,
        surf2,
        tol_3d,
        None,
    )
}

/// Opt-in handoff for the two-point fillet path. Unhooked callers retain the
/// existing trace and contact behavior; the hook makes no whole-span guarantee.
pub(super) fn two_pnts_intersection_recording_snaps(
    k: &Kernel,
    start_pnt: Point3,
    opt_end_pnt: Option<Point3>,
    direction: &mut Vec3,
    opt_end_direction: Option<Vec3>,
    surf1: &Surface,
    surf2: &Surface,
    tol_3d: f64,
    on_snap: Option<&mut SnapHook<'_>>,
) -> Result<PointIntersection> {
    if on_snap.is_some() && opt_end_pnt.is_none() {
        return Err(SolidError::invalid_input(
            OP_TWO_PNTS,
            "snap hook needs two points",
        ));
    }

    // surface size locals
    let domain1 = surf1.natural_uv_domain_with_nurb(k)?;
    let domain2 = surf2.natural_uv_domain_with_nurb(k)?;

    let ssi_tol = tol_3d; // use caller-specified tol for SSI.
    let angle_tol = deg2rad(30.0);
    let dropping_tol = ssi_tol;

    // Drop start point onto surf1 - watch for closed surfaces
    let mut surface1_points: Vec<Point2> = Vec::new();
    let mut surface2_points: Vec<Point2> = Vec::new();
    // (the solutions name the surface they were dropped onto, as upstream's do)
    let solutions = drop_or_bad(surface_drop_point(
        k,
        surf1,
        Some(SurfaceHandle(surf1)),
        start_pnt,
        dropping_tol,
    ))?;
    let mut index11 = 0;
    // Please note that it is possible that this point lies on the seam of a closed surface.
    if solutions.len() == 2 {
        // Closed surface
        let uv = solution_uv(&solutions, 0);
        let uv_dir = drop_vector(k, surf1, uv, *direction)?;
        if (is_closed(k, surf1, &domain1, SurfParamType::U)? && uv_dir.x < 0.0)
            || (is_closed(k, surf1, &domain1, SurfParamType::V)? && uv_dir.y < 0.0)
        {
            index11 = 1;
        }
    }
    let uv11 = solution_uv(&solutions, index11);

    // Drop start point onto surf2 - watch for closed surfaces
    let solutions = drop_or_bad(surface_drop_point(
        k,
        surf2,
        Some(SurfaceHandle(surf2)),
        start_pnt,
        dropping_tol,
    ))?;
    let mut index21 = 0;
    if solutions.len() == 2 {
        // Closed surface
        let uv = solution_uv(&solutions, 0);
        let uv_dir = drop_vector(k, surf2, uv, *direction)?;
        if (is_closed(k, surf2, &domain2, SurfParamType::U)? && uv_dir.x < 0.0)
            || (is_closed(k, surf2, &domain2, SurfParamType::V)? && uv_dir.y < 0.0)
        {
            index21 = 1;
        }
    }
    let uv21 = solution_uv(&solutions, index21);

    // add start points into surfacePoint arrays
    surface1_points.push(uv11);
    surface2_points.push(uv21);

    // when given a stop point - drop it onto the surfaces
    if let Some(end_pnt) = opt_end_pnt {
        // Drop end point onto surf1 - watch for closed surfaces
        let solutions =
            surface_drop_point(k, surf1, Some(SurfaceHandle(surf1)), end_pnt, dropping_tol)?;
        let mut index12 = 0;
        if solutions.len() == 2 {
            // Closed surface
            for ii in 0..2 {
                let uv = solution_uv(&solutions, ii);
                let uv_dir = drop_vector(k, surf1, uv, *direction)?;
                if uv_dir.dot(uv - uv11) < 0.0 {
                    index12 = 1;
                    break;
                }
            }
        }
        let uv12 = solution_uv(&solutions, index12);

        // Drop end point onto surf2 - watch for closed surfaces
        let solutions =
            surface_drop_point(k, surf2, Some(SurfaceHandle(surf2)), end_pnt, dropping_tol)?;
        let mut index22 = 0;
        if solutions.len() == 2 {
            // Closed surface
            for ii in 0..2 {
                let uv = solution_uv(&solutions, ii);
                let uv_dir = drop_vector(k, surf2, uv, *direction)?;
                if uv_dir.dot(uv - uv21) < 0.0 {
                    index22 = 1;
                }
            }
        }
        let uv22 = solution_uv(&solutions, index22);

        // add dropped endPoints to SurfacePoint arrays
        surface1_points.push(uv12);
        surface2_points.push(uv22);
    }

    // SER(pDirection->Unitize()): a zero direction is stored as (0,0,1) before the
    // error is returned
    *direction = match direction.unitize() {
        Ok(unit) => unit,
        Err(e) => {
            *direction = Vec3::Z;
            return Err(e);
        }
    };

    surf1.point_based_surface_intersect_recording_snaps(
        k,
        &domain1,
        surf2,
        &domain2,
        &surface1_points,
        &surface2_points,
        [false, false],
        [Some(*direction), opt_end_direction],
        Some(ssi_tol),
        Some(angle_tol),
        on_snap,
    )
}

/// The start-point drops of `sm_TwoPntsIntersection`: an empty success is
/// `SM_ERR_BAD_INTERSECTIONS`, any other status passes through.
fn drop_or_bad<O: SolutionObject>(r: Result<SolutionArray<O>>) -> Result<SolutionArray<O>> {
    let solutions = r?;
    if solutions.is_empty() {
        return Err(upstream(OP_TWO_PNTS, SM_ERR_BAD_INTERSECTIONS));
    }
    Ok(solutions)
}

/// `DropVectors(uv, TRUE, TRUE, 1, &direction, &uv_dir)`.
fn drop_vector(k: &Kernel, surface: &Surface, uv: Point2, direction: Vec3) -> Result<Vec2> {
    let dropped = drop_vectors_at(k, surface, uv, Side::Left, Side::Left, &[direction])?;
    dropped
        .first()
        .copied()
        .ok_or_else(|| SolidError::sm_err(OP_TWO_PNTS))
}

/// `sm_FindStepoffUV`: the guess UVs for `PointOnPlaneSolve`: for each of the solver's
/// two edge uses, the point stepped off the edge along the binormal by
/// `|stepoff_dist|` at `curve_param`, dropped (closest point) onto the edge use's face
/// surface within the face's UV domain.
///
/// # Errors
///
/// [`SolidError::Upstream`] (`SM_ERR_NULL_POINTER`) for a solver without both edge
/// uses, an edge use without a face or a face without a surface; `SM_ERR` when a drop
/// finds nothing; those of the step-off evaluation and point solve.
pub fn find_stepoff_uv(
    k: &Kernel,
    brep: &mut Brep,
    solver: &ConstantRadiusAssistedFs,
    curve_param: f64,
    stepoff_dist: f64,
) -> Result<[Point2; 2]> {
    let mut uvs = [Point2::new(0.0, 0.0); 2];
    for (slot, edgeuse) in uvs.iter_mut().zip(solver.solver.edgeuses) {
        let eu = edgeuse.ok_or_else(|| SolidError::null_pointer(OP_STEPOFF))?;
        let face = edgeuse_face(brep, eu)?.ok_or_else(|| SolidError::null_pointer(OP_STEPOFF))?;
        face2::surface(brep, face)?.ok_or_else(|| SolidError::null_pointer(OP_STEPOFF))?;
        // Step off the edge along the binormal direction
        let step = evaluate_binormal_step_off(
            k,
            brep,
            eu,
            curve_param,
            stepoff_dist.abs(),
            &StepOffOptions::default(),
        )?;
        // The step-off needs the B-rep mutably, so the face's surface (checked above,
        // in upstream's order) is borrowed again after it.
        let surface =
            face2::surface(brep, face)?.ok_or_else(|| SolidError::null_pointer(OP_STEPOFF))?;
        let tol = solver.solver.approx_tol_3d;
        // Make the surface think that it is a standalone surface (point testing off).
        let solutions = surface.global_point_solve_point_test_off::<NoObject>(
            k,
            Some(NoObject),
            &face2::uv_domain(brep, face)?,
            SolverOperation::Minimize,
            step.point,
            zone_tol3d(k, tol),
            None,
            SolutionRequested::Single,
        )?;
        if solutions.is_empty() {
            return Err(SolidError::sm_err(OP_STEPOFF));
        }
        *slot = solution_uv(&solutions, 0);
    }
    Ok(uvs)
}

/// `CalculateUVDomainFromUVTrimCurves(rNewFaceDomain)` with upstream's defaults
/// (`bLimitDomain = TRUE`, no loop gaps) and its status ignored, as upstream does: on
/// any error but an unported callee the input domain stands.
fn uv_domain_from_uv_trim_curves(
    k: &Kernel,
    brep: &mut Brep,
    face: FaceId,
    domain: Extent2d,
) -> Result<Extent2d> {
    match calculate_uv_domain_from_uv_trim_curves(k, brep, face, true, false, false) {
        Ok(d) => Ok(d.domain),
        Err(e) if e.is_unported_or_cancelled() => Err(e),
        Err(_) => Ok(domain),
    }
}

/// `SmFace::Point3DClassify` ([`crate::query::face::p1::point_3d_classify`]): the
/// classification's point class and whether the call returned `SM_SUCCESS` (upstream
/// compares the status and does not propagate it). `zone_tol_3d` is
/// `SmTol::GetZoneTol3d(pOrigFace)` for both faces; the flags are upstream's `TRUE`
/// (check boundaries first), `FALSE` (target loops only), `NULL` (target loops) and
/// `TRUE` (okay to work in UV space). A failed call keeps the class written before the
/// failure; an unported callee propagates.
#[allow(clippy::too_many_arguments)]
fn point_3d_classify(
    k: &Kernel,
    brep: &mut Brep,
    face: FaceId,
    pos: Point3,
    zone_tol_3d: f64,
    check_boundaries_first: bool,
    guess_uv: Option<Point2>,
    target_loops_only: bool,
    target_loops: Option<&[crate::topology::LoopId]>,
    ok_in_uv_space: bool,
) -> Result<(PointClassType, bool)> {
    let mut pc = PointClassification::<EntityRef>::new(zone_tol_3d);
    let r = crate::query::face::p1::point_3d_classify(
        k,
        brep,
        face,
        pos,
        zone_tol_3d,
        check_boundaries_first,
        &mut pc,
        crate::query::face::p1::Point3dClassifyOptions {
            guess_uv,
            tgt_loops_only: target_loops_only,
            tgt_loops: target_loops,
            uv_space_okay: ok_in_uv_space,
        },
    );
    match r {
        Ok(()) => Ok((pc.point_class(), true)),
        Err(e) if e.is_unported_or_cancelled() => Err(e),
        Err(_) => Ok((pc.point_class(), false)),
    }
}

/// `sm_ClassifyFacePoint`: which of two faces that were one face before a split
/// contains `pos`: `0` neither, `1` `orig_face` only, `2` `new_face` only, `3` both.
/// Both surfaces get a normalised point drop (success only inside the face's trimmed UV
/// domain); when that does not decide (both or neither drop, gaps within a factor 20),
/// each face's `Point3DClassify` does.
///
/// # Errors
///
/// [`SolidError::Unported`]: `SmFace::CreateUVTrimCurves` (`topology.face_p3`, through
/// `SmFace::CalculateUVDomainFromUVTrimCurves`), the unported callees of
/// `SmFace::Point3DClassify` ([`crate::query::face::p1::point_3d_classify`]);
/// [`SolidError::Upstream`] (`SM_ERR_NULL_POINTER`) for a face without a surface.
pub fn classify_face_point(
    k: &Kernel,
    brep: &mut Brep,
    pos: Point3,
    orig_face: FaceId,
    new_face: FaceId,
) -> Result<i32> {
    let face_domain1 = face2::uv_domain(brep, orig_face)?;
    let face_domain1 = uv_domain_from_uv_trim_curves(k, brep, orig_face, face_domain1)?;

    // Use Normalize: it should be over the Face it's in, and don't bother finding the
    // closest approach if it's not.
    let (stat1, mut success1, uv1, gap1) = normalized_drop(k, brep, orig_face, pos, &face_domain1)?;
    if success1 && !face_domain1.contains_point(uv1, 0.0) {
        success1 = false;
    }

    let face_domain2 = face2::uv_domain(brep, new_face)?;
    let face_domain2 = uv_domain_from_uv_trim_curves(k, brep, new_face, face_domain2)?;

    let (stat2, mut success2, uv2, gap2) = normalized_drop(k, brep, new_face, pos, &face_domain2)?;
    if success2 && !face_domain2.contains_point(uv2, 0.0) {
        success2 = false;
    }

    // Best situation: the point drops to one Face and not the other.
    if stat1 && !stat2 {
        return Ok(1);
    }
    if success1 && !success2 {
        return Ok(1);
    }
    if stat2 && !stat1 {
        return Ok(2);
    }
    if success2 && !success1 {
        return Ok(2);
    }

    // If both succeeded, check gaps.
    if success1 {
        if gap2 > 0.0 && gap1 > gap2 * 20.0 {
            return Ok(2);
        }
        if gap1 > 0.0 && gap2 > gap1 * 20.0 {
            return Ok(1);
        }
    }

    // If we're still here, we'll have to do the more expensive point-in-Face test.
    let guess_uv = if success1 { Some(uv1) } else { None };
    // SmTol::GetZoneTol3d(pOrigFace): the face's tolerance returned as an SmZoneTol3d,
    // used for both faces
    let tol = zone_tol3d(k, face2::tolerance(brep, orig_face)?);
    let (class1, stat1) = point_3d_classify(
        k, brep, orig_face, pos, tol, true, guess_uv, false, None, true,
    )?;
    let success1 = class1 != PointClassType::Unknown;

    let guess_uv = if success2 { Some(uv2) } else { None };
    let (class2, stat2) = point_3d_classify(
        k, brep, new_face, pos, tol, true, guess_uv, false, None, true,
    )?;
    let success2 = class2 != PointClassType::Unknown;

    if stat1 && !stat2 {
        return Ok(1);
    }
    if success1 && !success2 {
        return Ok(1);
    }
    if stat2 && !stat1 {
        return Ok(2);
    }
    if success2 && !success1 {
        return Ok(2);
    }

    // Here again, bSuccess1 == bSuccess2.
    if success1 {
        return Ok(3);
    }

    // Point is on the surface, and within both Face domains, but it's not actually
    // within the boundaries of either Face. Let the caller deal with it.
    Ok(0)
}

/// `pFace->GetSurface()->DropPoint(pos, domain, NULL, success, uv, gap, multi,
/// SM_SO_NORMALIZE)`: whether the call succeeded, and its outputs.
fn normalized_drop(
    k: &Kernel,
    brep: &Brep,
    face: FaceId,
    pos: Point3,
    domain: &Extent2d,
) -> Result<(bool, bool, Point2, f64)> {
    let surface =
        face2::surface(brep, face)?.ok_or_else(|| SolidError::null_pointer(OP_CLASSIFY))?;
    let opts = DropPointOptions {
        guess_uv: None,
        operation: SolverOperation::Normalize,
        tgt_seam_side: None,
        want_solutions: false,
    };
    match surface.drop_point::<NoObject>(k, pos, domain, &opts) {
        Ok(d) => Ok((true, d.success, d.result_uv, d.gap)),
        Err(e) if e.is_unported_or_cancelled() => Err(e),
        // DropPoint sets dGap = SM_BIG_DOUBLE before failing
        Err(_) => Ok((false, false, Point2::new(0.0, 0.0), BIG_DOUBLE)),
    }
}

/// `sm_InterpolateEndptsAndTangents`: a curve of dimension `curve_dim` (2 or 3; else 3)
/// from two end points and tangents: a line when the tangents are colinear with the
/// chord, else a conic (a circular arc, or a parabola) through the tangent lines'
/// intersection when it lies between the points and not too close to either, else a
/// cubic Hermite with tangent lengths scaled by the intersection distances. The tangents
/// are unitised, then scaled for the Hermite case, in place.
///
/// # Errors
///
/// Those of the line/line closest point, the angle computation and the curve creation.
pub fn interpolate_endpts_and_tangents(
    start_pnt: Point3,
    end_pnt: Point3,
    start_vec: &mut Vec3,
    end_vec: &mut Vec3,
    curve_dim: u64,
) -> Result<BSplineCurve> {
    let curve_dim = if (2..=3).contains(&curve_dim) {
        curve_dim
    } else {
        3
    };

    // Unitize tangents  // Don't quit just because of zero vectors.
    *start_vec = start_vec.unitize_or_z();
    *end_vec = end_vec.unitize_or_z();

    // Note: IsColinearWith() returns TRUE if the points are coincident.
    let dist_between_pts = start_pnt.distance(end_pnt);

    if dist_between_pts > EFF_ZERO && start_vec.is_colinear_with(*end_vec, start_pnt, end_pnt) {
        // Will create a line first
        return BSplineCurve::create_line_segment(curve_dim, start_pnt, end_pnt);
    }

    // Will attempt to make a conic
    let (t1, t2) = line_line_closest_point(start_pnt, *start_vec, end_pnt, *end_vec)?;

    // If the intersection is between the points, the intersection parameters will
    // have opposite signs.
    let mut can_make_conic = t1 * t2 < -EFF_ZERO;

    // Also don't make conic if it hits right next to one point.
    can_make_conic &= t1.abs() > 0.1 * dist_between_pts;
    can_make_conic &= t2.abs() > 0.1 * dist_between_pts;

    let knots = [0.0, 1.0];
    if can_make_conic {
        // Make conic
        let mid_pnt = start_pnt + *start_vec * t1;
        let cntrl_poly = [start_pnt, mid_pnt, end_pnt];
        let knot_mult = [3usize, 3];
        let mut weights = [1.0, 1.0, 1.0];
        if (t1 + t2).abs() < EFF_ZERO_SQRT {
            // Make circular arc
            let vec = end_pnt - start_pnt;
            let angle = vec.angle_between(*start_vec)?;
            weights[1] = angle.cos();
            BSplineCurve::create_canonical(&CanonicalData {
                dim: curve_dim,
                degree: 2,
                control_points: &cntrl_poly,
                form: BSplineCurveForm::Unspecified,
                knot_multiplicities: &knot_mult,
                knots: &knots,
                knot_type: KnotType::Unspecified,
                weights: Some(&weights),
                trim: None,
            })
        } else {
            // Make parabola: no weights.
            BSplineCurve::create_canonical(&CanonicalData {
                dim: curve_dim,
                degree: 2,
                control_points: &cntrl_poly,
                form: BSplineCurveForm::Unspecified,
                knot_multiplicities: &knot_mult,
                knots: &knots,
                knot_type: KnotType::Unspecified,
                weights: None,
                trim: None,
            })
        }
    } else {
        // Can not make conic curve, create cubic Hermite instead
        // First, Adjust the lengths of direction vectors
        let mut t1 = t1.abs();
        let mut t2 = t2.abs();
        // Don't allow zero-length vectors (coincident control points)
        if t1 < t2 / 10.0 {
            t1 = t2 / 10.0;
        }
        if t2 < t1 / 10.0 {
            t2 = t1 / 10.0;
        }
        let sum = t1 + t2;
        *start_vec *= dist_between_pts * t1 / sum;
        *end_vec *= dist_between_pts * t2 / sum;
        let herm = HermiteCurve::new(start_pnt, *start_vec, end_pnt, *end_vec, curve_dim);
        let cntrl_poly = herm.bezier_points();
        let knot_mult = [4usize, 4];
        BSplineCurve::create_canonical(&CanonicalData {
            dim: curve_dim,
            degree: 3,
            control_points: &cntrl_poly,
            form: BSplineCurveForm::Unspecified,
            knot_multiplicities: &knot_mult,
            knots: &knots,
            knot_type: KnotType::Unspecified,
            weights: None,
            trim: None,
        })
    }
}

/// `sm_AdjustUVOnSeam`: when `uv` lies on a seam of a closed surface (within a
/// thousandth of the domain length), moves it to the other side of the seam if the
/// surface derivative across the seam there points away from `ref_direction` (angle
/// above 90 degrees).
///
/// # Errors
///
/// Those of the derivative evaluation and the angle computations.
pub fn adjust_uv_on_seam(
    k: &Kernel,
    surf: &Surface,
    ref_direction: Vec3,
    uv: &mut Point2,
) -> Result<()> {
    let domain = surf.natural_uv_domain_with_nurb(k)?;
    let min = domain.min();
    let max = domain.max();

    let (_pnt, mut du, mut dv) = surf.evaluate_1st_derivatives(k, *uv, true, true)?;

    if is_closed(k, surf, &domain, SurfParamType::U)? {
        let tolerance_2d = domain.x_length() / 1000.0;
        if (uv.x - min.x).abs() < tolerance_2d {
            let angle = du.angle_between(ref_direction)?;
            if angle > PI / 2.0 {
                uv.x += domain.x_length();
            }
        } else if (uv.x - max.x).abs() < tolerance_2d {
            du = -du; // Backwards from top of domain.
            let angle = du.angle_between(ref_direction)?;
            if angle > PI / 2.0 {
                uv.x -= domain.x_length();
            }
        }
    }

    if is_closed(k, surf, &domain, SurfParamType::V)? {
        let tolerance_2d = domain.y_length() / 1000.0;
        if (uv.y - min.y).abs() < tolerance_2d {
            let angle = dv.angle_between(ref_direction)?;
            if angle > PI / 2.0 {
                uv.y += domain.y_length();
            }
        } else if (uv.y - max.y).abs() < tolerance_2d {
            dv = -dv; // Backwards from top of domain.
            let angle = dv.angle_between(ref_direction)?;
            if angle > PI / 2.0 {
                uv.y -= domain.y_length();
            }
        }
    }

    Ok(())
}

/// `sm_CreateCubicRailRailInterpolant`: a 2D (parameter space) cubic through the
/// intersection of two solvers' rails on `face`, from `start_pnt` with `start_tangent`
/// to `end_pnt` with `end_tangent`; `bulge_factor` in `[0, 1]` sets the tangent lengths
/// (bigger is sharper). `hold_end_radii` is passed to `RailRailIntersect` (the fork's
/// `bHoldEndRadii`, tangency-labs/smlib@465b62b; `true` is upstream).
///
/// # Errors
///
/// Those of `SmFilletSolver::FindIndexOfRailOnFace` and `RailRailIntersect`
/// ([`SolidError::Unported`] at its `SmTemporaryRadiusChange`,
/// `blend.fillet_executive_p2`); [`SolidError::Upstream`] (`SM_ERR_NULL_POINTER`) for a
/// rail index past the solver's two edge uses, a missing edge use or vertex use (all
/// dereferenced unchecked upstream); `SM_ERR` when the rails do not intersect; those of
/// the angle computations and [`BSplineCurve::create_canonical`].
pub fn create_cubic_rail_rail_interpolant(
    k: &Kernel,
    brep: &mut Brep,
    fil_solver1: &mut dyn FilletSolverOps,
    fil_solver2: &mut dyn FilletSolverOps,
    face: FaceId,
    corner_vert: VertexId,
    start_pnt: Point3,
    start_tangent: Vec3,
    end_pnt: Point3,
    end_tangent: Vec3,
    bulge_factor: f64,
    hold_end_radii: bool,
) -> Result<BSplineCurve> {
    const OP: &str = "blend::fillet_geom::p1::create_cubic_rail_rail_interpolant";
    let solver_edgeuse = |fs: &FilletSolver, i: usize| {
        fs.edgeuses
            .get(i)
            .copied()
            .flatten()
            .ok_or_else(|| SolidError::null_pointer(OP))
    };
    // First, calculate the intersection of two rails
    let rail_index = fil_solver1
        .solver()
        .find_index_of_rail_on_face(brep, Some(face))?;
    let other_rail_index = fil_solver2
        .solver()
        .find_index_of_rail_on_face(brep, Some(face))?;
    // Derive guess uv point here
    let mut eu = solver_edgeuse(fil_solver1.solver(), rail_index)?;
    let eu_vertex = |brep: &Brep, eu: EdgeuseId| -> Result<(VertexuseId, Option<VertexId>)> {
        let vu = eu1::vertexuse(brep, eu)?.ok_or_else(|| SolidError::null_pointer(OP))?;
        Ok((vu, vertexuse_unit::vertex(brep, vu)?))
    };
    if eu_vertex(brep, eu)?.1 != Some(corner_vert) {
        eu = solver_edgeuse(fil_solver2.solver(), other_rail_index)?;
    }
    let (vu, _) = eu_vertex(brep, eu)?;
    // ComputeUVPoint(sUVGuess) with its default bOKToMakeUVTrimCurve = TRUE; its status
    // is ignored, so a failure leaves SmPoint2d()'s (SM_UNDEF_DOUBLE, SM_UNDEF_DOUBLE);
    // fork 9b7cd48 passes this on (SER)
    let uv_guess = match crate::error::passed_on(
        vertexuse_unit::compute_uv_point(k, brep, vu, true),
        k.fixes.fillet_statuses_pass_on,
    )? {
        Ok(uv) => uv,
        Err(e) if e.is_unported_or_cancelled() => return Err(e),
        Err(_) => Point2::new(UNDEF_DOUBLE, UNDEF_DOUBLE),
    };

    let mut tsect_pnt1 = TsectPnt::default();
    let mut tsect_pnt2 = TsectPnt::default();
    let found_intersection = FilletSolver::rail_rail_intersect(
        fil_solver1,
        fil_solver2,
        k,
        Some(&mut *brep),
        uv_guess,
        rail_index,
        other_rail_index,
        &mut tsect_pnt1,
        &mut tsect_pnt2,
        hold_end_radii,
    )?;
    if !found_intersection {
        return Err(SolidError::sm_err(OP));
    }
    let rail_srf = match rail_index {
        0 => SrfIndex::First,
        1 => SrfIndex::Second,
        _ => return Err(SolidError::null_pointer(OP)),
    };
    // SmPoint2d to SmPoint3d: z = 0
    let uv_pnt = Point3::from(tsect_pnt1.uv_pos(rail_srf));

    let vec = uv_pnt - start_pnt;
    let len = bulge_factor * vec.length();
    let angle = start_tangent.angle_between(vec)?;
    let len1 = (len / angle.cos()).abs();
    let p1 = start_pnt + start_tangent * len1;
    let vec = uv_pnt - end_pnt;
    let len = bulge_factor * vec.length();

    let angle = end_tangent.angle_between(vec)?;
    let len1 = (len / angle.cos()).abs();
    let p2 = end_pnt + end_tangent * len1;

    let cntrl_poly = [start_pnt, p1, uv_pnt, p2, end_pnt];
    let knots = [0.0, 0.5, 1.0];
    let knot_mult = [4, 1, 4];
    BSplineCurve::create_canonical(&CanonicalData {
        dim: 2,
        degree: 2,
        control_points: &cntrl_poly,
        form: BSplineCurveForm::Unspecified,
        knot_multiplicities: &knot_mult,
        knots: &knots,
        knot_type: KnotType::Unspecified,
        weights: None,
        trim: None,
    })
}

/// `smos_CleanUpNoise`: removes floating-point noise up to four decimal places
/// (`1.1300000000007` becomes `1.13`); a value with no such noise is returned
/// unchanged.
#[must_use]
pub fn clean_up_noise(x: f64) -> f64 {
    const NUM_DECIMAL_PLACES: u32 = 4;
    // let   x = dRound + dDecimals
    // where  dRound    = largest integer smaller than x
    // and    dDecimals = the decimals in x.
    let mut tol_scaled = EFF_ZERO * (1.0 + x.abs());
    let mut round = x.floor();
    let mut decimals = x - round;
    let mut incr = 1.0;
    for _ in 1..=NUM_DECIMAL_PLACES {
        // if dDecimals are equal to 1.0
        if 1.0 - decimals < tol_scaled {
            // return integer value (dRound + 1)
            round += incr;
            return round;
        }

        // when dDecimals are equal to 0.0
        if decimals < tol_scaled {
            // return integer value (dRound)
            return round;
        }

        // left shift (base 10) dDecimals so that its largest numeral is now an integer
        incr *= 0.1;
        decimals *= 10.0;
        tol_scaled *= 10.0;
        let one_digit = decimals.floor();
        decimals -= one_digit;
        round += incr * one_digit;
    }
    x // No change
}

/// `sm_CleanupNoise`: [`clean_up_noise`] on both coordinates.
#[must_use]
pub fn cleanup_noise(uv: Point2) -> Point2 {
    Point2::new(clean_up_noise(uv.x), clean_up_noise(uv.y))
}

/// `sm_ExamineNFixFilletGeoms`: at an Nx2 tangent corner where the rails of two
/// adjacent fillets (`geom1` at its start or end, `geom2` likewise) fail to meet at
/// the fillet vertices `start_fv` and `end_fv`, copies the boundary control-point row
/// of the fillet surface that does meet them (within `dist_tol`) onto the one that
/// does not (reversed when the surfaces run in opposite directions; end points only
/// when the rows differ in length) and rebuilds the adjusted surface's rails as its
/// iso-curves. Only cubic-or-higher B-spline fillet surfaces are examined; nothing is
/// done when neither surface needs adjusting.
///
/// # Errors
///
/// `solvers` are the two geometries' fillet solvers (`GetFilletSolver()`), used on the
/// adjusting path for the offset surface each rebuilt rail is dropped onto. The same
/// geometry may be passed twice (`SmFilletEdge::CalcCrossSection` does so for a closed
/// loop).
///
/// # Errors
///
/// [`SolidError::Upstream`] (`SM_ERR_NULL_POINTER`) for a geometry without a fillet
/// surface or rails, or, on the adjusting path, without a solver or a solver without
/// the rail's offset surface (upstream dereferences them); `SM_ERR` when both surfaces
/// need adjusting; those of the rail drop onto the solver's offset surface
/// (`SmSurface::DropCurve`, unit `intersect.surface_drop_lib_p3`; a failed drop only
/// skips the rail, [`SolidError::Unported`] propagates).
pub fn examine_n_fix_fillet_geoms(
    k: &Kernel,
    fb: &mut FilletBrep,
    geom1: FilletGeomId,
    at_start_of_geom1: bool,
    geom2: FilletGeomId,
    at_start_of_geom2: bool,
    start_fv: VertexId,
    end_fv: VertexId,
    dist_tol: f64,
    solvers: [Option<&mut ConstantRadiusAssistedFs>; 2],
) -> Result<()> {
    let [solver1, solver2] = solvers;
    examine_n_fix_fillet_geoms_with_solvers(
        k,
        fb,
        geom1,
        at_start_of_geom1,
        geom2,
        at_start_of_geom2,
        start_fv,
        end_fv,
        dist_tol,
        [solver1.map(|s| &s.solver), solver2.map(|s| &s.solver)],
    )
}

/// [`examine_n_fix_fillet_geoms`] with the geometries' `SmFilletSolver` bases
/// (`GetFilletSolver()`, resolved by the caller; the same solver may be passed twice).
/// The rebuilt rail is dropped onto a copy of the solver's offset surface with its
/// offset distance set to `0` (upstream sets it on the solver's surface and restores it
/// after the drop, which itself runs on a copy here).
///
/// # Errors
///
/// As [`examine_n_fix_fillet_geoms`].
#[allow(clippy::too_many_arguments, clippy::too_many_lines)]
pub fn examine_n_fix_fillet_geoms_with_solvers(
    k: &Kernel,
    fb: &mut FilletBrep,
    geom1: FilletGeomId,
    at_start_of_geom1: bool,
    geom2: FilletGeomId,
    at_start_of_geom2: bool,
    start_fv: VertexId,
    end_fv: VertexId,
    dist_tol: f64,
    solvers: [Option<&FilletSolver>; 2],
) -> Result<()> {
    let start_pnt = fb.vertex_point(start_fv)?;
    let end_pnt = fb.vertex_point(end_fv)?;

    let geoms = [geom1, geom2];
    let at_start_of_geom = [at_start_of_geom1, at_start_of_geom2];

    // check state - only high degree bspline surfaces can be examined
    {
        let surface1 = fb
            .geom(geom1)?
            .fillet_surface(None)?
            .ok_or_else(|| SolidError::null_pointer(OP_EXAMINE))?;
        let surface2 = fb
            .geom(geom2)?
            .fillet_surface(None)?
            .ok_or_else(|| SolidError::null_pointer(OP_EXAMINE))?;
        if surface1.degree_with_nurb(k, SurfParamType::U)? < 3
            || surface2.degree_with_nurb(k, SurfParamType::U)? < 3
            || !surface1.is_kind_of(BSplineSurface::TYPE)?
            || !surface2.is_kind_of(BSplineSurface::TYPE)?
        {
            // Can only fix non-analytic nurb fillets
            return Ok(());
        }
    }

    // Determine which fillet surface need be adjusted
    let mut adjust_surf = [true, true];
    let mut orient = [OrientType::Same, OrientType::Same];

    // iter each Surface
    for (((&geom, &at_start), adjust), orient_i) in geoms
        .iter()
        .zip(&at_start_of_geom)
        .zip(adjust_surf.iter_mut())
        .zip(orient.iter_mut())
    {
        let surface = fb
            .geom(geom)?
            .fillet_surface(None)?
            .ok_or_else(|| SolidError::null_pointer(OP_EXAMINE))?;
        let domain = surface.natural_uv_domain_with_nurb(k)?;
        let (uv1, uv2) = if at_start {
            (domain.evaluate(0.0, 0.0), domain.evaluate(0.0, 1.0))
        } else {
            (domain.evaluate(1.0, 0.0), domain.evaluate(1.0, 1.0))
        };

        let pnt1 = surface.evaluate_point(k, uv1)?;
        let pnt2 = surface.evaluate_point(k, uv2)?;
        let mut start_dist = start_pnt.distance(pnt1);
        let dist2 = start_pnt.distance(pnt2);
        let end_dist;
        if start_dist < dist2 {
            end_dist = end_pnt.distance(pnt2);
        } else {
            start_dist = dist2;
            end_dist = end_pnt.distance(pnt1);
            *orient_i = OrientType::Opposite;
        }

        if start_dist < dist_tol && end_dist < dist_tol {
            *adjust = false;
        }
    }

    let [adjust0, adjust1] = adjust_surf;
    if !adjust0 && !adjust1 {
        // Nothing need to be adjusted
        return Ok(());
    }
    if adjust0 && adjust1 {
        // Can not adjust both surfaces
        return Err(SolidError::sm_err(OP_EXAMINE));
    }

    // Copy one row of control points from the 'good' fillet to the 'bad' fillet.
    let (to_geom, to_at_start, from_geom, from_at_start) = if adjust0 {
        (geom1, at_start_of_geom1, geom2, at_start_of_geom2)
    } else {
        (geom2, at_start_of_geom2, geom1, at_start_of_geom1)
    };
    let copy_end_points_only;
    let from_row: Vec<CPoint>;
    {
        let from_surface = fb
            .geom_mut(from_geom)?
            .fillet_surface_mut(None)?
            .ok_or_else(|| SolidError::null_pointer(OP_EXAMINE))?;
        let Some(bs) = b_spline_net_mut(from_surface) else {
            return Ok(());
        };
        let gw = bs.get_or_create_gw_nurb()?;
        let row_index = if from_at_start { 0 } else { gw.n() };
        from_row = gw.row(row_index)?.to_vec();
    }
    let from_count = from_row.len().saturating_sub(1);
    {
        let to_surface = fb
            .geom_mut(to_geom)?
            .fillet_surface_mut(None)?
            .ok_or_else(|| SolidError::null_pointer(OP_EXAMINE))?;
        let Some(bs) = b_spline_net_mut(to_surface) else {
            return Ok(());
        };
        let gw = bs.get_or_create_gw_nurb()?;
        let to_count = gw.m();
        copy_end_points_only = from_count != to_count;
        let row_index = if to_at_start { 0 } else { gw.n() };

        let from_at = |kk: usize| -> Result<CPoint> {
            from_row
                .get(kk)
                .copied()
                .ok_or_else(|| SolidError::invalid_input(OP_EXAMINE, "control net row too short"))
        };
        let [orient0, orient1] = orient;
        if orient0 == orient1 {
            if copy_end_points_only {
                *gw.cpt_mut(row_index, 0)? = from_at(0)?;
                *gw.cpt_mut(row_index, to_count)? = from_at(from_count)?;
            } else {
                for kk in 0..=to_count {
                    *gw.cpt_mut(row_index, kk)? = from_at(kk)?;
                }
            }
        } else if copy_end_points_only {
            *gw.cpt_mut(row_index, 0)? = from_at(from_count)?;
            *gw.cpt_mut(row_index, to_count)? = from_at(0)?;
        } else {
            for kk in 0..=to_count {
                *gw.cpt_mut(row_index, kk)? = from_at(to_count - kk)?;
            }
        }
    }

    // Recreate rail curves
    let adjust_fg = to_geom;
    // pAdjustFG->GetFilletSolver()
    let [solver1, solver2] = solvers;
    let adjust_solver = if adjust0 { solver1 } else { solver2 };
    let (surf_domain, rails) = {
        let g = fb.geom(adjust_fg)?;
        let surface = g
            .fillet_surface(None)?
            .ok_or_else(|| SolidError::null_pointer(OP_EXAMINE))?;
        (surface.natural_uv_domain_with_nurb(k)?, g.rails)
    };

    for (kk, rail) in rails.into_iter().enumerate() {
        let rail = rail.ok_or_else(|| SolidError::null_pointer(OP_EXAMINE))?;
        let iso_parameter = if kk == 1 {
            surf_domain.max().y
        } else {
            surf_domain.min().y
        };

        // Produce iso-curve for rail
        let iso = {
            let surface = fb
                .geom(adjust_fg)?
                .fillet_surface(None)?
                .ok_or_else(|| SolidError::null_pointer(OP_EXAMINE))?;
            surface.create_iso_parametric_curve(
                k,
                SurfParamType::V,
                iso_parameter,
                0.0,
                None,
                false,
            )?
        };
        // pRail->SetCurve(pIsoCrv, TRUE): the old curve is deleted and the change
        // notification clears the edge uses' UV trim curves and cached gaps
        set_rail_curve(fb.brep_mut(), rail, iso.curve)?;

        // Project the new curve onto the surface of the original brep
        drop_rail_onto_offset_surface(k, fb, adjust_solver, kk, rail, dist_tol)?;
    }

    Ok(())
}

/// The B-spline net of a fillet surface that `IsKindOf(SmBSplineSurface_TYPE)`: a
/// B-spline surface, or the base net of a surface of revolution; a plane never gets
/// here (its degree 1 fails the degree check).
fn b_spline_net_mut(surface: &mut Surface) -> Option<&mut BSplineSurface> {
    match surface.kind_mut() {
        SurfaceKind::BSpline(bs) => Some(bs),
        SurfaceKind::SurfOfRevolution(s) => Some(s.base_mut()),
        SurfaceKind::SurfOfExtrusion(s) => Some(s.base_mut()),
        // (the fork's SmProceduralBlend: its net's control points)
        SurfaceKind::ProceduralBlend(pb) => Some(pb.net_mut()),
        // (the fork's SmBallPatch is an SmBSplineSurface too: its net)
        SurfaceKind::BallPatch(pb) => Some(pb.net_mut()),
        _ => None,
    }
}

/// `SmEdge::SetCurve(pCurve, TRUE)` on a pseudo-B-rep rail: the `SM_NO_CHANGE_GEOMETRY`
/// notification clears each edge use's UV trim curve and drop-curve record and resets
/// its cached edge/face gap (its mate's too) and the cached gaps of the edge's vertex
/// uses; then the curve replaces the old one.
pub(crate) fn set_rail_curve(brep: &mut Brep, rail: EdgeId, curve: Curve) -> Result<()> {
    for eu in edge_unit::edgeuses(brep, rail, None, None)? {
        let mate_eu = mate(brep, eu)?;
        let rec = brep.edgeuse_mut(eu)?;
        rec.uv_trim_curve = None;
        rec.drop_curve_fail = None;
        rec.max_edge_face_gap.reset();
        let vu = rec.vertexuse;
        if let Some(m) = mate_eu {
            brep.edgeuse_mut(m)?.max_edge_face_gap.reset();
        }
        if let Some(vu) = vu {
            let vu = brep.vertexuse_mut(vu)?;
            vu.vertex_edge_gap.reset();
            vu.vertex_face_gap.reset();
        }
    }
    brep.edge_mut(rail)?.curve = Some(curve);
    Ok(())
}

/// The tail of `sm_ExamineNFixFilletGeoms` for one rebuilt rail: drops the rail's new
/// curve onto the solver's offset surface for that rail with its offset distance set to
/// `0` and, when the drop yields one UV curve, makes it the rail's mate edge use's UV
/// curve.
///
/// `adjust_solver` is the adjusted geometry's `GetFilletSolver()`; upstream dereferences
/// it (and `GetSurface(k)` with `NER`) without a null check, so a missing solver or
/// offset surface is `SM_ERR_NULL_POINTER`.
fn drop_rail_onto_offset_surface(
    k: &Kernel,
    fb: &mut FilletBrep,
    adjust_solver: Option<&FilletSolver>,
    rail_index: usize,
    rail: EdgeId,
    dist_tol: f64,
) -> Result<()> {
    let solver = adjust_solver.ok_or_else(|| SolidError::null_pointer(OP_EXAMINE))?;
    // SmFilletSolver::GetSurface(k); NER(pOffsetSurf). The offset distance is set to
    // 0 on a copy (upstream sets it on the solver's surface and restores it below).
    let mut offset_surf = solver
        .surface(rail_index)?
        .ok_or_else(|| SolidError::null_pointer(OP_EXAMINE))?
        .surface
        .clone();
    let offset_surf = &mut offset_surf;
    offset_surf.set_offset_distance(0.0);

    // Drop the 3d curve onto the surface
    let iso_crv = fb
        .brep()
        .edge(rail)?
        .curve
        .as_ref()
        .ok_or_else(|| SolidError::null_pointer(OP_EXAMINE))?;
    let domain = offset_natural_uv_domain(offset_surf);
    let drop = offset_surface_drop_curve(
        k,
        offset_surf,
        &domain,
        iso_crv,
        &iso_crv.natural_interval(),
        // the double converts to DropCurve's SmApproxTol3d parameter
        approx_tol3d(k, dist_tol),
    );
    let uv_curves = match drop {
        // the sampled max distance and the deviation are not used
        Ok((_max_dist_to_surf, _deviation, uv_curves)) => uv_curves,
        Err(e) if e.is_unported_or_cancelled() => return Err(e),
        // if (eStatus != SM_SUCCESS) continue
        Err(_) => return Ok(()),
    };

    // Will replace the original UV-curve when we have only one result
    if let Ok([uv_curve]) = <[Curve; 1]>::try_from(uv_curves) {
        // upstream dereferences the primary edge use and its mate unchecked
        let prim_eu = primary_edgeuse(fb.brep(), rail)?
            .ok_or_else(|| SolidError::null_pointer(OP_EXAMINE))?;
        let mate_eu =
            mate(fb.brep(), prim_eu)?.ok_or_else(|| SolidError::null_pointer(OP_EXAMINE))?;
        // SetUVCurve(pUVCurve) with its defaults (bDeleteOldCurve = FALSE, bDbgWarnLeaks =
        // TRUE); upstream then deletes the curve it replaced
        fb.set_edgeuse_uv_curve(mate_eu, Some(uv_curve), false, true)?;
    }
    Ok(())
}

/// `SmBrep::GetInfiniteRegion` ([`Brep::infinite_region`], unit `topology.brep_p1`):
/// `m_pInfiniteRegion`, which may be NULL.
fn infinite_region(brep: &Brep) -> Option<RegionId> {
    brep.infinite_region()
}

/// `SmRegion::GetShells(rShells)` ([`Region::get_shells`](crate::topology::Region::get_shells))
/// with upstream's default `pOptAttributeId = NULL`: no attribute filter, so the
/// attribute lookup is never called.
fn region_shells(brep: &Brep, region: RegionId) -> Result<Vec<ShellId>> {
    brep.region(region)?.get_shells(None, |_, _| Ok(false))
}

/// `SmBrep::MakeShellVertexTopology(pRegion, rpShell, rpVertex)`
/// ([`topology::brep::p2::make_shell_vertex_topology`](crate::topology::brep::p2::make_shell_vertex_topology)):
/// the new shell and vertex.
fn make_shell_vertex_topology(brep: &mut Brep, region: RegionId) -> Result<(ShellId, VertexId)> {
    crate::topology::brep::p2::make_shell_vertex_topology(brep, Some(region))
}

/// `SmOffsetSurface::Copy(crContext, rpNewSurf)` ([`OffsetSurface::copy`](crate::surface::offset_surface::OffsetSurface::copy);
/// the solver's creation context is the kernel). A solver's offset surface does not own
/// its base (`SmOffsetSurface(d, rSurface, FALSE, ..)`), so the copy shares the base
/// pointer and keeps its [`SurfaceId`](crate::blend::fillet_custom_solver::SurfaceId).
fn offset_surface_copy(k: &Kernel, surface: &OffsetSurface) -> Result<OffsetSurface> {
    Ok(OffsetSurface {
        surface: surface.surface.copy(k)?,
        base_id: surface.base_id,
    })
}

/// `SmOffsetSurface::GetNaturalUVDomain`
/// ([`OffsetSurface::natural_uv_domain`](crate::surface::offset_surface::OffsetSurface::natural_uv_domain)).
fn offset_natural_uv_domain(surface: &OffsetSurface) -> Extent2d {
    surface.surface.natural_uv_domain()
}

/// `SmSurface::DropCurve(crContext, crDropDomain, cr3DCurve, crInterval, dDistTol,
/// rdMaxDistToSurf, rdDeviation, rUVCurves)` on an offset surface (unit
/// `intersect.surface_drop_lib_p3`): the out-parameters `(rdMaxDistToSurf,
/// rdDeviation, rUVCurves)`.
fn offset_surface_drop_curve(
    k: &Kernel,
    surface: &OffsetSurface,
    drop_domain: &Extent2d,
    curve_3d: &Curve,
    interval: &Extent1d,
    dist_tol: f64,
) -> Result<(f64, f64, Vec<Curve>)> {
    // `SmOffsetSurface` does not override `DropCurve`: the general drop
    // (`bKeepAllDropCurves = TRUE`, no fail record) runs on the offset surface as a
    // surface; the port's drop takes a `Surface`, so it runs on a copy of the offset.
    let as_surface = Surface::from(surface.surface.copy(k)?);
    let dropped = as_surface.drop_curve::<NoObject>(
        k,
        drop_domain,
        curve_3d,
        interval,
        dist_tol,
        true,
        None,
        true,
    )?;
    Ok((
        dropped.max_drop_to_surf,
        dropped.max_approx_dev,
        dropped.uv_curves,
    ))
}

/// `JoinVertsByCapping`: when the end of `uv_curve1` (at its max parameter, or min when
/// `orient1` is opposite) and the end of `uv_curve2` (likewise with `orient2`) do not
/// coincide on the fillet surface, fills the gap with up to three iso-parameter UV
/// lines (to the U domain boundary on curve 1's side, along it, and back to curve 2),
/// each lifted to a 3D curve at `this_approx_tol_3d`; the new UV curves, 3D curves and
/// `SM_OT_SAME` orientations are appended to the three lists.
///
/// # Errors
///
/// Those of the curve evaluations, the line creation and [`Surface::lift_curve`].
pub fn join_verts_by_capping(
    k: &Kernel,
    this_approx_tol_3d: f64,
    surface: &Surface,
    uv_curve1: &Curve,
    orient1: OrientType,
    uv_curve2: &Curve,
    orient2: OrientType,
    curves_3d: &mut Vec<Curve>,
    uv_curves: &mut Vec<Curve>,
    orients: &mut Vec<OrientType>,
) -> Result<()> {
    // locals
    let ivl1 = uv_curve1.natural_interval();
    let ivl2 = uv_curve2.natural_interval();
    let t_val1 = if orient1 == OrientType::Opposite {
        ivl1.min()
    } else {
        ivl1.max()
    };
    let t_val2 = if orient2 == OrientType::Opposite {
        ivl2.min()
    } else {
        ivl2.max()
    };
    let domain = surface.natural_uv_domain_with_nurb(k)?;

    // let sUV1 = UVTrimCurve1 UV endPoint
    let pnt = uv_curve1.evaluate_point(k, t_val1)?;
    let uv1 = Point2::new(pnt.x, pnt.y);

    // let sUV4 = UVTrimCurve2 UV endPoint
    let pnt = uv_curve2.evaluate_point(k, t_val2)?;
    let uv4 = Point2::new(pnt.x, pnt.y);

    // let sUV2 = UVTrimCurve1->EndPoint moved to Surface V_Dir domain boundary
    // let sUV3 = UVTrimCurve2->EndPoint moved to Surface V_Dir domain boundary
    let uv2 = Point2::new(
        if orient1 == OrientType::Opposite {
            domain.u_min()
        } else {
            domain.u_max()
        },
        uv1.y,
    );
    let uv3 = Point2::new(uv2.x, uv4.y);

    for (a, b) in [(uv1, uv2), (uv2, uv3), (uv3, uv4)] {
        // when the gap is more than tol, make a curve to fill it
        if a.distance(b) > EFF_ZERO_SQRT {
            // create a isoParameter UV Line
            let uv_curve = Curve::from(BSplineCurve::create_line_segment(
                2,
                Point3::new(a.x, a.y, 0.0),
                Point3::new(b.x, b.y, 0.0),
            )?);

            // let p3DCurve = SurfaceProjection of new UV Line
            let lifted = surface.lift_curve(
                k,
                &domain,
                &uv_curve,
                &uv_curve.natural_interval(),
                // the double converts to LiftCurve's SmApproxTol3d parameter
                approx_tol3d(k, this_approx_tol_3d),
                false,
            )?;

            // add the curves to the output arrays
            uv_curves.push(uv_curve);
            curves_3d.push(lifted.curve);
            orients.push(OrientType::Same);
        }
    }

    Ok(())
}

/// Whether the UV point carries the "unset" marker `-SM_BIG_DOUBLE` (or below).
fn is_unset_uv(uv: Point2) -> bool {
    uv.x <= -BIG_DOUBLE || uv.y <= -BIG_DOUBLE
}

/// `sm_CheckSeamOut`: when `uv` is outside the surface's natural domain (by more than
/// `tol`) in a closed direction of `closure`, moves it in by one period and returns
/// `true`; an unset `uv` or no closure returns `false`.
#[must_use]
pub fn check_seam_out(surf: &Surface, uv: &mut Point2, tol: f64, closure: SurfParamType) -> bool {
    if closure == SurfParamType::Neither {
        return false;
    }
    if is_unset_uv(*uv) {
        return false;
    }

    // (kernel-free: a lazy analytic answers its NURB-less base's empty domain)
    let dom = surf.natural_uv_domain_if_built();

    if dom.contains_point(*uv, tol) {
        return false;
    }

    let mut ret = false;

    if closure == SurfParamType::U || closure == SurfParamType::Both {
        let dom_u = dom.u_interval();
        if uv.x < dom_u.min() - tol {
            uv.x += dom_u.length();
            ret = true;
        }
        if uv.x > dom_u.max() + tol {
            uv.x -= dom_u.length();
            ret = true;
        }
    }

    if closure == SurfParamType::V || closure == SurfParamType::Both {
        let dom_v = dom.v_interval();
        if uv.y < dom_v.min() - tol {
            uv.y += dom_v.length();
            ret = true;
        }
        if uv.y > dom_v.max() + tol {
            uv.y -= dom_v.length();
            ret = true;
        }
    }

    ret
}

/// `sm_CheckSeamOn`: when `uv` is on a domain boundary (within `tol`) that is a seam
/// (a closed direction of `closure`), moves it to the other side of the seam and
/// returns `true`; an unset `uv` or no closure returns `false`.
#[must_use]
pub fn check_seam_on(surf: &Surface, uv: &mut Point2, tol: f64, closure: SurfParamType) -> bool {
    if closure == SurfParamType::Neither {
        return false;
    }
    if is_unset_uv(*uv) {
        return false;
    }

    // (kernel-free: a lazy analytic answers its NURB-less base's empty domain)
    let dom = surf.natural_uv_domain_if_built();

    let mut ret = false;

    if closure == SurfParamType::U || closure == SurfParamType::Both {
        let dom_u = dom.u_interval();
        if (uv.x - dom_u.min()).abs() < tol {
            uv.x = dom_u.max();
            ret = true;
        } else if (uv.x - dom_u.max()).abs() < tol {
            uv.x = dom_u.min();
            ret = true;
        }
    }

    if closure == SurfParamType::V || closure == SurfParamType::Both {
        let dom_v = dom.v_interval();
        if (uv.y - dom_v.min()).abs() < tol {
            uv.y = dom_v.max();
            ret = true;
        } else if (uv.y - dom_v.max()).abs() < tol {
            uv.y = dom_v.min();
            ret = true;
        }
    }

    ret
}

/// `sm_IsOrderCorrect`: whether the intersection point at `idx1` points towards the one
/// at `idx2` (the 3D tangent at `idx1` has a positive dot product with the chord).
///
/// # Errors
///
/// [`SolidError::InvalidInput`] for an index past the slice.
pub fn is_order_correct(tsect_pnts: &[TsectPnt], idx1: usize, idx2: usize) -> Result<bool> {
    let tsp1 = tsect_pnts
        .get(idx1)
        .ok_or_else(|| SolidError::invalid_input(OP_ORDER, "index 1 out of range"))?;
    let tsp2 = tsect_pnts
        .get(idx2)
        .ok_or_else(|| SolidError::invalid_input(OP_ORDER, "index 2 out of range"))?;

    let diff = tsp2.crv_pos() - tsp1.crv_pos();
    let tan = tsp1.crv_deriv();

    Ok(diff.dot(tan) > 0.0)
}

/// `sm_SetSurfaceClosure`: the surface's closure over `domain`: `U`, `V`, `Both` or
/// `Neither`.
///
/// # Errors
///
/// Those of the closure tests.
pub fn set_surface_closure(k: &Kernel, surf: &Surface, domain: &Extent2d) -> Result<SurfParamType> {
    let mut ret = SurfParamType::Neither;

    if is_closed(k, surf, domain, SurfParamType::U)? {
        ret = SurfParamType::U;
    }
    if is_closed(k, surf, domain, SurfParamType::V)? {
        ret = if ret == SurfParamType::Neither {
            SurfParamType::V
        } else {
            SurfParamType::Both
        };
    }

    Ok(ret)
}

/// `sm_FindMarkForContext2`: the position in `mark_locks` of the first lock bound to
/// the context `context` (`None` is upstream's `NULL` context, which matches a lock
/// bound to `NULL`), or `None`.
#[must_use]
pub fn find_mark_for_context2(mark_locks: &[MarkLock], context: Option<usize>) -> Option<usize> {
    mark_locks.iter().position(|lock| lock.context() == context)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::intersect::surface_intersector::p3::{SnapKind, TerminalSnap};
    use crate::intersect::surface_intersector::SurfaceIntersector;
    use crate::nurbs::math::NOW;
    use crate::nurbs::srf_basic::Surface as NurbSurface;
    use crate::topology::{Edgeuse, Vertexuse};

    #[test]
    fn two_point_fillet_hands_off_owned_snap_and_propagates_rejection() {
        let k = &Kernel::default();
        let domain = Extent2d::from_bounds(0.0, 0.0, 1.0, 1.0);
        let a = Surface::from(crate::surface::plane::Plane::new(
            Point3::ZERO,
            Vec3::X,
            Vec3::Y,
            Vec2::new(1.0, 1.0),
            &domain,
        ));
        let b = Surface::from(crate::surface::plane::Plane::new(
            Point3::new(0.0, 0.5, -0.5),
            Vec3::X,
            Vec3::Z,
            Vec2::new(1.0, 1.0),
            &domain,
        ));
        let start = Point3::new(0.25, 0.5, 0.0);
        let end = Point3::new(0.3125, 0.5, 0.0);
        let mut direction = Vec3::X;
        let ordinary =
            two_pnts_intersection(k, start, Some(end), &mut direction, None, &a, &b, 0.001)
                .unwrap();
        assert!(ordinary.curve_3d.is_some());

        for cancel in [false, true] {
            let mut direction = Vec3::X;
            let mut received = None;
            let err = two_pnts_intersection_recording_snaps(
                k,
                start,
                Some(end),
                &mut direction,
                None,
                &a,
                &b,
                0.001,
                Some(&mut |si: &SurfaceIntersector<'_>, snap: TerminalSnap| {
                    assert_eq!(snap.kind, SnapKind::End);
                    assert_eq!(si.curve_points(), &[snap.prior]);
                    assert!(!si.curve_points().contains(&snap.snapped));
                    let snapped = si.point(snap.snapped).unwrap();
                    assert!((snapped.crv_pos() - end).length() < EFF_ZERO);
                    for side in [SrfIndex::First, SrfIndex::Second] {
                        assert!(snapped.uv_pos(side).distance(Point2::new(end.x, 0.5)) < EFF_ZERO);
                    }
                    assert!(received.replace(snap).is_none());
                    Err(if cancel {
                        SolidError::cancelled("test pre-append hook")
                    } else {
                        SolidError::sm_err("test pre-append hook")
                    })
                }),
            )
            .unwrap_err();
            assert_eq!(err.operation(), "test pre-append hook");
            assert_eq!(err.is_cancelled(), cancel);
            let snap = received.expect("the host did not hand off the snap");
            assert!((snap.trial.crv_pos() - Point3::new(0.35, 0.5, 0.0)).length() < EFF_ZERO);
            assert!((snap.trial.uv_pos(SrfIndex::First).x - 0.35).abs() < EFF_ZERO);
            assert!((snap.trial.uv_pos(SrfIndex::Second).x - 0.35).abs() < EFF_ZERO);
        }
    }

    fn bilinear_patch() -> Surface {
        let net = vec![
            vec![
                CPoint::new(0.0, 0.0, 0.0, NOW),
                CPoint::new(0.0, 2.0, 0.0, NOW),
            ],
            vec![
                CPoint::new(3.0, 0.0, 0.0, NOW),
                CPoint::new(3.0, 2.0, 0.5, NOW),
            ],
        ];
        let nurb = NurbSurface::new(
            net,
            1,
            1,
            vec![0.0, 0.0, 1.0, 1.0],
            vec![0.0, 0.0, 1.0, 1.0],
        )
        .unwrap();
        Surface::from(BSplineSurface::from_nurb(nurb, false))
    }

    fn trim_test_curve(end: f64) -> BSplineCurve {
        let mut curve = BSplineCurve::create_line_segment(
            3,
            Point3::new(0.0, 0.0, 0.0),
            Point3::new(1.0, 0.0, 0.0),
        )
        .unwrap();
        curve
            .edit_parameterization(&Extent1d::from_min_max(0.0, end))
            .unwrap();
        curve
    }

    fn trim_test_geom() -> (FilletBrep, FilletGeomId, [EdgeId; 4]) {
        let k = Kernel::default();
        let mut fb = FilletBrep::new();
        let start = fb
            .brep_mut()
            .add_vertex(Point3::new(0.0, 0.0, 0.0))
            .unwrap();
        let end = fb
            .brep_mut()
            .add_vertex(Point3::new(1.0, 0.0, 0.0))
            .unwrap();
        let rails = std::array::from_fn(|_| {
            let edge = fb.new_fillet_edge(start, end, None).unwrap();
            let record = fb.brep_mut().edge_mut(edge).unwrap();
            record.curve = Some(Curve::from(trim_test_curve(1.0)));
            record.interval = Extent1d::from_min_max(0.0, 1.0);
            edge
        });
        let mut geom = FilletGeom::new(&k, None, FilletGeomType::Blends).unwrap();
        geom.rails = [Some(rails[0]), Some(rails[1])];
        geom.other_rails1.push(rails[2]);
        geom.other_rails2.push(rails[3]);
        let g = fb.add_geom(geom);
        (fb, g, rails)
    }

    #[test]
    fn trim_geom_default_drops_each_rail_curve_error_and_continues() {
        let k = Kernel::default();
        assert!(!k.fixes.fillet_trim_status);
        for failed in 0..4 {
            let (mut fb, g, rails) = trim_test_geom();
            fb.brep_mut().edge_mut(rails[failed]).unwrap().curve =
                Some(Curve::from(trim_test_curve(0.5)));
            fb.geom_mut(g).unwrap().center_line_curve = Some(Curve::from(trim_test_curve(1.0)));
            fb.geom_mut(g)
                .unwrap()
                .set_fillet_surface(Some(bilinear_patch()));
            let mut interval = Extent1d::from_min_max(0.25, 0.75);
            fb.trim_geom(&k, g, &mut interval).unwrap();
            for (i, rail) in rails.iter().enumerate() {
                let edge = fb.brep().edge(*rail).unwrap();
                assert_eq!(edge.interval, interval);
                assert_eq!(
                    edge.curve.as_ref().unwrap().natural_interval(),
                    if i == failed {
                        Extent1d::from_min_max(0.0, 0.5)
                    } else {
                        interval
                    }
                );
            }
            let geom = fb.geom(g).unwrap();
            assert_eq!(
                geom.center_line_curve.as_ref().unwrap().natural_interval(),
                interval
            );
            assert_eq!(
                geom.fillet_surface(None)
                    .unwrap()
                    .unwrap()
                    .natural_uv_domain_if_built()
                    .u_interval(),
                interval
            );
        }
    }

    #[test]
    fn trim_geom_default_installs_unset_rail_intersection_and_continues() {
        let k = Kernel::default();
        for failed in 0..4 {
            let (mut fb, g, rails) = trim_test_geom();
            fb.brep_mut().edge_mut(rails[failed]).unwrap().interval =
                Extent1d::from_min_max(2.0, 3.0);
            let mut interval = Extent1d::from_min_max(0.25, 0.75);
            fb.trim_geom(&k, g, &mut interval).unwrap();
            for (i, rail) in rails.iter().enumerate() {
                let edge = fb.brep().edge(*rail).unwrap();
                assert_eq!(
                    edge.interval,
                    if i == failed {
                        Extent1d::new()
                    } else {
                        interval
                    }
                );
                assert_eq!(edge.curve.as_ref().unwrap().natural_interval(), interval);
            }
        }
    }

    #[test]
    fn trim_geom_default_drops_center_error_and_trims_surface() {
        let k = Kernel::default();
        let (mut fb, g, _) = trim_test_geom();
        let geom = fb.geom_mut(g).unwrap();
        geom.center_line_curve = Some(Curve::from(trim_test_curve(0.5)));
        geom.set_fillet_surface(Some(bilinear_patch()));
        let mut interval = Extent1d::from_min_max(0.25, 0.75);
        fb.trim_geom(&k, g, &mut interval).unwrap();
        let geom = fb.geom(g).unwrap();
        assert_eq!(
            geom.center_line_curve.as_ref().unwrap().natural_interval(),
            Extent1d::from_min_max(0.0, 0.5)
        );
        assert_eq!(
            geom.fillet_surface(None)
                .unwrap()
                .unwrap()
                .natural_uv_domain_if_built()
                .u_interval(),
            interval
        );
    }

    #[test]
    fn trim_geom_default_drops_surface_intersection_and_trim_errors() {
        let k = Kernel::default();
        for mut interval in [
            Extent1d::from_min_max(2.0, 3.0),
            Extent1d::from_min_max(0.5, 0.5),
        ] {
            let (mut fb, g, rails) = trim_test_geom();
            for rail in rails {
                fb.brep_mut().edge_mut(rail).unwrap().curve = None;
            }
            fb.geom_mut(g)
                .unwrap()
                .set_fillet_surface(Some(bilinear_patch()));
            fb.trim_geom(&k, g, &mut interval).unwrap();
            assert_eq!(
                fb.geom(g)
                    .unwrap()
                    .fillet_surface(None)
                    .unwrap()
                    .unwrap()
                    .natural_uv_domain_if_built()
                    .u_interval(),
                Extent1d::from_min_max(0.0, 1.0)
            );
        }
    }

    /// Fork 9b7cd48 (`SmFilletGeom::Trim`: `SER( pRail->Trim(..) )`): with
    /// `fillet_statuses_pass_on` alone (not `fillet_trim_status`) a rail curve that
    /// cannot be trimmed returns its error; with neither flag the trim carries on.
    #[test]
    fn fillet_statuses_pass_on_trim_geom_returns_a_failed_rail_trim() {
        for pass_on in [false, true] {
            let mut k = Kernel::default();
            k.fixes.fillet_statuses_pass_on = pass_on;
            let (mut fb, g, rails) = trim_test_geom();
            fb.brep_mut().edge_mut(rails[0]).unwrap().curve =
                Some(Curve::from(trim_test_curve(0.5)));
            let mut interval = Extent1d::from_min_max(0.25, 0.75);
            let mut failing_curve = trim_test_curve(0.5);
            let expected = failing_curve
                .trim(&k, &mut interval, TrimMode::Notify)
                .unwrap_err();
            let r = fb.trim_geom(&k, g, &mut interval);
            if pass_on {
                assert_eq!(r.unwrap_err(), expected);
            } else {
                assert_ne!(r, Err(expected));
            }
        }
    }

    #[test]
    fn trim_geom_propagates_each_rail_curve_error_and_stops() {
        let mut k = Kernel::default();
        k.fixes.fillet_trim_status = true;
        for failed in 0..4 {
            let (mut fb, g, rails) = trim_test_geom();
            fb.brep_mut().edge_mut(rails[failed]).unwrap().curve =
                Some(Curve::from(trim_test_curve(0.5)));
            let mut interval = Extent1d::from_min_max(0.25, 0.75);
            let mut failing_curve = trim_test_curve(0.5);
            let expected = failing_curve
                .trim(&k, &mut interval, TrimMode::Notify)
                .unwrap_err();
            assert_eq!(fb.trim_geom(&k, g, &mut interval).unwrap_err(), expected);
            for (i, rail) in rails.iter().enumerate() {
                let expected_interval = if i < failed {
                    interval
                } else {
                    Extent1d::from_min_max(0.0, 1.0)
                };
                assert_eq!(fb.brep().edge(*rail).unwrap().interval, expected_interval);
            }
        }
    }

    #[test]
    fn trim_geom_does_not_install_failed_rail_intersection() {
        let mut k = Kernel::default();
        k.fixes.fillet_trim_status = true;
        let (mut fb, g, rails) = trim_test_geom();
        let old = Extent1d::from_min_max(2.0, 3.0);
        fb.brep_mut().edge_mut(rails[0]).unwrap().interval = old;
        let mut interval = Extent1d::from_min_max(0.25, 0.75);
        let expected = old.intersect(&interval).unwrap_err();
        assert_eq!(fb.trim_geom(&k, g, &mut interval).unwrap_err(), expected);
        assert_eq!(fb.brep().edge(rails[0]).unwrap().interval, old);
        // Successful curve edits before the failure remain, but later rails are untouched.
        assert_eq!(
            fb.brep()
                .edge(rails[0])
                .unwrap()
                .curve
                .as_ref()
                .unwrap()
                .natural_interval(),
            interval
        );
        assert_eq!(
            fb.brep().edge(rails[1]).unwrap().interval,
            Extent1d::from_min_max(0.0, 1.0)
        );
    }

    #[test]
    fn trim_geom_propagates_center_line_error_before_surface_edit() {
        let mut k = Kernel::default();
        k.fixes.fillet_trim_status = true;
        let (mut fb, g, _) = trim_test_geom();
        let geom = fb.geom_mut(g).unwrap();
        geom.center_line_curve = Some(Curve::from(trim_test_curve(0.5)));
        geom.set_fillet_surface(Some(bilinear_patch()));
        let mut interval = Extent1d::from_min_max(0.25, 0.75);
        let expected = trim_test_curve(0.5)
            .trim(&k, &mut interval, TrimMode::Notify)
            .unwrap_err();
        assert_eq!(fb.trim_geom(&k, g, &mut interval).unwrap_err(), expected);
        assert_eq!(
            fb.geom(g)
                .unwrap()
                .fillet_surface(None)
                .unwrap()
                .unwrap()
                .natural_uv_domain_if_built()
                .u_interval(),
            Extent1d::from_min_max(0.0, 1.0)
        );
    }

    #[test]
    fn trim_geom_rejects_disjoint_surface_domain() {
        let mut k = Kernel::default();
        k.fixes.fillet_trim_status = true;
        let (mut fb, g, rails) = trim_test_geom();
        for rail in rails {
            fb.brep_mut().edge_mut(rail).unwrap().curve = None;
        }
        fb.geom_mut(g)
            .unwrap()
            .set_fillet_surface(Some(bilinear_patch()));
        let mut interval = Extent1d::from_min_max(2.0, 3.0);
        let expected = Extent1d::from_min_max(0.0, 1.0)
            .intersect(&interval)
            .unwrap_err();
        assert_eq!(fb.trim_geom(&k, g, &mut interval).unwrap_err(), expected);
        assert_eq!(
            fb.geom(g)
                .unwrap()
                .fillet_surface(None)
                .unwrap()
                .unwrap()
                .natural_uv_domain_if_built()
                .u_interval(),
            Extent1d::from_min_max(0.0, 1.0)
        );
    }

    #[test]
    fn trim_geom_propagates_surface_trim_failure() {
        let mut k = Kernel::default();
        k.fixes.fillet_trim_status = true;
        let (mut fb, g, rails) = trim_test_geom();
        for rail in rails {
            fb.brep_mut().edge_mut(rail).unwrap().curve = None;
        }
        let mut surface = bilinear_patch();
        fb.geom_mut(g)
            .unwrap()
            .set_fillet_surface(Some(bilinear_patch()));
        let mut interval = Extent1d::from_min_max(0.5, 0.5);
        let mut domain = surface.natural_uv_domain_if_built();
        domain.set_u_interval(&interval);
        let expected = surface.trim_with_domain(&k, &mut domain).unwrap_err();
        assert_eq!(fb.trim_geom(&k, g, &mut interval).unwrap_err(), expected);
    }

    #[test]
    fn trim_geom_keeps_successful_snapping_and_trims_all_geometry() {
        let mut k = Kernel::default();
        k.fixes.fillet_trim_status = true;
        let (mut fb, g, rails) = trim_test_geom();
        fb.geom_mut(g).unwrap().center_line_curve = Some(Curve::from(trim_test_curve(1.0)));
        fb.geom_mut(g)
            .unwrap()
            .set_fillet_surface(Some(bilinear_patch()));
        let mut interval = Extent1d::from_min_max(-1e-14, 0.75);
        fb.trim_geom(&k, g, &mut interval).unwrap();
        assert_eq!(interval, Extent1d::from_min_max(0.0, 0.75));
        for rail in rails {
            let edge = fb.brep().edge(rail).unwrap();
            assert_eq!(edge.interval, interval);
            assert_eq!(edge.curve.as_ref().unwrap().natural_interval(), interval);
        }
        let geom = fb.geom(g).unwrap();
        assert_eq!(
            geom.center_line_curve.as_ref().unwrap().natural_interval(),
            interval
        );
        assert_eq!(
            geom.fillet_surface(None)
                .unwrap()
                .unwrap()
                .natural_uv_domain_if_built()
                .u_interval(),
            interval
        );
    }

    /// gen1440 (`blend.fillet_geom_p1`): `SmBSplineCurve::Trim` maps
    /// `SmTol::GetZoneTol3d(this)`, the rail edge's tolerance (zero on a fillet B-rep's
    /// rails), to find degenerate end spans. A tiny rail whose short last span is far
    /// below the system zone tolerance keeps its interior knot, as in C++; with the
    /// system tolerance the span was removed (3 control points instead of 4).
    #[test]
    fn trim_geom_maps_the_rail_edges_tolerance() {
        let k = Kernel::default();
        let (mut fb, g, rails) = trim_test_geom();
        let tiny = || {
            let nurb = crate::nurbs::crv_basic::Curve::new(
                vec![
                    CPoint::new(0.0, 0.0, 0.0, NOW),
                    CPoint::new(1e-9, 1e-9, 0.0, NOW),
                    CPoint::new(2e-9, 0.0, 0.0, NOW),
                    CPoint::new(3e-9, 1e-9, 0.0, NOW),
                ],
                2,
                vec![0.0, 0.0, 0.0, 0.5, 1.0, 1.0, 1.0],
            )
            .unwrap();
            Curve::from(BSplineCurve::from_nurb(nurb, 3, false))
        };
        for rail in rails {
            assert_eq!(edge_unit::tolerance(fb.brep(), rail).unwrap(), 0.0);
            fb.brep_mut().edge_mut(rail).unwrap().curve = Some(tiny());
        }
        let mut interval = Extent1d::from_min_max(0.1, 0.55);
        fb.trim_geom(&k, g, &mut interval).unwrap();
        assert_eq!(interval, Extent1d::from_min_max(0.1, 0.55));
        for rail in rails {
            let curve = fb.brep().edge(rail).unwrap().curve.as_ref().unwrap();
            assert_eq!(curve.natural_interval(), interval);
            let crate::curve::curve::CurveKind::BSpline(b) = curve.kind() else {
                panic!("a B-spline rail");
            };
            assert_eq!(
                b.knots(None).unwrap(),
                (vec![0.1, 0.5, 0.55], vec![3, 1, 3])
            );
        }
    }

    #[test]
    fn noise_cleanup_rounds_near_decimals() {
        assert_eq!(clean_up_noise(1.0 + 1e-13), 1.0);
        assert_eq!(clean_up_noise(2.0 - 1e-13), 2.0);
        // the digits are re-assembled as 1 + 0.1 + 0.01 * 3 (as upstream)
        assert!((clean_up_noise(1.13 + 1e-13) - 1.13).abs() < 1e-15);
        assert_eq!(clean_up_noise(0.5 + 1e-14), 0.5);
        assert_eq!(clean_up_noise(0.123456789), 0.123456789);
        assert_eq!(clean_up_noise(-0.5), -0.5);
        let uv = cleanup_noise(Point2::new(1.0 + 1e-13, 2.5));
        assert_eq!(uv, Point2::new(1.0, 2.5));
    }

    #[test]
    fn seam_checks_move_points_by_a_period() {
        let s = bilinear_patch();
        let mut uv = Point2::new(1.2, 0.5);
        assert!(check_seam_out(&s, &mut uv, 1e-9, SurfParamType::U));
        assert_eq!(uv, Point2::new(1.2 - 1.0, 0.5));
        let mut uv = Point2::new(0.5, 0.5);
        assert!(!check_seam_out(&s, &mut uv, 1e-9, SurfParamType::Both));
        assert!(!check_seam_out(&s, &mut uv, 1e-9, SurfParamType::Neither));
        let mut unset = Point2::new(-BIG_DOUBLE, 0.5);
        assert!(!check_seam_out(&s, &mut unset, 1e-9, SurfParamType::U));

        let mut uv = Point2::new(0.0, 0.3);
        assert!(check_seam_on(&s, &mut uv, 1e-9, SurfParamType::U));
        assert_eq!(uv, Point2::new(1.0, 0.3));
        let mut uv = Point2::new(0.3, 1.0);
        assert!(check_seam_on(&s, &mut uv, 1e-9, SurfParamType::V));
        assert_eq!(uv, Point2::new(0.3, 0.0));
        assert!(!check_seam_on(&s, &mut uv, 1e-9, SurfParamType::Neither));
    }

    #[test]
    fn surface_closure_of_an_open_patch_is_neither() {
        let k = &Kernel::default();
        let s = bilinear_patch();
        let closure = set_surface_closure(k, &s, &s.natural_uv_domain_if_built()).unwrap();
        assert_eq!(closure, SurfParamType::Neither);
    }

    #[test]
    fn order_check_uses_chord_and_tangent() {
        let mut a = TsectPnt::new();
        *a.crv_pos_mut() = Point3::new(0.0, 0.0, 0.0);
        *a.crv_deriv_mut() = Vec3::new(1.0, 0.0, 0.0);
        let mut b = TsectPnt::new();
        *b.crv_pos_mut() = Point3::new(2.0, 0.0, 0.0);
        *b.crv_deriv_mut() = Vec3::new(1.0, 0.0, 0.0);
        let pts = vec![a, b];
        assert!(is_order_correct(&pts, 0, 1).unwrap());
        assert!(!is_order_correct(&pts, 1, 0).unwrap());
        assert!(is_order_correct(&pts, 0, 2).is_err());
    }

    #[test]
    fn interpolation_picks_line_conic_and_hermite() {
        // colinear: a line
        let mut sv = Vec3::new(1.0, 0.0, 0.0);
        let mut ev = Vec3::new(1.0, 0.0, 0.0);
        let c = interpolate_endpts_and_tangents(
            Point3::new(0.0, 0.0, 0.0),
            Point3::new(2.0, 0.0, 0.0),
            &mut sv,
            &mut ev,
            3,
        )
        .unwrap();
        assert_eq!(c.degree().unwrap(), 1);

        // tangents meeting between the points at 90 degrees: a circular arc
        let mut sv = Vec3::new(1.0, 0.0, 0.0);
        let mut ev = Vec3::new(0.0, 1.0, 0.0);
        let c = interpolate_endpts_and_tangents(
            Point3::new(0.0, 0.0, 0.0),
            Point3::new(1.0, 1.0, 0.0),
            &mut sv,
            &mut ev,
            3,
        )
        .unwrap();
        assert_eq!(c.degree().unwrap(), 2);
        let mid = c.evaluate_point(0.5).unwrap();
        let r = (mid - Point3::new(0.0, 1.0, 0.0)).length();
        assert!((r - 1.0).abs() < 1e-12);

        // tangent lines meeting behind the start point: a cubic Hermite
        let mut sv = Vec3::new(0.0, 1.0, 0.0);
        let mut ev = Vec3::new(1.0, 1.0, 0.0);
        let c = interpolate_endpts_and_tangents(
            Point3::new(0.0, 0.0, 0.0),
            Point3::new(2.0, 0.0, 0.0),
            &mut sv,
            &mut ev,
            2,
        )
        .unwrap();
        assert_eq!(c.degree().unwrap(), 3);
        assert_eq!(c.dim(), 2);
    }

    #[test]
    fn capping_fills_the_gap_with_iso_lines() {
        let k = Kernel::default();
        let s = bilinear_patch();
        let c1 = Curve::from(
            BSplineCurve::create_line_segment(
                2,
                Point3::new(0.2, 0.2, 0.0),
                Point3::new(0.6, 0.3, 0.0),
            )
            .unwrap(),
        );
        let c2 = Curve::from(
            BSplineCurve::create_line_segment(
                2,
                Point3::new(0.7, 0.9, 0.0),
                Point3::new(0.8, 0.8, 0.0),
            )
            .unwrap(),
        );
        let mut c3 = Vec::new();
        let mut uv = Vec::new();
        let mut or = Vec::new();
        // the cap lines are iso-parametric and lifted through sm_ExtractIsoCurve
        join_verts_by_capping(
            &k,
            1e-6,
            &s,
            &c1,
            OrientType::Same,
            &c2,
            OrientType::Same,
            &mut c3,
            &mut uv,
            &mut or,
        )
        .unwrap();
        assert_eq!(uv.len(), 3);
        assert_eq!(c3.len(), 3);
        assert_eq!(or, vec![OrientType::Same; 3]);
    }

    #[test]
    fn pseudo_brep_records_and_destructors() {
        let k = Kernel::default();
        let mut fb = FilletBrep::new();
        assert!(fb.editing_enabled());
        let v0 = fb
            .brep_mut()
            .add_vertex(Point3::new(0.0, 0.0, 0.0))
            .unwrap();
        let v1 = fb
            .brep_mut()
            .add_vertex(Point3::new(1.0, 0.0, 0.0))
            .unwrap();
        fb.insert_fillet_vertex(v0, FilletVertex::new(&k, None));
        fb.insert_fillet_vertex(v1, FilletVertex::new(&k, Some(FilletCornerId(3))));
        let e = fb.new_fillet_edge(v0, v1, None).unwrap();
        assert_eq!(fb.edge_list(), &[e]);
        fb.fillet_edge_mut(e)
            .unwrap()
            .set_fillet_edge_type(FilletEdgeType::Rail);
        assert_eq!(fb.fillet_edge(e).unwrap().name(), Some("SM_FE_RAIL"));

        // two edge uses with their vertex uses, as MakeFilletEdge builds them
        let eu1 = fb
            .brep_mut()
            .add_edgeuse_record(Edgeuse::default())
            .unwrap();
        let eu2 = fb
            .brep_mut()
            .add_edgeuse_record(Edgeuse::default())
            .unwrap();
        let vu1 = fb
            .brep_mut()
            .add_vertexuse_record(Vertexuse::default())
            .unwrap();
        let vu2 = fb
            .brep_mut()
            .add_vertexuse_record(Vertexuse::default())
            .unwrap();
        for (eu, vu, v, o) in [
            (eu1, vu1, v0, OrientType::Same),
            (eu2, vu2, v1, OrientType::Opposite),
        ] {
            let b = fb.brep_mut();
            b.edgeuse_mut(eu).unwrap().edge = Some(e);
            b.edgeuse_mut(eu).unwrap().orientation = o;
            b.edgeuse_mut(eu).unwrap().vertexuse = Some(vu);
            b.vertexuse_mut(vu).unwrap().vertex = Some(v);
            b.vertexuse_mut(vu).unwrap().owner = VertexuseOwner::Edgeuse(Some(eu));
            b.vertex_mut(v).unwrap().vertexuses.push(vu);
            b.edge_mut(e).unwrap().edgeuses.push(eu);
            fb.insert_fillet_edgeuse(eu, FilletEdgeuse::default());
            fb.insert_fillet_vertexuse(vu, FilletVertexuse::new());
        }
        let g = fb.add_geom(FilletGeom::new(&k, None, FilletGeomType::Blends).unwrap());
        fb.geom_mut(g).unwrap().set_rail(0, Some(e));
        fb.set_edgeuse_fillet_geom(eu1, Some(g)).unwrap();
        assert_eq!(fb.geom(g).unwrap().ref_eus, vec![eu1]);
        assert_eq!(fb.vertex_fillet_geoms(v0).unwrap(), vec![g]);
        assert_eq!(
            fb.vertex_fillet_geoms(v1).unwrap(),
            Vec::<FilletGeomId>::new()
        );
        assert_eq!(
            fb.vu_at_rail_end(v0, Some(g), None, None).unwrap(),
            Some(vu1)
        );
        assert_eq!(fb.vu_at_rail_end(v0, None, Some(vu1), None).unwrap(), None);
        assert_eq!(fb.rail_vertexuse(g, 0, 0).unwrap(), Some(vu1));
        assert_eq!(fb.rail_vertexuse(g, 0, 1).unwrap(), Some(vu2));
        assert!(fb.rail_vertexuse(g, 1, 0).is_err());

        // mates
        fb.fillet_vertex_mut(v0).unwrap().set_mate(1, Some(v1));
        fb.fillet_vertex_mut(v1).unwrap().set_mate(0, Some(v0));
        fb.delete_fillet_vertex(v0).unwrap();
        assert!(fb.fillet_vertex(v0).is_err());
        assert_eq!(fb.fillet_vertex(v1).unwrap().mate(0), None);
        assert!(fb.brep().vertex(v0).unwrap().vertexuses.is_empty());

        fb.delete_fillet_edge(e).unwrap();
        assert!(fb.edge_list().is_empty());
        assert!(fb.fillet_edge(e).is_err());
        assert!(fb.brep().vertex(v1).unwrap().vertexuses.is_empty());
        // SmFilletBrep() made the infinite region: the edge use is owned by its first
        // shell (an artifact shell vertex when the region had none)
        let eu = fb.new_fillet_edgeuse().unwrap();
        let reg = fb.brep().infinite_region().unwrap();
        let shell = *fb
            .brep()
            .region(reg)
            .unwrap()
            .get_shells(None, |_, _| Ok(false))
            .unwrap()
            .first()
            .unwrap();
        assert_eq!(
            fb.brep().edgeuse(eu).unwrap().owner,
            EdgeuseOwner::Shell(Some(shell))
        );
    }

    #[test]
    fn kind_of_chains_and_type_codes() {
        assert!(fillet_vertex_is_kind_of(FILLET_VERTEX_TYPE));
        assert!(fillet_vertex_is_kind_of(crate::topology::vertex::TYPE));
        assert!(fillet_vertex_is_kind_of(crate::topology::topology::TYPE));
        assert!(!fillet_vertex_is_kind_of(FILLET_EDGE_TYPE));
        assert!(fillet_edge_is_kind_of(edge_unit::TYPE));
        assert!(fillet_edgeuse_is_kind_of(eu1::TYPE));
        assert!(fillet_vertexuse_is_kind_of(
            crate::topology::vertexuse::TYPE
        ));
        assert!(!fillet_vertexuse_is_kind_of(FILLET_BREP_TYPE));
        assert_eq!(FilStatus::from_code(7), Some(FilStatus::NoIntRailEu));
        assert_eq!(FilletEdgeType::from_code(99), None);
    }
    /// A cubic-by-linear B-spline strip: rows `i = 0..4` at `x = x0 + i`, columns at
    /// `y = 0` and `y = 2`, `z = 0`.
    fn cubic_strip(x0: f64) -> Surface {
        let net = (0..4)
            .map(|i| {
                let x = x0 + f64::from(i);
                vec![CPoint::new(x, 0.0, 0.0, NOW), CPoint::new(x, 2.0, 0.0, NOW)]
            })
            .collect();
        let nurb = NurbSurface::new(
            net,
            3,
            1,
            vec![0.0, 0.0, 0.0, 0.0, 1.0, 1.0, 1.0, 1.0],
            vec![0.0, 0.0, 1.0, 1.0],
        )
        .unwrap();
        Surface::from(BSplineSurface::from_nurb(nurb, false))
    }

    /// Two fillet geometries at an Nx2 corner: geometry 0's strip starts at `x = 0.5`
    /// (its rails are two edges with one edge use and vertex use each), geometry 1's
    /// ends at `x = 3`, where the corner vertices sit. Returns the B-rep, the
    /// geometries, the corner vertices and the edge use / vertex use of rail 0.
    fn corner_for_examine(
        k: &Kernel,
    ) -> (
        FilletBrep,
        [FilletGeomId; 2],
        [VertexId; 2],
        EdgeuseId,
        VertexuseId,
    ) {
        let mut fb = FilletBrep::new();
        let add_v = |fb: &mut FilletBrep, p: Point3| {
            let v = fb.brep_mut().add_vertex(p).unwrap();
            fb.insert_fillet_vertex(v, FilletVertex::new(k, None));
            v
        };
        let start_fv = add_v(&mut fb, Point3::new(3.0, 0.0, 0.0));
        let end_fv = add_v(&mut fb, Point3::new(3.0, 2.0, 0.0));
        let mut rails = [None, None];
        let mut rail0_uses = None;
        for rail in &mut rails {
            let va = add_v(&mut fb, Point3::new(0.5, 0.0, 0.0));
            let vb = add_v(&mut fb, Point3::new(3.5, 0.0, 0.0));
            let e = fb.new_fillet_edge(va, vb, None).unwrap();
            let eu = fb
                .brep_mut()
                .add_edgeuse_record(Edgeuse::default())
                .unwrap();
            let vu = fb
                .brep_mut()
                .add_vertexuse_record(Vertexuse::default())
                .unwrap();
            let b = fb.brep_mut();
            b.edgeuse_mut(eu).unwrap().edge = Some(e);
            b.edgeuse_mut(eu).unwrap().vertexuse = Some(vu);
            b.vertexuse_mut(vu).unwrap().vertex = Some(va);
            b.vertexuse_mut(vu).unwrap().owner = VertexuseOwner::Edgeuse(Some(eu));
            b.vertex_mut(va).unwrap().vertexuses.push(vu);
            b.edge_mut(e).unwrap().edgeuses.push(eu);
            fb.insert_fillet_edgeuse(eu, FilletEdgeuse::default());
            fb.insert_fillet_vertexuse(vu, FilletVertexuse::new());
            *rail = Some(e);
            rail0_uses.get_or_insert((eu, vu));
        }
        let mut g0 = FilletGeom::new(k, None, FilletGeomType::Blends).unwrap();
        g0.set_fillet_surface(Some(cubic_strip(0.5)));
        g0.rails = rails;
        let mut g1 = FilletGeom::new(k, None, FilletGeomType::Blends).unwrap();
        g1.set_fillet_surface(Some(cubic_strip(0.0)));
        let g0 = fb.add_geom(g0);
        let g1 = fb.add_geom(g1);
        let (eu, vu) = rail0_uses.unwrap();
        (fb, [g0, g1], [start_fv, end_fv], eu, vu)
    }

    #[test]
    fn examine_copies_the_good_row_rebuilds_the_rail_and_drops_it() {
        use crate::blend::fillet_custom_solver::SurfaceId;
        let k = Kernel::default();
        let (mut fb, [g0, g1], [start_fv, end_fv], eu, vu) = corner_for_examine(&k);
        // stale cached state the rail's SetCurve notification must clear
        {
            let mut sv = Vec3::new(1.0, 0.0, 0.0);
            let mut ev = Vec3::new(1.0, 0.0, 0.0);
            let line = interpolate_endpts_and_tangents(
                Point3::new(0.0, 0.0, 0.0),
                Point3::new(1.0, 0.0, 0.0),
                &mut sv,
                &mut ev,
                2,
            )
            .unwrap();
            let b = fb.brep_mut();
            let rec = b.edgeuse_mut(eu).unwrap();
            rec.uv_trim_curve = Some(Curve::from(line));
            rec.max_edge_face_gap.edgeuse = Some(eu);
            rec.max_edge_face_gap.gap_3d = 0.25;
            let vrec = b.vertexuse_mut(vu).unwrap();
            vrec.vertex_edge_gap.vertexuse = Some(vu);
            vrec.vertex_face_gap.vertexuse = Some(vu);
        }
        let mut solver = ConstantRadiusAssistedFs::from_parts(
            1e-6,
            1e-3,
            1e-6,
            [0.25, 0.25],
            [
                Some(
                    OffsetSurface::new(&k, 0.25, cubic_strip(0.0), SurfaceId::Free(1), 0).unwrap(),
                ),
                None,
            ],
            [1.0, -1.0],
            [None, None],
        );
        let err = examine_n_fix_fillet_geoms(
            &k,
            &mut fb,
            g0,
            true,
            g1,
            false,
            start_fv,
            end_fv,
            1e-6,
            [Some(&mut solver), None],
        )
        .unwrap_err();
        // the real drop runs on rail 0 (a failed drop skips the rail); rail 1 has no
        // solver offset surface, which upstream dereferences without a check
        assert!(
            matches!(err, SolidError::Upstream { code: 1006, .. }),
            "{err:?}"
        );
        // the offset distance was zeroed for the drop and restored
        assert_eq!(
            solver.solver.surfaces[0]
                .as_ref()
                .unwrap()
                .surface
                .offset_distance(),
            0.25
        );
        // geometry 0's start row is now geometry 1's end row; its other rows are its own
        let near = |a: Point3, b: Point3| a.distance(b) < 1e-12;
        let s0 = fb.geom(g0).unwrap().fillet_surface(None).unwrap().unwrap();
        let at = |u: f64, v: f64| s0.evaluate_point(&k, Point2::new(u, v)).unwrap();
        assert!(near(at(0.0, 0.0), Point3::new(3.0, 0.0, 0.0)));
        assert!(near(at(0.0, 1.0), Point3::new(3.0, 2.0, 0.0)));
        assert!(near(at(1.0, 0.0), Point3::new(3.5, 0.0, 0.0)));
        // rail 0 is the v = 0 iso-curve of the adjusted surface; rail 1's iso-curve is
        // set before its drop hits the missing offset surface
        let rails = fb.geom(g0).unwrap().rails;
        let rail0 = fb.brep().edge(rails[0].unwrap()).unwrap();
        let curve = rail0.curve.as_ref().unwrap();
        let ivl = curve.natural_interval();
        assert!(near(
            curve.evaluate_point(&k, ivl.min()).unwrap(),
            Point3::new(3.0, 0.0, 0.0)
        ));
        assert!(near(
            curve.evaluate_point(&k, ivl.max()).unwrap(),
            Point3::new(3.5, 0.0, 0.0)
        ));
        assert!(fb.brep().edge(rails[1].unwrap()).unwrap().curve.is_some());
        // the SetCurve notification cleared the cached state of rail 0's uses
        let rec = fb.brep().edgeuse(eu).unwrap();
        assert!(rec.uv_trim_curve.is_none());
        assert!(rec.drop_curve_fail.is_none());
        assert!(!rec.max_edge_face_gap.is_init());
        let vrec = fb.brep().vertexuse(vu).unwrap();
        assert!(!vrec.vertex_edge_gap.is_init());
        assert!(!vrec.vertex_face_gap.is_init());

        // without the solver the same path is upstream's null dereference
        let (mut fb, [g0, g1], [start_fv, end_fv], _, _) = corner_for_examine(&k);
        let err = examine_n_fix_fillet_geoms(
            &k,
            &mut fb,
            g0,
            true,
            g1,
            false,
            start_fv,
            end_fv,
            1e-6,
            [None, None],
        )
        .unwrap_err();
        assert!(
            matches!(err, SolidError::Upstream { code: 1006, .. }),
            "{err:?}"
        );
        // and with the good surface meeting the corner nothing is adjusted
        let (mut fb, [_, g1], [start_fv, end_fv], _, _) = corner_for_examine(&k);
        examine_n_fix_fillet_geoms(
            &k,
            &mut fb,
            g1,
            false,
            g1,
            false,
            start_fv,
            end_fv,
            1e-6,
            [None, None],
        )
        .unwrap();
    }

    #[test]
    fn transferred_fillet_surface_resolves_in_its_owning_body() {
        use crate::geom::attribute::ObjectKey;
        use crate::geom::object::ObjectRef;
        let k = Kernel::default();
        let mut body = Brep::new_with_infinite_region().unwrap();
        let shell = ShellId::from_index(0);
        let face = body
            .add_face_record(crate::topology::Face {
                surface: Some(bilinear_patch()),
                ..crate::topology::Face::new(shell)
            })
            .unwrap();
        let identity = ObjectRef {
            type_code: 1,
            key: ObjectKey(7),
        };
        let mut g = FilletGeom::new(&k, None, FilletGeomType::Blends).unwrap();
        g.set_fillet_surface(Some(bilinear_patch()));
        // Before MakeFaceBrep the geometry owns the surface; no body is needed.
        assert!(g.fillet_surface(None).unwrap().is_some());
        g.fillet_surface = Some(FilletSurfaceStorage::ManagedFace {
            body: identity,
            face,
        });
        let installed = g
            .fillet_surface(Some(FilletSurfaceOwner {
                identity,
                body: &body,
            }))
            .unwrap()
            .unwrap();
        assert!(core::ptr::eq(
            installed,
            body.face(face).unwrap().surface.as_ref().unwrap()
        ));
        for owner in [
            None,
            Some(FilletSurfaceOwner {
                identity: ObjectRef {
                    type_code: 1,
                    key: ObjectKey(8),
                },
                body: &body,
            }),
        ] {
            assert!(matches!(
                g.fillet_surface(owner),
                Err(SolidError::InvalidInput { .. })
            ));
        }
        // Writes go to the face's surface.
        let flat = Surface::from(crate::surface::plane::Plane::from_normal(
            Vec3::ZERO,
            Vec3::Z,
        ));
        *g.fillet_surface_mut(Some(FilletSurfaceOwner {
            identity,
            body: &mut body,
        }))
        .unwrap()
        .unwrap() = flat;
        assert!(matches!(
            g.fillet_surface_mut(None),
            Err(SolidError::InvalidInput { .. })
        ));
        assert!(matches!(
            body.face(face).unwrap().surface.as_ref().unwrap().kind(),
            SurfaceKind::Plane(_)
        ));
        // A face without a surface is upstream's NULL.
        body.face_mut(face).unwrap().surface = None;
        assert!(matches!(
            g.fillet_surface(Some(FilletSurfaceOwner {
                identity,
                body: &body
            })),
            Err(SolidError::Upstream { .. })
        ));
    }

    /// WR-612 (fork ceb3272): a fillet edge along the x axis from 0 to 10, split in two in
    /// the fillet B-rep. The first half lies on its curve exactly; the second half only to
    /// its tolerance (1e-8 off, a different evaluation of the same curve). With
    /// `fillet_split_edge_keeps_near_half` both halves are found; upstream keeps only the
    /// first. A near edge whose ends are off the curve (a different curve crossing near its
    /// midpoint) is never taken.
    #[test]
    fn wr_612_split_fillet_edge_keeps_its_near_half() {
        let line =
            |a: Point3, b: Point3| Curve::from(BSplineCurve::create_line_segment(3, a, b).unwrap());
        let found = |near_half: bool, second: (Point3, Point3)| {
            let mut k = Kernel::default();
            k.fixes.fillet_split_edge_keeps_near_half = near_half;
            let mut fb = FilletBrep::new();
            let start = fb
                .brep_mut()
                .add_vertex(Point3::new(0.0, 0.0, 0.0))
                .unwrap();
            let end = fb
                .brep_mut()
                .add_vertex(Point3::new(10.0, 0.0, 0.0))
                .unwrap();
            let e = fb.new_fillet_edge(start, end, None).unwrap();
            let record = fb.brep_mut().edge_mut(e).unwrap();
            record.curve = Some(line(
                Point3::new(0.0, 0.0, 0.0),
                Point3::new(10.0, 0.0, 0.0),
            ));
            record.interval = Extent1d::from_min_max(0.0, 1.0);
            // the fillet B-rep: the two halves
            let mut body = FilletBrep::new();
            let mut half = |a: Point3, b: Point3| {
                let va = body.brep_mut().add_vertex(a).unwrap();
                let vb = body.brep_mut().add_vertex(b).unwrap();
                let h = body.new_fillet_edge(va, vb, None).unwrap();
                let r = body.brep_mut().edge_mut(h).unwrap();
                r.curve = Some(line(a, b));
                r.interval = Extent1d::from_min_max(0.0, 1.0);
                r.tolerance = 1e-5;
                h
            };
            let first = half(Point3::new(0.0, 0.0, 0.0), Point3::new(5.0, 0.0, 0.0));
            let other = half(second.0, second.1);
            fb.find_fillet_brep_edge(&k, e, body.brep(), &[first, other], true)
                .unwrap();
            (fb.fillet_edge(e).unwrap().fillet_brep_edges(), first, other)
        };
        let near = (Point3::new(5.0, 1e-8, 0.0), Point3::new(10.0, 1e-8, 0.0));
        let (edges, first, other) = found(true, near);
        assert_eq!(edges, vec![first, other], "both halves");
        let (edges, first, _) = found(false, near);
        assert_eq!(edges, vec![first], "upstream: the near half is dropped");
        // a curve crossing near the midpoint of the second half, its ends off the curve
        let crossing = (Point3::new(5.0, -1.0, 1e-8), Point3::new(10.0, 1.0, 1e-8));
        let (edges, first, _) = found(true, crossing);
        assert_eq!(edges, vec![first], "a crossing curve is not taken");
    }
}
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
