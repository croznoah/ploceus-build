//! The in-circle determinant's exact sign by integer arithmetic.
//!
//! A finite `f64` is an integer times a power of two. Scaled by the smallest such power among
//! the eight coordinates, all of them are integers, and so is the determinant
//!
//! ```text
//! | adx  ady  adx² + ady² |
//! | bdx  bdy  bdx² + bdy² |      adx = ax - dx, ...
//! | cdx  cdy  cdx² + cdy² |
//! ```
//!
//! whose sign is the answer. With differences below 2^62 it fits 256 bits; below 2^125, 512.
//! Coordinates that span more binary digits than that are left to the adaptive stages.

/// A finite, nonzero `f64` as (odd-or-full integer `m`, exponent `e`): the value is `m` × 2^`e`,
/// `m` < 2^53 with its low zero bits shifted out. `None` for zero.
#[inline(always)]
fn parts(x: f64) -> Option<(u64, i32, bool)> {
    let bits = x.to_bits();
    let neg = bits >> 63 != 0;
    let exp = ((bits >> 52) & 0x7ff) as i32;
    let frac = bits & ((1u64 << 52) - 1);
    let (m, e) = if exp == 0 { (frac, -1074) } else { (frac | (1u64 << 52), exp - 1075) };
    if m == 0 {
        return None;
    }
    let tz = m.trailing_zeros();
    Some((m >> tz, e + tz as i32, neg))
}

/// The sign (-1, 0, 1) of the in-circle determinant of `a`, `b`, `c` against `d`, exactly, or
/// `None` when the coordinates (all finite) span too many binary digits.
#[inline]
pub(crate) fn incircle_sign(c: &[f64; 8]) -> Option<f64> {
    // The smallest unit among the coordinates, and how far the largest reaches above it.
    let mut unit = i32::MAX;
    let mut top = i32::MIN;
    let mut p = [(0u64, 0i32, false); 8];
    if c.iter().any(|x| !x.is_finite()) {
        return None;
    }
    for k in 0..8 {
        if let Some((m, e, neg)) = parts(c[k]) {
            p[k] = (m, e, neg);
            unit = unit.min(e);
            top = top.max(e + (64 - m.leading_zeros()) as i32);
        }
    }
    if unit == i32::MAX {
        return Some(0.0);
    }
    // Every coordinate below 2^125 units: differences below 2^126 fit an i128.
    if top - unit > 125 {
        return None;
    }
    let mut v = [0i128; 8];
    for k in 0..8 {
        let (m, e, neg) = p[k];
        if m != 0 {
            let x = (m as i128) << (e - unit);
            v[k] = if neg { -x } else { x };
        }
    }
    let (adx, ady) = (v[0] - v[6], v[1] - v[7]);
    let (bdx, bdy) = (v[2] - v[6], v[3] - v[7]);
    let (cdx, cdy) = (v[4] - v[6], v[5] - v[7]);
    const SMALL: u128 = 1 << 62;
    let small = |x: i128| x.unsigned_abs() < SMALL;
    if small(adx) && small(ady) && small(bdx) && small(bdy) && small(cdx) && small(cdy) {
        // Products below 2^124, their sums and differences below 2^125: i128. The three terms
        // below 2^250 each, their sum below 2^252: 256 bits, two's complement.
        let bc = bdx * cdy - cdx * bdy;
        let ca = cdx * ady - adx * cdy;
        let ab = adx * bdy - bdx * ady;
        let al = (adx * adx + ady * ady) as u128;
        let bl = (bdx * bdx + bdy * bdy) as u128;
        let cl = (cdx * cdx + cdy * cdy) as u128;
        let mut sum = (0u128, 0u128); // (low, high)
        for (lift, minor) in [(al, bc), (bl, ca), (cl, ab)] {
            let (lo, hi) = mul_128(lift, minor.unsigned_abs());
            let (lo, hi) = if minor < 0 { neg_256(lo, hi) } else { (lo, hi) };
            let (l, carry) = sum.0.overflowing_add(lo);
            sum = (l, sum.1.wrapping_add(hi).wrapping_add(carry as u128));
        }
        return Some(if (sum.1 as i128) < 0 {
            -1.0
        } else if sum.0 == 0 && sum.1 == 0 {
            0.0
        } else {
            1.0
        });
    }
    // Differences below 2^126: products below 2^252, lifts and minors below 2^253, terms
    // below 2^506, their sum below 2^508: 512 bits, two's complement.
    let prod = |x: i128, y: i128| -> (U256, bool) { (U256::mul(x.unsigned_abs(), y.unsigned_abs()), (x < 0) != (y < 0)) };
    let minor = |p: (U256, bool), q: (U256, bool)| -> (U256, bool) {
        // p - q, as magnitude and sign.
        match (p.1, q.1) {
            (false, true) => (p.0.add(&q.0), false),
            (true, false) => (p.0.add(&q.0), true),
            (ps, _) => {
                if p.0.ge(&q.0) {
                    (p.0.sub(&q.0), ps)
                } else {
                    (q.0.sub(&p.0), !ps)
                }
            }
        }
    };
    let lift = |x: i128, y: i128| -> U256 { U256::mul(x.unsigned_abs(), x.unsigned_abs()).add(&U256::mul(y.unsigned_abs(), y.unsigned_abs())) };
    let bc = minor(prod(bdx, cdy), prod(cdx, bdy));
    let ca = minor(prod(cdx, ady), prod(adx, cdy));
    let ab = minor(prod(adx, bdy), prod(bdx, ady));
    let mut sum = [0u64; 8];
    for (l, (m, neg)) in [(lift(adx, ady), bc), (lift(bdx, bdy), ca), (lift(cdx, cdy), ab)] {
        let mut t = l.mul_wide(&m);
        if neg {
            negate(&mut t);
        }
        let mut carry = 0u64;
        for k in 0..8 {
            let (s, c1) = sum[k].overflowing_add(t[k]);
            let (s, c2) = s.overflowing_add(carry);
            sum[k] = s;
            carry = (c1 | c2) as u64;
        }
    }
    Some(if (sum[7] as i64) < 0 {
        -1.0
    } else if sum.iter().all(|&x| x == 0) {
        0.0
    } else {
        1.0
    })
}

/// `a` × `b` as (low, high) halves of the 256-bit product.
#[inline(always)]
fn mul_128(a: u128, b: u128) -> (u128, u128) {
    const M: u128 = (1 << 64) - 1;
    let (a0, a1, b0, b1) = (a & M, a >> 64, b & M, b >> 64);
    let (p00, p01, p10, p11) = (a0 * b0, a0 * b1, a1 * b0, a1 * b1);
    let mid = (p00 >> 64) + (p01 & M) + (p10 & M);
    ((p00 & M) | (mid << 64), p11 + (p01 >> 64) + (p10 >> 64) + (mid >> 64))
}

/// Minus a 256-bit number given as (low, high), in two's complement.
#[inline(always)]
fn neg_256(lo: u128, hi: u128) -> (u128, u128) {
    let (l, carry) = (!lo).overflowing_add(1);
    (l, (!hi).wrapping_add(carry as u128))
}

/// Minus a 512-bit number, in two's complement.
#[inline(always)]
fn negate(t: &mut [u64; 8]) {
    let mut carry = true;
    for x in t.iter_mut() {
        let (s, c) = (!*x).overflowing_add(carry as u64);
        *x = s;
        carry = c;
    }
}

/// An unsigned 256-bit integer, least significant word first.
#[derive(Clone, Copy)]
struct U256([u64; 4]);

impl U256 {
    #[inline(always)]
    fn mul(a: u128, b: u128) -> U256 {
        let (lo, hi) = mul_128(a, b);
        U256([lo as u64, (lo >> 64) as u64, hi as u64, (hi >> 64) as u64])
    }
    /// The sum (callers keep it below 2^256).
    #[inline(always)]
    fn add(&self, o: &U256) -> U256 {
        let mut r = [0u64; 4];
        let mut carry = 0u64;
        for k in 0..4 {
            let (s, c1) = self.0[k].overflowing_add(o.0[k]);
            let (s, c2) = s.overflowing_add(carry);
            r[k] = s;
            carry = (c1 | c2) as u64;
        }
        U256(r)
    }
    /// The difference, for `self` >= `o`.
    #[inline(always)]
    fn sub(&self, o: &U256) -> U256 {
        let mut r = [0u64; 4];
        let mut borrow = 0u64;
        for k in 0..4 {
            let (s, b1) = self.0[k].overflowing_sub(o.0[k]);
            let (s, b2) = s.overflowing_sub(borrow);
            r[k] = s;
            borrow = (b1 | b2) as u64;
        }
        U256(r)
    }
    #[inline(always)]
    fn ge(&self, o: &U256) -> bool {
        for k in (0..4).rev() {
            if self.0[k] != o.0[k] {
                return self.0[k] > o.0[k];
            }
        }
        true
    }
    /// The 512-bit product, least significant word first.
    #[inline(always)]
    fn mul_wide(&self, o: &U256) -> [u64; 8] {
        let mut r = [0u64; 8];
        for i in 0..4 {
            let mut carry = 0u128;
            for j in 0..4 {
                let t = (self.0[i] as u128) * (o.0[j] as u128) + (r[i + j] as u128) + carry;
                r[i + j] = t as u64;
                carry = t >> 64;
            }
            r[i + 4] = carry as u64;
        }
        r
    }
}
