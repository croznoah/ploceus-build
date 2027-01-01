//! The crests of a curved face: where it reaches furthest along each axis, found by climbing
//! from the best of a set of samples. A face's box from samples alone falls short of a crest
//! that lies between them (a revolved spline's widest ring seen at 90 degrees from its seam,
//! a sphere's pole), and a box too small hides intersections from the boolean.

use ploceus_geom::{Surface, Vec2, Vec3, v2};

/// For each of the six axis directions, the point of the face furthest along it, reached by
/// Newton climbing from the best sample in `uvs` while `inside` holds; as a box (lo, hi) per
/// crest found.
pub(crate) fn crests(s: &Surface, uvs: &[Vec2], inside: impl Fn(Vec2) -> bool) -> Vec<(Vec3, Vec3)> {
    let on: Vec<(Vec2, Vec3)> = uvs.iter().map(|&uv| (uv, s.eval(uv.x, uv.y))).collect();
    crests_from(s, &on, inside)
}

/// As `crests`, from samples whose points are already known.
pub(crate) fn crests_from(s: &Surface, on: &[(Vec2, Vec3)], inside: impl Fn(Vec2) -> bool) -> Vec<(Vec3, Vec3)> {
    if on.is_empty() {
        return Vec::new();
    }
    let axes = [Vec3::X, -Vec3::X, Vec3::Y, -Vec3::Y, Vec3::Z, -Vec3::Z];
    let mut out = Vec::new();
    for d in axes {
        let (k, _) = on.iter().enumerate().fold((0, f64::NEG_INFINITY), |(bk, bv), (i, (_, p))| if p.dot(d) > bv { (i, p.dot(d)) } else { (bk, bv) });
        let p = climb(s, on[k].0, d, &inside);
        out.push((p, p));
    }
    out
}

/// Second partial derivatives (S_uu, S_uv, S_vv): exact on splines, by differences of the
/// exact first derivatives elsewhere.
pub(crate) fn second_derivs(s: &Surface, uv: Vec2) -> (Vec3, Vec3, Vec3) {
    if let Surface::Spline(sp) = s {
        let d = sp.derivs(uv.x, uv.y);
        return (d[2][0], d[1][1], d[0][2]);
    }
    let h = 1e-5;
    let (pu, _) = s.derivs(uv.x + h, uv.y);
    let (mu, _) = s.derivs(uv.x - h, uv.y);
    let (qu, qv) = s.derivs(uv.x, uv.y + h);
    let (nu, nv) = s.derivs(uv.x, uv.y - h);
    ((pu - mu) / (2.0 * h), (qu - nu) / (2.0 * h), (qv - nv) / (2.0 * h))
}

/// The point furthest along `d` near `uv`: Newton on the gradient of S . d, each step kept
/// only if it climbs and stays on the face (else halved).
fn climb(s: &Surface, mut uv: Vec2, d: Vec3, inside: &impl Fn(Vec2) -> bool) -> Vec3 {
    let mut best = s.eval(uv.x, uv.y).dot(d);
    for _ in 0..20 {
        let (su, sv) = s.derivs(uv.x, uv.y);
        let g = v2(su.dot(d), sv.dot(d));
        if g.length() < 1e-14 {
            break;
        }
        let (suu, suv, svv) = second_derivs(s, uv);
        let (a, b, c) = (suu.dot(d), suv.dot(d), svv.dot(d));
        let det = a * c - b * b;
        // Newton where the height is concave there (a crest); else a gradient step.
        let step = if a < 0.0 && det > 0.0 {
            v2(-(c * g.x - b * g.y) / det, -(a * g.y - b * g.x) / det)
        } else {
            let scale = 0.05 * (1.0 + uv.length()) / g.length();
            g * scale
        };
        // (Then along the face's edge: a crest on the seam of a round face lies a hair past it,
        // and every step towards it leaves the face.
        // Only along the surface's own ends: a trimmed edge across it is known less exactly.)
        let ends = if let Surface::Spline(sp) = s { Some((sp.domain_u(), sp.domain_v())) } else { None };
        let at_end = |x: f64, of: Option<(f64, f64)>| of.is_some_and(|(lo, hi)| (x - lo).abs().min((x - hi).abs()) < 1e-9 * (hi - lo));
        let along = |g: f64, a: f64, there: bool| if there && a < 0.0 { -g / a } else { 0.0 };
        let mut moved = false;
        'steps: for step in [step, v2(0.0, along(g.y, c, at_end(uv.x, ends.map(|e| e.0)))), v2(along(g.x, a, at_end(uv.y, ends.map(|e| e.1))), 0.0)] {
            let mut t = 1.0;
            for _ in 0..12 {
                let next = uv + step * t;
                if inside(next) {
                    let h = s.eval(next.x, next.y).dot(d);
                    if h > best {
                        best = h;
                        uv = next;
                        moved = true;
                        break 'steps;
                    }
                }
                t *= 0.5;
            }
        }
        if !moved {
            break;
        }
    }
    s.eval(uv.x, uv.y)
}
