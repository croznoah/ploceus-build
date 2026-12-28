//! A mesh as a solid. Triangles that lie in one plane become one face, and bands of narrow
//! facets round an axis the cylinder or cone they were made from: a hole in an STL is a hole
//! again. The faces go through the STEP reader like any other file's; where it does not take
//! them, the solid is made of the flat facets as they are.

use super::p21::P21;
use crate::topo::Body;
use crate::{FaultKind, KernelError};
use ploceus_geom::math::Math;
use ploceus_geom::{Frame, Vec3, v3};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::f64::consts::{PI, TAU};

/// One object of a mesh file.
#[derive(Clone, Default)]
pub struct Soup {
    pub name: String,
    pub colour: Option<[f64; 3]>,
    pub points: Vec<Vec3>,
    pub tris: Vec<[u32; 3]>,
}

/// More faces than this, and booleans, blends and drawings of the solid take minutes.
pub const MOST_FACES: usize = 12_000;
/// Facets of a round face turn by this much at most from one to the next: a polygon of fewer
/// sides (a nut, a knob) is meant to have them.
const TURN: f64 = 25.0 * PI / 180.0;
/// Facets in a row that make part of a round face.
const FEWEST: usize = 4;

type R<T> = Result<T, KernelError>;

fn refuse<T>(m: impl Into<String>, hint: &str) -> R<T> {
    Err(KernelError::new(m).kind(FaultKind::NoSolids).hint(hint))
}

/// A closed surface: its triangles counter-clockwise seen from outside, and across each side
/// (from corner k to the next) the triangle there and which of its sides that is.
#[derive(Clone)]
struct Closed {
    pts: Vec<Vec3>,
    tris: Vec<[usize; 3]>,
    across: Vec<[(usize, usize); 3]>,
}

impl Closed {
    fn at(&self, t: usize, k: usize) -> Vec3 {
        self.pts[self.tris[t][k % 3]]
    }
    /// Twice its area, along its normal.
    fn cross(&self, t: usize) -> Vec3 {
        (self.at(t, 1) - self.at(t, 0)).cross(self.at(t, 2) - self.at(t, 0))
    }
    fn volume(&self) -> f64 {
        (0..self.tris.len()).map(|t| self.at(t, 0).dot(self.at(t, 1).cross(self.at(t, 2)))).sum::<f64>() / 6.0
    }
    fn bounds(&self) -> (Vec3, Vec3) {
        let mut b = (v3(f64::MAX, f64::MAX, f64::MAX), v3(f64::MIN, f64::MIN, f64::MIN));
        for t in &self.tris {
            for &i in t {
                b = (b.0.min(self.pts[i]), b.1.max(self.pts[i]));
            }
        }
        b
    }
    fn turn_over(&mut self) {
        for t in 0..self.tris.len() {
            self.tris[t].swap(1, 2);
            // Sides 0 and 2 change places, and so do the sides they meet.
            self.across[t].swap(0, 2);
            for a in &mut self.across[t] {
                a.1 = 2 - a.1;
            }
        }
    }
    /// Whether a point is inside, by the turns of the surface about it.
    fn holds(&self, p: Vec3) -> bool {
        let mut w = 0.0;
        for t in 0..self.tris.len() {
            let (a, b, c) = (self.at(t, 0) - p, self.at(t, 1) - p, self.at(t, 2) - p);
            let (la, lb, lc) = (a.length(), b.length(), c.length());
            w += 2.0 * a.dot(b.cross(c)).datan2(la * lb * lc + a.dot(b) * lc + b.dot(c) * la + c.dot(a) * lb);
        }
        w.abs() > TAU
    }
}

/// The solids of a mesh, and what was mended or made of it.
pub fn solids(m: &Soup) -> R<(Vec<Body>, Vec<String>)> {
    crate::budget::guard("reading a mesh")?;
    if m.tris.is_empty() {
        return refuse("the mesh has no triangles in it", "export it again");
    }
    if m.points.iter().any(|p| !(p.x.is_finite() && p.y.is_finite() && p.z.is_finite())) || m.tris.iter().flatten().any(|&i| i as usize >= m.points.len()) {
        return Err(KernelError::new("the mesh has corners that are not there").kind(FaultKind::Unreadable));
    }
    let (lo, hi) = m.points.iter().fold((m.points[0], m.points[0]), |b, p| (b.0.min(*p), b.1.max(*p)));
    let size = (hi - lo).length();
    if size < 1e-9 {
        return refuse("the mesh has no size", "check the units it was exported in");
    }
    // Single precision, and six digits in text, of numbers as large as the mesh's.
    let far = lo.length().max(hi.length());
    let tol = (far * 3e-7).max(size * 1e-6).max(1e-6);
    let mut notes = vec![];
    let shells = close(m, size, tol, &mut notes)?;
    let groups = nested(shells);
    let done = crate::par::map(&groups, |g| solid(g, tol));
    let mut out = vec![];
    let (mut round, mut faces) = (0, 0);
    for d in done {
        let (b, n) = d?;
        round += n;
        faces += b.faces.len();
        out.push(b);
    }
    let n = m.tris.len();
    notes.insert(0, format!("a mesh of {n} triangles read as {faces} faces{}", if round > 0 { format!(", {round} of them round again (cylinders and cones)") } else { String::new() }));
    Ok((out, notes))
}

// ------------------------------------------------------------------ closing it up

/// Corners at one place (within `tol`) as one.
fn weld(points: &[Vec3], tol: f64) -> (Vec<Vec3>, Vec<usize>) {
    let cell = tol * 4.0;
    let key = |p: Vec3| [p.x, p.y, p.z].map(|x| (x / cell).floor() as i64);
    let mut grid: HashMap<[i64; 3], Vec<usize>> = HashMap::with_capacity(points.len());
    let (mut out, mut of): (Vec<Vec3>, Vec<usize>) = (vec![], Vec::with_capacity(points.len()));
    for p in points {
        let k = key(*p);
        let near = |x: f64, k: i64| {
            let f = x / cell - k as f64;
            if f < 0.25 { -1..=0 } else if f > 0.75 { 0..=1 } else { 0..=0 }
        };
        let mut found = None;
        'look: for dx in near(p.x, k[0]) {
            for dy in near(p.y, k[1]) {
                for dz in near(p.z, k[2]) {
                    if let Some(&i) = grid.get(&[k[0] + dx, k[1] + dy, k[2] + dz]).and_then(|l| l.iter().find(|&&i: &&usize| out[i].distance(*p) <= tol)) {
                        found = Some(i);
                        break 'look;
                    }
                }
            }
        }
        of.push(found.unwrap_or_else(|| {
            out.push(*p);
            grid.entry(k).or_default().push(out.len() - 1);
            out.len() - 1
        }));
    }
    (out, of)
}

/// The triangles at each side, by its corners (the lower first): the triangle, which of its
/// sides, and whether it runs from the lower to the higher.
type Sides = BTreeMap<(usize, usize), Vec<(usize, usize, bool)>>;

fn sides(tris: &[[usize; 3]]) -> Sides {
    let mut s = Sides::new();
    for (t, c) in tris.iter().enumerate() {
        for k in 0..3 {
            let (a, b) = (c[k], c[(k + 1) % 3]);
            s.entry((a.min(b), a.max(b))).or_default().push((t, k, a < b));
        }
    }
    s
}

/// Triangles without the ones of no area to speak of, and each once: two back to back are
/// a wall of no thickness and go too.
fn tidy(tris: impl Iterator<Item = [usize; 3]>) -> Vec<[usize; 3]> {
    let mut seen: HashMap<[usize; 3], (usize, i32)> = HashMap::new();
    let mut all = vec![];
    for t in tris {
        if t[0] == t[1] || t[1] == t[2] || t[2] == t[0] {
            continue;
        }
        let k = (0..3).min_by_key(|&k| t[k]).unwrap();
        let r = [t[k], t[(k + 1) % 3], t[(k + 2) % 3]];
        let (key, way) = if r[1] < r[2] { (r, 1) } else { ([r[0], r[2], r[1]], -1) };
        let e = seen.entry(key).or_insert((all.len(), 0));
        e.1 += way;
        all.push((r, key));
    }
    all.iter().enumerate().filter(|(i, (_, key))| seen[key].0 == *i && seen[key].1 != 0).map(|(_, (r, key))| if (seen[key].1 > 0) == (r == key) { *r } else { [r[0], r[2], r[1]] }).collect()
}

/// Corners that lie on another triangle's open side: the triangle split there.
fn split_at_corners(pts: &[Vec3], tris: &mut Vec<[usize; 3]>, tol: f64) -> usize {
    let mut n = 0;
    for _ in 0..8 {
        let open: Vec<(usize, usize)> = sides(tris).values().filter(|u| u.len() == 1).map(|u| (u[0].0, u[0].1)).collect();
        if open.is_empty() || open.len() > 20_000 {
            break;
        }
        let mut loose: Vec<usize> = open.iter().flat_map(|&(t, k)| [tris[t][k], tris[t][(k + 1) % 3]]).collect();
        loose.sort_unstable_by(|a, b| pts[*a].x.total_cmp(&pts[*b].x).then(a.cmp(b)));
        loose.dedup();
        let mut cut: BTreeMap<usize, (usize, usize)> = BTreeMap::new();
        for (t, k) in open {
            if cut.contains_key(&t) {
                continue;
            }
            let (a, b) = (tris[t][k], tris[t][(k + 1) % 3]);
            let (p, q) = (pts[a], pts[b]);
            let (d, l) = ((q - p).normalized(), p.distance(q));
            let from = loose.partition_point(|&v| pts[v].x < p.x.min(q.x) - tol);
            let on = loose[from..].iter().take_while(|&&v| pts[v].x <= p.x.max(q.x) + tol).copied().find(|&v| {
                let s = (pts[v] - p).dot(d);
                !tris[t].contains(&v) && s > tol && s < l - tol && pts[v].distance(p + d * s) <= tol
            });
            if let Some(v) = on {
                cut.insert(t, (k, v));
            }
        }
        if cut.is_empty() {
            break;
        }
        n += cut.len();
        for (t, (k, v)) in cut {
            let [a, b, c] = [tris[t][k], tris[t][(k + 1) % 3], tris[t][(k + 2) % 3]];
            tris[t] = [a, v, c];
            tris.push([v, b, c]);
        }
    }
    n
}

/// Triangles that fill a flat outline (counter-clockwise about `n`), by cutting off its ears.
fn fill(pts: &[Vec3], outline: &[usize], n: Vec3) -> Option<Vec<[usize; 3]>> {
    let mut left = outline.to_vec();
    let mut out = vec![];
    while left.len() > 3 {
        let m = left.len();
        let ear = (0..m).find(|&i| {
            let [a, b, c] = [left[(i + m - 1) % m], left[i], left[(i + 1) % m]].map(|i| pts[i]);
            let side = |p: Vec3, q: Vec3, r: Vec3| (q - p).cross(r - p).dot(n);
            side(a, b, c) > 0.0 && !left.iter().any(|&j| {
                let p = pts[j];
                p != a && p != b && p != c && side(a, b, p) >= 0.0 && side(b, c, p) >= 0.0 && side(c, a, p) >= 0.0
            })
        })?;
        out.push([left[(ear + m - 1) % m], left[ear], left[(ear + 1) % m]]);
        left.remove(ear);
    }
    out.push([left[0], left[1], left[2]]);
    Some(out)
}

/// Flat holes in the surface closed, and how many.
fn close_holes(pts: &[Vec3], tris: &mut Vec<[usize; 3]>, size: f64) -> usize {
    let mut next: BTreeMap<usize, usize> = BTreeMap::new();
    for (t, k) in sides(tris).values().filter(|u| u.len() == 1).map(|u| (u[0].0, u[0].1)) {
        // The hole's own edge runs the other way.
        next.insert(tris[t][(k + 1) % 3], tris[t][k]);
    }
    let mut n = 0;
    while let Some((&start, _)) = next.iter().next() {
        let mut lp = vec![start];
        let mut at = next.remove(&start);
        while let Some(v) = at.filter(|v| *v != start) {
            lp.push(v);
            at = next.remove(&v);
        }
        if at != Some(start) || lp.len() < 3 {
            continue;
        }
        let mut nrm = Vec3::ZERO;
        for i in 0..lp.len() {
            nrm = nrm + (pts[lp[i]] - pts[lp[0]]).cross(pts[lp[(i + 1) % lp.len()]] - pts[lp[0]]);
        }
        let Some(nrm) = nrm.try_normalized() else { continue };
        let mean = lp.iter().fold(Vec3::ZERO, |s, i| s + pts[*i]) * (1.0 / lp.len() as f64);
        if lp.iter().any(|i| (pts[*i] - mean).dot(nrm).abs() > 1e-3 * size) {
            continue;
        }
        if let Some(f) = fill(pts, &lp, nrm) {
            tris.extend(f);
            n += 1;
        }
    }
    n
}

/// The mesh as closed surfaces, each in one piece.
fn close(m: &Soup, size: f64, tol: f64, notes: &mut Vec<String>) -> R<Vec<Closed>> {
    // Corners joined as close as the file's own precision, and further apart only for gaps.
    let mut best: Option<(usize, Vec<Vec3>, Vec<[usize; 3]>, f64)> = None;
    for t in [tol, tol * 10.0, size * 1e-4] {
        let (pts, of) = weld(&m.points, t);
        let tris = tidy(m.tris.iter().map(|c| c.map(|i| of[i as usize])));
        let open = sides(&tris).values().filter(|u| u.len() == 1).count();
        if best.as_ref().is_none_or(|b| open < b.0) {
            best = Some((open, pts, tris, t));
        }
        if open == 0 {
            break;
        }
    }
    let Some((mut open, pts, mut tris, joined)) = best else { return refuse("the mesh has no triangles in it", "export it again") };
    if joined > tol {
        notes.push(format!("corners up to {joined:.0e} mm apart joined"));
    }
    if open > 0 {
        let n = split_at_corners(&pts, &mut tris, joined.max(size * 1e-6));
        if n > 0 {
            notes.push(format!("{n} triangles split where a corner of the next one lies on their side"));
        }
        let n = close_holes(&pts, &mut tris, size);
        if n > 0 {
            notes.push(format!("{n} hole{} in the surface closed with a flat face", if n == 1 { "" } else { "s" }));
        }
        let left: Vec<(usize, usize)> = sides(&tris).values().filter(|u| u.len() == 1).map(|u| (u[0].0, u[0].1)).collect();
        open = left.len();
        if open > 0 {
            let p = pts[tris[left[0].0][left[0].1]];
            return refuse(
                format!("the mesh is not closed: {open} sides have a triangle on one side only, the first near ({:.1}, {:.1}, {:.1})", p.x, p.y, p.z),
                "repair it in the program it is from (or a slicer), or export the part as STEP",
            );
        }
    }
    let by_side = sides(&tris);
    // Neighbours that agree which side is out: turned over from the first of each piece.
    let mut turned = vec![None; tris.len()];
    let mut flips = 0;
    let uses: Vec<[&Vec<(usize, usize, bool)>; 3]> = tris.iter().map(|c| [0, 1, 2].map(|k| &by_side[&(c[k].min(c[(k + 1) % 3]), c[k].max(c[(k + 1) % 3]))])).collect();
    for s in 0..tris.len() {
        if turned[s].is_some() {
            continue;
        }
        turned[s] = Some(false);
        let (mut stack, mut piece) = (vec![s], vec![]);
        while let Some(t) = stack.pop() {
            piece.push(t);
            for k in 0..3 {
                let [a, b] = uses[t][k].as_slice() else { continue };
                let (me, other) = if a.0 == t { (a, b) } else { (b, a) };
                if turned[other.0].is_none() {
                    turned[other.0] = Some(turned[t].unwrap() ^ (me.2 == other.2));
                    stack.push(other.0);
                }
            }
        }
        // (Most of them as they were written.)
        let n = piece.iter().filter(|t| turned[**t] == Some(true)).count();
        if n * 2 > piece.len() {
            piece.iter().for_each(|t| turned[*t] = turned[*t].map(|x| !x));
        }
        flips += n.min(piece.len() - n);
    }
    if flips > 0 {
        notes.push(format!("{flips} triangles turned over to face out like their neighbours"));
    }
    for (t, f) in turned.iter().enumerate() {
        if *f == Some(true) {
            tris[t].swap(1, 2);
        }
    }
    // Which triangle is across each side. Where several meet at one (solids that touch along
    // it), the ones with nothing but the solid between them.
    let mut across = vec![[(usize::MAX, 0); 3]; tris.len()];
    for ((a, b), u) in sides(&tris) {
        let mut pair = |x: (usize, usize, bool), y: (usize, usize, bool)| {
            across[x.0][x.1] = (y.0, y.1);
            across[y.0][y.1] = (x.0, x.1);
        };
        let up: Vec<_> = u.iter().filter(|x| x.2).copied().collect();
        if up.len() * 2 != u.len() {
            let p = pts[a];
            return refuse(
                format!("the mesh is not one closed surface: at ({:.1}, {:.1}, {:.1}) its sides do not pair up", p.x, p.y, p.z),
                "repair it in the program it is from (or a slicer), or export the part as STEP",
            );
        }
        if let [x, y] = u.as_slice() {
            pair(*x, *y);
            continue;
        }
        let z = (pts[b] - pts[a]).normalized();
        let x = z.any_perpendicular();
        let y = z.cross(x);
        let angle = |t: usize| {
            let c = tris[t].iter().copied().find(|c| *c != a && *c != b).unwrap();
            let d = pts[c] - pts[a];
            d.dot(y).datan2(d.dot(x))
        };
        let mut down: Vec<(f64, (usize, usize, bool))> = u.iter().filter(|x| !x.2).map(|x| (angle(x.0), *x)).collect();
        for x in up {
            // A side running up has its solid on the left: at smaller angles about it.
            let at = angle(x.0);
            let (i, _) = down.iter().enumerate().min_by(|p, q| (at - p.1.0).rem_euclid(TAU).total_cmp(&(at - q.1.0).rem_euclid(TAU))).unwrap();
            pair(x, down.remove(i).1);
        }
    }
    // Corners of their own for surfaces that only touch at one.
    let mut root: Vec<usize> = (0..tris.len() * 3).collect();
    fn find(r: &mut [usize], mut x: usize) -> usize {
        while r[x] != x {
            r[x] = r[r[x]];
            x = r[x];
        }
        x
    }
    let mut piece: Vec<usize> = (0..tris.len()).collect();
    for t in 0..tris.len() {
        for k in 0..3 {
            let (o, j) = across[t][k];
            for (x, y) in [(t * 3 + k, o * 3 + (j + 1) % 3), (t * 3 + (k + 1) % 3, o * 3 + j)] {
                let (x, y) = (find(&mut root, x), find(&mut root, y));
                root[x.max(y)] = x.min(y);
            }
            let (x, y) = (find(&mut piece, t), find(&mut piece, o));
            piece[x.max(y)] = x.min(y);
        }
    }
    let mut out: BTreeMap<usize, Closed> = BTreeMap::new();
    let mut place = vec![0; tris.len()];
    let mut corner: HashMap<usize, usize> = HashMap::new();
    for t in 0..tris.len() {
        let c = out.entry(find(&mut piece, t)).or_insert_with(|| Closed { pts: vec![], tris: vec![], across: vec![] });
        place[t] = c.tris.len();
        let ids = [0, 1, 2].map(|k| {
            *corner.entry(find(&mut root, t * 3 + k)).or_insert_with(|| {
                c.pts.push(pts[tris[t][k]]);
                c.pts.len() - 1
            })
        });
        c.tris.push(ids);
        c.across.push(across[t]);
    }
    for c in out.values_mut() {
        for a in c.across.iter_mut().flatten() {
            a.0 = place[a.0];
        }
    }
    // (Specks: a few stray triangles with next to nothing in them.)
    let all: Vec<Closed> = out.into_values().collect();
    let most = all.iter().map(|c| c.volume().abs()).fold(0.0, f64::max);
    let n = all.len();
    let kept: Vec<Closed> = all.into_iter().filter(|c| c.volume().abs() > 1e-9 * most.max(1e-9)).collect();
    if kept.is_empty() {
        return refuse("the mesh has nothing inside it", "export it again as a solid");
    }
    if kept.len() < n {
        notes.push(format!("{} specks with nothing inside left out", n - kept.len()));
    }
    Ok(kept)
}

/// Each solid with the hollows inside it.
fn nested(mut shells: Vec<Closed>) -> Vec<Vec<Closed>> {
    let boxes: Vec<_> = shells.iter().map(Closed::bounds).collect();
    let volumes: Vec<f64> = shells.iter().map(Closed::volume).collect();
    let within = |i: usize, j: usize| {
        let (a, b) = (&boxes[i], &boxes[j]);
        i != j && volumes[i].abs() < volumes[j].abs() && a.0.x >= b.0.x && a.0.y >= b.0.y && a.0.z >= b.0.z && a.1.x <= b.1.x && a.1.y <= b.1.y && a.1.z <= b.1.z
    };
    // The smallest one each is in.
    let inside: Vec<Option<usize>> = (0..shells.len())
        .map(|i| {
            let t = (shells[i].at(0, 0) + shells[i].at(0, 1) + shells[i].at(0, 2)) * (1.0 / 3.0);
            (0..shells.len()).filter(|&j| within(i, j) && shells[j].holds(t)).min_by(|a, b| volumes[*a].abs().total_cmp(&volumes[*b].abs()))
        })
        .collect();
    let mut hollow = vec![false; shells.len()];
    for i in 0..shells.len() {
        // Inside another and wound the other way: a hollow of it.
        hollow[i] = inside[i].is_some_and(|j| (volumes[i] < 0.0) != (volumes[j] < 0.0) && !hollow[j]);
        if hollow[i] == (volumes[i] > 0.0) {
            shells[i].turn_over();
        }
    }
    let mut out: Vec<(usize, Vec<Closed>)> = vec![];
    for i in 0..shells.len() {
        if !hollow[i] {
            out.push((i, vec![shells[i].clone()]));
        }
    }
    for i in 0..shells.len() {
        if hollow[i]
            && let Some(g) = out.iter_mut().find(|g| Some(g.0) == inside[i])
        {
            g.1.push(shells[i].clone());
        }
    }
    out.into_iter().map(|g| g.1).collect()
}

// ------------------------------------------------------------------ its faces

#[derive(Clone, Copy, Debug)]
struct Plane {
    n: Vec3,
    d: f64,
}

/// A band round an axis: from radius `r[0]` at the frame's origin to `r[1]` a height `h` up its z.
#[derive(Clone, Debug)]
struct Band {
    f: Frame,
    h: f64,
    r: [f64; 2],
    /// The solid is round the outside of it.
    hole: bool,
}

impl Band {
    /// Which rim a point is on.
    fn rim(&self, p: Vec3, tol: f64) -> Option<usize> {
        let l = self.f.to_local(p);
        let r = (l.x * l.x + l.y * l.y).sqrt();
        [(0.0, self.r[0]), (self.h, self.r[1])].iter().position(|(z, q)| (l.z - z).abs() <= tol && (r - q).abs() <= tol)
    }
    fn centre(&self, rim: usize) -> Vec3 {
        self.f.origin + self.f.z * if rim == 0 { 0.0 } else { self.h }
    }
    /// The nearest point of a rim.
    fn on(&self, p: Vec3, rim: usize) -> Vec3 {
        let l = self.f.to_local(p);
        let r = (l.x * l.x + l.y * l.y).sqrt().max(1e-300);
        self.f.to_world(v3(l.x / r * self.r[rim], l.y / r * self.r[rim], if rim == 0 { 0.0 } else { self.h }))
    }
}

#[derive(Clone, Debug)]
enum Face {
    Flat(Plane),
    Round(Band),
}

/// An axis direction for one that is as good as along it.
fn straight(n: Vec3, off: f64) -> Vec3 {
    for a in [Vec3::X, Vec3::Y, Vec3::Z] {
        if n.cross(a).length() < off {
            return if n.dot(a) > 0.0 { a } else { -a };
        }
    }
    n
}

/// The round number a length is as good as.
fn neat(x: f64, tol: f64) -> f64 {
    for step in [0.1, 0.01, 0.001] {
        let r = (x / step).round() * step;
        if (r - x).abs() <= tol {
            // (The nearest number to it with those decimals.)
            return (r * 1000.0).round() / 1000.0;
        }
    }
    x
}

/// The triangles in faces: which one each is in, and the faces' planes.
fn flats(c: &Closed, tol: f64) -> (Vec<usize>, Vec<Plane>) {
    let n = c.tris.len();
    let cross: Vec<Vec3> = (0..n).map(|t| c.cross(t)).collect();
    // How high a triangle stands over its longest side: a sliver's normal says nothing.
    let thin: Vec<bool> = (0..n).map(|t| cross[t].length() <= 20.0 * tol * (0..3).map(|k| c.at(t, k).distance(c.at(t, k + 1))).fold(0.0, f64::max)).collect();
    let mut order: Vec<usize> = (0..n).collect();
    order.sort_by(|a, b| (thin[*a], cross[*b].length()).partial_cmp(&(thin[*b], cross[*a].length())).unwrap().then(a.cmp(b)));
    let mut of = vec![usize::MAX; n];
    let mut planes = vec![];
    for s in order {
        if of[s] != usize::MAX {
            continue;
        }
        let nrm = cross[s].try_normalized().unwrap_or(Vec3::Z);
        let d = nrm.dot(c.at(s, 0));
        let id = planes.len();
        of[s] = id;
        let (mut stack, mut sum, mut members) = (vec![s], Vec3::ZERO, vec![]);
        while let Some(t) = stack.pop() {
            sum = sum + cross[t];
            members.push(t);
            for (o, j) in c.across[t] {
                if of[o] == usize::MAX && (c.at(o, j + 2).dot(nrm) - d).abs() <= tol && (thin[o] || cross[o].normalized().dot(nrm) > 0.999) {
                    of[o] = id;
                    stack.push(o);
                }
            }
        }
        // The plane of them all, along an axis and at a round number where it as good as is.
        let far = members.iter().map(|t| c.at(*t, 0).distance(c.at(s, 0))).fold(0.0, f64::max).max(1e-9);
        let fine = straight(sum.try_normalized().unwrap_or(nrm), (tol / far).min(1e-3));
        let mean = members.iter().map(|t| (0..3).map(|k| fine.dot(c.at(*t, k))).sum::<f64>() / 3.0).sum::<f64>() / members.len() as f64;
        let fits = |p: &Plane| members.iter().all(|t| (0..3).all(|k| (p.n.dot(c.at(*t, k)) - p.d).abs() <= 2.0 * tol));
        let whole = Plane { n: fine, d: if fine.x.abs() + fine.y.abs() + fine.z.abs() == 1.0 { neat(mean, tol) } else { mean } };
        planes.push(if fits(&whole) { whole } else { Plane { n: nrm, d } });
    }
    (of, planes)
}

/// A side of a triangle.
type Half = (usize, usize);

/// Each face's boundaries: the triangles' sides along them, with the face on the left.
fn outlines(c: &Closed, of: &[usize], faces: usize) -> Vec<Vec<Vec<Half>>> {
    let mut out = vec![vec![]; faces];
    let mut seen = HashSet::new();
    let edge = |(t, k): Half| of[c.across[t][k].0] != of[t];
    for t in 0..c.tris.len() {
        for k in 0..3 {
            if !edge((t, k)) || seen.contains(&(t, k)) {
                continue;
            }
            let mut lp = vec![];
            let mut at = (t, k);
            loop {
                seen.insert(at);
                lp.push(at);
                // On round the corner, through the face's own triangles.
                at = (at.0, (at.1 + 1) % 3);
                while !edge(at) {
                    let (o, j) = c.across[at.0][at.1];
                    at = (o, (j + 1) % 3);
                }
                if at == (t, k) || seen.contains(&at) {
                    break;
                }
            }
            out[of[t]].push(lp);
        }
    }
    out
}

/// How many edges between faces meet at each corner.
fn meets(c: &Closed, of: &[usize]) -> Vec<usize> {
    let mut n = vec![0; c.pts.len()];
    for t in 0..c.tris.len() {
        for k in 0..3 {
            if of[c.across[t][k].0] != of[t] {
                n[c.tris[t][k]] += 1;
            }
        }
    }
    n
}

/// A circle through points about `axis`: its middle (at the points' mean height) and radius.
fn circle(ps: &[Vec3], axis: Vec3) -> Option<(Vec3, f64)> {
    let x = axis.any_perpendicular();
    let y = axis.cross(x);
    let o = ps.iter().fold(Vec3::ZERO, |s, p| s + *p) * (1.0 / ps.len() as f64);
    // Least squares of x^2 + y^2 = 2 a x + 2 b y + c, about the mean.
    let (mut sxx, mut sxy, mut syy, mut sxz, mut syz, mut sz) = (0.0, 0.0, 0.0, 0.0, 0.0, 0.0);
    for p in ps {
        let (u, v) = ((*p - o).dot(x), (*p - o).dot(y));
        let z = u * u + v * v;
        sxx += u * u;
        sxy += u * v;
        syy += v * v;
        sxz += u * z;
        syz += v * z;
        sz += z;
    }
    let det = sxx * syy - sxy * sxy;
    if det.abs() < 1e-12 * (sxx + syy).powi(2) {
        return None;
    }
    let (a, b) = ((sxz * syy - syz * sxy) / det / 2.0, (syz * sxx - sxz * sxy) / det / 2.0);
    Some((o + x * a + y * b, (sz / ps.len() as f64 + a * a + b * b).sqrt()))
}

/// The other bands of facets that are round faces: each with the faces that make it up.
fn bands(c: &Closed, of: &[usize], planes: &[Plane], out: &mut Vec<(Band, Vec<usize>)>, tol: f64) {
    let outs = outlines(c, of, planes.len());
    let deg = meets(c, of);
    // The faces with four corners: the corners in order, and the face across each side.
    let quad: Vec<Option<([usize; 4], [usize; 4])>> = outs
        .iter()
        .map(|o| {
            let [lp] = o.as_slice() else { return None };
            let start = lp.iter().position(|h| deg[c.tris[h.0][h.1]] > 2)?;
            let (mut v, mut f) = (vec![], vec![]);
            for i in 0..lp.len() {
                let h = lp[(start + i) % lp.len()];
                if deg[c.tris[h.0][h.1]] > 2 {
                    v.push(c.tris[h.0][h.1]);
                    f.push(of[c.across[h.0][h.1].0]);
                }
            }
            Some((v.try_into().ok()?, f.try_into().ok()?))
        })
        .collect();
    let mut taken = vec![false; planes.len()];
    out.iter().flat_map(|b| &b.1).for_each(|f| taken[*f] = true);
    for s in 0..planes.len() {
        for way in 0..2 {
            if taken[s] {
                break;
            }
            let Some((v, _)) = &quad[s] else { break };
            // The lines across the band, both ways from here: each from the first rim to the second.
            // Sides `way` and `way + 2` are those lines; between them run the rims.
            let line = |v: &[usize; 4], w: usize| (v[w], v[(w + 1) % 4]);
            let step = |from: usize, side: usize| -> Option<(usize, usize)> {
                let next = quad[from].as_ref()?.1[side];
                if next == from || taken[next] {
                    return None;
                }
                let turn = planes[from].n.dot(planes[next].n);
                if turn < TURN.dcos() || turn > 1.0 - 1e-9 {
                    return None;
                }
                // The same line, met from the other side.
                let (a, b) = line(&quad[from].as_ref()?.0, side);
                let across = &quad[next].as_ref()?.0;
                (0..4).find(|&w| line(across, w) == (b, a)).map(|w| (next, w))
            };
            let mut faces = std::collections::VecDeque::from([s]);
            // First rim, second rim.
            let (a, b) = (line(v, way), line(v, way + 2));
            let mut lines = std::collections::VecDeque::from([(a.1, a.0), b]);
            let mut round = false;
            for (side, back) in [(way + 2, false), (way, true)] {
                let mut at = (s, side);
                while let Some((next, came)) = quad[at.0].as_ref().and(step(at.0, at.1)) {
                    if faces.contains(&next) {
                        round = next == if back { *faces.back().unwrap() } else { faces[0] };
                        break;
                    }
                    let go = (came + 2) % 4;
                    let l = line(&quad[next].as_ref().unwrap().0, go);
                    if back {
                        faces.push_front(next);
                        lines.push_front((l.1, l.0));
                    } else {
                        faces.push_back(next);
                        lines.push_back(l);
                    }
                    at = (next, go);
                }
                if round {
                    break;
                }
            }
            if round {
                // (The last line is the first again.)
                lines.pop_back();
            }
            let mut from = 0;
            while from + FEWEST <= faces.len() {
                let fits = |k: usize| {
                    let all = round && k == faces.len();
                    let ls: Vec<(Vec3, Vec3)> = (from..from + k + usize::from(!all)).map(|i| lines[i % lines.len()]).map(|(a, b)| (c.pts[a], c.pts[b])).collect();
                    band(&ls, planes[faces[from]].n, all, tol)
                };
                if round {
                    if let Some(b) = fits(faces.len()) {
                        faces.iter().for_each(|f| taken[*f] = true);
                        out.push((b, faces.iter().copied().collect()));
                        break;
                    }
                }
                let Some(mut best) = fits(FEWEST) else {
                    from += 1;
                    continue;
                };
                let mut k = FEWEST;
                while from + k < faces.len() {
                    let Some(b) = fits(k + 1) else { break };
                    best = b;
                    k += 1;
                }
                let own: Vec<usize> = (from..from + k).map(|i| faces[i]).collect();
                own.iter().for_each(|f| taken[*f] = true);
                out.push((best, own));
                from += k;
            }
        }
    }
}

/// Round faces that start at a round edge of a flat one and are meshed any way at all (rings
/// of their own between the rims, as OpenCascade makes countersinks): what lies on the one
/// cone or cylinder from that edge on, up to where it ends in a circle again.
fn cuffs(c: &Closed, of: &[usize], planes: &[Plane], tol: f64) -> Vec<(Band, Vec<usize>)> {
    let near = 3.0 * tol;
    let mut found = vec![];
    let mut taken = vec![false; planes.len()];
    let mut within = vec![vec![]; planes.len()];
    of.iter().enumerate().for_each(|(t, f)| within[*f].push(t));
    for (f, loops) in outlines(c, of, planes.len()).iter().enumerate() {
        for lp in loops.iter().filter(|l| l.len() >= 12) {
            if taken[f] {
                continue;
            }
            let axis = planes[f].n;
            let ps: Vec<Vec3> = lp.iter().map(|h| c.at(h.0, h.1)).collect();
            let Some((mid, r)) = circle(&ps, axis) else { continue };
            let mid = v3(neat(mid.x, tol), neat(mid.y, tol), neat(mid.z, tol));
            let fr = Frame::from_normal(mid, axis);
            // How far up the axis and how far from it.
            let place = |p: Vec3| { let l = fr.to_local(p); (l.z, (l.x * l.x + l.y * l.y).sqrt()) };
            let chord = 2.0 * r * (TURN * 0.51).dsin();
            if ps.iter().enumerate().any(|(i, p)| (place(*p).1 - r).abs() > near || p.distance(ps[(i + 1) % ps.len()]) > chord) {
                continue;
            }
            let first: Vec<usize> = lp.iter().map(|h| c.across[h.0][h.1].0).collect();
            let Some((h, q)) = first.iter().flat_map(|t| (0..3).map(|k| place(c.at(*t, k)))).max_by(|a, b| a.0.abs().total_cmp(&b.0.abs())).filter(|x| x.0.abs() > 10.0 * tol) else { continue };
            let slope = (q - r) / h;
            let on = |t: usize| {
                let mean = (c.at(t, 0) + c.at(t, 1) + c.at(t, 2)) * (1.0 / 3.0);
                let l = fr.to_local(mean);
                let Some(n) = v3(l.x, l.y, -slope * (l.x * l.x + l.y * l.y).sqrt()).try_normalized() else { return false };
                let look = c.cross(t).try_normalized().map_or(1.0, |m| m.dot(fr.dir_to_world(n)).abs());
                look > TURN.dcos() && (0..3).all(|k| { let (z, q) = place(c.at(t, k)); z * h > -near && q > near && (q - r - slope * z).abs() <= near })
            };
            let mut own = HashSet::new();
            let mut todo: Vec<usize> = first.iter().map(|t| of[*t]).collect();
            while let Some(g) = todo.pop() {
                if g != f && !taken[g] && !own.contains(&g) && within[g].iter().all(|t| on(*t)) {
                    own.insert(g);
                    todo.extend(within[g].iter().flat_map(|t| c.across[*t].iter().map(|o| of[o.0])));
                }
            }
            // It ends at one height.
            let ends: Vec<f64> = own.iter().flat_map(|g| &within[*g]).flat_map(|&t| (0..3).filter(move |k| !own_side(c, of, t, *k, f)).map(move |k| (t, k))).filter(|(t, k)| !own.contains(&of[c.across[*t][*k].0])).flat_map(|(t, k)| [place(c.at(t, k)).0, place(c.at(t, k + 1)).0]).collect();
            let Some(top) = ends.iter().copied().max_by(|a, b| a.abs().total_cmp(&b.abs())) else { continue };
            if first.iter().any(|t| !own.contains(&of[*t])) || top.abs() < 10.0 * tol || ends.iter().any(|z| (z - top).abs() > near) {
                continue;
            }
            let t = first[0];
            let l = fr.to_local((c.at(t, 0) + c.at(t, 1) + c.at(t, 2)) * (1.0 / 3.0));
            let hole = fr.dir_to_world(v3(l.x, l.y, 0.0)).dot(c.cross(t)) < 0.0;
            let r1 = neat(2.0 * (r + slope * top), 2.0 * tol) / 2.0;
            let r0 = neat(2.0 * r, 2.0 * tol) / 2.0;
            let band = Band { f: if top < 0.0 { Frame::from_normal(mid, -axis) } else { fr }, h: neat(top.abs(), tol), r: [r0, if (r0 - r1).abs() <= near { r0 } else { r1 }], hole };
            let mut own: Vec<usize> = own.into_iter().collect();
            own.sort_unstable();
            own.iter().for_each(|g| taken[*g] = true);
            found.push((band, own));
        }
    }
    found
}

/// Whether side `k` of triangle `t` is one with face `f`.
fn own_side(c: &Closed, of: &[usize], t: usize, k: usize, f: usize) -> bool {
    of[c.across[t][k].0] == f
}

/// The band whose lines from rim to rim these are; `n` is the way its first facet looks.
fn band(lines: &[(Vec3, Vec3)], n: Vec3, all_round: bool, tol: f64) -> Option<Band> {
    let m = lines.len();
    // The axis stands on both rims. Turned about it, one line comes to the next.
    let mut axis = Vec3::ZERO;
    for i in 0..if all_round { m } else { m - 2 } {
        let (j, k) = ((i + 1) % m, (i + 2) % m);
        for p in [|l: &(Vec3, Vec3)| l.0, |l: &(Vec3, Vec3)| l.1] {
            let x = (p(&lines[j]) - p(&lines[i])).cross(p(&lines[k]) - p(&lines[j]));
            axis = axis + x;
        }
    }
    let mut axis = axis.try_normalized()?;
    let size = lines[0].0.distance(lines[m / 2].0).max(lines[0].1.distance(lines[m / 2].1)).max(1e-9);
    axis = straight(axis, (4.0 * tol / size).min(2e-3));
    let near = 3.0 * tol;
    let (p, q): (Vec<Vec3>, Vec<Vec3>) = lines.iter().copied().unzip();
    let ((c0, r0), (c1, r1)) = (circle(&p, axis)?, circle(&q, axis)?);
    let up = (c1 - c0).dot(axis);
    if up.abs() < 10.0 * tol || r0.min(r1) < 10.0 * tol {
        return None;
    }
    let axis = if up < 0.0 { -axis } else { axis };
    // (A short arc says little of where its middle is: both rims have the one the wider gives.)
    let side = (c1 - c0) - axis * up.abs();
    if side.length() > near + 0.02 * r0.min(r1) {
        return None;
    }
    let mid = if r0 >= r1 { c0 } else { c1 - axis * up.abs() };
    let mid = v3(neat(mid.x, tol), neat(mid.y, tol), neat(mid.z, tol));
    let f = Frame::from_normal(mid, axis);
    let radius = |ps: &[Vec3]| {
        let r = ps.iter().map(|p| { let l = f.to_local(*p); (l.x * l.x + l.y * l.y).sqrt() }).sum::<f64>() / m as f64;
        neat(r * 2.0, 2.0 * tol) / 2.0
    };
    let (r0, r1) = (radius(&p), radius(&q));
    let r1 = if (r0 - r1).abs() <= near { r0 } else { r1 };
    let b = Band { f, h: neat(up.abs(), tol), r: [r0, r1], hole: {
        let l = lines[0];
        let mean = (l.0 + l.1 + lines[1].0 + lines[1].1) * 0.25;
        let out = f.to_local(mean);
        f.dir_to_world(v3(out.x, out.y, 0.0)).dot(n) < 0.0
    } };
    let angle = |p: Vec3| { let l = f.to_local(p); l.y.datan2(l.x) };
    let mut sweep = 0.0;
    let mut sense = 0.0;
    for i in 0..m {
        let (p, q) = lines[i];
        if b.rim(p, near) != Some(0) || b.rim(q, near) != Some(1) {
            return None;
        }
        let twist = (angle(p) - angle(q) + PI).rem_euclid(TAU) - PI;
        if twist.abs() * r0.max(r1) > 2.0 * near + 1e-4 * r0.max(r1) {
            return None;
        }
        if i + 1 < m || all_round {
            let d = (angle(lines[(i + 1) % m].0) - angle(p) + PI).rem_euclid(TAU) - PI;
            if d.abs() > TURN * 1.02 || d * sense < 0.0 {
                return None;
            }
            sense = d;
            sweep += d.abs();
        }
    }
    (if all_round { (sweep - TAU).abs() < 1e-3 } else { sweep < TAU - 1e-3 }).then_some(b)
}

/// The solid of a surface and its hollows, and how many round faces it has.
fn solid(shells: &[Closed], tol: f64) -> R<(Body, usize)> {
    let volume: f64 = shells.iter().map(Closed::volume).sum();
    let mut last = None;
    let mut most = 0;
    for rounds in [true, false] {
        let mut p = P21::default();
        let mut ids = vec![];
        let (mut n, mut faces) = (0, 0);
        for s in shells {
            let (f, k) = shell(&mut p, s, tol, rounds)?;
            faces += f.len();
            n += k;
            ids.push(f);
        }
        if rounds {
            most = n;
        } else if most == 0 {
            // (Nothing was round: this would be the same again.)
            break;
        }
        if faces > MOST_FACES {
            return Err(KernelError::new(format!("the mesh has {faces} separate faces, more than Ploceus can work with as a solid ({MOST_FACES})")).kind(FaultKind::Unsupported)
                .hint("export the part as STEP if you can; else make the mesh coarser in the program it is from"));
        }
        p.solid(&ids);
        let made = crate::step_read::read_step(&p.text()).and_then(|i| {
            let v = crate::mass_props(&i.body).volume;
            // A round face holds a little more or less than its facets did.
            let off = if n > 0 { 0.03 } else { 1e-4 };
            if (v - volume).abs() > off * volume.abs() {
                return Err(KernelError::new(format!("the mesh holds {volume:.3} mm3, the solid made of it {v:.3} mm3")));
            }
            Ok(i.body)
        });
        match made {
            Ok(b) => return Ok((b, n)),
            Err(e) if crate::budget::spent() => return Err(e),
            Err(e) => last = Some(e),
        }
    }
    let e = last.unwrap_or_else(|| KernelError::new("the mesh has nothing inside it"));
    Err(KernelError::new(format!("the mesh does not make a sound solid: {}", e.message.trim_start_matches("solid #").trim_start_matches(|c: char| c.is_ascii_digit()).trim_start_matches(" in the STEP file ")))
        .hint("repair it in the program it is from (or a slicer), or export the part as STEP"))
}

/// A surface's faces written out, and how many of them are round.
fn shell(out: &mut P21, c: &Closed, tol: f64, rounds: bool) -> R<(Vec<u32>, usize)> {
    let (mut of, planes) = flats(c, tol);
    let near = 4.0 * tol;
    let mut faces: Vec<Face> = planes.iter().map(|p| Face::Flat(*p)).collect();
    if rounds {
        let mut found = cuffs(c, &of, &planes, tol);
        bands(c, &of, &planes, &mut found, tol);
        // A band's rims have to run along flat faces square to its axis, or another band's rim.
        loop {
            let mut band_of: HashMap<usize, usize> = HashMap::new();
            for (i, (_, fs)) in found.iter().enumerate() {
                fs.iter().for_each(|f| _ = band_of.insert(*f, i));
            }
            let mut bad = HashSet::new();
            for t in 0..c.tris.len() {
                let Some(&i) = band_of.get(&of[t]) else { continue };
                let b = &found[i].0;
                for k in 0..3 {
                    let o = of[c.across[t][k].0];
                    if band_of.get(&o) == Some(&i) || bad.contains(&i) {
                        continue;
                    }
                    let (Some(r), Some(q)) = (b.rim(c.at(t, k), near), b.rim(c.at(t, k + 1), near)) else {
                        bad.insert(i);
                        continue;
                    };
                    let fine = r != q
                        || match band_of.get(&o) {
                            Some(&j) => {
                                let a = &found[j].0;
                                (0..2).any(|s| a.centre(s).distance(b.centre(r)) <= near && (a.r[s] - b.r[r]).abs() <= near && a.f.z.cross(b.f.z).length() * b.r[r] <= near)
                            }
                            None => planes[o].n.cross(b.f.z).length() * b.r[r] <= near && (planes[o].n.dot(b.centre(r)) - planes[o].d).abs() <= near,
                        };
                    if !fine {
                        bad.insert(i);
                    }
                }
            }
            if bad.is_empty() {
                break;
            }
            let mut i = 0;
            found.retain(|_| {
                i += 1;
                !bad.contains(&(i - 1))
            });
        }
        for (b, fs) in found {
            let id = faces.len();
            faces.push(Face::Round(b));
            let own: HashSet<usize> = fs.into_iter().collect();
            of.iter_mut().filter(|f| own.contains(f)).for_each(|f| *f = id);
        }
    }
    let round = faces.iter().filter(|f| matches!(f, Face::Round(_))).count();
    let outs = outlines(c, &of, faces.len());
    let deg = meets(c, &of);

    // Where each corner goes: on the faces that meet there, exactly.
    let mut at: Vec<Vec<usize>> = vec![vec![]; c.pts.len()];
    for t in 0..c.tris.len() {
        for v in c.tris[t] {
            if deg[v] > 0 && !at[v].contains(&of[t]) {
                at[v].push(of[t]);
            }
        }
    }
    let pts: Vec<Vec3> = at.iter().enumerate().map(|(v, fs)| settled(c.pts[v], fs.iter().map(|f| &faces[*f]), tol)).collect();

    // The edges, each once for the two faces it is between.
    let mut verts: HashMap<usize, u32> = HashMap::new();
    let mut edges: HashMap<Half, (Vec<u32>, bool)> = HashMap::new();
    let mut ids = vec![];
    for (f, loops) in outs.iter().enumerate() {
        if loops.is_empty() {
            continue;
        }
        let mut bounds: Vec<(f64, Vec<(u32, bool)>)> = vec![];
        for lp in loops {
            let start = lp.iter().position(|h| deg[c.tris[h.0][h.1]] > 2).unwrap_or(0);
            let lp: Vec<Half> = lp[start..].iter().chain(&lp[..start]).copied().collect();
            let mut es: Vec<(u32, bool)> = vec![];
            let mut i = 0;
            while i < lp.len() {
                let mut j = i + 1;
                while j < lp.len() && deg[c.tris[lp[j].0][lp[j].1]] == 2 {
                    j += 1;
                }
                let run = &lp[i..j];
                i = j;
                let (made, forward) = match edges.get(&run[0]) {
                    Some(e) => e.clone(),
                    None => {
                        let mut vs: Vec<usize> = run.iter().map(|h| c.tris[h.0][h.1]).collect();
                        let last = run[run.len() - 1];
                        vs.push(c.tris[last.0][(last.1 + 1) % 3]);
                        let other = of[c.across[run[0].0][run[0].1].0];
                        let made = edge(out, &mut verts, &pts, &vs, [&faces[f], &faces[other]], near)?;
                        for h in run {
                            edges.insert(*h, (made.clone(), true));
                            edges.insert(c.across[h.0][h.1], (made.clone(), false));
                        }
                        (made, true)
                    }
                };
                if forward {
                    es.extend(made.iter().map(|e| (*e, true)));
                } else {
                    es.extend(made.iter().rev().map(|e| (*e, false)));
                }
            }
            // How much it goes round, to tell the outer one.
            let o = pts[c.tris[lp[0].0][lp[0].1]];
            let area = lp.iter().map(|h| (pts[c.tris[h.0][h.1]] - o).cross(pts[c.tris[h.0][(h.1 + 1) % 3]] - o)).fold(Vec3::ZERO, |s, x| s + x);
            bounds.push((match &faces[f] { Face::Flat(p) => area.dot(p.n), Face::Round(_) => 0.0 }, es));
        }
        bounds.sort_by(|a, b| b.0.total_cmp(&a.0));
        let bs: Vec<u32> = bounds.iter().enumerate().map(|(i, b)| out.bound(&b.1, i == 0)).collect();
        ids.push(match &faces[f] {
            Face::Flat(p) => {
                let s = out.plane(&Frame::from_normal(p.n * p.d, p.n));
                out.face(&bs, s, true)
            }
            Face::Round(b) => {
                let s = if b.r[0] == b.r[1] { out.cylinder(&b.f, b.r[0]) } else { out.cone(&b.f, b.r[0], ((b.r[1] - b.r[0]) / b.h).datan()) };
                out.face(&bs, s, !b.hole)
            }
        });
    }
    Ok((ids, round))
}

/// A corner moved onto the faces that meet there, by no more than the mesh is off.
fn settled<'a>(p: Vec3, faces: impl Iterator<Item = &'a Face>, tol: f64) -> Vec3 {
    let (mut flat, mut round) = (vec![], None);
    for f in faces {
        match f {
            Face::Flat(q) => flat.push(*q),
            Face::Round(b) => round = round.or(b.rim(p, 4.0 * tol).map(|r| (b, r))),
        }
    }
    if let Some((b, r)) = round {
        // On the rim, and on a flat face that the round one ends at.
        let mut q = b.on(p, r);
        for _ in 0..8 {
            for f in flat.iter().filter(|f| f.n.cross(b.f.z).length() > 1e-6) {
                let along = f.n - b.f.z * f.n.dot(b.f.z);
                q = q - along * ((f.n.dot(q) - f.d) / along.dot(f.n));
            }
            q = b.on(q, r);
        }
        return if q.distance(p) <= 20.0 * tol { q } else { b.on(p, r) };
    }
    // Three planes that cross well meet in a point.
    let mut best: Option<(f64, [Plane; 3])> = None;
    for i in 0..flat.len().min(8) {
        for j in i + 1..flat.len().min(8) {
            for k in j + 1..flat.len().min(8) {
                let d = flat[i].n.dot(flat[j].n.cross(flat[k].n)).abs();
                if best.is_none_or(|b| d > b.0) {
                    best = Some((d, [flat[i], flat[j], flat[k]]));
                }
            }
        }
    }
    if let Some((d, [a, b, c])) = best.filter(|b| b.0 > 1e-4) {
        let _ = d;
        let det = a.n.dot(b.n.cross(c.n));
        let q = (b.n.cross(c.n) * a.d + c.n.cross(a.n) * b.d + a.n.cross(b.n) * c.d) * (1.0 / det);
        if q.distance(p) <= 20.0 * tol {
            return q;
        }
    }
    p
}

/// The edge along corners `vs` between two faces: an arc along a rim, else straight, with
/// corners kept where it bends.
fn edge(out: &mut P21, verts: &mut HashMap<usize, u32>, pts: &[Vec3], vs: &[usize], faces: [&Face; 2], near: f64) -> R<Vec<u32>> {
    let mut vertex = |out: &mut P21, v: usize| *verts.entry(v).or_insert_with(|| out.vertex(pts[v]));
    for f in faces {
        let Face::Round(b) = f else { continue };
        let Some(r) = b.rim(pts[vs[0]], near).filter(|r| vs.iter().all(|v| b.rim(pts[*v], near) == Some(*r))) else { continue };
        let first = pts[vs[0]];
        let x = b.f.to_local(first);
        let x = b.f.dir_to_world(v3(x.x, x.y, 0.0));
        let fr = Frame::new(b.centre(r), b.f.z, x);
        let l = fr.to_local(pts[vs[1]]);
        let curve = out.circle(&fr, b.r[r]);
        let (p, q) = (vertex(out, vs[0]), vertex(out, vs[vs.len() - 1]));
        return Ok(vec![out.edge(p, q, curve, l.y > 0.0)]);
    }
    if vs[0] == vs[vs.len() - 1] {
        return Err(KernelError::new("a face of the mesh is bounded by one other face alone"));
    }
    // The corners it bends at.
    let mut keep = vec![0, vs.len() - 1];
    let mut look = vec![(0, vs.len() - 1)];
    while let Some((i, j)) = look.pop() {
        let (p, q) = (pts[vs[i]], pts[vs[j]]);
        let d = (q - p).try_normalized().unwrap_or(Vec3::Z);
        let off = |k: usize| { let w = pts[vs[k]] - p; (w - d * w.dot(d)).length() };
        if let Some(k) = (i + 1..j).max_by(|a, b| off(*a).total_cmp(&off(*b))).filter(|k| off(*k) > near) {
            keep.push(k);
            look.extend([(i, k), (k, j)]);
        }
    }
    keep.sort_unstable();
    let mut es = vec![];
    for w in keep.windows(2) {
        let (a, b) = (vs[w[0]], vs[w[1]]);
        let (p, q) = (pts[a], pts[b]);
        let Some(d) = (q - p).try_normalized() else { return Err(KernelError::new("two corners of the mesh came to one place")) };
        let curve = out.line(p, d);
        let (a, b) = (vertex(out, a), vertex(out, b));
        es.push(out.edge(a, b, curve, true));
    }
    Ok(es)
}
