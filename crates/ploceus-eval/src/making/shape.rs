//! A part's faces, edges and thickness, as the ways of making it ask about them.

use ploceus_kernel::par::each;
use crate::checks::Bvh;
use ploceus_geom::math::Math;
use ploceus_geom::{Surface, Vec3};
use ploceus_kernel::{Body, EdgeId, FaceId, MeshParams};

/// Spots on a part's skin are about this many, however big it is.
const SPOTS: f64 = 5000.0;

/// A spot on the skin: where, which way out, how much skin it stands for, and its face.
#[derive(Clone, Copy, Debug)]
pub struct Spot {
    pub p: Vec3,
    pub n: Vec3,
    pub area: f64,
    pub face: FaceId,
}

/// An edge where two faces meet at an angle, seen from outside the material.
#[derive(Clone, Copy, Debug)]
pub struct Corner {
    pub edge: EdgeId,
    pub faces: [FaceId; 2],
    /// Its middle, and which way each face looks there.
    pub p: Vec3,
    pub n: [Vec3; 2],
    pub length: f64,
}

/// A round face: a hole, a pin, or the round of a corner.
#[derive(Clone, Copy, Debug)]
pub struct Round {
    pub face: FaceId,
    pub r: f64,
    pub axis: Vec3,
    /// The middle of its axis, and its length along that.
    pub mid: Vec3,
    pub length: f64,
    /// How far round it goes (a turn: `2π`), all faces on the same cylinder together.
    pub turn: f64,
    /// It looks at its own axis: a hole, or an inside corner.
    pub hollow: bool,
}

pub struct Shape<'a> {
    pub b: &'a Body,
    /// Features whose faces are not judged (threads).
    pub skip: Vec<String>,
    pub spots: Vec<Spot>,
    pub rounds: Vec<Round>,
    /// Each face's spots, by their places in `spots`.
    of: Vec<Vec<u32>>,
    /// How far it is through the part from each spot, straight in.
    through: std::sync::OnceLock<Vec<Option<f64>>>,
    rays: Bvh,
    near: crate::TriTree,
}

impl<'a> Shape<'a> {
    pub fn new(b: &'a Body, skip: Vec<String>) -> Shape<'a> {
        let mesh = ploceus_kernel::tessellate(b, &MeshParams { chord_tol: 0.03, max_angle: 0.2 });
        let mut spots: Vec<Spot> = Vec::new();
        let corners = |t: &[u32; 3]| t.map(|k| mesh.positions[k as usize]);
        let total: f64 = mesh.triangles.iter().map(|t| { let [a, b, c] = corners(t); 0.5 * (b - a).cross(c - a).length() }).sum();
        let each = (total / SPOTS).max(1e-6);
        for (t, f) in mesh.triangles.iter().zip(&mesh.tri_face) {
            let [p, q, r] = corners(t);
            let n = (q - p).cross(r - p);
            let area = 0.5 * n.length();
            if area < 1e-9 || skip.contains(&b.faces[f.ix()].tag.feature) {
                continue;
            }
            let (n, k) = (n.normalized(), ((area / each).ceil() as usize).clamp(1, 400));
            for i in 0..k {
                // Spread evenly over the triangle (Roberts' R2 sequence, folded into it).
                let (mut u, mut v) = ((0.5 + 0.754_877_666 * i as f64).fract(), (0.5 + 0.569_840_291 * i as f64).fract());
                if k == 1 {
                    (u, v) = (1.0 / 3.0, 1.0 / 3.0);
                }
                if u + v > 1.0 {
                    (u, v) = (1.0 - u, 1.0 - v);
                }
                // Never on the triangle's own edge: a line from there runs along the next wall.
                let inner = |x: f64| 1.0 / 3.0 + (x - 1.0 / 3.0) * 0.96;
                (u, v) = (inner(u), inner(v));
                spots.push(Spot { p: p + (q - p) * u + (r - p) * v, n, area: area / k as f64, face: *f });
            }
        }
        let mut of = vec![Vec::new(); b.faces.len()];
        spots.iter().enumerate().for_each(|(i, s)| of[s.face.ix()].push(i as u32));
        let whole = mesh.clone();
        let (near, rays) = ploceus_kernel::par::both(|| crate::TriTree::new(&whole), || Bvh::new(mesh));
        let mut s = Shape { b, skip, spots, rounds: Vec::new(), of, through: Default::default(), rays, near };
        s.rounds = s.find_rounds();
        s
    }

    /// The face's name as a design writes it.
    pub fn label(&self, f: FaceId) -> String {
        self.b.faces[f.ix()].tag.to_string()
    }

    pub fn skipped(&self, f: FaceId) -> bool {
        self.skip.contains(&self.b.faces[f.ix()].tag.feature)
    }

    /// Which way face `f` looks at `p` (a point on it).
    pub fn normal(&self, f: FaceId, p: Vec3) -> Vec3 {
        let uv = self.b.surface_of(f).project(p);
        self.b.face_normal(f, uv.x, uv.y)
    }

    /// Whether nothing of the part is in the way from `p` going `d`.
    pub fn clear(&self, p: Vec3, d: Vec3) -> bool {
        self.rays.first_hit(p, d, 1e-6).is_none()
    }

    /// How far it is from `p` going `d` to the part's skin.
    pub fn far(&self, p: Vec3, d: Vec3) -> Option<f64> {
        self.rays.first_hit(p, d, 1e-6).map(|h| h.0)
    }

    /// The spots on face `f`.
    pub fn on(&self, f: FaceId) -> impl Iterator<Item = &Spot> {
        self.of[f.ix()].iter().map(|&i| &self.spots[i as usize])
    }

    /// `f` of each spot (by its place in `spots`), in order, on all cores.
    pub fn each<R: Send>(&self, f: impl Fn(usize) -> R + Sync) -> Vec<R> {
        each(64, self.spots.len(), f)
    }

    /// How far it is through the part from each spot, straight in.
    pub fn through(&self) -> &[Option<f64>] {
        self.through.get_or_init(|| self.each(|i| { let s = &self.spots[i]; self.far(s.p - s.n * 1e-4, -s.n) }))
    }

    /// How thick the part is under spot `i`: the largest ball inside it that touches there (a
    /// shrinking ball). Nothing where the spot is close to an outside edge, where every ball is
    /// small.
    pub fn thick(&self, i: usize) -> Option<f64> {
        let s = &self.spots[i];
        let t = self.through()[i]? + 1e-4;
        let mut r = 0.5 * t;
        for _ in 0..12 {
            let c = s.p - s.n * r;
            let Some((d, q, _)) = self.near.nearest_tri(c, r * 0.999) else { return Some(2.0 * r) };
            if d >= r - 1e-3 {
                return Some(2.0 * r);
            }
            // The ball that touches the spot and that nearer place.
            let v = s.p - q;
            let along = v.dot(s.n);
            if along <= 1e-9 {
                return None;
            }
            let next = v.dot(v) / (2.0 * along);
            if next >= r - 1e-6 {
                break;
            }
            r = next;
            if r < 0.02 {
                return None;
            }
        }
        Some(2.0 * r)
    }

    /// Edges where the material is more than a half turn round: inside corners left sharp.
    pub fn sharp_inside(&self) -> Vec<Corner> {
        self.corners().into_iter().filter(|c| !ploceus_kernel::edge_is_sharp_outside(self.b, c.edge)).collect()
    }

    /// Every edge with an angle to it.
    pub fn corners(&self) -> Vec<Corner> {
        let mut out = Vec::new();
        for i in 0..self.b.edges.len() {
            let e = EdgeId(i as u32);
            let f = self.b.edge_faces(e);
            let [f1, f2] = f[..] else { continue };
            if f1 == f2 || self.skipped(f1) || self.skipped(f2) || ploceus_kernel::edge_is_smooth(self.b, e) {
                continue;
            }
            let ed = &self.b.edges[i];
            let p = ed.curve.eval(0.5 * (ed.t0 + ed.t1));
            let mut length = 0.0;
            let mut was = ed.curve.eval(ed.t0);
            for k in 1..=16 {
                let q = ed.curve.eval(ed.t0 + (ed.t1 - ed.t0) * k as f64 / 16.0);
                length += q.distance(was);
                was = q;
            }
            out.push(Corner { edge: e, faces: [f1, f2], p, n: [self.normal(f1, p), self.normal(f2, p)], length });
        }
        out
    }

    fn find_rounds(&self) -> Vec<Round> {
        let mut out: Vec<Round> = Vec::new();
        for i in 0..self.b.faces.len() {
            let f = FaceId(i as u32);
            let Surface::Cylinder { frame, radius } = self.b.surface_of(f) else { continue };
            if self.skipped(f) {
                continue;
            }
            let (o, a) = (frame.origin, frame.z.normalized());
            let Some(first) = self.on(f).next() else { continue };
            let radial = |p: Vec3| { let v = p - o; v - a * v.dot(a) };
            let hollow = radial(first.p).dot(first.n) < 0.0;
            // Its ends, from its edges.
            let (mut z0, mut z1) = (f64::INFINITY, f64::NEG_INFINITY);
            for e in self.b.edges_of_face(f) {
                let ed = &self.b.edges[e.ix()];
                for k in 0..=8 {
                    let z = (ed.curve.eval(ed.t0 + (ed.t1 - ed.t0) * k as f64 / 8.0) - o).dot(a);
                    (z0, z1) = (z0.min(z), z1.max(z));
                }
            }
            if z1 - z0 < 1e-6 {
                continue;
            }
            // How far round: from its area.
            let area = ploceus_kernel::mass::face_area(self.b, f);
            let turn = (area / (radius * (z1 - z0))).min(std::f64::consts::TAU);
            let mid = o + a * (0.5 * (z0 + z1));
            // Two halves of one hole are one.
            if let Some(same) = out.iter_mut().find(|r| r.hollow == hollow && (r.r - radius).abs() < 1e-6 && r.axis.cross(a).length() < 1e-6 && { let v = r.mid - mid; (v - a * v.dot(a)).length() < 1e-4 } && (r.length - (z1 - z0)).abs() < 0.2 * (z1 - z0) && r.mid.distance(mid) < 0.2 * (z1 - z0) + 1e-6) {
                same.turn += turn;
                continue;
            }
            out.push(Round { face: f, r: *radius, axis: a, mid, length: z1 - z0, turn, hollow });
        }
        out
    }

    /// Holes right the way round, and where each opens.
    pub fn holes(&self) -> impl Iterator<Item = &Round> {
        self.rounds.iter().filter(|r| r.hollow && r.turn > 0.95 * std::f64::consts::TAU)
    }

    /// The part's own directions: its axes, the ways its flat faces look and its holes run, the ones
    /// with most skin first.
    pub fn directions(&self) -> Vec<Vec3> {
        let mut out: Vec<(Vec3, f64)> = [Vec3::Z, -Vec3::Z, Vec3::X, -Vec3::X, Vec3::Y, -Vec3::Y].map(|d| (d, 0.0)).to_vec();
        let put = |out: &mut Vec<(Vec3, f64)>, d: Vec3, a: f64| match out.iter_mut().find(|x| x.0.dot(d) > 0.9999) {
            Some(x) => x.1 += a,
            None => out.push((d, a)),
        };
        for i in 0..self.b.faces.len() {
            let f = FaceId(i as u32);
            if let Surface::Plane { .. } = self.b.surface_of(f) {
                if let Some(s) = self.on(f).next() {
                    let area: f64 = self.on(f).map(|s| s.area).sum();
                    put(&mut out, s.n, area);
                    put(&mut out, -s.n, 0.0);
                }
            }
        }
        for r in self.rounds.iter().filter(|r| r.hollow) {
            put(&mut out, r.axis, 0.0);
            put(&mut out, -r.axis, 0.0);
        }
        let own = out.split_off(6);
        let mut own = own;
        own.sort_by(|a, b| b.1.total_cmp(&a.1));
        out.into_iter().chain(own.into_iter().take(24)).map(|x| x.0).collect()
    }
}

/// The angle a face that looks along `n` leans from the direction `a`, degrees.
pub fn lean(n: Vec3, a: Vec3) -> f64 {
    n.dot(a).abs().min(1.0).dasin().to_degrees()
}
