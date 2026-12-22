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
struct Span<const K: usize> {
    t0: f64,
    t1: f64,
    inv: f64,
    /// `c[m][j]`: the coefficient of x^m in N_{i-p+j}, x = (t - t0) / (t1 - t0).
    c: [[f64; K]; K],
}

#[derive(Debug)]
enum Spans {
    /// Degrees 1..=3: compact 4x4 coefficient table per span.
    Deg3(Vec<Span<4>>),
    /// Degrees 4..=5: 6x6 coefficient table per span (eliminates division-heavy recurrence).
    Deg5(Vec<Span<6>>),
    /// Degrees above 5 (rare): keep to the recurrence.
    None,
}

/// See the module notes. Degrees above 5 (rare) keep to the recurrence.
#[derive(Clone, Debug)]
pub struct Basis(Arc<Table>);

const LUT_BUCKETS: usize = 256;

#[derive(Debug)]
struct Table {
    p: usize,
    n: usize,
    lo: f64,
    hi: f64,
    /// `n_spans / (hi - lo)` when all interior knot steps are equal (non-zero => direct O(1)
    /// span arithmetic with no LUT memory load); `0.0` for non-uniform knot vectors.
    uniform_inv: f64,
    /// LUT buckets per unit of the parameter (direct O(1) span lookup for non-uniform knots).
    lut_scale: f64,
    /// For non-uniform multi-span knot vectors, bucket `b`'s span index is in
    /// `lut[b]..=lut[b + 1]` (offset by `p`). Boxed and omitted when 1-span or uniform so
    /// `Table` fits in ~80 bytes instead of ~584 bytes.
    lut: Option<Box<[u16; LUT_BUCKETS + 1]>>,
    first: usize,
    last: usize,
    spans: Spans,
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
        let spans = match p {
            1..=3 => Spans::Deg3((p..n).map(|i| span::<4>(p, knots, i)).collect()),
            4..=5 => Spans::Deg5((p..n).map(|i| span::<6>(p, knots, i)).collect()),
            _ => Spans::None,
        };
        let n_spans = n - p;
        let first = find_span(p, knots, n, lo);
        let last = find_span(p, knots, n, hi);
        let uniform_inv = if first != last && n_spans > 1 && hi > lo {
            let step = (hi - lo) / n_spans as f64;
            let tol = 1e-11 * step;
            let ok = (0..=n_spans).all(|k| (knots[p + k] - (lo + k as f64 * step)).abs() <= tol);
            if ok { n_spans as f64 / (hi - lo) } else { 0.0 }
        } else {
            0.0
        };
        let lut_scale = if hi > lo { LUT_BUCKETS as f64 / (hi - lo) } else { 0.0 };
        let lut = if first != last && uniform_inv == 0.0 && n_spans > 0 && n_spans <= u16::MAX as usize && hi > lo {
            let mut arr = Box::new([0u16; LUT_BUCKETS + 1]);
            let mut g = 0usize;
            for b in 0..LUT_BUCKETS {
                let tb = lo + (hi - lo) * (b as f64 / LUT_BUCKETS as f64);
                while g + 1 < n_spans && knots[p + g + 1] <= tb {
                    g += 1;
                }
                arr[b] = g as u16;
            }
            arr[LUT_BUCKETS] = (n_spans - 1) as u16;
            Some(arr)
        } else {
            None
        };
        Basis(Arc::new(Table { p, n, lo, hi, uniform_inv, lut_scale, lut, first, last, spans, id: NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed) }))
    }

    /// The span of `t` and the functions there, with derivatives up to `ND` (higher ones are
    /// not to be read). `knots` is the vector this was made for.
    #[inline(always)]
    pub fn at<const ND: usize>(&self, t: f64, knots: &[f64]) -> (usize, Ders) {
        let b = &*self.0;
        match &b.spans {
            Spans::Deg3(spans) => {
                let i = b.span_of_in(t, knots, spans);
                (i, eval_span3::<ND>(&spans[i - b.p], t))
            }
            Spans::Deg5(spans) => {
                let i = b.span_of_in(t, knots, spans);
                (i, eval_span5::<ND>(&spans[i - b.p], t))
            }
            Spans::None => {
                if ND == 1 {
                    return b.recurred::<ND>(t, knots);
                }
                let i = find_span(b.p, knots, b.n, t);
                (i, ders_basis(i, t, b.p, ND, knots))
            }
        }
    }

    /// Basis functions and derivatives up to `ND` at `t`, when its knot span `i` is already known.
    #[inline(always)]
    pub fn at_in_span<const ND: usize>(&self, i: usize, t: f64, knots: &[f64]) -> Ders {
        let b = &*self.0;
        match &b.spans {
            Spans::Deg3(spans) => eval_span3::<ND>(&spans[i - b.p], t),
            Spans::Deg5(spans) => eval_span5::<ND>(&spans[i - b.p], t),
            Spans::None => ders_basis(i, t, b.p, ND, knots),
        }
    }
}

#[inline(always)]
fn eval_span3<const ND: usize>(s: &Span<4>, t: f64) -> Ders {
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
    d
}

#[inline(always)]
fn eval_span5<const ND: usize>(s: &Span<6>, t: f64) -> Ders {
    let x = (t - s.t0) * s.inv;
    let mut d: Ders = [[0.0; MAX_DEG + 1]; 3];
    let c = &s.c;
    for j in 0..6 {
        d[0][j] = ((((c[5][j] * x + c[4][j]) * x + c[3][j]) * x + c[2][j]) * x + c[1][j]) * x + c[0][j];
    }
    if ND >= 1 {
        for j in 0..6 {
            d[1][j] = ((((5.0 * c[5][j] * x + 4.0 * c[4][j]) * x + 3.0 * c[3][j]) * x + 2.0 * c[2][j]) * x + c[1][j]) * s.inv;
        }
    }
    if ND >= 2 {
        let inv2 = s.inv * s.inv;
        for j in 0..6 {
            d[2][j] = (((20.0 * c[5][j] * x + 12.0 * c[4][j]) * x + 6.0 * c[3][j]) * x + 2.0 * c[2][j]) * inv2;
        }
    }
    d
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

    /// Direct O(1) span lookup: single-span instant return, direct arithmetic for uniform
    /// knot vectors (no LUT touch), or 256-bucket LUT for non-uniform knot vectors.
    #[inline(always)]
    fn span_of_in<const K: usize>(&self, t: f64, knots: &[f64], spans: &[Span<K>]) -> usize {
        if self.first == self.last {
            return self.first;
        }
        if self.uniform_inv > 0.0 {
            if t <= self.lo {
                return self.first;
            }
            if t >= self.hi {
                return self.last;
            }
            let n = spans.len();
            let g = (((t - self.lo) * self.uniform_inv) as usize).min(n - 1);
            let s = &spans[g];
            if t >= s.t0 && t < s.t1 {
                return g + self.p;
            }
            if g + 1 < n {
                let s1 = &spans[g + 1];
                if t >= s1.t0 && t < s1.t1 {
                    return g + 1 + self.p;
                }
            }
            if g > 0 {
                let s0 = &spans[g - 1];
                if t >= s0.t0 && t < s0.t1 {
                    return g - 1 + self.p;
                }
            }
            return self.span_slow_in(t, knots, spans);
        }
        if let Some(lut) = &self.lut {
            let b = (((t - self.lo) * self.lut_scale) as usize).min(LUT_BUCKETS - 1);
            let g = lut[b] as usize;
            let s = &spans[g];
            if t >= s.t0 && t < s.t1 {
                return g + self.p;
            }
            if t >= self.hi {
                return self.last;
            }
            let g1 = lut[b + 1] as usize;
            if g1 != g {
                let s1 = &spans[g1];
                if t >= s1.t0 && t < s1.t1 {
                    return g1 + self.p;
                }
            }
        }
        self.span_slow_in(t, knots, spans)
    }

    #[cold]
    #[inline(never)]
    fn span_slow_in<const K: usize>(&self, t: f64, knots: &[f64], spans: &[Span<K>]) -> usize {
        if t <= self.lo {
            return self.first;
        }
        if t >= self.hi {
            return self.last;
        }
        if let Some(lut) = &self.lut {
            let b = (((t - self.lo) * self.lut_scale) as usize).min(LUT_BUCKETS - 1);
            let mut lo = lut[b] as usize;
            let mut hi = lut[b + 1] as usize;
            if hi - lo <= 6 {
                for i in lo..=hi {
                    let s = &spans[i];
                    if t >= s.t0 && t < s.t1 {
                        return i + self.p;
                    }
                }
            } else {
                while lo <= hi {
                    let mid = (lo + hi) >> 1;
                    let s = &spans[mid];
                    if t < s.t0 {
                        if mid == 0 {
                            break;
                        }
                        hi = mid - 1;
                    } else if t >= s.t1 {
                        lo = mid + 1;
                    } else {
                        return mid + self.p;
                    }
                }
            }
        }
        find_span(self.p, knots, self.n, t)
    }
}

/// The recurrence (as in `ders_basis`) on polynomials in x instead of at one point.
fn span<const K: usize>(p: usize, knots: &[f64], i: usize) -> Span<K> {
    let (t0, t1) = (knots[i], knots[i + 1]);
    let h = t1 - t0;
    let mut s = Span { t0, t1, inv: if h > 0.0 { 1.0 / h } else { 0.0 }, c: [[0.0; K]; K] };
    if h <= 0.0 {
        return s;
    }
    // q * (a + b x)
    let times = |q: [f64; K], a: f64, b: f64| {
        let mut out = [0.0; K];
        out[0] = q[0] * a;
        for m in 1..K {
            out[m] = q[m] * a + q[m - 1] * b;
        }
        out
    };
    let add = |q: [f64; K], r: [f64; K]| {
        let mut out = [0.0; K];
        for m in 0..K {
            out[m] = q[m] + r[m];
        }
        out
    };
    let mut n = [[0.0; K]; K];
    n[0][0] = 1.0;
    for j in 1..=p {
        let mut saved = [0.0; K];
        for r in 0..j {
            // right(r + 1) = knots[i + r + 1] - t, left(j - r) = t - knots[i + 1 - j + r].
            let (kr, kl) = (knots[i + r + 1], knots[i + 1 + r - j]);
            let w = kr - kl;
            let temp = if w != 0.0 { n[r].map(|x| x / w) } else { [0.0; K] };
            n[r] = add(saved, times(temp, kr - t0, -h));
            saved = times(temp, t0 - kl, h);
        }
        n[j] = saved;
    }
    for m in 0..K {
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
        let ks = [0.5, 0.3].map(|x| vec![0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, x, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0]);
        let bs = [Basis::new(6, &ks[0], 8), Basis::new(6, &ks[1], 8)];
        for q in 0..4000 {
            let t = (q % 1000) as f64 / 1000.0;
            for _ in 0..2 {
                for (k, b) in ks.iter().zip(&bs) {
                    let i = find_span(6, k, 8, t);
                    let (j, got) = b.at::<1>(t, k);
                    assert_eq!((i, ders_basis(i, t, 6, 1, k)), (j, got));
                }
            }
        }
    }
}
