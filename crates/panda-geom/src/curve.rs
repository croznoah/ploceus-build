//! Exact 3D curves that edges lie on.

use crate::frame::Frame;
use crate::surface::Surface;
use crate::vec::{Vec3, v3};
use crate::nurbs::SplineCurve;
use std::f64::consts::TAU;
use std::sync::Arc;

#[derive(Clone, Debug, PartialEq)]
pub enum Curve {
    /// p(t) = origin + dir * t, with |dir| = 1, so t is arc length.
    Line { origin: Vec3, dir: Vec3 },
    /// p(t) = c + r (cos t x + sin t y): counter-clockwise about frame.z. t is the angle in radians.
    Circle { frame: Frame, radius: f64 },
    /// Where a cylinder or cone (the base) meets a quadric or torus (`other`: plane,
    /// cylinder, cone, sphere or torus). t is the angle about the base's axis; the point is
    /// the base's point at angle t and height v(t), where v(t) is a root of the polynomial
    /// G_other(base(t, v)) = 0 (quadratic; quartic for a torus).
    /// `branch` +1 takes the larger root, -1 the smaller, 0 the only one (a linear case). On
    /// a torus the base's line meets it in up to four points, two on each side of the
    /// quartic's middle turning point: +1/-1 are the upper pair, +2/-2 the lower pair.
    /// Outside the angles where a root exists the curve is not defined; it then returns the
    /// double root's position, and the caller trims to the defined part.
    Section(Section),
    /// A B-spline or NURBS curve: an intersection with no closed form (fitted within its
    /// `tol`), a sweep's rail, a spline outline. Closed ones run over [0, 2pi] and wrap.
    Spline(Arc<SplineCurve>),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Section {
    pub base: Frame,
    pub radius: f64,
    /// d(radius)/dv: tan of the cone's half angle; 0 for a cylinder.
    pub slope: f64,
    pub other: Surface,
    pub branch: i8,
    /// A torus base when > 0: its tube radius (`radius` is then the major radius and
    /// `slope` is unused). The point at angle t is on the tube circle there, at tube angle
    /// v(t) where that circle meets `other` (a plane): branch +1 / -1 are the two meetings.
    pub tube: f64,
}

impl Section {
    fn radial(&self, t: f64) -> (Vec3, Vec3) {
        let (s, c) = t.sin_cos();
        (self.base.x * c + self.base.y * s, self.base.x * -s + self.base.y * c)
    }
    /// The base's point at angle t, height v: A(t) + v B(t).
    fn ab(&self, t: f64) -> (Vec3, Vec3) {
        let (e, _) = self.radial(t);
        (self.base.origin + e * self.radius, e * self.slope + self.base.z)
    }
    /// Coefficients (c0, c1, c2) of G_other(A + v B) = c0 + c1 v + c2 v^2.
    pub fn coeffs(&self, t: f64) -> (f64, f64, f64) {
        // Exactly, from q(v) = A + v B - origin of the other surface, taken relative to that
        // origin before anything is squared: near a singular point (where the surfaces touch)
        // the discriminant is a small difference of large terms, and round-off in world
        // coordinates far from the origin would move the double root.
        let (e, _) = self.radial(t);
        let quadric = |o: Vec3| -> (Vec3, Vec3) {
            let q0 = (self.base.origin - o) + e * self.radius;
            (q0, e * self.slope + self.base.z)
        };
        match self.other {
            Surface::Plane { frame } => {
                let (q0, b) = quadric(frame.origin);
                return (q0.dot(frame.z), b.dot(frame.z), 0.0);
            }
            Surface::Cylinder { frame, radius } => {
                let (q0, b) = quadric(frame.origin);
                let p0 = q0 - frame.z * q0.dot(frame.z);
                let pb = b - frame.z * b.dot(frame.z);
                return ((p0.length() - radius) * (p0.length() + radius), 2.0 * p0.dot(pb), pb.dot(pb));
            }
            Surface::Cone { frame, radius, half_angle } => {
                let (q0, b) = quadric(frame.origin);
                let (h0, hb) = (q0.dot(frame.z), b.dot(frame.z));
                let p0 = q0 - frame.z * h0;
                let pb = b - frame.z * hb;
                let tn = half_angle.tan();
                let (r0, rb) = (radius + h0 * tn, hb * tn);
                return ((p0.length() - r0) * (p0.length() + r0), 2.0 * (p0.dot(pb) - r0 * rb), pb.dot(pb) - rb * rb);
            }
            Surface::Sphere { frame, radius } => {
                let (q0, b) = quadric(frame.origin);
                return ((q0.length() - radius) * (q0.length() + radius), 2.0 * q0.dot(b), b.dot(b));
            }
            _ => {}
        }
        let (a, b) = self.ab(t);
        let g = |v: f64| self.other.implicit(a + b * v).map_or(0.0, |x| x.0);
        let s = 1.0 + self.radius;
        let (g0, gp, gm) = (g(0.0), g(s), g(-s));
        (g0, (gp - gm) / (2.0 * s), ((gp + gm) / 2.0 - g0) / (s * s))
    }
    /// Discriminant c1^2 - 4 c0 c2: the curve exists at angle t where this is >= 0 (always,
    /// for a linear case).
    /// For a torus base meeting a plane at angle t: (phase, amplitude, k) of
    /// amp cos(v - phase) = k, whose solutions are the tube angles v.
    fn tube_terms(&self, t: f64) -> (f64, f64, f64) {
        let Surface::Plane { frame: pf } = self.other else { return (0.0, 0.0, 1.0) };
        let n = pf.z;
        let (e, _) = self.radial(t);
        let c = self.base.origin + e * self.radius;
        let (a, b) = (self.tube * n.dot(e), self.tube * n.dot(self.base.z));
        let k = n.dot(pf.origin) - n.dot(c);
        (b.atan2(a), (a * a + b * b).sqrt(), k)
    }
    /// The point on a torus base at angle t, tube angle v.
    fn tube_point(&self, t: f64, v: f64) -> Vec3 {
        let (e, _) = self.radial(t);
        let (sv, cv) = v.sin_cos();
        self.base.origin + e * (self.radius + self.tube * cv) + self.base.z * (self.tube * sv)
    }
    pub fn disc(&self, t: f64) -> f64 {
        if self.tube > 0.0 {
            let (_, amp, k) = self.tube_terms(t);
            return amp * amp - k * k;
        }
        if self.is_quartic() {
            return self.quartic_pair(t).0;
        }
        let (c0, c1, c2) = self.coeffs(t);
        if self.branch == 0 { c1.abs() } else { c1 * c1 - 4.0 * c0 * c2 }
    }
    fn is_quartic(&self) -> bool {
        matches!(self.other, Surface::Torus { .. })
    }
    /// Coefficients c0..c4 of G_torus(A + v B), exactly: |q|^2 and |q_perp|^2 are quadratics in v.
    pub fn quartic(&self, t: f64) -> [f64; 5] {
        let Surface::Torus { frame, major, minor } = self.other else { return [0.0; 5] };
        let (a, b) = self.ab(t);
        let q0 = a - frame.origin;
        let (q0z, bz) = (q0.dot(frame.z), b.dot(frame.z));
        // |q|^2 = s0 + s1 v + s2 v^2;  |q_perp|^2 = p0 + p1 v + p2 v^2.
        let (s0, s1, s2) = (q0.dot(q0), 2.0 * q0.dot(b), b.dot(b));
        let (p0, p1, p2) = (s0 - q0z * q0z, s1 - 2.0 * q0z * bz, s2 - bz * bz);
        let k0 = s0 + major * major - minor * minor;
        let m = 4.0 * major * major;
        [
            k0 * k0 - m * p0,
            2.0 * k0 * s1 - m * p1,
            s1 * s1 + 2.0 * k0 * s2 - m * p2,
            2.0 * s1 * s2,
            s2 * s2,
        ]
    }
    /// For a torus: this branch's pair of roots, on its side of the quartic's middle turning
    /// point. Returns (disc, low root, high root): disc >= 0 where the pair exists (the
    /// well's depth times its curvature), and the roots meet at the well's bottom otherwise.
    fn quartic_pair(&self, t: f64) -> (f64, f64, f64) {
        let c = self.quartic(t);
        let p = |v: f64| poly_eval(&c, v);
        let d1 = [c[1], 2.0 * c[2], 3.0 * c[3], 4.0 * c[4]];
        let d2 = [2.0 * c[2], 6.0 * c[3], 12.0 * c[4]];
        let bound = 1.0 + c[..4].iter().fold(0.0f64, |m, x| m.max((x / c[4]).abs()));
        let crit = real_roots(&d1, -bound, bound);
        // The upper pair lives above the middle turning point (a local maximum), the lower
        // pair below it; with a single turning point there is one pair, called upper.
        let (lo, hi) = if crit.len() == 3 {
            if self.branch.abs() == 1 { (crit[1], bound) } else { (-bound, crit[1]) }
        } else if self.branch.abs() == 1 {
            (-bound, bound)
        } else {
            return (-1.0, 0.0, 0.0);
        };
        // The well: the local minimum in (lo, hi).
        let well = crit.iter().copied().filter(|&x| x > lo && x < hi && poly_eval(&d2, x) > 0.0).next().unwrap_or((lo + hi) / 2.0);
        let mut depth = -p(well) * poly_eval(&d2, well);
        // The pair's inner root (the upper pair's low one, the lower pair's high one) lies
        // between the well and the middle maximum: it exists only while that maximum is above
        // zero. Where it sinks below, the inner roots of the two pairs have met at the middle
        // and left together (the curve passes from one pair to the other there).
        if crit.len() == 3 && (self.branch == -1 || self.branch == 2) {
            let mid = crit[1];
            let top = p(mid) * poly_eval(&d2, mid).abs();
            if top < depth {
                depth = top;
                if depth < 0.0 {
                    // Gone through the middle: it stays at the meeting point.
                    return (depth, mid, mid);
                }
            }
        }
        if depth < 0.0 {
            return (depth, well, well);
        }
        let roots = real_roots(&c, lo, hi);
        let lo_r = roots.iter().copied().filter(|&r| r <= well).fold(f64::NAN, f64::max);
        let hi_r = roots.iter().copied().filter(|&r| r >= well).fold(f64::NAN, f64::min);
        // A root right at the middle maximum (where this pair is about to hand over to the
        // other) can slip past the root finder: bisect the monotonic stretch for it.
        let bisect = |mut a: f64, mut b: f64| -> f64 {
            let pa = p(a) > 0.0;
            if (p(b) > 0.0) == pa {
                return if p(a).abs() < p(b).abs() { a } else { b };
            }
            for _ in 0..200 {
                let m = 0.5 * (a + b);
                if m <= a || m >= b {
                    break;
                }
                if (p(m) > 0.0) == pa { a = m } else { b = m }
            }
            0.5 * (a + b)
        };
        let lo_r = if lo_r.is_nan() { bisect(lo, well) } else { lo_r };
        let hi_r = if hi_r.is_nan() { bisect(well, hi) } else { hi_r };
        (depth, lo_r, hi_r)
    }
    pub fn height(&self, t: f64) -> f64 {
        if self.tube > 0.0 {
            let (phase, amp, k) = self.tube_terms(t);
            let w = if amp > 1e-300 { (k / amp).clamp(-1.0, 1.0).acos() } else { 0.0 };
            return if self.branch > 0 { phase + w } else { phase - w };
        }
        if self.is_quartic() {
            let (_, lo, hi) = self.quartic_pair(t);
            return if self.branch > 0 { hi } else { lo };
        }
        let (c0, c1, c2) = self.coeffs(t);
        if self.branch == 0 || c2.abs() <= 1e-14 * (c1.abs() + c0.abs()).max(1e-300) {
            // A plane along a cone's generator: the curve runs off to infinity there.
            const FAR: f64 = 1e7;
            let v = -c0 / c1;
            return if v.is_finite() { v.clamp(-FAR, FAR) } else { FAR.copysign(-c0 * c1.signum()) };
        }
        let d = (c1 * c1 - 4.0 * c0 * c2).max(0.0).sqrt();
        // Stable roots; the larger first.
        let q = -0.5 * (c1 + c1.signum() * d);
        let (r1, r2) = if q.abs() > 1e-300 { (q / c2, c0 / q) } else { (-c1 / (2.0 * c2), -c1 / (2.0 * c2)) };
        let (hi, lo) = if r1 >= r2 { (r1, r2) } else { (r2, r1) };
        if self.branch > 0 { hi } else { lo }
    }
    pub fn eval(&self, t: f64) -> Vec3 {
        if self.tube > 0.0 {
            return self.tube_point(t, self.height(t));
        }
        let (a, b) = self.ab(t);
        a + b * self.height(t)
    }
    pub fn deriv(&self, t: f64) -> Vec3 {
        if self.tube > 0.0 {
            let v = self.height(t);
            let (e, tan) = self.radial(t);
            let (sv, cv) = v.sin_cos();
            let pt = tan * (self.radius + self.tube * cv);
            let pv = (e * -sv + self.base.z * cv) * self.tube;
            let Surface::Plane { frame: pf } = self.other else { return pt };
            let (fv, ft) = (pf.z.dot(pv), pf.z.dot(pt));
            if fv.abs() < 1e-12 * self.tube {
                return pv * if ft > 0.0 { -1e6 } else { 1e6 };
            }
            return pt + pv * (-ft / fv);
        }
        let v = self.height(t);
        let (a, b) = self.ab(t);
        let (_, tan) = self.radial(t);
        let p = a + b * v;
        // d/dt of A + v B at fixed v, and d/dv.
        let pt = tan * (self.radius + self.slope * v);
        let pv = b;
        let Some((_, grad)) = self.other.implicit(p) else { return pt };
        let fv = grad.dot(pv);
        let ft = grad.dot(pt);
        if fv.abs() < 1e-12 * grad.length().max(1e-300) {
            if ft.abs() < 1e-4 * grad.length() * pt.length() {
                // A singular point, where the surfaces touch and two branches cross with
                // finite slopes (equal fillets meeting at a corner). The double root is only
                // known to round-off within a short span around it, where the discriminant can
                // dip below zero: take the slope across that span.
                let h = 1e-5;
                return (self.eval(t + h) - self.eval(t - h)) / (2.0 * h);
            }
            // A turning point: the tangent runs along the base's generator.
            return pv * if ft > 0.0 { -1e6 } else { 1e6 };
        }
        pt + pv * (-ft / fv)
    }
}

impl Curve {
    /// The same curve moved rigidly by `p` (parameters unchanged).
    pub fn placed(&self, p: &Frame) -> Curve {
        match self {
            &Curve::Line { origin, dir } => Curve::Line { origin: p.to_world(origin), dir: p.dir_to_world(dir) },
            &Curve::Circle { frame, radius } => Curve::Circle { frame: p.compose(&frame), radius },
            Curve::Section(sec) => Curve::Section(Section { base: p.compose(&sec.base), other: sec.other.placed(p), ..sec.clone() }),
            Curve::Spline(s) => Curve::Spline(Arc::new(s.placed(p))),
        }
    }

    /// The mirror image, and whether its parameter runs backwards: the image of the point at
    /// t is at pi - t when it does, else at t.
    pub fn mirrored(&self, m: &crate::frame::Mirror) -> (Curve, bool) {
        match self {
            &Curve::Line { origin, dir } => (Curve::Line { origin: m.point(origin), dir: m.dir(dir) }, false),
            &Curve::Circle { frame, radius } => (Curve::Circle { frame: m.frame(&frame), radius }, true),
            Curve::Section(sec) => (Curve::Section(Section { base: m.frame(&sec.base), other: sec.other.mirrored(m).0, ..sec.clone() }), true),
            Curve::Spline(s) => (Curve::Spline(Arc::new(s.mirrored(m))), false),
        }
    }

    pub fn line_through(a: Vec3, b: Vec3) -> Curve {
        Curve::Line { origin: a, dir: (b - a).normalized() }
    }

    pub fn eval(&self, t: f64) -> Vec3 {
        match self {
            &Curve::Line { origin, dir } => origin + dir * t,
            &Curve::Circle { frame, radius } => frame.origin + frame.x * (radius * t.cos()) + frame.y * (radius * t.sin()),
            Curve::Section(s) => s.eval(t),
            Curve::Spline(s) => s.eval(t),
        }
    }

    /// First derivative dp/dt.
    pub fn deriv(&self, t: f64) -> Vec3 {
        match self {
            &Curve::Line { dir, .. } => dir,
            &Curve::Circle { frame, radius } => frame.x * (-radius * t.sin()) + frame.y * (radius * t.cos()),
            Curve::Section(s) => s.deriv(t),
            Curve::Spline(s) => s.deriv(t),
        }
    }

    /// Parameter of the closest point. For circles the result is in [0, 2pi).
    pub fn project(&self, p: Vec3) -> f64 {
        match self {
            &Curve::Line { origin, dir } => (p - origin).dot(dir),
            Curve::Circle { frame, .. } => {
                let l = frame.to_local(p);
                l.y.atan2(l.x).rem_euclid(TAU)
            }
            Curve::Section(s) => {
                let l = s.base.to_local(p);
                l.y.atan2(l.x).rem_euclid(TAU)
            }
            Curve::Spline(s) => s.project(p),
        }
    }

    pub fn is_periodic(&self) -> bool {
        match self {
            Curve::Circle { .. } | Curve::Section(_) => true,
            Curve::Spline(s) => s.closed,
            Curve::Line { .. } => false,
        }
    }

    /// A length scale for parameter tolerances: dp/dt is about this big (1 for lines).
    pub fn scale(&self) -> f64 {
        match self {
            Curve::Line { .. } => 1.0,
            Curve::Circle { radius, .. } => *radius,
            Curve::Section(s) => s.radius.max(1e-3),
            Curve::Spline(s) => {
                // Speed: about 1 for a curve parameterised by arc length.
                let (a, b) = s.domain();
                let m = s.deriv((a + b) / 2.0).length();
                m.max(1e-3)
            }
        }
    }

    /// Arc length over [t0, t1].
    pub fn length(&self, t0: f64, t1: f64) -> f64 {
        match self {
            Curve::Line { .. } => (t1 - t0).abs(),
            Curve::Circle { radius, .. } => (t1 - t0).abs() * radius,
            Curve::Spline(s) => s.length(t0, t1),
            Curve::Section(_) => {
                const N: usize = 256;
                let mut len = 0.0;
                let mut prev = self.eval(t0);
                for k in 1..=N {
                    let p = self.eval(t0 + (t1 - t0) * k as f64 / N as f64);
                    len += p.distance(prev);
                    prev = p;
                }
                len
            }
        }
    }

    /// Number of segments so the chord deviates from the curve by at most `chord_tol`
    /// and turns by at most `max_angle` per segment, over parameter span `span`.
    pub fn segments_for(&self, span: f64, chord_tol: f64, max_angle: f64) -> usize {
        match self {
            Curve::Line { .. } => 1,
            Curve::Spline(s) => {
                let (a, b) = s.domain();
                let n = s.segment_params(a, b, chord_tol, max_angle).len() - 1;
                ((n as f64 * span.abs() / (b - a)).ceil() as usize).max(1)
            }
            &Curve::Circle { radius, .. } => {
                // sagitta s = r (1 - cos(a/2)) <= tol  =>  a <= 2 acos(1 - tol/r)
                let by_chord = if chord_tol >= radius { std::f64::consts::PI } else { 2.0 * (1.0 - chord_tol / radius).acos() };
                let step = by_chord.min(max_angle).max(1e-3);
                ((span.abs() / step).ceil() as usize).max(1)
            }
            Curve::Section(s) => {
                // Like a circle of the base's radius, twice as fine (the height also varies).
                let r = s.radius.max(1e-3);
                let by_chord = if chord_tol >= r { std::f64::consts::PI } else { 2.0 * (1.0 - chord_tol / r).acos() };
                let step = by_chord.min(max_angle).max(1e-3) / 2.0;
                ((span.abs() / step).ceil() as usize).max(8)
            }
        }
    }

    /// Parameters splitting [t0, t1] for drawing: chords within `chord_tol`, turning at most
    /// `max_angle` each (adapted to the curvature for a spline, even steps otherwise).
    pub fn sample_params(&self, t0: f64, t1: f64, chord_tol: f64, max_angle: f64) -> Vec<f64> {
        if let Curve::Spline(s) = self {
            return s.segment_params(t0, t1, chord_tol, max_angle);
        }
        let n = self.segments_for(t1 - t0, chord_tol, max_angle);
        (0..=n).map(|k| t0 + (t1 - t0) * k as f64 / n as f64).collect()
    }

    /// Parameters inside (t0, t1) where the curve's smoothness may drop (a spline's knots):
    /// quadrature splits there.
    pub fn breaks(&self, t0: f64, t1: f64) -> Vec<f64> {
        match self {
            Curve::Spline(s) => s.breaks(t0, t1),
            _ => Vec::new(),
        }
    }

    /// Exact axis-aligned bounds of the curve over [t0, t1].
    pub fn bounds(&self, t0: f64, t1: f64) -> (Vec3, Vec3) {
        let a = self.eval(t0);
        let b = self.eval(t1);
        let (mut lo, mut hi) = (a.min(b), a.max(b));
        if let Curve::Spline(s) = self {
            return s.bounds(t0, t1);
        }
        if let Curve::Section(_) = self {
            // Sampled, then each extreme refined by golden-section search.
            // Each curve point costs a root solve: sample once, and reuse one interior point
            // per golden-section step.
            const N: usize = 256;
            let ts: Vec<f64> = (0..=N).map(|k| t0 + (t1 - t0) * k as f64 / N as f64).collect();
            let ps: Vec<Vec3> = ts.iter().map(|&t| self.eval(t)).collect();
            const G: f64 = 0.618_033_988_749_894_9;
            for axis in 0..3 {
                for sign in [1.0, -1.0] {
                    let f = |t: f64| sign * self.eval(t)[axis];
                    let k = (0..=N).max_by(|&i, &j| (sign * ps[i][axis]).total_cmp(&(sign * ps[j][axis]))).unwrap();
                    let (mut a, mut b) = (ts[k.saturating_sub(1)], ts[(k + 1).min(N)]);
                    let (mut c, mut d) = (b - G * (b - a), a + G * (b - a));
                    let (mut fc, mut fd) = (f(c), f(d));
                    // The bracket is 2/256 of the range; 45 steps shrink it by 1e-9.
                    for _ in 0..45 {
                        if fc < fd {
                            a = c;
                            c = d;
                            fc = fd;
                            d = a + G * (b - a);
                            fd = f(d);
                        } else {
                            b = d;
                            d = c;
                            fd = fc;
                            c = b - G * (b - a);
                            fc = f(c);
                        }
                    }
                    let p = self.eval((a + b) / 2.0);
                    lo = lo.min(p).min(ps[k]);
                    hi = hi.max(p).max(ps[k]);
                }
            }
            let _ = v3;
        }
        if let &Curve::Circle { frame, radius } = self {
            // Extremes of c + r cos t x + r sin t y along world axis k occur at tan t = y_k / x_k.
            for k in 0..3 {
                let (xk, yk) = (frame.x[k], frame.y[k]);
                if xk.abs() < 1e-300 && yk.abs() < 1e-300 {
                    continue;
                }
                let base = yk.atan2(xk);
                for cand in [base, base + std::f64::consts::PI] {
                    if let Some(t) = angle_in_range(cand, t0, t1) {
                        let p = self.eval(t);
                        lo = lo.min(p);
                        hi = hi.max(p);
                    }
                }
            }
            let _ = radius;
        }
        (lo, hi)
    }
}

/// If angle `a` (mod 2pi) lies within [t0, t1] (t0 <= t1, span <= 2pi + eps), return the representative in range.
pub fn angle_in_range(a: f64, t0: f64, t1: f64) -> Option<f64> {
    let k = ((t0 - a) / TAU).ceil();
    let t = a + k * TAU;
    (t <= t1 + 1e-15).then_some(t)
}

/// c[0] + c[1] x + c[2] x^2 + ...
fn poly_eval(c: &[f64], x: f64) -> f64 {
    c.iter().rev().fold(0.0, |acc, &k| acc * x + k)
}

/// Real roots of the polynomial c (lowest power first) in [lo, hi], sorted: split at the
/// roots of its derivative into monotone pieces, then bisect and polish with Newton.
pub fn real_roots(c: &[f64], lo: f64, hi: f64) -> Vec<f64> {
    let mut n = c.len();
    let scale = c.iter().fold(0.0f64, |m, x| m.max(x.abs()));
    while n > 1 && c[n - 1].abs() <= 1e-15 * scale {
        n -= 1;
    }
    let c = &c[..n];
    if n <= 1 {
        return vec![];
    }
    if n == 2 {
        let r = -c[0] / c[1];
        return if r >= lo && r <= hi { vec![r] } else { vec![] };
    }
    let d: Vec<f64> = (1..n).map(|i| c[i] * i as f64).collect();
    let mut cuts = vec![lo];
    cuts.extend(real_roots(&d, lo, hi));
    cuts.push(hi);
    let f = |x: f64| poly_eval(c, x);
    let mut out: Vec<f64> = Vec::new();
    for w in cuts.windows(2) {
        let (mut a, mut b) = (w[0], w[1]);
        let (fa, fb) = (f(a), f(b));
        if fa == 0.0 {
            if out.last().is_none_or(|&l| (l - a).abs() > 1e-12 * (1.0 + a.abs())) {
                out.push(a);
            }
            continue;
        }
        if (fa < 0.0) == (fb < 0.0) {
            continue;
        }
        for _ in 0..200 {
            let m = 0.5 * (a + b);
            if m <= a || m >= b {
                break;
            }
            if (f(m) < 0.0) == (fa < 0.0) { a = m } else { b = m }
        }
        let mut x = 0.5 * (a + b);
        // Newton polish, kept inside the bracket.
        for _ in 0..3 {
            let dx = poly_eval(&d, x);
            if dx == 0.0 {
                break;
            }
            let nx = x - f(x) / dx;
            if nx >= w[0] && nx <= w[1] {
                x = nx;
            }
        }
        out.push(x);
    }
    out
}
