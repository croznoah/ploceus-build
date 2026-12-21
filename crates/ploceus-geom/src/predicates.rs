//! Exact signs for decisions that set topology (which side of a line a point is on), in the
//! style of Shewchuk's adaptive predicates and CGAL's filtered kernels: the determinant in
//! plain floating point when its error bound shows the sign is certain (almost always), else
//! the exact value as a sum of non-overlapping doubles (an expansion), whose sign is that of
//! its largest part. The answer never depends on round-off.

/// a + b exactly, as (rounded sum, error).
#[inline]
fn two_sum(a: f64, b: f64) -> (f64, f64) {
    let x = a + b;
    let bv = x - a;
    let av = x - bv;
    (x, (a - av) + (b - bv))
}

/// Dekker's split of a double into two halves of 26 bits each.
#[inline]
fn split(a: f64) -> (f64, f64) {
    const SPLITTER: f64 = 134_217_729.0; // 2^27 + 1
    let c = SPLITTER * a;
    let hi = c - (c - a);
    (hi, a - hi)
}

/// a * b exactly, as (rounded product, error).
#[inline]
fn two_product(a: f64, b: f64) -> (f64, f64) {
    let x = a * b;
    let (ah, al) = split(a);
    let (bh, bl) = split(b);
    let err = x - ah * bh - al * bh - ah * bl;
    (x, al * bl - err)
}

/// `e` (a non-overlapping expansion, smallest part first) plus `b`, exactly (Shewchuk's
/// GROW-EXPANSION with zeros dropped).
fn grow(e: &mut Vec<f64>, b: f64) {
    let mut q = b;
    let mut out = Vec::with_capacity(e.len() + 1);
    for &x in e.iter() {
        let (s, err) = two_sum(q, x);
        if err != 0.0 {
            out.push(err);
        }
        q = s;
    }
    if q != 0.0 {
        out.push(q);
    }
    *e = out;
}

/// The sign of the orientation determinant of (a, b, c): +1 when c lies to the left of the
/// line from a to b (the three turn counter-clockwise), -1 to the right, 0 exactly on it.
pub fn orient2d(a: crate::Vec2, b: crate::Vec2, c: crate::Vec2) -> i8 {
    let l = (a.x - c.x) * (b.y - c.y);
    let r = (a.y - c.y) * (b.x - c.x);
    let det = l - r;
    // Shewchuk's first error bound (ccwerrboundA = (3 + 16 eps) eps).
    const EPS: f64 = f64::EPSILON * 0.5;
    const BOUND: f64 = (3.0 + 16.0 * EPS) * EPS;
    let bound = BOUND * (l.abs() + r.abs());
    if det > bound {
        return 1;
    }
    if -det > bound {
        return -1;
    }
    // Exact: ax by - ax cy - ay bx + ay cx + bx cy - by cx, each product split exactly.
    let mut e: Vec<f64> = Vec::with_capacity(12);
    for (p, q) in [(a.x, b.y), (-a.x, c.y), (-a.y, b.x), (a.y, c.x), (b.x, c.y), (-b.y, c.x)] {
        let (x, y) = two_product(p, q);
        grow(&mut e, y);
        grow(&mut e, x);
    }
    match e.last() {
        Some(&x) if x > 0.0 => 1,
        Some(&x) if x < 0.0 => -1,
        _ => 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::v2;

    #[test]
    fn plain_cases() {
        assert_eq!(orient2d(v2(0.0, 0.0), v2(1.0, 0.0), v2(0.0, 1.0)), 1);
        assert_eq!(orient2d(v2(0.0, 0.0), v2(1.0, 0.0), v2(0.0, -1.0)), -1);
        assert_eq!(orient2d(v2(0.0, 0.0), v2(1.0, 1.0), v2(2.0, 2.0)), 0);
    }

    /// Points on a line through two doubles, a hair off it in the last bits: the plain
    /// determinant gets the sign wrong or calls them collinear; the exact one does not.
    #[test]
    fn near_degenerate_cases_are_exact() {
        let (a, b) = (v2(0.5, 0.5), v2(12.0, 12.0));
        // On the line exactly (y = x).
        for k in 0..64 {
            let x = 0.5 + k as f64 * 0.1;
            assert_eq!(orient2d(a, b, v2(x, x)), 0, "{x}");
        }
        // One unit in the last place above and below: left and right of the line.
        for k in 1..64 {
            let x = 0.5 + k as f64 * 0.17;
            let up = f64::from_bits(x.to_bits() + 1);
            let down = f64::from_bits(x.to_bits() - 1);
            assert_eq!(orient2d(a, b, v2(x, up)), 1, "{x}");
            assert_eq!(orient2d(a, b, v2(x, down)), -1, "{x}");
        }
        // Shewchuk's classic: a grid of points near (0.5, 0.5) against a long line.
        let (p, q) = (v2(12.0, 12.0), v2(24.0, 24.0));
        for i in 0..32 {
            for j in 0..32 {
                let c = v2(f64::from_bits(0.5f64.to_bits() + i), f64::from_bits(0.5f64.to_bits() + j));
                let want = (j as i64 - i as i64).signum() as i8;
                assert_eq!(orient2d(p, q, c), want, "{i} {j}");
            }
        }
    }
}
