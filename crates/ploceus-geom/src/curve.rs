//! Exact 3D curves that edges lie on.

use crate::frame::Frame;
use crate::surface::{Moving, Surface};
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
    /// Answers of `quartic_pair` already found.
    memo: PairMemo,
}

/// The answers of `quartic_pair` (each a chain of root solves) by t's bits: a section is
/// evaluated at the same angles many times over (its edge is sampled by every test that
/// looks at the faces on it, boolean after boolean). Shared by a section's clones; each
/// use checks the section's values against those the answers were found for, so a clone
/// changed through its public fields never reads another curve's answers. Not part of the
/// section's value: equality ignores it.
#[derive(Clone, Default)]
struct PairMemo(Arc<std::sync::Mutex<Option<PairTable>>>);

type PairKey = [u64; 31];

struct PairTable {
    key: PairKey,
    map: std::collections::HashMap<u64, (f64, f64, f64), std::hash::BuildHasherDefault<crate::nurbs::BitsHasher>>,
}

/// Entries kept per section before the table starts over.
const PAIR_MEMO_MAX: usize = 1 << 16;

#[inline]
fn hash_pair_key(k: &PairKey) -> (u64, u64) {
    // 4-wide unrolled multiply-xor hash over all 31 u64 lanes for instruction-level parallelism.
    let (mut a, mut b, mut c, mut d) = (
        0x243f_6a88_85a3_08d3u64,
        0x1319_8a2e_0370_7344u64,
        0xa409_3822_299f_31d0u64,
        0x082e_fa98_ec4e_6c89u64,
    );
    let mut i = 0;
    while i + 4 <= 31 {
        a = (a ^ k[i]).wrapping_mul(0x9e37_79b9_7f4a_7c15);
        b = (b ^ k[i + 1]).wrapping_mul(0xd6e8_feb8_6659_fd93);
        c = (c ^ k[i + 2]).wrapping_mul(0xa076_1d64_78bd_642f);
        d = (d ^ k[i + 3]).wrapping_mul(0xe703_7ed1_a0b4_28db);
        i += 4;
    }
    a = (a ^ k[28]).wrapping_mul(0x9e37_79b9_7f4a_7c15);
    b = (b ^ k[29]).wrapping_mul(0xd6e8_feb8_6659_fd93);
    c = (c ^ k[30]).wrapping_mul(0xa076_1d64_78bd_642f);
    let h0 = (a ^ c.rotate_left(23)).wrapping_mul(0x9e37_79b9_7f4a_7c15);
    let h1 = (b ^ d.rotate_left(29)).wrapping_mul(0xd6e8_feb8_6659_fd93);
    (h0 ^ (h0 >> 32), h1 ^ (h1 >> 32))
}

#[derive(Clone, Copy)]
struct TlPair {
    h0: u64,
    h1: u64,
    t: u64,
    r: (f64, f64, f64),
}

const TL_PAIR_N: usize = 1024;

thread_local! {
    static TL_PAIRS: std::cell::RefCell<[TlPair; TL_PAIR_N]> = const {
        std::cell::RefCell::new([TlPair { h0: 0, h1: 0, t: 0, r: (0.0, 0.0, 0.0) }; TL_PAIR_N])
    };
}

impl PairMemo {
    fn get(&self, key: &PairKey, t: f64) -> Option<(f64, f64, f64)> {
        let (h0, h1) = hash_pair_key(key);
        let tb = t.to_bits();
        let slot = ((h0 ^ tb.rotate_left(29)).wrapping_mul(0x51_7c_c1_b7_27_22_0a_95) >> 54) as usize & (TL_PAIR_N - 1);
        if let Some(r) = TL_PAIRS.with_borrow(|arr| {
            let e = &arr[slot];
            (e.h0 == h0 && e.h1 == h1 && e.t == tb).then_some(e.r)
        }) {
            return Some(r);
        }
        let g = self.0.lock().ok()?;
        let tab = g.as_ref()?;
        if tab.key != *key {
            return None;
        }
        let r = tab.map.get(&tb).copied()?;
        TL_PAIRS.with_borrow_mut(|arr| arr[slot] = TlPair { h0, h1, t: tb, r });
        Some(r)
    }
    fn put(&self, key: &PairKey, t: f64, r: (f64, f64, f64)) {
        let (h0, h1) = hash_pair_key(key);
        let tb = t.to_bits();
        let slot = ((h0 ^ tb.rotate_left(29)).wrapping_mul(0x51_7c_c1_b7_27_22_0a_95) >> 54) as usize & (TL_PAIR_N - 1);
        TL_PAIRS.with_borrow_mut(|arr| arr[slot] = TlPair { h0, h1, t: tb, r });
        let Ok(mut g) = self.0.lock() else { return };
        let tab = g.get_or_insert_with(|| PairTable { key: *key, map: Default::default() });
        if tab.key != *key {
            return;
        }
        if tab.map.len() >= PAIR_MEMO_MAX {
            tab.map.clear();
        }
        tab.map.insert(tb, r);
    }
}
impl PartialEq for PairMemo {
    fn eq(&self, _: &Self) -> bool {
        true
    }
}
impl std::fmt::Debug for PairMemo {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("PairMemo")
    }
}

impl Section {
    pub fn new(base: Frame, radius: f64, slope: f64, other: Surface, branch: i8, tube: f64) -> Section {
        Section { base, radius, slope, other, branch, tube, memo: PairMemo::default() }
    }
    /// The same section with its fields changed by `f` (its kept answers left behind).
    /// Shared by a section's clones (which may since have been given other values).
    pub(crate) fn origin_id(&self) -> usize {
        Arc::as_ptr(&self.memo.0) as usize
    }
    pub fn with(&self, f: impl FnOnce(&mut Section)) -> Section {
        let mut s = Section { memo: PairMemo::default(), ..self.clone() };
        f(&mut s);
        s
    }
    /// Everything `quartic_pair` depends on, as bits.
    fn pair_key(&self) -> PairKey {
        let Surface::Torus { frame: tf, major, minor } = self.other else { return [0; 31] };
        let mut k = [0u64; 31];
        let mut i = 0;
        let mut put = |x: f64| {
            k[i] = x.to_bits();
            i += 1;
        };
        for f in [&self.base, &tf] {
            for v in [f.origin, f.x, f.y, f.z] {
                put(v.x);
                put(v.y);
                put(v.z);
            }
        }
        for x in [self.radius, self.slope, self.tube, major, minor] {
            put(x);
        }
        k[29] = self.branch as u64;
        k[30] = 1;
        k
    }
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
            return self.quartic_disc(t);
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
        let key = self.pair_key();
        if let Some(r) = self.memo.get(&key, t) {
            return r;
        }
        let r = self.quartic_pair_solve(t);
        self.memo.put(&key, t, r);
        r
    }
    /// `quartic_pair`'s discriminant alone: the same value, without the root solve for the
    /// pair itself (most of the work), unless its answer is kept already.
    fn quartic_disc(&self, t: f64) -> f64 {
        if let Some(r) = self.memo.get(&self.pair_key(), t) {
            return r.0;
        }
        match self.quartic_well(t) {
            Ok(w) => w.0,
            Err(done) => done.0,
        }
    }
    /// The first steps of `quartic_pair`: the pair's well and its depth, with the quartic's
    /// coefficients and its derivative and the range the pair lies in; or the whole answer
    /// where the pair does not exist (`Err`).
    fn quartic_well(&self, t: f64) -> Result<(f64, [f64; 5], [f64; 4], f64, f64, f64), (f64, f64, f64)> {
        let c = self.quartic(t);
        let p = |v: f64| poly_eval(&c, v);
        let d1 = [c[1], 2.0 * c[2], 3.0 * c[3], 4.0 * c[4]];
        let d2 = [2.0 * c[2], 6.0 * c[3], 12.0 * c[4]];
        let bound = 1.0 + c[..4].iter().fold(0.0f64, |m, x| m.max((x / c[4]).abs()));
        let mut crit_buf = Small::default();
        small_roots(&d1, -bound, bound, &mut crit_buf);
        let crit = &crit_buf.v[..crit_buf.n];
        // The upper pair lives above the middle turning point (a local maximum), the lower
        // pair below it; with a single turning point there is one pair, called upper.
        let (lo, hi) = if crit.len() == 3 {
            if self.branch.abs() == 1 { (crit[1], bound) } else { (-bound, crit[1]) }
        } else if self.branch.abs() == 1 {
            (-bound, bound)
        } else {
            return Err((-1.0, 0.0, 0.0));
        };
        // The well: the local minimum in (lo, hi).
        let well = crit.iter().copied().find(|&x| x > lo && x < hi && poly_eval(&d2, x) > 0.0).unwrap_or((lo + hi) / 2.0);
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
                    return Err((depth, mid, mid));
                }
            }
        }
        if depth < 0.0 {
            return Err((depth, well, well));
        }
        Ok((depth, c, d1, lo, hi, well))
    }
    fn quartic_pair_solve(&self, t: f64) -> (f64, f64, f64) {
        let (depth, c, _d1, lo, hi, well) = match self.quartic_well(t) {
            Ok(w) => w,
            Err(done) => return done,
        };
        let p = |v: f64| poly_eval(&c, v);
        // `c` is strictly monotone on [lo, well] and on [well, hi] (well is the sole local
        // minimum in (lo, hi)), so each root is found directly without re-solving d1 and d2.
        let lo_r = monotone_root(&c, lo, well, None);
        let hi_r = monotone_root(&c, well, hi, None);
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
        let lo_r = lo_r.unwrap_or_else(|| bisect(lo, well));
        let hi_r = hi_r.unwrap_or_else(|| bisect(well, hi));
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
    /// `eval(t)` where the curve is defined there (`disc(t) >= 0`, or a linear case), else
    /// `None`: on a torus one root solve answers both.
    pub fn eval_defined(&self, t: f64) -> Option<Vec3> {
        if !(self.tube > 0.0) && self.is_quartic() {
            let (disc, lo, hi) = self.quartic_pair(t);
            if self.branch != 0 && disc < 0.0 {
                return None;
            }
            let (a, b) = self.ab(t);
            return Some(a + b * if self.branch > 0 { hi } else { lo });
        }
        (self.branch == 0 || self.disc(t) >= 0.0).then(|| self.eval(t))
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
        self.placed_with(&mut Moving::new(*p))
    }

    /// `placed` as part of moving a whole body: a spline met before is not moved again.
    pub fn placed_with(&self, m: &mut Moving) -> Curve {
        let p = &m.to.clone();
        match self {
            &Curve::Line { origin, dir } => Curve::Line { origin: p.to_world(origin), dir: p.dir_to_world(dir) },
            &Curve::Circle { frame, radius } => Curve::Circle { frame: p.compose(&frame), radius },
            Curve::Section(sec) => Curve::Section(m.section(sec, |m| {
                let other = sec.other.placed_with(m);
                sec.with(|s| {
                    s.base = p.compose(&sec.base);
                    s.other = other;
                })
            })),
            Curve::Spline(s) => Curve::Spline(m.curve(s)),
        }
    }

    /// The mirror image, and whether its parameter runs backwards: the image of the point at
    /// t is at pi - t when it does, else at t.
    pub fn mirrored(&self, m: &crate::frame::Mirror) -> (Curve, bool) {
        match self {
            &Curve::Line { origin, dir } => (Curve::Line { origin: m.point(origin), dir: m.dir(dir) }, false),
            &Curve::Circle { frame, radius } => (Curve::Circle { frame: m.frame(&frame), radius }, true),
            Curve::Section(sec) => (
                Curve::Section(sec.with(|s| {
                    s.base = m.frame(&sec.base);
                    s.other = sec.other.mirrored(m).0;
                })),
                true,
            ),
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

    /// Is the whole curve certain to be farther than `d` from `p`? Quick to answer on a spline,
    /// where `project` is not; elsewhere it never says so.
    pub fn clear_of(&self, p: Vec3, d: f64) -> bool {
        matches!(self, Curve::Spline(s) if s.clear_of(p, d))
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
        let ts: Vec<f64> = (0..=n).map(|k| t0 + (t1 - t0) * k as f64 / n as f64).collect();
        if matches!(self, Curve::Section(_)) { self.split_strays(&ts, chord_tol, max_angle) } else { ts }
    }

    /// `ts` with the steps halved whose chord strays from the curve or turns too far. A
    /// section's parameter is the angle about its base's axis: where a small pipe meets a
    /// big round wall the curve turns back at its sides, and an even step in that angle runs
    /// a long way round the pipe there (0.05 mm off on a mug's handle at a tolerance of 0.01).
    fn split_strays(&self, ts: &[f64], chord_tol: f64, max_angle: f64) -> Vec<f64> {
        let mut out = vec![ts[0]];
        let mut a = (ts[0], self.eval(ts[0]));
        for &t in &ts[1..] {
            let mut todo = vec![(t, self.eval(t), 0)];
            while let Some((tb, pb, depth)) = todo.pop() {
                let tm = 0.5 * (a.0 + tb);
                let pm = self.eval(tm);
                let (d, e, f) = (pb - a.1, pm - a.1, pb - pm);
                let len = d.length();
                // How far the middle lies off the chord, and the turn from one half to the other
                // (half of the whole step's).
                let off = if len > 0.0 { d.cross(e).length() / len } else { e.length() };
                let turn = e.cross(f).length().atan2(e.dot(f));
                if depth < 24 && (off > chord_tol || (2.0 * turn > max_angle && len > 1e-3)) {
                    todo.push((tb, pb, depth + 1));
                    todo.push((tm, pm, depth + 1));
                } else {
                    out.push(tb);
                    a = (tb, pb);
                }
            }
        }
        out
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
            // Sampled on a stack buffer, then each non-endpoint extreme refined by golden-section.
            let n = (((t1 - t0).abs() * 12.0).ceil() as usize).clamp(16, 64);
            let mut ts = [0.0f64; 65];
            let mut ps = [Vec3::ZERO; 65];
            let dt = (t1 - t0) / n as f64;
            ts[0] = t0;
            ps[0] = a;
            ts[n] = t1;
            ps[n] = b;
            for k in 1..n {
                let t = t0 + dt * k as f64;
                ts[k] = t;
                let p = self.eval(t);
                ps[k] = p;
                lo = lo.min(p);
                hi = hi.max(p);
            }
            let dir = if t1 >= t0 { 1.0 } else { -1.0 };
            let mut d_start: Option<Vec3> = None;
            let mut d_end: Option<Vec3> = None;
            const G: f64 = 0.618_033_988_749_894_9;
            for axis in 0..3 {
                if hi[axis] - lo[axis] <= 1e-14 {
                    continue;
                }
                for sign in [1.0, -1.0] {
                    let mut best_k = 0usize;
                    let mut best_v = sign * ps[0][axis];
                    for k in 1..=n {
                        let v = sign * ps[k][axis];
                        if v > best_v {
                            best_v = v;
                            best_k = k;
                        }
                    }
                    // If the sampled extremum is at an endpoint and the curve moves strictly
                    // inward from it (both by derivative and at the half-step), skip search.
                    if best_k == 0 {
                        let d0 = *d_start.get_or_insert_with(|| self.deriv(t0));
                        if sign * d0[axis] * dir <= 0.0 && sign * self.eval(0.5 * (ts[0] + ts[1]))[axis] <= best_v {
                            continue;
                        }
                    } else if best_k == n {
                        let d1 = *d_end.get_or_insert_with(|| self.deriv(t1));
                        if sign * d1[axis] * dir >= 0.0 && sign * self.eval(0.5 * (ts[n - 1] + ts[n]))[axis] <= best_v {
                            continue;
                        }
                    }
                    let f = |t: f64| sign * self.eval(t)[axis];
                    let (mut a, mut b) = (ts[best_k.saturating_sub(1)], ts[(best_k + 1).min(n)]);
                    let (mut c, mut d) = (b - G * (b - a), a + G * (b - a));
                    let (mut fc, mut fd) = (f(c), f(d));
                    // 42 golden-section steps shrink the bracket by ~1.7e-9 (machine precision in f near a smooth extremum).
                    for _ in 0..42 {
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
                    lo = lo.min(p);
                    hi = hi.max(p);
                }
            }
            let _ = v3;
            return (lo, hi);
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
#[inline(always)]
fn poly_eval(c: &[f64], x: f64) -> f64 {
    match c.len() {
        0 => 0.0,
        1 => c[0],
        2 => c[1] * x + c[0],
        3 => (c[2] * x + c[1]) * x + c[0],
        4 => ((c[3] * x + c[2]) * x + c[1]) * x + c[0],
        5 => (((c[4] * x + c[3]) * x + c[2]) * x + c[1]) * x + c[0],
        _ => c.iter().rev().fold(0.0, |acc, &k| acc * x + k),
    }
}

/// Real roots of the polynomial c (lowest power first) in [lo, hi], sorted: split at the
/// roots of its derivative into monotone pieces, then bisect and polish with Newton.
pub fn real_roots(c: &[f64], lo: f64, hi: f64) -> Vec<f64> {
    if c.len() <= SMALL {
        let mut out = Small::default();
        small_roots(c, lo, hi, &mut out);
        return out.v[..out.n].to_vec();
    }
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
    let mut out: Vec<f64> = Vec::new();
    for w in cuts.windows(2) {
        if let Some(x) = monotone_root(c, w[0], w[1], out.last().copied()) {
            out.push(x);
        }
    }
    out
}

/// Polynomials up to this many coefficients are solved without allocating.
const SMALL: usize = 8;

/// Up to SMALL - 1 roots, on the stack.
#[derive(Default)]
struct Small {
    n: usize,
    v: [f64; SMALL],
}

/// `real_roots` for at most SMALL coefficients, the same steps on arrays.
fn small_roots(c: &[f64], lo: f64, hi: f64, out: &mut Small) {
    let mut n = c.len();
    let scale = c.iter().fold(0.0f64, |m, x| m.max(x.abs()));
    while n > 1 && c[n - 1].abs() <= 1e-15 * scale {
        n -= 1;
    }
    let c = &c[..n];
    if n <= 1 {
        return;
    }
    if n == 2 {
        let r = -c[0] / c[1];
        if r >= lo && r <= hi {
            out.v[out.n] = r;
            out.n += 1;
        }
        return;
    }
    if n == 3 {
        // Closed-form quadratic c[2] x^2 + c[1] x + c[0] = 0 (Citardauq for stability).
        let (c0, b, a) = (c[0], c[1], c[2]);
        let disc = b * b - 4.0 * a * c0;
        if disc < 0.0 {
            return;
        }
        if disc == 0.0 {
            let r = -0.5 * b / a;
            if r >= lo && r <= hi {
                out.v[out.n] = r;
                out.n += 1;
            }
            return;
        }
        let sd = disc.sqrt();
        let q = -0.5 * (b + if b >= 0.0 { sd } else { -sd });
        let (mut r0, mut r1) = if q != 0.0 { (q / a, c0 / q) } else { (-sd / (2.0 * a), sd / (2.0 * a)) };
        if r0 > r1 {
            std::mem::swap(&mut r0, &mut r1);
        }
        if r0 >= lo && r0 <= hi {
            out.v[out.n] = r0;
            out.n += 1;
        }
        if r1 >= lo && r1 <= hi && (out.n == 0 || (r1 - out.v[out.n - 1]).abs() > 1e-12 * (1.0 + r1.abs())) {
            out.v[out.n] = r1;
            out.n += 1;
        }
        return;
    }
    if n == 4 {
        // Closed-form depressed cubic c[3] x^3 + c[2] x^2 + c[1] x + c[0] = 0 (Cardano / Viète
        // + Newton polish on the original coefficients), skipping recursive monotone_root calls
        // on well-conditioned cubics (including every cubic derivative of a quartic!).
        let inv = 1.0 / c[3];
        let (d, c1, b) = (c[0] * inv, c[1] * inv, c[2] * inv);
        if b.abs() < 1e6 && c1.abs() < 1e12 && d.abs() < 1e18 {
            let b3 = b / 3.0;
            let p = c1 - b * b3;
            let q = (2.0 * b3 * b3 - c1) * b3 + d;
            let p3 = p / 3.0;
            let disc = 0.25 * q * q + p3 * p3 * p3;
            let mut raw = [0.0f64; 3];
            let nr: usize;
            if disc > 0.0 {
                let sd = disc.sqrt();
                let s = if q >= 0.0 { -0.5 * q - sd } else { -0.5 * q + sd };
                let u = s.cbrt();
                let v = if u != 0.0 { -p3 / u } else { 0.0 };
                raw[0] = u + v - b3;
                nr = 1;
            } else if p >= 0.0 {
                raw[0] = -b3;
                nr = 1;
            } else {
                let m = 2.0 * (-p3).sqrt();
                let cos3 = (3.0 * q / (p * m)).clamp(-1.0, 1.0);
                let th = cos3.acos() / 3.0;
                const T23: f64 = 2.0 * std::f64::consts::PI / 3.0;
                raw[0] = m * (th - T23).cos() - b3;
                raw[1] = m * (th + T23).cos() - b3;
                raw[2] = m * th.cos() - b3;
                if raw[0] > raw[1] {
                    raw.swap(0, 1);
                }
                if raw[1] > raw[2] {
                    raw.swap(1, 2);
                }
                if raw[0] > raw[1] {
                    raw.swap(0, 1);
                }
                nr = 3;
            }
            for &r0 in &raw[..nr] {
                let mut r = r0;
                let margin = 1e-4 * (1.0 + (hi - lo).abs() + r.abs());
                if r < lo - margin || r > hi + margin {
                    continue;
                }
                // Newton polish on the un-normalized polynomial for full machine precision.
                for _ in 0..3 {
                    let (fv, dv) = poly_eval_deriv(c, r);
                    if dv == 0.0 || fv == 0.0 {
                        break;
                    }
                    let step = fv / dv;
                    r -= step;
                    if step.abs() <= 2.0 * f64::EPSILON * r.abs().max(1e-16) {
                        break;
                    }
                }
                if r >= lo && r <= hi && (out.n == 0 || (r - out.v[out.n - 1]).abs() > 1e-12 * (1.0 + r.abs())) {
                    if out.n > 0 && r < out.v[out.n - 1] {
                        let prev = out.v[out.n - 1];
                        out.v[out.n - 1] = r;
                        out.v[out.n] = prev;
                    } else {
                        out.v[out.n] = r;
                    }
                    out.n += 1;
                }
            }
            return;
        }
    }
    let mut d = [0.0; SMALL];
    for i in 1..n {
        d[i - 1] = c[i] * i as f64;
    }
    let d = &d[..n - 1];
    let mut cuts = Small::default();
    cuts.v[0] = lo;
    cuts.n = 1;
    let mut inner = Small::default();
    small_roots(d, lo, hi, &mut inner);
    for &r in &inner.v[..inner.n] {
        cuts.v[cuts.n] = r;
        cuts.n += 1;
    }
    cuts.v[cuts.n] = hi;
    cuts.n += 1;
    for w in cuts.v[..cuts.n].windows(2) {
        let last = if out.n > 0 { Some(out.v[out.n - 1]) } else { None };
        if let Some(x) = monotone_root(c, w[0], w[1], last) {
            out.v[out.n] = x;
            out.n += 1;
        }
    }
}

/// Evaluate `c(x)` and `c'(x)` together in a single Horner pass.
#[inline]
fn poly_eval_deriv(c: &[f64], x: f64) -> (f64, f64) {
    match c.len() {
        0 => (0.0, 0.0),
        1 => (c[0], 0.0),
        2 => (c[1] * x + c[0], c[1]),
        3 => {
            let v1 = c[2] * x + c[1];
            (v1 * x + c[0], c[2] * x + v1)
        }
        4 => {
            let v2 = c[3] * x + c[2];
            let d2 = c[3];
            let v1 = v2 * x + c[1];
            let d1 = d2 * x + v2;
            (v1 * x + c[0], d1 * x + v1)
        }
        5 => {
            let v3 = c[4] * x + c[3];
            let d3 = c[4];
            let v2 = v3 * x + c[2];
            let d2 = d3 * x + v3;
            let v1 = v2 * x + c[1];
            let d1 = d2 * x + v2;
            (v1 * x + c[0], d1 * x + v1)
        }
        n => {
            let mut v = c[n - 1];
            let mut dv = 0.0;
            let mut i = n - 1;
            while i > 0 {
                i -= 1;
                dv = dv * x + v;
                v = v * x + c[i];
            }
            (v, dv)
        }
    }
}

/// The root of c on the piece [w0, w1] where it is monotone, if its ends
/// differ in sign (or the root at w0 itself, unless it repeats `last`).
#[inline]
fn monotone_root(c: &[f64], w0: f64, w1: f64, last: Option<f64>) -> Option<f64> {
    let (mut a, mut b) = (w0, w1);
    let (fa, fb) = (poly_eval(c, a), poly_eval(c, b));
    if fa == 0.0 {
        return last.is_none_or(|l| (l - a).abs() > 1e-12 * (1.0 + a.abs())).then_some(a);
    }
    if (fa < 0.0) == (fb < 0.0) {
        return None;
    }
    let neg = fa < 0.0;
    // Newton kept inside the bracket (the piece is monotone, so the root is its only zero):
    // a step that would leave the bracket, or that shrinks |f| by less than half, is a
    // halving instead. A handful of evaluations where halving down to round-off takes sixty.
    let mut x = {
        let s = a - fa * (b - a) / (fb - fa);
        if s > a && s < b { s } else { 0.5 * (a + b) }
    };
    let mut f_prev = f64::INFINITY;
    let mut converged = false;
    for _ in 0..200 {
        let (fx, dx) = poly_eval_deriv(c, x);
        if fx == 0.0 {
            return Some(x);
        }
        if (fx < 0.0) == neg {
            a = x;
        } else {
            b = x;
        }
        let mid = 0.5 * (a + b);
        if mid <= a || mid >= b {
            break;
        }
        let nx = if dx != 0.0 { x - fx / dx } else { f64::NAN };
        let slow = fx.abs() > 0.5 * f_prev;
        f_prev = fx.abs();
        if nx > a && nx < b && !slow {
            // Converged: the step is down at round-off.
            if (nx - x).abs() <= 4.0 * f64::EPSILON * x.abs().max(1e-6 * (w1 - w0).abs()) {
                x = nx;
                converged = true;
                break;
            }
            x = nx;
        } else {
            x = mid;
        }
    }
    let mut x = if x >= a && x <= b { x } else { 0.5 * (a + b) };
    // Newton polish, kept inside the bracket (at most 1 step when already converged).
    let polish_iters = if converged { 1 } else { 3 };
    for _ in 0..polish_iters {
        let (fx, dx) = poly_eval_deriv(c, x);
        if dx == 0.0 || fx == 0.0 {
            break;
        }
        let step = fx / dx;
        let nx = x - step;
        if nx >= w0 && nx <= w1 {
            x = nx;
            if step.abs() <= 2.0 * f64::EPSILON * x.abs().max(1e-16) {
                break;
            }
        } else {
            break;
        }
    }
    Some(x)
}
