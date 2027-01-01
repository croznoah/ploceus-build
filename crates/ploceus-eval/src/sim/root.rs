//! A bound for parts no reduced model takes (branching, held in several places, not one
//! thickness): when every support lies on one side of a plane and the part's section in that
//! plane is one piece, all the load on the other side of it passes through that section.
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
use ploceus_kernel::{Mesh, par::each};

/// The most loaded one-piece section past the supports.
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
    /// Which way it is pulled there, and what way that is in what it is made of.
    pub dir: Vec3,
    pub way: &'static str,
    /// Its walls (their number) and infill (0..1), where it is not solid: the bound takes it as solid.
    pub sparse: Option<(f64, f64)>,
}

impl Bound {
    /// What it says, for a skip or a fact.
    pub fn text(&self) -> String {
        let inside = self.sparse.map_or(String::new(), |(w, f)| format!(", and lower for being {} walls round {}% infill, not solid", g(w), g(f * 100.0)));
        format!(
            "the section through {} ({}) carries all the load past it to the supports: {} MPa at {} by beam bending, so its peak stress is at least that{}",
            fmt_pt(self.centre),
            self.size,
            g(self.stress),
            fmt_pt(self.at),
            // (A bound no design comes near says nothing.)
            Some(self.yield_ / self.stress.max(1e-12)).filter(|s| *s < 100.0).map_or(String::new(), |s| format!(" (safety factor at most {}{inside}, and lower wherever a hole, a screw or a corner gathers the stress)", g(s)))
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
    // (The middle of what it is held by, by area: where a face's corners crowd is no matter.)
    let (area, sum) = sups.iter().fold((0.0, Vec3::ZERO), |(area, sum), [a, b, c]| {
        let w = (*b - *a).cross(*c - *a).length();
        (area + w, sum + (*a + *b + *c) * (w / 3.0))
    });
    if area <= 0.0 {
        return None;
    }
    let cs = sum * (1.0 / area);
    let wsum: f64 = pf.iter().map(|p| p.f.length()).sum();
    if wsum <= 0.0 {
        return None;
    }
    let cl = pf.iter().fold(Vec3::ZERO, |a, p| a + p.at * p.f.length()) * (1.0 / wsum);
    // Any plane with the supports on one side and the loads on the other will do: across the
    // way from the supports to the loads, and square to the part's own axes near it (a peg's
    // root is a face of the part, not a slanted cut through it).
    let e = (cl - cs).try_normalized()?;
    // (Next to nothing off an axis is that axis: a cut that leans takes a corner of a flat end.)
    let e = [Vec3::X, Vec3::Y, Vec3::Z].into_iter().find(|a| a.dot(e).abs() > 0.998).map_or(e, |a| a * a.dot(e).signum());
    let mut ways = vec![e];
    for a in [Vec3::X, Vec3::Y, Vec3::Z] {
        let d = a.dot(e);
        if d.abs() > 0.3 && d.abs() < 0.9999 {
            ways.push(a * d.signum());
        }
    }
    let ways = ways.into_iter().filter_map(|e| along(mesh, mat, &sups, &pf, weight, cs, e));
    ways.reduce(|a, b| if b.stress > a.stress { b } else { a })
}

/// The bound from the sections square to `e`.
fn along(mesh: &Mesh, mat: &SimMat, sups: &[&[Vec3; 3]], pf: &[super::beam::PF], weight: Option<Vec3>, cs: Vec3, e: Vec3) -> Option<Bound> {
    let proj = |p: Vec3| (p - cs).dot(e);
    let s0 = sups.iter().flat_map(|t| t.iter()).map(|p| proj(*p)).fold(f64::NEG_INFINITY, f64::max);
    // (Sections past the first of the loads carry what is past them.)
    let s1 = pf.iter().map(|p| proj(p.at)).fold(f64::NEG_INFINITY, f64::max);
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
            each(8, k, |i| {
                let s = s0 + (i as f64 + 0.5) * ds;
                let sl = slice(mesh, cs, e, u, v, s, mat.core.as_ref());
                (sl.mass * ds * mat.density(), if sl.area > 0.0 { sl.centroid } else { cs + e * s })
            })
        }
        None => Vec::new(),
    };
    let ds_w = (smax - s0) / 200.0;
    let mut best: Option<Bound> = None;
    // The first just inside the last of the supports: where a peg held by its outside comes
    // out of its hole, all the load is still in the peg, and past it in what the peg is on.
    // (Not where it stands on a flat end: there is nothing of it inside that.)
    let back = sups.iter().flat_map(|t| t.iter()).map(|p| proj(*p)).fold(f64::INFINITY, f64::min);
    let wide = sups.iter().flat_map(|t| t.iter()).map(|p| (*p - cs - e * proj(*p)).length()).fold(0.0, f64::max);
    // (Nor where a face lies right at that last plane and holds there too, a ledge's heel against
    // the wall its peg goes into: that takes its share before the peg does.)
    let heel = sups.iter().any(|t| t.iter().all(|p| (proj(*p) - s0).abs() < 1e-2));
    let inside = s0 - back > 0.1 * wide && !heel;
    let at = |k: usize| if k > 0 { s0 + (s1 - s0) * k as f64 / STATIONS as f64 } else if inside { s0 - 1e-3 } else { s0 + (s1 - s0) * 0.25 / STATIONS as f64 };
    let cuts = each(4, STATIONS, |k| slice(mesh, cs, e, u, v, at(k), mat.core.as_ref()));
    for (k, sl) in cuts.into_iter().enumerate() {
        let s = at(k);
        if sl.area <= 0.0 || sl.pieces != 1 {
            continue;
        }
        let Some(ii) = sl.inv_i() else { continue };
        let c = sl.centroid;
        let (mut f, mut m) = (Vec3::ZERO, Vec3::ZERO);
        for p in pf.iter().filter(|p| proj(p.at) > s) {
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
                    format!("{} x {} mm, {} mm²", g(w), g(sl.depth_along((r.dcos(), r.dsin()))), g(sl.full))
                },
                yield_: mat.yield_along(e),
                dir: e,
                way: mat.way(e),
                sparse: mat.core.as_ref().and(mat.inside).map(|i| (i.walls, i.infill)),
            });
        }
    }
    best.filter(|b| b.stress > 0.0)
}
