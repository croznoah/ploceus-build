//! The validity checker. Runs after every kernel operation in tests and debug builds.
//! A body that fails it is never handed to the user: the operation reports an error instead.

use crate::topo::{Body, CoedgeId, FaceId, LoopId};
use panda_geom::Vec2;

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
    let mut p = Vec::new();
    let name = |f: FaceId| b.faces[f.ix()].tag.to_string();

    // 1. Back references.
    for (li, l) in b.loops.iter().enumerate() {
        if l.coedges.is_empty() {
            p.push(format!("loop {li} of {} is empty", name(l.face)));
        }
        for &c in &l.coedges {
            if b.coedges[c.ix()].loop_ != LoopId(li as u32) {
                p.push(format!("coedge {} does not point back to loop {li}", c.0));
            }
        }
        if !b.faces[l.face.ix()].loops.contains(&LoopId(li as u32)) {
            p.push(format!("loop {li} is not listed by its face"));
        }
    }

    // 2. Loops are closed chains.
    for (li, l) in b.loops.iter().enumerate() {
        let n = l.coedges.len();
        for k in 0..n {
            let (a, c) = (l.coedges[k], l.coedges[(k + 1) % n]);
            if b.coedge_end(a) != b.coedge_start(c) {
                p.push(format!(
                    "loop {li} of {} is broken between coedges {} and {}",
                    name(l.face),
                    a.0,
                    c.0
                ));
            }
        }
    }

    // 3. Manifold, oriented: each edge used exactly twice, in opposite directions.
    for (ei, uses) in b.edge_uses().iter().enumerate() {
        match uses.as_slice() {
            [a, c] => {
                if b.coedges[a.ix()].forward == b.coedges[c.ix()].forward {
                    p.push(format!(
                        "edge {ei} between {} and {} is used twice in the same direction (faces disagree on orientation)",
                        name(b.face_of_coedge(*a)),
                        name(b.face_of_coedge(*c))
                    ));
                }
            }
            _ => p.push(format!(
                "edge {ei} is used by {} coedges (a closed solid needs 2)",
                uses.len()
            )),
        }
    }

    // 4. Geometry agrees: vertices on edges, edges on faces (through their pcurves).
    for (ei, e) in b.edges.iter().enumerate() {
        let tol = e.tol.max(b.vertices[e.start.ix()].tol);
        if e.curve.eval(e.t0).distance(b.vertices[e.start.ix()].point) > tol {
            p.push(format!("edge {ei} does not start at its start vertex"));
        }
        if e.curve.eval(e.t1).distance(b.vertices[e.end.ix()].point) > tol {
            p.push(format!("edge {ei} does not end at its end vertex"));
        }
    }
    for (ci, c) in b.coedges.iter().enumerate() {
        let e = &b.edges[c.edge.ix()];
        let face = b.face_of_coedge(CoedgeId(ci as u32));
        let s = b.surface_of(face);
        let mut worst: f64 = 0.0;
        for k in 0..SAMPLES {
            let t = e.t0 + (e.t1 - e.t0) * k as f64 / (SAMPLES - 1) as f64;
            let uv = c.pcurve.eval(t);
            worst = worst.max(s.eval(uv.x, uv.y).distance(e.curve.eval(t)));
        }
        if worst > e.tol {
            if std::env::var_os("PANDA_BOOL_DEBUG").is_some() {
                eprintln!("stray: edge {} t {}..{} curve {:?}\n  pcurve {:?}", c.edge.0, e.t0, e.t1, e.curve, c.pcurve);
                for k in 0..9 {
                    let t = e.t0 + (e.t1 - e.t0) * k as f64 / 8.0;
                    let uv = c.pcurve.eval(t);
                    eprintln!("   t {t:.5} uv {uv:.4?} surf {:.4?} curve {:.4?}", s.eval(uv.x, uv.y), e.curve.eval(t));
                }
            }
            p.push(format!(
                "edge {} strays {worst:.2e} mm from face {} (pcurve and 3D curve disagree)",
                c.edge.0,
                name(face)
            ));
        }
    }

    // 5. Loops are oriented: outer loops wind with the face sense in (u, v), holes against it.
    for (fi, f) in b.faces.iter().enumerate() {
        for (k, &l) in f.loops.iter().enumerate() {
            let a = loop_uv_area(b, l);
            let expect_positive = f.sense == (k == 0);
            if a.abs() < 1e-14 || (a > 0.0) != expect_positive {
                p.push(format!(
                    "{} loop {k} winds the wrong way in its surface's parameters (area {a:.3e})",
                    name(FaceId(fi as u32))
                ));
            }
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
        _ => p.push(format!(
            "Euler–Poincaré fails: V={v} E={e} F={f} L={l} S={s}"
        )),
    }

    CheckReport { problems: p, genus }
}

/// Signed area enclosed by a loop in its face's (u, v) space (Green: 1/2 closed integral of u dv - v du).
/// Taken about the loop's first point: a small loop far from the (u, v) origin (a sliver
/// high up a cylinder) is otherwise a small difference of large terms, and a pcurve whose
/// speed is singular at an end (a section curve at a branch end) leaves the quadrature
/// error of those large terms. The end-to-start term keeps the value of a loop that is
/// not closed in (u, v) exactly as before.
pub fn loop_uv_area(b: &Body, l: LoopId) -> f64 {
    let cs = &b.loops[l.ix()].coedges;
    let Some(&first) = cs.first() else { return 0.0 };
    let o = {
        let (t0, _) = b.coedge_range(first);
        b.coedges[first.ix()].pcurve.eval(t0)
    };
    let surf = b.surface_of(b.loops[l.ix()].face);
    let mut a = 0.0;
    let mut span = panda_geom::v2(0.0, 0.0);
    // Gaps between one coedge's end and the next one's start at a point where the surface's
    // (u, v) collapse (a cone's apex): the loop runs along that row, a chord in (u, v).
    let mut chords = 0.0;
    let n = cs.len();
    for (k, &c) in cs.iter().enumerate() {
        let pc = &b.coedges[c.ix()].pcurve;
        let (t0, t1) = b.coedge_range(c);
        span = span + (pc.eval(t1) - pc.eval(t0));
        a += panda_geom::gauss::integrate(t0, t1, 2, |t| {
            let (p, d): (Vec2, Vec2) = pc.eval_deriv(t);
            0.5 * (p - o).cross(d)
        });
        let next = cs[(k + 1) % n];
        let end = pc.eval(t1);
        let start = {
            let (s0, _) = b.coedge_range(next);
            b.coedges[next.ix()].pcurve.eval(s0)
        };
        let gap = start - end;
        if gap.length() > 1e-9 {
            let (su, sv) = surf.derivs(end.x, end.y);
            if su.length() < 1e-9 || sv.length() < 1e-9 {
                // As a chord, instead of the shift the term below assumes for it.
                span = span + gap;
                chords += 0.5 * (end - o).cross(gap);
            }
        }
    }
    a + chords + 0.5 * o.cross(span)
}
