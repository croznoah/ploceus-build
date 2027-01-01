//! Exact mass properties.
//!
//! Volume and first moments come from the divergence theorem,
//!   V = (1/3) surface integral of p . n dA,   integral of p dV = (1/4) surface integral of p (p . n) dA,
//! and each face integral is turned into a boundary integral in the face's own (u, v) space
//! by Green's theorem: double integral of f du dv = closed integral of Q dv, with Q = integral of f du.
//! Integrands on analytic surfaces are smooth, so Gauss–Legendre quadrature is exact to round-off.
//! Nothing is tessellated: the answer does not depend on mesh resolution.

use ploceus_geom::math::Math;
use crate::topo::{Body, FaceId};
use crate::memo::FaceMemo;
use ploceus_geom::{Fingerprint, PCurve, Surface, Vec2, Vec3, gauss, v3};
use std::f64::consts::{FRAC_PI_2, FRAC_PI_4, TAU};
use std::hash::Hasher;

/// Per face: [volume part, x, y, z moments, area, vector area x, y, z].
const N: usize = 8;

#[derive(Clone, Copy, Debug, Default)]
pub struct MassProps {
    /// mm³
    pub volume: f64,
    /// mm²
    pub area: f64,
    /// mm
    pub centroid: Vec3,
}

pub fn mass_props(b: &Body) -> MassProps {
    let mut acc = [0.0; N];
    for r in all_face_integrals(b) {
        for k in 0..N {
            acc[k] += r[k];
        }
    }
    props_of(acc, reference_point(b))
}

/// The point volumes are measured from: the middle of the body's vertices. Faces meet along
/// fitted (marched) edges only to within the fit tolerance, so the faces' trimmed boundaries
/// leave a strip of gap a few 1e-8 mm wide; the divergence theorem then gives a volume that
/// moves with the origin by (1/3) origin . (the gap's vector area). Measured from a point
/// near the body that drift is as small as the body, not as its distance from the world
/// origin (a 0.3 mm^3 lens 15 mm out was 4e-6 mm^3 off).
fn reference_point(b: &Body) -> Vec3 {
    let (mut lo, mut hi) = (Vec3 { x: f64::INFINITY, y: f64::INFINITY, z: f64::INFINITY }, Vec3 { x: f64::NEG_INFINITY, y: f64::NEG_INFINITY, z: f64::NEG_INFINITY });
    for v in &b.vertices {
        lo = lo.min(v.point);
        hi = hi.max(v.point);
    }
    if lo.x.is_finite() { (lo + hi) * 0.5 } else { Vec3::ZERO }
}

/// The volume of faces with integrals `r` (summed), measured from `c`: exact for a closed
/// boundary, whose vector area is zero, and the least moved by gaps along fitted edges.
fn volume_from(r: &[f64; N], c: Vec3) -> f64 {
    r[0] - c.dot(Vec3 { x: r[5], y: r[6], z: r[7] }) / 3.0
}

fn props_of(acc: [f64; N], c: Vec3) -> MassProps {
    let volume = volume_from(&acc, c);
    let centroid = if volume.abs() > 0.0 {
        Vec3 {
            x: acc[1],
            y: acc[2],
            z: acc[3],
        } / volume
    } else {
        Vec3::ZERO
    };
    MassProps {
        volume,
        area: acc[4],
        centroid,
    }
}

/// `mass_props` and `topology` together, from one pass over the faces (each face's
/// integrals are the expensive part of both).
pub fn mass_and_topology(b: &Body) -> (MassProps, Topology) {
    let mut acc = [0.0; N];
    let mut vol = vec![0.0; b.shells.len()];
    let c = reference_point(b);
    for (f, r) in all_face_integrals(b).into_iter().enumerate() {
        for k in 0..N {
            acc[k] += r[k];
        }
        vol[b.faces[f].shell.ix()] += volume_from(&r, c);
    }
    (props_of(acc, reference_point(b)), topology_of(b, &vol))
}

pub fn face_area(b: &Body, f: FaceId) -> f64 {
    face_integrals(b, f)[4]
}

/// Area and area centroid of one face.
pub fn face_area_centroid(b: &Body, f: FaceId) -> (f64, Vec3) {
    let r = integrate_face::<4>(b, f, false, |p, n, sign| {
        let a = n.length() * sign;
        [a, p.x * a, p.y * a, p.z * a]
    });
    let c = if r[0].abs() > 0.0 {
        Vec3 {
            x: r[1],
            y: r[2],
            z: r[3],
        } / r[0]
    } else {
        Vec3::ZERO
    };
    (r[0], c)
}

/// [volume part, x moment, y moment, z moment, area, vector area x, y, z] contributed by one face.
///
/// Remembered by the face's content (see `memo`).
static FACE_INTEGRALS: FaceMemo<[f64; N]> = FaceMemo::new(100_000);

/// Volume-only face integrals [volume part, vector area x, y, z], for callers (like boolean
/// sanity checks) that only need volume without area (`sqrt`) or moments.
static FACE_VOLUMES: FaceMemo<[f64; 4]> = FaceMemo::new(100_000);

fn face_integrals(b: &Body, f: FaceId) -> [f64; N] {
    FACE_INTEGRALS.get(b, f, || integrate_face_integrals(b, f))
}

/// Exact volume of `b`, computing only the 4 volume/vector-area components when a face is not
/// already in `FACE_INTEGRALS`.
pub fn body_volume(b: &Body) -> f64 {
    let mut acc = [0.0; 4];
    for r in FACE_VOLUMES.get_all(b, |f| {
        if let Some(full) = FACE_INTEGRALS.peek_face(b, f) {
            [full[0], full[5], full[6], full[7]]
        } else {
            integrate_face_volume(b, f)
        }
    }) {
        for k in 0..4 {
            acc[k] += r[k];
        }
    }
    let c = reference_point(b);
    acc[0] - c.dot(Vec3 { x: acc[1], y: acc[2], z: acc[3] }) / 3.0
}

/// `face_integrals` of every face, in order (new faces integrated in parallel).
/// Per face: [volume part, x, y, z moments, area] (memoised; for the validator).
pub(crate) fn all_integrals(b: &Body) -> Vec<[f64; 5]> {
    let c = reference_point(b);
    all_face_integrals(b).into_iter().map(|r| [volume_from(&r, c), r[1], r[2], r[3], r[4]]).collect()
}

fn all_face_integrals(b: &Body) -> Vec<[f64; N]> {
    FACE_INTEGRALS.get_all(b, |f| integrate_face_integrals(b, f))
}

fn integrate_face_integrals(b: &Body, f: FaceId) -> [f64; N] {
    integrate_face::<N>(b, f, false, |p, n, sign| {
        let pn = p.dot(n);
        [
            pn / 3.0,
            p.x * pn / 4.0,
            p.y * pn / 4.0,
            p.z * pn / 4.0,
            n.length() * sign,
            n.x,
            n.y,
            n.z,
        ]
    })
}

fn integrate_face_volume(b: &Body, f: FaceId) -> [f64; 4] {
    integrate_face::<4>(b, f, true, |p, n, _| {
        let pn = p.dot(n);
        [pn / 3.0, n.x, n.y, n.z]
    })
}

type Rule = &'static (Vec<f64>, Vec<f64>);

/// The Gauss rules one knot span of a spline surface takes along u and along v; `None` where
/// the spans must be cut finer. Along a direction the surface is polynomial in (weights only
/// across it, as a fitted blend's) the volume integrand has degree at most 3 d - 1, which a
/// rule matched to the degree integrates to machine precision. The area's square root is no
/// polynomial: along v it gets the full 20 points (with 6 or 8, the area of a small loft was
/// 0.1 mm^2 off), as does everything on rational spans.
fn span_rules(sp: &ploceus_geom::SplineSurface, vol_only: bool) -> (Option<Rule>, Option<Rule>) {
    let exact = |d: usize| match d {
        1 | 2 => gauss::rule4(),
        3 => gauss::rule5(),
        4 => gauss::rule6(),
        _ => gauss::rule8(),
    };
    let weight = |i: usize, j: usize| sp.weights[i * sp.nv + j];
    let rational = if vol_only { gauss::rule10() } else { gauss::rule20() };
    let along_u = if sp.du <= 5 && (sp.weights.is_empty() || (0..sp.nv).all(|j| (0..sp.nu).all(|i| weight(i, j) == weight(0, j)))) {
        Some(match (vol_only, sp.du) {
            (true, d) => exact(d),
            (false, 1..=3) => gauss::rule8(),
            _ => gauss::rule10(),
        })
    } else {
        (sp.du <= 3).then_some(rational)
    };
    let along_v = if sp.dv <= 5 && (sp.weights.is_empty() || (0..sp.nu).all(|i| (0..sp.nv).all(|j| weight(i, j) == weight(i, 0)))) {
        Some(match (vol_only, sp.dv) {
            (true, d) => exact(d),
            (false, 1) => gauss::rule8(),
            _ => gauss::rule20(),
        })
    } else {
        (sp.dv <= 3).then_some(rational)
    };
    (along_u, along_v)
}

/// Whether every loop of a spline face closes in u, each edge starting where the one before it
/// ended (or whole turns from there). Where the surface shrinks to a point (a round running
/// into a crease) the outline has no edge across it: nothing to the integral of Q dv, as v
/// stays, but not to that of Q du.
fn closes_in_u(b: &Body, face: &crate::topo::Face, sp: &ploceus_geom::SplineSurface, scale: f64) -> bool {
    let (ua, ub) = sp.domain_u();
    face.loops.iter().all(|l| {
        let cs = &b.loops[l.ix()].coedges;
        let end = |c: crate::topo::CoedgeId, last: bool| {
            let (t0, t1) = b.coedge_range(c);
            b.coedges[c.ix()].pcurve.eval(if last { t1 } else { t0 })
        };
        (0..cs.len()).all(|k| {
            let (at, next) = (end(cs[k], true), end(cs[(k + 1) % cs.len()], false));
            let mut gap = next.x - at.x;
            if sp.closed_u {
                let turns = (gap / (ub - ua)).round() * (ub - ua);
                // (A whole turn at the tip of a cone or the pole of a ball is a gap too: the
                // surface is one point all the way round there. Along a ring it is not.)
                let other = at.x + if at.x + 0.5 * (ub - ua) <= ub { 0.5 } else { -0.5 } * (ub - ua);
                if turns == 0.0 || sp.eval(at.x, at.y).distance(sp.eval(other, at.y)) > 1e-4 {
                    gap -= turns;
                }
            }
            (gap * scale).abs() < 1e-3
        })
    })
}

/// Surface integral over a face of g(p, S_u x S_v, sense sign) du dv, via Green's theorem in (u, v).
fn integrate_face<const M: usize>(b: &Body, f: FaceId, vol_only: bool, g: impl Fn(Vec3, Vec3, f64) -> [f64; M] + Sync) -> [f64; M] {
    let face = &b.faces[f.ix()];
    let s = b.surface_of(f).clone();
    let sign = if face.sense { 1.0 } else { -1.0 };
    // Spline with significantly fewer v-spans than u-spans (extruded profiles, rollball fillets,
    // and lofts): Green's theorem along v (`-∮ Q_v(u, v) du`) integrates across the few v-spans
    // instead of integrating across all u-spans at every v-sample.
    if let Surface::Spline(sp) = &s
        && !sp.closed_v
        && sp.nu > sp.du + 2
        && (sp.nv - sp.dv) * 2 <= (sp.nu - sp.du)
        && closes_in_u(b, face, sp, s.metric_scale().0)
    {
        return integrate_spline_along_v::<M>(b, face, sp, s.metric_scale(), sign, vol_only, &g);
    }
    // Integrands are polynomial along straight (u, v) directions of planes and along the
    // axis of cylinders, so one 20-point Gauss piece is exact there; angular directions are
    // split into pieces of at most pi/4.
    let frame = *s.frame();
    let flat = matches!(s, Surface::Plane { .. } | Surface::Cylinder { .. });
    let ring = Ring::new(&s);
    let (poly_u, poly_v) = match &s {
        Surface::Spline(sp) => span_rules(sp, vol_only),
        _ => (None, None),
    };

    // Precomputed u-quadrature samples for integrating along u from `u0` to `u1` at many `v`s.
    struct UPlan {
        /// (u span, basis N_j(u), basis N'_j(u), signed quadrature weight)
        nodes: Vec<(usize, [f64; ploceus_geom::nurbs::MAX_DEG + 1], [f64; ploceus_geom::nurbs::MAX_DEG + 1], f64)>,
        col_lo: usize,
        col_hi: usize,
    }
    let build_u_plan = |sp: &ploceus_geom::SplineSurface, u0: f64, u1: f64| -> UPlan {
        let mut ts = vec![u0];
        ts.extend(sp.breaks(true, u0, u1));
        if u1 < u0 {
            ts[1..].reverse();
        }
        ts.push(u1);
        let mut nodes = Vec::new();
        let (mut col_lo, mut col_hi) = (sp.nu, 0usize);
        for w in ts.windows(2) {
            let (a, z) = (w[0], w[1]);
            if a == z {
                continue;
            }
            let (pieces, rule) = match poly_u {
                Some(r) => (1usize, r),
                None => ((((z - a).abs() / FRAC_PI_2).ceil() as usize).clamp(1, 64), gauss::rule20()),
            };
            let h = (z - a) / pieces as f64;
            let half = h * 0.5;
            let (xs, ws) = rule;
            for k in 0..pieces {
                let mid = a + h * (k as f64 + 0.5);
                for (&xi, &wi) in xs.iter().zip(ws) {
                    let x = mid + xi * half;
                    let (su, bu0, bu1) = sp.basis_u_at1(x);
                    col_lo = col_lo.min(su - sp.du);
                    col_hi = col_hi.max(su + 1);
                    nodes.push((su, bu0, bu1, wi * half));
                }
            }
        }
        if col_lo > col_hi {
            (col_lo, col_hi) = (0, 0);
        }
        UPlan { nodes, col_lo, col_hi }
    };

    // Fast path: a rectangular spline face (1 loop of straight iso-parametric edges, 2 vertical
    // sides covering the same v range) integrates directly over [u_b, u_a] x [v_0, v_1], calling
    // `VRowBuf::fill` once per v instead of twice and precomputing the u-basis once.
    if let Surface::Spline(sp) = &s
        && face.loops.len() == 1
    {
        let cs = &b.loops[face.loops[0].ix()].coedges;
        let mut verts: Vec<(f64, f64, f64)> = Vec::new();
        let mut all_iso_lines = true;
        for &c in cs {
            let pc = &b.coedges[c.ix()].pcurve;
            let (t0, t1) = b.coedge_range(c);
            match *pc {
                PCurve::Line { origin: _, dir } if dir.y == 0.0 => {}
                PCurve::Line { origin, dir } if dir.x == 0.0 => {
                    verts.push((origin.x, origin.y + dir.y * t0, origin.y + dir.y * t1));
                }
                _ => {
                    all_iso_lines = false;
                    break;
                }
            }
        }
        if all_iso_lines && verts.len() == 2 {
            let (ua, va0, va1) = verts[0];
            let (ub, vb0, vb1) = verts[1];
            if (va0 - vb1).abs() <= 1e-13 && (va1 - vb0).abs() <= 1e-13 {
                let uplan = build_u_plan(sp, ub, ua);
                let mut vts = vec![va0];
                vts.extend(sp.breaks(false, va0, va1));
                if va1 < va0 {
                    vts[1..].reverse();
                }
                vts.push(va1);
                let mut row = ploceus_geom::strip::VRowBuf::new(sp);
                let du = sp.du;
                let mut acc = [0.0; M];
                for w in vts.windows(2) {
                    let (a, z) = (w[0], w[1]);
                    if a == z {
                        continue;
                    }
                    let (pieces, rule) = match poly_v {
                        Some(r) => (1usize, r),
                        None => ((((z - a).abs() / FRAC_PI_2).ceil() as usize).clamp(1, 64), gauss::rule20()),
                    };
                    let h = (z - a) / pieces as f64;
                    let half = h * 0.5;
                    let (xs, ws) = rule;
                    for k in 0..pieces {
                        let mid = a + h * (k as f64 + 0.5);
                        for (&xi, &wi) in xs.iter().zip(ws) {
                            let v = mid + xi * half;
                            row.fill(sp, v, uplan.col_lo, uplan.col_hi);
                            let mut inner = [0.0; M];
                            for &(su, ref bu0, ref bu1, uwt) in &uplan.nodes {
                                let (p, su_v, sv_v) = row.derivs1_with_basis(du, su, bu0, bu1);
                                let val = g(p, su_v.cross(sv_v), sign);
                                for c in 0..M {
                                    inner[c] += val[c] * uwt;
                                }
                            }
                            let vwt = wi * half;
                            for c in 0..M {
                                acc[c] += inner[c] * vwt;
                            }
                        }
                    }
                }
                return acc;
            }
        }
    }

    // Q(u, v) = integral from u_base to u of f(s, v) ds, all quantities at once.
    // On a spline face Q starts from a u in the middle of the face (any constant will do):
    // the integrals in u are then half as long.
    let u_base = if matches!(s, Surface::Spline(_)) {
        let (mut lo, mut hi) = (f64::INFINITY, f64::NEG_INFINITY);
        for &l in &face.loops {
            for &c in &b.loops[l.ix()].coedges {
                let (t0, t1) = b.coedge_range(c);
                for k in 0..4 {
                    let u = b.coedges[c.ix()].pcurve.eval(t0 + (t1 - t0) * k as f64 / 4.0).x;
                    lo = lo.min(u);
                    hi = hi.max(u);
                }
            }
        }
        if lo.is_finite() { 0.5 * (lo + hi) } else { 0.0 }
    } else {
        0.0
    };
    // What `q` keeps from one point to the next: a row of a spline face, and the last u's
    // weights on a surface of revolution.
    type Kept = (std::cell::RefCell<Option<ploceus_geom::strip::VRowBuf>>, std::cell::Cell<Option<(f64, [f64; 5])>>);
    let buffers = || -> Kept {
        let row = match &s {
            Surface::Spline(sp) => Some(ploceus_geom::strip::VRowBuf::new(sp)),
            _ => None,
        };
        (std::cell::RefCell::new(row), std::cell::Cell::new(None))
    };
    // Precompute Gauss nodes + u-basis for every full u-span of a non-closed spline face, so
    // `q(u, v)` avoids recomputing `bu` basis and heap-allocating `breaks` on interior spans.
    struct FullUSpan {
        su: usize,
        t0: f64,
        t1: f64,
        nodes: Vec<([f64; ploceus_geom::nurbs::MAX_DEG + 1], [f64; ploceus_geom::nurbs::MAX_DEG + 1], f64)>,
    }
    let full_u_spans: Vec<FullUSpan> = match &s {
        Surface::Spline(sp) if !sp.closed_u => {
            let mut out = Vec::with_capacity(sp.nu - sp.du);
            for su in sp.du..sp.nu {
                let (a, z) = (sp.ku[su], sp.ku[su + 1]);
                if z <= a {
                    continue;
                }
                let (pieces, rule) = match poly_u {
                    Some(r) => (1usize, r),
                    None => ((((z - a).abs() / FRAC_PI_2).ceil() as usize).clamp(1, 64), gauss::rule20()),
                };
                let h = (z - a) / pieces as f64;
                let half = h * 0.5;
                let (xs, ws) = rule;
                let mut nodes = Vec::with_capacity(pieces * xs.len());
                for k in 0..pieces {
                    let mid = a + h * (k as f64 + 0.5);
                    for (&xi, &wi) in xs.iter().zip(ws) {
                        let x = mid + xi * half;
                        let (_, bu0, bu1) = sp.basis_u_at1(x);
                        nodes.push((bu0, bu1, wi * half));
                    }
                }
                out.push(FullUSpan { su, t0: a, t1: z, nodes });
            }
            out
        }
        _ => Vec::new(),
    };
    let q_at = |(row_buf, last_u): &Kept, u: f64, v: f64| -> [f64; M] {
        if let Surface::Spline(sp) = &s {
            let u0 = u_base;
            if u == u0 {
                return [0.0; M];
            }
            if !sp.closed_u && !full_u_spans.is_empty() {
                let dir = if u >= u0 { 1.0 } else { -1.0 };
                let (ulo, uhi) = if u >= u0 { (u0, u) } else { (u, u0) };
                let s0 = ploceus_geom::nurbs::find_span(sp.du, &sp.ku, sp.nu, ulo);
                let s1 = ploceus_geom::nurbs::find_span(sp.du, &sp.ku, sp.nu, uhi);
                let mut guard = row_buf.borrow_mut();
                let row = guard.as_mut().unwrap();
                row.fill(sp, v, s0 - sp.du, s1 + 1);
                let du = sp.du;
                let mut acc = [0.0; M];
                for sp_u in &full_u_spans {
                    if sp_u.t1 <= ulo {
                        continue;
                    }
                    if sp_u.t0 >= uhi {
                        break;
                    }
                    if sp_u.t0 >= ulo && sp_u.t1 <= uhi {
                        for &(ref bu0, ref bu1, uwt) in &sp_u.nodes {
                            let (p, su_v, sv_v) = row.derivs1_with_basis(du, sp_u.su, bu0, bu1);
                            let val = g(p, su_v.cross(sv_v), sign);
                            for k in 0..M {
                                acc[k] += val[k] * uwt;
                            }
                        }
                    } else {
                        let (a, z) = (sp_u.t0.max(ulo), sp_u.t1.min(uhi));
                        if z > a {
                            let su = sp_u.su;
                            let along_u = |x: f64| {
                                let (p, su_v, sv_v) = row.derivs1_in_span(sp, su, x);
                                g(p, su_v.cross(sv_v), sign)
                            };
                            let r = match poly_u {
                                Some(rule) => integrate5_rule(a, z, 1, rule, along_u),
                                None => {
                                    let n = (((z - a).abs() / FRAC_PI_2).ceil() as usize).clamp(1, 64);
                                    integrate5(a, z, n, along_u)
                                }
                            };
                            for k in 0..M {
                                acc[k] += r[k];
                            }
                        }
                    }
                }
                if dir < 0.0 {
                    for x in &mut acc {
                        *x = -*x;
                    }
                }
                return acc;
            }
            // One rule (two on spans over a right angle) per knot span.
            let mut ts = vec![u0];
            ts.extend(sp.breaks(true, u0, u));
            if u < u0 {
                ts[1..].reverse();
            }
            ts.push(u);
            let (col_lo, col_hi) = (0, sp.nu);
            let mut guard = row_buf.borrow_mut();
            let row = guard.as_mut().unwrap();
            row.fill(sp, v, col_lo, col_hi);
            let mut acc = [0.0; M];
            for w in ts.windows(2) {
                if w[0] == w[1] {
                    continue;
                }
                let n = (((w[1] - w[0]).abs() / FRAC_PI_2).ceil() as usize).clamp(1, 64);
                let along_u = |x: f64| {
                    let (p, su, sv) = row.derivs1(sp, x);
                    g(p, su.cross(sv), sign)
                };
                let r = match poly_u {
                    Some(rule) => integrate5_rule(w[0], w[1], 1, rule, along_u),
                    None => integrate5(w[0], w[1], n, along_u),
                };
                for k in 0..M {
                    acc[k] += r[k];
                }
            }
            return acc;
        }
        if let Some(ring) = &ring {
            if u == 0.0 {
                return [0.0; M];
            }
            // On a surface of revolution (u the angle round its axis) the point is linear in
            // cos u and sin u, the normal too and its length does not change with u: the
            // integrand is a trigonometric polynomial of degree 2 in u, found exactly from
            // five samples and integrated in closed form via 5 scalar weights `w[k]` of `u`.
            let w = match last_u.get() {
                Some((at, w)) if at == u => w,
                _ => {
                    let (s1, c1) = u.dsin_cos();
                    let (s2, c2) = (2.0 * s1 * c1, 2.0 * c1 * c1 - 1.0);
                    let (omc1, omc2) = (1.0 - c1, 1.0 - c2);
                    let f = fifths();
                    let base = 0.2 * u;
                    let mut w = [0.0; 5];
                    for k in 0..5 {
                        w[k] = base
                            + 0.4 * (f[0][k].1 * s1 + f[0][k].0 * omc1)
                            + 0.2 * (f[1][k].1 * s2 + f[1][k].0 * omc2);
                    }
                    last_u.set(Some((u, w)));
                    w
                }
            };
            let pts = ring.at(v);
            let mut acc = [0.0; M];
            for k in 0..5 {
                let (p, su, sv) = pts[k];
                let fk = g(p, su.cross(sv), sign);
                let wk = w[k];
                for i in 0..M {
                    acc[i] += fk[i] * wk;
                }
            }
            return acc;
        }
        // A plane: p(s) is linear in s while n = x × y and p · n are constant in s, so every
        // integrand g(p, n, sign) is at most degree 1 in s: midpoint rule is exact to round-off.
        if u == 0.0 {
            return [0.0; M];
        }
        let (n, row) = (frame.x.cross(frame.y), frame.y * v);
        let mut val = g(frame.origin + frame.x * (0.5 * u) + row, n, sign);
        for x in &mut val {
            *x *= u;
        }
        val
    };
    // What one edge of the boundary adds, term by term.
    let edge_terms = |c: crate::topo::CoedgeId| -> Vec<[f64; M]> {
        let kept = buffers();
        let q = |u: f64, v: f64| q_at(&kept, u, v);
        let pc = &b.coedges[c.ix()].pcurve;
        let (t0, t1) = b.coedge_range(c);
        let pieces = match pc {
            PCurve::Line { dir, .. } if dir.y == 0.0 => return Vec::new(), // dv = 0: no contribution
            PCurve::Line { .. } if flat => 1,
            _ => (((t1 - t0).abs() / FRAC_PI_4).ceil() as usize).clamp(1, 64),
        };
        // Iso-u line on a spline face: u is fixed along the whole edge, so precompute the
        // u-basis once and integrate v with `poly_v` where polynomial.
        if let (Surface::Spline(sp), &PCurve::Line { origin, dir }) = (&s, pc)
            && dir.x == 0.0
        {
            let mut parts = Vec::new();
            let uplan = build_u_plan(sp, u_base, origin.x);
            let (v0, v1) = (origin.y + dir.y * t0, origin.y + dir.y * t1);
            let mut vts = vec![v0];
            vts.extend(sp.breaks(false, v0, v1));
            if v1 < v0 {
                vts[1..].reverse();
            }
            vts.push(v1);
            let mut guard = kept.0.borrow_mut();
            let row = guard.as_mut().unwrap();
            let du = sp.du;
            for w in vts.windows(2) {
                let (a, z) = (w[0], w[1]);
                if a == z {
                    continue;
                }
                let (vpieces, rule) = match poly_v {
                    Some(r) => (1usize, r),
                    None => (1usize, gauss::rule20()),
                };
                let h = (z - a) / vpieces as f64;
                let half = h * 0.5;
                let (xs, ws) = rule;
                for k in 0..vpieces {
                    let mid = a + h * (k as f64 + 0.5);
                    for (&xi, &wi) in xs.iter().zip(ws) {
                        let v = mid + xi * half;
                        row.fill(sp, v, uplan.col_lo, uplan.col_hi);
                        let mut inner = [0.0; M];
                        for &(su, ref bu0, ref bu1, uwt) in &uplan.nodes {
                            let (p, su_v, sv_v) = row.derivs1_with_basis(du, su, bu0, bu1);
                            let val = g(p, su_v.cross(sv_v), sign);
                            for j in 0..M {
                                inner[j] += val[j] * uwt;
                            }
                        }
                        let vwt = wi * half;
                        parts.push(inner.map(|x| x * vwt));
                    }
                }
            }
            return parts;
        }
        // Points along an edge come in order: each projection onto a spline face starts
        // from the last one's (u, v).
        let last = std::cell::Cell::new(None::<ploceus_geom::Vec2>);
        let along = |t: f64| {
            let (uv, d) = match last.get() {
                Some(near) => pc.eval_deriv_near(t, near),
                None => pc.eval_deriv(t),
            };
            last.set(Some(uv));
            let dv = d.y;
            let mut v = q(uv.x, uv.y);
            for x in &mut v {
                *x *= dv;
            }
            v
        };
        let edge_curve = &b.edges[b.coedges[c.ix()].edge.ix()].curve;
        let r = if matches!(edge_curve, ploceus_geom::Curve::Spline(_)) || matches!(s, Surface::Spline(_)) {
            // A spline edge (or face) is smooth between its knots and no more: one Gauss
            // rule per span (a pcurve on a spline face may carry the face's knots too).
            let mut ts = vec![t0];
            let (lo, hi) = (t0.min(t1), t0.max(t1));
            let mut inner = edge_curve.breaks(lo, hi);
            // A marched curve has a knot every few tenths of a millimetre. It is only C1
            // across them (its second derivative jumps), so a Gauss rule spanning several
            // knots was 6e-5 mm^2 off round a torus: one shorter rule per span instead.
            let many = inner.len() > 48 && !matches!(pc, PCurve::Line { .. });
            if let Surface::Spline(sp) = &s {
                // Only where knots are few (exact rational faces, whose spans join with a
                // kink in the integrand): a fitted face's many knots join smoothly enough,
                // except where they are repeated to the degree (its speed jumps there).
                let few = |k: Vec<f64>, kn: &[f64], d: usize| {
                    if k.len() <= 64 { k } else { k.into_iter().filter(|x| kn.iter().filter(|y| *y == x).count() >= d).collect() }
                };
                let ku = few(sp.breaks(true, f64::NEG_INFINITY, f64::INFINITY), &sp.ku, sp.du);
                let kv = few(sp.breaks(false, f64::NEG_INFINITY, f64::INFINITY), &sp.kv, sp.dv);
                if let &PCurve::Line { origin, dir } = pc {
                    if dir.x != 0.0 {
                        for &x in &ku {
                            let t = (x - origin.x) / dir.x;
                            if t > lo && t < hi {
                                inner.push(t);
                            }
                        }
                    }
                    if dir.y != 0.0 {
                        for &x in &kv {
                            let t = (x - origin.y) / dir.y;
                            if t > lo && t < hi {
                                inner.push(t);
                            }
                        }
                    }
                } else {
                    // Where the pcurve crosses the face's knot lines, found on a sampling.
                    let n = 64;
                    let mut prev = pc.eval(lo);
                    for k in 1..=n {
                        let t = lo + (hi - lo) * k as f64 / n as f64;
                        let uv = pc.eval_near(t, prev);
                        for (ks, a, z) in [(&ku, prev.x, uv.x), (&kv, prev.y, uv.y)] {
                            for &x in ks.iter() {
                                if z == x && k < n {
                                    inner.push(t);
                                } else if (a - x) * (z - x) < 0.0 {
                                    let at = |m: f64| {
                                        let w = pc.eval_near(m, uv);
                                        (if std::ptr::eq(ks, &ku) { w.x } else { w.y }) - x
                                    };
                                    inner.push(crossing(t - (hi - lo) / n as f64, a - x, t, z - x, at));
                                }
                            }
                        }
                        prev = uv;
                    }
                }
                inner.sort_by(f64::total_cmp);
            }
            if t1 < t0 {
                inner.reverse();
            }
            ts.extend(inner);
            ts.push(t1);
            let mut acc = [0.0; M];
            let mut prev_uv: Option<Vec2> = None;
            for w in ts.windows(2) {
                // Long spans across a spline face (a circle over a NURBS sphere) turn a
                // long way in (u, v): more rules there. Scale by domain extent so large
                // arc-length-parameterized splines (e.g. 100 mm lofts) don't saturate `16`.
                let n = if matches!(pc, PCurve::Line { dir, .. } if dir.x == 0.0) {
                    // Straight across v at one u (a blend's cross-section): smooth in each
                    // knot span (the edge's breaks are the surface's v knots).
                    1
                } else if let Surface::Spline(sp) = &s {
                    let a = match prev_uv {
                        Some(p) => p,
                        None => pc.eval(w[0]),
                    };
                    let z = pc.eval_near(w[1], a);
                    prev_uv = Some(z);
                    let ((ua, ub), (va, vb)) = (sp.domain_u(), sp.domain_v());
                    let du_step = 0.4f64.max((ub - ua) / 16.0);
                    let dv_step = 0.4f64.max((vb - va) / 16.0);
                    (((a.x - z.x) / du_step).dhypot((a.y - z.y) / dv_step).ceil() as usize).clamp(1, 16)
                } else {
                    1
                };
                let r = if many && n == 1 { integrate5_rule(w[0], w[1], 1, gauss::rule8(), &along) } else { integrate5(w[0], w[1], n, &along) };
                for k in 0..M {
                    acc[k] += r[k];
                }
            }
            acc
        } else if let PCurve::OnSurface { .. } = pc {
            // Section curves can turn at their ends, where dv/dt grows like 1/sqrt(t - t0):
            // substitute t = end + (mid - end) w^2 on each half to integrate them smoothly.
            // An end a hair short of the turn (a vertex found on another curve, 3e-7 rad
            // before it) has the same steep rise just past it: the substitution is then
            // centred on the turn itself, w running from where the edge ends.
            let tm = (t0 + t1) / 2.0;
            let mut acc = [0.0; M];
            for (e, m, sign) in [(t0, tm, 1.0), (t1, tm, -1.0)] {
                let turn = match edge_curve {
                    ploceus_geom::Curve::Section(sec) => turn_beyond(sec, e, m),
                    _ => None,
                };
                let centre = turn.unwrap_or(e);
                // Ends within tolerance of the turn are taken at the turn itself: the two
                // branches meeting there then start from one point, closing the loop (an
                // end 1e-15 rad short of it starts each branch 1e-7 mm apart).
                // So are ends a round-off in t from it, wherever round-off in the root put
                // their point (it moves as the square root of t there: 1e-15 rad is 2e-6
                // mm); the branches' other ends taken at the turn then meet them exactly.
                let at_turn = turn.is_some_and(|tt| (tt - e).abs() <= 1e-12 * (1.0 + e.abs()) || edge_curve.eval(tt).distance(edge_curve.eval(e)) <= 1e-6);
                let w0 = if turn.is_some() && !at_turn { ((e - centre) / (m - centre)).clamp(0.0, 1.0).sqrt() } else { 0.0 };
                let (e, m) = (centre, m);
                let t_of = |w: f64| e + (m - e) * w * w;
                // dv/dw by differentiating the interpolating polynomial through the rule's
                // own nodes: v(w) is smooth after the substitution, while the curve's
                // derivative is ill-conditioned next to a turn (and where two branches
                // cross), and a difference quotient there picks up the root solves'
                // round-off.
                let half = integrate_spectral(w0, 1.0, pieces.max(8), &mut |w| pc.eval(t_of(w)), &q);
                for k in 0..M {
                    acc[k] += sign * half[k];
                }
            }
            acc
        } else {
            match (&s, pc) {
                // Plane + Line: q(u(t), v(t)) * v'(t) is degree <= 2 in t -> 2-pt Gauss exact.
                (Surface::Plane { .. }, PCurve::Line { .. }) => integrate5_rule(t0, t1, 1, gauss::rule2(), along),
                // Cylinder + iso-u Line: q(u, v(t)) is degree <= 2 in v -> 2-pt Gauss exact.
                (Surface::Cylinder { .. }, PCurve::Line { dir, .. }) if dir.x == 0.0 => {
                    integrate5_rule(t0, t1, 1, gauss::rule2(), along)
                }
                // Cone + iso-u Line: r(v) is linear so p*(p·n) is degree <= 4 in v -> 4-pt Gauss exact.
                (Surface::Cone { .. }, PCurve::Line { dir, .. }) if dir.x == 0.0 => {
                    integrate5_rule(t0, t1, 1, gauss::rule4(), along)
                }
                // Plane + Circle: trig polynomial of degree <= 3 on each <= pi/4 piece -> 8-pt Gauss exact.
                (Surface::Plane { .. }, PCurve::Circle { .. }) => integrate5_rule(t0, t1, pieces, gauss::rule8(), along),
                // Sphere/Torus + iso-u Line: degree <= 4 trig polynomial on each <= pi/4 piece -> 8-pt Gauss exact.
                (Surface::Sphere { .. } | Surface::Torus { .. }, PCurve::Line { dir, .. }) if dir.x == 0.0 => {
                    integrate5_rule(t0, t1, pieces, gauss::rule8(), along)
                }
                _ => integrate5(t0, t1, pieces, along),
            }
        };
        vec![r]
    };
    // An edge along a spline face, or one that is itself fitted, takes long to follow, and most
    // features leave most of a face's edges as they were: those are remembered one by one.
    let spline = matches!(s, Surface::Spline(_));
    let slow = |c: crate::topo::CoedgeId| {
        let ce = &b.coedges[c.ix()];
        !matches!(ce.pcurve, PCurve::Line { dir, .. } if dir.y == 0.0)
            && (spline || matches!(ce.pcurve, PCurve::OnSurface { .. }) || matches!(b.edges[ce.edge.ix()].curve, ploceus_geom::Curve::Spline(_)))
    };
    let of_face = std::sync::LazyLock::new(|| {
        crate::memo::key_of(|h| {
            s.fingerprint(h);
            face.sense.fingerprint(h);
            u_base.fingerprint(h);
            h.write_usize(M);
            h.write_u8(vol_only as u8);
        })
    });
    let terms = |c: crate::topo::CoedgeId| -> std::sync::Arc<Vec<f64>> {
        let make = || std::sync::Arc::new(edge_terms(c).into_flattened());
        let key = crate::memo::key_of(|h| {
            h.write_u64(of_face.0);
            h.write_u64(of_face.1);
            let ce = &b.coedges[c.ix()];
            let (t0, t1) = b.coedge_range(c);
            t0.fingerprint(h);
            t1.fingerprint(h);
            ce.pcurve.fingerprint(h);
            b.edges[ce.edge.ix()].curve.fingerprint(h);
        });
        EDGE_TERMS.get_at(key, make)
    };
    let edges: Vec<crate::topo::CoedgeId> = face.loops.iter().flat_map(|l| &b.loops[l.ix()].coedges).copied().filter(|&c| slow(c)).collect();
    let mut followed = if spline { crate::par::map(&edges, |&c| terms(c)) } else { edges.iter().map(|&c| terms(c)).collect() }.into_iter();
    let kept = buffers();
    let q = |u: f64, v: f64| q_at(&kept, u, v);
    let mut acc = [0.0; M];
    for &l in &face.loops {
        // Green's theorem wants a closed loop. A fitted (marched) curve may end within
        // tolerance of its vertex rather than on it, where it runs into a tangency; the gap
        // to the next edge's start, weighted by Q (which grows with the face's width), would
        // show in the integral. Close each such gap with a straight piece in (u, v). Section
        // curves are left alone: their ends are integrated by substitution along the exact
        // intersection, which already closes (the result does not move with Q's base).
        let cs = &b.loops[l.ix()].coedges;
        let fitted = |c: crate::topo::CoedgeId| matches!(b.edges[b.coedges[c.ix()].edge.ix()].curve, ploceus_geom::Curve::Spline(_));
        for k in 0..cs.len() {
            let (c0, c1) = (cs[k], cs[(k + 1) % cs.len()]);
            if !fitted(c0) && !fitted(c1) {
                continue;
            }
            let a = b.coedges[c0.ix()].pcurve.eval(b.coedge_range(c0).1);
            let z = b.coedges[c1.ix()].pcurve.eval(b.coedge_range(c1).0);
            let gap = z - a;
            let (su, sv) = s.metric_scale();
            let mm = (gap.x * su).dhypot(gap.y * sv);
            if gap.y != 0.0 && mm > 0.0 && mm < 1e-3 {
                let r = integrate5(0.0, 1.0, 1, |w| {
                    let uv = a + gap * w;
                    let mut v = q(uv.x, uv.y);
                    for x in &mut v {
                        *x *= gap.y;
                    }
                    v
                });
                for i in 0..M {
                    acc[i] += r[i];
                }
            }
        }
        for &c in &b.loops[l.ix()].coedges {
            let add = if slow(c) { followed.next().expect("each slow edge was followed") } else { std::sync::Arc::new(edge_terms(c).into_flattened()) };
            for r in add.chunks_exact(M) {
                for k in 0..M {
                    acc[k] += r[k];
                }
            }
        }
    }
    acc
}

/// What an edge adds to its face's integrals (`integrate_face`), by the face's surface and all
/// of the edge.
static EDGE_TERMS: FaceMemo<std::sync::Arc<Vec<f64>>> = FaceMemo::new(100_000);

/// A surface of revolution at five even angles round its axis: the directions there, worked
/// out once per face (they are asked for at every height an integral visits).
struct Ring<'a> {
    s: &'a Surface,
    /// Unit vectors out from the axis and round it, at each angle.
    round: [(Vec3, Vec3); 5],
}

impl Ring<'_> {
    fn new(s: &Surface) -> Option<Ring<'_>> {
        let (Surface::Cylinder { frame, .. } | Surface::Cone { frame, .. } | Surface::Sphere { frame, .. } | Surface::Torus { frame, .. }) = s else { return None };
        let round = fifths()[0].map(|(s, c)| (frame.x * c + frame.y * s, frame.x * -s + frame.y * c));
        Some(Ring { s, round })
    }

    /// `Surface::eval_derivs` at each of the angles and `v`, to the bit.
    fn at(&self, v: f64) -> [(Vec3, Vec3, Vec3); 5] {
        match *self.s {
            Surface::Cylinder { frame, radius } => self.round.map(|(out, on)| (frame.origin + out * radius + frame.z * v, on * radius, frame.z)),
            Surface::Cone { frame, radius, half_angle } => {
                let t = half_angle.dtan();
                let r = radius + v * t;
                self.round.map(|(out, on)| (frame.origin + out * r + frame.z * v, on * r, out * t + frame.z))
            }
            Surface::Sphere { frame, radius } => {
                let (sin, cos) = v.dsin_cos();
                self.round.map(|(out, on)| (frame.origin + (out * cos + frame.z * sin) * radius, on * (radius * cos), (out * -sin + frame.z * cos) * radius))
            }
            Surface::Torus { frame, major, minor } => {
                let (sin, cos) = v.dsin_cos();
                let r = major + minor * cos;
                self.round.map(|(out, on)| (frame.origin + out * r + frame.z * (minor * sin), on * r, out * (-minor * sin) + frame.z * (minor * cos)))
            }
            Surface::Plane { .. } | Surface::Spline(_) => unreachable!("not a surface of revolution"),
        }
    }
}

/// (sin, cos) of one and two times the five angles k 2pi/5.
fn fifths() -> &'static [[(f64, f64); 5]; 2] {
    static F: std::sync::OnceLock<[[(f64, f64); 5]; 2]> = std::sync::OnceLock::new();
    F.get_or_init(|| {
        [1.0, 2.0].map(|mf: f64| {
            std::array::from_fn(|k| {
                let a = mf * TAU * k as f64 / 5.0;
                (a.dsin(), a.dcos())
            })
        })
    })
}

/// Where `f` (continuous, f(l) = fl and f(h) = fh of opposite signs) crosses zero in [l, h],
/// to 1e-13 of the bracket: false position with the Illinois correction, falling back to
/// halving when a step gains too little. A dozen or so evaluations where halving takes fifty.
/// (Pieces of a Gauss rule split there: a split off by 1e-13 of a span costs nothing.)
fn crossing(mut l: f64, mut fl: f64, mut h: f64, mut fh: f64, f: impl Fn(f64) -> f64) -> f64 {
    // Which end the last step moved (-1: l, 1: h), and the last estimate.
    let mut last = 0i8;
    let mut prev = f64::NAN;
    let tol = 1e-13 * (h - l).abs() + 4.0 * f64::EPSILON * l.abs().max(h.abs());
    for _ in 0..80 {
        if (h - l).abs() <= tol {
            break;
        }
        let (lo, hi) = (l.min(h), l.max(h));
        let mut m = if fh != fl { (l * fh - h * fl) / (fh - fl) } else { 0.5 * (l + h) };
        if !(m > lo && m < hi) {
            m = 0.5 * (l + h);
        }
        // Successive estimates agree: the steps have converged (superlinearly, so the
        // root is closer still).
        if (m - prev).abs() <= tol {
            return m;
        }
        prev = m;
        let fm = f(m);
        if fm == 0.0 {
            return m;
        }
        if (fm < 0.0) == (fl < 0.0) {
            l = m;
            fl = fm;
            if last == -1 {
                fh *= 0.5;
            }
            last = -1;
        } else {
            h = m;
            fh = fm;
            if last == 1 {
                fl *= 0.5;
            }
            last = 1;
        }
    }
    0.5 * (l + h)
}

/// The integral of Q(u, v) dv along w in [a, b] for a pcurve given by `uv(w)`, smooth in w:
/// the 20-point rule on `pieces` equal parts, with dv/dw at each node from the derivative of
/// the degree-19 polynomial through the 20 nodes (exact for polynomials, and not swayed by
/// round-off in the points the way a difference quotient is). A part where that polynomial
/// misses the curve's own ends does not follow it (a crossing that runs nearly straight up for
/// a hundredth of its length: a face came out 3% large): it is halved until it does.
fn integrate_spectral<const M: usize>(a: f64, b: f64, pieces: usize, uv: &mut dyn FnMut(f64) -> Vec2, q: &dyn Fn(f64, f64) -> [f64; M]) -> [f64; M] {
    let h = (b - a) / pieces as f64;
    let mut sum = [0.0; M];
    let mut start = uv(a).y;
    for k in 0..pieces {
        let end = uv(if k + 1 == pieces { b } else { a + h * (k + 1) as f64 }).y;
        let (part, _) = spectral_part(a + h * (k as f64 + 0.5), h, (start, end), HALVINGS, uv, q);
        for c in 0..M {
            sum[c] += part[c];
        }
        start = end;
    }
    sum
}

/// How often a part of `integrate_spectral` is halved at most.
const HALVINGS: u32 = 10;

/// One part of `integrate_spectral`: `h` wide about `mid`, v at its ends in `ends`, halved
/// at most `halvings` times. Also by how much what it is taken for misses those ends.
fn spectral_part<const M: usize>(mid: f64, h: f64, ends: (f64, f64), halvings: u32, uv: &mut dyn FnMut(f64) -> Vec2, q: &dyn Fn(f64, f64) -> [f64; M]) -> ([f64; M], f64) {
    let (x, wts) = gauss::rule20();
    let d = spectral_matrix();
    const N: usize = 20;
    let pts: [Vec2; N] = std::array::from_fn(|i| uv(mid + x[i] * h / 2.0));
    // dv/dx on [-1, 1]; dx/dw = 2 / h and dw = h / 2 dx cancel.
    let dvs: [f64; N] = std::array::from_fn(|i| (0..N).map(|j| d[i * N + j] * pts[j].y).sum());
    let mut sum = [0.0; M];
    for i in 0..N {
        let v = q(pts[i].x, pts[i].y);
        for c in 0..M {
            sum[c] += wts[i] * v[c] * dvs[i];
        }
    }
    let rise: f64 = dvs.iter().zip(wts).map(|(dv, w)| dv * w).sum();
    let miss = (rise - (ends.1 - ends.0)).abs();
    if halvings == 0 || !(miss > 1e-6 * (1.0 + (ends.1 - ends.0).abs())) {
        return (sum, miss);
    }
    let vm = uv(mid).y;
    let (one, m1) = spectral_part(mid - h / 4.0, h / 2.0, (ends.0, vm), halvings - 1, uv, q);
    let (two, m2) = spectral_part(mid + h / 4.0, h / 2.0, (vm, ends.1), halvings - 1, uv, q);
    // Where a curve turns, its end is up to 1e-5 off by round-off, and smaller parts beside it
    // only follow that: their miss falls 26 times at most, over the whole part. Where the
    // polynomial did not follow the curve it falls more than 1000 times.
    let helps = if halvings == HALVINGS { 0.01 } else { 0.5 };
    if m1 + m2 < helps * miss { (std::array::from_fn(|c| one[c] + two[c]), m1 + m2) } else { (sum, miss) }
}

/// The differentiation matrix of the 20-point Gauss nodes: row i gives the derivative at
/// node i of the polynomial through values at all nodes (barycentric form).
fn spectral_matrix() -> &'static [f64] {
    static M: std::sync::OnceLock<Vec<f64>> = std::sync::OnceLock::new();
    M.get_or_init(|| {
        let x = &gauss::rule20().0;
        let n = x.len();
        let lam: Vec<f64> = (0..n).map(|j| 1.0 / (0..n).filter(|&k| k != j).map(|k| x[j] - x[k]).product::<f64>()).collect();
        let mut d = vec![0.0; n * n];
        for i in 0..n {
            let mut diag = 0.0;
            for j in 0..n {
                if i != j {
                    d[i * n + j] = lam[j] / lam[i] / (x[i] - x[j]);
                    diag -= d[i * n + j];
                }
            }
            d[i * n + i] = diag;
        }
        d
    })
}

/// Where section `sec` turns (its discriminant reaches zero) just past the end `e` of an
/// edge running from `e` towards `m`: within the edge's own length beyond `e`, when the
/// discriminant at `e` is already small next to its value at `m`. None when the end is on
/// the turn itself or far from any.
fn turn_beyond(sec: &ploceus_geom::Section, e: f64, m: f64) -> Option<f64> {
    if sec.branch == 0 {
        return None;
    }
    let (de, dm) = (sec.disc(e), sec.disc(m));
    if !(dm > 0.0) || de > 1e-3 * dm {
        return None;
    }
    let bisect = |mut lo: f64, mut hi: f64| {
        // disc(lo) >= 0 > disc(hi)
        for _ in 0..60 {
            let mid = 0.5 * (lo + hi);
            if sec.disc(mid) >= 0.0 { lo = mid } else { hi = mid }
        }
        lo
    };
    if de < 0.0 {
        // Rounded past the turn: the turn is a hair inside the edge.
        let mut outside = e;
        for k in [1e-9, 1e-7, 1e-5, 1e-3, 1e-1, 0.5] {
            let x = e + (m - e) * k;
            if sec.disc(x) >= 0.0 {
                return Some(bisect(x, outside));
            }
            outside = x;
        }
        return None;
    }
    if de == 0.0 {
        return None;
    }
    let dir = e - m;
    let mut inside = e;
    for k in [1e-9, 1e-7, 1e-5, 1e-3, 1e-1, 1.0] {
        let x = e + dir * k;
        if sec.disc(x) < 0.0 {
            return Some(bisect(inside, x));
        }
        inside = x;
    }
    None
}

/// 20-point Gauss–Legendre on `pieces` equal sub-intervals, for `M` integrands at once.
fn integrate5<const M: usize>(a: f64, b: f64, pieces: usize, f: impl FnMut(f64) -> [f64; M]) -> [f64; M] {
    integrate5_rule(a, b, pieces, gauss::rule20(), f)
}

/// As `integrate5`, with the given rule.
fn integrate5_rule<const M: usize>(a: f64, b: f64, pieces: usize, rule: &(Vec<f64>, Vec<f64>), mut f: impl FnMut(f64) -> [f64; M]) -> [f64; M] {
    let (x, w) = rule;
    let h = (b - a) / pieces as f64;
    let mut sum = [0.0; M];
    for k in 0..pieces {
        let mid = a + h * (k as f64 + 0.5);
        for (xi, wi) in x.iter().zip(w) {
            let v = f(mid + xi * h / 2.0);
            for j in 0..M {
                sum[j] += wi * v[j];
            }
        }
    }
    for s in &mut sum {
        *s *= h / 2.0;
    }
    sum
}

/// What a body is made of, independent of how it is placed: its separate solids, the sealed
/// hollows inside them, and the holes through it (its genus: a mug's handle is one, a plate
/// with four holes through it has four).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Topology {
    pub solids: usize,
    pub voids: usize,
    pub through_holes: i64,
}

/// Green's theorem along `v` (`∬ f du dv = -∮ (∫_{va}^v f(u, t) dt) du`) for spline faces with
/// fewer `v`-spans than `u`-spans (rollball fillets, extruded spline walls, lofts — both
/// rational and non-rational): each `(u, v)` collapses the `u` rows once into `UColBuf` and
/// integrates across the few `v`-spans using precomputed `FullVSpan` nodes.
fn integrate_spline_along_v<const M: usize>(
    b: &Body,
    face: &crate::topo::Face,
    sp: &ploceus_geom::SplineSurface,
    (su_scale, sv_scale): (f64, f64),
    sign: f64,
    vol_only: bool,
    g: &(impl Fn(Vec3, Vec3, f64) -> [f64; M] + Sync),
) -> [f64; M] {
    let (va, vb) = sp.domain_v();
    let dv_span = vb - va;
    if dv_span.abs() < 1e-30 {
        return [0.0; M];
    }
    let (poly_u, poly_v) = span_rules(sp, vol_only);
    struct FullVSpan {
        sv: usize,
        t0: f64,
        t1: f64,
        nodes: Vec<([f64; ploceus_geom::nurbs::MAX_DEG + 1], [f64; ploceus_geom::nurbs::MAX_DEG + 1], f64)>,
    }
    let mut full_v_spans: Vec<FullVSpan> = Vec::with_capacity(sp.nv - sp.dv);
    for sv in sp.dv..sp.nv {
        let (a, z) = (sp.kv[sv], sp.kv[sv + 1]);
        if z <= a {
            continue;
        }
        let (pieces, rule) = match poly_v {
            Some(r) => (1usize, r),
            None => ((((z - a).abs() / FRAC_PI_2).ceil() as usize).clamp(1, 64), gauss::rule20()),
        };
        let h = (z - a) / pieces as f64;
        let half = h * 0.5;
        let (xs, ws) = rule;
        let mut nodes = Vec::with_capacity(pieces * xs.len());
        for k in 0..pieces {
            let mid = a + h * (k as f64 + 0.5);
            for (&xi, &wi) in xs.iter().zip(ws) {
                let x = mid + xi * half;
                let (_, bv0, bv1) = sp.basis_v_at1(x);
                nodes.push((bv0, bv1, wi * half));
            }
        }
        full_v_spans.push(FullVSpan { sv, t0: a, t1: z, nodes });
    }
    let dv = sp.dv;
    let v0 = va;
    // The integral along `v` from `v0` at one `u`: it follows from `(u, v)` alone (`col` is
    // only room to work in).
    let qv = |col: &mut ploceus_geom::strip::UColBuf, u: f64, v: f64| -> [f64; M] {
        if v == v0 {
            return [0.0; M];
        }
        let dir = if v >= v0 { 1.0 } else { -1.0 };
        let (vlo, vhi) = if v >= v0 { (v0, v) } else { (v, v0) };
        let s0 = ploceus_geom::nurbs::find_span(dv, &sp.kv, sp.nv, vlo);
        let s1 = ploceus_geom::nurbs::find_span(dv, &sp.kv, sp.nv, vhi);
        col.fill(sp, u, s0 - dv, s1 + 1);
        let mut acc = [0.0; M];
        for sp_v in &full_v_spans {
            if sp_v.t1 <= vlo {
                continue;
            }
            if sp_v.t0 >= vhi {
                break;
            }
            if sp_v.t0 >= vlo && sp_v.t1 <= vhi {
                for &(ref bv0, ref bv1, vwt) in &sp_v.nodes {
                    let (p, su_v, sv_v) = col.derivs1_with_basis(dv, sp_v.sv, bv0, bv1);
                    let val = g(p, su_v.cross(sv_v), sign);
                    for k in 0..M {
                        acc[k] += val[k] * vwt;
                    }
                }
            } else {
                let (a, z) = (sp_v.t0.max(vlo), sp_v.t1.min(vhi));
                if z > a {
                    let sv = sp_v.sv;
                    let along_v = |x: f64| {
                        let (p, su_v, sv_v) = col.derivs1_in_span(sp, sv, x);
                        g(p, su_v.cross(sv_v), sign)
                    };
                    let r = match poly_v {
                        Some(rule) => integrate5_rule(a, z, 1, rule, along_v),
                        None => {
                            let n = (((z - a).abs() / FRAC_PI_2).ceil() as usize).clamp(1, 64);
                            integrate5(a, z, n, along_v)
                        }
                    };
                    for k in 0..M {
                        acc[k] += r[k];
                    }
                }
            }
        }
        if dir < 0.0 {
            for x in &mut acc {
                *x = -*x;
            }
        }
        acc
    };
    let few = |k: Vec<f64>, kn: &[f64], d: usize| {
        if k.len() <= 64 {
            k
        } else {
            k.into_iter().filter(|x| kn.iter().filter(|y| *y == x).count() >= d).collect()
        }
    };
    let ku_all = few(sp.breaks(true, f64::NEG_INFINITY, f64::INFINITY), &sp.ku, sp.du);
    let kv_all = few(sp.breaks(false, f64::NEG_INFINITY, f64::INFINITY), &sp.kv, sp.dv);
    // The walk round the loops only notes where the integral along `v` is asked and what it
    // is multiplied by there, stretch by stretch as `integrate5_rule` would ask. Those
    // integrals are most of the work and each stands alone, so they are then worked out
    // together, and the sums are made in the order of the walk: the same sums as asking one
    // after another makes.
    struct Stretch {
        from: usize,
        pieces: usize,
        rule: Rule,
        h: f64,
    }
    let mut stretches: Vec<Stretch> = Vec::new();
    let mut nodes: Vec<(f64, f64, f64)> = Vec::new();
    let mut note = |a: f64, b: f64, pieces: usize, rule: Rule, f: &mut dyn FnMut(f64) -> (f64, f64, f64)| {
        let h = (b - a) / pieces as f64;
        stretches.push(Stretch { from: nodes.len(), pieces, rule, h });
        for k in 0..pieces {
            let mid = a + h * (k as f64 + 0.5);
            for xi in &rule.0 {
                nodes.push(f(mid + xi * h / 2.0));
            }
        }
    };
    for &l in &face.loops {
        let cs = &b.loops[l.ix()].coedges;
        let fitted = |c: crate::topo::CoedgeId| matches!(b.edges[b.coedges[c.ix()].edge.ix()].curve, ploceus_geom::Curve::Spline(_));
        for k in 0..cs.len() {
            let (c0, c1) = (cs[k], cs[(k + 1) % cs.len()]);
            if !fitted(c0) && !fitted(c1) {
                continue;
            }
            let a = b.coedges[c0.ix()].pcurve.eval(b.coedge_range(c0).1);
            let z = b.coedges[c1.ix()].pcurve.eval(b.coedge_range(c1).0);
            let gap = z - a;
            let mm = (gap.x * su_scale).dhypot(gap.y * sv_scale);
            if gap.x != 0.0 && mm > 0.0 && mm < 1e-3 {
                note(0.0, 1.0, 1, gauss::rule20(), &mut |w| {
                    let uv = a + gap * w;
                    (uv.x, uv.y, -gap.x)
                });
            }
        }
        for &c in cs {
            let pc = &b.coedges[c.ix()].pcurve;
            let (t0, t1) = b.coedge_range(c);
            if let &PCurve::Line { origin, dir } = pc {
                if dir.x == 0.0 {
                    continue;
                }
                if dir.y == 0.0 && origin.y == v0 {
                    continue;
                }
                let (u0, u1) = (origin.x + dir.x * t0, origin.x + dir.x * t1);
                let mut uts = vec![u0];
                uts.extend(sp.breaks(true, u0, u1));
                if dir.y != 0.0 {
                    let (lo_u, hi_u) = (u0.min(u1), u0.max(u1));
                    for &vy in &kv_all {
                        let u = origin.x + dir.x * ((vy - origin.y) / dir.y);
                        if u > lo_u && u < hi_u {
                            uts.push(u);
                        }
                    }
                    uts[1..].sort_by(f64::total_cmp);
                }
                if u1 < u0 {
                    uts[1..].reverse();
                }
                uts.push(u1);
                let v_at_u = |u: f64| origin.y + dir.y * ((u - origin.x) / dir.x);
                for w in uts.windows(2) {
                    if w[0] == w[1] {
                        continue;
                    }
                    let (a, z) = (w[0], w[1]);
                    match poly_u {
                        Some(rule) if dir.y == 0.0 => note(a, z, 1, rule, &mut |u| (u, origin.y, -1.0)),
                        _ => {
                            let n = (((z - a).abs() / FRAC_PI_2).ceil() as usize).clamp(1, 64);
                            note(a, z, n, gauss::rule20(), &mut |u| (u, v_at_u(u), -1.0))
                        }
                    }
                }
                continue;
            }
            let last = std::cell::Cell::new(None::<ploceus_geom::Vec2>);
            let mut along = |t: f64| {
                let (uv, d) = match last.get() {
                    Some(near) => pc.eval_deriv_near(t, near),
                    None => pc.eval_deriv(t),
                };
                last.set(Some(uv));
                (uv.x, uv.y, -d.x)
            };
            let edge_curve = &b.edges[b.coedges[c.ix()].edge.ix()].curve;
            let (lo, hi) = (t0.min(t1), t0.max(t1));
            let mut inner = edge_curve.breaks(lo, hi);
            let many = inner.len() > 48;
            if !ku_all.is_empty() || !kv_all.is_empty() {
                let n = 64;
                let mut prev = pc.eval(lo);
                for k in 1..=n {
                    let t = lo + (hi - lo) * k as f64 / n as f64;
                    let uv = pc.eval_near(t, prev);
                    for (ks, a, z) in [(&ku_all, prev.x, uv.x), (&kv_all, prev.y, uv.y)] {
                        for &x in ks.iter() {
                            if z == x && k < n {
                                inner.push(t);
                            } else if (a - x) * (z - x) < 0.0 {
                                let at = |m: f64| {
                                    let w = pc.eval_near(m, uv);
                                    (if std::ptr::eq(ks, &ku_all) { w.x } else { w.y }) - x
                                };
                                inner.push(crossing(t - (hi - lo) / n as f64, a - x, t, z - x, at));
                            }
                        }
                    }
                    prev = uv;
                }
                inner.sort_by(f64::total_cmp);
            }
            if t1 < t0 {
                inner.reverse();
            }
            let mut ts = Vec::with_capacity(inner.len() + 2);
            ts.push(t0);
            ts.extend(inner);
            ts.push(t1);
            let ((ua, ub), _) = (sp.domain_u(), sp.domain_v());
            let du_step = 0.4f64.max((ub - ua) / 16.0);
            let dv_step = 0.4f64.max(dv_span.abs() / 16.0);
            let mut prev_uv: Option<Vec2> = None;
            for w in ts.windows(2) {
                if w[0] == w[1] {
                    continue;
                }
                let a = match prev_uv {
                    Some(p) => p,
                    None => pc.eval(w[0]),
                };
                let z = pc.eval_near(w[1], a);
                prev_uv = Some(z);
                let n = (((a.x - z.x) / du_step).dhypot((a.y - z.y) / dv_step).ceil() as usize).clamp(1, 16);
                if many && n == 1 {
                    note(w[0], w[1], 1, gauss::rule8(), &mut along)
                } else {
                    note(w[0], w[1], n, gauss::rule20(), &mut along)
                }
            }
        }
    }
    let at = |some: &[(f64, f64, f64)]| -> Vec<[f64; M]> {
        let mut col = ploceus_geom::strip::UColBuf::new(sp);
        some.iter().map(|&(u, v, _)| qv(&mut col, u, v)).collect()
    };
    let vals: Vec<[f64; M]> = if nodes.len() < 256 {
        at(&nodes)
    } else {
        let shares: Vec<&[(f64, f64, f64)]> = nodes.chunks(64).collect();
        crate::par::map(&shares, |some| at(some)).into_iter().flatten().collect()
    };
    let mut acc = [0.0; M];
    for s in &stretches {
        let mut sum = [0.0; M];
        let mut i = s.from;
        for _ in 0..s.pieces {
            for wi in &s.rule.1 {
                let (q, by) = (&vals[i], nodes[i].2);
                for j in 0..M {
                    sum[j] += wi * (q[j] * by);
                }
                i += 1;
            }
        }
        for j in 0..M {
            acc[j] += sum[j] * (s.h / 2.0);
        }
    }
    acc
}

/// Each shell's enclosed volume: positive for a solid's outside, negative for a void.
pub fn shell_volumes(b: &Body) -> Vec<f64> {
    let mut vol = vec![0.0; b.shells.len()];
    let c = reference_point(b);
    for (f, r) in FACE_VOLUMES
        .get_all(b, |f| {
            if let Some(full) = FACE_INTEGRALS.peek_face(b, f) {
                [full[0], full[5], full[6], full[7]]
            } else {
                integrate_face_volume(b, f)
            }
        })
        .into_iter()
        .enumerate()
    {
        let s = b.faces[f].shell.ix();
        vol[s] += r[0] - c.dot(Vec3 { x: r[1], y: r[2], z: r[3] }) / 3.0;
    }
    vol
}

/// The box round each sealed hollow in a body, in the order of its shells.
pub fn hollows(b: &Body) -> Vec<(Vec3, Vec3)> {
    let boxes = b.all_face_bounds();
    let vol = shell_volumes(b);
    b.shells
        .iter()
        .zip(&vol)
        .filter(|(_, v)| **v <= 0.0)
        .filter_map(|(s, _)| s.faces.iter().filter_map(|f| boxes[f.ix()]).reduce(|a, c| (v3(a.0.x.min(c.0.x), a.0.y.min(c.0.y), a.0.z.min(c.0.z)), v3(a.1.x.max(c.1.x), a.1.y.max(c.1.y), a.1.z.max(c.1.z)))))
        .collect()
}

pub fn topology(b: &Body) -> Topology {
    topology_of(b, &shell_volumes(b))
}

fn topology_of(b: &Body, vol: &[f64]) -> Topology {
    let solids = vol.iter().filter(|v| **v > 0.0).count();
    let voids = vol.len() - solids;
    // Euler-Poincare over all shells: V - E + sum over faces of chi(face) = 2 (shells - genus),
    // a face with L loops being a disc with L - 1 holes (chi = 2 - L); a whole torus face with
    // no loop has chi 0, a whole sphere 2.
    let mut chi: i64 = b.vertices.len() as i64 - b.edges.len() as i64;
    for f in &b.faces {
        let l = f.loops.len() as i64;
        chi += match (l, &b.surfaces[f.surface.ix()]) {
            (0, ploceus_geom::Surface::Torus { .. }) => 0,
            _ => 2 - l,
        };
    }
    let through_holes = (2 * b.shells.len() as i64 - chi) / 2;
    Topology { solids, voids, through_holes }
}

#[cfg(test)]
mod tests {
    use ploceus_geom::math::Math;
    use super::crossing;

    #[test]
    fn crossing_finds_roots_in_few_steps() {
        let calls = std::cell::Cell::new(0);
        for (f, root) in [
            (Box::new(|x: f64| x * x * x - 2.0) as Box<dyn Fn(f64) -> f64>, 2f64.dcbrt()),
            (Box::new(|x: f64| (x - 0.3).dtanh() * 5.0), 0.3),
            (Box::new(|x: f64| x.dexp() - 1.5), 1.5f64.dln()),
        ] {
            calls.set(0);
            let g = |x: f64| {
                calls.set(calls.get() + 1);
                f(x)
            };
            let r = crossing(0.0, f(0.0), 2.0, f(2.0), g);
            assert!((r - root).abs() < 2e-13, "{r} vs {root}");
            assert!(calls.get() <= 16, "{} evaluations", calls.get());
            // Either way round.
            let r2 = crossing(2.0, f(2.0), 0.0, f(0.0), &f);
            assert!((r2 - root).abs() < 2e-13);
        }
    }
}
