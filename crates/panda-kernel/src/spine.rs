//! Lofts along a spine: `loft(a, b, c, along: path(…))`. Each outline stands square to the
//! path at its distance along it; between them the outline changes as in a straight loft
//! (straight from one to the next, or smoothly through all) while its frame follows the path,
//! as a sweep's does. So the loft bends with the path instead of running straight from one
//! outline to the next.
//!
//! The outlines are first made compatible (one degree and knot vector per side, as for a
//! straight loft). At any v along the path the true section is then the interpolated plane
//! control points placed in the path's frame there. The side surfaces are cubic in v through
//! such sections at stations along the path, C2 across them; stations are added until the
//! surface's control points at every span's middle are within `TOL` of the true section's,
//! which bounds the surface's distance from the true one (same weights: the convex hull).

use crate::KernelError;
use crate::profile::{Profile, ProfileLoop, Seg};
use crate::sweep::{Path, SweepNames, check_loops, compatible, match_loops, reach, split_circle, tube_bands};
use crate::topo::Body;
use panda_geom::nurbs::{c2_derivatives, clamped_knots};
use panda_geom::{SplineSurface, Vec3, v3};

/// How close the side surfaces' control points stay to the true sections' (mm).
const TOL: f64 = 1e-3;
const MAX_STATIONS: usize = 600;

/// Homogeneous (x w, y w, z w, w) as (Vec3, f64).
type Hp = (Vec3, f64);

/// The cubic through (t, value, derivative) at both ends, at t.
fn herm(a: (f64, Vec3, Vec3), b: (f64, Vec3, Vec3), t: f64) -> Vec3 {
    let h = b.0 - a.0;
    let s = (t - a.0) / h;
    let (h00, h10, h01, h11) = (2.0 * s * s * s - 3.0 * s * s + 1.0, s * s * s - 2.0 * s * s + s, -2.0 * s * s * s + 3.0 * s * s, s * s * s - s * s);
    a.1 * h00 + a.2 * (h10 * h) + b.1 * h01 + b.2 * (h11 * h)
}

/// Values at `ts` and the C2 cubic through them (natural ends): its value at t.
struct C2 {
    ts: Vec<f64>,
    xs: Vec<Vec3>,
    ds: Vec<Vec3>,
}

impl C2 {
    fn new(ts: &[f64], xs: Vec<Vec3>) -> C2 {
        let h: Vec<f64> = ts.windows(2).map(|w| w[1] - w[0]).collect();
        let ds = if xs.len() > 2 { c2_derivatives(&xs, &h, false) } else { vec![(xs[1] - xs[0]) * (1.0 / h[0]); 2] };
        C2 { ts: ts.to_vec(), xs, ds }
    }
    fn at(&self, t: f64) -> Vec3 {
        let k = self.ts.windows(2).position(|w| t <= w[1]).unwrap_or(self.ts.len() - 2);
        herm((self.ts[k], self.xs[k], self.ds[k]), (self.ts[k + 1], self.xs[k + 1], self.ds[k + 1]), t)
    }
}

/// Loft through `profiles` along `path`, outline k standing square to the path at parameter
/// `vs[k]` (increasing). `smooth`: one smooth curve through all the outlines (else straight
/// from each to the next, the loft creasing at each).
pub fn loft_along(profiles: &[Profile], path: &Path, vs: &[f64], smooth: bool, names: &SweepNames) -> Result<Body, KernelError> {
    crate::budget::guard("lofting along a path")?;
    let ns = profiles.len();
    if ns < 2 || vs.len() != ns {
        return Err(KernelError::new("a loft needs at least two outlines, one position along the path each"));
    }
    if vs.windows(2).any(|w| w[1] <= w[0] + 1e-9) {
        return Err(KernelError::new("the outlines must stand in order along the path, each further along"));
    }
    let profiles: Vec<Profile> = profiles.iter().map(check_loops).collect::<Result<_, _>>()?;
    let nl = profiles[0].holes.len() + 1;
    if profiles.iter().any(|p| p.holes.len() + 1 != nl) {
        return Err(KernelError::new("every outline of a loft needs the same number of holes"));
    }
    let r = profiles.iter().map(reach).fold(0.0, f64::max);
    let bend = path.min_radius();
    if r >= bend * (1.0 - 1e-9) {
        return Err(KernelError::new(format!("the path bends tighter (radius {bend:.3} mm) than the outlines reach from it ({r:.3} mm): the loft would run into itself"))
            .hint("use larger corner radii, or smaller outlines"));
    }
    let smooth = smooth && ns > 2;
    // The outline changes with distance along the path (not the path's parameter).
    let spine = path.spine();
    let v_start = vs[0];
    let dist = |v: f64| spine.length(v_start, v);
    let ss: Vec<f64> = vs.iter().map(|&v| dist(v)).collect();
    // Bands: one over the whole run (smooth), or one per pair of outlines.
    let bands: Vec<(usize, usize)> = if smooth { vec![(0, ns - 1)] } else { (0..ns - 1).map(|m| (m, m + 1)).collect() };
    let mut loops = Vec::new();
    for li in 0..nl {
        let lps: Vec<&ProfileLoop> = profiles.iter().map(|p| if li == 0 { &p.outer } else { &p.holes[li - 1] }).collect();
        let segs = matched(&lps)?;
        let nseg = segs[0].len();
        let closed = nseg == 1;
        let mut faces = Vec::new();
        for si in 0..nseg {
            let col: Vec<&Seg> = segs.iter().map(|s| &s[si]).collect();
            let pls = compatible(&col, closed)?;
            let nu = pls[0].ctrl.len();
            // Local homogeneous control points per outline, and their interpolation in v.
            let local: Vec<Vec<Vec3>> = (0..ns).map(|k| (0..nu).map(|i| v3(pls[k].ctrl[i].x * pls[k].w[i], pls[k].ctrl[i].y * pls[k].w[i], pls[k].w[i])).collect()).collect();
            let curves: Vec<C2> = (0..nu).map(|i| C2::new(&ss, (0..ns).map(|k| local[k][i]).collect())).collect();
            let section = |v: f64| -> Vec<Hp> {
                // Within a ruled band, straight from one outline to the next.
                let d = dist(v);
                let local_at = |i: usize| -> Vec3 {
                    if smooth {
                        return curves[i].at(d);
                    }
                    let k = ss.windows(2).position(|w| d <= w[1]).unwrap_or(ns - 2);
                    let f = (d - ss[k]) / (ss[k + 1] - ss[k]);
                    local[k][i] + (local[k + 1][i] - local[k][i]) * f
                };
                let fr = path.frame_at(v);
                (0..nu)
                    .map(|i| {
                        let h = local_at(i);
                        let wgt = h.z;
                        (fr.to_world(v3(h.x / wgt, h.y / wgt, 0.0)) * wgt, wgt)
                    })
                    .collect()
            };
            let mut sps = Vec::new();
            for &(a, b) in &bands {
                sps.push(band(&section, vs[a], vs[b], &vs[a..=b], &pls[0].knots, pls[0].degree, nu, closed)?);
            }
            faces.push((sps, segs[0][si].role().to_string()));
        }
        loops.push(faces);
    }
    let vb: Vec<f64> = if smooth { vec![vs[0], vs[ns - 1]] } else { vs.to_vec() };
    let mut b = tube_bands(loops, &vb, path.frame_at(vs[0]), path.frame_at(vs[ns - 1]), names)?;
    crate::splines::analytic_forms(&mut b);
    Ok(b)
}

/// The loops' segments matched side for side (as a straight loft matches them).
fn matched(lps: &[&ProfileLoop]) -> Result<Vec<Vec<Seg>>, KernelError> {
    let ns = lps.len();
    let nseg = lps.iter().map(|l| l.segs.len()).max().unwrap();
    let mut segs: Vec<Vec<Seg>> = Vec::new();
    for (k, l) in lps.iter().enumerate() {
        let like = (0..ns).filter(|&j| lps[j].segs.len() == nseg).min_by_key(|&j| (j as isize - k as isize).unsigned_abs()).map(|j| lps[j]).unwrap();
        if l.segs.len() == nseg {
            segs.push(l.segs.clone());
        } else if let (1, Some(split)) = (l.segs.len(), split_circle(&l.segs[0], like)) {
            segs.push(split);
        } else {
            return match_loops(lps);
        }
    }
    Ok(segs)
}

/// One band of a side over v in [a, b]: the C2 cubic in v through true sections at stations
/// (the outlines inside it among them), refined until within `TOL` at every span's middle.
#[allow(clippy::too_many_arguments)]
fn band(section: &dyn Fn(f64) -> Vec<Hp>, a: f64, b: f64, must: &[f64], ku: &[f64], du: usize, nu: usize, closed: bool) -> Result<SplineSurface, KernelError> {
    let mut ts: Vec<f64> = Vec::new();
    for w in must.windows(2) {
        for j in 0..4 {
            ts.push(w[0] + (w[1] - w[0]) * j as f64 / 4.0);
        }
    }
    ts.push(b);
    let mut secs: Vec<Vec<Hp>> = ts.iter().map(|&t| section(t)).collect();
    loop {
        let fit = fitted(&ts, &secs, nu);
        let mut insert = Vec::new();
        for k in 0..ts.len() - 1 {
            let m = 0.5 * (ts[k] + ts[k + 1]);
            let truth = section(m);
            let err = (0..nu).map(|i| {
                let h = fit[i].at(m);
                let w = truth[i].1;
                (v3(h.x, h.y, h.z) * (1.0 / fit_w(&fit[nu + i], m)) - truth[i].0 * (1.0 / w)).length()
            }).fold(0.0, f64::max);
            if err > TOL {
                insert.push((k + 1, m, truth));
            }
        }
        if insert.is_empty() {
            break;
        }
        if ts.len() + insert.len() > MAX_STATIONS {
            return Err(KernelError::new("the loft along this path needs too many sections to follow it").hint("use larger corner radii on the path, or fewer outlines close together"));
        }
        for (k, m, s) in insert.into_iter().rev() {
            ts.insert(k, m);
            secs.insert(k, s);
        }
    }
    // The cubic in v as B-spline control points: double knots at the stations.
    let n = ts.len();
    let fit = fitted(&ts, &secs, nu);
    let mut interior = Vec::new();
    for &t in &ts[1..n - 1] {
        interior.push(t);
        interior.push(t);
    }
    let kv = clamped_knots(3, a, b, &interior);
    let nv = 2 * n;
    let mut ctrl = vec![Vec3::ZERO; nu * nv];
    let mut w = vec![0.0; nu * nv];
    for i in 0..nu {
        let (xc, wc) = (&fit[i], &fit[nu + i]);
        let mut put = |j: usize, p: Vec3, ww: f64| -> Result<(), KernelError> {
            if ww <= 1e-9 {
                return Err(KernelError::new("the loft along this path is degenerate; try `ruled: true`"));
            }
            ctrl[i * nv + j] = p * (1.0 / ww);
            w[i * nv + j] = ww;
            Ok(())
        };
        put(0, xc.xs[0], wc.xs[0].x)?;
        for k in 0..n - 1 {
            let hk = ts[k + 1] - ts[k];
            put(2 * k + 1, xc.xs[k] + xc.ds[k] * (hk / 3.0), wc.xs[k].x + wc.ds[k].x * (hk / 3.0))?;
            put(2 * k + 2, xc.xs[k + 1] - xc.ds[k + 1] * (hk / 3.0), wc.xs[k + 1].x - wc.ds[k + 1].x * (hk / 3.0))?;
        }
        put(nv - 1, xc.xs[n - 1], wc.xs[n - 1].x)?;
    }
    Ok(SplineSurface::new(du, 3, ku.to_vec(), kv, nu, nv, ctrl, w, closed, false, TOL))
}

/// Per control point i: the C2 cubic of its homogeneous xyz (index i) and of its weight
/// (index nu + i, in x) through the stations.
fn fitted(ts: &[f64], secs: &[Vec<Hp>], nu: usize) -> Vec<C2> {
    let mut out: Vec<C2> = (0..nu).map(|i| C2::new(ts, secs.iter().map(|s| s[i].0).collect())).collect();
    out.extend((0..nu).map(|i| C2::new(ts, secs.iter().map(|s| v3(s[i].1, 0.0, 0.0)).collect())));
    out
}

fn fit_w(c: &C2, t: f64) -> f64 {
    c.at(t).x
}
