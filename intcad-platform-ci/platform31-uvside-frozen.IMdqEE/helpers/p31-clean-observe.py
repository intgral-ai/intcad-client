from pathlib import Path
import re
import sys

p, n, archive = map(Path, sys.argv[1:])
native = n / "crates/solidcore/src"
platform = p / "crates/smlib/src/core"
pending = {}


def edit(root, path, old, new):
    f = root / path
    s = pending.get(f, f.read_text())
    assert s.count(old) == 1, (path, old, s.count(old))
    pending[f] = s.replace(old, new)


def ne(path, old, new):
    edit(native, path, old, new)


def pe(path, old, new):
    edit(platform, path, old, new)


# Use the archive's original singleton geometric witness and tag predicates.
gate = (archive / "evidence/observer.platform.patch").read_text()
gate = "\n".join(line[1:] for line in gate.splitlines()[8:31])
assert gate.startswith("    let _p31_scope") and gate.endswith("    } else { None };")
gate = gate.replace("_p31_scope", "p31_scope").replace(
    "        Some(solidcore::p31_observer::begin(*radius, face, arc, super::history::p31_live_origins))",
    """        let arc_side = before.iter().copied()
            .find(|f| super::history::p31_origin(b, EntityRef::Face(*f), (0, 0)));
        Some(solidcore::p31_observer::Scope::new(
            *radius, face, arc, arc_side, super::history::p31_live_origins,
        ))""",
)
pe("blend.rs", "    let before = face_set(b)?;\n    // The edge a sized refusal", "    let before = face_set(b)?;\n" + gate + "\n    // The edge a sized refusal")
pe("blend.rs", "Ok(Ok(set_back)) => match s.do_filleting(k, None) {", """Ok(Ok(set_back)) => match {
                k.p31_observer.set(p31_scope);
                let result = s.do_filleting(k, None);
                k.p31_observer.set(None);
                result
            } {""")
pe("history.rs", "fn samples(k: &Kernel", """pub(super) fn p31_origin(b: &Brep, e: EntityRef, origin: Origin) -> bool {
    tag_on(b, e).is_some_and(|tag| tag.origins.contains(&origin))
}

pub(super) fn p31_live_origins(a: &solidcore::geom::attribute::Attribute) -> Vec<Origin> {
    if a.attribute_id() != TAG_ID { return Vec::new(); }
    a.application_value::<Tag>()
        .map(|tag| tag.origins.iter().copied().collect()).unwrap_or_default()
}

pub(super) fn samples(k: &Kernel""")

ne("lib.rs", "pub mod blend;", "pub mod blend;\n#[doc(hidden)]\npub mod p31_observer;")
ne("kernel.rs", "pub struct Kernel {\n", """pub struct Kernel {
    /// Scratch-only Platform #31 geometric observations; never read by model decisions.
    #[doc(hidden)]
    pub p31_observer: Cell<Option<crate::p31_observer::Scope>>,
""")
ne("kernel.rs", "            fixes: UpstreamFixes::default(),", """            p31_observer: Cell::new(None),
            fixes: UpstreamFixes::default(),""")
ne("boolean/merge/p4/kernel_adapter.rs", "        fixes: k.fixes,", """        p31_observer: core::cell::Cell::new(None),
        fixes: k.fixes,""")

live = "blend/fillet_executive/session/insertion/live.rs"
ne(live, """        self.with_geometry(pseudo, target, |k, ti, geometry| {
            let input = CurveOnSurfaces {""", """        let previous = self.k.p31_observer.get();
        if let FilletObject::Curve(FilletBody::Pseudo, rib) = curve {
            crate::p31_observer::enter_link(self.k, target, face, pseudo.brep(), rib, self.attributes);
        }
        let result = self.with_geometry(pseudo, target, |k, ti, geometry| {
            let input = CurveOnSurfaces {""")
ne(live, """            attempt.status
        })
    }
    pub(super) fn merge_corner_curve(""", """            attempt.status
        });
        // Keep the first-link observation latch, but not its live body identity.
        if let Some(mut scope) = previous {
            scope.seen = self.k.p31_observer.get().is_some_and(|s| s.seen);
            self.k.p31_observer.set(Some(scope));
        }
        result
    }
    pub(super) fn merge_corner_curve(""")
ne(live, """        let previous = self.k.p31_observer.get();""", """        if let Some(scope) = self.k.p31_observer.get() {
            scope.uv_capture(self.k, "merge-before-linked", target, scope.support);
        }
        let previous = self.k.p31_observer.get();""")
ne(live, """        // Keep the first-link observation latch, but not its live body identity.
        if let Some(mut scope) = previous {
            scope.seen = self.k.p31_observer.get().is_some_and(|s| s.seen);
            self.k.p31_observer.set(Some(scope));
        }
        result""", """        // Keep the first-link observation latch, but not its live body identity.
        if let Some(mut scope) = previous {
            scope.seen = self.k.p31_observer.get().is_some_and(|s| s.seen);
            self.k.p31_observer.set(Some(scope));
        }
        if let Some(scope) = self.k.p31_observer.get() {
            scope.uv_capture(self.k, "merge-after-linked", target, scope.support);
        }
        result""")
ne(live, """        self.objects.target.set_editing_enabled(editing);
        result
    }
}

#[cfg(test)]""", """        if let Some(scope) = k.p31_observer.get() {
            scope.uv_capture(k, "post-insert-rib", self.objects.target, scope.support);
        }
        self.objects.target.set_editing_enabled(editing);
        result
    }
}

#[cfg(test)]""")

q = "query/face/p2.rs"
ne(q, """    curve_on_classify_mut(
        k,
        f,
        &mut SnapshotObjects::new(objects, b, cache.snapshot(b)),
        do_point_classify,
        cc,
        has_big_gaps,
        do_check_3d,
        uv_space_okay,
    )
}""", """    let snapshot = cache.snapshot(b);
    let previous = k.p31_observer.get();
    if let Some(mut scope) = previous.filter(|s| s.arc_on(b, f).is_some()) {
        scope.snapshot = Some(crate::p31_observer::identity(snapshot));
        k.p31_observer.set(Some(scope));
    }
    let result = curve_on_classify_mut(
        k,
        f,
        &mut SnapshotObjects::new(objects, b, snapshot),
        do_point_classify,
        cc,
        has_big_gaps,
        do_check_3d,
        uv_space_okay,
    );
    if let Some((scope, arc)) = k.p31_observer.get()
        .and_then(|s| s.arc_on(snapshot, f).map(|arc| (s, arc))) {
        scope.topology("inherited-arc", snapshot, arc, Some(f));
        scope.classes("face-final", &SnapshotObjects::new(objects, b, snapshot), cc);
        scope.uv_capture(k, "post-face-classify-snapshot", snapshot, f);
        scope.uv_capture(k, "post-face-classify-live", b, f);
    }
    k.p31_observer.set(previous);
    result
}""")

ic = "intersect/curve_class/p9.rs"
ne(ic, """            if !solutions.is_empty() {
                // the insertion's surf/surf/surf refinement may edit the source curve""", """            let trace = crate::p31_observer::matched(k, &*geometry, self, edge.edge);
            if let Some(scope) = trace {
                scope.classes("p9-before-insertion", &*geometry, self);
                if let Some((fb, face)) = scope.support_of(&*geometry, self) {
                    scope.uv_capture(k, "p9-before-contact", fb, face);
                }
            }
            if !solutions.is_empty() {
                // the insertion's surf/surf/surf refinement may edit the source curve""")
ne(ic, """                    Some(tolerance),
                )?;
            }
        }
        Ok(())
    }

    /// The solutions of one edge""", """                    Some(tolerance),
                )?;
            }
            if let Some(scope) = trace {
                scope.classes("p9-after-insertion", &*geometry, self);
                if let Some((fb, face)) = scope.support_of(&*geometry, self) {
                    scope.uv_capture(k, "p9-after-contact", fb, face);
                }
            }
        }
        Ok(())
    }

    /// The solutions of one edge""")
ne(ic, """        let mut solutions = Vec::new();
        if core::ptr::eq(target, working) {""", """        use crate::p31_observer as obs;
        let trace = obs::matched(k, geometry, self, edge.edge);
        if let Some(scope) = trace {
            scope.log(format_args!("p9 pair support=(0,6) arc=(0,0) source_trim={:?} target_trim={:?} source_trim_bits={:016x?} target_trim_bits={:016x?} pointer_overlap={} source_cache_reused={} options={options:?} face_gap={:?} source_zone={source_zone:?} edge_zone={edge_zone:?} cci_tol={tolerance:?}",
                self.interval(), edge.interval, obs::bits(self.interval()), obs::bits(edge.interval),
                core::ptr::eq(target, working), source_cache.is_some(), edge.face_gap));
            scope.definition("source", working);
            scope.definition("target", target);
        }
        let mut solutions = Vec::new();
        if core::ptr::eq(target, working) {""")
ne(ic, """            let found = working.global_curve_intersect_cached_with_zone_tols(""", """            let previous = k.p31_observer.get();
            if let Some(mut scope) = trace {
                scope.pair = Some((obs::identity(working), obs::identity(target)));
                k.p31_observer.set(Some(scope));
            }
            let found = working.global_curve_intersect_cached_with_zone_tols(""")
ne(ic, """                [None, Some(edge_zone)],
            )?;
            solutions.extend(""", """                [None, Some(edge_zone)],
            );
            if trace.is_some() { k.p31_observer.set(previous); }
            let found = found?;
            solutions.extend(""")
ne(ic, "        Ok((solutions, tolerance))", """        if let Some(scope) = trace { scope.solutions("p9-return-before-insertion", &solutions); }
        Ok((solutions, tolerance))""")

c = "curve/curve/p8.rs"
ne(c, """        let [h_this, h_other] = opts.handles;
        let same_curve""", """        let trace = k.p31_observer.get().filter(|s| {
            use crate::p31_observer::identity;
            s.pair == Some((identity(self), identity(other)))
        });
        if let Some(scope) = trace {
            scope.log(format_args!("gci entry direct_analytic=({},{}) skip_coincidence={} contacts_at_ends={}",
                self.is_analytic(), other.is_analytic(), opts.skip_global_coincidence_check,
                k.fixes.curve_contacts_at_curve_ends));
        }
        let [h_this, h_other] = opts.handles;
        let same_curve""")
for anchor, label in [
    ("        // exit condition: no leafNode/leafNode possible solutions", "gci-IntersectionTest"),
    ("                let mut finished = true;", "gci-single-leaf-local"),
    ("            if !needs_more_work {\n                return Ok(sols);", "gci-global-coincidence"),
    ("        // Refine Range solutions.\n        refine(k, &mut sols, &named)?;", "gci-general-solve-before-refine"),
]:
    indent = " " * (len(anchor) - len(anchor.lstrip()))
    ne(c, anchor, indent + f'if let Some(scope) = trace {{ scope.solutions("{label}", sols.as_slice()); }}\n' + anchor)
ne(c, """                if finished {
                    return Ok(sols);""", """                if finished {
                    if let Some(scope) = trace { scope.log(format_args!("gci single-leaf finished=true")); }
                    return Ok(sols);""")

lp = "query/loop.rs"
ne(lp, """    // remember when checking for points on poles is required
    let common_poles = poles & loop_boundaries & uv_boundaries;""", """    // remember when checking for points on poles is required
    let common_poles = poles & loop_boundaries & uv_boundaries;
    let scope = k.p31_observer.get().filter(|s| s.uv_walk);
    macro_rules! walk_exit { ($($a:tt)*) => { if let Some(scope) = scope { scope.log_uv(format_args!($($a)*)); } }; }
    if let Some(scope) = scope {
        let fuo = b.faceuse(fu).ok().map(|r| r.orientation);
        let luo = b.loopuse(lu).ok().map(|r| r.orientation);
        scope.log_uv(format_args!("walk entry case={:?} loop={l:?} loopuse={lu:?} face={f:?} faceuse={fu:?} fu_orientation={fuo:?} lu_orientation={luo:?} uv={uv:?} zone_tol={zone_tol:?} tol_uv={tol_uv:?} uv_boundaries={uv_boundaries} loop_boundaries={loop_boundaries} common_poles={common_poles} domain={srf_uv_domain:?}", scope.uv_case));
    }""")
ne(lp, """        // UVPoints on Singular boundaries shared by the loop are always classified
        // ON_BOUNDARY
        return Ok(out);""", """        // UVPoints on Singular boundaries shared by the loop are always classified
        // ON_BOUNDARY
        walk_exit!("walk exit=common-pole-boundary edge={:?}", out.on_edge);
        return Ok(out);""")
ne(lp, """    if !b.ensure_trim_curve(k, last_eu)? {
        // stat != SM_SUCCESS || pThisUVCurve == NULL
        return Ok(UvContainment::of(PointContainment::Unknown));
    }""", """    if !b.ensure_trim_curve(k, last_eu)? {
        // stat != SM_SUCCESS || pThisUVCurve == NULL
        walk_exit!("walk exit=last-end-unprepared");
        return Ok(UvContainment::of(PointContainment::Unknown));
    }""")
ne(lp, """    let mut last_end_uv = {
        let last_trim = eu1::uv_trim_curve(b, last_eu)?
            .0
            .ok_or_else(|| null("ContainsUVPoint: edge use without UV trim curve"))?;""", """    let mut last_end_uv = {
        let last_trim = match eu1::uv_trim_curve(b, last_eu)?.0 {
            Some(trim) => trim,
            None => {
                walk_exit!("walk exit=last-end-missing-trim");
                return Err(null("ContainsUVPoint: edge use without UV trim curve"));
            }
        };""")
ne(lp, """        if let Some(param) = on_edge_curve {
            // TgtPoint is on EdgeCurve - set output and return
            return Ok(UvContainment::on(this_edge, param));
        }""", """        if let Some(param) = on_edge_curve {
            // TgtPoint is on EdgeCurve - set output and return
            walk_exit!("walk exit=on-edge-early edge={:?} param={param:?}", this_edge);
            return Ok(UvContainment::on(this_edge, param));
        }""")
ne(lp, """        if !b.ensure_trim_curve(k, this_eu)? {
            // we can't work
            return Ok(UvContainment::of(PointContainment::Unknown));
        }""", """        if !b.ensure_trim_curve(k, this_eu)? {
            // we can't work
            walk_exit!("walk exit=this-eu-unprepared edge={:?}", this_edge);
            return Ok(UvContainment::of(PointContainment::Unknown));
        }""")
ne(lp, """        let trim = eu1::uv_trim_curve(b, this_eu)?
            .0
            .ok_or_else(|| null("ContainsUVPoint: edge use without UV trim curve"))?;""", """        let trim = match eu1::uv_trim_curve(b, this_eu)?.0 {
            Some(trim) => trim,
            None => {
                walk_exit!("walk exit=this-eu-missing-trim edge={:?}", this_edge);
                return Err(null("ContainsUVPoint: edge use without UV trim curve"));
            }
        };""")
ne(lp, """    if accum == 0 {
        return Ok(UvContainment::of(PointContainment::Outside));""", """    if accum == 0 {
        walk_exit!("walk exit=outside-zero");
        return Ok(UvContainment::of(PointContainment::Outside));""")
ne(lp, """    } else if accum == 4 || accum == -4 {
        return Ok(inside(accum));""", """    } else if accum == 4 || accum == -4 {
        walk_exit!("walk exit=inside-four accum={accum}");
        return Ok(inside(accum));""")
ne(lp, """    if accum == 1 || accum == -1 {
        return Ok(UvContainment::of(PointContainment::Outside));""", """    if accum == 1 || accum == -1 {
        walk_exit!("walk exit=outside-one accum={accum}");
        return Ok(UvContainment::of(PointContainment::Outside));""")
ne(lp, """    } else if accum == 3 || accum == -3 || accum == 5 || accum == -5 {
        return Ok(inside(accum));""", """    } else if accum == 3 || accum == -3 || accum == 5 || accum == -5 {
        walk_exit!("walk exit=inside-odd accum={accum}");
        return Ok(inside(accum));""")
ne(lp, """    // This is an error.  The only bit-noise error should be at the start/end of the
    // loop, and it can't be off by two.
    Ok(UvContainment::of(PointContainment::Unknown))""", """    // This is an error.  The only bit-noise error should be at the start/end of the
    // loop, and it can't be off by two.
    walk_exit!("walk exit=unknown-two accum={accum}");
    Ok(UvContainment::of(PointContainment::Unknown))""")

pc = "intersect/point_class.rs"
ne(pc, """        let vertex_id = match target {
            EntityRef::Region(r) => {""", """        let watched = k.p31_observer.get().filter(|s| {
            s.body.is_some() && s.body == b.notify_serial() &&
                matches!(target, EntityRef::Vertex(_) | EntityRef::Edge(_))
        });
        if let Some(scope) = watched {
            let tags = scope.tags(env.attributes, (env.key_of)(target).key);
            scope.log(format_args!("selected class={:?} target={target:?} origins={tags:?} source_t={:?} target_t={:?} src_xyz={src_point:?} gap={:?} sss={}",
                self.point_class(), self.pre_snap_param(), self.t_param(), self.deviation(), self.sss_point_flag()));
        }
        let vertex_id = match target {
            EntityRef::Region(r) => {""")
ne(pc, """                let v = split.vertex.ok_or_else(|| SolidError::sm_err(OP_MERGE))?;
                if !split.split {""", """                let v = split.vertex.ok_or_else(|| SolidError::sm_err(OP_MERGE))?;
                if let Some(scope) = watched {
                    scope.log(format_args!("split source={e:?} split={} vertex={v:?} xyz={:?} edges={:?}",
                        split.split, b.vertex(v).ok().map(|row| row.point), split.edges));
                    if let Some(edges) = split.edges {
                        for edge in edges {
                            let tags = scope.tags(env.attributes, (env.key_of)(EntityRef::Edge(edge)).key);
                            scope.log(format_args!("split child={edge:?} origins={tags:?}"));
                            scope.topology("split-child", b, edge, None);
                        }
                    }
                }
                if !split.split {""")

tr = "blend/fillet_geom/p6.rs"
ne(tr, """                        collect_faces(
                            k,
                            target,
                            &mut TrimTraversalMarks {""", """                        let previous = k.p31_observer.get();
                        if let Some(mut scope) = previous {
                            scope.walk = Some((adj_orig_face, false, false));
                            k.p31_observer.set(Some(scope));
                            scope.log(format_args!("trim seed side={ii} rail={brep_edge:?} inside={matched_orig_face:?} radial_outside={adj_orig_face:?}"));
                        }
                        let collected = collect_faces(
                            k,
                            target,
                            &mut TrimTraversalMarks {""")
ne(tr, """                            None,
                        )?;

                        // for every sCollectedFaces,""", """                            None,
                        );
                        k.p31_observer.set(previous);
                        collected?;
                        if let Some(scope) = previous {
                            scope.log(format_args!("trim seed-result side={ii} faces={collected_faces:?} outside_reached={}",
                                adj_orig_face.is_some_and(|f| collected_faces.contains(&f))));
                        }

                        // for every sCollectedFaces,""")
ne(tr, """        // when no connected OrigFaces 'leaked' outside the fillet boundaries
        if !bad_trim""", """        // when no connected OrigFaces 'leaked' outside the fillet boundaries
        if let Some(scope) = k.p31_observer.get() {
            scope.log(format_args!("trim final bad_trim={bad_trim} discard_candidates={del_faces:?}"));
        }
        if !bad_trim""")
ne(tr, """        let mut bad_trim = false;

        let mut del_faces: Vec<FaceId> = Vec::new();""", """        let mut bad_trim = false;
        if let Some(scope) = k.p31_observer.get() {
            scope.uv_capture(k, "pre-trim", target, scope.support);
        }

        let mut del_faces: Vec<FaceId> = Vec::new();""")

ne("topology/topology_traverser.rs", """                    stack.push(neighbor);
                }
            }
        }
    }
    Ok(())
}

/// Collect connected wire edges""", """                    if let Some((mut scope, (outside, reached_radial, reached_arc_side))) =
                        k.p31_observer.get().and_then(|s| s.walk.map(|walk| (s, walk))) {
                        let radial = !reached_radial && outside == Some(neighbor);
                        let arc_side = !reached_arc_side && scope.arc_side == Some(neighbor);
                        if radial || arc_side {
                            scope.log(format_args!("trim crossing from={f:?} from_tagged_support={} to={neighbor:?} radial_outside={radial} tagged_arc_side={arc_side} via={e:?}",
                                f == scope.support));
                            scope.topology("trim-crossing", b, e, Some(f));
                            scope.walk = Some((outside, reached_radial || radial, reached_arc_side || arc_side));
                            k.p31_observer.set(Some(scope));
                        }
                    }
                    stack.push(neighbor);
                }
            }
        }
    }
    Ok(())
}

/// Collect connected wire edges""")

# Retain the archival format for exact input and candidate comparisons.
prior = (archive / "helpers/p31-cci-observe.py").read_text()
base = prior.split("src = r'''", 1)[1].split("'''", 1)[0]
imports = base[:base.index("use std::cell")]
imports = imports.replace(
    "    topology::{brep::p3::topology_ref, edge, Brep, EdgeId, FaceId},",
    "    curve::curve::p1::GlobalPointSolveOptions,\n"
    "    curve::curve::p3::PointSolveOptions,\n"
    "    math::{EFF_ZERO, EFF_ZERO_SQRT, Point2, Point3, Vec3},\n"
    "    nurbs::b_spline_surface_n_lib::OrientType,\n"
    "    surface::surface::p1::map_to_2d,\n"
    "    surface::surface::p4::NoObject,\n"
    "    surface::surface::Surface,\n"
    "    surface::surface_cache::face_context::{FaceQueries, PreparedFaceQueries},\n"
    "    topology::{brep::p1::find_side_of_curve, brep::p3::topology_ref, edge, edgeuse::p1 as eu1, loopuse,\n"
    "        Brep, EdgeId, EdgeuseId, FaceId, FaceuseId, LoopId, LoopuseId},",
)
imports = imports.replace(
    "    geom::{attribute::{Attribute, AttributeStore}, extent1d::Extent1d, solution_array::Solution},",
    "    geom::{attribute::{Attribute, AttributeStore}, extent1d::Extent1d,\n"
    "        global_solver::{SolutionRequested, SolverOperation}, solution_array::Solution},",
)
imports = imports.replace(
    "    intersect::{curve_class::CurveClassification, point_class::{ClassGeometry, ClassObject}},",
    "    intersect::{curve_class::CurveClassification, point_class::{ClassGeometry, ClassObject,\n"
    "        PointClassType}},",
)
helpers = base[base.index("pub(crate) fn topology"):base.index("pub(crate) struct Pair")]
topo, rest = helpers.split("pub(crate) fn bits", 1)
bits, rest = rest.split("fn spline_bits", 1)
defs = "fn spline_bits" + rest
tail = base[base.index("pub(crate) fn solutions"):].strip()
methods = topo + defs + tail
methods = re.sub(r"fn (topology|spline_bits|definition|solutions|classes)(<[^>]+>)?\(", r"fn \1\2(&self, ", methods)
methods = re.sub(r"\b(log|spline_bits|definition)\(", r"self.\1(", methods)
methods = methods.replace("fn self.", "fn ")
uv_methods = r'''
    pub(crate) fn log_uv(&self, args: std::fmt::Arguments<'_>) {
        eprintln!("[uv31] scale={} {args}", self.radius / 2.0);
    }
    pub(crate) fn origins_of(&self, b: &Brep, e: EntityRef) -> Vec<(usize, usize)> {
        b.entity_attributes(e).into_iter().flat_map(|(_, a)| (self.origins)(a)).collect()
    }
    pub(crate) fn support_of<'a, O: ClassObject>(
        &self,
        g: &'a impl ClassGeometry<O>,
        cc: &CurveClassification<O>,
    ) -> Option<(&'a Brep, FaceId)> {
        let (fb, EntityRef::Face(face)) = cc.face().and_then(|f| g.topology_entity(f))? else { return None; };
        (face == self.support || self.arc_on(fb, face).is_some()).then_some((fb, face))
    }
    pub(crate) fn set_uv_walk(&self, k: &Kernel, on: bool) {
        if let Some(mut scope) = k.p31_observer.get() {
            scope.uv_walk = on;
            k.p31_observer.set(Some(scope));
        }
    }
    fn walk_point(&self, k: &Kernel, phase: &str, case: &'static str, b: &Brep, loop_id: LoopId, uv: Point2, tol: f64) {
        self.set_uv_walk(k, true);
        if let Some(mut scope) = k.p31_observer.get() {
            scope.uv_case = Some(case);
            k.p31_observer.set(Some(scope));
        }
        let result = crate::query::r#loop::contains_uv_point_with_topology(
            k,
            &mut crate::topology::loopuse::QueryTopology::Prepared(b),
            loop_id,
            None,
            uv,
            tol,
        );
        self.set_uv_walk(k, false);
        if let Some(mut scope) = k.p31_observer.get() {
            scope.uv_case = None;
            k.p31_observer.set(Some(scope));
        }
        match result {
            Ok(c) => self.log_uv(format_args!("walk phase={phase} case={case} uv={uv:?} result=containment:{:?} orientation:{:?} on_edge={:?} edge_param={:?}", c.containment, c.orientation, c.on_edge, c.edge_param)),
            Err(e) => self.log_uv(format_args!("walk phase={phase} case={case} uv={uv:?} result=blocked error={e:?}")),
        }
    }
    fn global_foot(&self, k: &Kernel, trim: &Curve, pt3: Point3) -> (Option<f64>, Option<f64>) {
        let vectors = [Vec3::Z];
        let opts = GlobalPointSolveOptions {
            target_distance: None,
            opt_vectors: Some(&vectors),
            handle: None,
            analytic_handle: None,
            zone_tol_3d: None,
        };
        match trim.global_point_solve::<NoObject>(
            k,
            &trim.natural_interval(),
            SolverOperation::ProjectedMinimize,
            pt3,
            EFF_ZERO_SQRT,
            SolutionRequested::Single,
            &opts,
        ) {
            Ok(sols) => {
                let sol = sols.get(0);
                (sol.and_then(|s| s.start.param(0).ok()), sol.map(|s| s.start.solution_value))
            }
            Err(_) => (None, None),
        }
    }
    fn side_at(&self, k: &Kernel, trim: &Curve, pt3: Point3, param: f64, tol: f64) -> Option<bool> {
        let pv = trim.evaluate(k, param, 1, true, true).ok()?;
        let (p0, p1) = match pv.as_slice() {
            [p0, p1, ..] => (*p0, *p1),
            _ => return None,
        };
        let mut vec = pt3 - p0;
        vec = Vec3::Z.cross(vec).cross(Vec3::Z);
        if vec.length() < tol { return None; }
        let mut tan = Vec3::Z.cross(p1).cross(Vec3::Z);
        if tan.length() < tol { return None; }
        let side = tan.cross(vec);
        if side.length() < EFF_ZERO { return None; }
        Some(side.dot(Vec3::Z) <= 0.0)
    }
    fn local_agreement(&self, k: &Kernel, trim: &Curve, pt3: Point3, foot: f64, tol: f64) -> Option<(f64, Option<bool>)> {
        let iv = trim.natural_interval();
        let span = iv.length();
        let lo = (foot - 0.05 * span).max(iv.min());
        let hi = (foot + 0.05 * span).min(iv.max());
        if !(lo.is_finite() && hi.is_finite() && lo <= hi) { return None; }
        let window = Extent1d::from_min_max(lo, hi);
        let (found, sol) = trim
            .local_point_solve::<NoObject>(k, &window, SolverOperation::Minimize, pt3, &PointSolveOptions::default(), foot)
            .ok()?;
        if !found { return None; }
        let lp = sol.start.param(0).ok()?;
        let ls = self.side_at(k, trim, pt3, lp, tol);
        Some((lp, ls))
    }
    fn interior_of(side: bool, eu: OrientType, lu: OrientType) -> bool {
        if eu == lu { !side } else { side }
    }
    fn side_probe(&self, k: &Kernel, phase: &str, b: &Brep, face: FaceId, uv: Point2, ftol: f64, surface: Option<&Surface>) -> SideResult {
        let Some(surface) = surface else {
            self.log_uv(format_args!("side phase={phase} uv={uv:?} status=blocked reason=no-surface"));
            return SideResult::unknown("no-surface");
        };
        let tol_uv = match map_to_2d(k, ftol, uv, surface) {
            Ok(t) => t,
            Err(e) => {
                self.log_uv(format_args!("side phase={phase} uv={uv:?} status=blocked stage=tol-uv error={e:?}"));
                return SideResult::unknown("tol-uv");
            }
        };
        let pt3 = Point3::new(uv.x, uv.y, 0.0);
        let Ok(frow) = b.face(face) else { return SideResult::unknown("face"); };
        let mut fus: Vec<FaceuseId> = Vec::new();
        if let Some(fu) = frow.faceuse { fus.push(fu); }
        if let Some(fu) = frow.faceuse.and_then(|fu| b.faceuse(fu).ok().and_then(|r| r.mate)) {
            if !fus.contains(&fu) { fus.push(fu); }
        }
        let mut cands: Vec<(EdgeId, EdgeuseId, FaceuseId, LoopuseId, OrientType, OrientType, OrientType, &Curve)> = Vec::new();
        for fu in fus {
            let Ok(fr) = b.faceuse(fu) else { continue; };
            for &lu in &fr.loopuses {
                let Ok(eus) = loopuse::edgeuses(b, lu, None, None) else { continue; };
                for eu in eus {
                    let row = b.edgeuse(eu).ok();
                    let edge = row.and_then(|r| r.edge);
                    let euo = row.map(|r| r.orientation);
                    let luo = b.loopuse(lu).ok().map(|r| r.orientation);
                    let fuo = b.faceuse(fu).ok().map(|r| r.orientation);
                    let (Some(edge), Some(euo), Some(luo), Some(fuo)) = (edge, euo, luo, fuo) else { continue; };
                    if let Ok((Some(trim), _)) = eu1::uv_trim_curve(b, eu) {
                        cands.push((edge, eu, fu, lu, euo, luo, fuo, trim));
                    }
                }
            }
        }
        if cands.is_empty() {
            self.log_uv(format_args!("side phase={phase} uv={uv:?} status=blocked reason=no-trims tol_uv={tol_uv:?}"));
            return SideResult::unknown("no-trims");
        }
        let mut best: Option<(usize, f64, f64)> = None;
        for (i, (_, _, _, _, _, _, _, trim)) in cands.iter().enumerate() {
            let (foot, dist) = self.global_foot(k, trim, pt3);
            let (Some(foot), Some(dist)) = (foot, dist) else { continue; };
            if best.map_or(true, |(_, _, bd)| dist < bd) {
                best = Some((i, foot, dist));
            }
        }
        let Some((idx, foot, dist)) = best else {
            self.log_uv(format_args!("side phase={phase} uv={uv:?} status=blocked reason=no-foot tol_uv={tol_uv:?}"));
            return SideResult::unknown("no-foot");
        };
        let (edge, _eu, _fu, _lu, _euo, _luo, _fuo, trim) = cands[idx];
        let foot_uv = trim.evaluate_point(k, foot).ok().map(|p| Point2::new(p.x, p.y));
        let side_res = find_side_of_curve(k, trim, pt3, Vec3::Z, tol_uv);
        let local = self.local_agreement(k, trim, pt3, foot, tol_uv);
        let local_ok = match (side_res.as_ref().ok().copied(), local) {
            (Some(g), Some((_, Some(l)))) => Some(g == l),
            _ => None,
        };
        let unknown = match &side_res {
            Err(_) if dist <= tol_uv => Some("within-tol"),
            Err(_) => Some("side-err"),
            Ok(_) if local_ok != Some(true) => Some("local-disagree"),
            Ok(_) => None,
        };
        let side = if unknown.is_none() { side_res.as_ref().ok().copied() } else { None };
        let mut interior12 = None;
        let mut interior13 = None;
        for &(e, eu2, fu2, lu2, euo2, luo2, fuo2, _trim2) in &cands {
            if e != edge { continue; }
            let interior = side.map(|s| Self::interior_of(s, euo2, luo2));
            self.log_uv(format_args!("side-eu phase={phase} edge={e:?} eu={eu2:?} fu={fu2:?} fu_orientation={fuo2:?} lu={lu2:?} lu_orientation={luo2:?} eu_orientation={euo2:?} interior={interior:?}"));
            if fuo2 == OrientType::Same { interior12 = interior; }
            if fuo2 == OrientType::Opposite { interior13 = interior; }
        }
        let flip = match (interior12, interior13) { (Some(a), Some(b)) => Some(a != b), _ => None };
        let signed_distance = side.map(|s| if s { -dist } else { dist });
        self.log_uv(format_args!("side phase={phase} uv={uv:?} tol_uv={tol_uv:?} nearest_edge={edge:?} foot={foot:?} foot_uv={foot_uv:?} dist={dist:?} signed_distance={signed_distance:?} side_raw={side_res:?} local={local:?} local_ok={local_ok:?} unknown={unknown:?} interior12={interior12:?} interior13={interior13:?} flip_ok={flip:?}"));
        SideResult { edge: Some(edge), interior12, interior13, foot: Some(foot), dist: Some(dist), unknown }
    }
    fn offset_controls(&self, k: &Kernel, phase: &str, b: &Brep, face: FaceId, ftol: f64, surface: Option<&Surface>, control_uv: Point2) {
        let Some(surface) = surface else { return; };
        let Ok(frow) = b.face(face) else { return; };
        let mut fus: Vec<FaceuseId> = Vec::new();
        if let Some(fu) = frow.faceuse { fus.push(fu); }
        if let Some(fu) = frow.faceuse.and_then(|fu| b.faceuse(fu).ok().and_then(|r| r.mate)) {
            if !fus.contains(&fu) { fus.push(fu); }
        }
        let pt3 = Point3::new(control_uv.x, control_uv.y, 0.0);
        for fu in fus {
            let Ok(fr) = b.faceuse(fu) else { continue; };
            for &lu in &fr.loopuses {
                let Ok(eus) = loopuse::edgeuses(b, lu, None, None) else { continue; };
                for eu in eus {
                    let Some(edge) = b.edgeuse(eu).ok().and_then(|r| r.edge) else { continue; };
                    let Ok((Some(trim), _)) = eu1::uv_trim_curve(b, eu) else { continue; };
                    let (Some(foot), Some(_dist)) = self.global_foot(k, trim, pt3) else { continue; };
                    let Ok(pv) = trim.evaluate(k, foot, 1, true, true) else { continue; };
                    let [_, p1, ..] = pv.as_slice() else { continue; };
                    let tan = crate::math::Vec2::new(p1.x, p1.y);
                    let Ok(tan) = tan.unitize() else { continue; };
                    let normal = crate::math::Vec2::new(-tan.y, tan.x);
                    let foot_uv = match trim.evaluate_point(k, foot) { Ok(p) => Point2::new(p.x, p.y), Err(_) => continue };
                    let tol_foot = match map_to_2d(k, ftol, foot_uv, surface) { Ok(t) => t, Err(_) => continue };
                    if !(tol_foot.is_finite() && tol_foot > 0.0) { continue; }
                    let delta = 100.0 * tol_foot;
                    let loop_id = b.loopuse(lu).ok().and_then(|r| r.loop_);
                    let Some(loop_id) = loop_id else { continue; };
                    for sign in [-1.0f64, 1.0] {
                        let off = Point2::new(foot_uv.x + sign * delta * normal.x, foot_uv.y + sign * delta * normal.y);
                        let side = find_side_of_curve(k, trim, Point3::new(off.x, off.y, 0.0), Vec3::Z, tol_foot);
                        self.log_uv(format_args!("offset phase={phase} edge={edge:?} eu={eu:?} sign={sign:?} foot={foot:?} foot_uv={foot_uv:?} uv={off:?} tol_uv={tol_foot:?} delta={delta:?} side={side:?}"));
                        let case = if sign < 0.0 { "offset-minus" } else { "offset-plus" };
                        self.walk_point(k, phase, case, b, loop_id, off, ftol);
                    }
                }
            }
        }
    }
    pub(crate) fn witness_probe(&self, k: &Kernel, phase: &str, b: &Brep, face: FaceId, loopuses: &[LoopuseId]) {
        let Ok(frow) = b.face(face) else { self.log_uv(format_args!("witness phase={phase} face={face:?} status=missing-face")); return; };
        let dom = frow.uv_domain;
        let (alo, ahi) = (dom.min().x, dom.max().x);
        let dom_bits = [dom.min().x.to_bits(), dom.max().x.to_bits(), dom.min().y.to_bits(), dom.max().y.to_bits()];
        let ftol = frow.tolerance;
        let surface = frow.surface.as_ref();
        self.log_uv(format_args!("witness phase={phase} face={face:?} face_tol={ftol:?} face_domain={dom:?} face_domain_bits={dom_bits:016x?} alo={alo:?} ahi={ahi:?} alo_bits={:016x?} ahi_bits={:016x?}", alo.to_bits(), ahi.to_bits()));
        for &lu in loopuses {
            let fu = b.loopuse(lu).ok().and_then(|r| r.faceuse);
            let fuo = fu.and_then(|fu| b.faceuse(fu).ok()).map(|r| r.orientation);
            let luo = b.loopuse(lu).ok().map(|r| r.orientation);
            let lo = b.loopuse(lu).ok().and_then(|r| r.loop_);
            self.log_uv(format_args!("witness phase={phase} loopuse={lu:?} loop={lo:?} faceuse={fu:?} fu_orientation={fuo:?} lu_orientation={luo:?}"));
        }
        let Some(loop_id) = loopuses.iter().find_map(|&lu| b.loopuse(lu).ok().and_then(|r| r.loop_)) else { return; };
        let delta = ahi - alo;
        if !(delta.is_finite() && delta > 0.0) { self.log_uv(format_args!("witness phase={phase} status=bad-face-domain")); return; }
        const S0: u64 = 0x3ed24e3384b4cbb1;
        const DP: u64 = 0x3ee4f8b588e368f1;
        const LAM_BAND: u64 = 0x3e7ad7f29aa60ec0;
        let (s0, d, lam_band) = (f64::from_bits(S0), f64::from_bits(DP), f64::from_bits(LAM_BAND));
        self.log_uv(format_args!("witness constants phase={phase} s0={s0:?} s0_bits={:016x?} D={d:?} D_bits={:016x?} lambda_band={lam_band:?} lambda_band_bits={:016x?}", s0.to_bits(), d.to_bits(), lam_band.to_bits()));
        let mut positive_count = 0usize;
        let mut positive_interior12 = 0usize;
        let mut positive_exterior12 = 0usize;
        let mut positive_unknown12 = 0usize;
        for (lambda, case) in [
            (0.0, "lambda0-endpoint"),
            (1e-11, "lambda1e-11-rounded"),
            (1e-8, "lambda1e-8-near-band"),
            (1e-6, "lambda1e-6"),
            (lam_band, "lambda-band-v1e-12"),
            (0.25, "lambda0.25"),
            (0.5, "lambda0.5"),
            (0.75, "lambda0.75"),
            (1.0, "lambda1"),
        ] {
            let u = alo + lambda * s0 * (ahi - alo);
            let v = 1.0 - lambda * d;
            let uv = Point2::new(u, v);
            let domain_distance = [u - alo, ahi - u, v, 1.0 - v];
            let min_domain_distance = domain_distance.iter().copied().fold(f64::INFINITY, f64::min);
            self.log_uv(format_args!("witness point phase={phase} case={case} lambda={lambda:?} uv={uv:?} uv_bits=[{:016x?},{:016x?}] domain_distance={domain_distance:?} min_domain_distance={min_domain_distance:?} tol={ftol:?}", u.to_bits(), v.to_bits()));
            self.walk_point(k, phase, case, b, loop_id, uv, ftol);
            let side = self.side_probe(k, phase, b, face, uv, ftol, surface);
            if lambda > 0.0 {
                positive_count += 1;
                match side.interior12 {
                    Some(true) => positive_interior12 += 1,
                    Some(false) => positive_exterior12 += 1,
                    None => positive_unknown12 += 1,
                }
            }
        }
        let all_interior12 = positive_count > 0 && positive_interior12 == positive_count;
        self.log_uv(format_args!("witness side-summary phase={phase} lambda_gt0={positive_count} interior12={positive_interior12} exterior12={positive_exterior12} unknown12={positive_unknown12} all_interior12={all_interior12}"));
        for (case, uv) in [
            ("inside-center", Point2::new(alo + 0.5 * delta, 0.5)),
            ("inside-u-quarter", Point2::new(alo + 0.75 * delta, 0.25)),
            ("outside-natural-u", Point2::new(alo - 0.01 * delta, 0.5)),
            ("outside-natural-v", Point2::new(alo + 0.5 * delta, 1.01)),
            ("outside-natural-both", Point2::new(ahi + 0.01 * delta, 1.01)),
        ] {
            let domain_distance = [uv.x - alo, ahi - uv.x, uv.y, 1.0 - uv.y];
            let min_domain_distance = domain_distance.iter().copied().fold(f64::INFINITY, f64::min);
            self.log_uv(format_args!("witness control phase={phase} case={case} uv={uv:?} uv_bits=[{:016x?},{:016x?}] domain_distance={domain_distance:?} min_domain_distance={min_domain_distance:?} tol={ftol:?}", uv.x.to_bits(), uv.y.to_bits()));
            self.walk_point(k, phase, case, b, loop_id, uv, ftol);
        }
        let mut offset_uv = Point2::new(alo + 0.5 * s0 * delta, 1.0 - 0.5 * d);
        let mut loop_points: Vec<Point2> = Vec::new();
        if let Some(lu) = b.loop_(loop_id).ok().and_then(|r| r.loopuse) {
            if let Ok(eus) = eu1::loopuse_edgeuses(b, lu) {
                for eu in eus {
                    let orient = eu1::orientation(b, eu).ok();
                    if let Ok((Some(trim), _)) = eu1::uv_trim_curve(b, eu) {
                        let iv = trim.natural_interval();
                        let (lo, hi) = if orient == Some(OrientType::Opposite) { (iv.max(), iv.min()) } else { (iv.min(), iv.max()) };
                        if let Ok(p) = trim.evaluate_point(k, lo) { loop_points.push(Point2::new(p.x, p.y)); }
                        if let Ok(p) = trim.evaluate_point(k, hi) { loop_points.push(Point2::new(p.x, p.y)); }
                    }
                }
            }
        }
        if !loop_points.is_empty() {
            let n = loop_points.len() as f64;
            let centroid = Point2::new(
                loop_points.iter().map(|p| p.x).sum::<f64>() / n,
                loop_points.iter().map(|p| p.y).sum::<f64>() / n,
            );
            let domain_distance = [centroid.x - alo, ahi - centroid.x, centroid.y, 1.0 - centroid.y];
            let min_domain_distance = domain_distance.iter().copied().fold(f64::INFINITY, f64::min);
            self.log_uv(format_args!("witness control phase={phase} case=inside-loop-centroid vertices={} uv={centroid:?} uv_bits=[{:016x?},{:016x?}] domain_distance={domain_distance:?} min_domain_distance={min_domain_distance:?} tol={ftol:?}", loop_points.len(), centroid.x.to_bits(), centroid.y.to_bits()));
            self.walk_point(k, phase, "inside-loop-centroid", b, loop_id, centroid, ftol);
            offset_uv = centroid;
        }
        self.offset_controls(k, phase, b, face, ftol, surface, offset_uv);
    }
    pub(crate) fn uv_capture(&self, k: &Kernel, phase: &str, b: &Brep, face: FaceId) {
        if face != self.support { return; }
        let Ok(frow) = b.face(face) else {
            self.log_uv(format_args!("face phase={phase} face={face:?} status=missing"));
            return;
        };
        let face_tol = frow.tolerance;
        let face_origins = self.origins_of(b, EntityRef::Face(face));
        let mut fus: Vec<FaceuseId> = Vec::new();
        if let Some(fu) = frow.faceuse { fus.push(fu); }
        if let Some(fu) = frow.faceuse.and_then(|fu| b.faceuse(fu).ok().and_then(|r| r.mate)) {
            if !fus.contains(&fu) { fus.push(fu); }
        }
        self.log_uv(format_args!("face phase={phase} face={face:?} tol={face_tol:?} origins={face_origins:?} faceuses={fus:?} support={:?} arc={:?} arc_side={:?}", self.support, self.arc, self.arc_side));
        let mut edges: Vec<EdgeId> = Vec::new();
        let mut loopuses: Vec<LoopuseId> = Vec::new();
        for fu in fus {
            let Ok(fr) = b.faceuse(fu) else { continue; };
            for &lu in &fr.loopuses {
                if !loopuses.contains(&lu) { loopuses.push(lu); }
                let eus = match loopuse::edgeuses(b, lu, None, None) { Ok(v) => v, Err(_) => Vec::new() };
                for eu in eus {
                    self.uv_edgeuse(phase, b, face, fu, lu, eu);
                    if let Some(e) = b.edgeuse(eu).ok().and_then(|r| r.edge) {
                        if !edges.contains(&e) { edges.push(e); }
                    }
                }
            }
        }
        self.uv_lineage(phase, b, &edges);
        self.uv_probes(k, phase, b, face, &edges);
        if self.radius == 0.02
            && matches!(phase, "post-face-classify-live" | "p9-before-contact" | "merge-before-linked" | "merge-after-linked" | "post-insert-rib" | "pre-trim")
        {
            self.witness_probe(k, phase, b, face, &loopuses);
        }
    }
    fn uv_edgeuse(&self, phase: &str, b: &Brep, face: FaceId, fu: FaceuseId, lu: LoopuseId, eu: EdgeuseId) {
        let row = b.edgeuse(eu).ok();
        let edge = row.and_then(|r| r.edge);
        let eu_orient = row.map(|r| r.orientation);
        let lu_orient = b.loopuse(lu).ok().map(|r| r.orientation);
        let fu_orient = b.faceuse(fu).ok().map(|r| r.orientation);
        let face_of = eu1::face(b, eu).ok().flatten();
        let lu_of = eu1::loopuse(b, eu).ok().flatten();
        let fu_of = eu1::faceuse(b, eu).ok().flatten();
        let mate = eu1::mate(b, eu).ok().flatten();
        let own = match eu1::uv_trim_curve_pointer(b, eu) { Ok(x) => x, Err(_) => None };
        let mate_slot = mate.and_then(|m| match eu1::uv_trim_curve_pointer(b, m) { Ok(x) => x, Err(_) => None });
        let via_owner = match eu1::uv_trim_curve(b, eu) { Ok((_, owner)) => owner, Err(_) => None };
        let edge_row = edge.and_then(|e| b.edge(e).ok());
        let edge_tol = edge_row.map(|r| r.tolerance);
        let edge_interval = edge_row.map(|r| r.interval);
        let edge_bits = edge_interval.map(bits);
        let edge_key = edge_row.and_then(|r| r.curve.as_ref()).and_then(|c| c.notify_key());
        let edge_origins = edge.map(|e| self.origins_of(b, EntityRef::Edge(e))).unwrap_or_default();
        self.log_uv(format_args!("edgeuse phase={phase} face={face:?} faceuse={fu:?} fu_orientation={fu_orient:?} loopuse={lu:?} loopuse_orientation={lu_orient:?} eu={eu:?} edge={edge:?} eu_orientation={eu_orient:?} face_of={face_of:?} loopuse_of={lu_of:?} faceuse_of={fu_of:?} mate={mate:?} own_slot={} mate_slot={} via_owner={via_owner:?} edge_tol={edge_tol:?} edge_interval_bits={edge_bits:?} edge_curve_key={edge_key:?} edge_origins={edge_origins:?}",
            own.is_some(), mate_slot.is_some()));
        if let Some(c) = own { self.uv_slot(phase, "own", Some(eu), c, eu_orient, edge_tol); }
        if let Some(c) = mate_slot { self.uv_slot(phase, "mate", mate, c, eu_orient, edge_tol); }
        if own.is_none() && mate_slot.is_none() {
            self.log_uv(format_args!("slot phase={phase} eu={eu:?} status=missing"));
        }
    }
    fn uv_slot(&self, phase: &str, role: &str, owner: Option<EdgeuseId>, c: &Curve, eu_orient: Option<OrientType>, edge_tol: Option<f64>) {
        let natural = c.natural_interval();
        let natural_bits = bits(natural);
        let oriented_bits = match eu_orient {
            Some(OrientType::Opposite) => [natural.max().to_bits(), natural.min().to_bits()],
            _ => natural_bits,
        };
        let kind = match c.kind() {
            CurveKind::BSpline(_) => "BSpline",
            CurveKind::Hermite(_) => "Hermite",
            CurveKind::Hyperbola(_) => "Hyperbola",
            CurveKind::Projected(_) => "Projected",
            CurveKind::Iso(_) => "Iso",
            CurveKind::Offset(_) => "Offset",
            CurveKind::Conic(_) => "Conic",
            CurveKind::CrvInVolume(_) => "CrvInVolume",
            CurveKind::CrvOnSurf(_) => "CrvOnSurf",
            CurveKind::TangentField(_) => "TangentField",
            CurveKind::Line(_) => "Line",
            CurveKind::Ellipse(_) => "Ellipse",
            CurveKind::Parabola(_) => "Parabola",
            CurveKind::Composite(_) => "Composite",
        };
        let key = c.notify_key();
        self.log_uv(format_args!("slot phase={phase} role={role} owner={owner:?} dim={} kind={kind} natural_bits={:016x?} oriented_bits={:016x?} eu_orientation={eu_orient:?} edge_tol={edge_tol:?} key={key:?}", c.dim(), natural_bits, oriented_bits));
        if let Some(base) = slot_base(c) {
            if let Some(n) = &base.nurb {
                let knots: Vec<u64> = n.knots().iter().map(|v| v.to_bits()).collect();
                let net: Vec<[u64; 4]> = n.cpts().iter().map(|p| [p.x, p.y, p.z, p.w].map(f64::to_bits)).collect();
                let hash = slot_hash(base);
                self.log_uv(format_args!("slot-net phase={phase} role={role} owner={owner:?} degree={} knots={:016x?} net={:016x?} hash={hash:?}", n.degree(), knots, net));
            } else {
                self.log_uv(format_args!("slot-net phase={phase} role={role} owner={owner:?} status=no-nurb"));
            }
        } else {
            self.log_uv(format_args!("slot-net phase={phase} role={role} owner={owner:?} status=unsupported-controls kind={kind}"));
        }
    }
    fn uv_lineage(&self, phase: &str, b: &Brep, edges: &[EdgeId]) {
        for &e in edges {
            let origins = self.origins_of(b, EntityRef::Edge(e));
            let arc = origins.contains(&(0, 0));
            let rib = origins.contains(&(0, 11));
            if arc || rib {
                self.log_uv(format_args!("lineage phase={phase} edge={e:?} origins={origins:?} arc={arc} rib={rib}"));
            }
        }
        for i in 0..edges.len() {
            for j in (i + 1)..edges.len() {
                let (a, b_e) = (edges[i], edges[j]);
                let Some(ends_a) = edge::start_end_vertices(b, a).ok() else { continue; };
                let Some(ends_b) = edge::start_end_vertices(b, b_e).ok() else { continue; };
                let mut shared: Vec<_> = Vec::new();
                for v1 in [ends_a.0, ends_a.1].into_iter().flatten() {
                    for v2 in [ends_b.0, ends_b.1].into_iter().flatten() {
                        if v1 == v2 && !shared.contains(&v1) { shared.push(v1); }
                    }
                }
                if shared.is_empty() { continue; }
                let origins_a = self.origins_of(b, EntityRef::Edge(a));
                let origins_b = self.origins_of(b, EntityRef::Edge(b_e));
                let tol_a = b.edge(a).ok().map(|r| r.tolerance);
                let tol_b = b.edge(b_e).ok().map(|r| r.tolerance);
                let bits_a = b.edge(a).ok().map(|r| bits(r.interval));
                let bits_b = b.edge(b_e).ok().map(|r| bits(r.interval));
                self.log_uv(format_args!("adjacent phase={phase} a={a:?} b={b_e:?} shared_vertices={shared:?} a_origins={origins_a:?} b_origins={origins_b:?} a_tol={tol_a:?} b_tol={tol_b:?} a_bits={bits_a:?} b_bits={bits_b:?}"));
            }
        }
    }
    fn uv_probes(&self, k: &Kernel, phase: &str, b: &Brep, face: FaceId, edges: &[EdgeId]) {
        let handle_of = |e: EntityRef| -> crate::error::Result<EntityRef> { Ok(e) };
        let queries = match PreparedFaceQueries::new(b, face, &handle_of) {
            Ok(q) => q,
            Err(err) => { self.log_uv(format_args!("probe phase={phase} status=blocked stage=prepare error={err:?}")); return; }
        };
        for &e in edges {
            let Ok(row) = b.edge(e) else { continue; };
            let tol = row.tolerance;
            if !(tol.is_finite() && tol > 0.0) {
                self.log_uv(format_args!("probe phase={phase} edge={e:?} status=blocked reason=tolerance tol={tol:?}"));
                continue;
            }
            for &eu in &row.edgeuses {
                if eu1::face(b, eu).ok().flatten() != Some(face) { continue; }
                let mate = eu1::mate(b, eu).ok().flatten();
                let own = match eu1::uv_trim_curve_pointer(b, eu) { Ok(x) => x, Err(_) => None };
                let m = mate.and_then(|m| match eu1::uv_trim_curve_pointer(b, m) { Ok(x) => x, Err(_) => None });
                for (role, c) in [("own", own), ("mate", m)] {
                    let Some(c) = c else { continue; };
                    if c.dim() != 2 {
                        self.log_uv(format_args!("probe phase={phase} edge={e:?} eu={eu:?} role={role} status=blocked reason=non-2d dim={}", c.dim()));
                        continue;
                    }
                    let iv = c.natural_interval();
                    let (lo, hi) = (iv.min(), iv.max());
                    if !(lo.is_finite() && hi.is_finite() && lo < hi) {
                        self.log_uv(format_args!("probe phase={phase} edge={e:?} eu={eu:?} role={role} status=blocked reason=natural-interval bits={:016x?}", bits(iv)));
                        continue;
                    }
                    let span = hi - lo;
                    let params = [lo, lo + 0.01 * span, lo + 0.5 * span, hi - 0.01 * span, hi];
                    for (index, t) in params.iter().enumerate() {
                        let label = match index { 0 => "min", 1 => "near-min-nonvertex", 2 => "mid", 3 => "near-junction-nonvertex", _ => "max" };
                        let p = match c.evaluate_point(k, *t) {
                            Ok(p) => p,
                            Err(err) => { self.log_uv(format_args!("probe phase={phase} edge={e:?} eu={eu:?} role={role} param={label} t={t:?} status=blocked stage=evaluate error={err:?}")); continue; }
                        };
                        let uv = Point2::new(p.x, p.y);
                        match queries.face_point_classify(k, EntityRef::Face(face), uv, tol) {
                            Ok((code, object)) => {
                                let class = class_label(code);
                                let loop_hit = object.and_then(|o| self.loop_hit(b, face, o));
                                self.log_uv(format_args!("probe phase={phase} edge={e:?} eu={eu:?} role={role} param={label} t={t:?} uv={uv:?} tol={tol:?} class_code={code} class={class} object={object:?} loop_hit={loop_hit:?}"));
                            }
                            Err(err) => {
                                self.log_uv(format_args!("probe phase={phase} edge={e:?} eu={eu:?} role={role} param={label} t={t:?} uv={uv:?} tol={tol:?} status=blocked stage=classify error={err:?}"));
                            }
                        }
                    }
                }
            }
        }
    }
    fn loop_hit(&self, b: &Brep, face: FaceId, entity: EntityRef) -> Option<(FaceuseId, LoopuseId, EdgeuseId)> {
        let EntityRef::Edge(edge) = entity else { return None; };
        let Ok(frow) = b.face(face) else { return None; };
        let mut fus: Vec<FaceuseId> = Vec::new();
        if let Some(fu) = frow.faceuse { fus.push(fu); }
        if let Some(fu) = frow.faceuse.and_then(|fu| b.faceuse(fu).ok().and_then(|r| r.mate)) {
            if !fus.contains(&fu) { fus.push(fu); }
        }
        for fu in fus {
            let Ok(fr) = b.faceuse(fu) else { continue; };
            for &lu in &fr.loopuses {
                let eus = match loopuse::edgeuses(b, lu, None, None) { Ok(v) => v, Err(_) => Vec::new() };
                for eu in eus {
                    if b.edgeuse(eu).ok().and_then(|r| r.edge) == Some(edge) {
                        return Some((fu, lu, eu));
                    }
                }
            }
        }
        None
    }
'''
uv_free = r'''
#[derive(Debug, Clone, Copy)]
pub(crate) struct SideResult {
    pub edge: Option<EdgeId>,
    pub interior12: Option<bool>,
    pub interior13: Option<bool>,
    pub foot: Option<f64>,
    pub dist: Option<f64>,
    pub unknown: Option<&'static str>,
}

impl SideResult {
    pub(crate) const fn unknown(reason: &'static str) -> Self {
        Self { edge: None, interior12: None, interior13: None, foot: None, dist: None, unknown: Some(reason) }
    }
}

fn class_label(code: i32) -> &'static str {
    match PointClassType::from_code(code) {
        Some(PointClassType::Unknown) => "Outside",
        Some(PointClassType::Face) => "OnFace",
        Some(PointClassType::Edge) => "OnEdge",
        Some(PointClassType::Vertex) => "OnVertex",
        Some(_) => "OtherClass",
        None => "UnknownCode",
    }
}

fn slot_base(c: &Curve) -> Option<&BSplineCurve> {
    match c.kind() {
        CurveKind::BSpline(b) => Some(b),
        CurveKind::Line(l) => Some(&l.base),
        CurveKind::Ellipse(e) => Some(&e.base),
        CurveKind::Hyperbola(h) => Some(&h.base),
        _ => None,
    }
}

fn slot_hash(b: &BSplineCurve) -> Option<u64> {
    let n = b.nurb.as_ref()?;
    let mut parts = vec![n.degree() as u64];
    parts.extend(n.knots().iter().map(|v| v.to_bits()));
    for p in n.cpts() { parts.extend([p.x.to_bits(), p.y.to_bits(), p.z.to_bits(), p.w.to_bits()]); }
    Some(fnv(parts.into_iter()))
}

fn fnv(parts: impl Iterator<Item = u64>) -> u64 {
    let mut h = 0xcbf2_9ce4_8422_2325u64;
    for v in parts { h ^= v; h = h.wrapping_mul(0x0000_0100_0000_01b3); }
    h
}
'''
pending[native / "p31_observer.rs"] = imports + r'''
use crate::kernel::Kernel;

type Origins = fn(&Attribute) -> Vec<(usize, usize)>;

/// Scratch-only state owned by the one test kernel.
#[derive(Clone, Copy, Debug)]
pub struct Scope {
    radius: f64,
    pub(crate) support: FaceId,
    arc: EdgeId,
    pub(crate) arc_side: Option<FaceId>,
    origins: Origins,
    pub(crate) seen: bool,
    pub(crate) body: Option<u64>,
    pub(crate) snapshot: Option<usize>,
    pub(crate) pair: Option<(usize, usize)>,
    pub(crate) walk: Option<(Option<FaceId>, bool, bool)>,
    pub(crate) uv_walk: bool,
    pub(crate) uv_case: Option<&'static str>,
}

pub(crate) fn identity<T>(value: &T) -> usize { core::ptr::from_ref(value).addr() }
pub(crate) fn bits''' + bits + r'''
impl Scope {
    /// Arm a trace for the original singleton BACK; no changes to solver options.
    pub fn new(radius: f64, support: FaceId, arc: EdgeId, arc_side: Option<FaceId>, origins: Origins) -> Self {
        let scope = Self { radius, support, arc, arc_side, origins, seen: false, body: None,
            snapshot: None, pair: None, walk: None, uv_walk: false, uv_case: None };
        scope.log(format_args!("gate sharp_back=(0,11) support=(0,6) {support:?} arc=(0,0) {arc:?} arc_side=(0,0) {arc_side:?}"));
        scope
    }
    pub(crate) fn arc_on(self, b: &Brep, face: FaceId) -> Option<EdgeId> {
        let serial = self.body?;
        (face == self.support && (b.notify_serial() == Some(serial) ||
            self.snapshot == Some(identity(b)))).then_some(self.arc)
    }
    pub(crate) fn tags(self, store: &AttributeStore, key: crate::geom::attribute::ObjectKey) -> Vec<(usize, usize)> {
        store.attributes(key).into_iter().filter_map(|h| store.get(h)).flat_map(self.origins).collect()
    }
    pub(crate) fn log(self, args: std::fmt::Arguments<'_>) {
        eprintln!("[cci31] scale={} {args}", self.radius / 2.0);
    }
''' + methods + uv_methods + r'''
}
''' + uv_free + r'''
pub(crate) fn enter_link(k: &Kernel, target: &Brep, face: FaceId, pseudo: &Brep, rib: EdgeId, store: &AttributeStore) {
    let Some(mut scope) = k.p31_observer.get() else { return; };
    if scope.support != face || scope.seen { return; }
    let Some(serial) = target.notify_serial() else { return; };
    let origins = |e| scope.tags(store, topology_ref(serial, e).key);
    let f = origins(EntityRef::Face(face));
    let a = origins(EntityRef::Edge(scope.arc));
    scope.log(format_args!("tag-gate support={f:?} arc={a:?}"));
    if !f.contains(&(0, 6)) || !a.contains(&(0, 0)) { return; }
    scope.seen = true;
    scope.body = Some(serial);
    scope.topology("pseudo-rib", pseudo, rib, None);
    k.p31_observer.set(Some(scope));
}

pub(crate) fn matched<O: ClassObject>(k: &Kernel, g: &impl ClassGeometry<O>, cc: &CurveClassification<O>, edge: O) -> Option<Scope> {
    let scope = k.p31_observer.get()?;
    let (fb, EntityRef::Face(face)) = cc.face().and_then(|f| g.topology_entity(f))? else { return None; };
    let (eb, EntityRef::Edge(e)) = g.topology_entity(edge)? else { return None; };
    (scope.arc_on(fb, face) == Some(e) && core::ptr::eq(fb, eb)).then_some(scope)
}
'''

for f, text in pending.items():
    f.write_text(text)
