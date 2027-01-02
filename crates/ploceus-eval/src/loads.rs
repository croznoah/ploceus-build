//! Loads and supports in the language, for the simulations:
//!
//! ```text
//! load 20 N at hook.tip toward -z        // a force at a point (or a face's middle)
//! load 5 kg on shelf.top                 // a weight spread over a face (down, as a mass)
//! load 1.2 kg on deck.top height 35 mm   // its middle is that far off the face: it swings there
//! pressure 0.2 MPa on tank.inside        // pushes on each bit of the faces, into the material
//! torque 2 N*m on shaft.end around +z    // a twist about an axis (default: the face's normal)
//! fixed wall.back, wall.side(-x)         // faces held still
//! gravity                                // every made part's own weight (`gravity toward -y`)
//! loadcase hang { load 30 N at hook.tip toward -z }
//! ```
//!
//! `fixed` and `gravity` lines outside a `loadcase` block hold in every case; the other lines
//! outside a block make the case `main`. Each line is resolved against the built geometry: a face reference becomes
//! the triangles of those faces (their area, centroid and outward normals), a point is put on
//! the nearest part's surface. Bad references are located errors with a "did you mean".
//! Nothing is solved here: the simulations read [`crate::Model::loads`]. All values are in the
//! internal units of `ploceus_lang::units`: mm, N, MPa, N·mm, t, s.

use crate::value::{FaceSel, PartRef, Value};
use crate::{Ev, Fail};
use ploceus_geom::math::Math;
use ploceus_geom::outline::along;
use ploceus_geom::{Vec3, Within, v3};
use ploceus_kernel::{Mesh, MeshParams};
use ploceus_lang::ast::{Expr, ExprKind, File, Item, LoadLine};
use ploceus_lang::diag::{Diag, Span, suggest};
use ploceus_lang::units::{Dim, G_MM, show, trim};
use std::collections::HashMap;

/// One load case: what pushes, what holds, and whether the parts' own weight counts.
#[derive(Clone, Debug)]
pub struct LoadCase {
    pub name: String,
    pub loads: Vec<Load>,
    pub supports: Vec<Support>,
    /// Self-weight, when the case has a `gravity` line.
    pub gravity: Option<Gravity>,
    /// Why the force behind a `load 1.2 mm …` could not be found: nothing is solved then.
    pub refused: Option<String>,
    /// How warm the room is, °C, and in words (`in a 70 °C room`): `ambient`, the warmest of what may
    /// go with these loads.
    pub room: Option<(f64, String)>,
    /// Something in it gives off heat or is held warm (`heat`), so that each place is as warm as it gets.
    pub heated: bool,
    /// What pushes on a part through others: that part, the one it is on that nothing else holds, and how hard, N.
    pub through: Vec<(String, String, f64)>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LoadKind {
    /// A force (N): at a point, or spread evenly over faces by area.
    Force,
    /// A pressure (MPa) on faces, acting against each face's outward normal (into the
    /// material). Negative is suction.
    Pressure,
    /// A torque (N·mm) about `direction` (right hand), carried by the faces it is on.
    Torque,
}

#[derive(Clone, Debug)]
pub struct Load {
    pub kind: LoadKind,
    /// The part it acts on.
    pub part: String,
    /// Where, as written (`hook.tip`).
    pub what: String,
    /// The point it acts at: the given point, or the middle of the faces (on their surface).
    pub point: Vec3,
    /// The faces it acts on, when it was given faces.
    pub faces: Option<FacePatch>,
    /// `on` faces: spread over them; `at`: concentrated at `point`.
    pub spread: bool,
    /// Unit vector: the force's direction, or the torque's axis. For a pressure, the mean
    /// direction it pushes (each triangle's own is against its normal).
    pub direction: Vec3,
    /// N for a force, MPa for a pressure, N·mm for a torque.
    pub magnitude: f64,
    /// `load 1.2 mm on clip.lip toward +x`: pushed until it has moved this far (mm). The force
    /// that takes, `magnitude`, is worked out before the case is solved (`sim::settle`).
    pub moved: Option<f64>,
    /// How many times it comes and goes (`cycles: 10000`), and how long it stays, hours (`for: 1 year`).
    pub cycles: Option<f64>,
    pub hours: Option<f64>,
    /// Given as a weight (`load 2 kg on …`): something that sits on it, and moves with it.
    pub weight: bool,
    /// From where it sits to the middle of that weight, mm (`height 35 mm`); of anything else zero.
    pub high: Vec3,
    /// What that height adds to the weight itself, a twist: not a line of its own.
    pub of_height: bool,
    /// The line as written.
    pub text: String,
    pub span: Span,
}

impl Load {
    /// The net force it puts on the part (N).
    pub fn resultant(&self) -> Vec3 {
        match self.kind {
            LoadKind::Force => self.direction * self.magnitude,
            LoadKind::Torque => Vec3::ZERO,
            LoadKind::Pressure => match &self.faces {
                // Over the triangles, each by its share of the exact area.
                Some(f) => f.areas.iter().zip(&f.normals).fold(Vec3::ZERO, |acc, (a, n)| acc - *n * (a * self.magnitude)),
                None => Vec3::ZERO,
            },
        }
    }
}

/// Faces held still.
#[derive(Clone, Debug)]
pub struct Support {
    /// Lies against something there (`rests`): it pushes back, never pulls.
    pub pushes: bool,
    pub part: String,
    pub what: String,
    pub faces: FacePatch,
    pub span: Span,
}

/// Self-weight: the acceleration and every made part's mass and centre of mass.
#[derive(Clone, Debug)]
pub struct Gravity {
    /// mm/s² (standard gravity is 9806.65 down).
    pub accel: Vec3,
    /// Part, mass (t), centre of mass, material.
    pub parts: Vec<(String, f64, Vec3, String)>,
    pub span: Span,
}

/// Some faces of a part as triangles.
#[derive(Clone, Debug, Default)]
pub struct FacePatch {
    /// The faces, as `feature.role` (with `[copy]` for one of several).
    pub names: Vec<String>,
    pub triangles: Vec<[Vec3; 3]>,
    /// Each triangle's outward unit normal.
    pub normals: Vec<Vec3>,
    /// Each triangle's face (an index into the part body's faces).
    pub face_of: Vec<usize>,
    /// Each triangle's share of the area (mm²): its own area, scaled so the triangles of each
    /// face add up to that face's exact area. Spread a load by these.
    pub areas: Vec<f64>,
    /// mm², exact (from the faces themselves; the triangles approximate curved faces, so their
    /// areas add up to slightly less: [`FacePatch::mesh_area`]).
    pub area: f64,
    /// The area centroid, exact like `area`.
    pub centroid: Vec3,
    /// Area-weighted mean outward normal (unit; zero when the faces face every way, like a
    /// whole cylinder's side).
    pub normal: Vec3,
    /// The stretches of faces that are not in it as a whole. (Several can be of one face: what two features have of the
    /// face they share.)
    pub stretches: Vec<Stretch>,
    /// What else of the same feature is in it though it was not named, where what is whose could not be told.
    pub more: Vec<String>,
}

/// A stretch of some faces (`within x -90..-30`).
#[derive(Clone, Debug)]
pub struct Stretch {
    pub faces: Vec<usize>,
    pub within: Within,
}

/// What of these triangles lies in the stretch.
pub(crate) fn of_stretch(tris: &[[Vec3; 3]], within: &Within) -> Vec<[Vec3; 3]> {
    let mut m = Mesh { positions: tris.concat(), triangles: (0..tris.len() as u32).map(|i| [3 * i, 3 * i + 1, 3 * i + 2]).collect(), tri_face: vec![ploceus_kernel::FaceId(0); tris.len()] };
    cut_mesh(&mut m, within);
    let cut = m.triangles.iter().map(|t| t.map(|i| m.positions[i as usize]));
    cut.filter(|t| tri_area(t) > 1e-14 && within.has((t[0] + t[1] + t[2]) * (1.0 / 3.0))).collect()
}

/// Cut a mesh's triangles where the ends of a stretch cross them (the mesh stays closed), so
/// that each lies inside or outside it. A corner within 0.02 mm of an end counts as on it.
pub(crate) fn cut_mesh(m: &mut Mesh, within: &Within) {
    cut_faces(m, within, |_| true);
}

/// The same for the triangles of some faces alone; those beside them only get the corners that puts on their sides. (Cut right
/// through, a lid resting on its rim was in strips on top as well: four times the elements, and past what is solved at once.)
fn cut_faces(m: &mut Mesh, within: &Within, on: impl Fn(usize) -> bool) {
    for &(k, lo, hi) in &within.axes {
        for at in [lo, hi] {
            cut_at(m, |p| along(p, k) - at, |_, f| on(f));
        }
    }
    for o in &within.outlines {
        let flat = |p: Vec3| (along(p, o.axes.0), along(p, o.axes.1));
        for [a, b] in &o.across {
            let d = (b.0 - a.0, b.1 - a.1);
            let long = (d.0 * d.0 + d.1 * d.1).sqrt();
            // (Only what that piece of it goes through. The line it lies on goes right across the face.)
            let goes_through = |t: [Vec3; 3]| {
                let t = t.map(flat);
                let turn = ((t[1].0 - t[0].0) * (t[2].1 - t[0].1) - (t[1].1 - t[0].1) * (t[2].0 - t[0].0)).signum();
                let (mut from, mut to) = (0.0f64, 1.0f64);
                for i in 0..3 {
                    let (p, q) = (t[i], t[(i + 1) % 3]);
                    let side = |x: (f64, f64)| turn * ((q.0 - p.0) * (x.1 - p.1) - (q.1 - p.1) * (x.0 - p.0));
                    let (sa, sb) = (side(*a), side(*b));
                    match (sa >= 0.0, sb >= 0.0) {
                        (false, false) => return false,
                        (true, false) => to = to.min(sa / (sa - sb)),
                        (false, true) => from = from.max(sa / (sa - sb)),
                        _ => {}
                    }
                }
                (to - from) * long > 1e-4
            };
            cut_at(m, |p| { let q = flat(p); (d.0 * (q.1 - a.1) - d.1 * (q.0 - a.0)) / long }, |t, f| on(f) && goes_through(t));
        }
    }
}

/// Cut the triangles `on` says (by its corners and its face) where they cross a plane; `far` is how far a place is from that.
fn cut_at(m: &mut Mesh, far: impl Fn(Vec3) -> f64, on: impl Fn([Vec3; 3], usize) -> bool) {
    let off = |p: Vec3| {
        let d = far(p);
        if d.abs() < 0.02 { 0.0 } else { d }
    };
    // The corners on the sides that are cut, by the side.
    let mut made: HashMap<(u32, u32), u32> = HashMap::new();
    let cut: Vec<bool> = m.triangles.iter().zip(&m.tri_face).map(|(t, f)| on(t.map(|i| m.positions[i as usize]), f.ix())).collect();
    for (t, _) in m.triangles.iter().zip(&cut).filter(|x| *x.1) {
        let d = t.map(|i| off(m.positions[i as usize]));
        for i in 0..3 {
            let j = (i + 1) % 3;
            if d[i] * d[j] < 0.0 {
                let (a, b, da, db) = if t[i] < t[j] { (t[i], t[j], d[i], d[j]) } else { (t[j], t[i], d[j], d[i]) };
                made.entry((a, b)).or_insert_with(|| {
                    let (p, q) = (m.positions[a as usize], m.positions[b as usize]);
                    m.positions.push(p + (q - p) * (da / (da - db)));
                    m.positions.len() as u32 - 1
                });
            }
        }
    }
    let (mut tris, mut faces) = (Vec::with_capacity(m.triangles.len()), Vec::with_capacity(m.triangles.len()));
    for (t, f) in std::mem::take(&mut m.triangles).into_iter().zip(std::mem::take(&mut m.tri_face)) {
        let new: [Option<u32>; 3] = std::array::from_fn(|i| { let (a, b) = (t[i], t[(i + 1) % 3]); made.get(&(a.min(b), a.max(b))).copied() });
        let d = t.map(|i| off(m.positions[i as usize]));
        let (mut up, mut down) = (Vec::new(), Vec::new());
        match new.iter().flatten().count() {
            0 => up.extend(t),
            // From the corner across: the line goes through that, or ends here.
            1 => {
                let i = (0..3).find(|&i| new[i].is_some()).expect("one of them");
                let v = new[i].expect("found");
                up.extend([t[(i + 2) % 3], t[i], v]);
                down.extend([t[(i + 2) % 3], v, t[(i + 1) % 3]]);
            }
            // The corners of its part above and its part below, in order.
            _ => {
                for i in 0..3 {
                    if d[i] >= 0.0 {
                        up.push(t[i]);
                    }
                    if d[i] <= 0.0 {
                        down.push(t[i]);
                    }
                    if let Some(v) = new[i] {
                        up.push(v);
                        down.push(v);
                    }
                }
            }
        }
        for part in [up, down].iter().filter(|p| p.len() > 2) {
            for w in part[1..].windows(2) {
                tris.push([part[0], w[0], w[1]]);
                faces.push(f);
            }
        }
    }
    (m.triangles, m.tri_face) = (tris, faces);
}

fn tri_area(t: &[Vec3; 3]) -> f64 {
    (t[1] - t[0]).cross(t[2] - t[0]).length() * 0.5
}

impl FacePatch {
    /// What each triangle takes of a force of 1 along `d`, when the faces look both ways along it
    /// (a bore, a pin's side): only those it pushes against, square to them and by how squarely it
    /// meets them, as a smooth pin presses; what that leaves over sideways is taken up by them all.
    pub(crate) fn pushed(&self, d: Vec3) -> Option<Vec<Vec3>> {
        let into: Vec<(f64, f64)> = self.areas.iter().zip(&self.normals).map(|(a, n)| (*a, -n.dot(d))).collect();
        if !ploceus_sim::fea::both_ways(into.iter().copied()) {
            return None;
        }
        let (one, two) = into.iter().filter(|x| x.1 > 0.0).fold((0.0, 0.0), |(s, q), x| (s + x.0 * x.1, q + x.0 * x.1 * x.1));
        let press: Vec<Vec3> = into.iter().zip(&self.normals).map(|(x, n)| if x.1 > 0.0 { *n * (-x.0 * x.1 / two) } else { Vec3::ZERO }).collect();
        let left = d - press.iter().fold(Vec3::ZERO, |s, p| s + *p);
        Some(press.iter().zip(&into).map(|(p, x)| *p + left * (x.0 * x.1.max(0.0) / one)).collect())
    }

    /// How far its faces look one way: 1 for a flat face, 0 where they cancel (a hole's walls).
    pub fn leans(&self) -> f64 {
        let (n, a) = self.normals.iter().zip(&self.areas).fold((Vec3::ZERO, 0.0), |(n, s), (d, a)| (n + *d * *a, s + a));
        n.length() / f64::max(a, 1e-12)
    }
    /// What the triangles' areas add up to.
    pub fn mesh_area(&self) -> f64 {
        self.triangles.iter().map(tri_area).sum()
    }

    /// What of it lies in a stretch along the axes, or in an outline.
    fn within(&self, stretch: impl Into<Within>) -> FacePatch {
        let stretch = stretch.into();
        let mut p = FacePatch { names: self.names.clone(), ..FacePatch::default() };
        p.take(self, |_| vec![&stretch], |_, mid| stretch.has(mid));
        // (Of a face that was in it by a stretch already, what is in both.)
        p.stretches = self.stretches.iter().map(|s| Stretch { faces: s.faces.clone(), within: s.within.and(&stretch) }).collect();
        let mut whole: Vec<usize> = self.face_of.iter().copied().filter(|f| self.stretches.iter().all(|s| !s.faces.contains(f))).collect();
        whole.sort_unstable();
        whole.dedup();
        if !whole.is_empty() {
            p.stretches.push(Stretch { faces: whole, within: stretch });
        }
        p
    }

    /// Add what of `q` is to be kept, by its face and its middle, with its triangles cut first at the ends of the stretches told for
    /// their face.
    fn take<'a>(&mut self, q: &FacePatch, cuts: impl Fn(usize) -> Vec<&'a Within>, keep: impl Fn(usize, Vec3) -> bool) {
        let (mut c, mut n) = (self.centroid * self.area, self.normal_sum());
        for (i, t) in q.triangles.iter().enumerate() {
            let (k, f) = (q.areas[i] / tri_area(t), q.face_of[i]);
            let mut m = Mesh { positions: t.to_vec(), triangles: vec![[0, 1, 2]], tri_face: vec![ploceus_kernel::FaceId(f as u32)] };
            cuts(f).into_iter().for_each(|w| cut_mesh(&mut m, w));
            for t in &m.triangles {
                let t = t.map(|i| m.positions[i as usize]);
                let mid = (t[0] + t[1] + t[2]) * (1.0 / 3.0);
                let a = tri_area(&t) * k;
                if a <= 1e-14 || !keep(f, mid) {
                    continue;
                }
                self.area += a;
                c = c + mid * a;
                n = n + q.normals[i] * a;
                self.triangles.push(t);
                self.normals.push(q.normals[i]);
                self.face_of.push(f);
                self.areas.push(a);
            }
        }
        self.even(c, n);
    }

    fn normal_sum(&self) -> Vec3 {
        self.normals.iter().zip(&self.areas).fold(Vec3::ZERO, |s, (n, a)| s + *n * *a)
    }

    /// Its middle and which way it faces, from the sums over its area.
    fn even(&mut self, c: Vec3, n: Vec3) {
        if self.area > 0.0 {
            self.centroid = c * (1.0 / self.area);
            self.normal = if n.length() > 1e-6 * self.area { n.normalized() } else { Vec3::ZERO };
        }
    }

    /// Whether a place of face `f`, which is one of its own, is in it.
    pub(crate) fn has(&self, f: usize, mid: Vec3) -> bool {
        let mut of = self.stretches.iter().filter(|s| s.faces.contains(&f)).peekable();
        of.peek().is_none() || of.any(|s| s.within.has(mid))
    }

    /// Cut a mesh of the part so that each triangle is in it or not.
    pub(crate) fn cut(&self, m: &mut Mesh) {
        self.stretches.iter().for_each(|s| cut_faces(m, &s.within, |f| s.faces.contains(&f)));
    }

    /// The same triangles, with the exact area and centroid of the faces `faces` of `b`.
    fn exact(mut self, b: &ploceus_kernel::Body, faces: &[usize]) -> FacePatch {
        let (mut a, mut c) = (0.0, Vec3::ZERO);
        for &f in faces {
            let (fa, fc) = ploceus_kernel::face_area_centroid(b, ploceus_kernel::FaceId(f as u32));
            a += fa.abs();
            c = c + fc * fa.abs();
            // This face's triangles, scaled to its exact area.
            let meshed: f64 = self.face_of.iter().zip(&self.areas).filter(|(x, _)| **x == f).map(|(_, a)| a).sum();
            if meshed > 0.0 {
                let k = fa.abs() / meshed;
                for (x, ta) in self.face_of.iter().zip(self.areas.iter_mut()) {
                    if *x == f {
                        *ta *= k;
                    }
                }
            }
        }
        if a > 0.0 && self.area > 0.0 {
            self.area = a;
            self.centroid = c * (1.0 / a);
        }
        self
    }

    /// Several of one part as one (what is named twice counts once).
    fn joined(all: Vec<FacePatch>) -> FacePatch {
        let mut p = FacePatch::default();
        for mut q in all {
            p.more.append(&mut q.more);
            let faces: std::collections::HashSet<usize> = p.face_of.iter().copied().collect();
            if !q.face_of.iter().any(|f| faces.contains(f)) {
                // (Its middle as worked out exactly, as all of it counts.)
                let (c, n) = (p.centroid * p.area + q.centroid * q.area, p.normal_sum() + q.normal_sum());
                p.area += q.area;
                p.triangles.extend(q.triangles);
                p.normals.extend(q.normals);
                p.face_of.extend(q.face_of);
                p.areas.extend(q.areas);
                p.even(c, n);
            } else {
                let had = p.clone();
                p.take(&q, |f| had.stretches.iter().filter(|s| s.faces.contains(&f)).map(|s| &s.within).collect(), |f, mid| !faces.contains(&f) || !had.has(f, mid));
                // (A face that one of them has all of is in it as a whole.)
                let whole = |of: &FacePatch, f: &usize| of.face_of.contains(f) && of.stretches.iter().all(|s| !s.faces.contains(f));
                p.stretches.iter_mut().for_each(|s| s.faces.retain(|f| !whole(&q, f)));
                let mut more = q.stretches.clone();
                more.iter_mut().for_each(|s| s.faces.retain(|f| !whole(&had, f)));
                p.stretches.extend(more);
                p.stretches.retain(|s| !s.faces.is_empty());
                p.names.extend(q.names);
                continue;
            }
            p.stretches.extend(q.stretches);
            p.names.extend(q.names);
        }
        p
    }

    fn from_mesh(m: &Mesh, keep: impl Fn(usize) -> bool, names: Vec<String>) -> FacePatch {
        let mut p = FacePatch { names, ..FacePatch::default() };
        let mut c = Vec3::ZERO;
        let mut n = Vec3::ZERO;
        for (t, f) in m.triangles.iter().zip(&m.tri_face) {
            if !keep(f.ix()) {
                continue;
            }
            let tri = [m.positions[t[0] as usize], m.positions[t[1] as usize], m.positions[t[2] as usize]];
            let cr = (tri[1] - tri[0]).cross(tri[2] - tri[0]);
            let a = cr.length() * 0.5;
            if a <= 1e-14 {
                continue;
            }
            p.area += a;
            c = c + (tri[0] + tri[1] + tri[2]) * (a / 3.0);
            n = n + cr * 0.5;
            p.triangles.push(tri);
            p.normals.push(cr.normalized());
            p.face_of.push(f.ix());
            p.areas.push(a);
        }
        if p.area > 0.0 {
            p.centroid = c * (1.0 / p.area);
            p.normal = if n.length() > 1e-6 * p.area { n.normalized() } else { Vec3::ZERO };
        }
        p
    }

    /// Whether it is several pieces that do not touch, as the posts of a row.
    fn apart(&self) -> bool {
        let mut names: HashMap<[i64; 3], usize> = HashMap::new();
        let mut up: Vec<usize> = Vec::new();
        fn top(up: &mut [usize], mut i: usize) -> usize {
            while up[i] != i {
                up[i] = up[up[i]];
                i = up[i];
            }
            i
        }
        for t in &self.triangles {
            let of = t.map(|p| *names.entry([p.x, p.y, p.z].map(|v| (v * 1e4).round() as i64)).or_insert_with(|| { up.push(up.len()); up.len() - 1 }));
            for k in &of[1..] {
                let (a, b) = (top(&mut up, of[0]), top(&mut up, *k));
                up[a.max(b)] = a.min(b);
            }
        }
        (0..up.len()).any(|i| top(&mut up, i) != 0)
    }

    /// The point of the patch nearest `q`.
    pub fn nearest(&self, q: Vec3) -> Vec3 {
        let mut best = (f64::INFINITY, q);
        for t in &self.triangles {
            let p = closest_on_triangle(q, t[0], t[1], t[2]);
            let d = (p - q).length();
            if d < best.0 {
                best = (d, p);
            }
        }
        best.1
    }
}

pub(crate) fn closest_on_triangle(p: Vec3, a: Vec3, b: Vec3, c: Vec3) -> Vec3 {
    let (ab, ac, ap) = (b - a, c - a, p - a);
    let (d1, d2) = (ab.dot(ap), ac.dot(ap));
    if d1 <= 0.0 && d2 <= 0.0 {
        return a;
    }
    let bp = p - b;
    let (d3, d4) = (ab.dot(bp), ac.dot(bp));
    if d3 >= 0.0 && d4 <= d3 {
        return b;
    }
    let vc = d1 * d4 - d3 * d2;
    if vc <= 0.0 && d1 >= 0.0 && d3 <= 0.0 {
        return a + ab * (d1 / (d1 - d3));
    }
    let cp = p - c;
    let (d5, d6) = (ab.dot(cp), ac.dot(cp));
    if d6 >= 0.0 && d5 <= d6 {
        return c;
    }
    let vb = d5 * d2 - d1 * d6;
    if vb <= 0.0 && d2 >= 0.0 && d6 <= 0.0 {
        return a + ac * (d2 / (d2 - d6));
    }
    let va = d3 * d6 - d5 * d4;
    if va <= 0.0 && (d4 - d3) >= 0.0 && (d5 - d6) >= 0.0 {
        return b + (c - b) * ((d4 - d3) / ((d4 - d3) + (d5 - d6)));
    }
    let denom = 1.0 / (va + vb + vc);
    a + ab * (vb * denom) + ac * (vc * denom)
}

/// Where a line acts: on faces of a part, or at a point on one.
enum Spot {
    Faces(usize, FacePatch),
    Point(usize, Vec3),
}

/// What of `whole`, a flat face that looks along `n`, lies within an outline.
fn of_outline(whole: &FacePatch, rings: &[Vec<Vec3>], n: Vec3) -> Vec<FacePatch> {
    // Seen along the axis it looks along most.
    let drop = (0..3).fold(0, |m, k| if along(n, k).abs() > along(n, m).abs() { k } else { m });
    let (u, v) = ((drop + 1) % 3, (drop + 2) % 3);
    // Straight along the axes: by stretches.
    let ends = |k: usize| {
        let mut x: Vec<f64> = rings.iter().flatten().map(|p| along(*p, k)).collect();
        x.sort_by(f64::total_cmp);
        x.dedup_by(|a, b| *a - *b < 1e-3);
        x
    };
    const CORNERS: usize = 24;
    let square = rings.iter().all(|r| r.iter().enumerate().all(|(i, a)| { let d = r[(i + 1) % r.len()] - *a; along(d, u).abs() < 1e-4 || along(d, v).abs() < 1e-4 }));
    let (us, vs) = (ends(u), ends(v));
    if !square || us.len().max(vs.len()) > CORNERS {
        // (Its edge: the sides only one of its triangles has.)
        let mut sides: HashMap<[[u64; 3]; 2], (usize, [Vec3; 2])> = HashMap::new();
        for t in &whole.triangles {
            for i in 0..3 {
                let s = [t[i], t[(i + 1) % 3]];
                let mut key = s.map(|p| [p.x, p.y, p.z].map(f64::to_bits));
                key.sort_unstable();
                sides.entry(key).or_insert((0, s)).0 += 1;
            }
        }
        let edge: Vec<[Vec3; 2]> = sides.into_values().filter(|s| s.0 == 1).map(|s| s.1).collect();
        return vec![whole.within(Within { axes: Vec::new(), outlines: vec![std::sync::Arc::new(ploceus_geom::Outline::new(rings, n, &edge))] })];
    }
    let flat = ploceus_geom::Outline { axes: (u, v), rings: rings.iter().map(|r| r.iter().map(|q| (along(*q, u), along(*q, v))).collect()).collect(), across: Vec::new() };
    let inside = |x: f64, y: f64| { let mut p = [0.0; 3]; (p[u], p[v]) = (x, y); flat.has(v3(p[0], p[1], p[2])) };
    // Row by row what is in it, and a row as wide as the one below it one with that.
    let mut boxes: Vec<[f64; 4]> = Vec::new();
    for y in vs.windows(2) {
        let mut row: Vec<[f64; 4]> = Vec::new();
        for x in us.windows(2).filter(|x| inside(0.5 * (x[0] + x[1]), 0.5 * (y[0] + y[1]))) {
            match row.last_mut() {
                Some(b) if b[1] == x[0] => b[1] = x[1],
                _ => row.push([x[0], x[1], y[0], y[1]]),
            }
        }
        for r in row {
            match boxes.iter_mut().find(|b| b[3] == r[2] && b[0] == r[0] && b[1] == r[1]) {
                Some(b) => b[3] = r[3],
                None => boxes.push(r),
            }
        }
    }
    boxes.iter().map(|b| whole.within(vec![(u, b[0] - 1e-3, b[1] + 1e-3), (v, b[2] - 1e-3, b[3] + 1e-3)])).collect()
}

/// Which line of a component a face of it is from, by its role: `arm` of `arm.side(+x)`, nothing for its first line.
fn inner(role: &str) -> &str {
    role.split('(').next().and_then(|r| r.rsplit_once('.')).map_or("", |r| r.0)
}

/// What of a round face lies between the ends that `rings` has along its axis, and in the turn about it that has. (`None`: its axis
/// is not along x, y or z.)
fn on_round(frame: &ploceus_geom::Frame, radius: f64, rings: &[Vec<Vec3>]) -> Option<Within> {
    let k = (0..3).find(|&k| along(frame.z, k).abs() > 1.0 - 1e-9)?;
    let (u, v) = ((k + 1) % 3, (k + 2) % 3);
    let (lo, hi) = rings.iter().flatten().map(|p| along(*p, k)).fold((f64::INFINITY, f64::NEG_INFINITY), |(l, h), x| (l.min(x), h.max(x)));
    let mid = (along(frame.origin, u), along(frame.origin, v));
    let mut turn: Vec<f64> = rings.iter().flatten().map(|p| (along(*p, v) - mid.1).datan2(along(*p, u) - mid.0)).collect();
    turn.sort_by(f64::total_cmp);
    let (first, last) = (*turn.first()?, *turn.last()?);
    // The widest stretch of the turn without any of its edge: from where, how wide.
    let bare = turn.windows(2).map(|w| (w[0], w[1] - w[0])).fold((last, first + std::f64::consts::TAU - last), |m, x| if x.1 > m.1 { x } else { m });
    let mut w: Within = vec![(k, lo - 1e-3, hi + 1e-3)].into();
    // (A whole turn has a point at every 7.5 degrees.)
    if bare.1 > 0.2 {
        let (from, wide) = (bare.0 + bare.1, std::f64::consts::TAU - bare.1);
        let n = (wide / 0.4).ceil().max(1.0);
        let out: Vec<(f64, f64)> = (0..=n as usize).map(|i| from + wide * i as f64 / n).map(|a| (mid.0 + 2.0 * radius * a.dcos(), mid.1 + 2.0 * radius * a.dsin())).collect();
        let across = vec![[mid, out[0]], [mid, out[out.len() - 1]]];
        w.outlines.push(std::sync::Arc::new(ploceus_geom::Outline { axes: (u, v), rings: vec![std::iter::once(mid).chain(out).collect()], across }));
    }
    Some(w)
}

struct Resolver<'a> {
    ev: &'a Ev,
    meshes: HashMap<usize, Mesh>,
    /// The part a point must be on, where the line names it.
    only: Option<usize>,
    /// The line says which stretch of its faces it means (`within`).
    stretched: bool,
    /// What is worth a word of the faces taken, once each.
    told: Vec<Diag>,
}

/// The faces of a part that something other than a load names (a weld).
pub(crate) fn faces_named(ev: &Ev, e: &Expr) -> Result<(usize, FacePatch), Option<Diag>> {
    let mut r = Resolver { ev, meshes: HashMap::new(), only: None, stretched: false, told: Vec::new() };
    match r.spot(e)? {
        Spot::Faces(i, p) => Ok((i, p)),
        _ => Err(Some(located("E0641", "a weld goes on faces", e.span, "name them: `on arm.rib.side(+y), arm.rib.side(-y)`"))),
    }
}

/// The middle of the faces an expression names, or of each copy's where it names several.
pub(crate) fn middles(ev: &Ev, e: &Expr) -> Result<Vec<Vec3>, Option<Diag>> {
    let mut r = Resolver { ev, meshes: HashMap::new(), only: None, stretched: false, told: Vec::new() };
    let (i, feat, roles) = match r.eval(e)? {
        Value::Faces(PartRef::Other(i), feat, roles) => (i, feat, Some(roles)),
        Value::Feature(PartRef::Other(i), feat) => (i, feat, None),
        _ => return faces_named(ev, e).map(|p| vec![p.1.centroid]),
    };
    let what = crate::expr::render(e);
    let copies: Vec<u32> = if crate::value::split_copy(&feat).1.is_some() { Vec::new() } else { ev.parts[i].feats.iter().find(|f| f.name == feat).map_or(Vec::new(), |f| f.instances.iter().map(|x| x.number).collect()) };
    if copies.len() > 1 {
        let each: Vec<Vec3> = copies.iter().filter_map(|k| Some(r.faces(i, &format!("{feat}[{k}]"), roles.clone(), e.span, &what).ok()?.centroid)).collect();
        if !each.is_empty() {
            return Ok(each);
        }
    }
    r.faces(i, &feat, roles, e.span, &what).map(|p| vec![p.centroid])
}

fn located(code: &'static str, msg: impl Into<String>, span: Span, fix: impl Into<String>) -> Diag {
    Diag::error(code, msg, span).fix(fix)
}

impl Resolver<'_> {
    fn mesh(&mut self, i: usize) -> Option<&Mesh> {
        if !self.meshes.contains_key(&i) {
            let b = self.ev.parts.get(i)?.body.as_ref()?;
            self.meshes.insert(i, ploceus_kernel::tessellate(b, &MeshParams { chord_tol: 0.02, max_angle: 0.1 }));
        }
        self.meshes.get(&i)
    }

    fn eval(&self, e: &Expr) -> Result<Value, Option<Diag>> {
        match self.ev.eval(e, None, false) {
            Ok(v) => Ok(v),
            Err(Fail::D(d)) => Err(Some(d)),
            Err(Fail::Cascade(_)) => Err(None),
        }
    }

    /// The faces or point an expression names. `None`: it depends on something that failed
    /// (reported there).
    fn spot(&mut self, e: &Expr) -> Result<Spot, Option<Diag>> {
        let v = self.eval(e)?;
        let what = crate::expr::render(e);
        match v {
            Value::Faces(PartRef::Other(i), feat, roles) => self.faces(i, &feat, Some(roles), e.span, &what).map(|p| Spot::Faces(i, p)),
            Value::Feature(PartRef::Other(i), feat) => self.faces(i, &feat, None, e.span, &what).map(|p| Spot::Faces(i, p)),
            Value::Part(i) => {
                let m = self.mesh(i).ok_or_else(|| Some(located("E0641", format!("`{what}` did not build"), e.span, "fix the part first")))?;
                let names = vec!["(every face)".to_string()];
                let p = FacePatch::from_mesh(m, |_| true, names);
                let b = self.ev.parts[i].body.as_ref().expect("it has a mesh");
                Ok(Spot::Faces(i, p.exact(b, &(0..b.faces.len()).collect::<Vec<_>>())))
            }
            Value::Point(p) => self.point(p, e.span),
            Value::Record(fs) => {
                let g = |n: &str| fs.iter().find(|(k, _)| k == n).and_then(|(_, v)| if let Value::Num(x, _) = v { Some(*x) } else { None });
                match (g("x"), g("y"), g("z")) {
                    (Some(x), Some(y), Some(z)) => self.point(v3(x, y, z), e.span),
                    _ => Err(Some(located("E0641", "a point needs all of x, y and z", e.span, "e.g. `at {x: 0, y: -40, z: 30}`, or name a face: `at hook.tip`"))),
                }
            }
            other => Err(Some(located("E0641", format!("a load acts on a part's faces or at a point, got {}", other.describe()), e.span, "name faces (`hook.tip`, `wall.body.side(-y)`) or a point `{x: 0, y: 0, z: 40}`"))),
        }
    }

    fn faces(&mut self, i: usize, feat: &str, roles: Option<Vec<String>>, span: Span, what: &str) -> Result<FacePatch, Option<Diag>> {
        let part = self.ev.parts[i].name.clone();
        let Some(body) = self.ev.parts[i].body.clone() else {
            return Err(Some(located("E0641", format!("`{part}` did not build, so `{what}` has no faces"), span, "fix the part first")));
        };
        let sel = FaceSel::of(feat, roles.clone());
        let tags = |f: &'_ ploceus_kernel::topo::Face| -> Vec<ploceus_kernel::Tag> { std::iter::once(&f.tag).chain(&f.merged).cloned().collect() };
        // Of each face, the names that are meant.
        let mut named: Vec<(usize, Vec<ploceus_kernel::Tag>)> = body.faces.iter().enumerate().map(|(k, f)| (k, tags(f).into_iter().filter(|t| sel.has(t)).collect())).filter(|x: &(usize, Vec<_>)| !x.1.is_empty()).collect();
        // `side(-y)` of an outline whose sides have numbers or names of their own: the one that
        // faces that way.
        let mut leaning: Option<String> = None;
        let ev = self.ev;
        if named.is_empty()
            && let Some(m) = self.mesh(i)
            && let Some(ways) = turned_to(&ev.parts[i], &body, m, &sel, roles.as_deref())
        {
            let ours = |k: usize| tags(&body.faces[k]).into_iter().filter(|t| t.feature == sel.feature && crate::value::is_copy(t.instance, sel.copy)).collect::<Vec<_>>();
            named = ways.iter().filter(|w| w.0 > FACES).map(|w| (w.1, ours(w.1))).collect();
            // (Of a component it is a side of its first line, as its name has it, where that has one. A bracket laid along y
            // was held by the whole length of its arm for the end of its foot: 0 mm for 0.5.)
            let first: Vec<(usize, Vec<ploceus_kernel::Tag>)> = named.iter().map(|(k, ts)| (*k, ts.iter().filter(|t| inner(&t.role).is_empty()).cloned().collect())).filter(|x: &(usize, Vec<_>)| !x.1.is_empty()).collect();
            if !first.is_empty() {
                named = first;
            }
            // Two steps of one outline that look the same way (both legs of a hook): both are taken, and said to be.
            let at: Vec<(String, Vec3, Vec3)> = named.iter().filter_map(|(k, ts)| Some((ts.first()?.role.clone(), FacePatch::from_mesh(m, |f| f == *k, Vec::new())))).map(|(r, p)| (r, p.centroid, p.normal)).collect();
            if let Some(first) = at.first()
                && !self.stretched
                && at.iter().any(|x| (x.1 - first.1).dot(first.2).abs() > 0.01)
            {
                let axis = first.2;
                let w = if axis.x.abs() > 0.5 { ("x", 0) } else if axis.y.abs() > 0.5 { ("y", 1) } else { ("z", 2) };
                let mut each: Vec<String> = at.iter().map(|(r, c, _)| format!("`{part}.{}.{r}` (at {} {})", sel.feature, w.0, trim((along(*c, w.1) * 100.0).round() / 100.0))).collect();
                // (A side cut into pieces is one side.)
                each.dedup();
                if !self.told.iter().any(|d| d.span == span) {
                    self.told.push(Diag::warning("W0639", format!("`{what}` takes {} faces of `{part}.{}`, which look that way at different heights", each.len(), sel.feature), span).fix(format!("if one of them is meant, name it: {}; if all are, list them", each.join(" or "))));
                }
            }
            if named.is_empty() {
                // (A flat side at a slant is meant sooner than the round end beside it.)
                let flat = |k: usize| matches!(body.surface_of(ploceus_kernel::FaceId(k as u32)), ploceus_geom::Surface::Plane { .. });
                leaning = ways.iter().find(|w| w.0 > 0.6 && flat(w.1)).or(ways.first()).filter(|w| w.0 > 0.6).and_then(|w| Some(ours(w.1).first()?.role.clone()));
            }
        }
        // A face level with a neighbour's is one face with it, under the name of one of them, and a name means what it was made
        // for: its own stretch of that face. (A pressure on a pocket whose floor was level with the next one's went on its walls
        // alone, and a floor with 95 MPa in it passed with 0.7; `feet[1]` held both feet where a rail joined them.)
        let mut picked: Vec<usize> = Vec::new();
        let mut stretches: Vec<FacePatch> = Vec::new();
        // What else is in what is taken, of the same feature: another line of its component, another copy. (Other features: see
        // [`shared`], which knows how much.)
        let mut more: Vec<String> = Vec::new();
        let beside = |f: &ploceus_kernel::topo::Face, t: &ploceus_kernel::Tag| -> Vec<String> {
            let other = |o: &&ploceus_kernel::Tag| o.feature == t.feature && (o.instance != t.instance || inner(&o.role) != inner(&t.role));
            std::iter::once(&f.tag).chain(&f.merged).filter(other).map(|o| format!("{}{}.{}", o.feature, if o.instance > 0 { format!("[{}]", o.instance) } else { String::new() }, o.role)).collect()
        };
        for (k, meant) in &named {
            let f = &body.faces[*k];
            let all = tags(f);
            let one = |t: &ploceus_kernel::Tag| t.feature == f.tag.feature && t.instance == f.tag.instance && inner(&t.role) == inner(&f.tag.role);
            let surface = body.surface_of(ploceus_kernel::FaceId(*k as u32));
            let plane = matches!(surface, ploceus_geom::Surface::Plane { .. });
            let made: Vec<&ploceus_kernel::topo::Made> = body.made.iter().filter(|m| all.contains(&m.tag) && m.lies_on(surface)).collect();
            // (Several names of one face, not of several.)
            if meant.len() == all.len() || made.is_empty() && all.iter().all(one) {
                picked.push(*k);
                continue;
            }
            let m = self.mesh(i).expect("the part has a body");
            let name = |t: &ploceus_kernel::Tag| if t.instance > 0 { format!("{}.{}[{}]", t.feature, t.role, t.instance) } else { format!("{}.{}", t.feature, t.role) };
            let whole = FacePatch::from_mesh(m, |f| f == *k, Vec::new());
            let mut own: Vec<FacePatch> = Vec::new();
            for t in meant {
                let of: Vec<_> = made.iter().filter(|m| m.tag == *t).collect();
                // (Bent since: a face that still goes by all the names it had, with none of this one on it.)
                if of.is_empty() && matches!(surface, ploceus_geom::Surface::Plane { .. } | ploceus_geom::Surface::Cylinder { .. }) && body.made.iter().any(|m| m.tag == *t) {
                    continue;
                }
                let took = match surface {
                    ploceus_geom::Surface::Plane { .. } if of.is_empty() => None,
                    ploceus_geom::Surface::Plane { frame } => Some(of.iter().flat_map(|m| m.left.iter().fold(of_outline(&whole, &m.rings, frame.z), |all, left| all.iter().flat_map(|p| of_outline(p, left, frame.z)).collect())).collect::<Vec<_>>()),
                    ploceus_geom::Surface::Cylinder { frame, radius } if !of.is_empty() && let Some(w) = of.iter().map(|m| Some((on_round(frame, *radius, &m.rings)?, *m))).collect::<Option<Vec<_>>>() => Some(w.into_iter().flat_map(|(w, m)| {
                        // (What was left of it when it was cut and filled again: each piece of that by itself.)
                        m.left.iter().fold(vec![whole.within(w)], |all, left| all.iter().flat_map(|p| left.iter().filter_map(|one| Some(p.within(on_round(frame, *radius, std::slice::from_ref(one))?)))).collect())
                    }).collect()),
                    // (Any other round face: by the room its feature takes up.)
                    _ if *t == f.tag => None,
                    _ => {
                        let pm = &self.ev.parts[i];
                        // (Of what it was made with, where that is known: of what is left of it there may be no more than an end.)
                        let was = of.iter().flat_map(|m| m.rings.iter().flatten()).fold(None, |b: Option<(Vec3, Vec3)>, p| Some(b.map_or((*p, *p), |(l, h)| (v3(l.x.min(p.x), l.y.min(p.y), l.z.min(p.z)), v3(h.x.max(p.x), h.y.max(p.y), h.z.max(p.z))))));
                        let room = if let Some(was) = was { Some(was) } else { pm.feats.iter().find(|f| f.name == sel.feature).and_then(|f| f.instances.iter().find(|x| x.number == t.instance)?.extent).or(pm.features.iter().find(|f| f.name == sel.feature).and_then(|f| f.extent)).filter(|_| inner(&t.role).is_empty()) };
                        if room.is_none() {
                            more.extend(beside(f, t));
                        }
                        Some(match room {
                            Some((lo, hi)) => vec![whole.within([(0, lo.x, hi.x), (1, lo.y, hi.y), (2, lo.z, hi.z)].into_iter().map(|(a, lo, hi)| (a, lo - 1e-3, hi + 1e-3)).collect::<Vec<_>>())],
                            None => vec![whole.clone()],
                        })
                    }
                };
                match took {
                    Some(v) => own.extend(v.into_iter().filter(|p| p.area > 0.0).map(|p| FacePatch { names: vec![name(t)], ..p })),
                    // (Under its own name all of it is taken, and what that adds is warned of.)
                    None if *t == f.tag => {
                        more.extend(beside(f, t));
                        own.push(whole.clone());
                    }
                    None => {
                        debug_assert!(plane);
                        let with = format!("{part}.{}.{}", f.tag.feature, f.tag.role);
                        return Err(Some(located(
                            "E0641",
                            format!("`{part}.{}.{}` is level with `{with}` and one face with it, and which stretch of that is its own cannot be told: the part was bent after that", t.feature, t.role),
                            span,
                            format!("let it stand a little proud of `{with}` (0.02 mm will do), so that it has a face of its own, or name `{with}` and the stretch meant with `within`"),
                        )));
                    }
                }
            }
            if own.is_empty() {
                continue;
            }
            let own = FacePatch::joined(own);
            if own.area > 0.9995 * whole.area { picked.push(*k) } else { stretches.push(own) }
        }
        if picked.is_empty() && !stretches.is_empty() {
            return Ok(FacePatch { more, ..FacePatch::joined(stretches) });
        }
        if picked.is_empty() {
            let base = sel.feature.clone();
            let mut present: Vec<String> = body.faces.iter().filter(|f| f.tag.feature == base).map(|f| f.tag.role.clone()).collect();
            present.sort();
            present.dedup();
            // A face the feature made that a later feature removed, or one it never had.
            let made = self.ev.parts[i].feats.iter().find(|f| f.name == base).is_some_and(|f| f.instances.iter().any(|inst| inst.faces.iter().any(|(r, _)| roles.as_ref().is_some_and(|rs| rs.contains(r)))));
            let msg = match &roles {
                Some(r) if !made => format!("`{what}`: `{part}.{}` has no face `{}`", sel.feature, r.join(",")),
                Some(r) => {
                    // Cut away, or grown over by a later shape: what is just off its middle tells.
                    let feats = &self.ev.parts[i].feats;
                    let over = feats.iter().position(|f| f.name == crate::value::split_copy(&base).0).and_then(|k| {
                        let place = feats[k].instances.iter().flat_map(|inst| &inst.faces).find(|(x, p)| r.contains(x) && p.is_some())?.1.as_ref()?;
                        let q = place.frame.origin + place.frame.z * 0.05;
                        if !crate::inside_body(&body, q) {
                            return None;
                        }
                        let holds = |f: &&crate::FeatInfo| f.instances.iter().filter_map(|x| x.extent).any(|(lo, hi)| q.x > lo.x && q.x < hi.x && q.y > lo.y && q.y < hi.y && q.z > lo.z && q.z < hi.z);
                        let by: Vec<String> = feats[k + 1..].iter().filter(holds).filter(|f| self.ev.parts[i].added.contains(&f.name)).take(3).map(|f| format!("`{}`", f.name)).collect();
                        Some(if by.is_empty() { "covered by what is joined to it".to_string() } else { format!("{} covers it", by.join(" or ")) })
                    });
                    format!("`{what}`: `{part}.{}` has no face `{}` left in the finished part ({})", sel.feature, r.join(","), over.unwrap_or_else(|| "cut away, or it ran out of the part".to_string()))
                }
                None => format!("`{what}`: `{part}.{}` has no faces of its own left in the finished part (cut away later, or flush with a neighbour's and one with them)", sel.feature),
            };
            let joined = body.faces.iter().find(|f| roles.is_some() && f.merged.iter().any(|t| sel.has(t))).map(|f| format!("{part}.{}.{}", f.tag.feature, f.tag.role));
            let msg = if joined.is_some() { format!("`{what}`: that face is flush with a neighbour's and is one with it now") } else { msg };
            // `load 60 N on wheel.side(-y)`: a round side is one face, pushed the way asked for.
            let round = roles.as_ref().filter(|_| present.iter().any(|r| r == "side")).and_then(|r| r.first()?.strip_prefix("side(")?.strip_suffix(')')).filter(|w| world_way(w).is_some());
            // (Where each is: a number alone leaves counting points.)
            let places = || {
                let pm = &self.ev.parts[i];
                pm.feats.iter().find(|f| f.name == crate::value::split_copy(&sel.feature).0).map_or_else(|| present.join(", "), |f| crate::part::faces_and_places(Some(&body), &f.name, &f.instances))
            };
            // `side(lip)` is the one from `lip` on: the one that ends there is the one before it.
            let ends_there = || {
                let Some(point) = roles.as_ref().filter(|r| r.len() == 1).and_then(|r| r[0].strip_prefix("side(")?.strip_suffix(')')).filter(|w| crate::everyday::valid_point_name(w)) else { return String::new() };
                let Some(inst) = self.ev.parts[i].feats.iter().find(|f| f.name == base).and_then(|f| f.instances.first()) else { return String::new() };
                let sides: Vec<&str> = inst.faces.iter().map(|f| f.0.as_str()).filter(|r| r.starts_with("side(")).collect();
                let Some(k) = sides.iter().position(|r| r[5..].trim_end_matches(')') == point) else { return String::new() };
                // (A face's names stand together, its number last; which way round they go is the outline's.)
                let number = |r: &str| r[5..].trim_end_matches(')').parse::<usize>().ok();
                let Some(n) = sides[k..].iter().find_map(|r| number(r)) else { return String::new() };
                let last = sides.iter().filter_map(|r| number(r)).max().unwrap_or(n);
                let before = format!("side({})", if n > 1 { n - 1 } else { last });
                if last > 2 && present.contains(&before) { format!("`side({point})` is the side from `{point}` to the next point; the one that ends at `{point}` is `{part}.{}.{before}`. Or ", sel.feature) } else { String::new() }
            };
            let fix = match (&roles, present.is_empty()) {
                _ if let Some(w) = round => {
                    // (The wall at a cut's +x end is pushed toward +x, a boss's +x side toward -x.)
                    let cut = self.ev.parts[i].cuts.iter().any(|c| *c == crate::value::split_copy(&base).0);
                    let into = match w.split_at(1) { _ if cut && w.starts_with(['+', '-']) => w.to_string(), _ if cut => format!("+{w}"), ("-", a) => format!("+{a}"), ("+", a) => format!("-{a}"), (_, _) => format!("-{w}") };
                    format!("a round side is one face: write `{part}.{}.side`, and for a load the way it pushes, `load … on {part}.{}.side toward {into}`", sel.feature, sel.feature)
                }
                _ if let Some(j) = &joined => format!("name the face it is part of, `{j}`, and the stretch meant with `within`"),
                // A cut's closed end is its `floor` when it goes in from a face, and its `opening`
                // when it is drawn from its open end up (a groove in an underside, by coordinates).
                (Some(r), false) if r.iter().any(|r| matches!(r.as_str(), "top" | "bottom" | "floor" | "opening")) && present.iter().filter(|p| matches!(p.as_str(), "floor" | "opening")).count() == 1 => {
                    let end = present.iter().find(|p| matches!(p.as_str(), "floor" | "opening")).expect("one of them");
                    format!("did you mean `{part}.{}.{end}`? That is the cut's closed end; its other faces: {}", sel.feature, present.iter().filter(|p| *p != end).cloned().collect::<Vec<_>>().join(", "))
                }
                _ if let Some(r) = &leaning => format!("did you mean `{part}.{}.{r}`? It is the one nearest to facing that way", sel.feature),
                (_, true) => "name a face that is still there (the digest lists each feature)".to_string(),
                // `side` of a six-sided pocket: all its walls at once.
                (Some(r), false) if r.len() == 1 && r[0] == "side" && present.iter().filter(|p| p.starts_with("side(")).count() > 1 => {
                    let walls: Vec<String> = present.iter().filter(|p| p.starts_with("side(")).map(|p| format!("{part}.{}.{p}", sel.feature)).collect();
                    format!("it has a wall for each side of its outline: `{part}.{}` is the whole of it, `{}` one side. Where each is: {}", sel.feature, walls[0], places())
                }
                (Some(r), false) => match r.first().and_then(|r| suggest(r, present.iter().map(String::as_str))) {
                    Some(s) => format!("did you mean `{part}.{}.{s}`? Its faces: {}", sel.feature, places()),
                    None => format!(
                        "{}{}write `{part}.{}.` and one of its faces: {}",
                        ends_there(),
                        // (`side(crown)` where the point named is the last one before the axis.)
                        if r.first().is_some_and(|r| r.starts_with("side(") && !r[5..].starts_with(|c: char| c.is_ascii_digit() || c == '+' || c == '-')) && self.ev.parts[i].features.iter().any(|f| f.name == base && f.summary.starts_with("revolve")) {
                            "a named side is the one that starts at that point, and one that runs along the axis of a `revolve` leaves no face; "
                        } else {
                            ""
                        },
                        sel.feature,
                        places()
                    ),
                },
                (None, false) => format!("its faces are: {}", present.join(", ")),
            };
            return Err(Some(located("E0641", msg, span, fix)));
        }
        // (By the name that was meant: a face can be all of a foot, and go by the web that stands on it.)
        let called = |k: usize| {
            let own = &body.faces[k].tag;
            let t = named.iter().find(|x| x.0 == k).filter(|x| !x.1.contains(own)).map_or(own, |x| &x.1[0]);
            format!("{}.{}", t.feature, t.role)
        };
        let mut names: Vec<String> = picked.iter().map(|&k| called(k)).collect();
        names.dedup();
        let m = self.mesh(i).expect("the part has a body");
        let p = FacePatch::from_mesh(m, |f| picked.contains(&f), names).exact(&body, &picked);
        if p.area <= 0.0 {
            return Err(Some(located("E0641", format!("`{what}` has no area"), span, "name a face, not an edge")));
        }
        let p = if stretches.is_empty() { p } else { FacePatch::joined(std::iter::once(p).chain(stretches).collect()) };
        Ok(FacePatch { more, ..p })
    }

    /// A point, put on the surface of the nearest made part.
    fn point(&mut self, q: Vec3, span: Span) -> Result<Spot, Option<Diag>> {
        let mut best: Option<(f64, usize, Vec3)> = None;
        for i in 0..self.ev.parts.len() {
            if self.ev.parts[i].given || self.only.is_some_and(|k| k != i) {
                continue;
            }
            let Some(m) = self.mesh(i) else { continue };
            let patch = FacePatch::from_mesh(m, |_| true, Vec::new());
            let p = patch.nearest(q);
            let d = (p - q).length();
            if best.is_none_or(|b| d < b.0) {
                best = Some((d, i, p));
            }
        }
        match best {
            Some((d, i, p)) if d <= 1.0 => Ok(Spot::Point(i, p)),
            Some((d, i, p)) if self.ev.parts[i].body.as_ref().is_some_and(|b| crate::inside_body(b, q)) => Err(Some(located(
                "E0641",
                format!("the point {} is inside `{}`, {} mm under its surface", crate::checks::pt(q), self.ev.parts[i].name, trim((d * 10.0).round() / 10.0)),
                span,
                format!("put it on the surface: the nearest point of it is {}", crate::checks::pt(p)),
            ))),
            Some((d, i, p)) => Err(Some(located(
                "E0641",
                format!("the point {} is {} mm from the nearest part, `{}` (its surface is nearest at {})", crate::checks::pt(q), trim((d * 10.0).round() / 10.0), self.ev.parts[i].name, crate::checks::pt(p)),
                span,
                format!("a load acts on a part: put the point on its surface, or name a face (`{}.<feature>.<face>`)", self.ev.parts[i].name),
            ))),
            None => Err(Some(located("E0641", "there is no made part for the point to be on", span, "loads act on made parts"))),
        }
    }
}

/// A direction: `-z`, `+x+y`, `{x: 1, z: -1}`.
fn direction(v: &Value) -> Option<Vec3> {
    let d = match v {
        Value::Dir(s) => {
            let mut acc = Vec3::ZERO;
            let mut sign = 1.0;
            for c in s.chars() {
                match c {
                    '+' => sign = 1.0,
                    '-' => sign = -1.0,
                    'x' => acc = acc + Vec3::X * sign,
                    'y' => acc = acc + Vec3::Y * sign,
                    'z' => acc = acc + Vec3::Z * sign,
                    _ => return None,
                }
            }
            acc
        }
        Value::Record(fs) => {
            let g = |n: &str| fs.iter().find(|(k, _)| k == n).and_then(|(_, v)| if let Value::Num(x, _) = v { Some(*x) } else { None }).unwrap_or(0.0);
            v3(g("x"), g("y"), g("z"))
        }
        Value::Point(p) => *p,
        // `toward [0, 1, -1]`, as after `along` and `slide`.
        Value::List(v) => match v.as_slice() {
            [Value::Num(x, _), Value::Num(y, _), Value::Num(z, _)] => v3(*x, *y, *z),
            _ => return None,
        },
        _ => return None,
    };
    (d.length() > 1e-12).then(|| d.normalized())
}

/// A direction as the digest prints it.
pub(crate) fn dir_text(d: Vec3) -> String {
    crate::part::lean_name(d)
}

/// The magnitude of a line, in internal units, or why it is the wrong kind.
fn corner_bits(t: &[Vec3; 3]) -> [u64; 9] {
    std::array::from_fn(|k| t[k / 3][k % 3].to_bits())
}

fn magnitude(kind: &str, v: &Value) -> Result<(f64, bool), String> {
    let Value::Num(x, d) = v else { return Err(format!("`{kind}` needs an amount, got {}", v.describe())) };
    let other = |d: Dim| match d {
        _ if d == Dim::PRESSURE => " (a pressure: `pressure 0.2 MPa on tank.inside`)",
        _ if d == Dim::TORQUE => " (a torque: `torque 2 N*m on shaft.end around +z`)",
        _ if d == Dim::FORCE || d == Dim::MASS => " (a force: `load 20 N at hook.tip toward -z`)",
        _ => "",
    };
    match kind {
        "load" => match ploceus_lang::units::as_force(*x, *d) {
            Some(f) => Ok((f, *d == Some(Dim::MASS))),
            None => Err(format!("`load` takes a force (N, kN) or a weight (g, kg), got {}{}", d.unwrap(), other(d.unwrap()))),
        },
        "pressure" => match d {
            None => Ok((*x, false)),
            Some(dd) if *dd == Dim::PRESSURE => Ok((*x, false)),
            Some(dd) if *dd == Dim::FORCE || *dd == Dim::MASS => Err(format!("`pressure` takes a pressure (Pa, kPa, MPa), got {dd} (a force spread over faces is `load 20 N on <faces> toward -z`)")),
            Some(dd) => Err(format!("`pressure` takes a pressure (Pa, kPa, MPa), got {dd}{}", other(*dd))),
        },
        _ => match d {
            None => Ok((*x, false)),
            Some(dd) if *dd == Dim::TORQUE => Ok((*x, false)),
            Some(dd) => Err(format!("`torque` takes a torque (N*mm, N*m), got {dd}{}", other(*dd))),
        },
    }
}

/// Read every load line of the design against the built parts: the load cases, and the
/// problems with them.
pub(crate) fn read(ev: &Ev, file: &File) -> (Vec<LoadCase>, Vec<Diag>) {
    let mut diags = Vec::new();
    let mut shared: Vec<&LoadLine> = Vec::new();
    let mut named: Vec<(String, Span, Vec<&LoadLine>)> = Vec::new();
    for it in &file.items {
        let Item::Loads { case, lines, .. } = it else { continue };
        // Thermal and airflow lines (`heat`, `ambient`, `fan`) are read by `sim`.
        let all_lines = lines;
        let lines: Vec<&LoadLine> = lines.iter().filter(|l| !crate::physics::is_sim_line(&l.kind.name)).collect();
        if lines.is_empty() && !all_lines.is_empty() {
            continue;
        }
        match case {
            None => shared.extend(lines.iter().copied()),
            Some(c) => {
                if c.name == "main" && lines_outside(file) {
                    diags.push(
                        Diag::error("E0643", "`main` is the load case of the lines outside any `loadcase`", c.span)
                            .fix("give this case another name, or move the loads outside a `loadcase` into it"),
                    );
                    continue;
                }
                if named.iter().any(|(n, _, _)| *n == c.name) {
                    diags.push(Diag::error("E0643", format!("load case `{}` is defined twice", c.name), c.span).fix("rename one, or merge their lines"));
                    continue;
                }
                named.push((c.name.clone(), c.span, lines));
            }
        }
    }
    // Two `gravity` lines in the same place: one would be dropped without a word.
    for ls in std::iter::once(&shared).chain(named.iter().map(|(_, _, ls)| ls)) {
        for l in ls.iter().filter(|l| l.kind.name == "gravity").skip(1) {
            diags.push(Diag::error("E0643", "a load case has one `gravity` line", l.kind.span).fix("keep one: `gravity 2 toward +x` is twice the weight toward +x"));
        }
    }
    if shared.is_empty() && named.is_empty() {
        return (Vec::new(), diags);
    }
    let mut r = Resolver { ev, meshes: HashMap::new(), only: None, stretched: false, told: Vec::new() };
    // Each line once: a shared line is in every case, but reported once.
    // (By the line itself: lines a `for` repeats are written in one place.)
    let mut resolved: HashMap<*const LoadLine, Option<Resolved>> = HashMap::new();
    let mut all: Vec<&LoadLine> = shared.clone();
    for (_, _, ls) in &named {
        all.extend(ls.iter().copied());
    }
    for l in &all {
        let k = *l as *const LoadLine;
        if resolved.contains_key(&k) {
            continue;
        }
        let res = match resolve_line(&mut r, l) {
            Ok(x) => Some(x),
            Err(d) => {
                diags.extend(d);
                None
            }
        };
        resolved.insert(k, res);
    }
    // Top-level supports and gravity hold in every case; top-level loads are the case `main`.
    let common: Vec<&LoadLine> = shared.iter().copied().filter(|l| matches!(l.kind.name.as_str(), "fixed" | "rests" | "gravity")).collect();
    let mut cases: Vec<(String, Vec<&LoadLine>)> = Vec::new();
    if named.is_empty() || shared.len() > common.len() {
        cases.push(("main".to_string(), shared.clone()));
    }
    cases.extend(named.iter().map(|(n, _, ls)| (n.clone(), common.iter().copied().chain(ls.iter().copied()).collect())));
    let mut out = Vec::new();
    for (name, lines) in cases {
        let mut case = LoadCase { name: name.clone(), loads: Vec::new(), supports: Vec::new(), gravity: None, refused: None, room: None, heated: false, through: Vec::new() };
        (case.room, case.heated) = crate::stated::room(ev, file, &name, &named.iter().map(|n| n.0.as_str()).collect::<Vec<_>>());
        // (A `fixed` line that could not be read says so itself.)
        let lost = lines.iter().any(|l| matches!(l.kind.name.as_str(), "fixed" | "rests") && resolved.get(&(*l as *const LoadLine)).is_none_or(|r| r.is_none()));
        for l in lines {
            match resolved.get(&(l as *const LoadLine)).cloned().flatten() {
                Some(Resolved::Load(x)) => case.loads.extend(x),
                Some(Resolved::Supports(s)) => case.supports.extend(s),
                // A case's own `gravity` replaces the shared one.
                Some(Resolved::Gravity(g)) => case.gravity = Some(g),
                // (Solved without it, a check would hold for loads the design does not have.)
                None => {
                    let what: Vec<String> = std::iter::once(l.kind.name.clone()).chain(l.value.as_ref().map(crate::expr::render)).chain(l.clauses.iter().filter(|c| matches!(c.kw.name.as_str(), "on" | "at")).filter_map(|c| c.value.as_ref()).map(crate::expr::render)).collect();
                    case.refused.get_or_insert_with(|| format!("the line `{}` of case {name} could not be read, so nothing is solved without it: see `problems`", what.join(" ")));
                }
            }
        }
        for s in &case.supports {
            if let Some(d) = one_with_more(ev, s, &case.loads).filter(|d| !diags.iter().any(|x: &Diag| x.code == d.code && x.span == d.span)) {
                diags.push(d);
            }
        }
        for l in &case.loads {
            if let Some(d) = pushed_beside(ev, l).or_else(|| slides_along(ev, l)).filter(|d| !diags.iter().any(|x: &Diag| x.code == d.code && x.span == d.span)) {
                diags.push(d);
            }
        }
        // Nothing holds the parts: a solver has nothing to push against.
        // (Standing on something is enough while the loads press it down.)
        let pressed = |s: &Support| case.loads.iter().any(|l| l.part == s.part && l.resultant().dot(s.faces.normal) > 1e-9) || case.gravity.as_ref().is_some_and(|g| g.accel.dot(s.faces.normal) > 0.0);
        if !case.supports.iter().any(|s| !s.pushes || pressed(s)) && (!case.loads.is_empty() || case.gravity.is_some()) && !lost {
            let span = named.iter().find(|(n, _, _)| *n == name).map(|x| x.1).or_else(|| shared.first().map(|l| l.span)).unwrap_or_default();
            let parts: Vec<String> = {
                let mut v: Vec<String> = case.loads.iter().map(|l| l.part.clone()).collect();
                v.dedup();
                v
            };
            let on = parts.first().cloned().unwrap_or_else(|| "part".into());
            diags.push(
                Diag::warning("W0640", format!("load case `{name}` has loads but nothing holding the parts still, so deflection and stress cannot be worked out"), span)
                    .fix(format!("add the faces it is held by: `fixed {on}.<feature>.<face>` (where it is screwed or clamped), or, for something that only stands there, `rests {on}.<feature>.bottom` with loads that press it down")),
            );
        }
        // A push on the very faces that are held goes straight into what holds them.
        for l in case.loads.iter().filter(|l| l.spread) {
            let Some(f) = &l.faces else { continue };
            let held: std::collections::HashSet<[u64; 9]> = case.supports.iter().filter(|s| !s.pushes && s.part == l.part).flat_map(|s| s.faces.triangles.iter().map(corner_bits)).collect();
            let area = |t: &[Vec3; 3]| (t[1] - t[0]).cross(t[2] - t[0]).length();
            let (on, all) = f.triangles.iter().fold((0.0, 0.0), |(o, a), t| (o + if held.contains(&corner_bits(t)) { area(t) } else { 0.0 }, a + area(t)));
            if on > 0.5 * all && !diags.iter().any(|d: &Diag| d.code == "W0647" && d.span == l.span) {
                diags.push(
                    Diag::warning("W0647", format!("`{}` is pushed on and held still at once: {} of this load goes straight into what holds it and strains nothing", l.what, if on > 0.99 * all { "all".into() } else { format!("{}%", (100.0 * on / all).round()) }), l.span)
                        .fix("hold the part where it is screwed, glued or clamped, and load the face something presses on; `loads` in the digest lists which faces each line found"),
                );
            }
        }
        // Pushed as hard one way as the other at one place: nothing is left of either.
        for (i, a) in case.loads.iter().enumerate() {
            for b in &case.loads[i + 1..] {
                if a.kind != LoadKind::Force || b.kind != LoadKind::Force || a.part != b.part || a.moved.or(b.moved).is_some() || a.direction.dot(b.direction) > -0.999 || (a.magnitude - b.magnitude).abs() > 0.1 * a.magnitude.max(b.magnitude) {
                    continue;
                }
                let corners = |f: &FacePatch| f.triangles.iter().map(corner_bits).collect::<std::collections::HashSet<_>>();
                let one_place = match (&a.faces, &b.faces) {
                    (Some(f), Some(g)) if a.spread && b.spread => corners(f) == corners(g),
                    _ if !a.spread && !b.spread => (a.point - b.point).length() < 0.5,
                    _ => false,
                };
                if one_place && !diags.iter().any(|d: &Diag| d.code == "W0648" && d.span == b.span) {
                    diags.push(
                        Diag::warning("W0648", format!("in case `{name}`, `{}` and `{}` push the same place opposite ways: they cancel, so the part is solved as if neither were there", a.text, b.text), b.span)
                            .fix("if they come one at a time, give each a case of its own: `loadcase left { … }`, `loadcase right { … }`; if they pull the part apart or squeeze it, put each on the face it acts on"),
                    );
                }
            }
        }
        case.through = through(ev, file, &case);
        out.push(case);
    }
    diags.extend(rests_on_nothing(&mut r, &out));
    diags.append(&mut r.told);
    (out, diags)
}

/// What pushes on each part through others: a load (or the weight) of one that nothing holds, or that only lies against
/// something, goes on into all it lies on, is screwed to or welded to, and through those of them that nothing holds either. One
/// that is held hands on what is nearer to where the two meet than to where it is held. (A beam fixed at its far end that lay on
/// the tip of an arm and was loaded there left the arm 135 times safe, for 0.39.)
fn through(ev: &Ev, file: &File, case: &LoadCase) -> Vec<(String, String, f64)> {
    // (As near as parts count as touching where they are solved together.)
    const NEAR: f64 = 0.5;
    let held = |p: &crate::PartModel| p.fixed || case.supports.iter().any(|s| s.part == p.name && !s.pushes);
    let mut out = Vec::new();
    if case.supports.is_empty() {
        return out;
    }
    let n = ev.parts.len();
    let turned = |name: &str| case.loads.iter().any(|l| l.part == name && l.kind == LoadKind::Torque && l.magnitude != 0.0);
    // Each push on a part, how hard, where and which way: its loads and its weight.
    let pushes = |name: &str| -> Vec<(f64, Vec3, Vec3)> {
        let own = case.loads.iter().filter(|l| l.part == name && l.kind != LoadKind::Torque).map(|l| (l.resultant().length(), l.point, l.resultant()));
        let weight = case.gravity.as_ref().and_then(|g| g.parts.iter().find(|p| p.0 == name).map(|p| (p.1 * g.accel.length(), p.2, g.accel)));
        own.chain(weight).collect()
    };
    let bounds = |i: usize| ev.parts[i].body.as_ref().and_then(|b| b.bounds());
    // What holds a part nearest to a place, or what holds anything where that has none of its own; and how far that is.
    let hold_by = |i: usize, p: Vec3| {
        let by = |own: bool| case.supports.iter().filter(|s| !own || s.part == ev.parts[i].name).map(|s| s.faces.nearest(p)).min_by(|a, b| (*a - p).length().total_cmp(&(*b - p).length()));
        by(true).or_else(|| by(false))
    };
    let from_hold = |i: usize, p: Vec3| hold_by(i, p).map_or(f64::INFINITY, |h| (h - p).length());
    // What a push does to a part goes by how far out it is as well. (1100 N at the end of a long arm beside 60 kN next to its
    // wall was left out as a fiftieth of it, and is a sixth of what bends it.)
    let does = |i: usize, pushes: &[(f64, Vec3, Vec3)]| {
        let size = bounds(i).map_or(0.0, |(l, h)| (h - l).length());
        pushes.iter().map(|(f, p, _)| f * (from_hold(i, *p).min(1e6) + 0.1 * size)).sum::<f64>()
    };
    let screwed = |a: usize, b: usize| ev.screwed.iter().any(|(x, y)| (*x == ev.parts[a].name && *y == ev.parts[b].name) || (*y == ev.parts[a].name && *x == ev.parts[b].name));
    let touch = |a: usize, b: usize| screwed(a, b) || crate::near(ev, a, b, NEAR);
    // The nearest to a place of where two parts meet, by the boxes round them; and how far that is.
    let joint_by = |a: usize, b: usize, p: Vec3| {
        let ((l, h), (m, k)) = (bounds(a)?, bounds(b)?);
        let near = [0, 1, 2].map(|c| { let (x, y) = (l[c].max(m[c]), h[c].min(k[c])); p[c].clamp(x.min(y), x.max(y)) });
        Some(Vec3 { x: near[0], y: near[1], z: near[2] })
    };
    let from_joint = |a: usize, b: usize, p: Vec3| joint_by(a, b, p).map_or(f64::INFINITY, |q| (q - p).length());
    // Whether more than a tenth of a push goes on to there: of a beam held at its one end and propped at the other, as much as
    // `a² (3 l − a) / 2 l³` of what is `a` from where it is held. (By which of the two is nearer, a load at half its length was not told
    // of, and brings a third.)
    // (A beam, with the push between what holds it and where they meet, and not a block that is held right beside the push: that
    // by which is nearer.)
    let leans = |i: usize, j: usize, p: Vec3| {
        let (joint, hold) = (from_joint(i, j, p), from_hold(i, p));
        let (l, size) = (joint + hold, bounds(i).map_or(0.0, |(l, h)| (h - l).length()));
        // (And they meet at one place of it, not all along it: a clamp that slides on a tray is held by its screw.)
        let small = || bounds(i).zip(bounds(j)).is_some_and(|((a, b), (c, d))| (0..3).map(|k| (b[k].min(d[k]) - a[k].max(c[k])).max(0.0).powi(2)).sum::<f64>().sqrt() < 0.5 * l);
        let between = || hold_by(i, p).zip(joint_by(i, j, p)).is_some_and(|(a, b)| (a - b).length() > 0.9 * l);
        joint < 0.9 * hold || hold > 0.25 * size && hold * hold * (3.0 * l - hold) > 0.2 * l.powi(3) && small() && between()
    };
    // (A push does the same anywhere along its own line: from the top of an upright it is as far out as from the upright's foot.)
    let leans = |i: usize, j: usize, p: Vec3, way: Vec3| {
        let along = || {
            let (q, (lo, hi), l) = (joint_by(i, j, p)?, bounds(i)?, way.length());
            let u = if l > 0.0 { way * (1.0 / l) } else { return None };
            let to = p + u * (q - p).dot(u);
            Some(Vec3 { x: to.x.clamp(lo[0], hi[0]), y: to.y.clamp(lo[1], hi[1]), z: to.z.clamp(lo[2], hi[2]) })
        };
        leans(i, j, p) || along().is_some_and(|p| leans(i, j, p))
    };
    // (Welded or glued by what the lines say, whichever of its copies they name: read before those are worked out.)
    let stem = |name: &str| name.rsplit('.').next().unwrap_or(name).trim_end_matches(|c: char| c.is_ascii_digit() || c == '_').to_string();
    let lines: Vec<(String, String)> = file.items.iter().filter_map(|it| match it {
        Item::Weld { a, b, .. } | Item::Glue { a, b, .. } => Some((crate::expr::render(a), crate::expr::render(b))),
        _ => None,
    }).collect();
    let bonded = |a: &str, b: &str| {
        let is = |text: &str, name: &str| text.contains(&stem(name)) || !ev.parts.iter().any(|p| text.contains(&stem(&p.name)));
        lines.iter().any(|(x, y)| is(x, a) && is(y, b) || is(x, b) && is(y, a))
    };
    // One that is held, and pushed away from all of another that only lies against it, hands nothing on to it: the lip of a clamp,
    // pushed off the phone it grips, was said to press on the phone and on all that lies under it. By where the two meet, and by
    // which way that goes as the part tips about what holds it as well. (By where the load is, a stop that lay on an arm was let
    // off as the arm was pulled up from higher than it.)
    // (Where they do touch: by the boxes round them an arm with an upright on it is as high as that all along.)
    let met = |i: usize, j: usize, p: Vec3| {
        let on = crate::touching(ev, i, j, NEAR);
        if on.is_empty() { joint_by(i, j, p).into_iter().collect() } else { on }
    };
    let toward = |j: usize, q: Vec3, v: Vec3| bounds(j).is_some_and(|(m, k)| {
        let mid = Vec3 { x: 0.5 * (m[0] + k[0]), y: 0.5 * (m[1] + k[1]), z: 0.5 * (m[2] + k[2]) };
        v.dot(mid - q) > 1e-6 * v.length() * (mid - q).length()
    });
    let away = |i: usize, j: usize, p: Vec3, way: Vec3| {
        let (a, b, l) = (&ev.parts[i].name, &ev.parts[j].name, way.length());
        let (Some(h), Some((m, k))) = (hold_by(i, p), bounds(j)) else { return false };
        let behind = |q: Vec3| (0..8).all(|c| {
            let corner = Vec3 { x: if c & 1 == 0 { m[0] } else { k[0] }, y: if c & 2 == 0 { m[1] } else { k[1] }, z: if c & 4 == 0 { m[2] } else { k[2] } };
            (corner - q).dot(way) <= NEAR * l
        });
        !screwed(i, j) && !bonded(a, b) && l > 0.0 && met(i, j, p).into_iter().all(|q| behind(q) && !toward(j, q, (p - h).cross(way).cross(q - h)))
    };
    // What turns one that is held presses on what is in the way of that, as hard as its arm to there says. (Told of a load alone, a
    // prop beside a twisted arm was not.)
    let turns = |i: usize, j: usize| -> Vec<(f64, Vec3, Vec3)> {
        case.loads.iter().filter(|l| l.part == ev.parts[i].name && l.kind == LoadKind::Torque && l.magnitude != 0.0).filter_map(|l| {
            let h = hold_by(i, l.point)?;
            let at = |q: Vec3| {
                let goes = (l.direction * l.magnitude).cross(q - h);
                let arm = goes.length() / l.magnitude.abs();
                (arm > NEAR && toward(j, q, goes)).then(|| (l.magnitude.abs() / arm, q, goes))
            };
            met(i, j, l.point).into_iter().filter_map(at).min_by(|a, b| a.0.total_cmp(&b.0))
        }).collect()
    };
    for from in (0..n).filter(|&i| ev.parts[i].body.is_some()) {
        let name = &ev.parts[from].name;
        let (all, twists, own) = (pushes(name), turned(name), held(&ev.parts[from]));
        let much = all.iter().map(|x| x.0).sum::<f64>();
        if much < 1e-9 && !twists {
            continue;
        }
        // Where what is on it goes on to: of one that is held, only what is nearer to where they meet.
        let on = |j: usize| -> Vec<(f64, Vec3, Vec3)> { all.iter().copied().chain(if own { turns(from, j) } else { Vec::new() }).filter(|(_, p, way)| !own || !ev.parts[from].fixed && leans(from, j, *p, *way) && !away(from, j, *p, *way)).collect() };
        for first in (0..n).filter(|&j| j != from && ev.parts[j].body.is_some() && touch(from, j)) {
            let goes = on(first);
            let much = goes.iter().map(|x| x.0).sum::<f64>();
            if much < 1e-9 && (!twists || own) {
                continue;
            }
            let (mut seen, mut k) = (vec![from, first], 1);
            while k < seen.len() {
                for j in (0..n).filter(|&j| ev.parts[j].body.is_some()) {
                    if !seen.contains(&j) && !held(&ev.parts[seen[k]]) && touch(seen[k], j) {
                        seen.push(j);
                    }
                }
                k += 1;
            }
            // (What hangs on a held one alone takes nothing off it.)
            if own && !seen[1..].iter().any(|&j| ev.parts[j].fixed || case.supports.iter().any(|s| s.part == ev.parts[j].name)) {
                continue;
            }
            for &j in &seen[1..] {
                let to = &ev.parts[j].name;
                // (A cover that weighs a hundredth of what is on the part itself is not what it breaks by.)
                if !out.iter().any(|(a, b, _)| a == to && b == name) && (twists && !own || does(j, &goes) > 0.02 * does(j, &pushes(to))) {
                    out.push((to.clone(), name.clone(), much));
                }
            }
        }
    }
    out
}

/// Why the loads written on these parts (one, or all of a welded piece) are not all that pushes on them, in the case asked for or any.
pub(crate) fn reached(parts: &[&str], cases: &[LoadCase], named: Option<&str>) -> Option<String> {
    let (c, t) = cases.iter().filter(|c| named.is_none_or(|n| c.name == n)).find_map(|c| c.through.iter().filter(|t| parts.contains(&t.0.as_str()) && !parts.contains(&t.1.as_str())).max_by(|a, b| a.2.total_cmp(&b.2)).map(|t| (c, t)))?;
    let (p, by) = (&t.0, &t.1);
    Some(format!("case {} also pushes on `{p}` through `{by}` ({} N on that), and a check of one part does not see it: ask it with what is on it, `assembly_safety({p})`, or write what `{by}` does to it as a load on `{p}`, in a case without `{by}`, and ask of that, `case: …`", c.name, trim((t.2 * 10.0).round() / 10.0)))
}

/// A `rests` face that nothing is at and that the loads go away from, where a `reference` part
/// lies against another flat face of it: most likely that one was meant, and the wrong one miscounted.
fn rests_on_nothing(r: &mut Resolver, cases: &[LoadCase]) -> Vec<Diag> {
    const OUT: f64 = 0.1;
    let ev = r.ev;
    let mut diags: Vec<Diag> = Vec::new();
    // What is just outside a face there.
    let beside = |own: &str, p: &FacePatch, given: bool| {
        // (The middle of its larger triangles is enough: this looks for what the whole face lies on.)
        let mut by: Vec<usize> = (0..p.triangles.len()).collect();
        by.sort_by(|a, b| p.areas[*b].total_cmp(&p.areas[*a]));
        by.iter().take(8).find_map(|&k| {
            let t = &p.triangles[k];
            let q = (t[0] + t[1] + t[2]) * (1.0 / 3.0) + p.normals[k] * OUT;
            ev.parts.iter().find(|o| o.name != own && (o.given || !given) && o.body.as_ref().is_some_and(|b| b.bounds().is_some_and(|(lo, hi)| (0..3).all(|k| along(q, k) >= along(lo, k) && along(q, k) <= along(hi, k))) && crate::inside_body(b, q))).map(|o| o.name.clone())
        })
    };
    for s in cases.iter().flat_map(|c| &c.supports).filter(|s| s.pushes) {
        if diags.iter().any(|d| d.span == s.span) || s.faces.normal.length() < 0.5 {
            continue;
        }
        let mine = || cases.iter().filter(|c| c.supports.iter().any(|x| x.span == s.span));
        // (A load on another part comes through to this one. And only one that goes the other way is a
        // sign of a wrong face: a floor or a wall need not be drawn.)
        let into: Vec<f64> = mine().flat_map(|c| c.loads.iter().map(|l| l.resultant()).chain(c.gravity.as_ref().map(|g| g.accel))).filter(|f| f.length() > 1e-9).map(|f| f.normalized().dot(s.faces.normal)).collect();
        if mine().any(|c| c.refused.is_some()) || into.iter().any(|x| *x > 0.2) || !into.iter().any(|x| *x < -0.7) || beside(&s.part, &s.faces, false).is_some() {
            continue;
        }
        let Some(i) = ev.parts.iter().position(|p| p.name == s.part) else { continue };
        let Some(body) = ev.parts[i].body.as_ref() else { continue };
        // (A stretch of a face is measured out, not miscounted.)
        let named: std::collections::HashSet<usize> = s.faces.face_of.iter().copied().collect();
        if named.iter().map(|k| ploceus_kernel::face_area_centroid(body, ploceus_kernel::FaceId(*k as u32)).0).sum::<f64>() > 1.1 * s.faces.area {
            continue;
        }
        let held: std::collections::HashSet<usize> = mine().flat_map(|c| &c.supports).filter(|x| x.part == s.part).flat_map(|x| x.faces.face_of.iter().copied()).collect();
        // (What pushes on it lies against it too, and so does a small thing let into it.)
        let loaded: std::collections::HashSet<usize> = mine().flat_map(|c| &c.loads).filter(|l| l.part == s.part).filter_map(|l| l.faces.as_ref()).flat_map(|f| f.face_of.iter().copied()).collect();
        let Some(m) = r.mesh(i) else { continue };
        let other = (0..body.faces.len()).filter(|k| !held.contains(k) && !loaded.contains(k) && matches!(body.surface_of(ploceus_kernel::FaceId(*k as u32)), ploceus_geom::Surface::Plane { .. })).find_map(|k| {
            let t = &body.faces[k].tag;
            let p = FacePatch::from_mesh(m, |f| f == k, vec![]);
            if p.area < s.faces.area {
                return None;
            }
            Some((format!("{}.{}", t.feature, t.role), beside(&s.part, &p, true)?))
        });
        let Some((face, with)) = other else { continue };
        diags.push(
            Diag::warning("W0642", format!("`rests {}`: nothing is there and the loads go away from it, so it holds nothing; `{with}` lies against `{}.{face}`", s.what, s.part), s.span)
                .fix(format!("`rests {}.{face}`, if `{with}` is what it leans on", s.part)),
        );
    }
    diags
}

/// Why `part` seems not to be loaded or held at all: a line naming it could not be read.
pub(crate) fn unread(part: &str, cases: &[LoadCase]) -> Option<String> {
    let named = |t: &str| t.split(|c: char| !(c.is_alphanumeric() || c == '_' || c == '.')).any(|w| w == part || w.strip_prefix(part).is_some_and(|r| r.starts_with('.')));
    cases.iter().filter_map(|c| c.refused.as_ref()).find(|t| named(t)).cloned()
}

/// How the reason starts that the force behind a `load 1.2 mm on …` was not found: what follows the
/// part as it bends finds it by itself.
pub(crate) const PUSHES: &str = "the force that pushes";

/// Whether something pushes on one of `parts` in this case: a load on it, or its own weight.
fn pushed(c: &LoadCase, parts: &[&str]) -> bool {
    c.loads.iter().any(|l| parts.contains(&l.part.as_str())) || c.gravity.as_ref().is_some_and(|g| g.parts.iter().any(|p| parts.contains(&p.0.as_str())))
}

/// Why the cases of `part` do not tell its whole story: one has a line on it that could not be read,
/// or loads it with nothing held at all. The worst of the others would pass for the worst of all.
pub(crate) fn amiss(part: &str, cases: &[LoadCase]) -> Option<String> {
    unread(part, cases).or_else(|| {
        let c = cases.iter().find(|c| c.supports.is_empty() && pushed(c, &[part]))?;
        // (Lines outside any case are not a case of their own where there are others.)
        (c.name != "main" || cases.len() == 1).then(|| unheld(&c.name, part))
    })
}

fn unheld(case: &str, part: &str) -> String {
    format!("case {case} loads `{part}` and nothing is held in it, so the worst case is not known: add its `fixed` line (outside the cases it counts in all of them), or ask of one case, `case: …`")
}

/// The same of parts that are solved together, where any of them may be the one held.
pub(crate) fn amiss_of_all(part: &str, cases: &[LoadCase]) -> Option<String> {
    amiss(part, cases).or_else(|| {
        let c = cases.iter().find(|c| c.supports.is_empty() && (c.name != "main" || cases.len() == 1) && (!c.loads.is_empty() || c.gravity.as_ref().is_some_and(|g| !g.parts.is_empty())))?;
        Some(unheld(&c.name, c.loads.first().map(|l| &l.part).or_else(|| c.gravity.as_ref().and_then(|g| Some(&g.parts.first()?.0))).map_or(part, |p| p.as_str())))
    })
}

/// Why the worst of the cases that load and hold `part` is not its worst: another pushes on it too, where
/// only other parts are held.
pub(crate) fn elsewhere(part: &str, cases: &[LoadCase]) -> Option<String> {
    elsewhere_of(&[part], cases)
}

/// The same of a part (the first) and all that is welded to it: any of them may be the one held.
pub(crate) fn elsewhere_of(parts: &[&str], cases: &[LoadCase]) -> Option<String> {
    let part = parts[0];
    let held = |c: &LoadCase| c.supports.iter().any(|s| parts.contains(&s.part.as_str()));
    let c = cases.iter().find(|c| !held(c) && c.loads.iter().any(|l| parts.contains(&l.part.as_str())) && (c.name != "main" || cases.len() == 1))?;
    let by = cases.iter().find(|c| held(c)).map_or("…", |c| c.name.as_str());
    Some(format!("case {0} loads `{part}` too, and `{part}` is not held in it, so its worst case is not known: hold it in that case as well (`fixed {part}.<feature>.<face>`), ask it with what it is on (`assembly_safety({part})`), or ask of one case (`case: {by}`)", c.name))
}

/// The load cases a check may name, for a message about one that is not there.
pub(crate) fn no_case(want: &str, cases: &[LoadCase]) -> String {
    if cases.is_empty() {
        return format!("no load case `{want}`: this file has no loads (those of a file it includes stay in that file: write them here)");
    }
    format!("no load case `{want}`; the cases are {}", cases.iter().map(|c| c.name.as_str()).collect::<Vec<_>>().join(", "))
}

/// A face that is one with a neighbour level with it, and so goes further than its name says.
struct Shared<'a> {
    /// The features it is named after, and those level with them.
    own: Vec<&'a str>,
    others: Vec<&'a str>,
    /// The room its own features take up.
    boxes: Vec<(Vec3, Vec3)>,
    /// The bore of the tube it is the end of, whose middle is another's.
    ring: Option<f64>,
    /// The share of it that is the neighbours', and the middle of the rest.
    more: f64,
    middle: Vec3,
}

fn shared<'a>(ev: &'a Ev, part: &str, patch: &'a FacePatch) -> Option<Shared<'a>> {
    // (A stretch is what was named, and nothing more. One of them in a list said nothing of the rest of it.)
    let whole = |k: usize| patch.stretches.iter().all(|s| !s.faces.contains(&k));
    let pm = ev.parts.iter().find(|p| p.name == part)?;
    let body = pm.body.as_ref()?;
    let mut others: Vec<&str> = Vec::new();
    let mut own: Vec<&str> = Vec::new();
    let mut faces = patch.face_of.clone();
    faces.sort_unstable();
    faces.dedup();
    faces.retain(|&k| whole(k));
    for &k in &faces {
        let f = &body.faces[k];
        own.push(&f.tag.feature);
        others.extend(f.merged.iter().map(|t| t.feature.as_str()));
    }
    // (One line can name several of them.)
    own.extend(patch.names.iter().filter_map(|n| n.split('.').next()).filter(|n| others.contains(n)));
    others.retain(|o| !own.contains(o));
    others.sort_unstable();
    others.dedup();
    if others.is_empty() {
        return None;
    }
    let boxes: Vec<(Vec3, Vec3)> = pm.features.iter().filter(|f| own.contains(&f.name.as_str())).flat_map(|f| crate::copy_boxes(pm, f)).map(|b| b.1).collect();
    if boxes.is_empty() {
        return None;
    }
    // (Of a tube, only its ring: what is in the middle is another's.)
    let ring = pm.features.iter().find(|f| f.name == own[0]).filter(|_| own.len() == 1 && boxes.len() == 1).and_then(|f| f.summary.strip_prefix("tube d")?.split_once('/')?.1.split(' ').next()?.parse::<f64>().ok());
    let hollow = |p: Vec3| ring.is_some_and(|d| { let v = p - (boxes[0].0 + boxes[0].1) * 0.5; (v - patch.normal * v.dot(patch.normal)).length() < 0.5 * d - 0.05 });
    let inside = |p: Vec3| !hollow(p) && boxes.iter().any(|(lo, hi)| (0..3).all(|k| along(p, k) >= along(*lo, k) - 0.01 && along(p, k) <= along(*hi, k) + 0.01));
    let (mut mine, mut all, mut middle) = (0.0, 0.0, Vec3::ZERO);
    // (Cut first where its own room ends: a flat face has triangles that reach right across it, and a pad of 20 on a beam of 280
    // was missed by every spot looked at.)
    const CUT: usize = 60;
    let mut cut: Vec<([Vec3; 3], f64, bool)> = Vec::new();
    for ((t, a), k) in patch.triangles.iter().zip(&patch.areas).zip(&patch.face_of) {
        let mut m = Mesh { positions: t.to_vec(), triangles: vec![[0, 1, 2]], tri_face: vec![ploceus_kernel::FaceId(0)] };
        if whole(*k) && boxes.len() <= CUT {
            boxes.iter().for_each(|(lo, hi)| cut_mesh(&mut m, &vec![(0, lo.x, hi.x), (1, lo.y, hi.y), (2, lo.z, hi.z)].into()));
        }
        let of = m.triangles.iter().map(|t| t.map(|i| m.positions[i as usize]));
        cut.extend(of.map(|q| (q, a * tri_area(&q) / tri_area(t).max(1e-300), !whole(*k))));
    }
    for (t, a, named) in cut {
        const N: usize = 6;
        let (mut hit, mut sum) = (0, Vec3::ZERO);
        for i in 0..N {
            for j in 0..N - i {
                let (u, v) = ((i as f64 + 1.0 / 3.0) / N as f64, (j as f64 + 1.0 / 3.0) / N as f64);
                let p = t[0] + (t[1] - t[0]) * u + (t[2] - t[0]) * v;
                if named || inside(p) {
                    hit += 1;
                    sum = sum + p;
                }
            }
        }
        let each = a / (N * (N + 1) / 2) as f64;
        mine += each * hit as f64;
        middle = middle + sum * each;
        all += a;
    }
    let more = 1.0 - mine / f64::max(all, 1e-12);
    (mine > 0.0).then(|| Shared { own, others, boxes, ring, more, middle: middle * (1.0 / mine) })
}

/// A load on a face that is one with a level neighbour, where that puts it somewhere else than was named.
fn pushed_beside(ev: &Ev, l: &Load) -> Option<Diag> {
    let f = l.faces.as_ref().filter(|_| l.spread && !l.of_height)?;
    let Some(Shared { own, others, boxes, more, middle, .. }) = shared(ev, &l.part, f) else { return with_its_like(&l.part, f, &l.what, "is loaded further", l.span) };
    let off = (f.centroid - middle).length();
    let long = boxes.iter().map(|(lo, hi)| { let d = *hi - *lo; (0..3).filter(|k| along(f.normal, *k).abs() < 0.9).map(|k| along(d, k).powi(2)).sum::<f64>().sqrt() }).fold(0.0, f64::max);
    // (Round about the same middle it bends the part less: a beam held at both ends had two thirds of the stress.)
    let beside = off > 0.1 * long;
    let much = match l.kind {
        LoadKind::Pressure => more > 0.1,
        _ => more > 0.1,
    };
    if !much {
        return None;
    }
    let with = others.iter().map(|o| format!("`{o}`")).collect::<Vec<_>>().join(", ");
    let moved = if l.kind == LoadKind::Pressure { String::new() } else if !beside { ", and spread so far it bends the part less".into() } else { format!(", and its middle is {} mm from that of `{}`", trim((off * 10.0).round() / 10.0), own[0]) };
    Some(
        Diag::warning("W0641", format!("`{}` is loaded further than it names: that face is level with {with} and one with it, so {}% of the load goes on what is not `{}`{moved}", l.what, (100.0 * more).round(), own[0]), l.span)
            .fix(format!("load only its own stretch, with `within {}` on the line; where the load does rest on all of it, `accept W0641 {}` with that", stretch_in(&boxes, f.normal), l.part).replace("load only its own stretch, with", if f.stretches.is_empty() { "load only its own stretch, with" } else { "load only its own stretch, on a line of its own with its share, with" })),
    )
}

/// A push that only slides along the faces it is put on, where the same feature has a face that
/// takes it square on: most often a name given to the point a side ends at, not the one it starts at.
fn slides_along(ev: &Ev, l: &Load) -> Option<Diag> {
    let f = l.faces.as_ref().filter(|f| l.spread && !l.weight && !l.of_height && l.kind == LoadKind::Force && l.moved.is_none() && !f.normals.is_empty() && f.pushed(l.direction).is_none())?;
    if f.names.len() != 1 || f.normals.iter().any(|n| n.dot(l.direction).abs() >= 0.05) {
        return None;
    }
    // (Of a side called after its point only, and the side beside it: a rack shoved by its top edge, a
    // shelf leaned on at its front one are pushed that way.)
    let called = f.names[0].split_once(".side(").is_some_and(|(_, n)| n.starts_with(|c: char| c.is_alphabetic()));
    if !called || l.high != Vec3::ZERO {
        return None;
    }
    let feature = f.names[0].split('.').next()?;
    let body = ev.parts.iter().find(|p| p.name == l.part)?.body.as_ref()?;
    let beside: std::collections::HashSet<ploceus_kernel::FaceId> = f.face_of.iter().collect::<std::collections::HashSet<_>>().into_iter().flat_map(|k| body.edges_of_face(ploceus_kernel::FaceId(*k as u32))).flat_map(|e| body.edge_faces(e)).collect();
    // The face of it beside that one that looks back at the push.
    let near = body
        .faces
        .iter()
        .enumerate()
        .filter(|(_, x)| x.tag.feature == feature.split('[').next().unwrap_or(feature))
        .filter_map(|(k, x)| {
            let id = ploceus_kernel::FaceId(k as u32);
            let ploceus_geom::Surface::Plane { frame } = body.surface_of(id) else { return None };
            if !beside.contains(&id) || !x.tag.to_string().contains(".side(") {
                return None;
            }
            let n = frame.z * if x.sense { 1.0 } else { -1.0 };
            (n.dot(l.direction) < -0.9).then(|| (ploceus_kernel::face_area_centroid(body, id).1.distance(f.centroid), x.tag.to_string()))
        })
        .min_by(|a, b| a.0.total_cmp(&b.0))?;
    Some(
        Diag::warning("W0654", format!("`{}` is pushed along its own face, toward {}: nothing presses on it that way, it is only dragged", l.what, dir_text(l.direction)), l.span)
            .path(l.part.clone())
            .fix(format!("what sits or pushes there bears on `{}.{}`: load that (a name in an outline belongs to the side that starts at its point); where glue, a thread or friction does pull along the face, `accept W0654 {}` with that", l.part, near.1, l.part)),
    )
}

/// The stretch some boxes take up of a face that looks along `n`, as a line has it.
fn stretch_in(boxes: &[(Vec3, Vec3)], n: Vec3) -> String {
    let (lo, hi) = boxes.iter().fold(boxes[0], |b, x| (b.0.min(x.0), b.1.max(x.1)));
    let ways: Vec<String> = [("x", 0), ("y", 1), ("z", 2)].iter().filter(|w| along(n, w.1).abs() < 0.9).map(|(w, k)| format!("{w} {}..{}", trim((along(lo, *k) * 100.0).round() / 100.0), trim((along(hi, *k) * 100.0).round() / 100.0))).collect();
    ways.join(", ")
}

/// A face that is one with another of the same feature (of another line of its component, of another copy), where what is whose
/// cannot be told.
fn with_its_like(part: &str, f: &FacePatch, what: &str, does: &str, span: Span) -> Option<Diag> {
    let mut with: Vec<String> = f.more.iter().map(|m| format!("`{part}.{m}`")).collect();
    with.sort();
    with.dedup();
    if with.is_empty() {
        return None;
    }
    let with = with.join(", ");
    Some(Diag::warning("W0641", format!("`{what}` {does} than it names: that face is level with {with} and one with it, and which stretch of it is whose cannot be told"), span)
        .fix(format!("give only its own stretch, with `within` on the line, or let it stand a little proud of {with} (0.02 mm will do); where all of it is meant, `accept W0641 {part}` with that")))
}

/// A held face that is one with a neighbour level with it, where that holds much more than was
/// named, or a part of the design that is loaded.
fn one_with_more(ev: &Ev, s: &Support, loads: &[Load]) -> Option<Diag> {
    let pm = ev.parts.iter().find(|p| p.name == s.part)?;
    let Some(Shared { own, others, mut boxes, ring, more, .. }) = shared(ev, &s.part, &s.faces) else { return with_its_like(&s.part, &s.faces, &s.what, "holds more", s.span) };
    let names: Vec<&str> = loads.iter().filter(|l| l.part == s.part).filter_map(|l| l.faces.as_ref()).flat_map(|f| &f.names).filter_map(|n| n.split('.').next()).collect();
    let on = |f: &[&str]| names.iter().any(|n| f.contains(n));
    // (Loaded on what it names, it is most likely held there all over, as a plate taped to a wall is.)
    if !on(&others) && on(&own) || more < 0.1 {
        return None;
    }
    // (Of a round one, the square inside it: the corners of the one round it lie on the rest.)
    if boxes.len() == 1 && pm.features.iter().any(|f| f.name == own[0] && ["cylinder", "tube", "cone"].iter().any(|w| f.summary.starts_with(w))) {
        let (mid, half) = ((boxes[0].0 + boxes[0].1) * 0.5, (boxes[0].1 - boxes[0].0) * 0.5);
        boxes[0] = (mid - half * 0.7, mid + half * 0.7);
    }
    let with: Vec<String> = others.iter().map(|o| format!("`{o}`")).collect();
    Some(
        Diag::warning("W0641", format!("`{}` holds more than it names: that face is level with {} and one with it, so {}% of what is held is not `{}`, and nothing there can bend", s.what, with.join(", "), (100.0 * more).round(), own[0]), s.span)
            .fix(if ring.is_some() {
                format!("let {} end a little short of it (0.1 mm will do), so that only the ring is held", with.join(", "))
            } else {
                format!("hold only its own stretch, `{} {} within {}`, or a face that is not level with the rest; where all of it is truly held (glued or taped down), `accept W0641 {}` with that", if s.pushes { "rests" } else { "fixed" }, s.what, stretch_in(&boxes, s.faces.normal), s.part)
            }),
    )
}

/// Whether the design has load lines outside any `loadcase` other than `fixed` and `gravity`
/// (they make the case `main`).
fn lines_outside(file: &File) -> bool {
    file.items.iter().any(|it| matches!(it, Item::Loads { case: None, lines, .. } if lines.iter().any(|l| !matches!(l.kind.name.as_str(), "fixed" | "rests" | "gravity") && !crate::physics::is_sim_line(&l.kind.name))))
}

#[derive(Clone)]
enum Resolved {
    Load(Vec<Load>),
    Supports(Vec<Support>),
    Gravity(Gravity),
}

/// A clause's value as it is written: a stretch as `x -5..5, z 0..3`.
pub(crate) fn said_of(v: &Expr) -> String {
    let range = |(axis, v): &(ploceus_lang::ast::Ident, Expr)| match &v.kind {
        ExprKind::Range { lo, hi } => Some(format!("{} {}..{}", axis.name, crate::expr::render(lo), crate::expr::render(hi))),
        _ => None,
    };
    let sides = if let ExprKind::Record(sides) = &v.kind { sides.iter().map(range).collect::<Option<Vec<_>>>() } else { None };
    sides.filter(|s| !s.is_empty()).map_or_else(|| crate::expr::render(v), |s| s.join(", "))
}

/// `within x -90..-30, z 0..20`, or `within {x: -90..-30}`.
pub(crate) fn stretch_of(e: &Expr, eval: &dyn Fn(&Expr) -> Result<Value, Vec<Diag>>) -> Result<Vec<(usize, f64, f64)>, Vec<Diag>> {
    let bad = |span| vec![Diag::error("E0640", "`within` takes a stretch along x, y or z", span).fix("e.g. `fixed grip.body within x -90..-30`, or two at once: `within x 0..40, z 10..20`")];
    let ExprKind::Record(sides) = &e.kind else { return Err(bad(e.span)) };
    let mut out = Vec::new();
    for (axis, v) in sides {
        let k = match axis.name.as_str() {
            "x" => 0,
            "y" => 1,
            "z" => 2,
            _ => return Err(bad(axis.span)),
        };
        let ExprKind::Range { lo, hi } = &v.kind else { return Err(bad(v.span)) };
        let num = |e: &Expr| match eval(e)? {
            Value::Num(x, d) if d.is_none_or(|d| d == Dim::LENGTH || d.is_none()) => Ok(x),
            _ => Err(bad(e.span)),
        };
        let (a, b) = (num(lo)?, num(hi)?);
        out.push((k, a.min(b), a.max(b)));
    }
    if out.is_empty() { Err(bad(e.span)) } else { Ok(out) }
}

fn resolve_line(r: &mut Resolver, l: &LoadLine) -> Result<Resolved, Vec<Diag>> {
    r.stretched = l.clauses.iter().any(|c| c.kw.name == "within");
    let kind = l.kind.name.as_str();
    let clause = |k: &str| l.clauses.iter().find(|c| c.kw.name == k).and_then(|c| c.value.as_ref());
    let text = {
        let mut t = kind.to_string();
        if let Some(v) = &l.value {
            t += &format!(" {}", crate::expr::render(v));
        }
        for c in &l.clauses {
            if let Some(v) = &c.value {
                t += &format!(" {} {}", c.kw.name, said_of(v));
            }
        }
        t
    };
    let err1 = |d: Option<Diag>| d.into_iter().collect::<Vec<_>>();
    // Clauses a kind of line does not take.
    let allowed: &[&str] = match kind {
        "fixed" | "rests" => &["on", "within"],
        "gravity" => &["toward"],
        "pressure" => &["on", "at", "within", "cycles", "for"],
        "torque" => &["on", "at", "around", "cycles", "for"],
        _ => &["on", "at", "toward", "within", "cycles", "for", "height"],
    };
    if let Some(c) = l.clauses.iter().find(|c| !allowed.contains(&c.kw.name.as_str())) {
        return Err(vec![Diag::error("E0640", format!("`{kind}` does not take `{}`", c.kw.name), c.kw.span).fix(format!("`{kind}` takes {}", allowed.iter().map(|a| format!("`{a}`")).collect::<Vec<_>>().join(", ")))]);
    }
    let stretch = match clause("within") {
        None => None,
        Some(e) => Some((stretch_of(e, &|e| r.eval(e).map_err(|d| d.into_iter().collect()))?, e.span)),
    };
    // The stretch of the faces the line is about.
    let part_of = |i: usize, f: FacePatch, what: &str, r: &mut Resolver| -> Result<FacePatch, Vec<Diag>> {
        let Some((w, span)) = &stretch else { return Ok(f) };
        let p = f.within(w.clone());
        if p.area > 0.0 {
            return Ok(p);
        }
        let mut b = (v3(f64::INFINITY, f64::INFINITY, f64::INFINITY), v3(f64::NEG_INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY));
        for q in f.triangles.iter().flatten() {
            b = (b.0.min(*q), b.1.max(*q));
        }
        // (What is there instead, on a face level with it.)
        let there: Vec<String> = r.ev.parts[i].body.iter().flat_map(|body| f.stretches.iter().flat_map(|s| &s.faces).flat_map(|&k| std::iter::once(&body.faces[k].tag).chain(&body.faces[k].merged))).map(|t| format!("{}.{}", t.feature, t.role)).filter(|n| !f.names.iter().any(|x| x.split('[').next() == Some(n))).fold(Vec::new(), |mut v, n| { if !v.contains(&n) { v.push(n) } v });
        let level = if there.is_empty() { String::new() } else { format!(". Level with it {} {}: is that what is meant?", if there.len() == 1 { "is" } else { "are" }, there.iter().map(|n| format!("`{}.{n}`", r.ev.parts[i].name)).collect::<Vec<_>>().join(", ")) };
        // The faces of the same feature that do lie there: most often a neighbour was meant (a
        // named side is the one that starts at its point).
        let own: Vec<String> = (|| {
            let ev = r.ev;
            let (part, body) = (ev.parts[i].name.as_str(), ev.parts[i].body.as_ref()?);
            let m = r.mesh(i)?;
            let feature = what.strip_prefix(&format!("{part}."))?.split('.').next()?.to_string();
            let mut found: Vec<(f64, String)> = body.faces.iter().enumerate().filter(|(_, x)| x.tag.feature == feature).filter_map(|(k, x)| {
                let p = FacePatch::from_mesh(m, |q| q == k, Vec::new()).within(w.clone());
                (p.area > 0.0).then(|| (p.area, format!("`{part}.{feature}.{}`", x.tag.role)))
            }).collect();
            found.sort_by(|a, b| b.0.total_cmp(&a.0));
            found.dedup_by(|a, b| a.1 == b.1);
            found.truncate(4);
            Some(found.into_iter().map(|f| f.1).collect())
        })().unwrap_or_default();
        let own = if own.is_empty() { String::new() } else { format!("; there lie {}", own.join(", ")) };
        // (`side(jaw)`, by the name of a point.)
        let named = what.rsplit_once(".side(").map(|x| x.1.trim_end_matches(')')).filter(|n| n.starts_with(|c: char| c.is_alphabetic()));
        let own = named.map_or(own.clone(), |n| format!("{own} (`{n}` names the side that starts at that point, not the one that ends there)"));
        Err(vec![Diag::error("E0641", format!("nothing of `{what}` lies within that stretch of `{}`", r.ev.parts[i].name), *span).fix(format!("it runs from {} to {}{own}{level}", crate::checks::pt(b.0), crate::checks::pt(b.1)))])
    };
    match kind {
        "fixed" | "rests" => {
            let target = clause("on").expect("the parser gives `fixed` its faces");
            let items: Vec<&Expr> = match &target.kind {
                ExprKind::List(v) => v.iter().collect(),
                _ => vec![target],
            };
            let mut out = Vec::new();
            let mut errs = Vec::new();
            // (Faces of something that failed: said there, and this line holds less than it says.)
            let mut lost = false;
            for e in items {
                match r.spot(e) {
                    Ok(Spot::Faces(i, faces)) => match part_of(i, faces, &crate::expr::render(e), r) {
                        Ok(faces) => out.push(Support { pushes: kind == "rests", part: r.ev.parts[i].name.clone(), what: crate::expr::render(e), faces, span: e.span }),
                        Err(d) => errs.extend(d),
                    },
                    Ok(Spot::Point(..)) => errs.push(Diag::error("E0641", format!("`{kind}` holds faces, not a point"), e.span).fix("name the faces it is held by: `fixed wall.back`")),
                    Err(d) => {
                        lost = true;
                        errs.extend(d);
                    }
                }
            }
            if errs.is_empty() && !lost { Ok(Resolved::Supports(out)) } else { Err(errs) }
        }
        "gravity" => {
            let mut g = 1.0;
            if let Some(v) = &l.value {
                match r.eval(v).map_err(err1)? {
                    Value::Num(x, None) => g = x,
                    Value::Num(x, Some(d)) if d.is_none() => g = x,
                    Value::Num(x, Some(d)) if d == Dim::ACCELERATION => g = x / G_MM,
                    other => return Err(vec![Diag::error("E0640", format!("`gravity` takes how many g, or an acceleration (m/s2), got {}", other.describe()), v.span).fix("write `gravity` for the parts' own weight, or `gravity 2` for twice it")]),
                }
            }
            let dir = match clause("toward") {
                None => -Vec3::Z,
                Some(e) => {
                    let v = r.eval(e).map_err(err1)?;
                    direction(&v).ok_or_else(|| vec![Diag::error("E0642", format!("`toward` takes a direction like -z or {{x: 1, z: -1}}, got {}", v.describe()), e.span).fix("e.g. `gravity toward -y` for a part used on its side")])?
                }
            };
            let mut parts = Vec::new();
            for p in r.ev.parts.iter().filter(|p| !p.given && p.body.is_some()) {
                if let (Some((m, mat, _)), Some(mp)) = (crate::matprops::mass(p), p.mass_props()) {
                    // (As it prints: with its walls and infill.)
                    let w = crate::material::weight_of(p).zip(crate::material::mass_of(p)).map(|(w, (g, _))| (w.grams / g, w.at));
                    let (share, at) = w.unwrap_or((1.0, mp.centroid));
                    parts.push((p.name.clone(), m * share, at, mat));
                }
            }
            Ok(Resolved::Gravity(Gravity { accel: dir * (g * G_MM), parts, span: l.span }))
        }
        _ => {
            let value = l.value.as_ref().expect("the parser gives a load its amount");
            let v = r.eval(value).map_err(err1)?;
            // `load 1.2 mm on clip.lip toward +x`: how far it is pushed, not how hard.
            let moved = match &v {
                Value::Num(x, Some(d)) if kind == "load" && *d == Dim::LENGTH => Some(*x),
                _ => None,
            };
            if moved.is_some_and(|x| x <= 0.0) {
                return Err(vec![Diag::error("E0640", "how far a load pushes is more than 0 mm", value.span).fix("turn it round with `toward` instead of a minus sign")]);
            }
            // (Never guessed: 5 may be newtons or kilograms.)
            if matches!(&v, Value::Num(_, d) if d.is_none_or(|d| d.is_none())) {
                let much = crate::expr::render(value);
                let much = if matches!(value.kind, ExprKind::Binary { .. }) { format!("({much})") } else { much };
                return Err(vec![Diag::error("E0640", format!("`{kind} {much}` has no unit"), value.span).fix(match kind {
                    "torque" => format!("`torque {much} N*m …` or `torque {much} N*mm …`"),
                    "pressure" => format!("`pressure {much} MPa …` or `pressure {much} kPa …`"),
                    _ => format!("`load {much} N …` for a force, `load {much} kg …` for a weight, `load {much} mm …` to push it that far"),
                })]);
            }
            let v = if moved.is_some() { Value::Num(1.0, Some(Dim::FORCE)) } else { v };
            // (`torque k * 0.2 N*m`: the unit went to the last number alone.)
            let odd = matches!(&v, Value::Num(_, Some(d)) if !d.named());
            let (mag, is_mass) = magnitude(kind, &v).map_err(|m| vec![Diag::error("E0640", m, value.span).fix(match kind {
                "torque" if odd => "a unit belongs to the number just before it: put the sum in brackets, `torque (a / b) N*m on shaft.end`, or give the params their units",
                _ if odd => "a unit belongs to the number just before it: put the sum in brackets, `load (a / b) N on shelf.top toward -z`, or give the params their units",
                "pressure" => "e.g. `pressure 0.2 MPa on tank.inside`",
                "torque" => "e.g. `torque 2 N*m on shaft.end around +z`",
                _ => "e.g. `load 20 N at hook.tip toward -z`, or a weight: `load 2 kg on shelf.top`",
            })])?;
            let (target, spread) = match (clause("on"), clause("at")) {
                (Some(e), None) => (e, true),
                (None, Some(e)) => (e, false),
                // `load 5 N at {…} on pinion`: where two parts touch, the one it pushes on.
                (Some(p), Some(e)) if matches!(r.eval(p), Ok(Value::Part(_))) => {
                    if let Ok(Value::Part(i)) = r.eval(p) {
                        r.only = Some(i);
                    }
                    (e, false)
                }
                (Some(_), Some(e)) => return Err(vec![Diag::error("E0640", format!("`{kind}` acts `on` faces or `at` a point, not both"), e.span).fix("keep one; with `at` a point, `on` can name the part it pushes on where two touch: `load 5 N at {x: 0, y: 0, z: 10} on pinion toward -x`")]),
                (None, None) => {
                    let ex = match kind {
                        "pressure" => "pressure 0.2 MPa on tank.inside",
                        "torque" => "torque 2 N*m on shaft.end around +z",
                        _ => "load 20 N at hook.tip toward -z",
                    };
                    return Err(vec![Diag::error("E0640", format!("`{kind}` needs where it acts"), l.kind.span).fix(format!("e.g. `{ex}`"))]);
                }
            };
            let mut items: Vec<(&Expr, FacePatch)> = Vec::new();
            let spot = match &target.kind {
                ExprKind::List(v) if spread => {
                    let (mut part, mut all) = (None, Vec::new());
                    for e in v {
                        match r.spot(e).map_err(err1)? {
                            Spot::Faces(i, _) if part.is_some_and(|p| p != i) => {
                                return Err(vec![Diag::error("E0641", format!("one `{kind}` line loads one part, and these faces are of two"), e.span).fix("write a line for each part, with its share of the load")]);
                            }
                            Spot::Faces(i, f) => {
                                part = Some(i);
                                items.push((e, f.clone()));
                                all.push(f);
                            }
                            Spot::Point(..) => return Err(vec![Diag::error("E0641", "several places on one line are faces, not points", e.span).fix("name faces, or write a line for each point, with its share of the load")]),
                        }
                    }
                    Ok(Spot::Faces(part.expect("the parser gives two or more"), FacePatch::joined(all)))
                }
                _ => r.spot(target),
            };
            r.only = None;
            let spot = spot.map_err(err1)?;
            let (part, point, faces) = match spot {
                Spot::Faces(i, f) => {
                    let f = part_of(i, f, &crate::expr::render(target), r)?;
                    // (Of a flat face its middle, also where that is in a hole: what goes through the hole
                    // pushes all round it, not on the nearest spot of its rim.)
                    // (Nor of a row of posts on the one that happens to be nearest: it is on all of them.)
                    let at = if f.normals.iter().all(|n| n.dot(f.normal) > 0.999) || f.apart() { f.centroid } else { f.nearest(f.centroid) };
                    (i, at, Some(f))
                }
                Spot::Point(i, p) => (i, p, None),
            };
            if let (Some((_, span)), None) = (&stretch, &faces) {
                return Err(vec![Diag::error("E0640", "`within` picks a stretch of faces, and this acts at a point", *span).fix("leave it out, or name faces: `load 20 N on shelf.top toward -z within x 0..40`")]);
            }
            if kind == "pressure" && faces.is_none() {
                return Err(vec![Diag::error("E0641", "a pressure acts on faces, not at a point", target.span).fix("name the faces it pushes on: `pressure 0.2 MPa on tank.inside`")]);
            }
            let axis_word = if kind == "torque" { "around" } else { "toward" };
            let given = match clause(axis_word) {
                None => None,
                Some(e) => {
                    let v = r.eval(e).map_err(err1)?;
                    Some(direction(&v).ok_or_else(|| vec![Diag::error("E0642", format!("`{axis_word}` takes a direction like -z or {{x: 1, z: -1}}, got {}", v.describe()), e.span).fix(format!("e.g. `{axis_word} -z`"))])?)
                }
            };
            let normal = faces.as_ref().map(|f| f.normal).filter(|n| n.length() > 0.5);
            // (Several faces that look different ways have no one way into them.)
            let apart = matches!(target.kind, ExprKind::List(_)) && faces.as_ref().is_some_and(|f| f.normals.iter().any(|n| n.dot(f.normal) < 0.999));
            if kind != "pressure" && given.is_none() && !is_mass && apart {
                let ask = if kind == "torque" { "`around +z` (or another axis)" } else { "`toward -z` (or another direction)" };
                return Err(vec![Diag::error("E0642", "these faces look different ways, so which way does it push?", target.span).fix(format!("add {ask} after them, or write a line for each with its share"))]);
            }
            // The walls of a hole, or a whole rib with both its sides: they face every way, and what
            // little is left over once they cancel is no direction anyone meant.
            if kind == "load" && given.is_none() && !is_mass
                && let Some(f) = faces.as_ref().filter(|f| f.leans() < 0.5)
                && normal.is_some()
            {
                let part_name = &r.ev.parts[part].name;
                let mut one: Vec<&String> = f.names.iter().collect();
                one.dedup();
                let one = if one.len() > 1 { format!(", or name the one face it pushes on: {}", one.iter().take(6).map(|n| format!("`{part_name}.{n}`")).collect::<Vec<_>>().join(", ")) } else { String::new() };
                return Err(vec![Diag::error("E0642", format!("`{}` faces several ways, so which way does it push?", crate::expr::render(target)), target.span).fix(format!("add `toward -z` (or another direction) after it{one}"))]);
            }
            let direction = match (kind, given) {
                (_, Some(d)) => d,
                // A pressure pushes into the faces; its mean direction is for the digest.
                ("pressure", None) => normal.map(|n| -n).unwrap_or(Vec3::ZERO),
                // A weight hangs down.
                ("load", None) if is_mass => -Vec3::Z,
                // (Never guessed: a force on a face may as well pull on it or drag along it, and which it
                // is decides whether the part holds.)
                ("load", None) => return Err(vec![Diag::error("E0642", "which way does it push?", target.span).fix(match normal {
                    Some(n) => format!("into the face: `toward {}`; or another direction, after where it acts", crate::part::written_dir(-n)),
                    None => "add `toward -z` (or another direction) after where it acts".into(),
                })]),
                (_, None) => return Err(vec![Diag::error("E0642", "about which axis, and which way round?", target.span).fix(match normal {
                    Some(n) => format!("add `around {}`, counterclockwise as seen looking at the face, or `around {}`", crate::part::written_dir(n), crate::part::written_dir(-n)),
                    None => "add `around +z` (or another axis)".into(),
                })]),
            };
            // (Less than nothing one way is as much the other way; a pressure's is suction.)
            let turned = kind != "pressure" && (mag < 0.0 || moved.is_some_and(|m| m < 0.0));
            let (mag, moved, direction) = if turned { (mag.abs(), moved.map(f64::abs), -direction) } else { (mag, moved, direction) };
            let kind = match kind {
                "pressure" => LoadKind::Pressure,
                "torque" => LoadKind::Torque,
                _ => LoadKind::Force,
            };
            // What sits in a hole pushes on one side of it alone. But of faces of two features, one of them turned from the push,
            // nothing went on that one, unsaid: an arm pushed from below passed as if it were not loaded.
            if kind == LoadKind::Force && faces.as_ref().is_some_and(|f| f.pushed(direction).is_some()) {
                let of = |f: &FacePatch| f.names.first().and_then(|n| n.split('.').next()).map(str::to_string);
                let turned = |f: &FacePatch| f.normals.iter().all(|n| n.dot(direction) > -1e-6);
                if let Some((e, _)) = items.iter().find(|x| turned(&x.1) && items.iter().any(|y| !turned(&y.1) && of(&y.1) != of(&x.1))) {
                    let what = crate::expr::render(e);
                    let way = dir_text(direction);
                    return Err(vec![Diag::error("E0641", format!("`{what}` does not face this push, so none of it would go there, and all of it on the others"), e.span).fix(format!("where it is pulled that way, write a line of its own with its share: `load … on {what} toward {way}`; else leave it out"))]);
                }
            }
            let high = match clause("height") {
                None => Vec3::ZERO,
                Some(e) if kind != LoadKind::Force || moved.is_some() => return Err(vec![Diag::error("E0640", format!("`height` is how far off the face a weight or a force acts, and this is {}", if moved.is_some() { "how far it is pushed".to_string() } else { if kind == LoadKind::Torque { "a torque".into() } else { "a pressure".into() } }), e.span).fix("`load 1.2 kg on deck.top height 35 mm`, `load 20 N on deck.top height 35 mm toward +x`")]),
                Some(e) => match r.eval(e).map_err(err1)? {
                    // (A hole's wall with a flat or a point on one side faces that way a little more
                    // than the others: that is not the way off it.)
                    Value::Num(x, d) if x >= 0.0 && d.is_none_or(|d| d == Dim::LENGTH || d.is_none()) => match normal.filter(|_| faces.as_ref().is_none_or(|f| f.normals.is_empty() || f.leans() > 0.5)) {
                        Some(n) => n * x,
                        None => return Err(vec![Diag::error("E0640", "a height is over flat faces, and these look every way", e.span).fix("name the flat face it sits on, or is held by (for what stands in a hole, the face the hole goes into)")]),
                    },
                    v => return Err(vec![Diag::error("E0640", format!("`height` takes how far off the face it acts, got {}", v.describe()), e.span).fix("e.g. `load 1.2 kg on deck.top height 35 mm`")]),
                },
            };
            let said = |k: &str, dim: Dim| clause(k).and_then(|e| match r.ev.eval(e, None, false) { Ok(Value::Num(x, d)) if d.unwrap_or(Dim::NONE) == dim && x > 0.0 => Some(x), _ => None });
            let load = Load { kind, part: r.ev.parts[part].name.clone(), what: match &target.kind { ExprKind::List(v) if spread => v.iter().map(crate::expr::render).collect::<Vec<_>>().join(" and "), _ => crate::expr::render(target) }, point, faces, spread, direction, magnitude: mag, moved, cycles: said("cycles", Dim::NONE), hours: said("for", Dim::TIME).map(|s| s / 3600.0), weight: is_mass, high, of_height: false, text, span: l.span };
            // Off to one side of where it sits (on a wall) it twists that too.
            let twist = high.cross(direction * mag);
            let more = (twist.length() > 1e-6 * mag.abs() && twist.length() > 0.0).then(|| Load { kind: LoadKind::Torque, direction: twist.normalized(), magnitude: twist.length(), weight: false, high: Vec3::ZERO, of_height: true, ..load.clone() });
            Ok(Resolved::Load(std::iter::once(load).chain(more).collect()))
        }
    }
}

/// The other features that end in a flat support's faces: held there too, though only one was named, or left out where the face
/// is known to be shared.
fn ends_there(m: &crate::Model, s: &Support) -> String {
    let (Some(pm), n) = (m.parts.iter().find(|p| p.name == s.part), s.faces.normal) else { return String::new() };
    let Some(first) = s.faces.triangles.first().filter(|_| n.length() > 0.5) else { return String::new() };
    let named: Vec<&str> = s.faces.names.iter().map(|x| x.split(['.', '[']).next().unwrap_or(x)).collect();
    let within = |q: Vec3| s.faces.triangles.iter().any(|t| (0..3).all(|k| (t[(k + 1) % 3] - t[k]).cross(q - t[k]).dot((t[1] - t[0]).cross(t[2] - t[0])) >= -1e-9));
    let ends: Vec<String> = pm
        .feats
        .iter()
        .filter(|f| !named.contains(&f.name.as_str()))
        .filter(|f| {
            f.instances.iter().flat_map(|i| &i.faces).filter_map(|x| x.1.as_ref()).any(|p| {
                // (Its middle, or near it where that is cut away.)
                let at = |i: f64, j: f64| p.frame.to_world(Vec3 { x: p.lo.x + (p.hi.x - p.lo.x) * i, y: p.lo.y + (p.hi.y - p.lo.y) * j, z: 0.0 });
                p.frame.z.dot(n) > 0.999 && (at(0.5, 0.5) - first[0]).dot(n).abs() < 0.01 && [(0.5, 0.5), (0.57, 0.5), (0.43, 0.5), (0.5, 0.57), (0.5, 0.43), (0.6, 0.6)].iter().any(|&(i, j)| within(at(i, j)))
            })
        })
        .map(|f| format!("`{}`", f.name))
        .collect();
    // What is one face with it and is not named is not held, and may well be meant: the ribs under a lid that rests on its rim.
    // (Not what another line holds, and each neighbour once, whatever its side is called.)
    // (By the line of its component it is from as well.)
    let held: Vec<(&str, &str)> = m.loads.iter().filter(|c| c.supports.iter().any(|x| std::ptr::eq(x, s))).flat_map(|c| &c.supports).filter(|x| x.part == s.part).flat_map(|x| &x.faces.names).map(|x| x.split_once('.').map_or((x.as_str(), ""), |(f, role)| (f, inner(role)))).collect();
    let mut level: Vec<&ploceus_kernel::Tag> = pm.body.iter().flat_map(|b| s.faces.stretches.iter().flat_map(|x| &x.faces).flat_map(|&k| std::iter::once(&b.faces[k].tag).chain(&b.faces[k].merged))).filter(|t| t.role != "opening" && !held.contains(&(t.feature.as_str(), inner(&t.role)))).collect();
    level.sort_by(|a, b| (&a.feature, &a.role).cmp(&(&b.feature, &b.role)));
    level.dedup_by(|a, b| a.feature == b.feature && inner(&a.role) == inner(&b.role));
    let beside: Vec<String> = level.iter().map(|t| format!("`{}.{}.{}`", s.part, t.feature, t.role)).collect();
    if !beside.is_empty() {
        let does = if s.pushes { "rests" } else { "is held" };
        return format!(", without {}, level with it: name what of that {does} there too", beside.join(", "));
    }
    if ends.is_empty() { String::new() } else { format!(", with the ends of {} level with it: {} there too", ends.join(", "), if s.pushes { "they rest" } else { "they are held" }) }
}

/// `.bottom` or `.top` of an outline that lies on its side: an end of it, not what is down or up.
fn on_its_side(s: &Support) -> String {
    let word = match s.what.trim_end_matches(']').rsplit('.').next() {
        Some("bottom") => "underside",
        Some("top") => "upper side",
        _ => return String::new(),
    };
    let n = s.faces.normal;
    if n.length() < 0.5 || n.z.abs() > 0.5 {
        return String::new();
    }
    format!(": the flat end facing {}, not the {word} of the part (that is a `side(…)` of it)", dir_text(n))
}

/// Which way faces look, for the digest: a wall that goes round has no one way.
fn looks(f: &FacePatch) -> String {
    if f.leans() < 0.5 { format!("going all round, {}", reach(f)) } else { format!("facing {}", dir_text(f.normal)) }
}

/// Where faces are, for those that no one direction tells apart (a bore from the cone at its end).
fn reach(f: &FacePatch) -> String {
    let (lo, hi) = f.triangles.iter().flatten().fold((v3(f64::INFINITY, f64::INFINITY, f64::INFINITY), v3(f64::NEG_INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY)), |(a, b), p| (a.min(*p), b.max(*p)));
    let r = |v: f64| trim((v * 10.0).round() / 10.0);
    format!("x {}..{}, y {}..{}, z {}..{}", r(lo.x), r(hi.x), r(lo.y), r(hi.y), r(lo.z), r(hi.z))
}

/// The digest's `loads` block: each case, each load with where it acts and its total, each
/// support, the self-weight, and what the loads add up to.
pub fn digest_lines(m: &crate::Model) -> String {
    if m.loads.is_empty() {
        return String::new();
    }
    let p = |v: Vec3| crate::checks::pt(v);
    let mut o = String::from("\nloads (the `structural:` notes say what the quick models make of them, where one fits; checks run FEA)\n");
    for c in &m.loads {
        let mut total = Vec3::ZERO;
        let mut unknown = false;
        let mut lines = Vec::new();
        for l in c.loads.iter().filter(|l| !l.of_height) {
            let on = match &l.faces {
                Some(f) if l.spread => {
                    // (A feature's name takes its sides in too: which faces that is.)
                    let mixed = f.names.len() > 1 && f.leans() < 0.95 && !matches!(l.kind, LoadKind::Torque);
                    let which = if mixed { format!(": {}{}", f.names.iter().take(5).map(|n| format!("`{n}`")).collect::<Vec<_>>().join(", "), if f.names.len() > 5 { ", …" } else { "" }) } else { String::new() };
                    let facing = if !mixed && f.normal.length() > 0.5 { format!(", {}", looks(f)) } else if !f.triangles.is_empty() { format!(", {}", reach(f)) } else { String::new() };
                    format!("over {} ({} mm², {} face{}{facing}{which})", l.what, thousands(f.area), f.names.len(), if f.names.len() == 1 { "" } else { "s" })
                }
                Some(_) => format!("at {} {}", l.what, p(l.point)),
                None => format!("at {}", p(l.point)),
            };
            let what = match l.kind {
                // (How hard that is comes from solving the part, which this build did not do.)
                LoadKind::Force if let Some(d) = l.moved && c.refused.is_some() => {
                    unknown = true;
                    format!("pushed {} mm {on} toward {} on `{}`: the force that takes is not worked out here", trim(d), dir_text(l.direction), l.part)
                }
                LoadKind::Force => {
                    total = total + l.resultant();
                    let how = l.moved.map_or(String::new(), |d| format!(" (what pushing it {} mm takes)", trim(d)));
                    let twist = l.high.cross(l.resultant()).length();
                    let high = if l.high == Vec3::ZERO { String::new() } else { format!(", acting {} mm off that{}", trim((l.high.length() * 100.0).round() / 100.0), if twist > 1e-6 * l.magnitude { format!(", a moment of {} about that face", show(twist, Dim::TORQUE)) } else { String::new() }) };
                    // (Glue and friction do that; a thing that sits on the face does not.)
                    let drags = if l.spread && l.faces.as_ref().is_some_and(|f| f.pushed(l.direction).is_some()) { ", pressing on the side of it that way only, as what sits there does (nothing pulls on the far side)" } else if l.spread && !l.weight && l.faces.as_ref().is_some_and(|f| f.normal.length() > 0.5 && f.normal.dot(l.direction).abs() < 0.05) { ", along the face: it drags on it and does not push into it" } else if l.spread && !l.weight && l.faces.as_ref().is_some_and(|f| !f.normals.is_empty() && f.normals.iter().all(|n| n.dot(l.direction).abs() < 0.05)) { ", along those walls, as a thread or glue pulls: a thing that pushes there sits on a floor or a shoulder, so name that face" } else { "" };
                    format!("force {}{how} {on} toward {} on `{}`{high}{drags}", show(l.magnitude, Dim::FORCE), dir_text(l.direction), l.part)
                }
                LoadKind::Pressure => {
                    let r = l.resultant();
                    total = total + r;
                    format!("pressure {} {on} on `{}`, net {} toward {}", show(l.magnitude, Dim::PRESSURE), l.part, show(r.length(), Dim::FORCE), if r.length() > 1e-9 { dir_text(r.normalized()) } else { "nowhere (it balances)".into() })
                }
                LoadKind::Torque => format!("torque {} {on} around {} on `{}`", show(l.magnitude, Dim::TORQUE), dir_text(l.direction), l.part),
            };
            let what = what + &hard_on(m, l) + &about_hinge(m, l);
            lines.push(what);
        }
        for s in &c.supports {
            lines.push(format!("{} {} on `{}` ({} mm², {} face{}, {})", if s.pushes { "rests on" } else { "fixed" }, s.what, s.part, thousands(s.faces.area), s.faces.names.len(), if s.faces.names.len() == 1 { "" } else { "s" }, if s.faces.normal.length() > 0.5 { looks(&s.faces) } else { format!("facing several ways, {}", reach(&s.faces)) }) + &on_its_side(s) + &ends_there(m, s));
        }
        if let Some(g) = &c.gravity {
            let w: Vec<String> = g
                .parts
                .iter()
                .map(|(n, mass, at, mat)| {
                    total = total + g.accel * *mass;
                    format!("`{n}` {} {mat} at {}", show(*mass, Dim::MASS), p(*at))
                })
                .collect();
            lines.push(format!("self-weight toward {} ({} g): {}", dir_text(g.accel.normalized()), trim(g.accel.length() / G_MM), if w.is_empty() { "no made parts".into() } else { w.join(", ") }));
        }
        let of: std::collections::BTreeSet<&str> = c.loads.iter().map(|l| l.part.as_str()).collect();
        // (Loads on parts each held by itself add up to nothing that anything carries.)
        let sum = if unknown || of.len() > 1 { String::new() } else if total.length() > 1e-9 { format!("; the loads add up to {} toward {}", show(total.length(), Dim::FORCE), dir_text(total.normalized())) } else { String::new() };
        o += &format!("  case {}: {} load{}, {} support{}{}\n", c.name, c.loads.len(), if c.loads.len() == 1 { "" } else { "s" }, c.supports.len(), if c.supports.len() == 1 { "" } else { "s" }, sum);
        for l in lines {
            o += &format!("    {l}\n");
        }
    }
    o
}

/// A force that presses a face with a good part of what its material takes: how hard, since a
/// narrow edge on something soft gives way under a weight that looks like nothing.
fn hard_on(m: &crate::Model, l: &Load) -> String {
    let Some(f) = l.faces.as_ref().filter(|f| l.spread && matches!(l.kind, LoadKind::Force) && f.area > 0.0 && f.normal.length() > 0.5) else { return String::new() };
    let into = -f.normal.normalized().dot(l.direction);
    let Some(mat) = m.parts.iter().find(|p| p.name == l.part).and_then(|p| crate::material::lookup(p.material.as_deref()?)) else { return String::new() };
    let (hard, takes) = (l.magnitude * into / f.area, mat.yield_xy);
    if into < 0.5 || takes <= 0.0 || hard < 0.25 * takes {
        return String::new();
    }
    format!(", pressing at {} MPa where {} takes about {} at best: spread it over more of the face (a stiff plate between them, a wider foot)", crate::sim::g(hard), mat.name, crate::sim::g(takes))
}

/// What a load on a part that turns does about its axis: a force some way off it turns it with
/// its lever arm, which is what the hand, spring or motor there has to hold.
fn about_hinge(m: &crate::Model, l: &Load) -> String {
    let Some(j) = m.joints.iter().find(|j| j.kind == crate::motion::JointKind::Hinge && (j.part == l.part || j.carries.contains(&l.part))) else { return String::new() };
    let axis = j.axis.normalized();
    let turns = match l.kind {
        LoadKind::Force => (l.point + l.high - j.point).cross(l.resultant()).dot(axis),
        LoadKind::Torque => l.direction.dot(axis) * l.magnitude,
        LoadKind::Pressure => return String::new(),
    };
    // (A torque about the hinge itself says so already.)
    if l.kind == LoadKind::Torque && (turns.abs() - l.magnitude).abs() < 1e-6 * l.magnitude {
        return String::new();
    }
    let whose = if j.part == l.part { "its".to_string() } else { format!("`{}`'s", j.part) };
    if turns.abs() < 1e-3 * l.magnitude {
        return format!("; it does not turn it about {whose} hinge");
    }
    format!("; about {whose} hinge that is {} around {}", show(turns.abs(), Dim::TORQUE), dir_text(axis * turns.signum()))
}

fn thousands(v: f64) -> String {
    crate::digest::thousands(v)
}

/// A face looks the way asked for where its middle does by this much.
pub(crate) const FACES: f64 = 0.999;

/// `side(-y)` of an outline whose sides have numbers or names of their own: how far each face of the feature looks that
/// way (1: straight), the most first. None where no one such side is asked for.
pub(crate) fn turned_to(pm: &crate::PartModel, body: &ploceus_kernel::Body, m: &ploceus_kernel::Mesh, sel: &FaceSel, roles: Option<&[String]>) -> Option<Vec<(f64, usize)>> {
    let [role] = roles? else { return None };
    let want = world_way(role.strip_prefix("side(")?.strip_suffix(')')?)?;
    let ours = |t: &ploceus_kernel::Tag| t.feature == sel.feature && crate::value::is_copy(t.instance, sel.copy);
    // (Those that are one with a neighbour's too: of two treads the far one, level with the block beside it, was left out.)
    let of: Vec<usize> = body.faces.iter().enumerate().filter(|(_, f)| ours(&f.tag) || f.merged.iter().any(ours)).map(|(k, _)| k).collect();
    // Of a cut, `side(-z)` is the wall on its -z side, as its `side(-y)` is the one on its
    // -y side: that one faces into the cut, the other way.
    let cut = of.iter().any(|&k| matches!(body.faces[k].tag.role.as_str(), "floor" | "opening")) || pm.feats.iter().find(|f| f.name == crate::value::split_copy(&sel.feature).0).is_some_and(|f| f.instances[0].faces.iter().any(|(r, _)| r == "opening"));
    let want = if cut { -want } else { want };
    let mut ways: Vec<(f64, usize)> = of
        .iter()
        .filter_map(|&k| {
            let p = FacePatch::from_mesh(m, |f| f == k, Vec::new());
            let n = p.normals.iter().zip(&p.areas).fold(Vec3::ZERO, |s, (n, a)| s + *n * *a);
            Some((n.try_normalized()?.dot(want), k))
        })
        .collect();
    ways.sort_by(|a, b| b.0.total_cmp(&a.0));
    Some(ways)
}

/// `+x` as a direction.
fn world_way(d: &str) -> Option<Vec3> {
    let s = if d.starts_with('-') { -1.0 } else { 1.0 };
    match d.strip_prefix(['+', '-'])? {
        "x" => Some(Vec3::X * s),
        "y" => Some(Vec3::Y * s),
        "z" => Some(Vec3::Z * s),
        _ => None,
    }
}
