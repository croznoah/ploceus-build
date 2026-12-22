//! The basis functions of a spline's knot vector as plain polynomials, one set per knot span:
//! worked out once when the spline is made, then evaluated with a handful of multiplications,
//! where the recurrence (`nurbs::ders_basis`) divides its way up from degree 0 at every point.
//! Evaluating splines is most of the work of intersecting, blending and meshing their faces.

use crate::nurbs::{MAX_DEG, ders_basis, find_span};
use std::sync::Arc;

/// Basis functions and their first two derivatives at a point: `[k][j]` is the k-th
/// derivative of N_{i-p+j}.
pub type Ders = [[f64; MAX_DEG + 1]; 3];

#[derive(Clone, Debug)]
struct Span {
    t0: f64,
    t1: f64,
    inv: f64,
    /// `c[m][j]`: the coefficient of x^m in N_{i-p+j}, x = (t - t0) / (t1 - t0).
    c: [[f64; 4]; 4],
}

/// See the module notes. Degrees above 3 (rare) keep to the recurrence.
#[derive(Clone, Debug)]
pub struct Basis(Arc<Table>);

#[derive(Debug)]
struct Table {
    p: usize,
    n: usize,
    lo: f64,
    /// Spans per unit of the parameter: where evenly spaced knots put a parameter's span.
    per: f64,
    first: usize,
    last: usize,
    spans: Vec<Span>,
    /// This table's own number, for `KEPT`.
    id: u64,
}

/// A parameter's functions as `at` last found them.
#[derive(Clone, Copy)]
struct Kept {
    id: u64,
    t: u64,
    nd: u8,
    i: u32,
    d: Ders,
}

/// How many `KEPT` holds.
const KEEP: usize = 256;

thread_local! {
    /// The recurrence's last answers on this thread, each in the place its parameter's bits
    /// give. An integral's points along each of its lines, and the points of a surface's
    /// edge, share a parameter: where there is no table of polynomials, dividing through the
    /// recurrence is most of the work of such a point.
    static KEPT: std::cell::RefCell<[Kept; KEEP]> = const { std::cell::RefCell::new([Kept { id: 0, t: 0, nd: 0, i: 0, d: [[0.0; MAX_DEG + 1]; 3] }; KEEP]) };
}

/// Worked out from the knots, which are compared themselves.
impl PartialEq for Basis {
    fn eq(&self, _: &Basis) -> bool {
        true
    }
}

impl Basis {
    /// For `n` control points of degree `p`.
    pub fn new(p: usize, knots: &[f64], n: usize) -> Basis {
        // (From 1: 0 marks an empty place in `KEPT`.)
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
        let (lo, hi) = (knots[p], knots[n]);
        let spans = if (1..=3).contains(&p) { (p..n).map(|i| span(p, knots, i)).collect() } else { Vec::new() };
        Basis(Arc::new(Table { p, n, lo, per: if hi > lo { (n - p) as f64 / (hi - lo) } else { 0.0 }, first: find_span(p, knots, n, lo), last: find_span(p, knots, n, hi), spans, id: NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed) }))
    }

    /// The span of `t` and the functions there, with derivatives up to `ND` (higher ones are
    /// not to be read). `knots` is the vector this was made for.
    #[inline(always)]
    pub fn at<const ND: usize>(&self, t: f64, knots: &[f64]) -> (usize, Ders) {
        let b = &*self.0;
        if b.spans.is_empty() {
            // (Points asked for with first derivatives alone are those that come along lines.)
            if ND == 1 {
                return b.recurred::<ND>(t, knots);
            }
            let i = find_span(b.p, knots, b.n, t);
            return (i, ders_basis(i, t, b.p, ND, knots));
        }
        let i = b.span_of(t, knots);
        let s = &b.spans[i - b.p];
        let x = (t - s.t0) * s.inv;
        let mut d: Ders = [[0.0; MAX_DEG + 1]; 3];
        let c = &s.c;
        for j in 0..4 {
            d[0][j] = ((c[3][j] * x + c[2][j]) * x + c[1][j]) * x + c[0][j];
        }
        if ND >= 1 {
            for j in 0..4 {
                d[1][j] = ((3.0 * c[3][j] * x + 2.0 * c[2][j]) * x + c[1][j]) * s.inv;
            }
        }
        if ND >= 2 {
            let inv2 = s.inv * s.inv;
            for j in 0..4 {
                d[2][j] = (6.0 * c[3][j] * x + 2.0 * c[2][j]) * inv2;
            }
        }
        (i, d)
    }
}

impl Table {
    /// By the recurrence, or as it was found before (`KEPT`).
    fn recurred<const ND: usize>(&self, t: f64, knots: &[f64]) -> (usize, Ders) {
        let bits = t.to_bits();
        let at = ((bits ^ self.id.rotate_left(32)).wrapping_mul(0x9e37_79b9_7f4a_7c15) >> 56) as usize % KEEP;
        KEPT.with_borrow_mut(|kept| {
            let k = &mut kept[at];
            if k.id == self.id && k.t == bits && k.nd as usize >= ND {
                return (k.i as usize, k.d);
            }
            let i = find_span(self.p, knots, self.n, t);
            let d = ders_basis(i, t, self.p, ND, knots);
            *k = Kept { id: self.id, t: bits, nd: ND as u8, i: i as u32, d };
            (i, d)
        })
    }

    /// As `find_span`, trying first where evenly spaced knots would put it.
    #[inline(always)]
    fn span_of(&self, t: f64, knots: &[f64]) -> usize {
        let g = (((t - self.lo) * self.per) as usize).min(self.spans.len() - 1);
        let s = &self.spans[g];
        if t > s.t0 && t < s.t1 {
            return g + self.p;
        }
        self.span_slow(t, knots)
    }

    fn span_slow(&self, t: f64, knots: &[f64]) -> usize {
        if t <= self.lo {
            self.first
        } else if t >= knots[self.n] {
            self.last
        } else {
            find_span(self.p, knots, self.n, t)
        }
    }
}

/// The recurrence (as in `ders_basis`) on polynomials in x instead of at one point.
fn span(p: usize, knots: &[f64], i: usize) -> Span {
    let (t0, t1) = (knots[i], knots[i + 1]);
    let h = t1 - t0;
    let mut s = Span { t0, t1, inv: if h > 0.0 { 1.0 / h } else { 0.0 }, c: [[0.0; 4]; 4] };
    if h <= 0.0 {
        return s;
    }
    // q * (a + b x)
    let times = |q: [f64; 4], a: f64, b: f64| [q[0] * a, q[1] * a + q[0] * b, q[2] * a + q[1] * b, q[3] * a + q[2] * b];
    let add = |q: [f64; 4], r: [f64; 4]| [q[0] + r[0], q[1] + r[1], q[2] + r[2], q[3] + r[3]];
    let mut n = [[0.0; 4]; 4];
    n[0][0] = 1.0;
    for j in 1..=p {
        let mut saved = [0.0; 4];
        for r in 0..j {
            // right(r + 1) = knots[i + r + 1] - t, left(j - r) = t - knots[i + 1 - j + r].
            let (kr, kl) = (knots[i + r + 1], knots[i + 1 + r - j]);
            let w = kr - kl;
            let temp = if w != 0.0 { n[r].map(|x| x / w) } else { [0.0; 4] };
            n[r] = add(saved, times(temp, kr - t0, -h));
            saved = times(temp, t0 - kl, h);
        }
        n[j] = saved;
    }
    for m in 0..4 {
        for j in 0..=p {
            s.c[m][j] = n[j][m];
        }
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Against the recurrence, inside, at and past the ends of the domain, on clamped, uneven,
    /// repeated and unclamped (periodic) knots.
    #[test]
    fn agrees_with_the_recurrence() {
        let sets: Vec<(usize, Vec<f64>)> = vec![
            (1, vec![0.0, 0.0, 0.4, 1.0, 1.0]),
            (2, vec![0.0, 0.0, 0.0, 0.1, 0.1, 5.0, 7.0, 7.0, 7.0]),
            (3, vec![0.0, 0.0, 0.0, 0.0, 0.3, 0.3, 0.7, 40.0, 41.0, 41.0, 41.0, 41.0]),
            (3, (0..14).map(|k| k as f64 * 0.37 - 1.0).collect()),
            (3, vec![2.0, 2.0, 2.0, 2.0, 2.0, 3.0, 3.0, 3.0, 3.0, 3.0]),
            (5, vec![0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.5, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0]),
        ];
        for (p, k) in sets {
            let n = k.len() - p - 1;
            let b = Basis::new(p, &k, n);
            let (lo, hi) = (k[p], k[n]);
            let mut ts: Vec<f64> = (-3..=203).map(|i| lo + (hi - lo) * i as f64 / 200.0).collect();
            ts.extend(&k[p..=n]);
            for t in ts {
                let i = find_span(p, &k, n, t);
                let want = ders_basis(i, t, p, 2, &k);
                let (j, got) = b.at::<2>(t, &k);
                assert_eq!(i, j, "span of {t} in {k:?}");
                for d in 0..3 {
                    let size: f64 = want[d].iter().map(|x| x.abs()).sum::<f64>().max(1.0);
                    for q in 0..=p {
                        assert!((want[d][q] - got[d][q]).abs() <= 1e-13 * size, "degree {p} at {t}, derivative {d}: {} for {}", got[d][q], want[d][q]);
                    }
                }
            }
        }
    }

    /// Functions kept from before (`KEPT`) are those of the same knots and parameter, to the
    /// bit: two knot vectors asked in turn, more parameters than there are places, twice over.
    #[test]
    fn kept_functions_are_the_recurrences() {
        let ks = [0.5, 0.3].map(|x| vec![0.0, 0.0, 0.0, 0.0, 0.0, 0.0, x, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0]);
        let bs = [Basis::new(5, &ks[0], 7), Basis::new(5, &ks[1], 7)];
        for q in 0..4000 {
            let t = (q % 1000) as f64 / 1000.0;
            for _ in 0..2 {
                for (k, b) in ks.iter().zip(&bs) {
                    let i = find_span(5, k, 7, t);
                    let (j, got) = b.at::<1>(t, k);
                    assert_eq!((i, ders_basis(i, t, 5, 1, k)), (j, got));
                }
            }
        }
    }
}
