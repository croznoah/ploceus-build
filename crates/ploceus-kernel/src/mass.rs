//! Exact mass properties.
//!
//! Volume and first moments come from the divergence theorem,
//!   V = (1/3) surface integral of p . n dA,   integral of p dV = (1/4) surface integral of p (p . n) dA,
//! and each face integral is turned into a boundary integral in the face's own (u, v) space
//! by Green's theorem: double integral of f du dv = closed integral of Q dv, with Q = integral of f du.
//! Integrands on analytic surfaces are smooth, so Gauss–Legendre quadrature is exact to round-off.
//! Nothing is tessellated: the answer does not depend on mesh resolution.

use crate::topo::{Body, FaceId};
use crate::memo::FaceMemo;
use ploceus_geom::{PCurve, Surface, Vec2, Vec3, gauss};
use std::f64::consts::{FRAC_PI_2, FRAC_PI_4, TAU};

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
    let r = integrate_face(b, f, |p, n, sign| {
        let a = n.length() * sign;
        [a, p.x * a, p.y * a, p.z * a, 0.0, 0.0, 0.0, 0.0]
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

/// [volume part, x moment, y moment, z moment, area] contributed by one face.
///
/// Remembered by the face's content (see `memo`).
static FACE_INTEGRALS: FaceMemo<[f64; N]> = FaceMemo::new(100_000);

fn face_integrals(b: &Body, f: FaceId) -> [f64; N] {
    FACE_INTEGRALS.get(b, f, || integrate_face_integrals(b, f))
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
    integrate_face(b, f, |p, n, sign| {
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

/// Surface integral over a face of g(p, S_u x S_v, sense sign) du dv, via Green's theorem in (u, v).
fn integrate_face(b: &Body, f: FaceId, g: impl Fn(Vec3, Vec3, f64) -> [f64; N]) -> [f64; N] {
    let face = &b.faces[f.ix()];
    let s = b.surface_of(f).clone();
    let sign = if face.sense { 1.0 } else { -1.0 };
    // Integrands are polynomial along straight (u, v) directions of planes and along the
    // axis of cylinders, so one 20-point Gauss piece is exact there; angular directions are
    // split into pieces of at most pi/4.
    let frame = *s.frame();
    let flat = matches!(s, Surface::Plane { .. } | Surface::Cylinder { .. });
    let ring = Ring::new(&s);
    let last_u = std::cell::Cell::new(None::<(f64, [(f64, f64); 2])>);
    // Q(u, v) = integral from 0 to u of f(s, v) ds, all five quantities at once.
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
    // A spline polynomial along u (weights only across it, as a fitted blend's): along u the
    // volume and moment integrands are polynomials of degree under 4 du per span, which
    // an 8-point (du up to 3) or 10-point (du up to 5) rule integrates exactly, and the
    // area's square root very nearly.
    let poly_u = match &s {
        Surface::Spline(sp) if sp.du <= 5 && (sp.weights.is_empty() || (0..sp.nv).all(|j| (0..sp.nu).all(|i| sp.weights[i * sp.nv + j] == sp.weights[j]))) => {
            Some(if sp.du <= 3 { gauss::rule8() } else { gauss::rule10() })
        }
        _ => None,
    };
    let q = |u: f64, v: f64| -> [f64; N] {
        if let Surface::Spline(sp) = &s {
            // One rule (two on spans over a right angle) per knot span.
            let u0 = u_base;
            let mut ts = vec![u0];
            ts.extend(sp.breaks(true, u0, u));
            if u < u0 {
                ts[1..].reverse();
            }
            ts.push(u);
            // Every point of this integral is at the same v: the v basis is summed once.
            let row = sp.row_at_v(v);
            let along_u = |x: f64| {
                let (p, su, sv) = row.derivs1(x);
                g(p, su.cross(sv), sign)
            };
            let mut acc = [0.0; N];
            for w in ts.windows(2) {
                let n = (((w[1] - w[0]).abs() / FRAC_PI_2).ceil() as usize).clamp(1, 64);
                let r = match poly_u {
                    Some(rule) => integrate5_rule(w[0], w[1], 1, rule, along_u),
                    None => integrate5(w[0], w[1], n, along_u),
                };
                for k in 0..N {
                    acc[k] += r[k];
                }
            }
            return acc;
        }
        if let Some(ring) = &ring {
            // On a surface of revolution (u the angle round its axis) the point is linear in
            // cos u and sin u, the normal too and its length does not change with u: the
            // integrand is a trigonometric polynomial of degree 2 in u, found exactly from
            // five samples and integrated in closed form.
            let f = ring.at(v).map(|(p, su, sv)| g(p, su.cross(sv), sign));
            // (An edge along the axis asks at one u all its way.)
            let turn = match last_u.get() {
                Some((at, turn)) if at == u => turn,
                _ => {
                    let turn = [1.0, 2.0].map(|mf: f64| ((mf * u).sin(), (mf * u).cos()));
                    last_u.set(Some((u, turn)));
                    turn
                }
            };
            let mut acc = [0.0; N];
            for i in 0..N {
                acc[i] = (f[0][i] + f[1][i] + f[2][i] + f[3][i] + f[4][i]) / 5.0 * u;
            }
            for (m, (sin, cos)) in turn.into_iter().enumerate() {
                let mf = (m + 1) as f64;
                let (mut cm, mut sm) = ([0.0; N], [0.0; N]);
                for (fk, (s, c)) in f.iter().zip(&fifths()[m]) {
                    for i in 0..N {
                        cm[i] += fk[i] * c;
                        sm[i] += fk[i] * s;
                    }
                }
                for i in 0..N {
                    acc[i] += 0.4 * cm[i] * sin / mf + 0.4 * sm[i] * (1.0 - cos) / mf;
                }
            }
            return acc;
        }
        // A plane: one normal all over, and the row at v offset once.
        let (n, row) = (frame.x.cross(frame.y), frame.y * v);
        integrate5(0.0, u, 1, |s| g(frame.origin + frame.x * s + row, n, sign))
    };
    let mut acc = [0.0; N];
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
            let mm = (gap.x * su).hypot(gap.y * sv);
            if gap.y != 0.0 && mm > 0.0 && mm < 1e-3 {
                let r = integrate5(0.0, 1.0, 1, |w| {
                    let uv = a + gap * w;
                    let mut v = q(uv.x, uv.y);
                    for x in &mut v {
                        *x *= gap.y;
                    }
                    v
                });
                for i in 0..N {
                    acc[i] += r[i];
                }
            }
        }
        for &c in &b.loops[l.ix()].coedges {
            let pc = &b.coedges[c.ix()].pcurve;
            let (t0, t1) = b.coedge_range(c);
            let pieces = match pc {
                PCurve::Line { dir, .. } if dir.y == 0.0 => continue, // dv = 0: no contribution
                PCurve::Line { .. } if flat => 1,
                _ => (((t1 - t0).abs() / FRAC_PI_4).ceil() as usize).clamp(1, 64),
            };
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
                    // Where the pcurve crosses the face's knot lines, found on a sampling.
                    let n = 64;
                    // Only where knots are few (exact rational faces, whose spans join with a
                    // kink in the integrand): a fitted face's many knots join smoothly enough,
                    // except where they are repeated to the degree (its speed jumps there).
                    let few = |k: Vec<f64>, kn: &[f64], d: usize| {
                        if k.len() <= 64 { k } else { k.into_iter().filter(|x| kn.iter().filter(|y| *y == x).count() >= d).collect() }
                    };
                    let ku = few(sp.breaks(true, f64::NEG_INFINITY, f64::INFINITY), &sp.ku, sp.du);
                    let kv = few(sp.breaks(false, f64::NEG_INFINITY, f64::INFINITY), &sp.kv, sp.dv);
                    let mut prev = pc.eval(lo);
                    for k in 1..=n {
                        let t = lo + (hi - lo) * k as f64 / n as f64;
                        let uv = pc.eval_near(t, prev);
                        for (ks, a, z) in [(&ku, prev.x, uv.x), (&kv, prev.y, uv.y)] {
                            for &x in ks.iter() {
                                if (a - x) * (z - x) < 0.0 {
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
                    inner.sort_by(f64::total_cmp);
                }
                if t1 < t0 {
                    inner.reverse();
                }
                ts.extend(inner);
                ts.push(t1);
                let mut acc = [0.0; N];
                for w in ts.windows(2) {
                    // Long spans across a spline face (a circle over a NURBS sphere) turn a
                    // long way in (u, v): more rules there.
                    let n = if matches!(pc, PCurve::Line { dir, .. } if dir.x == 0.0) {
                        // Straight across v at one u (a blend's cross-section): smooth in each
                        // knot span (the edge's breaks are the surface's v knots).
                        1
                    } else if matches!(s, Surface::Spline(_)) {
                        let (a, z) = (pc.eval(w[0]), pc.eval(w[1]));
                        (((a - z).length() / 0.4).ceil() as usize).clamp(1, 16)
                    } else {
                        1
                    };
                    let r = if many && n == 1 { integrate5_rule(w[0], w[1], 1, gauss::rule8(), &along) } else { integrate5(w[0], w[1], n, &along) };
                    for k in 0..N {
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
                let mut acc = [0.0; N];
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
                    for k in 0..N {
                        acc[k] += sign * half[k];
                    }
                }
                acc
            } else {
                integrate5(t0, t1, pieces, along)
            };
            for k in 0..N {
                acc[k] += r[k];
            }
        }
    }
    acc
}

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
                let t = half_angle.tan();
                let r = radius + v * t;
                self.round.map(|(out, on)| (frame.origin + out * r + frame.z * v, on * r, out * t + frame.z))
            }
            Surface::Sphere { frame, radius } => {
                let (sin, cos) = (v.sin(), v.cos());
                self.round.map(|(out, on)| (frame.origin + (out * cos + frame.z * sin) * radius, on * (radius * cos), (out * -sin + frame.z * cos) * radius))
            }
            Surface::Torus { frame, major, minor } => {
                let (sin, cos) = (v.sin(), v.cos());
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
                (a.sin(), a.cos())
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
/// round-off in the points the way a difference quotient is).
fn integrate_spectral(a: f64, b: f64, pieces: usize, uv: &mut dyn FnMut(f64) -> Vec2, q: &dyn Fn(f64, f64) -> [f64; N]) -> [f64; N] {
    let (x, wts) = gauss::rule20();
    let d = spectral_matrix();
    let h = (b - a) / pieces as f64;
    let mut sum = [0.0; N];
    let n = x.len();
    let mut pts = vec![Vec2 { x: 0.0, y: 0.0 }; n];
    for k in 0..pieces {
        let mid = a + h * (k as f64 + 0.5);
        for i in 0..n {
            pts[i] = uv(mid + x[i] * h / 2.0);
        }
        for i in 0..n {
            // dv/dx on [-1, 1]; dx/dw = 2 / h and dw = h / 2 dx cancel.
            let dv: f64 = (0..n).map(|j| d[i * n + j] * pts[j].y).sum();
            let v = q(pts[i].x, pts[i].y);
            for c in 0..N {
                sum[c] += wts[i] * v[c] * dv;
            }
        }
    }
    sum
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

/// 20-point Gauss–Legendre on `pieces` equal sub-intervals, for five integrands at once.
fn integrate5(a: f64, b: f64, pieces: usize, f: impl FnMut(f64) -> [f64; N]) -> [f64; N] {
    integrate5_rule(a, b, pieces, gauss::rule20(), f)
}

/// As `integrate5`, with the given rule.
fn integrate5_rule(a: f64, b: f64, pieces: usize, rule: &(Vec<f64>, Vec<f64>), mut f: impl FnMut(f64) -> [f64; N]) -> [f64; N] {
    let (x, w) = rule;
    let h = (b - a) / pieces as f64;
    let mut sum = [0.0; N];
    for k in 0..pieces {
        let mid = a + h * (k as f64 + 0.5);
        for (xi, wi) in x.iter().zip(w) {
            let v = f(mid + xi * h / 2.0);
            for j in 0..N {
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

/// Each shell's enclosed volume: positive for a solid's outside, negative for a void.
pub fn shell_volumes(b: &Body) -> Vec<f64> {
    let mut vol = vec![0.0; b.shells.len()];
    let c = reference_point(b);
    for f in 0..b.faces.len() {
        let s = b.faces[f].shell.ix();
        vol[s] += volume_from(&face_integrals(b, FaceId(f as u32)), c);
    }
    vol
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
    use super::crossing;

    #[test]
    fn crossing_finds_roots_in_few_steps() {
        let calls = std::cell::Cell::new(0);
        for (f, root) in [
            (Box::new(|x: f64| x * x * x - 2.0) as Box<dyn Fn(f64) -> f64>, 2f64.cbrt()),
            (Box::new(|x: f64| (x - 0.3).tanh() * 5.0), 0.3),
            (Box::new(|x: f64| x.exp() - 1.5), 1.5f64.ln()),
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
