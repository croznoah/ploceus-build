//! A bound for parts no reduced model takes (branching, held in several places, not one
//! thickness): when every support lies on one side of a plane and every load on the other, and
//! the part's section in that plane is one piece, all the load passes through that section.
//! Statics then gives the force and moment it carries exactly, and beam bending gives the
//! stress across it. That is the nominal stress at that section: the part's peak stress is at
//! least that (the branches, corners and holes past it can only add to it), so it can fail a
//! `stress` or `safety_factor` check for certain, and it says what the root carries when it
//! cannot pass one.

use ploceus_geom::math::Math;
use super::section::slice;
use super::{SimMat, fmt_pt, g};
use crate::loads::LoadCase;
use ploceus_geom::Vec3;
use ploceus_kernel::Mesh;

/// The most loaded one-piece section between the supports and the loads.
#[derive(Clone, Debug)]
pub(crate) struct Bound {
    /// Nominal stress across the section (MPa): bending, axial and twist, von Mises.
    pub stress: f64,
    pub at: Vec3,
    /// The section's centre and size, for the digest.
    pub centre: Vec3,
    pub size: String,
    /// Yield along the part's length there (MPa).
    pub yield_: f64,
}

impl Bound {
    /// What it says, for a skip or a fact.
    pub fn text(&self) -> String {
        format!(
            "the section through {} ({}) carries all the load between its supports and its loads: {} MPa at {} by beam bending, so its peak stress is at least that (safety factor at most {})",
            fmt_pt(self.centre),
            self.size,
            g(self.stress),
            fmt_pt(self.at),
            g(self.yield_ / self.stress.max(1e-12))
        )
    }
}

const STATIONS: usize = 60;

/// The bound for part `pname` in `case`, when its supports and loads lie on two sides of a
/// one-piece section.
pub(crate) fn bound(pname: &str, mesh: &Mesh, case: &LoadCase, mat: &SimMat) -> Option<Bound> {
    let pf = super::beam::forces(pname, case).ok()?;
    let weight = case.gravity.as_ref().filter(|g| g.parts.iter().any(|p| p.0 == pname)).map(|g| g.accel);
    if pf.is_empty() {
        return None;
    }
    let sups: Vec<&[Vec3; 3]> = case.supports.iter().filter(|s| s.part == pname).flat_map(|s| s.faces.triangles.iter()).collect();
    if sups.is_empty() {
        return None;
    }
    let n_s = sups.len() as f64 * 3.0;
    let cs = sups.iter().flat_map(|t| t.iter()).fold(Vec3::ZERO, |a, p| a + *p) * (1.0 / n_s);
    let wsum: f64 = pf.iter().map(|p| p.f.length()).sum();
    if wsum <= 0.0 {
        return None;
    }
    let cl = pf.iter().fold(Vec3::ZERO, |a, p| a + p.at * p.f.length()) * (1.0 / wsum);
    let e = (cl - cs).try_normalized()?;
    let proj = |p: Vec3| (p - cs).dot(e);
    let s0 = sups.iter().flat_map(|t| t.iter()).map(|p| proj(*p)).fold(f64::NEG_INFINITY, f64::max);
    let s1 = pf.iter().map(|p| proj(p.at)).fold(f64::INFINITY, f64::min);
    if !(s1 - s0 > 1e-3) {
        return None;
    }
    let total = pf.iter().fold(Vec3::ZERO, |a, p| a + p.f);
    let across = total - e * total.dot(e);
    let u = across.try_normalized().unwrap_or_else(|| e.any_perpendicular().normalized());
    let v = e.cross(u);
    // Its own weight beyond each section, from thin slices of all of it past the supports.
    let smax = mesh.positions.iter().map(|p| proj(*p)).fold(f64::NEG_INFINITY, f64::max);
    let wslices: Vec<(f64, Vec3)> = match weight {
        Some(_) => {
            let k = 200;
            let ds = (smax - s0) / k as f64;
            (0..k)
                .map(|i| {
                    let s = s0 + (i as f64 + 0.5) * ds;
                    let sl = slice(mesh, cs, e, u, v, s);
                    (sl.area * ds * mat.density(), if sl.area > 0.0 { sl.centroid } else { cs + e * s })
                })
                .collect()
        }
        None => Vec::new(),
    };
    let ds_w = (smax - s0) / 200.0;
    let mut best: Option<Bound> = None;
    for k in 1..STATIONS {
        let s = s0 + (s1 - s0) * k as f64 / STATIONS as f64;
        let sl = slice(mesh, cs, e, u, v, s);
        if sl.area <= 0.0 || sl.pieces != 1 {
            continue;
        }
        let Some(ii) = sl.inv_i() else { continue };
        let c = sl.centroid;
        let (mut f, mut m) = (Vec3::ZERO, Vec3::ZERO);
        for p in &pf {
            f = f + p.f;
            m = m + (p.at - c).cross(p.f);
        }
        if let Some(a) = weight {
            for (i, (mass, at)) in wslices.iter().enumerate() {
                if s0 + (i as f64 + 0.5) * ds_w > s {
                    f = f + a * *mass;
                    m = m + (*at - c).cross(a * *mass);
                }
            }
        }
        let nn = f.dot(e);
        let a = (-m.dot(v), m.dot(u));
        let (gu, gv) = (ii[0][0] * a.0 + ii[0][1] * a.1, ii[1][0] * a.0 + ii[1][1] * a.1);
        let rmax = sl.pts.iter().map(|p| (p.0 * p.0 + p.1 * p.1).sqrt()).fold(0.0, f64::max);
        let tau = m.dot(e).abs() * rmax / (sl.iuu + sl.ivv).max(1e-12);
        let mut top = (0.0f64, (0.0, 0.0));
        for p in &sl.pts {
            let st = nn / sl.area + p.0 * gu + p.1 * gv;
            let eq = (st * st + 3.0 * tau * tau).sqrt();
            if eq > top.0 {
                top = (eq, *p);
            }
        }
        if best.as_ref().is_none_or(|b| top.0 > b.stress) {
            best = Some(Bound {
                stress: top.0,
                at: c + u * top.1.0 + v * top.1.1,
                centre: c,
                size: {
                    // Its own sizes (the narrowest way across it, and across that), not along the
                    // load: a 24 x 6 stem loaded on the diagonal is still 24 x 6.
                    let (w, k) = (0..180).map(|k| (sl.depth_along(((k as f64).to_radians().dcos(), (k as f64).to_radians().dsin())), k)).fold((f64::INFINITY, 0), |a, c| if c.0 < a.0 { c } else { a });
                    let r = ((k + 90) as f64).to_radians();
                    format!("{} x {} mm, {} mm²", g(w), g(sl.depth_along((r.dcos(), r.dsin()))), g(sl.area))
                },
                yield_: mat.yield_along(e),
            });
        }
    }
    best.filter(|b| b.stress > 0.0)
}
