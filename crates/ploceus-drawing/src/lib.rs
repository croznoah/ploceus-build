//! 2D engineering drawings of parts: as SVG for `ploceus drawing`, and as one PDF for the app's
//! Export ▸ Drawing.
//!
//! Each part gets a sheet: front, top and right views in third-angle projection, a small
//! isometric view, a border and a title block (design, part, material, mass, scale, units,
//! date, sheet). It has more where one cannot hold all that the part is made from: a shop is to
//! need the drawing and nothing else, so every face is said (`cover`), curved ones as points
//! (`sections`).
//!
//! Lines come from the exact B-rep, not the mesh: edges are sampled from their curves, and
//! the outlines of round faces (silhouettes) are traced where the surface normal is square
//! to the view (marching squares over the face's (u, v) window, each crossing solved on the
//! exact normal, clipped to the face's loops). Each piece is solid where nothing is in front
//! of it and dashed where the part hides it: every sample is tested against the tessellated
//! body (looking towards the viewer, with a small tolerance) and the switch points are found
//! by bisection. Edges where two faces meet smoothly (a flat side running into a rounded
//! corner) are drawn only where they are on the outline. Holes are found from the faces
//! (concave cylinders and cones on one axis: bore, countersink, counterbore; through or
//! blind by casting along the axis), called out with leaders in the view that sees them as
//! circles, and their centres dimensioned from the part's lower-left corner (ordinates), or from
//! the datums their places are held to. How exact the part is to be made goes on as the design says
//! it (`exact`): limits after a size, frames and datums on the lines they are of.

use ploceus_geom::math::Math;
use ploceus_eval::{Model, PartModel};
use ploceus_geom::{Surface, Vec2, Vec3, v2, v3};
use ploceus_kernel::font::{FIGTREE_BOLD, FIGTREE_REGULAR};
use ploceus_kernel::par::map;
use ploceus_kernel::topo::CoedgeId;
use ploceus_kernel::uvpoly::{FacePoly, face_loops, point_on_face};
use ploceus_kernel::{Body, EdgeId, FaceId, Mesh, MeshParams};
use std::collections::HashMap;
use std::f64::consts::TAU;

mod cover;
mod dxf;
mod exact;
mod flat;
mod layout;
mod pdf;
mod sections;
pub use dxf::to_dxf;
use exact::{End, Marks, Row, Spot};
pub use flat::{Kind, Page, flat_drawing, sheets, sheets_of};
pub use layout::drawing;
use layout::Paper;
pub use pdf::{Mark, Picture, report_pdf, text_width, to_pdf, to_pdf_with};

// ---------------------------------------------------------------- views

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ViewKind {
    Front,
    Top,
    Right,
    Iso,
}

impl ViewKind {
    /// (right, up, towards the viewer). Third angle: the top view is drawn above the front
    /// view, the right view to its right.
    pub fn basis(self) -> (Vec3, Vec3, Vec3) {
        match self {
            ViewKind::Front => (Vec3::X, Vec3::Z, -Vec3::Y),
            ViewKind::Top => (Vec3::X, Vec3::Y, Vec3::Z),
            ViewKind::Right => (Vec3::Y, Vec3::Z, Vec3::X),
            ViewKind::Iso => {
                let t = v3(1.0, -1.0, 1.0).normalized();
                let r = v3(1.0, 1.0, 0.0).normalized();
                (r, t.cross(r), t)
            }
        }
    }
    fn label(self) -> &'static str {
        match self {
            ViewKind::Front => "FRONT",
            ViewKind::Top => "TOP",
            ViewKind::Right => "RIGHT",
            ViewKind::Iso => "ISOMETRIC",
        }
    }
}

/// Which way a part is turned for its drawing: the ways that are right, back and up on the sheet's
/// front view.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Turn {
    pub x: Vec3,
    pub y: Vec3,
    pub z: Vec3,
}

impl Turn {
    /// As the design has it.
    pub const PLAIN: Turn = Turn { x: Vec3::X, y: Vec3::Y, z: Vec3::Z };
}

/// A view of a part that may be turned first.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct View {
    pub kind: ViewKind,
    pub turn: Turn,
}

impl From<ViewKind> for View {
    fn from(kind: ViewKind) -> View {
        View { kind, turn: Turn::PLAIN }
    }
}

impl View {
    /// (right, up, towards the viewer), in the part's own axes.
    pub fn basis(self) -> (Vec3, Vec3, Vec3) {
        let (r, u, t) = self.kind.basis();
        let of = |v: Vec3| self.turn.x * v.x + self.turn.y * v.y + self.turn.z * v.z;
        (of(r), of(u), of(t))
    }
    /// Whether it looks along something round.
    fn sees(self, rd: &Round) -> bool {
        self.basis().2.dot(rd.dir).abs() > 1.0 - 1e-6
    }
}

/// A view's lines in its own 2D coordinates (mm, x right, y up).
pub struct Proj {
    pub visible: Vec<Vec<Vec2>>,
    pub hidden: Vec<Vec<Vec2>>,
    /// Visible edges where faces meet smoothly (rims of fillets), for pictorial views.
    pub tangent: Vec<Vec<Vec2>>,
}

/// A body with what the views need precomputed.
pub struct Prep<'a> {
    pub body: &'a Body,
    polys: Vec<FacePoly>,
    mesh: Mesh,
    pub lo: Vec3,
    pub hi: Vec3,
    diag: f64,
    edge_faces: Vec<Vec<usize>>,
    smooth: Vec<bool>,
    /// Each round face's normals on the grid its outline is looked for on: the same in every view.
    normals: Vec<std::sync::OnceLock<Vec<Vec3>>>,
    /// The faces whose lines are not drawn where they are out of sight.
    quiet: Vec<bool>,
}

impl<'a> Prep<'a> {
    pub fn new(body: &'a Body) -> Prep<'a> {
        let faces: Vec<FaceId> = (0..body.faces.len()).map(|i| FaceId(i as u32)).collect();
        let polys = map(&faces, |&f| FacePoly::new(&face_loops(body, f), body.surface_of(f)));
        let mesh = ploceus_kernel::tessellate(body, &MeshParams::default());
        let (lo, hi) = body.bounds().unwrap_or_default();
        let diag = (hi - lo).length().max(1e-3);
        let mut edge_faces = vec![Vec::new(); body.edges.len()];
        for (i, c) in body.coedges.iter().enumerate() {
            edge_faces[c.edge.ix()].push(body.face_of_coedge(CoedgeId(i as u32)).ix());
        }
        let edges: Vec<EdgeId> = (0..body.edges.len()).map(|e| EdgeId(e as u32)).collect();
        let smooth = map(&edges, |&e| ploceus_kernel::edge_is_smooth(body, e));
        let normals = faces.iter().map(|_| Default::default()).collect();
        Prep { body, polys, mesh, lo, hi, diag, edge_faces, smooth, normals, quiet: vec![false; body.faces.len()] }
    }

    /// Leave out the hidden lines of these faces: the far side of a gear's teeth, which says
    /// nothing the near side does not and would be most of the ink.
    pub fn quiet(self, faces: Vec<bool>) -> Prep<'a> {
        Prep { quiet: faces, ..self }
    }

    fn surface(&self, f: usize) -> Surface {
        self.body.surface_of(FaceId(f as u32)).clone()
    }

    fn on_face(&self, f: usize, p: Vec3, tol: f64) -> bool {
        point_on_face(&self.surface(f), &self.polys[f], p, tol)
    }

    fn uv_inside(&self, f: usize, uv: Vec2) -> bool {
        let p = &self.polys[f];
        p.contains(uv) || p.boundary_distance(uv) <= 1e-5
    }

    fn normal_at(&self, f: usize, p: Vec3) -> Vec3 {
        let uv = self.surface(f).project(p);
        self.body.face_normal(FaceId(f as u32), uv.x, uv.y)
    }

    /// The edges round some faces.
    fn edges_of(&self, faces: &[usize]) -> Vec<usize> {
        (0..self.edge_faces.len()).filter(|&e| self.edge_faces[e].iter().any(|f| faces.contains(f))).collect()
    }

    fn sample_edge(&self, e: usize, step: f64) -> Vec<Vec3> {
        let ed = &self.body.edges[e];
        let len = ed.curve.length(ed.t0, ed.t1);
        let n = ed.curve.segments_for(ed.t1 - ed.t0, 0.002, 0.05).max((len / step).ceil() as usize).clamp(1, 6000);
        (0..=n).map(|k| ed.curve.eval(ed.t0 + (ed.t1 - ed.t0) * k as f64 / n as f64)).collect()
    }

    /// Where a round face turns away from the viewer (`d` points at the viewer): 3D polylines.
    fn silhouettes(&self, f: usize, d: Vec3) -> Vec<Vec<Vec3>> {
        let s = self.surface(f);
        let linear_v = match s {
            Surface::Plane { .. } => return Vec::new(),
            Surface::Cylinder { frame, .. } => {
                if frame.z.dot(d).abs() > 1.0 - 1e-9 {
                    return Vec::new();
                }
                true
            }
            Surface::Cone { .. } => true,
            _ => false,
        };
        let poly = &self.polys[f];
        let (u0, u1, v0, v1) = (poly.umin, poly.umax, poly.vmin, poly.vmax);
        if !(u1 > u0 && v1 > v0) {
            return Vec::new();
        }
        let nu = (((u1 - u0) / TAU * 144.0).ceil() as usize).clamp(6, 400);
        let nv = if linear_v { (((v1 - v0) / (self.diag / 200.0)).ceil() as usize).clamp(2, 300) } else { (((v1 - v0) / TAU * 144.0).ceil() as usize).clamp(6, 300) };
        let g = |uv: Vec2| s.normal(uv.x, uv.y).dot(d);
        let at = |i: usize, j: usize| v2(u0 + (u1 - u0) * i as f64 / nu as f64, v0 + (v1 - v0) * j as f64 / nv as f64);
        // (A cylinder's is the same all along it.)
        let same = matches!(s, Surface::Cylinder { .. });
        let normals = self.normals[f].get_or_init(|| (0..=if same { 0 } else { nv }).flat_map(|j| (0..=nu).map(move |i| (i, j))).map(|(i, j)| { let q = at(i, j); s.normal(q.x, q.y) }).collect());
        let along: Vec<f64> = normals.iter().map(|n| n.dot(d)).collect();
        let vals = |i: usize, j: usize| along[if same { i } else { j * (nu + 1) + i }];
        if along.iter().all(|x| x.abs() < 1e-12) {
            return Vec::new();
        }
        let pos = |i: usize, j: usize| vals(i, j) > 0.0;
        let mut memo: HashMap<(usize, usize, u8), f64, Quick> = HashMap::default();
        let mut cross = |i: usize, j: usize, dir: u8| -> Vec2 {
            let a = at(i, j);
            let b = if dir == 0 { at(i + 1, j) } else { at(i, j + 1) };
            let k = *memo.entry((i, if same { 0 } else { j }, dir)).or_insert_with(|| {
                let sa = pos(i, j);
                let (mut lo, mut hi) = (0.0, 1.0);
                for _ in 0..40 {
                    let m = (lo + hi) / 2.0;
                    if (g(a + (b - a) * m) > 0.0) == sa {
                        lo = m;
                    } else {
                        hi = m;
                    }
                }
                (lo + hi) / 2.0
            });
            a + (b - a) * k
        };
        let mut segs: Vec<(Vec2, Vec2)> = Vec::new();
        for j in 0..nv {
            for i in 0..nu {
                let c = [pos(i, j), pos(i + 1, j), pos(i + 1, j + 1), pos(i, j + 1)];
                let ek = [(i, j, 0u8), (i + 1, j, 1u8), (i, j + 1, 0u8), (i, j, 1u8)];
                let has = [c[0] != c[1], c[1] != c[2], c[2] != c[3], c[3] != c[0]];
                let idx: Vec<usize> = (0..4).filter(|&k| has[k]).collect();
                let mut seg = |a: usize, b: usize| {
                    let (p, q) = (cross(ek[a].0, ek[a].1, ek[a].2), cross(ek[b].0, ek[b].1, ek[b].2));
                    segs.push((p, q));
                };
                match idx.len() {
                    2 => seg(idx[0], idx[1]),
                    4 => {
                        let centre = g((at(i, j) + at(i + 1, j + 1)) * 0.5) > 0.0;
                        if centre == c[0] {
                            seg(0, 1);
                            seg(2, 3);
                        } else {
                            seg(3, 0);
                            seg(1, 2);
                        }
                    }
                    _ => {}
                }
            }
        }
        // Keep what is on the face, cutting pieces that leave it where they leave.
        let mut out3: Vec<(Vec3, Vec3)> = Vec::new();
        for (a, b) in segs {
            let (ia, ib) = (self.uv_inside(f, a), self.uv_inside(f, b));
            let (a, b) = match (ia, ib) {
                (true, true) => (a, b),
                (false, false) => continue,
                _ => {
                    let (inn, out) = if ia { (a, b) } else { (b, a) };
                    let (mut lo, mut hi) = (0.0, 1.0);
                    for _ in 0..24 {
                        let m = (lo + hi) / 2.0;
                        if self.uv_inside(f, inn + (out - inn) * m) {
                            lo = m;
                        } else {
                            hi = m;
                        }
                    }
                    (inn, inn + (out - inn) * lo)
                }
            };
            let (pa, pb) = (s.eval(a.x, a.y), s.eval(b.x, b.y));
            if pa.distance(pb) > 1e-9 {
                out3.push((pa, pb));
            }
        }
        chain(out3)
    }
}

/// Join segments that share end points into polylines.
fn chain(segs: Vec<(Vec3, Vec3)>) -> Vec<Vec<Vec3>> {
    let key = |p: Vec3| ((p.x * 1e6).round() as i64, (p.y * 1e6).round() as i64, (p.z * 1e6).round() as i64);
    let mut at: HashMap<(i64, i64, i64), Vec<usize>> = HashMap::new();
    for (i, (a, b)) in segs.iter().enumerate() {
        at.entry(key(*a)).or_default().push(i);
        at.entry(key(*b)).or_default().push(i);
    }
    let mut used = vec![false; segs.len()];
    let mut out = Vec::new();
    for i in 0..segs.len() {
        if used[i] {
            continue;
        }
        used[i] = true;
        let mut pl = std::collections::VecDeque::from(vec![segs[i].0, segs[i].1]);
        for forward in [true, false] {
            loop {
                let end = if forward { *pl.back().unwrap() } else { *pl.front().unwrap() };
                let Some(&next) = at.get(&key(end)).and_then(|v| v.iter().find(|&&k| !used[k])) else { break };
                used[next] = true;
                let (a, b) = segs[next];
                let other = if key(a) == key(end) { b } else { a };
                if forward {
                    pl.push_back(other);
                } else {
                    pl.push_front(other);
                }
            }
        }
        out.push(pl.into_iter().collect());
    }
    out
}

/// The tessellated body seen along a view, binned on a grid in the view plane: is anything
/// in front of a point?
struct Occ {
    /// The nearest to the viewer first, by their nearest corners.
    tris: Vec<[Vec3; 3]>,
    /// How near each comes, and what it is within (x, then y): a little more, for rounding.
    within: Vec<(f64, [f64; 4])>,
    lo: Vec2,
    cell: f64,
    n: usize,
    /// Where each cell's triangles start in `of`, which has them in the order of `tris`.
    starts: Vec<u32>,
    of: Vec<u32>,
}

impl Occ {
    fn new(mesh: &Mesh, basis: (Vec3, Vec3, Vec3)) -> Occ {
        let (r, u, t) = basis;
        let pts: Vec<Vec3> = mesh.positions.iter().map(|p| v3(p.dot(r), p.dot(u), p.dot(t))).collect();
        let (mut lo, mut hi) = (v2(f64::INFINITY, f64::INFINITY), v2(f64::NEG_INFINITY, f64::NEG_INFINITY));
        for p in &pts {
            lo = v2(lo.x.min(p.x), lo.y.min(p.y));
            hi = v2(hi.x.max(p.x), hi.y.max(p.y));
        }
        // (Many to a cell are slow to look through, many cells slow to fill.)
        let n = ((1.2 * (mesh.triangles.len() as f64).sqrt()) as usize).clamp(24, 160);
        let cell = ((hi.x - lo.x).max(hi.y - lo.y) / n as f64).max(1e-6) * 1.0001;
        let mut tris: Vec<(f64, [Vec3; 3])> = mesh.triangles.iter().filter_map(|t| {
            let [a, b, c] = t.map(|i| pts[i as usize]);
            let area = (b.x - a.x) * (c.y - a.y) - (b.y - a.y) * (c.x - a.x);
            (area.abs() >= 1e-12).then(|| (a.z.max(b.z).max(c.z), [a, b, c]))
        }).collect();
        tris.sort_by(|a, b| b.0.total_cmp(&a.0));
        let more = |x: f64| 1e-9 * (1.0 + x.abs());
        let within = tris.iter().map(|(near, [a, b, c])| {
            let ends = |a: f64, b: f64, c: f64| { let (lo, hi) = (a.min(b).min(c), a.max(b).max(c)); (lo - more(lo), hi + more(hi)) };
            let (x, y) = (ends(a.x, b.x, c.x), ends(a.y, b.y, c.y));
            (near + more(*near), [x.0, x.1, y.0, y.1])
        }).collect();
        let mut occ = Occ { tris: tris.into_iter().map(|t| t.1).collect(), within, lo, cell, n, starts: vec![0; n * n + 1], of: Vec::new() };
        // Each in the cells it reaches, but not where one before it fills the cell and is in front of
        // all of it there: whatever it hides, that one does.
        let (mut at, mut filled) = (Vec::with_capacity(4 * occ.tris.len()), vec![f64::NEG_INFINITY; n * n]);
        let half = 0.5 * cell * (1.0 + 1e-6);
        for (k, [a, b, c]) in occ.tris.iter().enumerate() {
            let (i0, j0) = occ.cell_of(v2(a.x.min(b.x).min(c.x), a.y.min(b.y).min(c.y)));
            let (i1, j1) = occ.cell_of(v2(a.x.max(b.x).max(c.x), a.y.max(b.y).max(c.y)));
            let near = occ.within[k].0;
            let one = i0 == i1 && j0 == j1;
            let d = (b.x - a.x) * (c.y - a.y) - (b.y - a.y) * (c.x - a.x);
            // How much of each corner there is at a point (`w` of `hidden`), from the middle of the
            // first cell on, and the height there.
            let o = v2(lo.x + (i0 as f64 + 0.5) * cell, lo.y + (j0 as f64 + 0.5) * cell);
            let w = [(b, c), (c, a), (a, b)].map(|(p, q)| (((p.x - o.x) * (q.y - o.y) - (p.y - o.y) * (q.x - o.x)) / d, (p.y - q.y) / d, (q.x - p.x) / d));
            let z = (w[0].0 * a.z + w[1].0 * b.z + w[2].0 * c.z, w[0].1 * a.z + w[1].1 * b.z + w[2].1 * c.z, w[0].2 * a.z + w[1].2 * b.z + w[2].2 * c.z);
            // (A sliver's are less exact.)
            let far = [a, b, c].iter().map(|p| (p.x - o.x).abs().max((p.y - o.y).abs())).fold(cell * (i1 - i0).max(j1 - j0) as f64, f64::max);
            let off = 1e-6 + 1e-13 * far * far / d.abs();
            let r = |v: (f64, f64, f64)| half * (v.1.abs() + v.2.abs());
            let last = (i1 - i0) as f64;
            for j in j0..=j1 {
                let up = cell * (j - j0) as f64;
                // The cells of the row it reaches into, and those it fills.
                let (mut some, mut all) = ((0.0f64, last), (0.0f64, last));
                if !one {
                    for w in w {
                        let (m, g, r) = (w.0 + w.2 * up, cell * w.1, r(w));
                        for (to, least, slack) in [(&mut some, -off - r, -1e-6), (&mut all, off + r, 1e-6)] {
                            // m + g i >= least
                            let i = (least - m) / g;
                            if g > 0.0 {
                                to.0 = to.0.max(i + slack);
                            } else if g < 0.0 {
                                to.1 = to.1.min(i - slack);
                            } else if m < least {
                                to.1 = -1.0;
                            }
                        }
                    }
                }
                if some.0 > some.1 {
                    continue;
                }
                let (from, to) = (some.0.ceil() as usize, some.1.floor() as usize);
                for i in from..=to {
                    let (c, x) = (j * n + i0 + i, i as f64);
                    if near <= filled[c] {
                        continue;
                    }
                    if !one && x >= all.0 && x <= all.1 {
                        let low = z.0 + cell * z.1 * x + z.2 * up - r(z);
                        filled[c] = filled[c].max(low - 1e-6 * (1.0 + low.abs()));
                    }
                    at.push((c as u32, k as u32));
                    occ.starts[c + 1] += 1;
                }
            }
        }
        for c in 0..n * n {
            occ.starts[c + 1] += occ.starts[c];
        }
        occ.of = vec![0; at.len()];
        let mut next = occ.starts.clone();
        for (c, k) in at {
            occ.of[next[c as usize] as usize] = k;
            next[c as usize] += 1;
        }
        occ
    }
    fn cell_of(&self, p: Vec2) -> (usize, usize) {
        let f = |x: f64| ((x / self.cell).floor().max(0.0) as usize).min(self.n - 1);
        (f(p.x - self.lo.x), f(p.y - self.lo.y))
    }
    /// Is q hidden? A point exactly on the line where two faces in front of it meet (in
    /// the view) is inside neither triangle, so it is also hidden if the points just either
    /// side of it (across x or across y) both are.
    fn hidden_robust(&self, q: Vec3, eps: f64, jit: f64) -> bool {
        self.hidden(q, eps)
            || (self.hidden(q + v3(jit, 0.0, 0.0), eps) && self.hidden(q - v3(jit, 0.0, 0.0), eps))
            || (self.hidden(q + v3(0.0, jit, 0.0), eps) && self.hidden(q - v3(0.0, jit, 0.0), eps))
    }
    /// Is something more than `eps` in front of q (view coordinates, z towards the viewer)?
    fn hidden(&self, q: Vec3, eps: f64) -> bool {
        if q.x < self.lo.x || q.y < self.lo.y {
            return false;
        }
        let (i, j) = self.cell_of(v2(q.x, q.y));
        let c = j * self.n + i;
        for &k in &self.of[self.starts[c] as usize..self.starts[c + 1] as usize] {
            let (near, [x0, x1, y0, y1]) = self.within[k as usize];
            // No point of it, nor of any after it, is in front.
            if near <= q.z + eps {
                return false;
            }
            if q.x < x0 || q.x > x1 || q.y < y0 || q.y > y1 {
                continue;
            }
            let [a, b, c] = &self.tris[k as usize];
            let d = (b.x - a.x) * (c.y - a.y) - (b.y - a.y) * (c.x - a.x);
            let w0 = ((b.x - q.x) * (c.y - q.y) - (b.y - q.y) * (c.x - q.x)) / d;
            let w1 = ((c.x - q.x) * (a.y - q.y) - (c.y - q.y) * (a.x - q.x)) / d;
            let w2 = 1.0 - w0 - w1;
            if w0 > 1e-7 && w1 > 1e-7 && w2 > 1e-7 && w0 * a.z + w1 * b.z + w2 * c.z > q.z + eps {
                return true;
            }
        }
        false
    }
}

/// Split a polyline into runs of equal state (0: not drawn, 1: visible, 2: hidden); the
/// switch points are found by bisection between the samples.
fn split_runs(pts: &[Vec3], state: &dyn Fn(Vec3) -> u8) -> Vec<(u8, Vec<Vec3>)> {
    let n = pts.len().saturating_sub(1);
    if n == 0 {
        return Vec::new();
    }
    let mids: Vec<Vec3> = (0..n).map(|i| pts[i].lerp(pts[i + 1], 0.5)).collect();
    let st: Vec<u8> = mids.iter().map(|&m| state(m)).collect();
    let mut runs = Vec::new();
    let mut cur = vec![pts[0]];
    for i in 0..n {
        if i + 1 < n && st[i + 1] != st[i] {
            // The switch is on the path mids[i] -> pts[i+1] -> mids[i+1].
            let path = |s: f64| if s < 0.5 { mids[i].lerp(pts[i + 1], s * 2.0) } else { pts[i + 1].lerp(mids[i + 1], s * 2.0 - 1.0) };
            let (mut lo, mut hi) = (0.0, 1.0);
            for _ in 0..14 {
                let m = (lo + hi) / 2.0;
                if state(path(m)) == st[i] {
                    lo = m;
                } else {
                    hi = m;
                }
            }
            let s = (lo + hi) / 2.0;
            let b = path(s);
            if s >= 0.5 {
                cur.push(pts[i + 1]);
                cur.push(b);
                runs.push((st[i], std::mem::replace(&mut cur, vec![b])));
            } else {
                cur.push(b);
                runs.push((st[i], std::mem::replace(&mut cur, vec![b, pts[i + 1]])));
            }
        } else {
            cur.push(pts[i + 1]);
        }
    }
    runs.push((st[n - 1], cur));
    // A closed curve: join the last run to the first.
    if runs.len() > 1 && pts[0].distance(pts[n]) < 1e-9 && runs[0].0 == runs[runs.len() - 1].0 {
        let first = runs.remove(0);
        runs.last_mut().unwrap().1.extend(first.1.into_iter().skip(1));
    }
    runs
}

fn densify(pl: &[Vec3], step: f64) -> Vec<Vec3> {
    let mut out = vec![pl[0]];
    for w in pl.windows(2) {
        let k = ((w[0].distance(w[1]) / step).ceil() as usize).clamp(1, 1000);
        for j in 1..=k {
            out.push(w[0].lerp(w[1], j as f64 / k as f64));
        }
    }
    out
}

fn len2(pl: &[Vec2]) -> f64 {
    pl.windows(2).map(|w| w[0].distance(w[1])).sum()
}

/// Hashes places on a grid: a multiply for each number (nobody picks them to collide).
#[derive(Clone, Copy, Default)]
struct Quick;
struct Mixed(u64);
impl std::hash::BuildHasher for Quick {
    type Hasher = Mixed;
    fn build_hasher(&self) -> Mixed {
        Mixed(0)
    }
}
impl std::hash::Hasher for Mixed {
    fn write(&mut self, bytes: &[u8]) {
        bytes.iter().for_each(|b| self.write_u64(*b as u64));
    }
    fn write_u64(&mut self, x: u64) {
        let m = (self.0 ^ x) as u128 * 0x9e37_79b9_7f4a_7c15;
        self.0 = (m as u64 ^ (m >> 64) as u64).wrapping_add(0xa409_3822_299f_31d1);
    }
    fn write_i64(&mut self, x: i64) {
        self.write_u64(x as u64);
    }
    fn write_usize(&mut self, x: usize) {
        self.write_u64(x as u64);
    }
    fn write_u8(&mut self, x: u8) {
        self.write_u64(x as u64);
    }
    fn finish(&self) -> u64 {
        self.0
    }
}

/// Segments already drawn, on a grid, to drop lines drawn twice (a back edge behind a front
/// edge, a hole's rim on the outline).
struct Cover {
    cell: f64,
    tol: f64,
    map: HashMap<(i64, i64), Vec<(Vec2, Vec2)>, Quick>,
}

impl Cover {
    fn add(&mut self, pl: &[Vec2]) {
        for w in pl.windows(2) {
            let (a, b) = (w[0], w[1]);
            let c = |x: f64| (x / self.cell).floor() as i64;
            for i in c(a.x.min(b.x) - self.tol)..=c(a.x.max(b.x) + self.tol) {
                for j in c(a.y.min(b.y) - self.tol)..=c(a.y.max(b.y) + self.tol) {
                    self.map.entry((i, j)).or_default().push((a, b));
                }
            }
        }
    }
    fn covered(&self, p: Vec2) -> bool {
        let c = |x: f64| (x / self.cell).floor() as i64;
        self.map.get(&(c(p.x), c(p.y))).is_some_and(|v| v.iter().any(|&(a, b)| seg_dist(p, a, b) <= self.tol))
    }
    /// The parts of `pl` not drawn yet (added to the cover). A line that turns straight back on
    /// itself (a circle seen edge-on) is taken a stretch at a time, so it is drawn once.
    fn take(&mut self, pl: &[Vec2], step: f64) -> Vec<Vec<Vec2>> {
        let mut out = Vec::new();
        let (mut from, mut last) = (0, v2(0.0, 0.0));
        for i in 0..pl.len() - 1 {
            let d = pl[i + 1] - pl[i];
            let l = d.length();
            if l < 1e-9 {
                continue;
            }
            let d = d * (1.0 / l);
            if d.dot(last) < -1.0 + 1e-9 {
                out.extend(self.take_stretch(&pl[from..=i], step));
                from = i;
            }
            last = d;
        }
        out.extend(self.take_stretch(&pl[from..], step));
        out
    }
    fn take_stretch(&mut self, pl: &[Vec2], step: f64) -> Vec<Vec<Vec2>> {
        let mut pts = vec![pl[0]];
        for w in pl.windows(2) {
            let k = ((w[0].distance(w[1]) / step).ceil() as usize).clamp(1, 2000);
            for j in 1..=k {
                pts.push(w[0] + (w[1] - w[0]) * (j as f64 / k as f64));
            }
        }
        let mut out = Vec::new();
        let mut cur: Vec<Vec2> = Vec::new();
        for w in pts.windows(2) {
            let mid = (w[0] + w[1]) * 0.5;
            if self.covered(mid) && self.covered(w[0]) || self.covered(mid) && self.covered(w[1]) {
                if cur.len() > 1 {
                    out.push(std::mem::take(&mut cur));
                }
                cur.clear();
            } else {
                if cur.is_empty() {
                    cur.push(w[0]);
                }
                cur.push(w[1]);
            }
        }
        if cur.len() > 1 {
            out.push(cur);
        }
        out.retain(|r| len2(r) > 3.0 * self.tol);
        for r in &out {
            self.add(r);
        }
        out
    }
}

fn seg_dist(p: Vec2, a: Vec2, b: Vec2) -> f64 {
    let d = b - a;
    let l2 = d.dot(d);
    let t = if l2 > 0.0 { ((p - a).dot(d) / l2).clamp(0.0, 1.0) } else { 0.0 };
    p.distance(a + d * t)
}

/// Douglas–Peucker: drop points within `tol` of the line through their neighbours.
fn simplify(pl: &[Vec2], tol: f64) -> Vec<Vec2> {
    if pl.len() < 3 {
        return pl.to_vec();
    }
    let mut keep = vec![false; pl.len()];
    keep[0] = true;
    keep[pl.len() - 1] = true;
    let mut stack = vec![(0, pl.len() - 1)];
    while let Some((a, b)) = stack.pop() {
        let (mut best, mut bi) = (0.0, 0);
        for i in a + 1..b {
            let d = seg_dist(pl[i], pl[a], pl[b]);
            if d > best {
                best = d;
                bi = i;
            }
        }
        if best > tol {
            keep[bi] = true;
            stack.push((a, bi));
            stack.push((bi, b));
        }
    }
    pl.iter().zip(keep).filter(|(_, k)| *k).map(|(p, _)| *p).collect()
}

/// The part's lines in one view: visible, and (if asked) hidden. Orthographic views leave
/// out edges where faces meet smoothly except on the outline (as drawings do); the
/// isometric view draws them thin, or a filleted rim facing the viewer would vanish.
pub fn project(prep: &Prep, view: impl Into<View>, with_hidden: bool) -> Proj {
    let view = view.into();
    let with_tangent = view.kind == ViewKind::Iso;
    let basis = view.basis();
    let (r, u, t) = basis;
    let to3 = |p: Vec3| v3(p.dot(r), p.dot(u), p.dot(t));
    let occ = Occ::new(&prep.mesh, basis);
    let eps = 0.02 + 2e-4 * prep.diag;
    let step = prep.diag / 400.0;
    let jit = 2e-4 * prep.diag;
    let classify = |p: Vec3| if occ.hidden_robust(to3(p), eps, jit) { 2u8 } else { 1u8 };
    let edge = |e: usize| {
        let pts = prep.sample_edge(e, step);
        if !prep.smooth[e] {
            return split_runs(&pts, &classify);
        }
        // Smooth edges are drawn only where they are on the outline.
        let Some(&f) = prep.edge_faces[e].first() else { return Vec::new() };
        split_runs(&pts, &|p: Vec3| {
            if prep.normal_at(f, p).dot(t).abs() < 0.02 {
                classify(p)
            } else if with_tangent && classify(p) == 1 {
                3
            } else {
                0
            }
        })
    };
    let face = |f: usize| prep.silhouettes(f, t).iter().flat_map(|pl| split_runs(&densify(pl, step), &classify)).collect();
    let quiet = |i: usize| if i < prep.body.edges.len() { !prep.edge_faces[i].is_empty() && prep.edge_faces[i].iter().all(|&f| prep.quiet[f]) } else { prep.quiet[i - prep.body.edges.len()] };
    let edges = prep.body.edges.len();
    let all: Vec<usize> = (0..edges + prep.body.faces.len()).collect();
    let curves: Vec<(u8, Vec<Vec3>)> = map(&all, |&i| {
        let mut runs: Vec<(u8, Vec<Vec3>)> = if i < edges { edge(i) } else { face(i - edges) };
        runs.retain(|r| r.0 != 2 || !quiet(i));
        runs
    })
    .into_iter()
    .flatten()
    .collect();
    let to2 = |pl: &[Vec3]| pl.iter().map(|p| v2(p.dot(r), p.dot(u))).collect::<Vec<Vec2>>();
    let mut vis: Vec<Vec<Vec2>> = curves.iter().filter(|c| c.0 == 1).map(|c| to2(&c.1)).collect();
    let mut hid: Vec<Vec<Vec2>> = if with_hidden { curves.iter().filter(|c| c.0 == 2).map(|c| to2(&c.1)).collect() } else { Vec::new() };
    vis.sort_by(|a, b| len2(b).total_cmp(&len2(a)));
    hid.sort_by(|a, b| len2(b).total_cmp(&len2(a)));
    let tol = 1e-4 * prep.diag + 1e-4;
    let mut cover = Cover { cell: prep.diag / 64.0, tol, map: HashMap::default() };
    let simp = (1e-4 * prep.diag).min(0.005);
    let visible: Vec<Vec<Vec2>> = vis.iter().flat_map(|pl| cover.take(pl, step)).map(|pl| simplify(&pl, simp)).collect();
    let hidden: Vec<Vec<Vec2>> = hid.iter().flat_map(|pl| cover.take(pl, step)).map(|pl| simplify(&pl, simp)).collect();
    let mut tan: Vec<Vec<Vec2>> = curves.iter().filter(|c| c.0 == 3).map(|c| to2(&c.1)).collect();
    tan.sort_by(|a, b| len2(b).total_cmp(&len2(a)));
    let tangent: Vec<Vec<Vec2>> = tan.iter().flat_map(|pl| cover.take(pl, step)).map(|pl| simplify(&pl, simp)).collect();
    Proj { visible, hidden, tangent }
}

// ---------------------------------------------------------------- holes and round features

/// Faces on one cylinder/cone axis that touch along it: a hole (bore, countersink,
/// counterbore) or a boss, shaft or turned diameter.
#[derive(Clone, Debug)]
pub struct Round {
    /// The axis: a point on it and its direction (sign fixed so the first non-zero component
    /// is positive); `h0..h1` is the extent along it.
    pub o: Vec3,
    pub dir: Vec3,
    pub h0: f64,
    pub h1: f64,
    pub r_max: f64,
    pub concave: bool,
    /// Fraction of the way round the faces go.
    pub coverage: f64,
    /// Bore diameter (holes: the smallest cylinder; bosses: the largest).
    pub dia: Option<f64>,
    /// Countersink: diameter at the face and included angle (degrees).
    pub csk: Option<(f64, f64)>,
    /// Its faces (at both ends of the hole: one for each).
    csk_faces: Vec<usize>,
    csk_ends: usize,
    /// Counterbore: diameter and depth, from the same end as the hole's own.
    pub cbore: Option<(f64, f64)>,
    /// Is the hole open at its h0 end, at its h1 end?
    pub open: (bool, bool),
    /// From the features that made it: "M3 CLEARANCE", "FLAT 4.7".
    pub notes: Vec<String>,
    /// The threads in it, each with the diameter drilled for it: (19.1, "G1/2").
    pub threads: Vec<(f64, String)>,
    /// Its cylinders, one per radius and stretch: radius, h0, h1, fraction of the way round.
    pub cyls: Vec<(f64, f64, f64, f64)>,
    /// Heights where its faces start and end (the steps of a turned part).
    pub breaks: Vec<f64>,
    /// Its faces, by their places in the body; and those of each of `cyls`.
    faces: Vec<usize>,
    cyl_faces: Vec<Vec<usize>>,
    cbore_h: (f64, f64),
}

impl Round {
    pub fn is_hole(&self) -> bool {
        self.concave && self.dia.is_some() && self.coverage >= 0.55 && (self.open.0 || self.open.1)
    }
    pub fn through(&self) -> bool {
        self.open.0 && self.open.1
    }
    fn centre(&self) -> Vec3 {
        self.o + self.dir * ((self.h0 + self.h1) / 2.0)
    }
    /// Diameters that go all the way round (a turned part's steps): diameter, h0, h1.
    pub fn steps(&self) -> Vec<(f64, f64, f64)> {
        self.cyls.iter().filter(|c| c.3 >= 0.55).map(|c| (2.0 * c.0, c.1, c.2)).collect()
    }
    /// The faces of the step between these heights.
    fn step_faces(&self, (dia, h0, h1): (f64, f64, f64)) -> &[usize] {
        let i = self.cyls.iter().position(|c| 2.0 * c.0 == dia && c.1 == h0 && c.2 == h1);
        i.map_or(&[], |i| &self.cyl_faces[i])
    }
    /// A turned shape: more than one diameter on one axis, outside.
    pub fn turned(&self) -> bool {
        let mut d: Vec<f64> = self.steps().iter().map(|s| s.0).collect();
        d.sort_by(|a, b| a.total_cmp(b));
        d.dedup_by(|a, b| (*a - *b).abs() < 1e-3);
        !self.concave && d.len() >= 2
    }
    /// The callout text, without the count.
    pub fn callout(&self) -> Vec<String> {
        self.callout_with(&|_| String::new())
    }
    /// The same, with what `limits` puts after each diameter.
    fn callout_with(&self, limits: &dyn Fn(f64) -> String) -> Vec<String> {
        let mut lines = Vec::new();
        let d = self.dia.unwrap_or(2.0 * self.r_max);
        if !self.concave {
            lines.push(format!("Ø{}", sized(d, &limits(d))));
            return lines;
        }
        let size = if self.through() { format!("Ø{} THRU", sized(d, &limits(d))) } else { format!("Ø{} x {} DEEP", sized(d, &limits(d)), num(self.h1 - self.h0)) };
        // A thread by its own name, and what is drilled for it.
        let thread = |d: f64| self.threads.iter().find(|t| (t.0 - d).abs() < 0.02).map(|t| t.1.clone());
        match thread(d) {
            Some(t) => lines.extend([t, format!("DRILL {size}")]),
            None => lines.push(size),
        }
        if let Some((cd, a)) = self.csk {
            lines.push(format!("CSK Ø{} x {}°{}", num(cd), plain(a.round()), if self.csk_ends > 1 { " BOTH ENDS" } else { "" }));
        }
        if let Some((cd, depth)) = self.cbore {
            // (The wider part of a stepped bore can be the threaded one.)
            let t = if (cd - d).abs() < 0.02 { None } else { thread(cd) };
            let what = if t.is_some() { "DRILL" } else { "CBORE" };
            lines.extend(t);
            lines.push(format!("{what} Ø{} x {} DEEP", sized(cd, &limits(cd)), num(depth)));
        }
        lines.extend(self.notes.iter().cloned());
        lines
    }
}

fn canonical(d: Vec3) -> Vec3 {
    let d = d.normalized();
    let first = if d.x.abs() > 1e-9 { d.x } else if d.y.abs() > 1e-9 { d.y } else { d.z };
    if first < 0.0 { -d } else { d }
}

struct FaceRec {
    f: usize,
    hlo: f64,
    hhi: f64,
    rlo: f64,
    rhi: f64,
    cone: bool,
    bits: u128,
}

/// Find holes and round features from the faces.
pub fn rounds(prep: &Prep, part: Option<&PartModel>) -> Vec<Round> {
    let b = prep.body;
    let mut groups: Vec<(Vec3, Vec3, bool, Vec<FaceRec>)> = Vec::new();
    for f in 0..b.faces.len() {
        let Some(rp) = ploceus_kernel::round_place(b, &[FaceId(f as u32)]) else { continue };
        let fr = rp.axis;
        let dir = canonical(fr.z);
        let sign = fr.z.dot(dir);
        let base = fr.origin.dot(dir);
        let o = fr.origin - dir * base;
        let (mut hlo, mut hhi, mut rlo, mut rhi) = (base + sign * rp.h0, base + sign * rp.h1, rp.radius_at(rp.h0), rp.radius_at(rp.h1));
        if hlo > hhi {
            std::mem::swap(&mut hlo, &mut hhi);
            std::mem::swap(&mut rlo, &mut rhi);
        }
        let refx = dir.any_perpendicular().normalized();
        let refy = dir.cross(refx);
        // (At more than one height: a bore another one crosses is still a bore all round.)
        let mut bits = 0u128;
        for at in [0.5, 0.1, 0.9] {
            let hm = rp.h0 + (rp.h1 - rp.h0) * at;
            let (c, rm) = (fr.origin + fr.z * hm, rp.radius_at(hm));
            for k in (0..72).filter(|k| bits & (1 << k) == 0).collect::<Vec<_>>() {
                let a = (k as f64 + 0.5) * TAU / 72.0;
                let p = c + (refx * a.dcos() + refy * a.dsin()) * rm;
                if prep.on_face(f, p, 1e-5 + 1e-6 * rm) {
                    bits |= 1 << k;
                }
            }
        }
        let rec = FaceRec { f, hlo, hhi, rlo, rhi, cone: rp.slope.abs() > 1e-9, bits };
        match groups.iter_mut().find(|g| g.0.dot(dir) > 1.0 - 1e-9 && g.1.distance(o) < 1e-4 && g.2 == rp.convex) {
            Some(g) => g.3.push(rec),
            None => groups.push((dir, o, rp.convex, vec![rec])),
        }
    }
    let mut out = Vec::new();
    for (dir, o, convex, mut recs) in groups {
        recs.sort_by(|a, b| a.hlo.total_cmp(&b.hlo));
        let mut clusters: Vec<Vec<FaceRec>> = Vec::new();
        for r in recs {
            match clusters.last_mut() {
                Some(c) if r.hlo <= c.iter().map(|x| x.hhi).fold(f64::NEG_INFINITY, f64::max) + 1e-4 => c.push(r),
                _ => clusters.push(vec![r]),
            }
        }
        for c in clusters {
            let h0 = c.iter().map(|r| r.hlo).fold(f64::INFINITY, f64::min);
            let h1 = c.iter().map(|r| r.hhi).fold(f64::NEG_INFINITY, f64::max);
            // One entry per radius and stretch: how far round each goes, on its own.
            let mut cyls: Vec<(f64, f64, f64, u128)> = Vec::new();
            for r in c.iter().filter(|r| !r.cone) {
                match cyls.iter_mut().find(|x| (x.0 - r.rlo).abs() < 1e-4 && r.hlo <= x.2 + 1e-4 && r.hhi >= x.1 - 1e-4) {
                    Some(x) => {
                        x.1 = x.1.min(r.hlo);
                        x.2 = x.2.max(r.hhi);
                        x.3 |= r.bits;
                    }
                    None => cyls.push((r.rlo, r.hlo, r.hhi, r.bits)),
                }
            }
            let cov = |bits: u128| bits.count_ones() as f64 / 72.0;
            let cones: Vec<(f64, f64)> = c.iter().filter(|r| r.cone).map(|r| (r.rlo.max(r.rhi), cov(r.bits))).collect();
            let coverage = cyls.iter().map(|x| cov(x.3)).chain(cones.iter().map(|x| x.1)).fold(0.0, f64::max);
            let r_max = cyls.iter().map(|x| (x.0, cov(x.3))).chain(cones.iter().copied()).filter(|x| x.1 >= 0.45).map(|x| x.0).fold(0.0, f64::max);
            let r_max = if r_max > 0.0 { r_max } else { c.iter().map(|r| r.rlo.max(r.rhi)).fold(0.0, f64::max) };
            let mut breaks: Vec<f64> = c.iter().flat_map(|r| [r.hlo, r.hhi]).collect();
            breaks.sort_by(|a, b| a.total_cmp(b));
            breaks.dedup_by(|a, b| (*a - *b).abs() < 1e-3);
            let mut round = Round {
                o,
                dir,
                h0,
                h1,
                r_max,
                concave: !convex,
                coverage,
                dia: None,
                csk: None,
                csk_faces: Vec::new(),
                csk_ends: 0,
                cbore: None,
                open: (false, false),
                notes: Vec::new(),
                threads: Vec::new(),
                cyls: cyls.iter().map(|x| (x.0, x.1, x.2, cov(x.3))).collect(),
                breaks,
                faces: c.iter().map(|r| r.f).collect(),
                cyl_faces: cyls.iter().map(|x| c.iter().filter(|r| !r.cone && (r.rlo - x.0).abs() < 1e-4 && r.hlo >= x.1 - 1e-4 && r.hhi <= x.2 + 1e-4).map(|r| r.f).collect()).collect(),
                cbore_h: (0.0, 0.0),
            };
            let full: Vec<&(f64, f64, f64, u128)> = cyls.iter().filter(|x| cov(x.3) >= 0.55).collect();
            if convex {
                if let Some(x) = full.iter().max_by(|a, b| a.0.total_cmp(&b.0)) {
                    round.dia = Some(2.0 * x.0);
                    round.coverage = cov(x.3);
                }
            } else if let Some(bore) = full.iter().min_by(|a, b| a.0.total_cmp(&b.0)) {
                let rb = bore.0;
                round.dia = Some(2.0 * rb);
                round.coverage = cov(bore.3);
                let mut csk_at = Vec::new();
                for r in c.iter().filter(|r| r.cone) {
                    let (small, big) = (r.rlo.min(r.rhi), r.rlo.max(r.rhi));
                    // A screw head's seat: wider than the bore, but not a funnel.
                    if (small - rb).abs() < 0.02 && big > rb + 0.05 && big < 2.6 * rb {
                        let angle = 2.0 * ((big - small) / (r.hhi - r.hlo)).datan().to_degrees();
                        // (Another at the far end is told with this one when they are the same.)
                        let same = round.csk.is_none_or(|(d, a)| (d - 2.0 * big).abs() < 1e-3 && (a - angle).abs() < 0.01);
                        if same {
                            round.csk = Some((2.0 * big, angle));
                            round.csk_faces.push(r.f);
                            let at = if r.rlo < r.rhi { r.hhi } else { r.hlo };
                            if !csk_at.iter().any(|x: &f64| (x - at).abs() < 1e-3) {
                                csk_at.push(at);
                            }
                            round.csk_ends = csk_at.len();
                        }
                    }
                }
                if let Some(cb) = cyls.iter().filter(|x| x.0 > rb + 0.05 && x.0 < 2.6 * rb && cov(x.3) >= 0.45).max_by(|a, b| a.0.total_cmp(&b.0)) {
                    // (From the mouth, as the bore's own depth: past a chamfer or a taper there.)
                    round.cbore = Some((2.0 * cb.0, if cb.1 + cb.2 > bore.1 + bore.2 { h1 - cb.1 } else { cb.2 - h0 }));
                    round.cbore_h = (cb.1, cb.2);
                }
                // Open or closed at each end: look along the axis from the middle of the bore.
                let hm = (bore.1 + bore.2) / 2.0;
                let p = o + dir * hm;
                let up = ploceus_kernel::ray_hits(b, p, dir);
                let down = ploceus_kernel::ray_hits(b, p, -dir);
                round.open = (down.first().is_none_or(|h| h.0 > hm - h0 + 1e-3), up.first().is_none_or(|h| h.0 > h1 - hm + 1e-3));
                // Notes from the feature that cut it.
                if let Some(part) = part {
                    let mut feats: Vec<&str> = c.iter().map(|r| b.faces[r.f].tag.feature.as_str()).collect();
                    feats.dedup();
                    for fname in feats {
                        let Some(fr) = part.features.iter().find(|x| x.name == fname) else { continue };
                        round.notes.extend(feature_notes(&fr.summary));
                        round.threads.extend(thread_of(&fr.summary).filter(|t| !round.threads.contains(t)));
                    }
                    round.notes.dedup();
                }
            }
            out.push(round);
        }
    }
    // A wider bore with a post standing in it is a ring groove, not a counterbore.
    for i in 0..out.len() {
        let Some((cd, _)) = out[i].cbore else { continue };
        let rb = out[i].dia.unwrap_or(0.0) / 2.0;
        let (a, z) = out[i].cbore_h;
        let post = out.iter().any(|q| {
            !q.concave && q.dir.dot(out[i].dir) > 1.0 - 1e-9 && q.o.distance(out[i].o) < 1e-4 && q.cyls.iter().any(|c| c.0 > rb && c.0 < cd / 2.0 && c.1 < z - 1e-4 && c.2 > a + 1e-4)
        });
        if post {
            out[i].cbore = None;
        }
    }
    out
}

/// The thread a feature cuts, and the diameter drilled for it: "hole d5 (M6 tap) on …" -> 5,
/// "M6 TAP"; "hole d19.1 (Pipe thread, BSP G1/2x16) on …" -> 19.1, "G1/2 BSP THREAD".
fn thread_of(summary: &str) -> Option<(f64, String)> {
    let rest = summary.strip_prefix("hole d")?;
    let (d, rest) = rest.split_once(" (")?;
    let d = d.split(' ').next()?.parse().ok()?;
    let inner = rest.split(')').next()?;
    if let Some(size) = inner.strip_prefix("Pipe thread, BSP ") {
        return Some((d, format!("{} BSP THREAD", size.split('x').next()?)));
    }
    let size = inner.strip_suffix(" tap").or_else(|| inner.strip_suffix(" tap, printed"))?;
    Some((d, format!("{size} TAP")))
}

/// "hole d3.4 (M3 clearance) on posts.top x4" -> ["(M3 CLEARANCE)"]; "hole d6.2 flat 4.7 (…)" -> ["FLAT 4.7"].
fn feature_notes(summary: &str) -> Vec<String> {
    let mut out = Vec::new();
    if !summary.starts_with("hole") {
        return out;
    }
    if let Some(i) = summary.find(" flat ") {
        let n: String = summary[i + 6..].chars().take_while(|c| c.is_ascii_digit() || *c == '.').collect();
        if !n.is_empty() {
            out.push(format!("FLAT {n} ACROSS"));
        }
    }
    if thread_of(summary).is_none()
        && let Some(i) = summary.find("(M")
        && let Some(j) = summary[i..].find(')')
    {
        let inner = &summary[i + 1..i + j];
        let inner = inner.split(", d").next().unwrap_or(inner);
        let inner = match inner.find(" d") {
            Some(k) if inner[k + 2..].starts_with(|c: char| c.is_ascii_digit()) => &inner[..k],
            _ => inner,
        };
        out.push(format!("({})", inner.to_uppercase()));
    }
    out
}

// ---------------------------------------------------------------- the sheet

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pen {
    Visible,
    Hidden,
    Centre,
    Thin,
    Frame,
    Iso,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Anchor {
    Start,
    Middle,
    End,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextKind {
    /// A dimension value (overall size or hole position).
    Dim,
    /// A hole or diameter callout.
    Callout,
    /// Title block, labels, notes.
    Label,
}

#[derive(Clone, Debug)]
pub enum Item {
    Line { pts: Vec<(f64, f64)>, pen: Pen },
    Arrow { tip: (f64, f64), dir: (f64, f64) },
    /// A black triangle.
    Fill { pts: [(f64, f64); 3] },
    Text { x: f64, y: f64, s: String, size: f64, anchor: Anchor, vertical: bool, bold: bool, kind: TextKind },
}

/// A drawing sheet in paper millimetres, y down.
pub struct Doc {
    pub w: f64,
    pub h: f64,
    pub items: Vec<Item>,
    /// "2:1" etc.
    pub scale: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sheet {
    A4,
    A3,
}

impl Sheet {
    fn size(self) -> (f64, f64) {
        match self {
            Sheet::A4 => (297.0, 210.0),
            Sheet::A3 => (420.0, 297.0),
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            Sheet::A4 => "A4",
            Sheet::A3 => "A3",
        }
    }
}

pub struct Options {
    pub sheet: Sheet,
    pub date: String,
    /// Page number and count, for "SHEET 1 / 2".
    pub page: (usize, usize),
    /// Given when one drawing stands for all the parts that are the same.
    pub copies: Option<Copies>,
}

/// How many to make of what is drawn, and what they are called together.
#[derive(Clone, Debug)]
pub struct Copies {
    pub name: String,
    pub count: usize,
}

#[derive(Clone, Copy, Debug)]
struct Rect {
    x0: f64,
    y0: f64,
    x1: f64,
    y1: f64,
}

impl Rect {
    fn hits(&self, o: &Rect) -> bool {
        self.x0 < o.x1 && o.x0 < self.x1 && self.y0 < o.y1 && o.y0 < self.y1
    }
    fn grow(&self, m: f64) -> Rect {
        Rect { x0: self.x0 - m, y0: self.y0 - m, x1: self.x1 + m, y1: self.y1 + m }
    }
}

const DIM: f64 = 3.0; // dimension text height, mm

/// How wide a line of text is.
fn text_w(s: &str, size: f64) -> f64 {
    static FONT: std::sync::OnceLock<ploceus_kernel::font::Font> = std::sync::OnceLock::new();
    let f = FONT.get_or_init(|| ploceus_kernel::font::Font::parse(FIGTREE_REGULAR).expect("Figtree regular"));
    ploceus_kernel::font::layout(f, s).1 / f.units_per_em() * size
}

struct Builder {
    items: Vec<Item>,
    /// Text and dimension lines already placed (callouts keep clear of them).
    taken: Vec<Rect>,
    /// Where the views and their ordinate bands are (callout text keeps clear; leaders may cross).
    /// The view it is about.
    views: Vec<Rect>,
}

impl Builder {
    fn line(&mut self, pts: Vec<(f64, f64)>, pen: Pen) {
        if pts.len() > 1 {
            self.items.push(Item::Line { pts, pen });
        }
    }
    fn arrow(&mut self, tip: (f64, f64), dir: (f64, f64)) {
        self.items.push(Item::Arrow { tip, dir });
    }
    fn text_rect(x: f64, y: f64, s: &str, size: f64, anchor: Anchor, vertical: bool) -> Rect {
        let w = text_w(s, size);
        let a = match anchor {
            Anchor::Start => 0.0,
            Anchor::Middle => 0.5,
            Anchor::End => 1.0,
        };
        if vertical {
            // Rotated -90: runs up the page from y, glyphs to the left of x.
            Rect { x0: x - size * 0.8, y0: y - w * (1.0 - a), x1: x + size * 0.2, y1: y + w * a }
        } else {
            Rect { x0: x - w * a, y0: y - size * 0.8, x1: x + w * (1.0 - a), y1: y + size * 0.2 }
        }
    }
    #[allow(clippy::too_many_arguments)]
    fn text(&mut self, x: f64, y: f64, s: &str, size: f64, anchor: Anchor, vertical: bool, kind: TextKind) {
        let r = Builder::text_rect(x, y, s, size, anchor, vertical);
        self.taken.push(r);
        self.items.push(Item::Text { x, y, s: s.to_string(), size, anchor, vertical, bold: false, kind });
    }
    fn label(&mut self, x: f64, y: f64, s: &str, size: f64, anchor: Anchor, bold: bool) {
        self.items.push(Item::Text { x, y, s: s.to_string(), size, anchor, vertical: false, bold, kind: TextKind::Label });
    }

    /// Horizontal dimension between xa and xb (paper), measured at y_from, drawn at y_dim.
    /// With `y_from == y_dim` the dimension is drawn across the part, without extension lines.
    fn hdim(&mut self, xa: f64, xb: f64, y_from: f64, y_dim: f64, label: &str) {
        self.hdim_from(xa, xb, [y_from; 2], y_dim, label);
    }
    /// The same, each end measured from its own height.
    fn hdim_from(&mut self, xa: f64, xb: f64, from: [f64; 2], y_dim: f64, label: &str) {
        for (x, y_from) in [(xa, from[0]), (xb, from[1])] {
            let sg = (y_dim - y_from).signum();
            if y_from != y_dim {
                self.line(vec![(x, y_from + sg * 1.0), (x, y_dim + sg * 1.5)], Pen::Thin);
            }
        }
        let tw = text_w(label, DIM);
        if xb - xa > 7.0 {
            self.line(vec![(xa, y_dim), (xb, y_dim)], Pen::Thin);
            self.arrow((xa, y_dim), (-1.0, 0.0));
            self.arrow((xb, y_dim), (1.0, 0.0));
        } else {
            self.line(vec![(xa - 5.0, y_dim), (xb + 5.0, y_dim)], Pen::Thin);
            self.arrow((xa, y_dim), (1.0, 0.0));
            self.arrow((xb, y_dim), (-1.0, 0.0));
        }
        let out = tw + 2.0 >= xb - xa;
        if out && xb - xa > 7.0 {
            self.line(vec![(xb, y_dim), (xb + 5.0, y_dim)], Pen::Thin);
        }
        if !out {
            self.text((xa + xb) / 2.0, y_dim - 0.8, label, DIM, Anchor::Middle, false, TextKind::Dim);
        } else {
            self.text(xb + 5.8, y_dim + DIM * 0.35, label, DIM, Anchor::Start, false, TextKind::Dim);
        }
        self.taken.push(Rect { x0: xa.min(xb) - 1.0, y0: y_dim - 0.6, x1: xa.max(xb) + 1.0, y1: y_dim + 0.6 });
    }

    /// Vertical dimension between ya and yb (paper, ya < yb), measured at x_from, drawn at x_dim.
    fn vdim(&mut self, ya: f64, yb: f64, x_from: f64, x_dim: f64, label: &str) {
        self.vdim_from(ya, yb, [x_from; 2], x_dim, label, false);
    }
    /// The same, each end measured from its own place across; `low` puts words with no room
    /// between the arrows below them.
    fn vdim_from(&mut self, ya: f64, yb: f64, from: [f64; 2], x_dim: f64, label: &str, low: bool) {
        for (y, x_from) in [(ya, from[0]), (yb, from[1])] {
            let sg = (x_dim - x_from).signum();
            if x_from != x_dim {
                self.line(vec![(x_from + sg * 1.0, y), (x_dim + sg * 1.5, y)], Pen::Thin);
            }
        }
        let tw = text_w(label, DIM);
        if yb - ya > 7.0 {
            self.line(vec![(x_dim, ya), (x_dim, yb)], Pen::Thin);
            self.arrow((x_dim, ya), (0.0, -1.0));
            self.arrow((x_dim, yb), (0.0, 1.0));
        } else {
            self.line(vec![(x_dim, ya - 5.0), (x_dim, yb + 5.0)], Pen::Thin);
            self.arrow((x_dim, ya), (0.0, 1.0));
            self.arrow((x_dim, yb), (0.0, -1.0));
        }
        let out = tw + 2.0 >= yb - ya;
        if out {
            // On past the end, beside the text.
            let (a, z) = if low { (yb, yb + 5.8 + 0.75 * tw) } else { (ya, ya - 5.8 - 0.75 * tw) };
            self.line(vec![(x_dim, a), (x_dim, z)], Pen::Thin);
        }
        if !out {
            self.text(x_dim - 0.8, (ya + yb) / 2.0, label, DIM, Anchor::Middle, true, TextKind::Dim);
        } else if low {
            self.text(x_dim - 0.8, yb + 5.8, label, DIM, Anchor::End, true, TextKind::Dim);
        } else {
            self.text(x_dim - 0.8, ya - 5.8, label, DIM, Anchor::Start, true, TextKind::Dim);
        }
        self.taken.push(Rect { x0: x_dim - 0.6, y0: ya - 1.0, x1: x_dim + 0.6, y1: yb + 1.0 });
    }
}

/// Spread labels wanted at `want` (sorted) so they are at least `gap` apart, moving each as
/// little as possible.
fn spread(want: &[f64], gap: f64) -> Vec<f64> {
    // Blocks of labels that touch: (first index, count, position of the first).
    let mut blocks: Vec<(usize, usize, f64)> = Vec::new();
    for (i, &w) in want.iter().enumerate() {
        blocks.push((i, 1, w));
        while blocks.len() > 1 {
            let (b, a) = (blocks[blocks.len() - 1], blocks[blocks.len() - 2]);
            if a.2 + a.1 as f64 * gap <= b.2 {
                break;
            }
            blocks.pop();
            blocks.pop();
            let (first, count) = (a.0, a.1 + b.1);
            let mean = (first..first + count).map(|k| want[k] - (k - first) as f64 * gap).sum::<f64>() / count as f64;
            blocks.push((first, count, mean));
        }
    }
    let mut out = vec![0.0; want.len()];
    for (first, count, p) in blocks {
        for k in 0..count {
            out[first + k] = p + k as f64 * gap;
        }
    }
    out
}

const SCALES: [(f64, &str); 13] = [
    (10.0, "10:1"),
    (5.0, "5:1"),
    (2.0, "2:1"),
    (1.0, "1:1"),
    (0.5, "1:2"),
    (0.2, "1:5"),
    (0.1, "1:10"),
    (0.05, "1:20"),
    (0.02, "1:50"),
    (0.01, "1:100"),
    (0.005, "1:200"),
    (0.002, "1:500"),
    (0.001, "1:1000"),
];

fn pick_scale(max: f64) -> (f64, &'static str) {
    SCALES.iter().copied().find(|s| s.0 <= max + 1e-9).unwrap_or(SCALES[SCALES.len() - 1])
}

/// A length as a drawing writes it: millimetres to a hundredth, or inches to a thousandth (a
/// whole number of 64ths, as plate and drills come, to a ten-thousandth).
pub fn num(x: f64) -> String {
    if !ploceus_eval::precision::inches() {
        return plain(x);
    }
    let x = x / 25.4;
    let parts = x * 64.0;
    let s = if (parts - parts.round()).abs() < 1e-3 { format!("{x:.4}") } else { format!("{x:.3}") };
    let s = s.trim_end_matches('0').trim_end_matches('.').to_string();
    if s == "-0" { "0".into() } else { s }
}

/// A length with what its limits say after it: to as many places as they have (`7.985 ±0.00125`).
pub(crate) fn sized(x: f64, limits: &str) -> String {
    let finest = limits.split('.').skip(1).map(|p| p.chars().take_while(char::is_ascii_digit).count()).max().unwrap_or(0);
    let least = if ploceus_eval::precision::inches() { 3 } else { 2 };
    if finest <= least {
        return format!("{}{limits}", num(x));
    }
    let x = if ploceus_eval::precision::inches() { x / 25.4 } else { x };
    let s = format!("{x:.finest$}");
    format!("{}{limits}", s.trim_end_matches('0').trim_end_matches('.'))
}

/// A number that is no length (an angle), or one always in millimetres (a gear's module).
pub fn plain(x: f64) -> String {
    let r = (x * 100.0).round() / 100.0;
    let s = format!("{r:.2}");
    let s = s.trim_end_matches('0').trim_end_matches('.').to_string();
    if s == "-0" { "0".into() } else { s }
}

pub fn mass_text(g: f64) -> String {
    if ploceus_eval::precision::inches() {
        format!("{:.3} lb", g / 453.59237)
    } else if g >= 1000.0 {
        format!("{:.3} kg", g / 1000.0)
    } else if g >= 100.0 {
        format!("{:.0} g", g)
    } else if g >= 10.0 {
        format!("{:.1} g", g)
    } else {
        format!("{:.2} g", g)
    }
}

/// One ortho view placed on the sheet.
struct Placed<'a> {
    view: View,
    proj: &'a Proj,
    /// Model extents in the view's own 2D coordinates.
    h0: f64,
    h1: f64,
    v0: f64,
    v1: f64,
    /// Paper position of (h0, v1): the view's top-left corner.
    x0: f64,
    y0: f64,
    s: f64,
}

impl Placed<'_> {
    fn p(&self, h: f64, v: f64) -> (f64, f64) {
        (self.x0 + self.s * (h - self.h0), self.y0 + self.s * (self.v1 - v))
    }
    fn rect(&self) -> Rect {
        Rect { x0: self.x0, y0: self.y0, x1: self.x0 + self.s * (self.h1 - self.h0), y1: self.y0 + self.s * (self.v1 - self.v0) }
    }
}

fn centre_lines(b: &mut Builder, p: &Placed, rounds: &[Round]) {
    let (r, u, t) = p.view.basis();
    let ext = 2.5;
    let mut marks: Vec<((f64, f64), f64)> = Vec::new();
    let mut axes: Vec<((f64, f64), (f64, f64))> = Vec::new();
    for rd in rounds {
        let c = rd.centre();
        if rd.dir.dot(t).abs() > 1.0 - 1e-6 {
            if rd.coverage < 0.45 {
                continue;
            }
            let pc = p.p(c.dot(r), c.dot(u));
            let rp = rd.r_max * p.s;
            match marks.iter_mut().find(|m| (m.0.0 - pc.0).dhypot(m.0.1 - pc.1) < 1e-3) {
                Some(m) => m.1 = m.1.max(rp),
                None => marks.push((pc, rp)),
            }
        } else if rd.dir.dot(t).abs() < 1e-6 && rd.coverage >= 0.6 {
            let a = rd.o + rd.dir * rd.h0;
            let z = rd.o + rd.dir * rd.h1;
            let (pa, pz) = (p.p(a.dot(r), a.dot(u)), p.p(z.dot(r), z.dot(u)));
            let len = (pz.0 - pa.0).dhypot(pz.1 - pa.1);
            if len < 1e-6 {
                continue;
            }
            let dd = ((pz.0 - pa.0) / len, (pz.1 - pa.1) / len);
            axes.push(((pa.0 - dd.0 * ext, pa.1 - dd.1 * ext), (pz.0 + dd.0 * ext, pz.1 + dd.1 * ext)));
        }
    }
    for (c, rp) in marks {
        let l = rp + ext;
        b.line(vec![(c.0 - l, c.1), (c.0 + l, c.1)], Pen::Centre);
        b.line(vec![(c.0, c.1 - l), (c.0, c.1 + l)], Pen::Centre);
    }
    // Coaxial pieces: one line over their union.
    let mut merged: Vec<((f64, f64), (f64, f64))> = Vec::new();
    for (a, z) in axes {
        let found = merged.iter_mut().find(|m| {
            let d = ((m.1.0 - m.0.0), (m.1.1 - m.0.1));
            let l = d.0.dhypot(d.1);
            let cross = |q: (f64, f64)| ((q.0 - m.0.0) * d.1 - (q.1 - m.0.1) * d.0).abs() / l;
            cross(a) < 1e-3 && cross(z) < 1e-3
        });
        match found {
            Some(m) => {
                let d = (m.1.0 - m.0.0, m.1.1 - m.0.1);
                let pr = |q: (f64, f64)| (q.0 - m.0.0) * d.0 + (q.1 - m.0.1) * d.1;
                let ts = [0.0, pr(m.1), pr(a), pr(z)];
                let (lo, hi) = (ts.iter().copied().fold(f64::INFINITY, f64::min), ts.iter().copied().fold(f64::NEG_INFINITY, f64::max));
                let l2 = d.0 * d.0 + d.1 * d.1;
                let o = m.0;
                *m = ((o.0 + d.0 * lo / l2, o.1 + d.1 * lo / l2), (o.0 + d.0 * hi / l2, o.1 + d.1 * hi / l2));
            }
            None => merged.push((a, z)),
        }
    }
    for (a, z) in merged {
        b.line(vec![a, z], Pen::Centre);
    }
}

fn title_block(b: &mut Builder, tb: Rect, model: &Model, part: &PartModel, opts: &Options, scale: &str) {
    let rows = [tb.y0, tb.y0 + 10.0, tb.y0 + 19.0, tb.y1];
    let mut grid = |pts: Vec<(f64, f64)>| b.items.push(Item::Line { pts, pen: Pen::Frame });
    grid(vec![(tb.x0, tb.y0), (tb.x1, tb.y0)]);
    grid(vec![(tb.x0, tb.y0), (tb.x0, tb.y1)]);
    for &y in &rows[1..3] {
        b.items.push(Item::Line { pts: vec![(tb.x0, y), (tb.x1, y)], pen: Pen::Thin });
    }
    let w = tb.x1 - tb.x0;
    let cell = |b: &mut Builder, x0: f64, x1: f64, y0: f64, y1: f64, label: &str, value: &str, size: f64| {
        if x0 > tb.x0 {
            b.items.push(Item::Line { pts: vec![(x0, y0), (x0, y1)], pen: Pen::Thin });
        }
        b.label(x0 + 1.2, y0 + 2.4, label, 1.8, Anchor::Start, false);
        let fit = size.min((x1 - x0 - 2.4) / (1.06 * text_w(value, 1.0)).max(1e-6));
        b.label(x0 + 1.2, y1 - 1.6, value, fit, Anchor::Start, true);
    };
    let (dname, dtitle) = match &model.design {
        Some((n, t)) => (n.clone(), t.clone().unwrap_or_else(|| n.clone())),
        None => ("design".to_string(), "Ploceus design".to_string()),
    };
    cell(b, tb.x0, tb.x1 - 40.0, rows[0], rows[1], "TITLE", &dtitle, 4.2);
    cell(b, tb.x1 - 40.0, tb.x1, rows[0], rows[1], "DRAWING", &dname, 3.0);
    let material = match ploceus_eval::material::mass_of(part) {
        Some((_, m)) => m.to_string(),
        None => part.material.clone().map_or("-".to_string(), |m| format!("{m} (unknown density)")),
    };
    let mass = ploceus_eval::material::mass_of(part).map_or("-".to_string(), |(g, _)| mass_text(g));
    let pname = opts.copies.as_ref().map_or(&part.name, |c| &c.name);
    let pname = if part.given { format!("{pname} ({})", if part.bought { "BOUGHT" } else { "REFERENCE" }) } else { pname.clone() };
    cell(b, tb.x0, tb.x0 + 0.42 * w, rows[1], rows[2], "PART", &pname, 3.2);
    let to = if opts.copies.is_some() { 0.7 } else { 0.76 };
    cell(b, tb.x0 + 0.42 * w, tb.x0 + to * w, rows[1], rows[2], "MATERIAL", &material, 3.0);
    if let Some(c) = &opts.copies {
        cell(b, tb.x0 + to * w, tb.x0 + 0.83 * w, rows[1], rows[2], "QUANTITY", &c.count.to_string(), 3.0);
        cell(b, tb.x0 + 0.83 * w, tb.x1, rows[1], rows[2], if c.count > 1 { "MASS EACH" } else { "MASS" }, &mass, 3.0);
    } else {
        cell(b, tb.x0 + to * w, tb.x1, rows[1], rows[2], "MASS", &mass, 3.0);
    }
    let xs = [tb.x0, tb.x0 + 0.17 * w, tb.x0 + 0.32 * w, tb.x0 + 0.55 * w, tb.x0 + 0.76 * w, tb.x1];
    cell(b, xs[0], xs[1], rows[2], rows[3], "SCALE", scale, 3.0);
    cell(b, xs[1], xs[2], rows[2], rows[3], "UNITS", if ploceus_eval::precision::inches() { "inch" } else { "mm" }, 3.0);
    cell(b, xs[2], xs[3], rows[2], rows[3], "DATE", &opts.date, 3.0);
    cell(b, xs[3], xs[4], rows[2], rows[3], "SHEET", &format!("{} {}/{}", opts.sheet.name(), opts.page.0, opts.page.1), 3.0);
    b.items.push(Item::Line { pts: vec![(xs[4], rows[2]), (xs[4], rows[3])], pen: Pen::Thin });
    // Third-angle projection symbol: the side of a truncated cone, then its end (small end towards it).
    let (cx, cy) = (xs[4] + 13.0, (rows[2] + rows[3]) / 2.0 + 1.4);
    let (big, small, len) = (2.6, 1.5, 5.5);
    let x0 = cx - 8.0;
    b.items.push(Item::Line { pts: vec![(x0, cy - big), (x0 + len, cy - small), (x0 + len, cy + small), (x0, cy + big), (x0, cy - big)], pen: Pen::Thin });
    let ccx = x0 + len + 6.0;
    for r in [big, small] {
        let pts = (0..=48).map(|k| {
            let a = k as f64 * TAU / 48.0;
            (ccx + r * a.dcos(), cy + r * a.dsin())
        });
        b.items.push(Item::Line { pts: pts.collect(), pen: Pen::Thin });
    }
    b.label(xs[4] + 1.2, rows[2] + 2.4, "3RD ANGLE", 1.8, Anchor::Start, false);
}

// ---------------------------------------------------------------- output

pub fn pen_style(p: Pen) -> (f64, &'static str) {
    match p {
        Pen::Visible => (0.5, ""),
        Pen::Hidden => (0.25, "2 1"),
        Pen::Centre => (0.18, "6 1 1 1"),
        Pen::Thin => (0.18, ""),
        Pen::Frame => (0.7, ""),
        Pen::Iso => (0.35, ""),
    }
}

fn esc(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

fn base64(data: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for c in data.chunks(3) {
        let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        for k in 0..4 {
            out.push(if k <= c.len() { T[(n >> (18 - 6 * k) & 63) as usize] as char } else { '=' });
        }
    }
    out
}

pub fn to_svg(doc: &Doc) -> String {
    let mut o = String::new();
    o += &format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{w}mm\" height=\"{h}mm\" viewBox=\"0 0 {w} {h}\">\n<rect width=\"{w}\" height=\"{h}\" fill=\"white\"/>\n",
        w = doc.w,
        h = doc.h
    );
    // Figtree is embedded, so the sheet looks the same wherever it is opened (SIL OFL 1.1,
    // see crates/ploceus-cli/assets/fonts/OFL.txt).
    o += "<defs><style>\n";
    for (weight, ttf) in [(400, FIGTREE_REGULAR), (700, FIGTREE_BOLD)] {
        o += &format!("@font-face {{ font-family: \"Figtree\"; font-weight: {weight}; src: url(data:font/ttf;base64,{}) format(\"truetype\"); }}\n", base64(ttf));
    }
    o += "</style></defs>\n";
    o += "<g fill=\"none\" stroke=\"black\" stroke-linecap=\"round\" stroke-linejoin=\"round\">\n";
    for it in &doc.items {
        if let Item::Line { pts, pen } = it {
            let (w, dash) = pen_style(*pen);
            let p: Vec<String> = pts.iter().map(|(x, y)| format!("{x:.3},{y:.3}")).collect();
            let dash = if dash.is_empty() { String::new() } else { format!(" stroke-dasharray=\"{dash}\" stroke-linecap=\"butt\"") };
            o += &format!("<polyline points=\"{}\" stroke-width=\"{w}\"{dash}/>\n", p.join(" "));
        }
    }
    o += "</g>\n<g fill=\"black\" stroke=\"none\">\n";
    for it in &doc.items {
        if let Item::Arrow { tip, dir } = it {
            let [a, b, c] = arrow_pts(*tip, *dir);
            o += &format!("<polygon points=\"{:.3},{:.3} {:.3},{:.3} {:.3},{:.3}\"/>\n", a.0, a.1, b.0, b.1, c.0, c.1);
        }
    }
    for it in &doc.items {
        if let Item::Fill { pts: [a, b, c] } = it {
            o += &format!("<polygon points=\"{:.3},{:.3} {:.3},{:.3} {:.3},{:.3}\"/>\n", a.0, a.1, b.0, b.1, c.0, c.1);
        }
    }
    // A white halo behind text keeps it readable where it crosses a line.
    o += "</g>\n<g font-family=\"Figtree, DejaVu Sans, Arial, Helvetica, sans-serif\" fill=\"black\" stroke=\"white\" stroke-width=\"0.7\" stroke-linejoin=\"round\" paint-order=\"stroke\">\n";
    for it in &doc.items {
        if let Item::Text { x, y, s, size, anchor, vertical, bold, kind } = it {
            // The class says what the text is, for tools that read the drawing back.
            let class = match kind {
                TextKind::Dim => "dim",
                TextKind::Callout => "callout",
                TextKind::Label => "label",
            };
            let a = match anchor {
                Anchor::Start => "start",
                Anchor::Middle => "middle",
                Anchor::End => "end",
            };
            let rot = if *vertical { format!(" transform=\"rotate(-90 {x:.3} {y:.3})\"") } else { String::new() };
            let bold = if *bold { " font-weight=\"bold\"" } else { "" };
            o += &format!("<text class=\"{class}\" x=\"{x:.3}\" y=\"{y:.3}\" font-size=\"{size:.2}\" text-anchor=\"{a}\"{bold}{rot}>{}</text>\n", esc(s));
        }
    }
    o += "</g>\n</svg>\n";
    o
}

pub fn arrow_pts(tip: (f64, f64), dir: (f64, f64)) -> [(f64, f64); 3] {
    let (l, hw) = (2.5, 0.6);
    let base = (tip.0 - dir.0 * l, tip.1 - dir.1 * l);
    let perp = (-dir.1, dir.0);
    [tip, (base.0 + perp.0 * hw, base.1 + perp.1 * hw), (base.0 - perp.0 * hw, base.1 - perp.1 * hw)]
}

/// The parts a design's drawings are of: those that built, without the references (they stand
/// for bought things).
pub fn drawn(model: &Model) -> Vec<&PartModel> {
    model.parts.iter().filter(|p| p.body.is_some() && !p.given).collect()
}

/// Today's date as YYYY-MM-DD (UTC).
pub fn today() -> String {
    let secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs()) as i64;
    let z = secs.div_euclid(86400) + 719468;
    let era = z.div_euclid(146097);
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + if m <= 2 { 1 } else { 0 };
    format!("{y:04}-{m:02}-{d:02}")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn part(src: &str) -> (Model, usize) {
        let m = ploceus_eval::evaluate(src);
        assert_eq!(m.errors(), 0, "{}", ploceus_eval::digest(&m, src, "t.weave"));
        (m, 0)
    }

    fn straight(pl: &[Vec2]) -> bool {
        pl.len() == 2
    }

    /// What is behind something, against every triangle asked.
    #[test]
    fn hidden_is_behind_some_triangle() {
        let m = ploceus_eval::evaluate("design t \"t\"\npart a {\n  b = box(40, 30, h: 12)\n  c = add cylinder(d: 14, h: 20) on b.top\n  h = cut hole(d: 6) on c.top through\n  s = cut slot(12, 4) on b.top at {x: 12, y: -10} through\n  r = fillet b.top.edges 2\n}\n");
        let mesh = ploceus_kernel::tessellate(m.parts[0].body.as_ref().unwrap(), &ploceus_kernel::MeshParams { chord_tol: 0.1, max_angle: 0.4 });
        for kind in [ViewKind::Front, ViewKind::Top, ViewKind::Right, ViewKind::Iso] {
            let (r, u, t) = kind.basis();
            let occ = Occ::new(&mesh, (r, u, t));
            let seen: Vec<Vec3> = mesh.positions.iter().map(|p| v3(p.dot(r), p.dot(u), p.dot(t))).collect();
            let (mut behind, mut x) = (0, 7u64);
            let mut next = |most: f64| { x = x.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407); ((x >> 40) as f64 / 8388608.0 - 1.0) * most };
            for k in 0..4000 {
                let q = seen[k * 31 % seen.len()] + v3(next(6.0), next(6.0), next(6.0));
                let any = mesh.triangles.iter().any(|t| {
                    let [a, b, c] = t.map(|i| seen[i as usize]);
                    let d = (b.x - a.x) * (c.y - a.y) - (b.y - a.y) * (c.x - a.x);
                    if d.abs() < 1e-12 { return false }
                    let (w0, w1) = (((b.x - q.x) * (c.y - q.y) - (b.y - q.y) * (c.x - q.x)) / d, ((c.x - q.x) * (a.y - q.y) - (c.y - q.y) * (a.x - q.x)) / d);
                    w0 > 0.0 && w1 > 0.0 && w0 + w1 < 1.0 && w0 * a.z + w1 * b.z + (1.0 - w0 - w1) * c.z > q.z + 0.05
                });
                behind += any as usize;
                assert_eq!(occ.hidden(q, 0.05), any, "{kind:?} {q:?}");
            }
            assert!(behind > 500 && behind < 3500, "{behind}");
        }
    }

    #[test]
    fn box_with_a_through_hole() {
        let (m, i) = part("part plate material PLA {\n  b = box(40, 20, h: 10)\n  h = cut hole(d: 4) on b.top through\n}\n");
        let body = m.parts[i].body.as_ref().unwrap();
        let prep = Prep::new(body);
        for view in [ViewKind::Front, ViewKind::Right] {
            let p = project(&prep, view, true);
            assert_eq!(p.visible.len(), 4, "{view:?} visible: {:?}", p.visible);
            assert!(p.visible.iter().all(|pl| straight(pl)));
            // The hole's outline seen from the side: two dashed uprights at ±2, full height.
            assert_eq!(p.hidden.len(), 2, "{view:?} hidden: {:?}", p.hidden);
            let mut xs: Vec<f64> = p.hidden.iter().map(|pl| pl[0].x).collect();
            xs.sort_by(|a, b| a.total_cmp(b));
            assert!((xs[0] + 2.0).abs() < 1e-3 && (xs[1] - 2.0).abs() < 1e-3, "{xs:?}");
            for pl in &p.hidden {
                assert!((pl[0].x - pl[pl.len() - 1].x).abs() < 1e-6);
                assert!(((pl[0].y - pl[pl.len() - 1].y).abs() - 10.0).abs() < 1e-3, "{pl:?}");
            }
        }
        // From the top: the outline and the hole, nothing hidden (its far rim is right behind).
        let p = project(&prep, ViewKind::Top, true);
        assert_eq!(p.visible.len(), 5);
        assert!(p.hidden.is_empty(), "{:?}", p.hidden);

        let rounds = rounds(&prep, Some(&m.parts[i]));
        assert_eq!(rounds.len(), 1);
        assert!(rounds[0].is_hole() && rounds[0].through());
        assert_eq!(rounds[0].callout(), vec!["Ø4 THRU".to_string()]);

        let doc = drawing(&m, &m.parts[i], &Options { sheet: Sheet::A4, date: "2026-01-01".into(), page: (1, 1), copies: None }).remove(0);
        let texts = |k: TextKind| doc.items.iter().filter_map(|it| match it { Item::Text { s, kind, .. } if *kind == k => Some(s.clone()), _ => None }).collect::<Vec<_>>();
        let dims = texts(TextKind::Dim);
        // Each overall size once (40 x 20 x 10), and the hole's position in the top view from its
        // lower-left corner (0, 20 across; 0, 10 up).
        let mut want = vec!["40", "20", "10", "0", "20", "0", "10"];
        let mut got: Vec<&str> = dims.iter().map(|s| s.as_str()).collect();
        want.sort();
        got.sort();
        assert_eq!(got, want);
        assert_eq!(texts(TextKind::Callout), vec!["Ø4 THRU".to_string()]);
        let labels = texts(TextKind::Label);
        assert!(labels.contains(&"PLA".to_string()) && labels.iter().any(|l| l.ends_with(" g")), "{labels:?}");
        let svg = to_svg(&doc);
        assert!(svg.starts_with("<?xml") && svg.trim_end().ends_with("</svg>"));
        assert!(svg.contains("stroke-dasharray=\"2 1\""));
        assert!(svg.contains("stroke-dasharray=\"6 1 1 1\""));
    }

    /// Every kind of thread is on the sheet by its name, and the hole drilled for it.
    #[test]
    fn threads_are_in_the_callouts() {
        let (m, i) = part("part b material al6082 {\n  a = box(160, 30, h: 30)\n  h1 = cut hole(1/4-20 tap, depth: 14) on a.top at {x: -60}\n  h2 = cut hole(M12x1.5 tap, depth: 14) on a.top at {x: -20}\n  h3 = cut hole(M6 tap) on a.top at {x: 20} through\n  h4 = cut hole(G1/4x13 bsp thread) on a.top at {x: 60}\n}\n");
        let svg = drawing(&m, &m.parts[i], &Options { sheet: Sheet::A3, date: "2026-01-01".into(), page: (1, 1), copies: None }).iter().map(to_svg).collect::<String>();
        for want in ["1/4-20 TAP", "M12x1.5 TAP", "M6 TAP", "G1/4 BSP THREAD", "DRILL Ø5 THRU", "DRILL Ø10.5 x 14 DEEP"] {
            assert!(svg.contains(want), "no {want}");
        }
    }

    #[test]
    fn a_cylinder_seen_from_the_side_has_its_outline() {
        let (m, i) = part("part rod material PLA {\n  r = cylinder(d: 10, h: 20)\n}\n");
        let prep = Prep::new(m.parts[i].body.as_ref().unwrap());
        let p = project(&prep, ViewKind::Front, true);
        // Top and bottom edges, and the two silhouette lines at x = ±5.
        assert_eq!(p.visible.len(), 4, "{:?}", p.visible);
        let uprights: Vec<f64> = p.visible.iter().filter(|pl| pl.iter().all(|q| (q.x - pl[0].x).abs() < 1e-6)).map(|pl| pl[0].x).collect();
        assert_eq!(uprights.len(), 2);
        assert!(uprights.iter().all(|x| (x.abs() - 5.0).abs() < 1e-6), "{uprights:?}");
        assert!(p.hidden.is_empty());
        // A single diameter: called out in the top view.
        let r = rounds(&prep, None);
        assert_eq!(r.len(), 1);
        assert_eq!(r[0].callout(), vec!["Ø10".to_string()]);
    }

    #[test]
    fn countersinks_counterbores_and_blind_holes() {
        let (m, i) = part(
            "part p material PLA {\n  b = box(60, 30, h: 10)\n  c = cut hole(M3 countersunk) on b.top at {x: -20, y: 0} through\n  d = cut hole(M3 counterbore) on b.top at {x: 0, y: 0} through\n  e = cut hole(M3 tap, depth: 6) on b.top at {x: 20, y: 0}\n}\n",
        );
        let prep = Prep::new(m.parts[i].body.as_ref().unwrap());
        let mut r = rounds(&prep, Some(&m.parts[i]));
        r.sort_by(|a, b| a.o.x.total_cmp(&b.o.x));
        let c = r[0].callout();
        assert!(c[0] == "Ø3.4 THRU" && c[1].starts_with("CSK Ø") && c[1].ends_with("x 90°"), "{c:?}");
        let d = r[1].callout();
        assert!(d[0] == "Ø3.4 THRU" && d[1].starts_with("CBORE Ø6.5 x 3.3 DEEP"), "{d:?}");
        let e = r[2].callout();
        assert!(e == ["M3 TAP", "DRILL Ø2.5 x 6 DEEP"], "{e:?}");
    }

    #[test]
    fn depths_are_from_the_mouth_whatever_is_at_it() {
        let (m, i) = part(
            "part p material al6061 {\n  b = box(90, 30, h: 20)\n  seat = cut cylinder(d: 22, h: 7) at {x: -25, y: 0, z: 13}\n  bore = cut hole(d: 12) on seat.floor through\n  lead = chamfer edges(b.top, seat) 0.5\n  \
             funnel = cut cone(d1: 14, d2: 10, h: 5) at {x: 5, y: 0, z: 20} along -z\n  back = cut cylinder(d: 10, h: 12) at {x: 5, y: 0, z: 8}\n  tap = cut hole(M6 tap) on back.floor through\n  mouth = chamfer edges(b.bottom, tap) 0.5\n  \
             pin = cut hole(d: 5) on b.top at {x: 30, y: 0} through\n  ends = chamfer edges(pin) 0.5\n}\n",
        );
        assert!(m.parts[i].body.is_some(), "{:?}", m.diags);
        let (_, said, _) = sheet_of(&m, i);
        let has = |s: &str| assert!(said.iter().any(|x| x.contains(s)), "no `{s}` in {said:?}");
        for s in ["CBORE Ø22 x 7 DEEP", "0.5 x 45°", "CBORE Ø10 x 12 DEEP", "CONE Ø14 TO Ø10", "M6 TAP", "DRILL Ø5 THRU", "CSK Ø6 x 90° BOTH ENDS"] {
            has(s);
        }
    }

    fn sheet(src: &str) -> (Doc, Vec<String>, Vec<String>) {
        let (m, i) = part(src);
        sheet_of(&m, i)
    }

    fn sheet_of(m: &ploceus_eval::Model, i: usize) -> (Doc, Vec<String>, Vec<String>) {
        let doc = drawing(m, &m.parts[i], &Options { sheet: Sheet::A4, date: "2026-01-01".into(), page: (1, 1), copies: None }).remove(0);
        let of = |label: bool| doc.items.iter().filter_map(|it| match it { Item::Text { s, kind, .. } if (*kind == TextKind::Label) == label => Some(s.clone()), _ => None }).collect::<Vec<_>>();
        let (said, labels) = (of(false), of(true));
        (doc, said, labels)
    }

    #[test]
    fn a_part_s_tolerances_are_all_on_its_views() {
        let (doc, said, labels) = sheet(
            "part b material al6061 made: machined {\n  base = box(80, 50, h: 12)\n  boss = add cylinder(d: 40, h: 18) on base.top\n  bore = cut hole(d: 22) on boss.top through\n  holes = cut hole(d: 6.6) on base.top at [{x: -32, y: -17}, {x: 32, y: -17}, {x: -32, y: 17}, {x: 32, y: 17}] through\n}\n\
             datum A b.base.bottom\ndatum B b.bore\ndatum C b.base.side(-y)\ntolerance b.bore H7\ntolerance b.bore perpendicularity 0.02 to A\ntolerance b.holes limits [0, 0.2]\ntolerance b.holes position 0.2 to A, B, C\n\
             tolerance height(b) 0.1\ntolerance distance(b.base.bottom, b.base.top) limits [-0.1, 0]\nfinish b.bore Ra 0.8\nfinish b Ra 3.2\ntolerance b general fine\n",
        );
        let has = |s: &str| assert!(said.iter().any(|x| x == s), "no `{s}` in {said:?}");
        for s in ["Ø22 H7 (+0.021/0) THRU", "4x Ø6.6 (+0.2/0) THRU", "Ø0.02", "Ø0.2", "Ra 0.8", "30 ±0.1", "12 (0/-0.1)"] {
            has(s);
        }
        // Holes are placed from the bore, which is datum B, with a sign on either side of it.
        for s in ["-32", "32", "-17", "17", "0"] {
            has(s);
        }
        // One triangle for each datum; its letter is in the box there and in each frame that names it.
        assert_eq!(doc.items.iter().filter(|i| matches!(i, Item::Fill { .. })).count(), 3);
        let letters = |c: &str| said.iter().filter(|s| *s == c).count();
        assert_eq!((letters("A"), letters("B"), letters("C")), (3, 2, 2), "{said:?}");
        let note = |s: &str| assert!(labels.iter().any(|x| x.contains(s)), "no `{s}` in {labels:?}");
        note("ISO 2768-1:1989, CLASS f");
        note("SURFACE FINISH Ra 3.2");
        note("FITS ISO 286, GEOMETRY ISO 1101, DATUMS ISO 5459");
        // None had to go in the notes for want of room.
        assert!(!labels.iter().any(|l| l.contains("VIEW)") || l.contains("BORE")), "{labels:?}");
        assert!(to_svg(&doc).contains("<polygon"));
    }

    #[test]
    fn two_seats_of_one_size_each_keep_their_own_fit() {
        let (doc, said, labels) = sheet(
            "part s material c45 made: machined {\n  a = cylinder(d: 15, h: 14)\n  mid = add cylinder(d: 22, h: 40) on a.top\n  b = add cylinder(d: 15, h: 16) on mid.top\n}\n\
             datum A s.a\ntolerance s.a k6\ntolerance s.b g6\ntolerance s.b coaxiality 0.02 to A\n",
        );
        let x = |s: &str| doc.items.iter().find_map(|i| match i { Item::Text { s: t, x, .. } if t == s => Some(*x), _ => None }).unwrap_or_else(|| panic!("no `{s}` in {said:?} {labels:?}"));
        // It lies along the sheet, its foot to the left, and each fit is over its own step.
        assert!(x("Ø15 k6 (+0.012/+0.001)") < x("Ø22") && x("Ø22") < x("Ø15 g6 (-0.006/-0.017)"));
        assert!(!labels.iter().any(|l| l.contains("DATUM A") || l.contains("k6") || l.contains("g6")), "{labels:?}");
    }

    #[test]
    fn a_face_that_is_a_line_nowhere_is_pointed_at_and_one_never_seen_is_in_the_notes() {
        let with = |line: &str| sheet(&format!("part p material al6061 made: machined {{\n  b = box(40, 40, h: 30)\n  s = cut box(16, 12, depth: 8) on b.top\n  v = cut box(10, 10, h: 6) at {{x: 0, y: 0, z: 8}}\n}}\n{line}\n"));
        // The pocket's floor: hidden from the sides, seen from the top.
        let (doc, said, labels) = with("tolerance p.s.floor flatness 0.05");
        assert!(said.contains(&"0.05".to_string()), "{said:?}");
        assert_eq!(doc.items.iter().filter(|i| matches!(i, Item::Fill { .. })).count(), 8);
        assert!(!labels.iter().any(|l| l.contains("FLATNESS")), "{labels:?}");
        let (_, said, _) = with("datum A p.s.floor");
        assert!(said.contains(&"A".to_string()));
        // A hollow shut in on every side is seen from none.
        let (_, said, labels) = with("tolerance p.v.floor flatness 0.05");
        assert!(!said.contains(&"0.05".to_string()) && labels.iter().any(|l| l.contains("V FLOOR: FLATNESS 0.05")), "{labels:?}");
    }

    fn views(labels: &[String]) -> Vec<&str> {
        ["FRONT", "TOP", "RIGHT"].into_iter().filter(|v| labels.iter().any(|l| l == v)).collect()
    }

    #[test]
    fn a_long_part_lies_along_the_sheet_and_a_view_that_says_nothing_new_is_left_out() {
        // A post 120 tall: along the sheet at full size, where standing up it would not fit so.
        let (doc, said, labels) = sheet("part p material PLA {\n  b = box(6, 6, h: 120)\n}\n");
        assert_eq!(doc.scale, "1:1");
        assert_eq!(said.iter().filter(|s| *s == "120").count(), 1, "{said:?}");
        let level = doc.items.iter().any(|i| matches!(i, Item::Line { pts, pen: Pen::Visible } if pts.windows(2).any(|w| (w[0].0 - w[1].0).abs() > 119.0 && (w[0].1 - w[1].1).abs() < 1e-6)));
        assert!(level, "no line 120 long goes across the sheet");
        assert_eq!(views(&labels), ["FRONT", "RIGHT"]);
        // A disc is the same from the front and the right; a box with three different sides is not.
        assert_eq!(views(&sheet("part p material PLA {\n  b = cylinder(d: 40, h: 10)\n}\n").2), ["FRONT", "TOP"]);
        assert_eq!(views(&sheet("part p material PLA {\n  b = box(40, 30, h: 10)\n}\n").2), ["FRONT", "TOP", "RIGHT"]);
    }

    /// On every example's sheets, both sizes of paper: no words over other words, and all of it on
    /// the page.
    #[test]
    fn nothing_on_the_examples_sheets_runs_into_anything() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples");
        let mut files: Vec<_> = std::fs::read_dir(dir).unwrap().map(|f| f.unwrap().path()).filter(|p| p.extension().is_some_and(|e| e == "weave")).collect();
        files.sort();
        let wrong: Vec<String> = std::thread::scope(|sc| {
            let each: Vec<_> = files.iter().map(|f| sc.spawn(move || {
                let m = ploceus_eval::evaluate(&std::fs::read_to_string(f).unwrap());
                let mut wrong = Vec::new();
                let each = m.parts.iter().flat_map(|p| [(p, Sheet::A4), (p, Sheet::A3)]).flat_map(|(p, paper)| drawing(&m, p, &Options { sheet: paper, date: "2026-01-01".into(), page: (1, 1), copies: None }).into_iter().enumerate().map(move |(i, d)| (p, paper, i, d)));
                for (p, paper, i, doc) in each {
                    let name = format!("{} {} {paper:?} {}", f.file_stem().unwrap().to_string_lossy(), p.name, i + 1);
                    
                    let words: Vec<(Rect, &str)> = doc.items.iter().filter_map(|i| match i {
                        Item::Text { x, y, s, size, anchor, vertical, .. } => Some((Builder::text_rect(*x, *y, s, *size, *anchor, *vertical).grow(-0.15), s.as_str())),
                        _ => None,
                    }).collect();
                    for (i, a) in words.iter().enumerate() {
                        wrong.extend(words[..i].iter().filter(|b| a.0.hits(&b.0)).map(|b| format!("{name}: `{}` over `{}`", a.1, b.1)));
                        if a.0.x0 < 10.0 || a.0.y0 < 10.0 || a.0.x1 > doc.w - 10.0 || a.0.y1 > doc.h - 10.0 {
                            wrong.push(format!("{name}: `{}` is off the sheet", a.1));
                        }
                    }
                    // Nor the picture's name on the view under it.
                    let on = |b: &Rect, pts: &[(f64, f64)]| pts.windows(2).any(|w| (0..=60).map(|k| k as f64 / 60.0).any(|t| { let q = (w[0].0 + (w[1].0 - w[0].0) * t, w[0].1 + (w[1].1 - w[0].1) * t); q.0 > b.x0 && q.0 < b.x1 && q.1 > b.y0 && q.1 < b.y1 }));
                    if words.iter().filter(|w| w.1.starts_with("ISOMETRIC")).any(|w| doc.items.iter().any(|i| matches!(i, Item::Line { pts, .. } if on(&w.0, pts)))) {
                        wrong.push(format!("{name}: a line through ISOMETRIC"));
                    }
                    let off = |q: &(f64, f64)| q.0 < 9.9 || q.1 < 9.9 || q.0 > doc.w - 9.9 || q.1 > doc.h - 9.9;
                    if doc.items.iter().any(|i| matches!(i, Item::Line { pts, .. } if pts.iter().any(off))) {
                        wrong.push(format!("{name}: a line is off the sheet"));
                    }
                }
                wrong
            })).collect();
            each.into_iter().flat_map(|t| t.join().unwrap()).collect()
        });
        assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    }

    /// All that is written on a part's sheets, but for its mass, scale and sheet numbers.
    fn said(m: &Model, name: &str) -> Vec<String> {
        let p = m.parts.iter().find(|p| p.name == name).unwrap();
        let docs = drawing(m, p, &Options { sheet: Sheet::A4, date: "2026-01-01".into(), page: (1, 1), copies: None });
        let mut all: Vec<String> = Vec::new();
        for d in &docs {
            all.extend(d.items.iter().filter_map(|i| if let Item::Text { s, .. } = i { (!s.ends_with(" g") && *s != d.scale && !s.starts_with("ISOMETRIC")).then(|| s.clone()) } else { None }));
        }
        all.sort();
        all
    }

    /// The shop has the drawing and no model: a number that changes the shape has to change what is said.
    #[test]
    fn no_size_of_a_part_can_change_without_its_sheets_saying_so() {
        let src = "part a material al6061 {\n  b = box(60, 40, h: 12)\n  boss = add cylinder(d: 18, h: 9) on b.top at {x: 7, y: 4}\n  bore = cut hole(d: 8, depth: 13) on boss.top\n  pocket = cut rounded_box(14, 11, h: 5, r: 2) on b.top at {x: -17, y: 6}\n  slot = cut slot(l: 12, w: 5) on b.bottom at {x: 14, y: -12} through\n  side = cut hole(d: 3, depth: 7) on b.side(-y) at {x: 3, z: 7}\n  soft = chamfer edges(b.top, b) 1\n}\npart c material PLA {\n  d = cone(d1: 30, d2: 18, h: 25)\n  w = cut polygon([[1, 2], [9, 3], [5, 12]], h: 60) at {x: 0, y: 30, z: 4} along -y\n}\npart e material PLA {\n  t = tube(od: 60, wall: 3, h: 30)\n  r = cut hole(d: 5, depth: 6) on t.outside at around(12, z: 11, start: 15)\n}\n";
        let shape = |m: &Model, name: &str| -> Vec<[i64; 3]> {
            let b = m.parts.iter().find(|p| p.name == name).unwrap().body.as_ref().unwrap();
            let lo = b.bounds().unwrap().0;
            let mut p: Vec<[i64; 3]> = b.edges.iter().flat_map(|e| [0.0, 0.37, 1.0].map(|k| e.curve.eval(e.t0 + k * (e.t1 - e.t0)) - lo)).map(|v| [v.x, v.y, v.z].map(|x| (x * 20.0).round() as i64)).collect();
            p.sort();
            p
        };
        let was = ploceus_eval::evaluate(src);
        assert_eq!(was.errors(), 0, "{}", ploceus_eval::digest(&was, src, "t.weave"));
        let (bytes, mut numbers, mut i) = (src.as_bytes(), Vec::new(), 0);
        while i < bytes.len() {
            let from = i;
            i += 1;
            if !bytes[from].is_ascii_digit() || bytes[from - 1].is_ascii_alphanumeric() {
                continue;
            }
            while bytes[i].is_ascii_digit() {
                i += 1;
            }
            numbers.push((from, i));
        }
        let before = ["a", "c", "e"].map(|n| (n, shape(&was, n), said(&was, n)));
        let tried = std::sync::atomic::AtomicUsize::new(0);
        let try_one = |&(from, i): &(usize, usize)| {
            let old: f64 = src[from..i].parse().unwrap();
            let now = ploceus_eval::evaluate(&format!("{}{}{}", &src[..from], old + (0.03 * old).max(0.3), &src[i..]));
            if now.errors() > 0 {
                return;
            }
            for (n, form, sheets) in &before {
                if *form != shape(&now, n) {
                    tried.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    assert_ne!(*sheets, said(&now, n), "`{n}` changed and its sheets did not: {old} in `{}`", src[..from].lines().last().unwrap());
                }
            }
        };
        std::thread::scope(|s| {
            for k in 0..4 {
                let (numbers, try_one) = (&numbers, &try_one);
                s.spawn(move || numbers.iter().skip(k).step_by(4).for_each(try_one));
            }
        });
        let tried = tried.into_inner();
        assert!(tried > 40, "{tried}");
    }

    #[test]
    fn heights_of_steps_are_given_once() {
        let (m, _) = part("part a material al6061 {\n  b = box(80, 50, h: 12)\n  boss = add box(40, 30, h: 18) on b.top\n  h = cut hole(d: 6, depth: 5) on b.top at {x: 32, y: 17}\n}\n");
        let all = said(&m, "a");
        let count = |s: &str| all.iter().filter(|x| *x == s).count();
        assert_eq!((count("12"), count("30")), (1, 1), "{all:?}");
        // (How deep the hole is, is in its callout.)
        assert!(all.contains(&"Ø6 x 5 DEEP".into()) && count("7") == 0, "{all:?}");
    }

    #[test]
    fn what_is_alike_is_noted_once() {
        let (m, _) = part("part a material PLA {\n  t = tube(od: 100, wall: 2, h: 80)\n  r1 = cut hole(d: 6, depth: 6) on t.outside at around(18, z: 14)\n  r2 = cut hole(d: 6, depth: 6) on t.outside at around(18, z: 42)\n}\npart b material PLA {\n  p = box(60, 60, h: 6)\n  one = cut text(\"1\", size: 7, depth: 0.6) on p.top at {x: -12, y: 0}\n  two = cut text(\"2\", size: 7, depth: 0.6) on p.top at {x: 12, y: 0}\n  up = add text(\"UP\", size: 7, h: 0.6) on p.top at {x: 0, y: 18}\n}\n");
        let has = |all: &[String], s: &str| assert_eq!(all.iter().filter(|x| x.contains(s)).count(), 1, "{s}: {all:?}");
        let a = said(&m, "a");
        // (All round the tube's own axis, whichever hole is tried first.)
        has(&a, "18x Ø6 EQUALLY SPACED ALL ROUND X 50, Y 50, AT Z 14 AND 42");
        assert!(!a.iter().any(|x| x.contains("THROUGH (")), "{a:?}");
        let b = said(&m, "b");
        has(&b, "TEXT \"1\" AND \"2\" SIZE 7, CUT IN 0.6");
        has(&b, "TEXT \"UP\" SIZE 7, RAISED 0.6");
        has(&b, "FIGTREE");
    }

    #[test]
    fn a_gears_far_teeth_are_not_drawn_and_its_other_hidden_lines_are() {
        let src = "part a material PLA {\n  g = gear(teeth: 24, module: 1.5, h: 8)\n  b = cut hole(d: 5) on g.top at {x: 6, y: 0} through\n}\n";
        let (m, i) = part(src);
        let doc = drawing(&m, &m.parts[i], &Options { sheet: Sheet::A4, date: "2026-01-01".into(), page: (1, 1), copies: None }).remove(0);
        let hidden = doc.items.iter().filter(|i| matches!(i, Item::Line { pen: Pen::Hidden, .. })).count();
        // The hole's two sides, in the two views that see the gear from the side.
        assert_eq!(hidden, 4);
    }

    #[test]
    fn a_sheet_for_parts_that_are_the_same_says_how_many() {
        let (m, i) = part("part leg_left material PLA {\n  b = box(40, 30, h: 10)\n}\npart leg_right material PLA {\n  b = box(40, 30, h: 10) at {x: 60, y: 0, z: 0}\n}\n");
        let text = |copies| -> Vec<String> { sheets_of(&m, &[(&m.parts[i], copies)], Sheet::A4, "2026-01-01")[0].doc.items.iter().filter_map(|i| if let Item::Text { s, .. } = i { Some(s.clone()) } else { None }).collect() };
        let two = text(Some(Copies { name: "Leg".into(), count: 2 }));
        for want in ["Leg", "QUANTITY", "2", "MASS EACH"] {
            assert!(two.iter().any(|t| t == want), "{want}: {two:?}");
        }
        let one = text(None);
        assert!(one.contains(&"leg_left".into()) && !one.contains(&"QUANTITY".into()), "{one:?}");
    }

    #[test]
    fn a_busy_part_and_a_curved_one_take_more_sheets() {
        let opts = Options { sheet: Sheet::A4, date: "2026-01-01".into(), page: (1, 1), copies: None };
        let text = |d: &Doc| d.items.iter().filter_map(|i| if let Item::Text { s, .. } = i { Some(s.clone()) } else { None }).collect::<Vec<_>>();
        let (m, i) = part("part a material PLA {\n  b = box(200, 200, h: 4)\n  h = cut hole(d: 4) on b.top at grid(12, 12, px: 15, py: 15) through\n}\n");
        let docs = drawing(&m, &m.parts[i], &opts);
        assert!(text(&docs[0]).contains(&"144x Ø4 THRU".into()), "{:?}", text(&docs[0]));
        assert!(docs.len() > 1 && text(&docs[1]).contains(&"TOP: WHERE EVERYTHING IS".into()) && text(&docs[1]).contains(&"17.5".into()), "{:?}", docs.iter().map(text).collect::<Vec<_>>());

        // Points of a shape with no sizes to give: at both its ends, and between.
        let (m, i) = part("part v material PLA {\n  l = loft(circle(d: 40), rect(30, 30), h: 50)\n}\n");
        let docs = drawing(&m, &m.parts[i], &opts);
        let all: Vec<String> = docs[1..].iter().flat_map(text).collect();
        for h in ["Z = 0", "Z = 25", "Z = 50"] {
            assert!(all.contains(&h.into()), "{h}: {all:?}");
        }
    }

    #[test]
    fn every_symbol_stays_in_its_box() {
        for k in ploceus_eval::precision::Kind::ALL {
            let l = exact::symbol(k);
            assert!(!l.is_empty() && l.iter().flatten().all(|p| p.0.abs() <= 1.001 && p.1.abs() <= 1.001), "{k:?}");
        }
    }

    #[test]
    fn spread_keeps_labels_apart() {
        let at = spread(&[0.0, 1.0, 2.0, 10.0], 3.0);
        assert!(at.windows(2).all(|w| w[1] - w[0] >= 3.0 - 1e-9), "{at:?}");
        assert!((at[3] - 10.0).abs() < 1e-9);
        assert_eq!(pick_scale(1.7).1, "1:1");
        assert_eq!(pick_scale(2.5).1, "2:1");
        assert_eq!(pick_scale(0.3).1, "1:5");
    }
}
