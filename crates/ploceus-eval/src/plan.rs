//! Insertion paths: `check assembles(pcb, box)`. A motion planner over the moving part's
//! rigid poses, with collisions tested by rays.
//!
//! The planner takes the part out (the way in is the same path backwards): from where it is
//! assembled it tries straight moves along x, y, z and along the axes of both parts' features,
//! and turns about x, y, z through its centre and about its features' axes, up to four moves
//! (slide, then drop, then turn, then out). A move is tested exactly along its whole length,
//! not by sampled poses: for a slide, points just inside each part's surface are cast along
//! the move onto the other part's mesh (only faces the ray goes into count, so parts that
//! touch as assembled slide along each other freely), giving how far it can go; a turn is
//! cast in short chords. A part is out once a straight move along some direction meets nothing
//! at all. The search goes by the number of moves, the part furthest out first, within a time
//! budget; when the budget runs out first the check says so, with how far it searched
//! (inconclusive, never a false fail).

use ploceus_geom::math::Math;
use crate::checks::Bvh;
use crate::mate::{M3, Pose, mm, mtv, mv, rot};
use crate::{Ev, PartModel};
use ploceus_geom::{Vec3, v3};
use ploceus_lang::ast::{Arg, ExprKind};
use ploceus_lang::units::trim;
use std::collections::HashSet;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Instant;

fn r2(x: f64) -> f64 {
    let v = (x * 100.0).round() / 100.0;
    if v == 0.0 { 0.0 } else { v }
}

/// A part ready for rays: its mesh, outward normals, points just inside its surface, and the
/// feature each triangle belongs to.
pub(crate) struct Solid {
    pub name: String,
    pub bvh: Bvh,
    normals: Vec<Vec3>,
    samples: Vec<Vec3>,
    /// The triangle each sample lies under.
    sample_tri: Vec<usize>,
    tri_feature: Vec<String>,
    pub lo: Vec3,
    pub hi: Vec3,
    pub centre: Vec3,
    /// Directions of its features (holes, pins, slots), unit.
    pub axes: Vec<(Vec3, Vec3)>,
    /// The shell of each triangle, and the shells that are sealed hollows (facing inward).
    tri_shell: Vec<u32>,
    voids: Vec<u32>,
    /// A reference that goes on past the model along this axis (`endless: y`): nothing comes
    /// off its end that way.
    pub endless: Option<usize>,
}

impl Solid {
    pub(crate) fn new(pm: &PartModel) -> Option<Solid> {
        Solid::without(pm, &[])
    }

    /// The part without the skin of some features: snap hooks, that bend out of the way.
    pub(crate) fn without(pm: &PartModel, bent: &[&str]) -> Option<Solid> {
        let b = pm.body.as_ref()?;
        let mut m = ploceus_kernel::tessellate(b, &ploceus_kernel::MeshParams { chord_tol: 0.03, max_angle: 0.35 });
        if !bent.is_empty() {
            let keep: Vec<bool> = m.tri_face.iter().map(|f| !bent.contains(&b.faces[f.ix()].tag.feature.as_str())).collect();
            let mut k = keep.iter();
            m.triangles.retain(|_| *k.next().unwrap_or(&true));
            let mut k = keep.iter();
            m.tri_face.retain(|_| *k.next().unwrap_or(&true));
            // (Points left over are looked at too: only those still in use are kept.)
            let mut to = vec![u32::MAX; m.positions.len()];
            let mut left = Vec::new();
            for v in m.triangles.iter_mut().flatten() {
                let at = &mut to[*v as usize];
                if *at == u32::MAX {
                    *at = left.len() as u32;
                    left.push(m.positions[*v as usize]);
                }
                *v = *at;
            }
            m.positions = left;
        }
        if m.triangles.is_empty() {
            return None;
        }
        let mut normals = Vec::with_capacity(m.triangles.len());
        let mut samples = Vec::new();
        let mut sample_tri = Vec::new();
        for (ti, t) in m.triangles.iter().enumerate() {
            let [a, b, c] = t.map(|i| m.positions[i as usize]);
            let n = (b - a).cross(c - a);
            let len = n.length();
            let n = if len > 1e-15 { n / len } else { Vec3::ZERO };
            normals.push(n);
            if len < 1e-12 {
                continue;
            }
            let g = (a + b + c) / 3.0;
            let inward = -n * 0.02;
            samples.push(g + inward);
            // Big triangles get more points (a long flat face).
            let size = (b - a).length().max((c - b).length()).max((a - c).length());
            if size > 4.0 {
                for p in [(g + a) / 2.0, (g + b) / 2.0, (g + c) / 2.0] {
                    samples.push(p + inward);
                }
            }
            if size > 12.0 {
                for p in [(a + b) / 2.0, (b + c) / 2.0, (c + a) / 2.0] {
                    samples.push(p + (g - p) * 0.05 + inward);
                }
            }
            sample_tri.resize(samples.len(), ti);
        }
        // The corners too, nudged in along their triangles' normals.
        let mut vn = vec![Vec3::ZERO; m.positions.len()];
        let mut vt = vec![0usize; m.positions.len()];
        for (ti, (t, n)) in m.triangles.iter().zip(&normals).enumerate() {
            for &i in t {
                vn[i as usize] = vn[i as usize] + *n;
                vt[i as usize] = ti;
            }
        }
        for ((p, n), ti) in m.positions.iter().zip(&vn).zip(&vt) {
            if let Some(n) = n.try_normalized() {
                samples.push(*p - n * 0.02);
                sample_tri.push(*ti);
            }
        }
        let tri_feature: Vec<String> = m.tri_face.iter().map(|f| format!("{}.{}", pm.name, b.faces[f.ix()].tag.feature)).collect();
        let (lo, hi) = m.positions.iter().fold((m.positions[0], m.positions[0]), |(l, h), p| (l.min(*p), h.max(*p)));
        let centre = pm.mass_props().map_or((lo + hi) / 2.0, |mp| mp.centroid);
        let mut axes: Vec<(Vec3, Vec3)> = Vec::new();
        for f in &pm.feats {
            for i in f.instances.iter().take(1) {
                axes.push((i.frame.origin, i.frame.z));
            }
        }
        let tri_shell: Vec<u32> = m.tri_face.iter().map(|f| b.faces[f.ix()].shell.0).collect();
        // A shell enclosing negative volume faces inward: a sealed hollow.
        let mut vol: std::collections::HashMap<u32, f64> = std::collections::HashMap::new();
        for ((t, sh), _) in m.triangles.iter().zip(&tri_shell).zip(&normals) {
            let [a, b2, c] = t.map(|i| m.positions[i as usize]);
            *vol.entry(*sh).or_default() += a.dot(b2.cross(c)) / 6.0;
        }
        let voids: Vec<u32> = vol.into_iter().filter(|(_, v)| *v < 0.0).map(|(k, _)| k).collect();
        Some(Solid { name: pm.name.clone(), bvh: Bvh::new(m), normals, samples, sample_tri, tri_feature, lo, hi, centre, axes, tri_shell, voids, endless: None })
    }

    /// Whether some of its outside is within `gap` of another part.
    pub(crate) fn touches(&self, o: &Solid, gap: f64) -> bool {
        let g = v3(gap, gap, gap);
        let (lo, hi) = (o.lo - g, o.hi + g);
        if (0..3).any(|k| self.hi[k] < lo[k] || self.lo[k] > hi[k]) {
            return false;
        }
        self.samples.iter().zip(&self.sample_tri).any(|(s, &t)| (0..3).all(|k| s[k] >= lo[k] && s[k] <= hi[k]) && o.bvh.first_hit_before(*s, self.normals[t], 1e-9, gap + 0.02).is_some())
    }

    /// Which way it lies against another part, if it is by faces that all look much the same way:
    /// from it toward the other.
    pub(crate) fn facing(&self, o: &Solid, gap: f64) -> Option<Vec3> {
        let (mut sum, mut n) = (Vec3::ZERO, 0.0);
        for (s, &t) in self.samples.iter().zip(&self.sample_tri) {
            let d = self.normals[t];
            if (0..3).all(|k| s[k] >= o.lo[k] - gap && s[k] <= o.hi[k] + gap) && o.bvh.first_hit_before(*s, d, 1e-9, gap + 0.02).is_some() {
                let [a, b, c] = self.bvh.m.triangles[t].map(|i| self.bvh.m.positions[i as usize]);
                let w = (b - a).cross(c - a).length();
                sum += d * w;
                n += w;
            }
        }
        (n > 0.0 && sum.length() > 0.7 * n).then(|| sum.normalized())
    }

    /// Whether a ray meets its outside within `reach`, coming from where there is none of it.
    pub(crate) fn walled(&self, o: Vec3, d: Vec3, reach: f64) -> bool {
        self.bvh.first_hit_where(o, d, 1e-6, reach, |_| true).is_some_and(|(_, tri)| self.normals[tri].dot(d) < 0.0)
    }

    /// Which hand it is of: the same however it is turned, and the opposite in a mirror (0 for
    /// what is its own mirror image).
    pub(crate) fn handed(&self) -> f64 {
        let m = &self.bvh.m;
        let tris: Vec<(Vec3, f64)> = m
            .triangles
            .iter()
            .map(|t| {
                let [a, b, c] = t.map(|i| m.positions[i as usize]);
                ((a + b + c) / 3.0, (b - a).cross(c - a).length())
            })
            .collect();
        let all: f64 = tris.iter().map(|t| t.1).sum();
        let mid = tris.iter().fold(Vec3::ZERO, |s, t| s + t.0 * t.1) / all.max(1e-12);
        let far = tris.iter().map(|t| (t.0 - mid).length()).fold(1e-9, f64::max);
        let mut v = [Vec3::ZERO; 3];
        for (p, w) in &tris {
            let d = (*p - mid) / far;
            for (k, v) in v.iter_mut().enumerate() {
                *v += d * (d.length().powi(2 * k as i32 + 1) * w / all);
            }
        }
        v[0].cross(v[1]).dot(v[2])
    }

    /// Whether its outside is at `p`, `off` at most, and looks toward `n` there.
    pub(crate) fn has_at(&self, p: Vec3, n: Vec3, off: f64) -> bool {
        self.bvh.first_hit_where(p - n * off, n, 0.0, 2.0 * off, |tri| self.normals[tri].dot(n) > 0.9).is_some()
    }

    /// Up to `most` points spread over its outside, each with the way out of it.
    pub(crate) fn outside(&self, most: usize) -> Vec<(Vec3, Vec3)> {
        let n = self.sample_tri.len().min(self.samples.len());
        let step = (n / most.max(1)).max(1);
        (0..n).step_by(step).map(|i| (self.samples[i], self.normals[self.sample_tri[i]])).collect()
    }

    /// Whether point `p` is inside one of its sealed hollows (a ray from it crosses that
    /// hollow's faces an odd number of times).
    pub(crate) fn sealed_around(&self, p: Vec3) -> bool {
        let d = v3(0.5773, 0.5774, 0.5775);
        self.voids.iter().any(|&v| {
            let mut n = 0;
            let mut t = 0.0;
            while let Some((h, _)) = self.bvh.first_hit_where(p + d * t, d, 1e-9, f64::INFINITY, |tri| self.tri_shell[tri] == v) {
                n += 1;
                t += h + 1e-7;
                if n > 1000 {
                    break;
                }
            }
            n % 2 == 1
        })
    }

    /// Its box when moved by `p`.
    fn posed_box(&self, p: &Pose) -> (Vec3, Vec3) {
        let mut lo = v3(f64::INFINITY, f64::INFINITY, f64::INFINITY);
        let mut hi = -lo;
        for c in 0..8 {
            let q = v3(if c & 1 == 0 { self.lo.x } else { self.hi.x }, if c & 2 == 0 { self.lo.y } else { self.hi.y }, if c & 4 == 0 { self.lo.z } else { self.hi.z });
            let w = p.point(q);
            lo = lo.min(w);
            hi = hi.max(w);
        }
        (lo, hi)
    }
}

/// Where a ray o + t d (t ≥ 0, up to `tmax`) is inside a box: whether it reaches it at all.
fn reaches(o: Vec3, d: Vec3, (lo, hi): (Vec3, Vec3), tmax: f64) -> bool {
    let (mut t0, mut t1) = (0.0f64, tmax);
    for k in 0..3 {
        if d[k].abs() < 1e-12 {
            if o[k] < lo[k] - 1e-6 || o[k] > hi[k] + 1e-6 {
                return false;
            }
            continue;
        }
        let (a, b) = ((lo[k] - 1e-6 - o[k]) / d[k], (hi[k] + 1e-6 - o[k]) / d[k]);
        let (a, b) = if a <= b { (a, b) } else { (b, a) };
        t0 = t0.max(a);
        t1 = t1.min(b);
        if t0 > t1 {
            return false;
        }
    }
    true
}

fn inverse_point(p: &Pose, y: Vec3) -> Vec3 {
    mtv(&p.r, y - p.c - p.t) + p.c
}

/// What stops a move: how far it got, the feature it ran into and the point.
#[derive(Clone, Debug)]
pub(crate) struct Stop {
    pub t: f64,
    pub what: Option<(String, Vec3)>,
    /// The moving part's feature that meets it.
    pub own: Option<String>,
}

/// How far `m` (moved by `p`) can slide along `d` before it runs into any of `obs`; infinite
/// if it never does (it is out that way).
pub(crate) fn free_run(m: &Solid, p: &Pose, obs: &[&Solid], d: Vec3) -> Stop {
    free_run_w(m, p, obs, d, &AtomicU64::new(0))
}

/// Whether `m`, where it is, slides clear of `o` straight along `d`, and the rays that took.
pub(crate) fn slides_out(m: &Solid, o: &Solid, d: Vec3) -> (bool, u64) {
    let work = AtomicU64::new(0);
    let free = free_run_w(m, &Pose::at(m.centre), &[o], d, &work).t.is_infinite();
    (free, work.into_inner())
}

/// `free_run`, adding the rays it casts to `work`.
fn free_run_w(m: &Solid, p: &Pose, obs: &[&Solid], d: Vec3, work: &AtomicU64) -> Stop {
    let mut rays = 0u64;
    let mut best = Stop { t: f64::INFINITY, what: None, own: None };
    let mbox = m.posed_box(p);
    let dl = mtv(&p.r, -d);
    for o in obs {
        let obox = (o.lo, o.hi);
        // An endless reference: around it, the part slides along it no further than its
        // modelled end, so it never comes off that end (and is never out that way).
        if let Some(t) = endless_end(o, mbox, d)
            && t < best.t
        {
            let w = if d[o.endless.unwrap_or(0)] > 0.0 { o.hi } else { o.lo };
            best = Stop { t, what: Some((format!("{} (endless along {})", o.name, AXES[o.endless.unwrap_or(0)]), w)), own: None };
        }
        for (si, s) in m.samples.iter().enumerate() {
            let w = p.point(*s);
            if !reaches(w, d, obox, best.t) {
                continue;
            }
            rays += 1;
            if let Some((t, tri)) = o.bvh.first_hit_where(w, d, 1e-7, best.t, |tri| o.normals[tri].dot(d) < 0.0) {
                best = Stop { t, what: Some((o.tri_feature[tri].clone(), w + d * t)), own: Some(m.tri_feature[m.sample_tri[si]].clone()) };
            }
        }
        for q in &o.samples {
            if !reaches(*q, -d, mbox, best.t) {
                continue;
            }
            let ql = inverse_point(p, *q);
            rays += 1;
            if let Some((t, tri)) = m.bvh.first_hit_where(ql, dl, 1e-7, best.t, |tri| m.normals[tri].dot(dl) < 0.0) {
                // The feature of the obstacle the point is on.
                best = Stop { t, what: nearest_feature(o, *q).map(|f| (f, *q)), own: Some(m.tri_feature[tri].clone()) };
            }
        }
    }
    work.fetch_add(rays, Ordering::Relaxed);
    best
}

/// The feature of the triangle a point just inside a solid lies under.
fn nearest_feature(o: &Solid, q: Vec3) -> Option<String> {
    let mut best: Option<(f64, usize)> = None;
    for d in [Vec3::X, -Vec3::X, Vec3::Y, -Vec3::Y, Vec3::Z, -Vec3::Z] {
        if let Some((t, tri)) = o.bvh.first_hit_before(q, d, 0.0, 0.1)
            && best.is_none_or(|b| t < b.0)
        {
            best = Some((t, tri));
        }
    }
    best.map(|(_, tri)| o.tri_feature[tri].clone())
}

/// Whether turning `m` about the line through `q` along `k` (a sixth of a turn) leaves it as
/// it was: every sampled point of its surface lands on its surface again.
fn symmetric(m: &Solid, k: Vec3, q: Vec3) -> bool {
    let p = turned(&Pose::at(m.centre), k, q, 60f64.to_radians());
    let n = m.samples.len();
    let stride = (n / 96).max(1);
    m.samples.iter().step_by(stride).all(|s| {
        let w = p.point(*s);
        [Vec3::X, -Vec3::X, Vec3::Y, -Vec3::Y, Vec3::Z, -Vec3::Z].iter().any(|d| m.bvh.first_hit_before(w, *d, 0.0, 0.06).is_some())
    })
}

/// The pose `p` turned by `angle` (radians) about the axis through `pivot` along unit `k`.
pub(crate) fn turned(p: &Pose, k: Vec3, pivot: Vec3, angle: f64) -> Pose {
    let rk: M3 = rot(k * angle);
    Pose { r: mm(&rk, &p.r), t: mv(&rk, p.c + p.t - pivot) + pivot - p.c, c: p.c }
}

/// How far `m` can turn about the axis through `pivot` along `k`, up to `max` radians, before
/// it runs into `obs`: tested in chords short enough that no point moves more than 0.5 mm.
fn free_turn(m: &Solid, p: &Pose, obs: &[&Solid], k: Vec3, pivot: Vec3, max: f64, work: &AtomicU64) -> Stop {
    let mut rays = 0u64;
    let stop = free_turn_n(m, p, obs, k, pivot, max, &mut rays);
    work.fetch_add(rays, Ordering::Relaxed);
    stop
}

/// Conservative cylindrical annulus `(z_min, z_max, r_min, r_max)` of AABB `(lo, hi)` about axis `(pivot, k)`.
fn box_annulus(lo: Vec3, hi: Vec3, pivot: Vec3, k: Vec3) -> (f64, f64, f64, f64) {
    let (mut zmin, mut zmax, mut rmax2) = (f64::INFINITY, f64::NEG_INFINITY, 0.0f64);
    for c in 0..8 {
        let q = v3(
            if c & 1 == 0 { lo.x } else { hi.x },
            if c & 2 == 0 { lo.y } else { hi.y },
            if c & 4 == 0 { lo.z } else { hi.z },
        ) - pivot;
        let z = q.dot(k);
        zmin = zmin.min(z);
        zmax = zmax.max(z);
        let rad2 = (q - k * z).length_sq();
        if rad2 > rmax2 {
            rmax2 = rad2;
        }
    }
    let center = (lo + hi) * 0.5 - pivot;
    let cz = center.dot(k);
    let cr = (center - k * cz).length();
    let half_diag = (hi - lo).length() * 0.5;
    let rmin = (cr - half_diag).max(0.0);
    (zmin, zmax, rmin, rmax2.sqrt())
}

fn free_turn_n(m: &Solid, p: &Pose, obs: &[&Solid], k: Vec3, pivot: Vec3, max: f64, rays: &mut u64) -> Stop {
    let (blo, bhi) = m.posed_box(p);
    let (mz_min, mz_max, mr_min, mr_max) = box_annulus(blo, bhi, pivot, k);
    let reach = mr_max.max(1.0);
    let step = (0.5 / reach).min(2f64.to_radians());
    let n = (max.abs() / step).ceil().max(1.0) as usize;
    let step = max / n as f64;
    let cos_half = (0.5 * step).dcos();

    // Every eighth point first: a turn that is blocked is usually blocked at once, and
    // a few points find that as surely as all of them.
    let m_order: Vec<usize> = (0..m.samples.len()).step_by(8).chain((0..m.samples.len()).filter(|i| i % 8 != 0)).collect();
    // Precompute each m sample's constant (z, r) under rotation about (pivot, k).
    let m_zr: Vec<(f64, f64)> = m.samples.iter().map(|s| {
        let q = p.point(*s) - pivot;
        let z = q.dot(k);
        (z, (q - k * z).length())
    }).collect();

    // Per obstacle: pre-filter m.samples and o.samples to those whose swept circular arcs can
    // intersect the other body's cylindrical annulus (invariant across all `n` angular steps).
    let obs_cand: Vec<(Vec<usize>, Vec<Vec3>)> = obs.iter().map(|o| {
        let (oz_min, oz_max, or_min, or_max) = box_annulus(o.lo, o.hi, pivot, k);
        if mz_max < oz_min - 1e-6 || oz_max < mz_min - 1e-6 || mr_max < or_min - 1e-6 || or_max < mr_min - 1e-6 {
            return (Vec::new(), Vec::new());
        }
        let m_cands: Vec<usize> = m_order
            .iter()
            .copied()
            .filter(|&i| {
                let (z, r) = m_zr[i];
                z >= oz_min - 1e-6 && z <= oz_max + 1e-6 && r >= or_min - 1e-6 && r * cos_half <= or_max + 1e-6
            })
            .collect();
        let o_cands: Vec<Vec3> = (0..o.samples.len())
            .step_by(8)
            .chain((0..o.samples.len()).filter(|i| i % 8 != 0))
            .map(|i| o.samples[i])
            .filter(|&q| {
                let v = q - pivot;
                let z = v.dot(k);
                if z < mz_min - 1e-6 || z > mz_max + 1e-6 {
                    return false;
                }
                let r = (v - k * z).length();
                r >= mr_min - 1e-6 && r * cos_half <= mr_max + 1e-6
            })
            .collect();
        (m_cands, o_cands)
    }).collect();

    let mut prev = *p;
    let (mut lo0, mut hi0) = (blo, bhi);
    for i in 1..=n {
        let next = turned(p, k, pivot, step * i as f64);
        let (lo1, hi1) = m.posed_box(&next);
        let mbox = (lo0.min(lo1), hi0.max(hi1));
        for (oi, o) in obs.iter().enumerate() {
            let (m_cands, o_cands) = &obs_cand[oi];
            if m_cands.is_empty() && o_cands.is_empty() {
                continue;
            }
            let obox = (o.lo, o.hi);
            // Boxes apart: nothing to test this step.
            if (0..3).any(|a| mbox.0[a] > obox.1[a] + 1e-6 || obox.0[a] > mbox.1[a] + 1e-6) {
                continue;
            }
            for &si in m_cands {
                let s = &m.samples[si];
                let (a, b) = (prev.point(*s), next.point(*s));
                if a.x.max(b.x) < obox.0.x - 1e-6
                    || a.x.min(b.x) > obox.1.x + 1e-6
                    || a.y.max(b.y) < obox.0.y - 1e-6
                    || a.y.min(b.y) > obox.1.y + 1e-6
                    || a.z.max(b.z) < obox.0.z - 1e-6
                    || a.z.min(b.z) > obox.1.z + 1e-6
                {
                    continue;
                }
                let d = b - a;
                let len2 = d.length_sq();
                if len2 < 1e-24 {
                    continue;
                }
                let len = len2.sqrt();
                let dir = d * (1.0 / len);
                if !reaches(a, dir, obox, len) {
                    continue;
                }
                *rays += 1;
                if let Some((_, tri)) = o.bvh.first_hit_segment(a, b, dir, len, 1e-7, |tri| o.normals[tri].dot(dir) < 0.0) {
                    return Stop { t: step * (i - 1) as f64, what: Some((o.tri_feature[tri].clone(), a)), own: None };
                }
            }
            for &q in o_cands {
                if q.x < mbox.0.x - 1e-6
                    || q.x > mbox.1.x + 1e-6
                    || q.y < mbox.0.y - 1e-6
                    || q.y > mbox.1.y + 1e-6
                    || q.z < mbox.0.z - 1e-6
                    || q.z > mbox.1.z + 1e-6
                {
                    continue;
                }
                let (a, b) = (inverse_point(&prev, q), inverse_point(&next, q));
                let d = b - a;
                let len2 = d.length_sq();
                if len2 < 1e-24 {
                    continue;
                }
                let len = len2.sqrt();
                let dir = d * (1.0 / len);
                *rays += 1;
                if m.bvh.first_hit_segment(a, b, dir, len, 1e-7, |tri| m.normals[tri].dot(dir) < 0.0).is_some() {
                    return Stop { t: step * (i - 1) as f64, what: nearest_feature(o, q).map(|f| (f, q)), own: None };
                }
            }
        }
        prev = next;
        lo0 = lo1;
        hi0 = hi1;
    }
    Stop { t: max, what: None, own: None }
}

/// One move of a path.
#[derive(Clone, Debug)]
pub(crate) enum Move {
    Slide { d: Vec3, s: f64 },
    Turn { k: Vec3, pivot: Vec3, angle: f64 },
    /// Straight out along `d`: clear of everything after `s` mm.
    Out { d: Vec3, s: f64 },
}

pub(crate) fn dir_word(d: Vec3) -> String {
    for (s, e) in [("+x", Vec3::X), ("-x", -Vec3::X), ("+y", Vec3::Y), ("-y", -Vec3::Y), ("+z", Vec3::Z), ("-z", -Vec3::Z)] {
        if d.dot(e) > 1.0 - 1e-6 {
            return s.to_string();
        }
    }
    format!("({}, {}, {})", trim(r2(d.x)), trim(r2(d.y)), trim(r2(d.z)))
}

fn pt(p: Vec3) -> String {
    format!("({}, {}, {})", trim(r2(p.x)), trim(r2(p.y)), trim(r2(p.z)))
}

impl Move {
    /// As a step of taking the part out.
    fn out_text(&self) -> String {
        match self {
            Move::Slide { d, s } => format!("{} mm toward {}", trim(r2(*s)), dir_word(*d)),
            Move::Turn { k, pivot, angle } => format!("turn {} degrees about {} through {}", trim(r2(angle.to_degrees())), dir_word(*k), pt(*pivot)),
            Move::Out { d, s } => format!("out toward {} (clear after {} mm)", dir_word(*d), trim(r2(*s))),
        }
    }
    /// The same move backwards, as a step of putting it in.
    fn in_text(&self) -> String {
        match self {
            Move::Slide { d, s } => format!("{} mm toward {}", trim(r2(*s)), dir_word(-*d)),
            Move::Turn { k, pivot, angle } => format!("turn {} degrees about {} through {}", trim(r2(-angle.to_degrees())), dir_word(*k), pt(*pivot)),
            // Nothing to pass on the way: it is set on from that side.
            Move::Out { d, s } if *s < 0.05 => format!("in from {} (set straight on)", dir_word(*d)),
            Move::Out { d, s } => format!("in from {} ({} mm along {})", dir_word(*d), trim(r2(*s)), dir_word(-*d)),
        }
    }
}

/// A path found, or how far the search got.
pub(crate) struct Plan {
    pub path: Option<Vec<Move>>,
    pub poses: usize,
    pub ms: f64,
    pub out_of_time: bool,
    /// Where it is blocked as assembled: each straight way out and what stops it.
    pub blocked: Vec<(Vec3, Stop)>,
    /// The work it took, in rays cast (what the budget counts).
    pub rays: u64,
}

impl Plan {
    pub(crate) fn way_in(&self) -> Option<String> {
        let p = self.path.as_ref()?;
        Some(p.iter().rev().map(|m| m.in_text()).collect::<Vec<_>>().join(", then "))
    }
    pub(crate) fn way_out(&self) -> Option<String> {
        let p = self.path.as_ref()?;
        Some(p.iter().map(|m| m.out_text()).collect::<Vec<_>>().join(", then "))
    }
}

/// How far along `d` the box `m` must go to be clear of the box `o`.
fn clear_after(m: (Vec3, Vec3), o: (Vec3, Vec3), d: Vec3) -> f64 {
    let mut best = f64::INFINITY;
    for k in 0..3 {
        let t = if d[k] > 1e-9 {
            (o.1[k] - m.0[k]) / d[k]
        } else if d[k] < -1e-9 {
            (o.0[k] - m.1[k]) / d[k]
        } else if m.0[k] >= o.1[k] || m.1[k] <= o.0[k] {
            0.0
        } else {
            f64::INFINITY
        };
        best = best.min(t.max(0.0));
    }
    if best.is_finite() { best } else { 0.0 }
}

fn union_box(obs: &[&Solid]) -> (Vec3, Vec3) {
    obs.iter().fold((v3(f64::INFINITY, f64::INFINITY, f64::INFINITY), v3(f64::NEG_INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY)), |(l, h), o| (l.min(o.lo), h.max(o.hi)))
}

/// How much of the moving part's box is still inside the others' (0 when apart).
fn inside(m: (Vec3, Vec3), o: (Vec3, Vec3)) -> f64 {
    (0..3).map(|k| (m.1[k].min(o.1[k]) - m.0[k].max(o.0[k])).max(0.0)).product()
}

fn key(p: &Pose) -> (i64, i64, i64, [i64; 6]) {
    let q = |x: f64| (x / 0.25).round() as i64;
    let a = |x: f64| (x * 30.0).round() as i64;
    (q(p.t.x), q(p.t.y), q(p.t.z), [a(p.r[0][0]), a(p.r[0][1]), a(p.r[1][0]), a(p.r[1][1]), a(p.r[2][0]), a(p.r[2][2])])
}

/// Where along a slide of `s` mm toward `d` the part sits centred in an opening of what is
/// around it: between two neighbouring corners of the others (along `d`) at least as far apart
/// as the part is long that way. Stops at evenly spaced places miss a hatch a little wider
/// than the part; these do not.
fn opening_stops(m: &Solid, pose: &Pose, obs: &[&Solid], d: Vec3, s: f64) -> Vec<f64> {
    let (blo, bhi) = m.posed_box(pose);
    let (lo, hi) = (0..8)
        .map(|c| v3(if c & 1 == 0 { blo.x } else { bhi.x }, if c & 2 == 0 { blo.y } else { bhi.y }, if c & 4 == 0 { blo.z } else { bhi.z }).dot(d))
        .fold((f64::INFINITY, f64::NEG_INFINITY), |(l, h), x| (l.min(x), h.max(x)));
    let len = hi - lo;
    let mut cs: Vec<i64> = obs
        .iter()
        .flat_map(|o| o.bvh.m.positions.iter().map(|v| v.dot(d)))
        .filter(|c| *c > lo - len && *c < hi + s + len)
        .map(|c| (c / 0.05).round() as i64)
        .collect();
    cs.sort_unstable();
    cs.dedup();
    let mut out: Vec<f64> = Vec::new();
    for w in cs.windows(2) {
        let (a, b) = (w[0] as f64 * 0.05, w[1] as f64 * 0.05);
        if b - a < len + 0.1 {
            continue;
        }
        let sk = (a + b) / 2.0 - (lo + hi) / 2.0;
        if sk > 0.2 && sk < s - 0.05 {
            out.push(sk);
        }
    }
    out.truncate(8);
    out
}

/// Find a straight-out way (depth 0, slides only) for `m` out from among `obs`.
pub(crate) fn plan_straight(m: &Solid, obs: &[&Solid], budget_ms: f64) -> Plan {
    let work = AtomicU64::new(0);
    plan_with(m, obs, 0, &work, budget_ms * RAYS_PER_MS, false)
}

/// Find a way for `m` out from among `obs`: up to `depth` moves and then straight out.
/// Slides alone are searched first (they are cheap to test, and most ways in are slides);
/// then slides and turns together, in what is left of the budget.
pub(crate) fn plan(m: &Solid, obs: &[&Solid], depth: usize, budget_ms: f64) -> Plan {
    let t0 = Instant::now();
    let work = AtomicU64::new(0);
    let limit = budget_ms * RAYS_PER_MS;
    let first = plan_with(m, obs, depth, &work, limit * 0.2, false);
    if first.path.is_some() {
        return first;
    }
    let mut p = plan_with(m, obs, depth, &work, limit, true);
    p.poses += first.poses;
    p.ms = t0.elapsed().as_secs_f64() * 1e3;
    p.rays = work.load(Ordering::Relaxed);
    p
}

/// Rays cast per millisecond of budget: about what one core casts against part meshes.
pub(crate) const RAYS_PER_MS: f64 = 2500.0;

/// The search itself, until `work` (shared by both searches) passes `limit` rays.
fn plan_with(m: &Solid, obs: &[&Solid], depth: usize, work: &AtomicU64, limit: f64, with_turns: bool) -> Plan {
    let t0 = Instant::now();
    let ob = union_box(obs);
    // Straight moves: the axes, and the axes of the parts' features.
    let mut dirs: Vec<Vec3> = vec![Vec3::Z, -Vec3::Z, Vec3::X, -Vec3::X, Vec3::Y, -Vec3::Y];
    let mut turns: Vec<(Vec3, Option<Vec3>)> = vec![(Vec3::X, None), (Vec3::Y, None), (Vec3::Z, None)];
    for (p, a) in m.axes.iter().chain(obs.iter().flat_map(|o| o.axes.iter())) {
        if let Some(a) = a.try_normalized() {
            for d in [a, -a] {
                if dirs.len() < 14 && !dirs.iter().any(|x| x.dot(d) > 1.0 - 1e-6) {
                    dirs.push(d);
                }
            }
        }
        let _ = p;
    }
    // Turns about the part's own features' axes (a key in its slot, a bayonet), through them.
    // An axis is a line: one through the centre already listed is not listed again.
    let line_of = |(k, q): &(Vec3, Option<Vec3>)| (*k, q.unwrap_or(m.centre));
    for (p, a) in &m.axes {
        if turns.len() < 6
            && let Some(a) = a.try_normalized()
            && !turns.iter().map(line_of).any(|(k, q)| k.dot(a).abs() > 1.0 - 1e-6 && ((q - *p) - a * (q - *p).dot(a)).length() < 1e-6)
        {
            turns.push((a, Some(*p)));
        }
    }
    if !with_turns {
        turns.clear();
    }
    // Turning a round part about its own axis changes nothing: those turns are not tried.
    turns.retain(|t| {
        let (k, q) = line_of(t);
        !symmetric(m, k, q)
    });
    let start = Pose::at(m.centre);
    let mut seen: HashSet<(i64, i64, i64, [i64; 6])> = HashSet::new();
    seen.insert(key(&start));
    let mut level: Vec<(Pose, Vec<Move>)> = vec![(start, Vec::new())];
    let mut poses = 0usize;
    let mut blocked: Vec<(Vec3, Stop)> = Vec::new();
    // The budget is counted in rays cast, never by the clock: the same design gives the same verdict
    // however busy the machine is.
    let over = || work.load(Ordering::Relaxed) as f64 > limit;
    for lv in 0..=depth {
        let mut next: Vec<(Pose, Vec<Move>)> = Vec::new();
        for (pose, moves) in &level {
            if over() {
                return Plan { path: None, poses, ms: t0.elapsed().as_secs_f64() * 1e3, out_of_time: true, blocked, rays: work.load(Ordering::Relaxed) };
            }
            poses += 1;
            let last = moves.last();
            // The straight runs, on all cores (in order, so the answer is the same on one).
            let todo: Vec<Vec3> = dirs
                .iter()
                .copied()
                // Not straight back the way it came.
                .filter(|d| !matches!(last, Some(Move::Slide { d: pd, .. }) if pd.dot(*d) < -1.0 + 1e-6))
                .collect();
            let runs: Vec<(Vec3, Stop)> = todo.iter().copied().zip(ploceus_kernel::par::map(&todo, |&d| free_run_w(m, pose, obs, d, work))).collect();
            if let Some((d, _)) = runs.iter().find(|(_, r)| r.t.is_infinite()) {
                let mut path = moves.clone();
                path.push(Move::Out { d: *d, s: clear_after(m.posed_box(pose), ob, *d) });
                return Plan { path: Some(path), poses, ms: t0.elapsed().as_secs_f64() * 1e3, out_of_time: false, blocked, rays: work.load(Ordering::Relaxed) };
            }
            if lv == 0 {
                blocked = runs.clone();
            }
            if lv == depth {
                continue;
            }
            for (d, run) in runs {
                let s = run.t - 0.05;
                if s < 0.2 {
                    continue;
                }
                // With turns: six even stops along the run. Slides alone (the quick first
                // search): the end of the run and the openings passed on the way.
                let stops: Vec<f64> = if with_turns { (1..=6).map(|k| s * k as f64 / 6.0).collect() } else { std::iter::once(s).chain(opening_stops(m, pose, obs, d, s)).collect() };
                for sk in stops {
                    let p2 = Pose { t: pose.t + d * sk, ..*pose };
                    if seen.insert(key(&p2)) {
                        let mut mv2 = moves.clone();
                        mv2.push(Move::Slide { d, s: sk });
                        next.push((p2, mv2));
                    }
                }
            }
            // The turns, likewise on all cores.
            let mut tries: Vec<(Vec3, Vec3, f64)> = Vec::new();
            for &(k, at) in &turns {
                let pivot = at.unwrap_or_else(|| pose.point(m.centre));
                let (k, pivot) = match at {
                    // A feature's axis moves with the part.
                    Some(p) => (pose.dir(k), pose.point(p)),
                    None => (k, pivot),
                };
                for sg in [1.0, -1.0] {
                    if let Some(Move::Turn { k: pk, angle, .. }) = last
                        && pk.dot(k) > 1.0 - 1e-6
                        && angle * sg < 0.0
                    {
                        continue;
                    }
                    tries.push((k, pivot, sg));
                }
            }
            let turned_runs = ploceus_kernel::par::map(&tries, |&(k, pivot, sg)| free_turn(m, pose, obs, k, pivot, sg * std::f64::consts::FRAC_PI_2, work));
            for (&(k, pivot, sg), st) in tries.iter().zip(turned_runs) {
                {
                    let a = st.t.abs();
                    if a < 3f64.to_radians() {
                        continue;
                    }
                    let mut stops: Vec<f64> = vec![a];
                    if a > 30f64.to_radians() {
                        stops.insert(0, a / 2.0);
                    }
                    for ang in stops {
                        let p2 = turned(pose, k, pivot, sg * ang);
                        if seen.insert(key(&p2)) {
                            let mut mv2 = moves.clone();
                            mv2.push(Move::Turn { k: k * sg, pivot, angle: ang });
                            next.push((p2, mv2));
                        }
                    }
                }
            }
        }
        // Furthest out first.
        next.sort_by(|a, b| inside(m.posed_box(&a.0), ob).total_cmp(&inside(m.posed_box(&b.0), ob)));
        level = next;
        if level.is_empty() {
            break;
        }
    }
    Plan { path: None, poses, ms: t0.elapsed().as_secs_f64() * 1e3, out_of_time: false, blocked, rays: work.load(Ordering::Relaxed) }
}

const AXES: [&str; 3] = ["x", "y", "z"];

/// For an endless reference `o`: how far the box `mbox` can move along `d` (with a part along
/// its axis) while around `o` (overlapping it across its axis): to where its leading face meets
/// the modelled end, as the reference is the same all along (so the part may slide along it to
/// get past something else) but never comes off that end; none when it is not around it, or
/// leaves it sideways first.
fn endless_end(o: &Solid, mbox: (Vec3, Vec3), d: Vec3) -> Option<f64> {
    let a = o.endless?;
    if d[a].abs() < 1e-9 {
        return None;
    }
    // Sideways: when the boxes stop overlapping across the axis.
    let mut side = f64::INFINITY;
    for k in (0..3).filter(|&k| k != a) {
        if mbox.0[k] >= o.hi[k] - 1e-6 || mbox.1[k] <= o.lo[k] + 1e-6 {
            return None;
        }
        let t = if d[k] > 1e-9 {
            (o.hi[k] - mbox.0[k]) / d[k]
        } else if d[k] < -1e-9 {
            (o.lo[k] - mbox.1[k]) / d[k]
        } else {
            f64::INFINITY
        };
        side = side.min(t);
    }
    // Along it: up to the modelled end (none at all when already past it that way).
    let end = if d[a] > 0.0 { (o.hi[a] - mbox.1[a]) / d[a] } else { (o.lo[a] - mbox.0[a]) / d[a] };
    let end = end.max(0.0);
    (side > end + 1e-6).then_some(end)
}

/// The pose after a move.
fn after(p: &Pose, mv: &Move) -> Pose {
    match mv {
        Move::Slide { d, s } | Move::Out { d, s } => Pose { t: p.t + *d * *s, ..*p },
        Move::Turn { k, pivot, angle } => turned(p, *k, *pivot, *angle),
    }
}

/// A way out that goes off the end of a long reference (a cable bundle or a rod modelled as a
/// finite stretch, its features running along the move) from around it: the reference, its
/// length that way and the axis. Real ones usually go on, so the way is not there.
fn off_the_end(m: &Solid, obs: &[&Solid], path: &[Move], refs: &[&PartModel]) -> Option<(String, f64, usize)> {
    let mut pose = Pose::at(m.centre);
    for mv in path {
        let before = m.posed_box(&pose);
        let next = after(&pose, mv);
        if let Move::Slide { d, .. } | Move::Out { d, .. } = mv
            && let Some(a) = (0..3).find(|&a| d[a].abs() > 1.0 - 1e-6)
        {
            let now = m.posed_box(&next);
            for o in obs.iter().filter(|o| o.endless.is_none() && refs.iter().any(|r| r.name == o.name && (r.outside() || r.fixed))) {
                let along = o.axes.iter().any(|(_, ax)| ax.try_normalized().is_some_and(|ax| ax[a].abs() > 1.0 - 1e-6));
                // Around it: across the axis the part spans the reference (a ring on a rod, a
                // comb on a bundle), not a part inside it (a clip in a short sleeve).
                let around = (0..3).filter(|&k| k != a).all(|k| before.0[k] <= o.lo[k] + 0.5 && before.1[k] >= o.hi[k] - 0.5) && before.0[a] < o.hi[a] && before.1[a] > o.lo[a];
                let past = if d[a] > 0.0 { now.0[a] >= o.hi[a] - 1e-3 } else { now.1[a] <= o.lo[a] + 1e-3 };
                if along && around && past {
                    return Some((o.name.clone(), o.hi[a] - o.lo[a], a));
                }
            }
        }
        pose = next;
    }
    None
}

/// `part cables reference endless: y`: the axis a reference goes on along past the model.
pub(crate) fn read_endless(ev: &mut Ev, p: &ploceus_lang::ast::Part, pm: &PartModel) {
    let Some((k, v)) = p.modifiers.iter().find(|(k, _)| k.name == "endless") else { return };
    let name = &p.name.name;
    let Some(a) = v.as_ref().and_then(|v| AXES.iter().position(|x| *x == v.name.trim_start_matches(['+', '-']))) else {
        ev.diags.push(
            ploceus_lang::Diag::error("E0584", "`endless` takes the axis the part goes on along past the model: `endless: y`", k.span)
                .path(name.clone())
                .fix(format!("`part {name} reference endless: y {{` (x, y or z: the way a cable bundle, pipe or rail runs on)")),
        );
        return;
    };
    if !pm.outside() && !pm.fixed {
        ev.diags.push(
            ploceus_lang::Diag::error("E0585", format!("`{name}` is endless, but it is part of the design: only a reference (or fixed) part stands for something that goes on past the model"), k.span)
                .path(name.clone())
                .fix(format!("`part {name} reference endless: {} {{`", AXES[a])),
        );
        return;
    }
    ev.endless.insert(name.clone(), a);
}

/// The time budget a check gives (`budget: 3 s`), in ms.
pub(crate) fn budget_arg(ev: &Ev, args: &[Arg], default_ms: f64) -> Result<f64, String> {
    let Some(a) = args.iter().find(|a| a.name.as_ref().is_some_and(|n| n.name == "budget")) else { return Ok(default_ms) };
    match ev.eval(&a.value, None, false) {
        Ok(crate::value::Value::Num(v, d)) => {
            // Bare numbers are seconds.
            let s = match d {
                Some(dim) if dim == ploceus_lang::units::Dim::TIME => v,
                _ => v,
            };
            if s > 0.0 && s <= 60.0 { Ok(s * 1e3) } else { Err("`budget` is a time up to 60 s, like `budget: 3 s`".into()) }
        }
        _ => Err("`budget` is a time, like `budget: 3 s`".into()),
    }
}

/// `check assembles(pcb, box)`: `pcb` can be put in place past `box` (or past every other part,
/// with one name); `budget: 3 s` searches longer.
pub(crate) fn check_assembles(ev: &Ev, args: &[Arg]) -> Result<(Option<bool>, String), String> {
    let names: Vec<String> = args
        .iter()
        .filter(|a| a.name.is_none())
        // `assembles(knob, [base, keeper])`: the list is what it goes past.
        .flat_map(|a| if let ExprKind::List(l) = &a.value.kind { l.iter().collect() } else { vec![&a.value] })
        .map(|e| match &e.kind {
            ExprKind::Name(n) => Ok(n.clone()),
            _ => Err("`assembles` takes parts: `assembles(pcb, box)` (the part that goes in first)".to_string()),
        })
        .collect::<Result<_, _>>()?;
    let Some(first) = names.first() else { return Err("`assembles` takes the part that goes in, and what it goes into: `assembles(pcb, box)`".into()) };
    let part = |n: &str| ev.part_index.get(n).and_then(|&i| ev.parts.get(i)).ok_or_else(|| format!("no part `{n}` (write the check below the parts)"));
    let mover = part(first)?;
    if names[1..].contains(first) {
        return Err(format!("`assembles` takes the part that goes in, then the others: `{first}` cannot go past itself"));
    }
    let others: Vec<&PartModel> = if names.len() > 1 { names[1..].iter().map(|n| part(n)).collect::<Result<_, _>>()? } else { ev.parts.iter().filter(|p| p.name != *first && p.body.is_some()).collect() };
    let budget = budget_arg(ev, args, 1500.0)?;
    let m = Solid::new(mover).ok_or_else(|| format!("`{first}` did not build"))?;
    let obs: Vec<Solid> = others
        .iter()
        .filter_map(|p| {
            let mut s = Solid::new(p)?;
            s.endless = ev.endless.get(&p.name).copied();
            Some(s)
        })
        .collect();
    if obs.is_empty() {
        return Ok((Some(true), format!("nothing else is modelled for `{first}` to go past")));
    }
    let refs: Vec<&Solid> = obs.iter().collect();
    let what = if names.len() > 1 { names[1..].iter().map(|n| format!("`{n}`")).collect::<Vec<_>>().join(", ") } else { "the other parts".into() };
    // Shut inside a sealed hollow of another part: no way in at all.
    if let Some(o) = refs.iter().find(|o| o.sealed_around(m.centre)) {
        return Ok((Some(false), format!("`{first}` is sealed inside `{}`: it sits in a closed hollow of it, with no opening at all. Open the hollow to the outside (a lid, a slot to the edge), or print `{first}` in place", o.name)));
    }
    let p = plan(&m, &refs, 4, budget);
    let stats = format!("{} poses", p.poses);
    if let (Some(w), Some(o)) = (p.way_in(), p.way_out()) {
        let n = p.path.as_ref().map_or(0, |x| x.len());
        // Off the end of a long reference: real bundles, pipes and rails usually go on.
        let end = p.path.as_ref().and_then(|path| off_the_end(&m, &refs, path, &others)).map_or(String::new(), |(o, len, a)| {
            format!(
                " It gets there by going past the end of `{o}` ({} mm along {}). If `{o}` goes on past the model (a cable bundle, a pipe, a rail), mark it `part {o} reference endless: {}`: the check then needs a way on from the side",
                trim(r2(len)),
                AXES[a],
                AXES[a]
            )
        });
        return Ok((Some(true), format!("`{first}` goes into place past {what} in {n} move{}: {w}. (Out: {o}; searched {stats}){end}", if n == 1 { "" } else { "s" })));
    }
    // Every straight way out, and what stops it.
    let mut stops: Vec<String> = p.blocked.iter().take(6).map(|(d, s)| match &s.what {
        Some((f, at)) => format!("{} after {} mm by `{f}` at {}", dir_word(*d), trim(r2(s.t)), pt(*at)),
        None => format!("{} after {} mm", dir_word(*d), trim(r2(s.t))),
    }).collect();
    stops.dedup();
    if p.out_of_time {
        return Ok((None, format!("no way in found within the budget ({stats}), so this is not decided: straight out it stops {}. Give it longer (`budget: 5 s`) or make the way in plainer", stops.join("; "))));
    }
    Ok((Some(false), format!("`{first}` cannot be put in place past {what} by up to 4 slides and turns ({stats}): straight out it stops {}. Open a way in where it stops (a slot to the edge, a split part, a lead-in), or put it in before the part in its way", stops.join("; "))))
}
