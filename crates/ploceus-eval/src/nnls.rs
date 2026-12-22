//! Non-negative least squares for wrenches: whether pushes along some directions can add up to
//! a target (Lawson and Hanson's active-set method). The columns are 6-vectors, but there may
//! be thousands of them (eight for every contact of a flat face on a flat face), and the set
//! in use can grow to hundreds when the target is only just out of reach: each step then
//! solves a system one bigger than the last. `Elim` keeps the elimination from one step to
//! the next, so a step costs the square of the set's size and not its cube.

pub(crate) type W6 = [f64; 6];

pub(crate) fn dot6(a: &W6, b: &W6) -> f64 {
    (0..6).map(|i| a[i] * b[i]).sum()
}
pub(crate) fn norm6(a: &W6) -> f64 {
    dot6(a, a).sqrt()
}

/// Added to each column's square, so near-parallel columns still give a solution.
const DAMP: f64 = 1e-12;
/// A pivot smaller than this is none: its column is passed over.
const NO_PIVOT: f64 = 1e-300;
/// Sets up to this size are solved from scratch each time (on the stack: it is quicker).
const SMALL: usize = 8;

/// min |A x - t| over x >= 0 (Lawson and Hanson), A's columns 6-vectors: returns A x - t.
pub(crate) fn nnls(cols: &[W6], t: &W6) -> W6 {
    let k = cols.len();
    let mut x = vec![0.0; k];
    let mut passive: Vec<usize> = Vec::new();
    let mut in_p = vec![false; k];
    let resid = |x: &[f64]| {
        let mut r = *t;
        for (j, c) in cols.iter().enumerate() {
            if x[j] != 0.0 {
                for i in 0..6 {
                    r[i] -= x[j] * c[i];
                }
            }
        }
        r
    };
    let tol = 1e-11 * norm6(t).max(1e-300);
    let mut r = *t;
    let mut elim = Elim::default();
    let mut z: Vec<f64> = Vec::new();
    for _ in 0..(3 * k + 30) {
        let mut best = (tol, usize::MAX);
        for (j, c) in cols.iter().enumerate() {
            if !in_p[j] {
                let w = dot6(c, &r);
                if w > best.0 {
                    best = (w, j);
                }
            }
        }
        if best.1 == usize::MAX {
            break;
        }
        passive.push(best.1);
        in_p[best.1] = true;
        for _ in 0..40 {
            if passive.len() <= SMALL {
                small(cols, &passive, t, &mut z);
            } else {
                elim.solve(cols, &passive, t, &mut z);
            }
            if z.iter().all(|&v| v > 1e-14) {
                for (n, &j) in passive.iter().enumerate() {
                    x[j] = z[n];
                }
                break;
            }
            let mut alpha = 1.0f64;
            for (n, &j) in passive.iter().enumerate() {
                if z[n] <= 1e-14 {
                    let d = x[j] - z[n];
                    if d > 0.0 {
                        alpha = alpha.min(x[j] / d);
                    }
                }
            }
            for (n, &j) in passive.iter().enumerate() {
                x[j] += alpha * (z[n] - x[j]);
            }
            for &j in &passive {
                if x[j] <= 1e-14 {
                    x[j] = 0.0;
                    in_p[j] = false;
                }
            }
            passive.retain(|&j| x[j] > 1e-14);
            if passive.is_empty() {
                break;
            }
        }
        r = resid(&x);
    }
    let r = resid(&x);
    [-r[0], -r[1], -r[2], -r[3], -r[4], -r[5]]
}

/// Least squares on a few chosen columns (normal equations, a touch of damping), by
/// Gauss-Jordan elimination with row pivoting.
fn small(cols: &[W6], idx: &[usize], t: &W6, z: &mut Vec<f64>) {
    let n = idx.len();
    let mut a = [[0.0; SMALL + 1]; SMALL];
    for i in 0..n {
        for j in 0..=i {
            a[i][j] = dot6(&cols[idx[i]], &cols[idx[j]]);
            a[j][i] = a[i][j];
        }
        a[i][i] += DAMP;
        a[i][n] = dot6(&cols[idx[i]], t);
    }
    for c in 0..n {
        let p = (c..n).max_by(|&i, &j| a[i][c].abs().total_cmp(&a[j][c].abs())).unwrap();
        a.swap(c, p);
        let row = a[c];
        let d = row[c];
        if d.abs() < NO_PIVOT {
            continue;
        }
        for (r, to) in a[..n].iter_mut().enumerate() {
            if r != c {
                let f = to[c] / d;
                if f != 0.0 {
                    for k in c + 1..=n {
                        to[k] -= f * row[k];
                    }
                }
            }
        }
    }
    z.clear();
    z.extend((0..n).map(|i| if a[i][i].abs() > NO_PIVOT { a[i][n] / a[i][i] } else { 0.0 }));
}

/// The same elimination, kept. Every number it makes is made by the same operations in the
/// same order as `small` would, so the answer is the same to the last bit:
///
/// A column added at the end does not touch what was done to the columns before it: it is
/// brought up to date by the kept factors, and its row by the kept pivot rows. Only where the
/// new row would have been picked as a pivot (its entry as large as the pivot's; the last of
/// equals is picked) does the elimination go another way, and then all of it is done again.
#[derive(Default)]
struct Elim {
    /// The columns eliminated so far, in order.
    idx: Vec<usize>,
    /// Each step's pivot row, as which of `idx` it was.
    order: Vec<usize>,
    /// By step, how much of the pivot row was taken from each row (by the step the row itself
    /// is the pivot of); 0 for the pivot row and where nothing was.
    f: Vec<Vec<f64>>,
    /// By step, whether something was taken from every other row.
    full: Vec<bool>,
    /// By step, the pivot row as it was then, from the pivot on.
    u: Vec<Vec<f64>>,
    /// By step, the pivot row's right-hand side as it was then.
    ub: Vec<f64>,
    /// The right-hand sides at the end.
    b: Vec<f64>,
}

/// to -= from * f
fn take(to: &mut [f64], from: &[f64], f: f64) {
    for (a, b) in to.iter_mut().zip(from) {
        *a -= f * b;
    }
}

impl Elim {
    fn solve(&mut self, cols: &[W6], idx: &[usize], t: &W6, z: &mut Vec<f64>) {
        let m = self.idx.len();
        if !(idx.len() == m + 1 && idx[..m] == self.idx[..] && self.grow(cols, idx[m], t)) {
            self.start(cols, idx, t);
        }
        self.answer(z);
    }

    fn answer(&self, z: &mut Vec<f64>) {
        z.clear();
        z.extend(self.u.iter().zip(&self.b).map(|(u, b)| if u[0].abs() > NO_PIVOT { b / u[0] } else { 0.0 }));
    }

    /// One more column. False (and nothing changed) when its row would be a pivot before its
    /// turn.
    fn grow(&mut self, cols: &[W6], j: usize, t: &W6) -> bool {
        let m = self.idx.len();
        let new = &cols[j];
        let mut row: Vec<f64> = self.idx.iter().map(|&i| dot6(new, &cols[i])).collect();
        // By step, not by column.
        let mut col: Vec<f64> = self.order.iter().map(|&o| row[o]).collect();
        let mut taken = vec![0.0; m];
        for c in 0..m {
            let d = self.u[c][0];
            if d.abs().total_cmp(&row[c].abs()) != std::cmp::Ordering::Greater {
                return false;
            }
            if d.abs() < NO_PIVOT {
                continue;
            }
            let f = row[c] / d;
            taken[c] = f;
            if f != 0.0 {
                take(&mut row[c + 1..], &self.u[c][1..], f);
            }
        }
        let (mut d, mut b) = (dot6(new, new) + DAMP, dot6(new, t));
        for c in 0..m {
            let v = col[c];
            let f = &self.f[c];
            if self.full[c] {
                take(&mut col[..c], &f[..c], v);
                take(&mut col[c + 1..], &f[c + 1..], v);
            } else {
                for (a, &f) in col.iter_mut().zip(f) {
                    if f != 0.0 {
                        *a -= f * v;
                    }
                }
            }
            if taken[c] != 0.0 {
                d -= taken[c] * v;
                b -= taken[c] * self.ub[c];
            }
            self.u[c].push(v);
            self.f[c].push(taken[c]);
            self.full[c] &= taken[c] != 0.0;
        }
        let pivot = d.abs() >= NO_PIVOT || d.is_nan();
        for (a, to) in col.iter_mut().zip(&mut self.b) {
            *a = if pivot { *a / d } else { 0.0 };
            if *a != 0.0 {
                *to -= *a * b;
            }
        }
        self.full.push(col.iter().all(|&f| f != 0.0));
        col.push(0.0);
        self.f.push(col);
        self.u.push(vec![d]);
        self.ub.push(b);
        self.b.push(b);
        self.order.push(m);
        self.idx.push(j);
        true
    }

    /// The whole elimination from the start.
    fn start(&mut self, cols: &[W6], idx: &[usize], t: &W6) {
        let n = idx.len();
        *self = Elim { idx: idx.to_vec(), order: (0..n).collect(), ..Elim::default() };
        // Row by row, the right-hand side last.
        let w = n + 1;
        let mut a = vec![0.0; n * w];
        for i in 0..n {
            for j in 0..=i {
                let g = dot6(&cols[idx[i]], &cols[idx[j]]);
                a[i * w + j] = g;
                a[j * w + i] = g;
            }
            a[i * w + i] += DAMP;
            a[i * w + n] = dot6(&cols[idx[i]], t);
        }
        for c in 0..n {
            let at = |o: &[usize], r: usize| a[o[r] * w + c].abs();
            let p = (c..n).max_by(|&i, &j| at(&self.order, i).total_cmp(&at(&self.order, j))).unwrap();
            self.order.swap(c, p);
            for f in &mut self.f {
                f.swap(c, p);
            }
            let me = self.order[c] * w;
            let pivot: Vec<f64> = a[me + c..me + w].to_vec();
            let d = pivot[0];
            let mut fs = vec![0.0; n];
            if !(d.abs() < NO_PIVOT) {
                for (r, &o) in self.order.iter().enumerate() {
                    if r != c {
                        let f = a[o * w + c] / d;
                        fs[r] = f;
                        if f != 0.0 {
                            take(&mut a[o * w + c + 1..(o + 1) * w], &pivot[1..], f);
                        }
                    }
                }
            }
            self.full.push(fs.iter().enumerate().all(|(r, &f)| r == c || f != 0.0));
            self.f.push(fs);
            self.ub.push(pivot[n - c]);
            self.u.push(pivot[..n - c].to_vec());
        }
        self.b = self.order.iter().map(|&o| a[o * w + n]).collect();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Least squares as it is defined here: the answers `small` and `Elim` must give exactly.
    fn from_scratch(cols: &[W6], idx: &[usize], t: &W6) -> Vec<f64> {
        let n = idx.len();
        let mut a = vec![vec![0.0; n + 1]; n];
        for i in 0..n {
            for j in 0..n {
                a[i][j] = dot6(&cols[idx[i]], &cols[idx[j]]);
            }
            a[i][i] += 1e-12;
            a[i][n] = dot6(&cols[idx[i]], t);
        }
        for c in 0..n {
            let p = (c..n).max_by(|&i, &j| a[i][c].abs().total_cmp(&a[j][c].abs())).unwrap();
            a.swap(c, p);
            let d = a[c][c];
            if d.abs() < 1e-300 {
                continue;
            }
            for r in 0..n {
                if r != c {
                    let f = a[r][c] / d;
                    if f != 0.0 {
                        for k in c..=n {
                            a[r][k] -= f * a[c][k];
                        }
                    }
                }
            }
        }
        (0..n).map(|i| if a[i][i].abs() > 1e-300 { a[i][n] / a[i][i] } else { 0.0 }).collect()
    }

    #[test]
    fn a_kept_elimination_gives_the_same_bits_as_a_new_one() {
        // A fixed pseudo-random spread.
        let mut s = 0x2545f4914f6cdd1du64;
        let mut next = || {
            s ^= s << 13;
            s ^= s >> 7;
            s ^= s << 17;
            (s >> 11) as f64 / (1u64 << 53) as f64 - 0.5
        };
        let bits = |v: &[f64]| v.iter().map(|x| x.to_bits()).collect::<Vec<_>>();
        for kind in 0..3 {
            // Spread out; nearly along one direction; from a few values only (many ties and
            // zeros, as for square contacts on a level face).
            let col: Vec<W6> = (0..70)
                .map(|_| {
                    let c: W6 = std::array::from_fn(|i| match kind {
                        0 => next(),
                        1 => next() * 0.01 + i as f64 * 0.1,
                        _ => (next() * 2.0).round() + (i == 0) as u8 as f64,
                    });
                    let l = norm6(&c).max(1e-300);
                    c.map(|x| x / l)
                })
                .collect();
            let t: W6 = std::array::from_fn(|_| next());
            let (mut elim, mut z, mut grown) = (Elim::default(), Vec::new(), 0);
            let mut idx: Vec<usize> = Vec::new();
            for j in 0..col.len() {
                idx.push(j);
                if j % 23 == 20 {
                    idx.remove(j / 2 % idx.len());
                }
                let kept = elim.idx.len();
                if kept + 1 == idx.len() && idx[..kept] == elim.idx[..] && elim.grow(&col, j, &t) {
                    grown += 1;
                    elim.answer(&mut z);
                } else {
                    elim.solve(&col, &idx, &t, &mut z);
                }
                let want = from_scratch(&col, &idx, &t);
                assert_eq!(bits(&z), bits(&want), "kind {kind}, {} columns", idx.len());
                if idx.len() <= SMALL {
                    small(&col, &idx, &t, &mut z);
                    assert_eq!(bits(&z), bits(&want), "kind {kind}, {} columns", idx.len());
                }
            }
            assert!(grown > 10, "kind {kind}: only {grown} added to a kept elimination");
        }
    }

    #[test]
    fn nnls_balances() {
        // Two opposite unit columns along x: anything along x is balanced.
        let cols = [[1.0, 0.0, 0.0, 0.0, 0.0, 0.0], [-1.0, 0.0, 0.0, 0.0, 0.0, 0.0]];
        let r = nnls(&cols, &[3.0, 0.0, 0.0, 0.0, 0.0, 0.0]);
        assert!(norm6(&r) < 1e-9, "{r:?}");
        // One column along +x: a target with -x and +y parts leaves both... only +y unbalanced.
        let r = nnls(&cols[..1], &[2.0, 1.0, 0.0, 0.0, 0.0, 0.0]);
        assert!((r[1] + 1.0).abs() < 1e-9 && r[0].abs() < 1e-9, "{r:?}");
        let r = nnls(&cols[..1], &[-2.0, 1.0, 0.0, 0.0, 0.0, 0.0]);
        assert!((r[0] - 2.0).abs() < 1e-9 && (r[1] + 1.0).abs() < 1e-9, "{r:?}");
    }
}
