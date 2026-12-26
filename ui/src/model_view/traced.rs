//! One measurement shown on the model, for the card of it that is pointed at or picked: a surface
//! is lit, its edge is traced, an angle has its arc, and a volume is filled in.

use std::collections::{HashMap, HashSet};

use egui::{Mesh, Pos2, Stroke, epaint, pos2, vec2};
use glam::{Vec2, Vec3};

use super::measure::{Dims, FaceGeo, Measurement, Pair, badge_in};
use super::{ORANGE, PEACH};
use crate::theme::alpha;
use crate::viewer::Camera;
use crate::widgets::lerp_color;

/// What a card measures.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub(crate) enum Show {
    Size,
    Overall,
    Area,
    Perimeter,
    Diameter,
    Radius,
    Length,
    Count,
    Volume,
    Apart,
    Nearest,
    Angle,
    Centers,
    Offset,
}

type Key = (i64, i64, i64);

/// (To a thousandth of a mm.)
fn key(v: Vec3) -> Key {
    ((v.x * 1000.0).round() as i64, (v.y * 1000.0).round() as i64, (v.z * 1000.0).round() as i64)
}

/// Edges put end to end, each run of them in turn.
pub(crate) fn runs(edges: &[[Vec3; 2]]) -> Vec<Vec<Vec3>> {
    let mut at: HashMap<Key, Vec<usize>> = HashMap::new();
    for (i, e) in edges.iter().enumerate() {
        at.entry(key(e[0])).or_default().push(i);
    }
    let mut used = vec![false; edges.len()];
    let mut out = vec![];
    for i in 0..edges.len() {
        if used[i] {
            continue;
        }
        used[i] = true;
        let mut run = vec![edges[i][0], edges[i][1]];
        while let Some(j) = run.last().and_then(|v| at.get(&key(*v))).and_then(|n| n.iter().copied().find(|j| !used[*j])) {
            used[j] = true;
            run.push(edges[j][1]);
        }
        out.push(run);
    }
    out
}

/// A plane: the way it looks, and where along that it is.
type Plane = (Vec3, f32);

/// Where an edge goes through a plane, if it does. (The same from either end, as the triangles on
/// both sides of it are to meet there.)
fn through(a: Vec3, b: Vec3, (n, d): Plane) -> Option<Vec3> {
    let (a, b) = if key(a) < key(b) { (a, b) } else { (b, a) };
    let (x, y) = (a.dot(n) - d, b.dot(n) - d);
    ((x <= 0.0) != (y <= 0.0)).then(|| a.lerp(b, x / (x - y)))
}

/// Where a triangle is cut by a plane, if it is.
fn cut(t: &[Vec3; 3], at: Plane) -> Option<[Vec3; 2]> {
    let mut on = (0..3).filter_map(|i| through(t[i], t[(i + 1) % 3], at));
    Some([on.next()?, on.next()?])
}

/// What is left of a triangle under a plane: up to four corners, in turn.
fn under(t: &[Vec3; 3], at: Plane) -> Vec<Vec3> {
    let mut out = vec![];
    for i in 0..3 {
        if t[i].dot(at.0) <= at.1 {
            out.push(t[i]);
        }
        out.extend(through(t[i], t[(i + 1) % 3], at));
    }
    out
}

/// The edges only one of these triangles has, each the way round that it is of it.
fn open<'a>(tris: impl Iterator<Item = &'a [Vec3; 3]>) -> Vec<[Vec3; 2]> {
    let mut open: HashMap<(Key, Key), [Vec3; 2]> = HashMap::new();
    for t in tris {
        for (a, b) in [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])] {
            let (ka, kb) = (key(a), key(b));
            if ka != kb && open.remove(&(kb, ka)).is_none() {
                open.insert((ka, kb), [a, b]);
            }
        }
    }
    let mut open: Vec<[Vec3; 2]> = open.into_values().collect();
    open.sort_by_key(|e| (key(e[0]), key(e[1])));
    open
}

/// Which faces have an edge with each, of triangles and the face each is of.
pub(super) fn beside_each_other(tris: &[[Vec3; 3]], face: &[u32]) -> HashMap<u32, HashSet<u32>> {
    let mut edges: HashMap<(Key, Key), u32> = HashMap::new();
    let mut out: HashMap<u32, HashSet<u32>> = HashMap::new();
    for (t, f) in tris.iter().zip(face) {
        for i in 0..3 {
            let (a, b) = (key(t[i]), key(t[(i + 1) % 3]));
            let g = *edges.entry(if a < b { (a, b) } else { (b, a) }).or_insert(*f);
            if g != *f {
                out.entry(g).or_default().insert(*f);
                out.entry(*f).or_default().insert(g);
            }
        }
    }
    out
}

/// Triangles in the pieces they hang together in.
fn pieces(tris: Vec<([Vec3; 3], u32)>) -> Vec<Vec<([Vec3; 3], u32)>> {
    let mut at: HashMap<Key, Vec<usize>> = HashMap::new();
    for (i, (t, _)) in tris.iter().enumerate() {
        for v in t {
            at.entry(key(*v)).or_default().push(i);
        }
    }
    let mut seen = vec![false; tris.len()];
    let mut out = vec![];
    for i in 0..tris.len() {
        let (mut to, mut piece) = (vec![i], vec![]);
        while let Some(i) = to.pop() {
            if !std::mem::replace(&mut seen[i], true) {
                piece.push(tris[i]);
                to.extend(tris[i].0.iter().filter_map(|v| at.remove(&key(*v))).flatten());
            }
        }
        if !piece.is_empty() {
            out.push(piece);
        }
    }
    out
}

/// What closed outlines hold, less the holes in them, as pieces with four corners: all that is
/// between one height of their corners and the next.
fn held(lines: &[[Vec2; 2]]) -> Vec<[Vec2; 4]> {
    let mut ys: Vec<f32> = lines.iter().flatten().map(|p| p.y).collect();
    ys.sort_by(f32::total_cmp);
    ys.dedup_by(|a, b| (*a - *b).abs() < 1e-4);
    let mut out = vec![];
    for w in ys.windows(2) {
        let mid = (w[0] + w[1]) / 2.0;
        let mut on: Vec<[f32; 3]> = lines
            .iter()
            .filter(|[a, b]| (a.y <= mid) != (b.y <= mid))
            .map(|[a, b]| [w[0], mid, w[1]].map(|y| a.x + (b.x - a.x) * (y - a.y) / (b.y - a.y)))
            .collect();
        on.sort_by(|a, b| a[1].total_cmp(&b[1]));
        out.extend(on.chunks_exact(2).map(|p| [Vec2::new(p[0][0], w[0]), Vec2::new(p[1][0], w[0]), Vec2::new(p[1][2], w[1]), Vec2::new(p[0][2], w[1])]));
    }
    out
}

/// What a feature fills, or takes away: its faces, closed over where it is open to the rest of the
/// part.
#[derive(Clone, Default)]
pub(crate) struct Shell {
    /// Each with the way it looks, out of what it fills.
    tris: Vec<([Vec3; 3], Vec3)>,
    /// An edge, the way the two triangles it is between look, and whether it is one of the shape
    /// itself, not only of its mesh.
    edges: Vec<([Vec3; 2], [Vec3; 2], bool)>,
    /// How much it fills, mm³.
    pub volume: f32,
}

impl Shell {
    /// Of triangles, each with the face it is of.
    pub(crate) fn new(faces: impl Iterator<Item = ([Vec3; 3], u32)>) -> Self {
        let mut all: Vec<([Vec3; 3], u32)> = faces.collect();
        // (The other way round from the faces beside them, as everything of one solid is.)
        let open: Vec<[Vec3; 2]> = open(all.iter().map(|t| &t.0)).into_iter().map(|[a, b]| [b, a]).collect();
        for (i, run) in runs(&open).into_iter().enumerate() {
            let n = run.len() - 1;
            let mid = run[..n].iter().sum::<Vec3>() / n.max(1) as f32;
            all.extend(run.windows(2).map(|w| ([w[0], w[1], mid], u32::MAX - i as u32)));
        }
        let o = all.first().map_or(Vec3::ZERO, |t| t.0[0]);
        let filled: f32 = all.iter().map(|(t, _)| (t[0] - o).dot((t[1] - o).cross(t[2] - o))).sum();
        // (The sides of a hole look into it.)
        let out = if filled < 0.0 { -1.0 } else { 1.0 };
        let tris: Vec<([Vec3; 3], Vec3)> = all.iter().map(|(t, _)| (*t, (t[1] - t[0]).cross(t[2] - t[0]).normalize_or_zero() * out)).collect();
        let mut edges: HashMap<(Key, Key), ([Vec3; 2], [Vec3; 2], [u32; 2])> = HashMap::new();
        for ((t, n), (_, face)) in tris.iter().zip(&all) {
            for (a, b) in [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])] {
                let (ka, kb) = (key(a), key(b));
                let e = edges.entry(if ka < kb { (ka, kb) } else { (kb, ka) }).or_insert(([a, b], [*n; 2], [*face; 2]));
                (e.1[1], e.2[1]) = (*n, *face);
            }
        }
        let edges = edges.into_values().map(|(e, n, f)| (e, n, f[0] != f[1])).collect();
        Self { tris, edges, volume: filled.abs() / 6.0 }
    }

    /// Of `own`, less what was taken away, of which `cut` is what is left to see. Where something
    /// stands on it, a cut that goes on up through that is only counted as far as this goes.
    pub(crate) fn less(own: Vec<([Vec3; 3], u32)>, cut: Vec<([Vec3; 3], u32)>) -> Self {
        let mine: HashSet<(Key, Key)> = own.iter().flat_map(|(t, _)| (0..3).map(|i| (key(t[i]), key(t[(i + 1) % 3])))).collect();
        let mut ends: Vec<(Plane, Vec<Vec3>)> = vec![];
        for run in runs(&open(own.iter().chain(&cut).map(|t| &t.0))) {
            // (A hole in it goes round the other way than it does itself.)
            let way = -run.windows(2).map(|w| (w[0] - run[0]).cross(w[1] - run[0])).sum::<Vec3>().normalize_or_zero();
            let d = way.dot(run[0]);
            if way != Vec3::ZERO && run.windows(2).all(|w| mine.contains(&(key(w[0]), key(w[1])))) && run.iter().all(|v| (v.dot(way) - d).abs() < 0.01) {
                // (A hair over it: what ends there is whole.)
                ends.push(((way, d + 1e-3), run));
            }
        }
        let mut all = own;
        for mut piece in pieces(cut) {
            for (at, run) in &ends {
                let u = at.0.any_orthonormal_vector();
                let v = at.0.cross(u);
                let flat = |p: Vec3| Vec2::new(p.dot(u), p.dot(v));
                let within = |p: Vec2| run.windows(2).map(|w| (flat(w[0]), flat(w[1]))).filter(|(a, b)| (a.y <= p.y) != (b.y <= p.y) && p.x < a.x + (b.x - a.x) * (p.y - a.y) / (b.y - a.y)).count() % 2 == 1;
                if piece.iter().filter_map(|(t, _)| self::cut(t, *at)).any(|[a, b]| within(flat((a + b) / 2.0))) {
                    piece = piece
                        .iter()
                        .flat_map(|(t, f)| {
                            let left = under(t, *at);
                            (1..left.len().max(2) - 1).map(|k| ([left[0], left[k], left[k + 1]], *f)).collect::<Vec<_>>()
                        })
                        .collect();
                }
            }
            all.extend(piece);
        }
        Self::new(all.into_iter())
    }

    fn points(&self) -> impl Iterator<Item = Vec3> {
        self.tris.iter().flat_map(|t| t.0)
    }

    /// Filled in as seen from `cam`, over all that is in front of it; from the bottom up, `run` of
    /// the way.
    fn draw(&self, dims: &Dims, cam: &Camera, to: &dyn Fn(Vec3) -> Option<Pos2>, off: Vec3, run: f32) {
        let eye = cam.eye() - off;
        let front = |p: Vec3, n: Vec3| n.dot(eye - p) > 0.0;
        // (Only what looks this way: each point is painted once.)
        let mut mesh = Mesh::default();
        let mut fill = |shape: &[Vec3], n: Vec3| {
            let Some(on) = shape.iter().map(|v| to(*v + off)).collect::<Option<Vec<Pos2>>>().filter(|s| s.len() > 2) else { return };
            let lit = n.dot((eye - shape[0]).normalize_or_zero()).abs() * 0.5 + 0.5 * n.z.abs();
            let color = alpha(lerp_color(ORANGE, PEACH, lit), 0.62);
            let i = mesh.vertices.len() as u32;
            mesh.vertices.extend(on.iter().map(|pos| epaint::Vertex { pos: *pos, uv: epaint::WHITE_UV, color }));
            for k in 1..on.len() as u32 - 1 {
                mesh.add_triangle(i, i + k, i + k + 1);
            }
        };
        let (lo, hi) = self.points().fold((f32::MAX, f32::MIN), |(lo, hi), p| (lo.min(p.z), hi.max(p.z)));
        let level = if run < 1.0 { lo + (hi - lo) * run } else { f32::MAX };
        for (t, n) in self.tris.iter().filter(|(t, n)| front(t[0], *n)) {
            fill(&under(t, (Vec3::Z, level)), *n);
        }
        // Its surface as it comes up.
        let rim: Vec<[Vec3; 2]> = if run < 1.0 { self.tris.iter().filter_map(|(t, _)| cut(t, (Vec3::Z, level))).collect() } else { vec![] };
        // (A great many pieces would hold the frame up.)
        if eye.z > level && rim.len() < 1500 {
            for q in held(&rim.iter().map(|e| e.map(|p| p.truncate())).collect::<Vec<_>>()) {
                fill(&q.map(|p| p.extend(level)), Vec3::Z);
            }
        }
        // (The painter fades strokes, and meshes too.)
        dims.p.add(mesh);
        for (e, n, own) in &self.edges {
            let (a, b) = (front(e[0], n[0]), front(e[0], n[1]));
            let k = match (a || b, *own || a != b) {
                (_, false) => continue,
                (true, _) => 1.0,
                // (Round the back.)
                (false, _) => 0.3,
            };
            // (Fainter over what is filled so far.)
            let (a, b) = if e[0].z <= e[1].z { (e[0], e[1]) } else { (e[1], e[0]) };
            let mid = if b.z <= level { b } else if a.z > level { a } else { a.lerp(b, (level - a.z) / (b.z - a.z)) };
            for (x, y, k) in [(a, mid, k), (mid, b, k * 0.3)] {
                if let (Some(x), Some(y)) = (to(x + off), to(y + off))
                    && x != y
                {
                    dims.p.line_segment([x, y], Stroke::new(1.3, alpha(ORANGE, k)));
                }
            }
        }
        for e in &rim {
            if let [Some(a), Some(b)] = e.map(|v| to(v + off)) {
                dims.p.line_segment([a, b], Stroke::new(1.3, ORANGE));
            }
        }
    }
}

/// `m` with only what `what` measures. `run` is how far along it is, as it is drawn on.
pub(super) fn draw(dims: &Dims, cam: &Camera, to: &dyn Fn(Vec3) -> Option<Pos2>, m: &Measurement, off: &dyn Fn(&str) -> Vec3, (what, value): (Show, &str), run: f32, len: &dyn Fn(f32) -> String) {
    if let ([a, b], Some(pair)) = (m.faces.as_slice(), &m.pair) {
        between(dims, to, (a, b), pair, (off(a.part), off(b.part)), (what, value), run, len);
        return;
    }
    let whole = m.whole.as_ref();
    let Some(part) = whole.map(|w| w.part).or(m.faces.first().map(|f| f.part)) else { return };
    let e = off(part);
    match what {
        Show::Area => {
            // (The surface itself is lit, as part of the model.)
            let at = m.faces.first().map(|f| f.centroid).or(whole.map(|w| w.places.first().copied().filter(|_| w.count > 1).unwrap_or((w.lo + w.hi) / 2.0)));
            let mut on: Vec<Vec3> = m.faces.first().map_or(vec![], |f| f.outline.iter().flatten().copied().collect());
            on.extend(whole.filter(|w| w.count == 1).iter().flat_map(|w| w.shell.points()));
            if let Some(q) = at.and_then(|c| to(c + e)) {
                beside(dims, q, on.into_iter().filter_map(|v| to(v + e)), value);
            }
        }
        Show::Perimeter => {
            let Some(f) = m.faces.first() else { return };
            let mut low: Option<Pos2> = None;
            for r in runs(&f.outline) {
                let full: f32 = r.windows(2).map(|w| w[0].distance(w[1])).sum();
                let mut left = full * run;
                for w in r.windows(2) {
                    let l = w[0].distance(w[1]);
                    if left <= 0.0 {
                        break;
                    }
                    let end = w[0].lerp(w[1], (left / l.max(1e-6)).min(1.0));
                    left -= l;
                    if let (Some(a), Some(b)) = (to(w[0] + e), to(end + e)) {
                        dims.line(a, b, 3.0);
                        dims.p.circle_filled(b, 1.5, ORANGE);
                    }
                    // (On the edge that is lower left, at its middle.)
                    if let Some(q) = to((w[0] + w[1]) / 2.0 + e)
                        && low.is_none_or(|at| q.y - q.x * 0.5 > at.y - at.x * 0.5)
                    {
                        low = Some(q);
                    }
                }
            }
            if let (Some(q), Some(c)) = (low, to(f.centroid + e)) {
                let out = (q - c).normalized();
                dims.tag(q + vec2(out.x * 44.0, out.y * 22.0), value);
            }
        }
        Show::Count => {
            // One after the other, each still coming in as the next one starts.
            let n = whole.map_or(0, |w| w.places.len()).min(99);
            for (i, c) in whole.iter().flat_map(|w| &w.places).enumerate().take(n) {
                let k = turn(run, i, n, 3.0);
                if let Some(q) = to(*c + e).filter(|_| k > 0.0) {
                    badge_in(dims.ui, dims.p, q, i, true, k);
                }
            }
        }
        Show::Volume => {
            let Some(shell) = whole.map(|w| &w.shell).or(m.solid.as_ref().map(|s| &s.1)) else { return };
            shell.draw(dims, cam, to, e, run);
            // (Of several, by the first.)
            let first = whole.filter(|w| w.count > 1).map(|w| w.first);
            let on: Vec<Vec3> = shell.points().filter(|v| first.is_none_or(|(lo, hi)| (v.cmpge(lo - 0.01) & v.cmple(hi + 0.01)).all())).collect();
            let (lo, hi) = on.iter().fold((Vec3::MAX, Vec3::MIN), |(lo, hi), v| (lo.min(*v), hi.max(*v)));
            if let Some(q) = to((lo + hi) / 2.0 + e).filter(|_| !on.is_empty()) {
                beside(dims, q, on.into_iter().filter_map(|v| to(v + e)), value);
            }
        }
        // (The rest are dimensions, which `draw_measure` has.)
        _ => {}
    }
}

/// How far along the `i`th of `n` is when all of them are `run` of the way, each taking as long as
/// `over` of them take to start.
fn turn(run: f32, i: usize, n: usize, over: f32) -> f32 {
    ((run * (n as f32 - 1.0 + over) - i as f32) / over).clamp(0.0, 1.0)
}

/// The value at `at`, in the middle of what is `on` the screen; or over it, where it would cover it.
fn beside(dims: &Dims, at: Pos2, on: impl Iterator<Item = Pos2>, value: &str) {
    let r = on.fold(egui::Rect::NOTHING, |r, q| r.union(egui::Rect::from_min_max(q, q)));
    let roomy = r.width() > 150.0 && r.height() > 50.0;
    dims.tag(if roomy || !r.is_finite() { at } else { pos2(r.center().x, r.top() - 20.0) }, value);
}

fn between(dims: &Dims, to: &dyn Fn(Vec3) -> Option<Pos2>, (a, b): (&FaceGeo, &FaceGeo), pair: &Pair, (ea, eb): (Vec3, Vec3), (what, value): (Show, &str), run: f32, len: &dyn Fn(f32) -> String) {
    let line = |x: Vec3, y: Vec3, text: &str, run: f32| {
        if let (Some(x), Some(y)) = (to(x), to(y)) {
            dims.dimension_run(x, y, text, run);
        }
    };
    let (ca, cb) = (a.centroid + ea, b.centroid + eb);
    match what {
        Show::Nearest => line(pair.min.1 + ea, pair.min.2 + eb, value, run),
        Show::Centers => line(ca, cb, value, run),
        Show::Offset => {
            // From one to the other, along each axis in turn.
            let n = (0..3).filter(|i| pair.delta[*i].abs() > 5e-3).count();
            let (mut at, mut k) = (ca, 0);
            for (i, name) in ["X", "Y", "Z"].into_iter().enumerate() {
                let mut next = at;
                next[i] = cb[i];
                if pair.delta[i].abs() > 5e-3 {
                    let run = turn(run, k, n, 1.0);
                    if run > 0.0 {
                        line(at, next, &format!("{name} {}", len(pair.delta[i])), run);
                    }
                    k += 1;
                }
                at = next;
            }
        }
        Show::Angle => match (a.normal, b.normal, a.axis, b.axis, pair.angle) {
            (Some(_), Some(_), _, _, None) => {
                // Parallel, as geometry marks it: a line on each, with an arrowhead midway.
                let side = |f: &FaceGeo| f.rect.map(|(_, u, v)| if u.length() > v.length() { u } else { v });
                let Some(u) = side(a).or(side(b)) else { return };
                for c in [ca, cb] {
                    if let (Some(x), Some(y)) = (to(c - u * 0.36), to(c + u * 0.36)) {
                        dims.line(x, x + (y - x) * run, 1.5);
                        dims.arrow(x + (y - x) * run.min(0.72), (y - x).normalized());
                    }
                }
                if let (Some(x), Some(y)) = (to(ca), to(cb)) {
                    dims.tag(x + (y - x) / 2.0, value);
                }
            }
            (Some(n1), Some(n2), _, _, Some(deg)) => {
                if let Some((p, x, y, far)) = corner((n1, ca), (n2, cb), deg) {
                    arc(dims, to, p, (x, y), far * 0.5, value, run);
                }
            }
            (_, _, Some((p, d1)), Some((_, d2)), Some(_)) => {
                let d2 = if d1.dot(d2) < 0.0 { -d2 } else { d2 };
                let far = pair.delta.length().max(a.radius.unwrap_or(1.0) * 4.0);
                arc(dims, to, p + ea, (d1, d2), far * 0.4, value, run);
            }
            _ => {}
        },
        _ => {}
    }
}

/// Where two planes (each by the way it looks and a point on it) meet, beside those points; the
/// ways from there that are `deg` apart, one along each; and how far off the nearer point is.
fn corner((n1, a): (Vec3, Vec3), (n2, b): (Vec3, Vec3), deg: f32) -> Option<(Vec3, Vec3, Vec3, f32)> {
    let c = n1.dot(n2);
    let along = n1.cross(n2).normalize_or_zero();
    if along == Vec3::ZERO {
        return None;
    }
    let m = (a + b) / 2.0;
    let (r1, r2) = (n1.dot(a - m), n2.dot(b - m));
    let p = m + n1 * ((r1 - c * r2) / (1.0 - c * c)) + n2 * ((r2 - c * r1) / (1.0 - c * c));
    let toward = |q: Vec3, n: Vec3| {
        let d = q - p;
        let d = d - along * d.dot(along);
        if d.length() > 1e-3 { (d.normalize(), d.length()) } else { (along.cross(n), f32::MAX) }
    };
    let ((x, la), (y, lb)) = (toward(a, n1), toward(b, n2));
    // (On from the corner, where between the faces themselves it is what is left of 180°.)
    let x = if (x.dot(y).clamp(-1.0, 1.0).acos().to_degrees() - deg).abs() < 0.5 { x } else { -x };
    let far = la.min(lb);
    Some((p, x, y, if far == f32::MAX { 10.0 } else { far }))
}

fn arc(dims: &Dims, to: &dyn Fn(Vec3) -> Option<Pos2>, p: Vec3, (x, y): (Vec3, Vec3), r: f32, value: &str, run: f32) {
    for d in [x, y] {
        if let (Some(a), Some(b)) = (to(p), to(p + d * r * 1.3)) {
            dims.line(a, b, 1.2);
        }
    }
    let full = x.dot(y).clamp(-1.0, 1.0).acos();
    let w = (y - x * x.dot(y)).normalize_or_zero();
    let at = |k: f32| to(p + (x * (full * k).cos() + w * (full * k).sin()) * r);
    const STEPS: usize = 32;
    for i in 0..STEPS {
        // (From one side round to the other.)
        if let (Some(a), Some(b)) = (at(run * i as f32 / STEPS as f32), at(run * (i + 1) as f32 / STEPS as f32)) {
            dims.line(a, b, 2.0);
        }
    }
    if let (Some(q), Some(o)) = (at(0.5), to(p)) {
        let out = (q - o).normalized();
        dims.tag(pos2(q.x + out.x * 34.0, q.y + out.y * 20.0), value);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use glam::vec3;

    #[test]
    fn runs_join_end_to_end() {
        let (a, b, c, d) = (vec3(0.0, 0.0, 0.0), vec3(1.0, 0.0, 0.0), vec3(1.0, 1.0, 0.0), vec3(5.0, 0.0, 0.0));
        let r = runs(&[[b, c], [a, b], [c, a], [d, a + d]]);
        assert_eq!((r.len(), r[0].len()), (2, 4), "{r:?}");
        assert_eq!(r[0][0], r[0][3]);
    }

    #[test]
    fn a_shell_is_closed_and_looks_out_of_what_it_fills() {
        // A box without its top, and the same turned inside out, as a pocket is.
        let v = |i: usize| vec3((i & 1) as f32, (i >> 1 & 1) as f32, (i >> 2 & 1) as f32) * 10.0;
        let quads = [[0, 2, 3, 1], [0, 1, 5, 4], [1, 3, 7, 5], [3, 2, 6, 7], [2, 0, 4, 6]];
        let tris = |flip: bool| {
            quads.iter().enumerate().flat_map(move |(f, q)| [[q[0], q[1], q[2]], [q[0], q[2], q[3]]].map(|t| (if flip { [v(t[2]), v(t[1]), v(t[0])] } else { t.map(v) }, f as u32))).collect::<Vec<_>>()
        };
        for flip in [false, true] {
            let s = Shell::new(tris(flip).into_iter());
            assert_eq!(s.tris.len(), 14, "four more close it");
            assert!(s.tris.iter().all(|(t, n)| n.dot((t[0] + t[1] + t[2]) / 3.0 - Vec3::splat(5.0)) > 0.0), "flip {flip}");
            assert_eq!(s.edges.iter().filter(|e| e.2).count(), 12);
        }
    }

    #[test]
    fn a_volume_fills_from_the_bottom_up() {
        // A triangle cut half way up leaves what is under it.
        let t = [vec3(0.0, 0.0, 0.0), vec3(4.0, 0.0, 0.0), vec3(0.0, 0.0, 4.0)];
        let at = |z: f32| (Vec3::Z, z);
        assert_eq!((under(&t, at(2.0)).len(), under(&t, at(9.0)).len(), under(&t, at(-1.0)).len()), (4, 3, 0));
        assert!(cut(&t, at(2.0)).is_some_and(|[a, b]| (a.distance(b) - 2.0).abs() < 1e-5) && cut(&t, at(9.0)).is_none());
        // The surface of it: a square with a slanted one out of its middle, in any order.
        let ring = |c: [(f32, f32); 4]| (0..4).map(move |i| [Vec2::from(c[i]), Vec2::from(c[(i + 1) % 4])]);
        let mut lines: Vec<[Vec2; 2]> = ring([(0.0, 0.0), (10.0, 0.0), (10.0, 10.0), (0.0, 10.0)]).chain(ring([(5.0, 3.0), (7.0, 5.0), (5.0, 7.0), (3.0, 5.0)])).collect();
        lines.reverse();
        let area: f32 = held(&lines).iter().map(|q| (0..4).map(|i| q[i].perp_dot(q[(i + 1) % 4])).sum::<f32>().abs() / 2.0).sum();
        assert!((area - 92.0).abs() < 1e-3, "{area}");
    }

    #[test]
    fn each_has_its_turn() {
        // One by one, or one still going as the next starts; all of them there at the end.
        assert_eq!([0, 1, 2].map(|i| turn(0.5, i, 3, 1.0)), [1.0, 0.5, 0.0]);
        assert!(turn(0.5, 0, 4, 3.0) > turn(0.5, 1, 4, 3.0) && turn(0.5, 1, 4, 3.0) > 0.0);
        assert!((0..4).all(|i| turn(1.0, i, 4, 3.0) == 1.0) && turn(1.0, 0, 1, 1.0) == 1.0);
    }

    #[test]
    fn an_angle_stands_where_its_sides_meet() {
        // The front and the top of a box.
        let (p, x, y, far) = corner((-Vec3::Y, vec3(0.0, -5.0, -2.0)), (Vec3::Z, vec3(0.0, 0.0, 0.0)), 90.0).unwrap();
        assert!(p.distance(vec3(0.0, -5.0, 0.0)) < 1e-4 && x.dot(y).abs() < 1e-4 && (far - 2.0).abs() < 1e-4, "{p} {x} {y} {far}");
        // A slope 30° off the level: the angle between the ways they look.
        let n = vec3(0.0, -0.5, 0.75f32.sqrt());
        let (_, x, y, _) = corner((n, vec3(0.0, -4.0, -4.0 / 3f32.sqrt())), (Vec3::Z, vec3(0.0, 4.0, 0.0)), 30.0).unwrap();
        assert!((x.dot(y).acos().to_degrees() - 30.0).abs() < 0.1, "{}", x.dot(y).acos().to_degrees());
    }
}
