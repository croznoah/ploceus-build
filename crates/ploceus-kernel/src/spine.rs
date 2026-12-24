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
use ploceus_geom::nurbs::{c2_derivatives, clamped_knots};
use ploceus_geom::{SplineSurface, Vec3, v3};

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
    loft_along_inner(profiles, path, vs, smooth, names).map_err(|e| e.within(crate::FaultOp::Loft))
}

fn loft_along_inner(profiles: &[Profile], path: &Path, vs: &[f64], smooth: bool, names: &SweepNames) -> Result<Body, KernelError> {
    loft_guided(profiles, path, vs, smooth, None, names)
}

/// One side of a loop: its plane control points per outline, interpolated along the path.
struct Col {
    knots: Vec<f64>,
    degree: usize,
    nu: usize,
    closed: bool,
    role: String,
    /// Homogeneous (x w, y w, w) per outline, per control point.
    local: Vec<Vec<Vec3>>,
    curves: Vec<C2>,
}

/// `loft_along`, and with a guide `rail`: a curve the loft's outline reaches at every
/// section. At each section the interpolated outline is scaled about the path (uniformly)
/// so that, in the direction of the rail's crossing of the section's plane, it reaches the
/// rail exactly; so the rail lies on the loft's side (within the fit tolerance) and shapes
/// its profile along the way (a bottle's shoulder, a bulging handle).
pub fn loft_guided(profiles: &[Profile], path: &Path, vs: &[f64], smooth: bool, rail: Option<&ploceus_geom::SplineCurve>, names: &SweepNames) -> Result<Body, KernelError> {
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
    let (bend, at) = path.tightest();
    if r >= bend * (1.0 - 1e-9) {
        return Err(KernelError::new(format!("the path bends tighter near ({:.1}, {:.1}, {:.1}) (radius {bend:.3} mm) than the outlines reach from it ({r:.3} mm): the loft would run into itself", at.x, at.y, at.z))
            .hint("use larger corner radii (on a spline: move the points there further apart, or draw it as `path(…, r: 20)`), or smaller outlines"));
    }
    let smooth = smooth && ns > 2;
    // The outline changes with distance along the path (not the path's parameter).
    let spine = path.spine();
    let v_start = vs[0];
    let dist = |v: f64| spine.length(v_start, v);
    let ss: Vec<f64> = vs.iter().map(|&v| dist(v)).collect();
    // Bands: one over the whole run (smooth), or one per pair of outlines.
    let bands: Vec<(usize, usize)> = if smooth { vec![(0, ns - 1)] } else { (0..ns - 1).map(|m| (m, m + 1)).collect() };
    let mut all: Vec<Vec<Col>> = Vec::new();
    for li in 0..nl {
        let lps: Vec<&ProfileLoop> = profiles.iter().map(|p| if li == 0 { &p.outer } else { &p.holes[li - 1] }).collect();
        let segs = matched(&lps)?;
        let nseg = segs[0].len();
        let closed = nseg == 1;
        let mut cols = Vec::new();
        for si in 0..nseg {
            let col: Vec<&Seg> = segs.iter().map(|s| &s[si]).collect();
            let pls = compatible(&col, closed)?;
            let nu = pls[0].ctrl.len();
            let local: Vec<Vec<Vec3>> = (0..ns).map(|k| (0..nu).map(|i| v3(pls[k].ctrl[i].x * pls[k].w[i], pls[k].ctrl[i].y * pls[k].w[i], pls[k].w[i])).collect()).collect();
            let curves: Vec<C2> = (0..nu).map(|i| C2::new(&ss, (0..ns).map(|k| local[k][i]).collect())).collect();
            cols.push(Col { knots: pls[0].knots.clone(), degree: pls[0].degree, nu, closed, role: segs[0][si].role().to_string(), local, curves });
        }
        all.push(cols);
    }
    // A side's local homogeneous control points at distance d.
    let interp = |c: &Col, d: f64| -> Vec<Vec3> {
        (0..c.nu)
            .map(|i| {
                if smooth {
                    return c.curves[i].at(d);
                }
                let k = ss.windows(2).position(|w| d <= w[1]).unwrap_or(ns - 2);
                let f = (d - ss[k]) / (ss[k + 1] - ss[k]);
                c.local[k][i] + (c.local[k + 1][i] - c.local[k][i]) * f
            })
            .collect()
    };
    // The rail's scale at v: the rail's distance from the path in the section's plane over
    // the outline's reach the same way.
    let rail_samples: Vec<(f64, Vec3)> = match rail {
        Some(rc) => {
            let (a, b) = rc.domain();
            (0..=1024).map(|k| a + (b - a) * k as f64 / 1024.0).map(|t| (t, rc.eval(t))).collect()
        }
        None => Vec::new(),
    };
    let scale = |v: f64, d: f64| -> Result<f64, KernelError> {
        let Some(rc) = rail else { return Ok(1.0) };
        let fr = path.frame_at(v);
        let side = |p: Vec3| (p - fr.origin).dot(fr.z);
        let k = rail_samples.windows(2).position(|w| side(w[0].1) * side(w[1].1) <= 0.0).ok_or_else(|| {
            KernelError::new(format!("the rail does not cross the loft's section {d:.3} mm along")).hint("run the rail from the first outline to the last, beside the path all the way")
        })?;
        let (mut lo, mut hi) = (rail_samples[k].0, rail_samples[k + 1].0);
        let slo = side(rc.eval(lo));
        for _ in 0..80 {
            let m = 0.5 * (lo + hi);
            if (side(rc.eval(m)) > 0.0) == (slo > 0.0) { lo = m } else { hi = m }
        }
        let q = fr.to_local(rc.eval(0.5 * (lo + hi)));
        let rho = (q.x * q.x + q.y * q.y).sqrt();
        if rho < 1e-6 {
            return Err(KernelError::new(format!("the rail runs into the path {d:.3} mm along")).hint("keep the rail beside the path, on the outline"));
        }
        let dir = ploceus_geom::v2(q.x / rho, q.y / rho);
        // The outline's reach toward the rail: where its sides cross that ray (outermost).
        let mut reach_out: f64 = 0.0;
        for c in &all[0] {
            let h = interp(c, d);
            let ctrl: Vec<Vec3> = h.iter().map(|p| v3(p.x / p.z, p.y / p.z, 0.0)).collect();
            let w: Vec<f64> = h.iter().map(|p| p.z).collect();
            let cv = ploceus_geom::SplineCurve::new(c.degree, c.knots.clone(), ctrl, w, false, 0.0);
            let (a, b) = cv.domain();
            let across = |t: f64| {
                let p = cv.eval(t);
                (dir.x * p.y - dir.y * p.x, dir.x * p.x + dir.y * p.y)
            };
            let n = 64;
            for j in 0..n {
                let (t0, t1) = (a + (b - a) * j as f64 / n as f64, a + (b - a) * (j + 1) as f64 / n as f64);
                let (c0, c1) = (across(t0).0, across(t1).0);
                if c0 * c1 > 0.0 {
                    continue;
                }
                let (mut lo, mut hi) = (t0, t1);
                for _ in 0..80 {
                    let m = 0.5 * (lo + hi);
                    if (across(m).0 > 0.0) == (c0 > 0.0) { lo = m } else { hi = m }
                }
                let along = across(0.5 * (lo + hi)).1;
                if along > 0.0 {
                    reach_out = reach_out.max(along);
                }
            }
        }
        if reach_out < 1e-9 {
            return Err(KernelError::new(format!("the outline does not reach toward the rail {d:.3} mm along")));
        }
        Ok(rho / reach_out)
    };
    // Say where the rail fails before fitting.
    for &v in vs {
        scale(v, dist(v))?;
    }
    let flat: Vec<&Col> = all.iter().flatten().collect();
    let section = |v: f64| -> Vec<Hp> {
        let d = dist(v);
        let k = scale(v, d).unwrap_or(f64::NAN);
        let fr = path.frame_at(v);
        flat.iter()
            .flat_map(|c| interp(c, d))
            .map(|h| {
                let wgt = h.z;
                (fr.to_world(v3(h.x / wgt * k, h.y / wgt * k, 0.0)) * wgt, wgt)
            })
            .collect()
    };
    // Per band, every side's surface.
    let mut per_band: Vec<Vec<SplineSurface>> = Vec::new();
    for &(a, b) in &bands {
        per_band.push(band(&section, vs[a], vs[b], &vs[a..=b], &flat)?);
    }
    let mut loops = Vec::new();
    let mut idx = 0;
    for cols in &all {
        let mut faces = Vec::new();
        for c in cols {
            let sps: Vec<SplineSurface> = per_band.iter().map(|sp| sp[idx].clone()).collect();
            faces.push((sps, c.role.clone()));
            idx += 1;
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

/// One band of every side over v in [a, b]: the C2 cubic in v through true sections at
/// stations (the outlines inside it among them), refined until within `TOL` at every span's
/// middle. All sides share the stations (`section` gives all their control points, side
/// after side), so neighbouring sides' shared edges are the same curve.
fn band(section: &dyn Fn(f64) -> Vec<Hp>, a: f64, b: f64, must: &[f64], cols: &[&Col]) -> Result<Vec<SplineSurface>, KernelError> {
    let nu: usize = cols.iter().map(|c| c.nu).sum();
    let mut ts: Vec<f64> = Vec::new();
    for w in must.windows(2) {
        for j in 0..4 {
            ts.push(w[0] + (w[1] - w[0]) * j as f64 / 4.0);
        }
    }
    ts.push(b);
    let bad = |s: &[Hp]| s.iter().any(|h| !(h.0.x.is_finite() && h.0.y.is_finite() && h.0.z.is_finite() && h.1.is_finite()));
    let lost = || KernelError::new("the rail does not reach the loft's outline everywhere along it").hint("run the rail beside the path from the first outline to the last, crossing each section once");
    let mut secs: Vec<Vec<Hp>> = ts.iter().map(|&t| section(t)).collect();
    if secs.iter().any(|s| bad(s)) {
        return Err(lost());
    }
    loop {
        let fit = fitted(&ts, &secs, nu);
        let mut insert = Vec::new();
        for k in 0..ts.len() - 1 {
            let m = 0.5 * (ts[k] + ts[k + 1]);
            let truth = section(m);
            if bad(&truth) {
                return Err(lost());
            }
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
    let all_fit = fitted(&ts, &secs, nu);
    let mut interior = Vec::new();
    for &t in &ts[1..n - 1] {
        interior.push(t);
        interior.push(t);
    }
    let kv = clamped_knots(3, a, b, &interior);
    let nv = 2 * n;
    let mut out = Vec::new();
    let mut off = 0;
    for c in cols {
    let cnu = c.nu;
    let mut ctrl = vec![Vec3::ZERO; cnu * nv];
    let mut w = vec![0.0; cnu * nv];
    for i in 0..cnu {
        let (xc, wc) = (&all_fit[off + i], &all_fit[nu + off + i]);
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
    out.push(SplineSurface::new(c.degree, 3, c.knots.clone(), kv.clone(), cnu, nv, ctrl, w, c.closed, false, TOL));
    off += cnu;
    }
    Ok(out)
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
