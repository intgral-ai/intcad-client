from pathlib import Path
import sys

p, n, _ = map(Path, sys.argv[1:])
prior = Path.home() / ".cache/intcad-platform-ci/platform31-native-side.PVcfBp"
pending = {}

def edit(path, old, new):
    f = n / "crates/solidcore/src" / path
    s = pending.get(f, f.read_text())
    assert s.count(old) == 1, (path, old, s.count(old))
    pending[f] = s.replace(old, new)

gate = (prior / "evidence/observer.platform.patch").read_text()
(p / "crates/smlib/src/core/blend.rs").is_file() or sys.exit(1)
# Apply only the original BACK identification gate; no previous observer probes.
import subprocess
subprocess.run(["git", "-C", str(p), "apply", "--check", "-"], input=gate, text=True, check=True)

src = r'''//! Private read-only capture of the first live tagged edge CCI.
use crate::{
    curve::curve::{Curve, CurveKind},
    geom::{attribute::{Attribute, AttributeStore}, extent1d::Extent1d, solution_array::Solution},
    intersect::{curve_class::CurveClassification, point_class::{ClassGeometry, ClassObject}},
    nurbs::b_spline_curve::BSplineCurve,
    topology::{brep::p3::topology_ref, edge, Brep, EdgeId, FaceId},
    EntityRef,
};
use std::cell::Cell;

type Origins = fn(&Attribute) -> Vec<(usize, usize)>;
#[derive(Clone, Copy)]
struct State { radius: f64, support: FaceId, arc: EdgeId, origins: Origins }
thread_local! {
    static SCOPE: Cell<Option<State>> = const { Cell::new(None) };
    static SEEN: Cell<bool> = const { Cell::new(false) };
    static BODY: Cell<Option<u64>> = const { Cell::new(None) };
    static SNAPSHOT: Cell<Option<*const Brep>> = const { Cell::new(None) };
    static PAIR: Cell<Option<(*const Curve, *const Curve)>> = const { Cell::new(None) };
    static INSERT: Cell<bool> = const { Cell::new(false) };
}

pub struct Scope;
impl Drop for Scope {
    fn drop(&mut self) { SCOPE.set(None); SEEN.set(false); }
}
pub fn begin(radius: f64, support: FaceId, arc: EdgeId, origins: Origins) -> Scope {
    SCOPE.set(Some(State { radius, support, arc, origins }));
    SEEN.set(false);
    Scope
}
pub(crate) struct Link;
impl Drop for Link { fn drop(&mut self) { BODY.set(None); } }
pub(crate) fn link(target: &Brep, face: FaceId, pseudo: &Brep, rib: EdgeId, store: &AttributeStore) -> Option<Link> {
    let s = SCOPE.get()?;
    if s.support != face || SEEN.get() { return None; }
    let serial = target.notify_serial()?;
    let origins = |e| store.attributes(topology_ref(serial, e).key).into_iter()
        .filter_map(|h| store.get(h)).flat_map(s.origins).collect::<Vec<_>>();
    let f = origins(EntityRef::Face(face));
    let a = origins(EntityRef::Edge(s.arc));
    log(format_args!("tag-gate support={f:?} arc={a:?}"));
    if !f.contains(&(0, 6)) || !a.contains(&(0, 0)) { return None; }
    SEEN.set(true);
    BODY.set(Some(serial));
    topology("pseudo-rib", pseudo, rib, None);
    Some(Link)
}
pub(crate) fn arc(b: &Brep, face: FaceId) -> Option<EdgeId> {
    let s = SCOPE.get()?;
    let serial = BODY.get()?;
    (s.support == face && (b.notify_serial() == Some(serial) || SNAPSHOT.get() == Some(b))).then_some(s.arc)
}
pub(crate) struct Snapshot(Option<*const Brep>);
impl Drop for Snapshot { fn drop(&mut self) { SNAPSHOT.set(self.0); } }
pub(crate) fn snapshot(b: &Brep, f: FaceId, snapshot: &Brep) -> Option<Snapshot> {
    arc(b, f)?;
    Some(Snapshot(SNAPSHOT.replace(Some(snapshot))))
}
pub(crate) fn matches<O: ClassObject>(g: &impl ClassGeometry<O>, cc: &CurveClassification<O>, edge: O) -> bool {
    let Some((fb, EntityRef::Face(face))) = cc.face().and_then(|f| g.topology_entity(f)) else { return false; };
    let Some((eb, EntityRef::Edge(e))) = g.topology_entity(edge) else { return false; };
    arc(fb, face) == Some(e) && core::ptr::eq(fb, eb)
}
pub(crate) fn log(args: std::fmt::Arguments<'_>) {
    if let Some(s) = SCOPE.get() { eprintln!("[cci31] scale={} {args}", s.radius / 2.0); }
}
pub(crate) fn topology(label: &str, b: &Brep, e: EdgeId, f: Option<FaceId>) {
    if let Ok(row) = b.edge(e) {
        let ends = edge::start_end_vertices(b, e).ok().map(|(a,z)| [a,z].map(|v| {
            v.and_then(|id| b.vertex(id).ok().map(|r| (id, r.point, r.tolerance)))
        }));
        let uses = row.edgeuses.iter().filter_map(|&id| b.edgeuse(id).ok().map(|u| (id,u.orientation,u.owner))).collect::<Vec<_>>();
        let on_face = f.and_then(|f| edge::edgeuse_of_face(b,e,Some(f)).ok().flatten());
        log(format_args!("topology {label} trim={:?} trim_bits={:x?} endpoints={ends:?} zone={:?} uses={uses:?} on_support={on_face:?}",row.interval, bits(row.interval), row.tolerance));
    }
}
pub(crate) fn bits(iv: Extent1d) -> [u64; 2] { [iv.min().to_bits(), iv.max().to_bits()] }
fn spline_bits(label: &str, b: &BSplineCurve) {
    if let Some(n) = &b.nurb {
        let net = n.cpts().iter().map(|p| [p.x,p.y,p.z,p.w].map(f64::to_bits)).collect::<Vec<_>>();
        let knots = n.knots().iter().map(|v| v.to_bits()).collect::<Vec<_>>();
        log(format_args!("nurb-bits {label} degree={} knots={knots:016x?} homogeneous_net={net:016x?}", n.degree()));
    }
}
pub(crate) fn definition(label: &str, c: &Curve) {
    log(format_args!("definition {label} dim={} natural={:?} natural_bits={:x?} owner_zone={:?} stored={:?}", c.dim(), c.natural_interval(), bits(c.natural_interval()), c.owner_zone_tol_3d(), c.kind()));
    match c.kind() {
        CurveKind::BSpline(b) => spline_bits(label, b),
        CurveKind::Ellipse(e) => spline_bits(label, &e.base),
        CurveKind::CrvOnSurf(c) => definition(&format!("{label}.uv"), c.uv_curve()),
        _ => (),
    }
}
pub(crate) struct Pair(Option<(*const Curve, *const Curve)>);
impl Drop for Pair { fn drop(&mut self) { PAIR.set(self.0); } }
pub(crate) fn pair(a: &Curve, b: &Curve) -> Pair { Pair(PAIR.replace(Some((a,b)))) }
pub(crate) fn solving(a: &Curve, b: &Curve) -> bool { PAIR.get() == Some((a,b)) }
pub(crate) struct Insertion(bool);
impl Drop for Insertion { fn drop(&mut self) { INSERT.set(self.0); } }
pub(crate) fn insertion() -> Insertion { Insertion(INSERT.replace(true)) }
pub(crate) fn inserting() -> bool { INSERT.get() }
pub(crate) fn solutions<O>(label: &str, rows: &[Solution<O>]) {
    log(format_args!("candidates {label} count={}", rows.len()));
    for s in rows {
        log(format_args!("candidate {label} kind={:?} nvars={} nobj={} start={:?} end={:?} nodes={:?}",
            s.solution_type, s.num_variables, s.num_objects, s.start, s.end, s.nodes));
    }
}
pub(crate) fn classes<O: ClassObject>(label: &str, g: &impl ClassGeometry<O>, cc: &CurveClassification<O>) {
    for row in cc.intervals() {
        let classes = [&row.start, &row.mid, &row.end].map(|p| {
            (p.point_class(), p.object().and_then(|o| g.topology_entity(o).map(|(_,e)| e)),
                p.pre_snap_param(), p.are_parameters_set().then(|| p.t_param()), p.deviation(), p.sss_point_flag())
        });
        log(format_args!("classification {label} interval={:?} (class,entity,pre_snap_t,target_t,gap,sss)={classes:?}", row.interval));
    }
}
'''

edit("lib.rs", "pub mod blend;", "pub mod blend;\n#[doc(hidden)]\npub mod p31_observer;")
edit("blend/fillet_executive/session/insertion/live.rs",
     "        self.with_geometry(pseudo, target, |k, ti, geometry| {\n            let input = CurveOnSurfaces {",
     """        let _cci31 = match curve {
            FilletObject::Curve(FilletBody::Pseudo, rib) =>
                crate::p31_observer::link(target, face, pseudo.brep(), rib, self.attributes),
            _ => None,
        };
        self.with_geometry(pseudo, target, |k, ti, geometry| {
            let input = CurveOnSurfaces {""")

q = "query/face/p2.rs"
edit(q, """    curve_on_classify_mut(
        k,
        f,
        &mut SnapshotObjects::new(objects, b, cache.snapshot(b)),""",
     """    let snapshot = cache.snapshot(b);
    let _cci31_snapshot = crate::p31_observer::snapshot(b, f, snapshot);
    curve_on_classify_mut(
        k,
        f,
        &mut SnapshotObjects::new(objects, b, snapshot),""")
edit(q, "    // init output\n    reset_classification(k, cc)?;",
     """    use crate::p31_observer as cci31;
    let trace = cci31::arc(objects.brep(), f);
    // init output
    reset_classification(k, cc)?;""")
edit(q, "        if curve.dim() == 2 {\n            // 2D Curve branch",
     """        if trace.is_some() {
            cci31::log(format_args!("face-classify pass={ii} dim={} big_gaps={has_big_gaps} check_3d={do_check_3d} uv_ok={uv_space_okay}", curve.dim()));
        }
        if curve.dim() == 2 {
            // 2D Curve branch""")
edit(q, "            intersect_edges(k, objects, cc, &edges, f, has_big_gaps)?;",
     """            if let Some(arc) = trace {
                cci31::log(format_args!("edge-loop tagged_arc_present={}", edges.contains(&arc)));
                cci31::topology("inherited-arc", objects.brep(), arc, Some(f));
                cci31::classes("after-vertices", &*objects, cc);
            }
            intersect_edges(k, objects, cc, &edges, f, has_big_gaps)?;""")
edit(q, "    Ok(modified)\n}\n\n/// The curve of `cc`",
     """    if trace.is_some() { cci31::classes("face-final", &*objects, cc); }
    Ok(modified)
}

/// The curve of `cc`""")

f = "intersect/curve_class/p9.rs"
edit(f, "        let target = curve(geometry, edge.curve)?;\n        let edge_zone",
     """        use crate::p31_observer as cci31;
        let target = curve(geometry, edge.curve)?;
        let trace = cci31::matches(geometry, self, edge.edge);
        let edge_zone""")
edit(f, "        let mut solutions = Vec::new();\n        if core::ptr::eq(target, working) {",
     """        if trace {
            cci31::log(format_args!("p9 pair support=(0,6) arc=(0,0) source_trim={:?} target_trim={:?} source_trim_bits={:016x?} target_trim_bits={:016x?} pointer_overlap={} source_cache_reused={} options={options:?} face_gap={:?} source_zone={source_zone:?} edge_zone={edge_zone:?} cci_tol={tolerance:?}",
                self.interval(), edge.interval, cci31::bits(self.interval()), cci31::bits(edge.interval),
                core::ptr::eq(target, working), source_cache.is_some(), edge.face_gap));
            cci31::definition("source", working);
            cci31::definition("target", target);
        }
        let mut solutions = Vec::new();
        if core::ptr::eq(target, working) {""")
edit(f, "            let found = working.global_curve_intersect_cached_with_zone_tols(",
     """            let _pair = trace.then(|| cci31::pair(working, target));
            let found = working.global_curve_intersect_cached_with_zone_tols(""")
edit(f, "        Ok((solutions, tolerance))", """        if trace { cci31::solutions("p9-return-before-insertion", &solutions); }
        Ok((solutions, tolerance))""")
edit(f, """            if !solutions.is_empty() {
                // the insertion's surf/surf/surf refinement may edit the source curve""",
     """            use crate::p31_observer as cci31;
            let trace = cci31::matches(&*geometry, self, edge.edge);
            if trace { cci31::classes("p9-before-insertion", &*geometry, self); }
            if !solutions.is_empty() {
                let _insertion = trace.then(cci31::insertion);
                // the insertion's surf/surf/surf refinement may edit the source curve""")
edit(f, """                    Some(tolerance),
                )?;
            }
        }
        Ok(())
    }

    /// The solutions of one edge""",
     """                    Some(tolerance),
                )?;
            }
            if trace { cci31::classes("p9-after-insertion", &*geometry, self); }
        }
        Ok(())
    }

    /// The solutions of one edge""")

f = "intersect/curve_class/p5.rs"
edit(f, "    // if Param is near EdgeIvlStart",
     """    if crate::p31_observer::inserting() {
        crate::p31_observer::log(format_args!("p5 endpoint-snap t={param:?} param_tol={param_xsect_tol:?} xsect_tol={xsect_tol:?} edge_trim={edge_dom:?} near_start={near_start} near_end={near_end}"));
    }
    // if Param is near EdgeIvlStart""")
edit(f, "        if dist < cc_vtx_xsect_tol {\n            // Don't add this vertex",
     """        if crate::p31_observer::inserting() {
            crate::p31_observer::log(format_args!("p5 endpoint-snap distance={dist:?} tolerance={cc_vtx_xsect_tol:?} at_end={at_end}"));
        }
        if dist < cc_vtx_xsect_tol {
            // Don't add this vertex""")
edit(f, "            if do_insertion {\n                classification.insert_point_class(",
     """            if crate::p31_observer::inserting() {
                crate::p31_observer::log(format_args!("p5 single admission={do_insertion} sss={sss_point_flag} t_source={:?} t_target={:?} gap={:?}",
                    pc.pre_snap_param(), pc.t_param(), pc.deviation()));
            }
            if do_insertion {
                classification.insert_point_class(""")

f = "curve/curve/p8.rs"
edit(f, "        let [h_this, h_other] = opts.handles;\n        let same_curve",
     """        use crate::p31_observer as cci31;
        let trace = cci31::solving(self, other);
        if trace {
            cci31::log(format_args!("gci entry direct_analytic=({},{}) skip_coincidence={} contacts_at_ends={}", self.is_analytic(), other.is_analytic(), opts.skip_global_coincidence_check, k.fixes.curve_contacts_at_curve_ends));
        }
        let [h_this, h_other] = opts.handles;
        let same_curve""")
edit(f, "            if bbox.are_disjoint(&root2.bbox, 0.0) {",
     """            if trace { cci31::log(format_args!("gci boxes-disjoint={}", bbox.are_disjoint(&root2.bbox, 0.0))); }
            if bbox.are_disjoint(&root2.bbox, 0.0) {""")
edit(f, "        let mut analy2: Option<Curve> = None;",
     """        if trace { cci31::log(format_args!("gci cached-source-analytic={}", analy1.is_some())); }
        let mut analy2: Option<Curve> = None;""")
edit(f, "            if let Some(a2) = a2_ref {",
     """            if trace { cci31::log(format_args!("gci cached-target-analytic={}", a2_ref.is_some())); }
            if let Some(a2) = a2_ref {""")
edit(f, "        // exit condition: no leafNode/leafNode possible solutions",
     """        if trace { cci31::solutions("gci-IntersectionTest", sols.as_slice()); }
        // exit condition: no leafNode/leafNode possible solutions""")
edit(f, "                solved?;\n                let mut finished",
     """                solved?;
                if trace { cci31::solutions("gci-single-leaf-local", sols.as_slice()); }
                let mut finished""")
edit(f, "                if finished {\n                    return Ok(sols);",
     """                if trace { cci31::log(format_args!("gci single-leaf finished={finished}")); }
                if finished {
                    return Ok(sols);""")
edit(f, "            if !needs_more_work {\n                return Ok(sols);",
     """            if trace {
                cci31::solutions("gci-global-coincidence", sols.as_slice());
                cci31::log(format_args!("gci after-coincidence needs_more_work={needs_more_work}"));
            }
            if !needs_more_work {
                return Ok(sols);""")
edit(f, "        // Refine Range solutions.\n        refine(k, &mut sols, &named)?;",
     """        if trace { cci31::solutions("gci-general-solve-before-refine", sols.as_slice()); }
        // Refine Range solutions.
        refine(k, &mut sols, &named)?;""")
edit(f, "        // Now sort through the intersections looking for cases",
     """        if trace { cci31::solutions("gci-after-refine-before-sort", sols.as_slice()); }
        // Now sort through the intersections looking for cases""")

pending[n / "crates/solidcore/src/p31_observer.rs"] = src
subprocess.run(["git", "-C", str(p), "apply", "-"], input=gate, text=True, check=True)
for file, text in pending.items():
    file.write_text(text)
