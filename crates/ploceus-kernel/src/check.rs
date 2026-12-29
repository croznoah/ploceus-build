//! The validity checker. Runs after every kernel operation in tests and debug builds.
//! A body that fails it is never handed to the user: the operation reports an error instead.

use crate::topo::{Body, CoedgeId, FaceId, LoopId};
use ploceus_geom::math::Math;
use ploceus_geom::{Curve, Vec2};
use std::sync::Arc;

#[derive(Debug, Clone)]
pub struct CheckReport {
    pub problems: Vec<String>,
    /// Genus from Euler–Poincaré (number of through-holes), when the counts allow it.
    pub genus: Option<i64>,
}

impl CheckReport {
    pub fn is_valid(&self) -> bool {
        self.problems.is_empty()
    }
}

/// Samples per edge for geometric consistency checks.
const SAMPLES: usize = 7;

pub fn check(b: &Body) -> CheckReport {
    let (found, genus) = check_located(b);
    CheckReport { problems: found.into_iter().map(|f| f.message).collect(), genus }
}

/// What kind of defect a checker problem is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Defect {
    /// A boundary does not close: a loop is broken or an edge has only one face.
    Open,
    /// An edge is shared by more than two faces.
    NonManifold,
    /// Faces disagree about which side is outside.
    Orientation,
    /// An edge's curves do not lie on its faces or vertices.
    Geometry,
    /// Bookkeeping: back references, empty loops, Euler–Poincaré.
    Topology,
}

/// One checker problem, with the faces it is about (to say which feature made it).
#[derive(Clone, Debug)]
pub struct Located {
    pub defect: Defect,
    pub message: String,
    pub faces: Vec<FaceId>,
}

/// What the check measures on one face: how far each coedge's pcurve strays from its edge,
/// loop by loop, and each loop's area in (u, v).
struct Measured {
    strays: Vec<f64>,
    areas: Vec<f64>,
}

/// Every feature's result is checked whole, and most of its faces are the last one's.
static MEASURED: crate::memo::FaceMemo<Arc<Measured>> = crate::memo::FaceMemo::new(50_000);

fn measure(b: &Body, f: FaceId) -> Measured {
    let (loops, s) = (&b.faces[f.ix()].loops, b.surface_of(f));
    Measured {
        strays: loops.iter().flat_map(|l| &b.loops[l.ix()].coedges).map(|&c| stray(b, c, s)).collect(),
        areas: loops.iter().map(|&l| loop_uv_area_on(b, l, s)).collect(),
    }
}

/// The farthest a coedge's pcurve on `s` is from its edge's curve, at `SAMPLES` points.
fn stray(b: &Body, c: CoedgeId, s: &ploceus_geom::Surface) -> f64 {
    let c = &b.coedges[c.ix()];
    let e = &b.edges[c.edge.ix()];
    let mut worst: f64 = 0.0;
    for k in 0..SAMPLES {
        let t = e.t0 + (e.t1 - e.t0) * k as f64 / (SAMPLES - 1) as f64;
        let uv = c.pcurve.eval(t);
        worst = worst.max(s.eval(uv.x, uv.y).distance(e.curve.eval(t)));
    }
    worst
}

/// [`check`], with each problem's kind and faces.
pub fn check_located(b: &Body) -> (Vec<Located>, Option<i64>) {
    let mut p: Vec<Located> = Vec::new();
    let push = |p: &mut Vec<Located>, defect: Defect, message: String, faces: Vec<FaceId>| p.push(Located { defect, message, faces });
    let name = |f: FaceId| b.faces[f.ix()].tag.to_string();

    // 1. Back references.
    for (li, l) in b.loops.iter().enumerate() {
        if l.coedges.is_empty() {
            push(&mut p, Defect::Topology, format!("loop {li} of {} is empty", name(l.face)), vec![l.face]);
        }
        for &c in &l.coedges {
            if b.coedges[c.ix()].loop_ != LoopId(li as u32) {
                push(&mut p, Defect::Topology, format!("coedge {} does not point back to loop {li}", c.0), vec![l.face]);
            }
        }
        if !b.faces[l.face.ix()].loops.contains(&LoopId(li as u32)) {
            push(&mut p, Defect::Topology, format!("loop {li} is not listed by its face"), vec![l.face]);
        }
    }

    // 2. Loops are closed chains.
    for (li, l) in b.loops.iter().enumerate() {
        let n = l.coedges.len();
        for k in 0..n {
            let (a, c) = (l.coedges[k], l.coedges[(k + 1) % n]);
            if b.coedge_end(a) != b.coedge_start(c) {
                push(&mut p, Defect::Open, format!(
                    "loop {li} of {} is broken between coedges {} and {}",
                    name(l.face),
                    a.0,
                    c.0
                ), vec![l.face]);
            }
        }
    }

    // 3. Manifold, oriented: each edge used exactly twice, in opposite directions.
    for (ei, uses) in b.edge_uses().iter().enumerate() {
        match uses.as_slice() {
            [a, c] => {
                if b.coedges[a.ix()].forward == b.coedges[c.ix()].forward {
                    push(&mut p, Defect::Orientation, format!(
                        "edge {ei} between {} and {} is used twice in the same direction (faces disagree on orientation)",
                        name(b.face_of_coedge(*a)),
                        name(b.face_of_coedge(*c))
                    ), vec![b.face_of_coedge(*a), b.face_of_coedge(*c)]);
                }
            }
            _ => push(
                &mut p,
                if uses.len() > 2 { Defect::NonManifold } else { Defect::Open },
                format!("edge {ei} is used by {} coedges (a closed solid needs 2)", uses.len()),
                uses.iter().map(|c| b.face_of_coedge(*c)).collect(),
            ),
        }
    }

    // 4. Geometry agrees: vertices on edges, edges on faces (through their pcurves).
    let uses = b.edge_uses();
    let edge_faces = |ei: usize| -> Vec<FaceId> { uses[ei].iter().map(|c| b.face_of_coedge(*c)).collect() };
    for (ei, e) in b.edges.iter().enumerate() {
        let tol = e.tol.max(b.vertices[e.start.ix()].tol);
        if e.curve.eval(e.t0).distance(b.vertices[e.start.ix()].point) > tol {
            push(&mut p, Defect::Geometry, format!("edge {ei} does not start at its start vertex"), edge_faces(ei));
        }
        let tol = e.tol.max(b.vertices[e.end.ix()].tol);
        if e.curve.eval(e.t1).distance(b.vertices[e.end.ix()].point) > tol {
            push(&mut p, Defect::Geometry, format!("edge {ei} does not end at its end vertex"), edge_faces(ei));
        }
    }
    let measured = MEASURED.get_all(b, |f| Arc::new(measure(b, f)));
    let mut strays: Vec<Option<f64>> = vec![None; b.coedges.len()];
    for (f, m) in b.faces.iter().zip(&measured) {
        let cs = f.loops.iter().flat_map(|&l| b.loops[l.ix()].coedges.iter().map(move |&c| (l, c)));
        for ((l, c), &w) in cs.zip(&m.strays) {
            // (A coedge of a broken body may say it is another loop's.)
            if b.coedges[c.ix()].loop_ == l && std::ptr::eq(&b.faces[b.loops[l.ix()].face.ix()], f) {
                strays[c.ix()] = Some(w);
            }
        }
    }
    for (ci, c) in b.coedges.iter().enumerate() {
        let e = &b.edges[c.edge.ix()];
        let face = b.face_of_coedge(CoedgeId(ci as u32));
        let s = b.surface_of(face);
        let worst = strays[ci].unwrap_or_else(|| stray(b, CoedgeId(ci as u32), s));
        if worst > e.tol {
            if std::env::var_os("PLOCEUS_BOOL_DEBUG").is_some() {
                eprintln!("stray: edge {} t {}..{} curve {:?}\n  pcurve {:?}", c.edge.0, e.t0, e.t1, e.curve, c.pcurve);
                for k in 0..9 {
                    let t = e.t0 + (e.t1 - e.t0) * k as f64 / 8.0;
                    let uv = c.pcurve.eval(t);
                    eprintln!("   t {t:.5} uv {uv:.4?} surf {:.4?} curve {:.4?}", s.eval(uv.x, uv.y), e.curve.eval(t));
                }
            }
            push(&mut p, Defect::Geometry, format!(
                "edge {} strays {worst:.2e} mm from face {} (pcurve and 3D curve disagree)",
                c.edge.0,
                name(face)
            ), vec![face]);
        }
    }

    // 5. Loops are oriented: outer loops wind with the face sense in (u, v), holes against it.
    for (fi, f) in b.faces.iter().enumerate() {
        let mut left = 0.0;
        for k in 0..f.loops.len() {
            let a = measured[fi].areas[k];
            left += if f.sense { a } else { -a };
            let expect_positive = f.sense == (k == 0);
            if a.abs() < 1e-14 || (a > 0.0) != expect_positive {
                push(&mut p, Defect::Orientation, format!(
                    "{} loop {k} winds the wrong way in its surface's parameters (area {a:.3e})",
                    name(FaceId(fi as u32))
                ), vec![FaceId(fi as u32)]);
            }
        }
        // (Two rounds moved past each other on a narrow rim: each loop winds as it should, but
        // the hole is the larger.)
        if f.loops.len() > 1 && left <= 0.0 && matches!(b.surface_of(FaceId(fi as u32)), ploceus_geom::Surface::Plane { .. }) {
            push(&mut p, Defect::Orientation, format!("{} is inside out: its holes are larger than its outline", name(FaceId(fi as u32))), vec![FaceId(fi as u32)]);
        }
    }

    // 6. Euler–Poincaré: V - E + F - (L - F) = 2 (S - G).
    let (v, e, f, l, s) = b.counts();
    let lhs = v as i64 - e as i64 + 2 * f as i64 - l as i64;
    let genus = if lhs % 2 == 0 {
        Some(s as i64 - lhs / 2)
    } else {
        None
    };
    match genus {
        Some(g) if g >= 0 => {}
        _ => push(&mut p, Defect::Topology, format!(
            "Euler–Poincaré fails: V={v} E={e} F={f} L={l} S={s}"
        ), Vec::new()),
    }

    (p, genus)
}

/// Does the curve (a section, one of two halves) end where it turns back into its other half
/// at `t0` or `t1`? It runs infinitely fast in its parameter there.
pub(crate) fn ends_in_a_turn(c: &Curve, t0: f64, t1: f64) -> bool {
    let Curve::Section(s) = c else { return false };
    let mean = c.eval(t0).distance(c.eval(t1)) / (t1 - t0).abs();
    s.branch != 0 && [t0, t1].iter().any(|&t| c.deriv(t).length() > 1e4 * mean)
}

/// Signed area enclosed by a loop in its face's (u, v) space (Green: 1/2 closed integral of u dv - v du).
/// Taken about the loop's first point: a small loop far from the (u, v) origin (a sliver
/// high up a cylinder) is otherwise a small difference of large terms, and a pcurve whose
/// speed is singular at an end (a section curve at a branch end) leaves the quadrature
/// error of those large terms. The end-to-start term keeps the value of a loop that is
/// not closed in (u, v) exactly as before.
pub fn loop_uv_area(b: &Body, l: LoopId) -> f64 {
    loop_uv_area_on(b, l, b.surface_of(b.loops[l.ix()].face))
}

fn loop_uv_area_on(b: &Body, l: LoopId, surf: &ploceus_geom::Surface) -> f64 {
    let cs = &b.loops[l.ix()].coedges;
    let Some(&first) = cs.first() else { return 0.0 };
    let o = {
        let (t0, _) = b.coedge_range(first);
        b.coedges[first.ix()].pcurve.eval(t0)
    };
    let mut a = 0.0;
    let mut span = ploceus_geom::v2(0.0, 0.0);
    // Gaps between one coedge's end and the next one's start at a point where the surface's
    // (u, v) collapse (a cone's apex): the loop runs along that row, a chord in (u, v).
    let mut chords = 0.0;
    let n = cs.len();
    for (k, &c) in cs.iter().enumerate() {
        let pc = &b.coedges[c.ix()].pcurve;
        let (t0, t1) = b.coedge_range(c);
        span = span + (pc.eval(t1) - pc.eval(t0));
        let at = |t: f64| {
            let (p, d): (Vec2, Vec2) = pc.eval_deriv(t);
            0.5 * (p - o).cross(d)
        };
        a += if ends_in_a_turn(&b.edges[b.coedges[c.ix()].edge.ix()].curve, t0, t1) {
            // Its speed grows there as one over a root: evenly in the angle, it does not.
            let (m, h) = (0.5 * (t0 + t1), 0.5 * (t1 - t0));
            ploceus_geom::gauss::integrate(0.0, std::f64::consts::PI, 2, |q| at(m - h * q.dcos()) * h * q.dsin())
        } else {
            ploceus_geom::gauss::integrate(t0, t1, 2, at)
        };
        let next = cs[(k + 1) % n];
        let end = pc.eval(t1);
        let start = {
            let (s0, _) = b.coedge_range(next);
            b.coedges[next.ix()].pcurve.eval(s0)
        };
        let gap = start - end;
        if gap.length() > 1e-9 {
            if crate::uvpoly::collapses(surf, end) {
                // As a chord, instead of the shift the term below assumes for it.
                span = span + gap;
                chords += 0.5 * (end - o).cross(gap);
            }
        }
    }
    a + chords + 0.5 * o.cross(span)
}
