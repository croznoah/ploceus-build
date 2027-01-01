//! Tetrahedral mesher for a closed triangle surface (the kernel's tessellation).
//!
//! ```text
//! tetrahedralize(&vertices, &triangles, &SizeGrid, &TetMeshOptions) -> Result<TetMesh, MeshError>
//! ```
//!
//! Method (conforming Delaunay):
//! 1. Check the surface is closed, manifold and outward (precise error otherwise).
//! 2. Refine the surface to the size field by longest-edge bisection (new points lie exactly
//!    on the input facets), then Delaunay-flip edges between coplanar triangles.
//! 3. Fill the inside with a graded body-centred-cubic lattice from an octree on the size
//!    field, keeping lattice points a safe distance from the surface. BCC is used because its
//!    Delaunay tetrahedra are well shaped and non-degenerate.
//! 4. Bowyer-Watson Delaunay tetrahedralisation of all points (Morton order, walking point
//!    location, cavity repair so every tetrahedron stays positively oriented in floating point).
//! 5. Keep tetrahedra whose centroid is inside the surface. Check conformity: every boundary
//!    face must lie on the input surface and every surface triangle must be covered. Missing
//!    pieces get Steiner points on the surface (and nearby lattice points are dropped), then
//!    the mesh is rebuilt; this repeats a few times.
//! 6. Report quality (minimum dihedral angle, poor elements), volume against the surface's
//!    enclosed volume, and map every boundary face back to the input triangle it lies on, so
//!    supports and loads given as input triangle sets find their faces.

use ploceus_geom::math::Math;
use std::collections::hash_map::DefaultHasher;
use std::hash::BuildHasherDefault;

/// Hash map with a fixed hasher: iteration order (and so the mesh) is the same on every run,
/// so the same surface and sizes always give the same mesh and the same digest.
pub type HashMap<K, V> = std::collections::HashMap<K, V, BuildHasherDefault<DefaultHasher>>;

/// Shorter edge first; edges as long as each other by their ends. Lengths that differ only by
/// rounding are equal, so a part gets the same mesh wherever it stands.
fn by_length(x: &(f64, u32, u32), y: &(f64, u32, u32)) -> std::cmp::Ordering {
    (x.0 as f32).total_cmp(&(y.0 as f32)).then((x.1, x.2).cmp(&(y.1, y.2)))
}

/// What a map holds, by key. Never loop over the map itself where the order can reach the
/// result: it is the same from run to run, but not on another kind of processor (the table is
/// searched 16 slots at a time on x86 and 8 on ARM, and filled accordingly).
pub(crate) fn in_order<V: Copy>(m: &HashMap<(u32, u32), V>) -> Vec<((u32, u32), V)> {
    let mut v: Vec<_> = m.iter().map(|(&k, &v)| (k, v)).collect();
    v.sort_unstable_by_key(|x| x.0);
    v
}

pub type P3 = [f64; 3];

#[inline] pub fn sub(a: P3, b: P3) -> P3 { [a[0] - b[0], a[1] - b[1], a[2] - b[2]] }
#[inline] pub fn add(a: P3, b: P3) -> P3 { [a[0] + b[0], a[1] + b[1], a[2] + b[2]] }
#[inline] pub fn scale(a: P3, s: f64) -> P3 { [a[0] * s, a[1] * s, a[2] * s] }
#[inline] pub fn dot3(a: P3, b: P3) -> f64 { a[0] * b[0] + a[1] * b[1] + a[2] * b[2] }
#[inline] pub fn cross(a: P3, b: P3) -> P3 { [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]] }
#[inline] pub fn norm(a: P3) -> f64 { dot3(a, a).sqrt() }
#[inline] pub fn dist(a: P3, b: P3) -> f64 { norm(sub(a, b)) }
#[inline] pub fn mid(a: P3, b: P3) -> P3 { scale(add(a, b), 0.5) }
#[inline] pub fn unit(a: P3) -> P3 { let n = norm(a); if n > 0.0 { scale(a, 1.0 / n) } else { a } }

/// Six times the signed volume of tetrahedron (a, b, c, d); positive when d is on the side of
/// triangle a, b, c that its right-hand normal points to.
#[inline]
pub fn orient(a: P3, b: P3, c: P3, d: P3) -> f64 {
    let (u, v, w) = (sub(b, a), sub(c, a), sub(d, a));
    u[0] * (v[1] * w[2] - v[2] * w[1]) - u[1] * (v[0] * w[2] - v[2] * w[0]) + u[2] * (v[0] * w[1] - v[1] * w[0])
}

/// Positive when e is strictly inside the circumsphere of positively oriented (a, b, c, d).
#[inline]
pub fn insphere(a: P3, b: P3, c: P3, d: P3, e: P3) -> f64 {
    let (a, b, c, d) = (sub(a, e), sub(b, e), sub(c, e), sub(d, e));
    let (la, lb, lc, ld) = (dot3(a, a), dot3(b, b), dot3(c, c), dot3(d, d));
    // 4x4 determinant [a la; b lb; c lc; d ld] by expansion along the last column
    let det3 = |p: P3, q: P3, r: P3| p[0] * (q[1] * r[2] - q[2] * r[1]) - p[1] * (q[0] * r[2] - q[2] * r[0]) + p[2] * (q[0] * r[1] - q[1] * r[0]);
    let m = -la * det3(b, c, d) + lb * det3(a, c, d) - lc * det3(a, b, d) + ld * det3(a, b, c);
    -m
}

/// Exact signs for the Delaunay predicates. A floating-point evaluation is trusted when its
/// magnitude clears a forward error bound; otherwise the determinant is recomputed exactly
/// with floating-point expansions (Shewchuk's arithmetic: sums of non-overlapping doubles),
/// so near-degenerate inputs (coplanar facets, cospherical lattices) get the true sign.
mod exact {
    use super::P3;

    #[inline]
    fn two_sum(a: f64, b: f64) -> (f64, f64) {
        let x = a + b;
        let bv = x - a;
        let av = x - bv;
        (x, (a - av) + (b - bv))
    }

    #[inline]
    fn two_prod(a: f64, b: f64) -> (f64, f64) {
        let x = a * b;
        if a == 0.0 || b == 0.0 {
            return (x, 0.0);
        }
        // What rounding took off, exactly (Dekker's splitting; where a half could under- or
        // overflow, a fused multiply, which not every processor has).
        if !(1e-200..1e200).contains(&x.abs()) || a.abs() > 1e250 || b.abs() > 1e250 {
            return (x, a.mul_add(b, -x));
        }
        let split = |v: f64| {
            let c = 134217729.0 * v;
            let hi = c - (c - v);
            (hi, v - hi)
        };
        let ((ah, al), (bh, bl)) = (split(a), split(b));
        (x, ((ah * bh - x) + ah * bl + al * bh) + al * bl)
    }

    /// Expansion: components non-overlapping, increasing magnitude, no zeros.
    type E = Vec<f64>;

    /// `a + b`: their components in one pass, smallest first (Shewchuk's fast expansion sum;
    /// what is added up here all comes of `diff`, `scale` and sums of those, as it needs).
    fn add(a: &E, b: &E) -> E {
        if a.is_empty() {
            return b.clone();
        }
        if b.is_empty() {
            return a.clone();
        }
        let mut out = Vec::with_capacity(a.len() + b.len());
        let (mut i, mut j) = (0, 0);
        let mut next = || {
            if j == b.len() || (i < a.len() && a[i].abs() < b[j].abs()) {
                i += 1;
                a[i - 1]
            } else {
                j += 1;
                b[j - 1]
            }
        };
        let mut q = next();
        for _ in 1..a.len() + b.len() {
            let (x, y) = two_sum(q, next());
            if y != 0.0 {
                out.push(y);
            }
            q = x;
        }
        if q != 0.0 {
            out.push(q);
        }
        out
    }

    fn neg(a: &E) -> E {
        a.iter().map(|x| -x).collect()
    }

    fn scale(e: &E, b: f64) -> E {
        let mut out = Vec::with_capacity(2 * e.len());
        let mut q = 0.0;
        let mut first = true;
        for &c in e {
            let (p1, p0) = two_prod(c, b);
            if first {
                if p0 != 0.0 {
                    out.push(p0);
                }
                q = p1;
                first = false;
                continue;
            }
            let (s, h) = two_sum(q, p0);
            if h != 0.0 {
                out.push(h);
            }
            let (x, h2) = two_sum(p1, s);
            if h2 != 0.0 {
                out.push(h2);
            }
            q = x;
        }
        if q != 0.0 {
            out.push(q);
        }
        out
    }

    fn mul(a: &E, b: &E) -> E {
        let mut out: E = Vec::new();
        for &c in b {
            out = add(&out, &scale(a, c));
        }
        out
    }

    fn diff(a: f64, b: f64) -> E {
        let (x, y) = two_sum(a, -b);
        let mut e = Vec::with_capacity(2);
        if y != 0.0 {
            e.push(y);
        }
        if x != 0.0 {
            e.push(x);
        }
        e
    }

    fn sign(e: &E) -> f64 {
        e.last().map_or(0.0, |x| x.signum())
    }

    fn det3(u: &[E; 3], v: &[E; 3], w: &[E; 3]) -> E {
        let c0 = add(&mul(&v[1], &w[2]), &neg(&mul(&v[2], &w[1])));
        let c1 = add(&mul(&v[2], &w[0]), &neg(&mul(&v[0], &w[2])));
        let c2 = add(&mul(&v[0], &w[1]), &neg(&mul(&v[1], &w[0])));
        add(&add(&mul(&u[0], &c0), &mul(&u[1], &c1)), &mul(&u[2], &c2))
    }

    fn rel(p: P3, o: P3) -> [E; 3] {
        [diff(p[0], o[0]), diff(p[1], o[1]), diff(p[2], o[2])]
    }

    /// Two doubles that stand for their sum: some 31 digits.
    #[derive(Clone, Copy)]
    struct Two(f64, f64);

    impl Two {
        /// `a - b`, exactly.
        fn diff(a: f64, b: f64) -> Two {
            let (x, y) = two_sum(a, -b);
            Two(x, y)
        }
        fn plus(self, o: Two) -> Two {
            let (x, y) = two_sum(self.0, o.0);
            let y = y + (self.1 + o.1);
            let s = x + y;
            Two(s, y - (s - x))
        }
        fn less(self, o: Two) -> Two {
            self.plus(Two(-o.0, -o.1))
        }
        fn times(self, o: Two) -> Two {
            let (x, y) = two_prod(self.0, o.0);
            let y = y + (self.0 * o.1 + self.1 * o.0);
            let s = x + y;
            Two(s, y - (s - x))
        }
        /// Its sign, when it is above what the rounding of a sum of products could come to:
        /// each sum and product is off by a few parts in 2^104 of the sizes that went in, there
        /// are under 60 on the way to any term, and `sizes` adds up those of all the terms.
        fn sign(self, sizes: f64) -> Option<f64> {
            (sizes > 1e-150 && self.0.abs() > 1e-28 * sizes).then(|| self.0.signum())
        }
    }

    type T3 = [Two; 3];

    fn from(p: P3, o: P3) -> T3 {
        std::array::from_fn(|k| Two::diff(p[k], o[k]))
    }
    fn dot(u: &T3, v: &T3) -> Two {
        u[0].times(v[0]).plus(u[1].times(v[1])).plus(u[2].times(v[2]))
    }
    fn cross(v: &T3, w: &T3) -> T3 {
        std::array::from_fn(|k| {
            let (i, j) = ((k + 1) % 3, (k + 2) % 3);
            v[i].times(w[j]).less(v[j].times(w[i]))
        })
    }
    /// The sizes of the terms of `dot(u, cross(v, w))`, added up.
    fn sizes(u: &T3, v: &T3, w: &T3) -> f64 {
        let at = |k: usize| {
            let (i, j) = ((k + 1) % 3, (k + 2) % 3);
            u[k].0.abs() * ((v[i].0 * w[j].0).abs() + (v[j].0 * w[i].0).abs())
        };
        at(0) + at(1) + at(2)
    }

    /// Sign of orient(a, b, c, d), exactly.
    pub fn orient_sign(a: P3, b: P3, c: P3, d: P3) -> f64 {
        let (u, v, w) = (from(b, a), from(c, a), from(d, a));
        dot(&u, &cross(&v, &w)).sign(sizes(&u, &v, &w)).unwrap_or_else(|| orient_sign_long(a, b, c, d))
    }

    /// Sign of insphere(a, b, c, d, e), exactly.
    pub fn insphere_sign(a: P3, b: P3, c: P3, d: P3, e: P3) -> f64 {
        let [a1, b1, c1, d1] = [a, b, c, d].map(|p| from(p, e));
        let (ab, cd) = (cross(&a1, &b1), cross(&c1, &d1));
        let [la, lb, lc, ld] = [&a1, &b1, &c1, &d1].map(|p| dot(p, p));
        // -la [b c d] + lb [a c d] - lc [a b d] + ld [a b c]
        let m = lb.times(dot(&a1, &cd)).less(la.times(dot(&b1, &cd))).plus(ld.times(dot(&c1, &ab)).less(lc.times(dot(&d1, &ab))));
        let all = la.0 * sizes(&b1, &c1, &d1) + lb.0 * sizes(&a1, &c1, &d1) + lc.0 * sizes(&d1, &a1, &b1) + ld.0 * sizes(&c1, &a1, &b1);
        m.sign(all).map_or_else(|| insphere_sign_long(a, b, c, d, e), |s| -s)
    }

    /// Sign of orient(a, b, c, d), with as many digits as it takes.
    pub fn orient_sign_long(a: P3, b: P3, c: P3, d: P3) -> f64 {
        sign(&det3(&rel(b, a), &rel(c, a), &rel(d, a)))
    }

    /// Sign of insphere(a, b, c, d, e), with as many digits as it takes.
    pub fn insphere_sign_long(a: P3, b: P3, c: P3, d: P3, e: P3) -> f64 {
        let r = [rel(a, e), rel(b, e), rel(c, e), rel(d, e)];
        let lift = |p: &[E; 3]| add(&add(&mul(&p[0], &p[0]), &mul(&p[1], &p[1])), &mul(&p[2], &p[2]));
        let l: Vec<E> = r.iter().map(lift).collect();
        let m = add(
            &add(&neg(&mul(&l[0], &det3(&r[1], &r[2], &r[3]))), &mul(&l[1], &det3(&r[0], &r[2], &r[3]))),
            &add(&neg(&mul(&l[2], &det3(&r[0], &r[1], &r[3]))), &mul(&l[3], &det3(&r[0], &r[1], &r[2]))),
        );
        -sign(&m)
    }
}

/// orient() with a guaranteed sign: the float value when it is certain, otherwise the exact
/// sign times the smallest positive double (or 0 for exactly coplanar points).
pub fn orient_robust(a: P3, b: P3, c: P3, d: P3) -> f64 {
    let (u, v, w) = (sub(b, a), sub(c, a), sub(d, a));
    let det = orient(a, b, c, d);
    let perm = u[0].abs() * (v[1] * w[2]).abs().max((v[2] * w[1]).abs()) * 2.0
        + u[1].abs() * (v[0] * w[2]).abs().max((v[2] * w[0]).abs()) * 2.0
        + u[2].abs() * (v[0] * w[1]).abs().max((v[1] * w[0]).abs()) * 2.0;
    if det.abs() > 1e-14 * perm {
        return det;
    }
    exact::orient_sign(a, b, c, d) * f64::MIN_POSITIVE
}

/// insphere() with a guaranteed sign, as orient_robust.
pub fn insphere_robust(a: P3, b: P3, c: P3, d: P3, e: P3) -> f64 {
    let det = insphere(a, b, c, d, e);
    let (a1, b1, c1, d1) = (sub(a, e), sub(b, e), sub(c, e), sub(d, e));
    let n = |p: P3| p[0].abs().max(p[1].abs()).max(p[2].abs());
    let (na, nb, nc, nd) = (n(a1), n(b1), n(c1), n(d1));
    // every term is a lifted length times a 3x3 determinant of the other three
    let perm = 6.0 * 3.0 * (na * na * nb * nc * nd + nb * nb * na * nc * nd + nc * nc * na * nb * nd + nd * nd * na * nb * nc) * 6.0;
    if det.abs() > 1e-13 * perm {
        return det;
    }
    // Closer: each product's own size. (Between the five subtractions, the products and the sums
    // over them, no term is off by more than 17 roundings.)
    let abs3 = |p: P3, q: P3, r: P3| {
        p[0].abs() * ((q[1] * r[2]).abs() + (q[2] * r[1]).abs()) + p[1].abs() * ((q[0] * r[2]).abs() + (q[2] * r[0]).abs()) + p[2].abs() * ((q[0] * r[1]).abs() + (q[1] * r[0]).abs())
    };
    let perm = dot3(a1, a1) * abs3(b1, c1, d1) + dot3(b1, b1) * abs3(a1, c1, d1) + dot3(c1, c1) * abs3(a1, b1, d1) + dot3(d1, d1) * abs3(a1, b1, c1);
    if perm > 1e-200 && det.abs() > 3e-15 * perm {
        return det;
    }
    exact::insphere_sign(a, b, c, d, e) * f64::MIN_POSITIVE
}

/// Volume of a tetrahedron (signed).
pub fn tet_volume(a: P3, b: P3, c: P3, d: P3) -> f64 {
    orient(a, b, c, d) / 6.0
}

/// Minimum dihedral angle of a tetrahedron, in degrees.
pub fn min_dihedral_deg(p: [P3; 4]) -> f64 {
    // face normals (outward-ish, consistent): face opposite vertex i
    const F: [[usize; 3]; 4] = [[1, 2, 3], [0, 3, 2], [0, 1, 3], [0, 2, 1]];
    let n: Vec<P3> = F.iter().map(|f| unit(cross(sub(p[f[1]], p[f[0]]), sub(p[f[2]], p[f[0]])))).collect();
    let mut best = 180.0f64;
    for i in 0..4 {
        for j in i + 1..4 {
            let c = -dot3(n[i], n[j]);
            let ang = c.clamp(-1.0, 1.0).dacos().to_degrees();
            best = best.min(ang);
        }
    }
    let s = orient(p[0], p[1], p[2], p[3]);
    if s.abs() < 1e-300 { 0.0 } else { best }
}

// ---------------------------------------------------------------------------------------
// Size field

/// Target element size over space: values at the nodes of a regular grid, interpolated
/// trilinearly, clamped outside. Build uniform, lower it near features, then limit how fast
/// it grows so elements change size gradually.
#[derive(Clone, Debug)]
pub struct SizeGrid {
    pub origin: P3,
    pub cell: f64,
    pub dims: [usize; 3],
    pub vals: Vec<f64>,
}

impl SizeGrid {
    /// A grid over the box `lo..hi` with roughly `res` cells along the longest side.
    pub fn uniform(lo: P3, hi: P3, h: f64, res: usize) -> SizeGrid {
        let ext = sub(hi, lo);
        let longest = ext[0].max(ext[1]).max(ext[2]).max(1e-9);
        let cell = longest / res.max(1) as f64;
        let pad = cell;
        let origin = [lo[0] - pad, lo[1] - pad, lo[2] - pad];
        let dims = [0, 1, 2].map(|k| ((ext[k] + 2.0 * pad) / cell).ceil() as usize + 1);
        SizeGrid { origin, cell, dims, vals: vec![h; dims[0] * dims[1] * dims[2]] }
    }

    /// A single constant size everywhere.
    pub fn constant(h: f64) -> SizeGrid {
        SizeGrid { origin: [0.0; 3], cell: 1.0, dims: [1, 1, 1], vals: vec![h] }
    }

    #[inline]
    fn idx(&self, i: usize, j: usize, k: usize) -> usize {
        (k * self.dims[1] + j) * self.dims[0] + i
    }

    pub fn at(&self, p: P3) -> f64 {
        if self.vals.len() == 1 {
            return self.vals[0];
        }
        let (x, y, z) = (self.cell_of(0, p[0]), self.cell_of(1, p[1]), self.cell_of(2, p[2]));
        self.between([x.0, y.0, z.0], [x.1, y.1, z.1])
    }

    /// The cell `x` is in along axis `k`, and how far into it.
    #[inline]
    fn cell_of(&self, k: usize, x: f64) -> (usize, f64) {
        let t = ((x - self.origin[k]) / self.cell).clamp(0.0, (self.dims[k] - 1) as f64);
        let i = (t.floor() as usize).min(self.dims[k].saturating_sub(2));
        (i, if self.dims[k] > 1 { t - i as f64 } else { 0.0 })
    }

    /// The size in cell `c`, `f` of the way into it.
    #[inline]
    fn between(&self, c: [usize; 3], f: [f64; 3]) -> f64 {
        let g = |di: usize, dj: usize, dk: usize| {
            let (i, j, k) = ((c[0] + di).min(self.dims[0] - 1), (c[1] + dj).min(self.dims[1] - 1), (c[2] + dk).min(self.dims[2] - 1));
            self.vals[self.idx(i, j, k)]
        };
        let l = |a: f64, b: f64, t: f64| a + (b - a) * t;
        l(
            l(l(g(0, 0, 0), g(1, 0, 0), f[0]), l(g(0, 1, 0), g(1, 1, 0), f[0]), f[1]),
            l(l(g(0, 0, 1), g(1, 0, 1), f[0]), l(g(0, 1, 1), g(1, 1, 1), f[0]), f[1]),
            f[2],
        )
    }

    /// The same sizes on a grid of half the cell, and that again, until its cells are no wider than `cell` or there would
    /// be more nodes than [`SizeGrid::MOST`].
    pub fn split(&self, cell: f64) -> SizeGrid {
        let mut out = self.clone();
        while out.vals.len() > 1 && out.cell > cell {
            let dims = out.dims.map(|n| 2 * n - 1);
            if dims.iter().product::<usize>() > SizeGrid::MOST {
                break;
            }
            let half = |i: usize| (i / 2, 0.5 * (i % 2) as f64);
            let mut vals = Vec::with_capacity(dims.iter().product());
            for k in 0..dims[2] {
                for j in 0..dims[1] {
                    for i in 0..dims[0] {
                        let (x, y, z) = (half(i), half(j), half(k));
                        vals.push(out.between([x.0, y.0, z.0], [x.1, y.1, z.1]));
                    }
                }
            }
            out = SizeGrid { origin: out.origin, cell: 0.5 * out.cell, dims, vals };
        }
        out
    }

    /// The most nodes a grid of sizes is split to.
    const MOST: usize = 2_000_000;

    /// Lower the size to at most `h` at grid nodes within `radius` of `c`.
    pub fn refine_ball(&mut self, c: P3, radius: f64, h: f64) {
        if self.vals.len() == 1 {
            self.vals[0] = self.vals[0].min(h);
            return;
        }
        let r = radius + self.cell;
        let lo = [0, 1, 2].map(|k| (((c[k] - r - self.origin[k]) / self.cell).floor().max(0.0) as usize).min(self.dims[k] - 1));
        let hi = [0, 1, 2].map(|k| (((c[k] + r - self.origin[k]) / self.cell).ceil().max(0.0) as usize).min(self.dims[k] - 1));
        for k in lo[2]..=hi[2] {
            for j in lo[1]..=hi[1] {
                for i in lo[0]..=hi[0] {
                    let p = [self.origin[0] + i as f64 * self.cell, self.origin[1] + j as f64 * self.cell, self.origin[2] + k as f64 * self.cell];
                    if dist(p, c) <= r {
                        let id = self.idx(i, j, k);
                        self.vals[id] = self.vals[id].min(h);
                    }
                }
            }
        }
    }

    /// Make sizes grow no faster than `rate` (size per unit distance) between grid nodes.
    pub fn limit_gradation(&mut self, rate: f64) {
        if self.vals.len() == 1 {
            return;
        }
        let step = rate * self.cell;
        let [nx, ny, nz] = self.dims;
        // Every node ends at the least any node's size comes to on the way to it, a step added
        // per cell: found in one pass there and back along each axis. (The sweeps below end at
        // the same, to the last bit, if no size carries further than they go.)
        let (least, most) = self.vals.iter().fold((f64::INFINITY, 0.0f64), |(l, m), &v| (l.min(v), m.max(v)));
        if step > 0.0 && (most - least) / step < 60.0 {
            let carry = |v: &mut [f64], by: usize, along: usize| {
                // Rows of `by` numbers, `along` of them one after another.
                for block in v.chunks_exact_mut(by * along) {
                    for k in 1..along {
                        let (a, b) = block.split_at_mut(k * by);
                        for (x, &p) in b[..by].iter_mut().zip(&a[(k - 1) * by..]) {
                            *x = if p + step < *x { p + step } else { *x };
                        }
                    }
                    for k in (1..along).rev() {
                        let (a, b) = block.split_at_mut(k * by);
                        for (x, &p) in a[(k - 1) * by..].iter_mut().zip(&b[..by]) {
                            *x = if p + step < *x { p + step } else { *x };
                        }
                    }
                }
            };
            carry(&mut self.vals, 1, nx);
            carry(&mut self.vals, nx, ny);
            carry(&mut self.vals, nx * ny, nz);
            return;
        }
        for _ in 0..64 {
            let mut changed = false;
            for k in 0..nz {
                for j in 0..ny {
                    for i in 0..nx {
                        let id = self.idx(i, j, k);
                        let mut v = self.vals[id];
                        let mut nb = |ii: usize, jj: usize, kk: usize| {
                            let o = self.vals[(kk * ny + jj) * nx + ii] + step;
                            if o < v { v = o; }
                        };
                        if i > 0 { nb(i - 1, j, k); }
                        if i + 1 < nx { nb(i + 1, j, k); }
                        if j > 0 { nb(i, j - 1, k); }
                        if j + 1 < ny { nb(i, j + 1, k); }
                        if k > 0 { nb(i, j, k - 1); }
                        if k + 1 < nz { nb(i, j, k + 1); }
                        if v < self.vals[id] {
                            self.vals[id] = v;
                            changed = true;
                        }
                    }
                }
            }
            if !changed {
                break;
            }
        }
    }

    pub fn min_value(&self) -> f64 {
        self.vals.iter().copied().fold(f64::INFINITY, f64::min)
    }
}

// ---------------------------------------------------------------------------------------
// Errors, options, output

#[derive(Clone, Debug, PartialEq)]
pub enum MeshError {
    /// Fewer than 4 triangles or no volume.
    Empty,
    /// An edge is used by a number of triangles other than two, or twice the same way.
    NotClosed { edge: [P3; 2], uses: usize },
    /// The triangles face inwards (negative enclosed volume).
    InsideOut,
    /// The element count would pass the cap; the message gives the size that would fit.
    TooManyElements { estimated: usize, cap: usize, suggested_size: f64 },
    /// The surface could not be recovered in the tetrahedra.
    NotConforming { volume_error: f64, missing: usize },
    /// The surface has a strip lower than a step ([`lowest`]) that no mesh would take on: how wide and where.
    Hair { wide: f64, at: P3 },
    /// The deadline passed before a mesh was ready: what it was doing, and where the surface
    /// was not yet recovered (if it got that far).
    Budget { stage: &'static str, missing: usize, at: Option<P3> },
}

impl std::fmt::Display for MeshError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            MeshError::Empty => write!(f, "surface is empty or has no volume"),
            MeshError::NotClosed { edge, uses } => write!(
                f,
                "surface is not closed: edge ({:.3}, {:.3}, {:.3})-({:.3}, {:.3}, {:.3}) is used by {uses} triangle(s) (needs exactly 2, in opposite directions)",
                edge[0][0], edge[0][1], edge[0][2], edge[1][0], edge[1][1], edge[1][2]
            ),
            MeshError::InsideOut => write!(f, "surface triangles face inwards"),
            MeshError::TooManyElements { estimated, cap, suggested_size } => write!(
                f,
                "mesh would need about {estimated} tetrahedra (cap {cap}; elements of {suggested_size:.3} mm would fit)"
            ),
            MeshError::NotConforming { volume_error, missing } => write!(
                f,
                "could not recover the surface in the volume mesh ({missing} surface triangles missing, volume off by {:.2}%)",
                volume_error * 100.0
            ),
            MeshError::Hair { wide, at } => write!(f, "its surface has a strip only {wide:.1e} mm wide near ({:.2}, {:.2}, {:.2}), which no mesh fits", at[0], at[1], at[2]),
            MeshError::Budget { stage, missing, at } => {
                write!(f, "ran out of time {stage}")?;
                if let Some(p) = at {
                    write!(f, " ({missing} surface triangles still missing from the volume mesh, the first near ({:.1}, {:.1}, {:.1}))", p[0], p[1], p[2])?;
                }
                Ok(())
            }
        }
    }
}

#[derive(Clone, Debug)]
pub struct TetMeshOptions {
    /// Refuse (with a suggested size) above this many tetrahedra.
    pub max_tets: usize,
    /// Conformity repair rounds.
    pub max_rounds: usize,
    /// Give up with `MeshError::Budget` at this time, instead of running on. When the time
    /// left cannot fit another repair round, a mesh whose boundary differs from the input
    /// only across the shallow creases between facets of a curved surface (by far less than
    /// the tessellation's own error) is returned as it is, with `stats.conforming` false.
    pub deadline: Option<std::time::Instant>,
    /// Hold `max_tets` against the points actually placed too ([`tets_for_points`]), before
    /// building the volume mesh: the size field's estimate misses a surface the mesher refined
    /// finely (small rounds) in a mostly empty box, whose mesh can come out several times
    /// larger than estimated and then not solve in its budget.
    pub strict_cap: bool,
    /// The most an element may be across, in thicknesses of the wall it is in: 1 for elements
    /// about as deep as they are wide; 2 or 3 for flatter ones in a large thin part, which would
    /// need very many of the first kind.
    pub walls: f64,
    /// How much larger elements may be for each mm further from small ones.
    pub grade: f64,
    /// What each input triangle is of (what holds it, what pushes on it): where that changes on a flat
    /// face, the elements end there too. Empty: nothing to tell apart.
    pub areas: Vec<u32>,
}

/// Tetrahedra a mesh of `surface` boundary points and `inside` points comes to: fitted to
/// eleven FEA meshes of 4.5k to 553k tetrahedra (filleted bars, brackets, plates, beams;
/// within 6% on each), a surface point closing fewer elements than an inside one.
pub fn tets_for_points(surface: usize, inside: usize) -> usize {
    (2.8 * surface as f64 + 6.0 * inside as f64) as usize
}

impl Default for TetMeshOptions {
    fn default() -> Self {
        TetMeshOptions { max_tets: 2_000_000, max_rounds: 12, deadline: None, strict_cap: false, walls: 1.0, grade: 0.3, areas: Vec::new() }
    }
}

/// A boundary face of the volume mesh, oriented outward, with the input triangle it lies on.
#[derive(Clone, Copy, Debug)]
pub struct BoundaryFace {
    pub v: [u32; 3],
    pub tet: u32,
    pub source_tri: u32,
}

#[derive(Clone, Debug, Default)]
pub struct MeshStats {
    pub tets: usize,
    pub points: usize,
    pub surface_points: usize,
    pub min_dihedral_deg: f64,
    /// Tetrahedra with a dihedral angle under 5 degrees.
    pub poor_tets: usize,
    pub volume: f64,
    pub surface_volume: f64,
    /// Conformity repair rounds used.
    pub rounds: usize,
    /// True when every boundary face lies on the input surface and covers it.
    pub conforming: bool,
    /// The farthest a boundary face lies from the input surface (0 when conforming).
    pub surface_gap: f64,
}

/// A linear tetrahedral mesh: positively oriented tetrahedra over `points`.
#[derive(Clone, Debug)]
pub struct TetMesh {
    pub points: Vec<P3>,
    pub tets: Vec<[u32; 4]>,
    pub boundary: Vec<BoundaryFace>,
    pub stats: MeshStats,
    /// Of one layer of elements ([`crate::layer`]): which way is through it, at each point.
    pub through: Vec<P3>,
}

// ---------------------------------------------------------------------------------------
// Surface checks and spatial index over the input triangles

fn check_closed(v: &[P3], t: &[[u32; 3]]) -> Result<(), MeshError> {
    if t.len() < 4 {
        return Err(MeshError::Empty);
    }
    let mut uses: HashMap<(u32, u32), (i32, usize)> = HashMap::with_capacity_and_hasher(t.len() * 2, Default::default());
    for tri in t {
        for k in 0..3 {
            let (a, b) = (tri[k], tri[(k + 1) % 3]);
            let key = (a.min(b), a.max(b));
            let e = uses.entry(key).or_insert((0, 0));
            e.0 += if a < b { 1 } else { -1 };
            e.1 += 1;
        }
    }
    for ((a, b), (bal, n)) in in_order(&uses) {
        if n != 2 || bal != 0 {
            return Err(MeshError::NotClosed { edge: [v[a as usize], v[b as usize]], uses: n });
        }
    }
    Ok(())
}

/// Enclosed volume of a closed triangle mesh (divergence theorem).
pub fn enclosed_volume(v: &[P3], t: &[[u32; 3]]) -> f64 {
    t.iter().map(|f| dot3(v[f[0] as usize], cross(v[f[1] as usize], v[f[2] as usize]))).sum::<f64>() / 6.0
}

/// Closest point on triangle (a, b, c) to p (Ericson).
pub fn closest_on_tri(p: P3, a: P3, b: P3, c: P3) -> P3 {
    let ab = sub(b, a);
    let ac = sub(c, a);
    let ap = sub(p, a);
    let d1 = dot3(ab, ap);
    let d2 = dot3(ac, ap);
    if d1 <= 0.0 && d2 <= 0.0 { return a; }
    let bp = sub(p, b);
    let d3 = dot3(ab, bp);
    let d4 = dot3(ac, bp);
    if d3 >= 0.0 && d4 <= d3 { return b; }
    let vc = d1 * d4 - d3 * d2;
    if vc <= 0.0 && d1 >= 0.0 && d3 <= 0.0 { return add(a, scale(ab, d1 / (d1 - d3))); }
    let cp = sub(p, c);
    let d5 = dot3(ab, cp);
    let d6 = dot3(ac, cp);
    if d6 >= 0.0 && d5 <= d6 { return c; }
    let vb = d5 * d2 - d1 * d6;
    if vb <= 0.0 && d2 >= 0.0 && d6 <= 0.0 { return add(a, scale(ac, d2 / (d2 - d6))); }
    let va = d3 * d6 - d5 * d4;
    if va <= 0.0 && (d4 - d3) >= 0.0 && (d5 - d6) >= 0.0 {
        return add(b, scale(sub(c, b), (d4 - d3) / ((d4 - d3) + (d5 - d6))));
    }
    let denom = 1.0 / (va + vb + vc);
    add(a, add(scale(ab, vb * denom), scale(ac, vc * denom)))
}

/// Uniform grid over the input triangles for nearest-triangle queries and inside tests.
pub struct TriIndex {
    pub v: Vec<P3>,
    pub t: Vec<[u32; 3]>,
    pub normals: Vec<P3>,
    lo: P3,
    cell: f64,
    dims: [usize; 3],
    cells: Vec<Vec<u32>>,
    // yz grid for +x rays
    yz_cell: f64,
    yz_dims: [usize; 2],
    yz: Vec<Vec<u32>>,
    pub scale: f64,
    /// Each triangle's box (low corner, high corner).
    boxes: Vec<[P3; 2]>,
}

impl TriIndex {
    pub fn new(v: &[P3], t: &[[u32; 3]]) -> TriIndex {
        let mut lo = [f64::INFINITY; 3];
        let mut hi = [f64::NEG_INFINITY; 3];
        for p in v {
            for k in 0..3 {
                lo[k] = lo[k].min(p[k]);
                hi[k] = hi[k].max(p[k]);
            }
        }
        let ext = sub(hi, lo);
        let diag = norm(ext).max(1e-12);
        let n = (t.len() as f64).max(1.0);
        let vol = (ext[0].max(diag * 1e-3)) * (ext[1].max(diag * 1e-3)) * (ext[2].max(diag * 1e-3));
        let cell = (vol / n * 2.0).dcbrt().max(diag / 256.0);
        let dims = [0, 1, 2].map(|k| ((ext[k] / cell).floor() as usize + 1).min(512));
        let mut cells = vec![Vec::new(); dims[0] * dims[1] * dims[2]];
        let area_yz = ext[1].max(diag * 1e-3) * ext[2].max(diag * 1e-3);
        let yz_cell = (area_yz / n * 2.0).sqrt().max(diag / 1024.0);
        let yz_dims = [((ext[1] / yz_cell).floor() as usize + 1).min(2048), ((ext[2] / yz_cell).floor() as usize + 1).min(2048)];
        let mut yz = vec![Vec::new(); yz_dims[0] * yz_dims[1]];
        let mut normals = Vec::with_capacity(t.len());
        let mut boxes = Vec::with_capacity(t.len());
        for (ti, f) in t.iter().enumerate() {
            let (a, b, c) = (v[f[0] as usize], v[f[1] as usize], v[f[2] as usize]);
            normals.push(unit(cross(sub(b, a), sub(c, a))));
            let mut tl = [f64::INFINITY; 3];
            let mut th = [f64::NEG_INFINITY; 3];
            for p in [a, b, c] {
                for k in 0..3 {
                    tl[k] = tl[k].min(p[k]);
                    th[k] = th[k].max(p[k]);
                }
            }
            boxes.push([tl, th]);
            let ci = |x: f64, k: usize| (((x - lo[k]) / cell).floor().max(0.0) as usize).min(dims[k] - 1);
            for kk in ci(tl[2], 2)..=ci(th[2], 2) {
                for jj in ci(tl[1], 1)..=ci(th[1], 1) {
                    for ii in ci(tl[0], 0)..=ci(th[0], 0) {
                        cells[(kk * dims[1] + jj) * dims[0] + ii].push(ti as u32);
                    }
                }
            }
            let cy = |x: f64| (((x - lo[1]) / yz_cell).floor().max(0.0) as usize).min(yz_dims[0] - 1);
            let cz = |x: f64| (((x - lo[2]) / yz_cell).floor().max(0.0) as usize).min(yz_dims[1] - 1);
            for kk in cz(tl[2])..=cz(th[2]) {
                for jj in cy(tl[1])..=cy(th[1]) {
                    yz[kk * yz_dims[0] + jj].push(ti as u32);
                }
            }
        }
        TriIndex { v: v.to_vec(), t: t.to_vec(), normals, lo, cell, dims, cells, yz_cell, yz_dims, yz, scale: diag, boxes }
    }

    #[inline]
    fn tri(&self, i: u32) -> (P3, P3, P3) {
        let f = self.t[i as usize];
        (self.v[f[0] as usize], self.v[f[1] as usize], self.v[f[2] as usize])
    }

    /// Whether `p` is certainly farther than `far` from triangle `i` (from its plane, or its box).
    #[inline]
    fn beyond(&self, p: P3, i: u32, far: f64) -> bool {
        let far = far + self.scale * 1e-11;
        let (n, a) = (self.normals[i as usize], self.v[self.t[i as usize][0] as usize]);
        if dot3(sub(p, a), n).abs() > far {
            return true;
        }
        let [lo, hi] = &self.boxes[i as usize];
        let d = [0, 1, 2].map(|k| (lo[k] - p[k]).max(p[k] - hi[k]).max(0.0));
        dot3(d, d) > far * far
    }

    /// Whether the surface is nearer to p than `far` (or, with `at`, exactly that far): what
    /// comparing [`Self::distance`] gives, without finding the nearest.
    fn nearer(&self, p: P3, far: f64, at: bool) -> bool {
        let c = [0, 1, 2].map(|k| ((p[k] - self.lo[k]) / self.cell).floor() as i64);
        let reach = far + self.scale * 1e-11;
        // The cells within reach, those around p first.
        let lo = [0, 1, 2].map(|k| (((p[k] - reach - self.lo[k]) / self.cell).floor().max(0.0) as i64).min(self.dims[k] as i64 - 1));
        let hi = [0, 1, 2].map(|k| (((p[k] + reach - self.lo[k]) / self.cell).floor().max(0.0) as i64).min(self.dims[k] as i64 - 1));
        let rings = (0..3).map(|k| (c[k] - lo[k]).abs().max((hi[k] - c[k]).abs())).max().unwrap();
        for r in 0..=rings {
            for k in lo[2].max(c[2] - r)..=hi[2].min(c[2] + r) {
                for j in lo[1].max(c[1] - r)..=hi[1].min(c[1] + r) {
                    let shell = (k - c[2]).abs() == r || (j - c[1]).abs() == r;
                    let mut i = lo[0].max(c[0] - r);
                    while i <= hi[0].min(c[0] + r) {
                        if !shell && (i - c[0]).abs() < r {
                            // On to the far side of the ring.
                            i = c[0] + r;
                            continue;
                        }
                        for &ti in &self.cells[((k as usize) * self.dims[1] + j as usize) * self.dims[0] + i as usize] {
                            if self.beyond(p, ti, far) {
                                continue;
                            }
                            let (a, b, cc) = self.tri(ti);
                            let d = dist(p, closest_on_tri(p, a, b, cc));
                            if d < far || (at && d == far) {
                                return true;
                            }
                        }
                        i += 1;
                    }
                }
            }
        }
        false
    }

    /// Nearest triangle to p minimising `distance + penalty(tri)`, where penalty >= 0.
    /// Returns (triangle, distance, score).
    pub fn nearest_by(&self, p: P3, penalty: impl Fn(u32) -> f64) -> (u32, f64, f64) {
        let c = [0, 1, 2].map(|k| ((p[k] - self.lo[k]) / self.cell).floor() as i64);
        let mut best = (u32::MAX, f64::INFINITY, f64::INFINITY);
        let maxr = self.dims.iter().copied().max().unwrap() as i64 + 1;
        // (From far off the grid the first rings have no cell of it, and of the others most lies outside: 40 s for one walk of 150 steps
        // round the end of a tube of 900 mm.)
        let top = self.dims.map(|n| n as i64 - 1);
        let first = (0..3).map(|k| (-c[k]).max(c[k] - top[k])).max().unwrap().max(0);
        for r in first..=maxr {
            // the closest any cell in ring r can be
            if r > 0 {
                let ring_d = (r - 1) as f64 * self.cell;
                if ring_d > best.2 {
                    break;
                }
            }
            let mut any = false;
            for k in (c[2] - r).max(0)..=(c[2] + r).min(top[2]) {
                for j in (c[1] - r).max(0)..=(c[1] + r).min(top[1]) {
                    // (Only the two ends of a row that is not itself at the ring's edge.)
                    let shell = (k - c[2]).abs() == r || (j - c[1]).abs() == r;
                    let mut i = (c[0] - r).max(if shell { 0 } else { i64::MIN });
                    while i <= (c[0] + r).min(top[0]) {
                        if i < 0 || !shell && (i - c[0]).abs() < r {
                            i = c[0] + r;
                            if i < 0 {
                                break;
                            }
                            continue;
                        }
                        any = true;
                        for &ti in &self.cells[((k as usize) * self.dims[1] + j as usize) * self.dims[0] + i as usize] {
                            if self.beyond(p, ti, best.2) {
                                continue;
                            }
                            let (a, b, cc) = self.tri(ti);
                            let d = dist(p, closest_on_tri(p, a, b, cc));
                            let s = d + penalty(ti);
                            if s < best.2 {
                                best = (ti, d, s);
                            }
                        }
                        i += 1;
                    }
                }
            }
            if !any && r > 0 && best.0 != u32::MAX {
                // ring fully outside the grid and we already have something
                let outside_all = (0..3).all(|k| c[k] + r < 0 || c[k] - r >= self.dims[k] as i64);
                if outside_all { break; }
            }
        }
        if best.0 == u32::MAX {
            // p far outside the grid: brute force
            for ti in 0..self.t.len() as u32 {
                let (a, b, cc) = self.tri(ti);
                let d = dist(p, closest_on_tri(p, a, b, cc));
                let s = d + penalty(ti);
                if s < best.2 {
                    best = (ti, d, s);
                }
            }
        }
        best
    }

    /// Distance from p to the surface.
    pub fn distance(&self, p: P3) -> f64 {
        self.nearest_by(p, |_| 0.0).1
    }

    /// Is p inside the closed surface? Ray parity along +x, re-cast with a different tiny
    /// offset when the ray grazes an edge.
    pub fn inside(&self, p: P3) -> bool {
        const OFFS: [(f64, f64); 6] = [
            (0.31830988618, 0.57721566490),
            (-0.70710678118, 0.41421356237),
            (0.23606797749, -0.61803398875),
            (-0.14159265358, -0.27182818284),
            (0.44721359549, 0.12345678901),
            (-0.5, 0.33333333333),
        ];
        let mut votes = 0i32;
        let mut cast = 0;
        for &(oy, oz) in OFFS.iter() {
            let eps = self.scale * 1e-9;
            let (py, pz) = (p[1] + oy * eps, p[2] + oz * eps);
            if let Some(odd) = self.ray_parity(p[0], py, pz) {
                votes += if odd { 1 } else { -1 };
                cast += 1;
                if cast >= 1 && votes.abs() >= 1 {
                    return votes > 0;
                }
            }
        }
        votes > 0
    }

    fn ray_parity(&self, px: f64, py: f64, pz: f64) -> Option<bool> {
        let j = ((py - self.lo[1]) / self.yz_cell).floor();
        let k = ((pz - self.lo[2]) / self.yz_cell).floor();
        if j < 0.0 || k < 0.0 || j >= self.yz_dims[0] as f64 || k >= self.yz_dims[1] as f64 {
            return Some(false);
        }
        let mut count = 0usize;
        for &ti in &self.yz[k as usize * self.yz_dims[0] + j as usize] {
            let (a, b, c) = self.tri(ti);
            // 2D barycentric in (y, z)
            let d = (b[1] - a[1]) * (c[2] - a[2]) - (c[1] - a[1]) * (b[2] - a[2]);
            if d.abs() < 1e-300 {
                continue;
            }
            let l1 = ((b[1] - py) * (c[2] - pz) - (c[1] - py) * (b[2] - pz)) / d;
            let l2 = ((c[1] - py) * (a[2] - pz) - (a[1] - py) * (c[2] - pz)) / d;
            let l3 = 1.0 - l1 - l2;
            let tol = 1e-12;
            if l1 < -tol || l2 < -tol || l3 < -tol {
                continue;
            }
            if l1 < tol || l2 < tol || l3 < tol {
                return None; // grazing an edge or vertex: ambiguous
            }
            let x = l1 * a[0] + l2 * b[0] + l3 * c[0];
            if x > px {
                count += 1;
            }
        }
        Some(count % 2 == 1)
    }
}

// ---------------------------------------------------------------------------------------
// Surface refinement

pub(crate) struct SurfMesh {
    pub(crate) pts: Vec<P3>,
    pub(crate) tris: Vec<[u32; 3]>,
    edges: HashMap<(u32, u32), [u32; 2]>,
    /// Stop refining, flipping and protecting at this time (the caller then gives up).
    pub(crate) deadline: Option<std::time::Instant>,
    /// Edges to look at again, for each thing done to them: new, or a triangle beside them is.
    /// What was found of any other still holds (points do not move but in `jitter`).
    to_flip: Vec<(u32, u32)>,
    to_protect: Vec<(u32, u32)>,
    to_refine: Vec<(u32, u32)>,
    /// Edges that cannot be flipped only because the edge flipping would make is there.
    blocked: HashMap<(u32, u32), Vec<(u32, u32)>>,
    /// The cosine between two triangles that are taken to lie in one plane.
    pub(crate) level: f64,
    /// Edges on a flat face that stay, or what they are split into: the ends of what is held or pushed on.
    kept: HashMap<(u32, u32), ()>,
}

#[inline]
fn ekey(a: u32, b: u32) -> (u32, u32) {
    (a.min(b), a.max(b))
}

impl SurfMesh {
    pub(crate) fn new(pts: Vec<P3>, tris: Vec<[u32; 3]>) -> SurfMesh {
        let mut edges: HashMap<(u32, u32), [u32; 2]> = HashMap::with_capacity_and_hasher(tris.len() * 2, Default::default());
        for (ti, t) in tris.iter().enumerate() {
            for k in 0..3 {
                let e = edges.entry(ekey(t[k], t[(k + 1) % 3])).or_insert([u32::MAX; 2]);
                if e[0] == u32::MAX { e[0] = ti as u32 } else { e[1] = ti as u32 }
            }
        }
        let all: Vec<(u32, u32)> = edges.keys().copied().collect();
        SurfMesh { pts, tris, edges, deadline: None, to_flip: all.clone(), to_protect: all.clone(), to_refine: all, blocked: HashMap::default(), level: 1.0 - 1e-12, kept: HashMap::default() }
    }

    /// Keeps the edges of the surface given (`v`, `t`) where one of its `areas` ends and another begins.
    pub(crate) fn keep(&mut self, v: &[P3], t: &[[u32; 3]], areas: &[u32]) {
        if areas.iter().all(|a| *a == areas[0]) {
            return;
        }
        let at = |p: P3| p.map(|x| (x + 0.0).to_bits());
        let id: HashMap<[u64; 3], u32> = self.pts.iter().enumerate().map(|(i, p)| (at(*p), i as u32)).collect();
        let mut first: HashMap<(u32, u32), u32> = HashMap::default();
        for (f, area) in t.iter().zip(areas) {
            for k in 0..3 {
                let (Some(&a), Some(&b)) = (id.get(&at(v[f[k] as usize])), id.get(&at(v[f[(k + 1) % 3] as usize]))) else { continue };
                if a == b || *first.entry(ekey(a, b)).or_insert(*area) == *area {
                    continue;
                }
                // (Two faces that meet at an angle keep their edge as it is.)
                let Some(&[t0, t1]) = self.edges.get(&ekey(a, b)) else { continue };
                if t1 == u32::MAX {
                    continue;
                }
                let (n1, n2) = (self.normal(t0), self.normal(t1));
                if dot3(n1, n2) >= self.level * norm(n1) * norm(n2) {
                    self.kept.insert(ekey(a, b), ());
                }
            }
        }
    }

    /// At each corner on a kept edge, the ends of those it is on.
    fn along_kept(&self) -> HashMap<u32, Vec<u32>> {
        let mut out: HashMap<u32, Vec<u32>> = HashMap::default();
        for &(a, b) in self.kept.keys() {
            out.entry(a).or_default().push(b);
            out.entry(b).or_default().push(a);
        }
        out.values_mut().for_each(|v| v.sort_unstable());
        out
    }

    /// Edges to look at again.
    fn touch(&mut self, edges: &[(u32, u32)]) {
        self.to_flip.extend(edges);
        self.to_protect.extend(edges);
        self.to_refine.extend(edges);
    }

    /// Takes edge `key` out.
    fn remove_edge(&mut self, key: (u32, u32)) {
        self.edges.remove(&key);
        self.to_flip.extend(self.blocked.remove(&key).into_iter().flatten());
    }

    fn late(&self) -> bool {
        self.deadline.is_some_and(|d| std::time::Instant::now() > d)
    }

    fn replace_tri_on_edge(&mut self, key: (u32, u32), old: u32, new: u32) {
        if let Some(e) = self.edges.get_mut(&key) {
            if e[0] == old { e[0] = new } else if e[1] == old { e[1] = new }
        }
    }

    /// Rotate triangle `t` so that it reads (a, b, x); returns x.
    fn apex(&self, t: u32, a: u32, b: u32) -> Option<u32> {
        let tr = self.tris[t as usize];
        for k in 0..3 {
            if tr[k] == a && tr[(k + 1) % 3] == b {
                return Some(tr[(k + 2) % 3]);
            }
        }
        None
    }

    /// Split edge (a, b) at its midpoint. Returns the new vertex.
    fn split(&mut self, a: u32, b: u32) -> Option<u32> {
        self.split_at(a, b, 0.5)
    }

    /// Split edge a-b at the point a + s (b - a).
    fn split_at(&mut self, a: u32, b: u32, s: f64) -> Option<u32> {
        let key = ekey(a, b);
        let [t0, t1] = *self.edges.get(&key)?;
        if t1 == u32::MAX {
            return self.split_rim(t0, a, b, s);
        }
        // orient: t1 has a->b
        let (ta, tb) = if self.apex(t0, a, b).is_some() { (t0, t1) } else { (t1, t0) };
        let c = self.apex(ta, a, b)?;
        let d = self.apex(tb, b, a)?;
        let m = self.pts.len() as u32;
        let (pa, pb) = (self.pts[a as usize], self.pts[b as usize]);
        self.pts.push(add(pa, scale(sub(pb, pa), s)));
        let t3 = self.tris.len() as u32;
        let t4 = t3 + 1;
        self.tris[ta as usize] = [a, m, c];
        self.tris.push([m, b, c]);
        self.tris[tb as usize] = [b, m, d];
        self.tris.push([m, a, d]);
        self.remove_edge(key);
        if self.kept.remove(&key).is_some() {
            self.kept.insert(ekey(a, m), ());
            self.kept.insert(ekey(m, b), ());
        }
        self.edges.insert(ekey(a, m), [ta, t4]);
        self.edges.insert(ekey(m, b), [t3, tb]);
        self.edges.insert(ekey(m, c), [ta, t3]);
        self.edges.insert(ekey(m, d), [tb, t4]);
        self.replace_tri_on_edge(ekey(b, c), ta, t3);
        self.replace_tri_on_edge(ekey(a, d), tb, t4);
        self.touch(&[(a, m), (m, b), (m, c), (m, d), (b, c), (a, d), (a, c), (b, d)].map(|(a, b)| ekey(a, b)));
        Some(m)
    }

    /// The same for an edge with a triangle on one side only (of an open surface).
    fn split_rim(&mut self, t: u32, a: u32, b: u32, s: f64) -> Option<u32> {
        let m = self.pts.len() as u32;
        let (pa, pb) = (self.pts[a as usize], self.pts[b as usize]);
        let (a, b) = if self.apex(t, a, b).is_some() { (a, b) } else { (b, a) };
        let c = self.apex(t, a, b)?;
        self.pts.push(add(pa, scale(sub(pb, pa), s)));
        let t2 = self.tris.len() as u32;
        self.tris[t as usize] = [a, m, c];
        self.tris.push([m, b, c]);
        self.remove_edge(ekey(a, b));
        self.edges.insert(ekey(a, m), [t, u32::MAX]);
        self.edges.insert(ekey(m, b), [t2, u32::MAX]);
        self.edges.insert(ekey(m, c), [t, t2]);
        self.replace_tri_on_edge(ekey(b, c), t, t2);
        self.touch(&[(a, m), (m, b), (m, c), (b, c), (a, c)].map(|(a, b)| ekey(a, b)));
        Some(m)
    }

    fn normal(&self, t: u32) -> P3 {
        let f = self.tris[t as usize];
        let (a, b, c) = (self.pts[f[0] as usize], self.pts[f[1] as usize], self.pts[f[2] as usize]);
        cross(sub(b, a), sub(c, a))
    }

    /// Flip edge (a, b) if both triangles are coplanar and the flip makes them Delaunay.
    fn try_flip(&mut self, a: u32, b: u32) -> bool {
        let key = ekey(a, b);
        let Some(&[t0, t1]) = self.edges.get(&key) else { return false };
        if t1 == u32::MAX || self.kept.contains_key(&key) {
            return false;
        }
        let (ta, tb) = if self.apex(t0, a, b).is_some() { (t0, t1) } else { (t1, t0) };
        let (Some(c), Some(d)) = (self.apex(ta, a, b), self.apex(tb, b, a)) else { return false };
        if c == d {
            return false;
        }
        if self.edges.contains_key(&ekey(c, d)) {
            self.blocked.entry(ekey(c, d)).or_default().push(key);
            return false;
        }
        let n1 = self.normal(ta);
        let n2 = self.normal(tb);
        let (l1, l2) = (norm(n1), norm(n2));
        if l1 == 0.0 || l2 == 0.0 || dot3(n1, n2) < self.level * l1 * l2 {
            return false;
        }
        let p = |i: u32| self.pts[i as usize];
        let ang = |o: u32, x: u32, y: u32| {
            let (u, v) = (sub(p(x), p(o)), sub(p(y), p(o)));
            norm(cross(u, v)).datan2(dot3(u, v))
        };
        // (The sine of the two angles' sum tells which side of 180 degrees it is on, but where it
        // is next to nothing.)
        let part = |o: u32, x: u32, y: u32| {
            let (u, v) = (sub(p(x), p(o)), sub(p(y), p(o)));
            (norm(cross(u, v)), dot3(u, v))
        };
        let ((s1, c1), (s2, c2)) = (part(c, a, b), part(d, b, a));
        let sine = s1 * c2 + c1 * s2;
        let few = 1e-6 * (s1 + c1.abs()) * (s2 + c2.abs());
        if sine > few || !(sine < -few) && ang(c, a, b) + ang(d, b, a) <= std::f64::consts::PI + 1e-9 {
            return false;
        }
        // new triangles must keep the orientation
        let nn1 = cross(sub(p(d), p(a)), sub(p(c), p(a)));
        let nn2 = cross(sub(p(c), p(b)), sub(p(d), p(b)));
        if dot3(nn1, n1) <= 0.0 || dot3(nn2, n1) <= 0.0 {
            return false;
        }
        self.tris[ta as usize] = [a, d, c];
        self.tris[tb as usize] = [b, c, d];
        self.remove_edge(key);
        self.edges.insert(ekey(c, d), [ta, tb]);
        self.replace_tri_on_edge(ekey(a, d), tb, ta);
        self.replace_tri_on_edge(ekey(b, c), ta, tb);
        self.touch(&[(c, d), (a, d), (b, c), (a, c), (b, d)].map(|(a, b)| ekey(a, b)));
        true
    }

    /// Passes over the edges there are at the start of each, in order, flipping what can be, until
    /// one flips nothing.
    pub(crate) fn flip_all(&mut self) {
        // This pass's edges that were not there at its start, and those there then that are gone.
        let (mut born, mut gone): (HashMap<(u32, u32), ()>, HashMap<(u32, u32), ()>) = Default::default();
        for _ in 0..20 {
            if self.late() {
                return;
            }
            let mut now: std::collections::BinaryHeap<_> = std::mem::take(&mut self.to_flip).into_iter().map(std::cmp::Reverse).collect();
            born.clear();
            gone.clear();
            let mut later = Vec::new();
            let mut any = false;
            let mut last = None;
            while let Some(std::cmp::Reverse(key)) = now.pop() {
                if last == Some(key) {
                    continue;
                }
                last = Some(key);
                if !self.edges.contains_key(&key) || !self.try_flip(key.0, key.1) {
                    continue;
                }
                any = true;
                if !born.contains_key(&key) {
                    gone.insert(key, ());
                }
                // (`try_flip` puts the edge it makes first of the five it touches.)
                let made = self.to_flip[self.to_flip.len() - 5];
                if !gone.contains_key(&made) {
                    born.insert(made, ());
                }
                for e in self.to_flip.drain(..) {
                    if e > key && !born.contains_key(&e) { now.push(std::cmp::Reverse(e)) } else { later.push(e) }
                }
            }
            self.to_flip = later;
            if !any {
                break;
            }
        }
    }

    /// Collapse edges shorter than half the local size where that does not change the
    /// geometry: the vertex removed was made by refinement, and the vertex kept lies in the
    /// plane of every triangle that moves. Then compact.
    fn coarsen(&mut self, size: &SizeGrid, n_input: usize, scale_len: f64) {
        if self.late() {
            return;
        }
        let deadline = self.deadline;
        let n = self.pts.len();
        let mut vt: Vec<Vec<u32>> = vec![Vec::new(); n];
        for (t, f) in self.tris.iter().enumerate() {
            for &x in f {
                vt[x as usize].push(t as u32);
            }
        }
        let mut dead_t = vec![false; self.tris.len()];
        let mut dead_v = vec![false; n];
        let mut short: Vec<(f64, u32, u32)> = self
            .edges
            .keys()
            .filter_map(|&(a, b)| {
                let (pa, pb) = (self.pts[a as usize], self.pts[b as usize]);
                let l = dist(pa, pb);
                (l < 0.5 * size.at(mid(pa, pb))).then_some((l, a, b))
            })
            .collect();
        short.sort_unstable_by(|x, y| by_length(x, y));
        let tol = scale_len * 1e-12;
        let mut kept = self.along_kept();
        for (_, a0, b0) in short {
            for (v, w) in [(a0, b0), (b0, a0)] {
                if (v as usize) < n_input || dead_v[v as usize] || dead_v[w as usize] {
                    continue;
                }
                // One on a kept edge goes only along it, where that runs straight on.
                let beyond = match kept.get(&v).map(Vec::as_slice) {
                    None => None,
                    Some(&[x, y]) if x == w || y == w => {
                        let u = if x == w { y } else { x };
                        let (d, e) = (sub(self.pts[v as usize], self.pts[w as usize]), sub(self.pts[u as usize], self.pts[v as usize]));
                        if dot3(d, e) <= 0.0 || norm(cross(d, e)) > 1e-9 * norm(d) * norm(e) {
                            continue;
                        }
                        Some(u)
                    }
                    _ => continue,
                };
                let tv: Vec<u32> = vt[v as usize].iter().copied().filter(|&t| !dead_t[t as usize]).collect();
                let shared: Vec<u32> = tv.iter().copied().filter(|&t| self.tris[t as usize].contains(&w)).collect();
                if shared.len() != 2 {
                    continue;
                }
                // link condition
                let nb = |x: u32, vt: &Vec<Vec<u32>>, dead_t: &Vec<bool>| -> Vec<u32> {
                    let mut s: Vec<u32> = vt[x as usize].iter().filter(|&&t| !dead_t[t as usize]).flat_map(|&t| self.tris[t as usize]).filter(|&y| y != x).collect();
                    s.sort_unstable();
                    s.dedup();
                    s
                };
                let nv = nb(v, &vt, &dead_t);
                let nw = nb(w, &vt, &dead_t);
                let common = nv.iter().filter(|x| nw.binary_search(x).is_ok()).count();
                if common != 2 {
                    continue;
                }
                let pw = self.pts[w as usize];
                let hloc = size.at(pw);
                let mut ok = true;
                for &t in &tv {
                    if shared.contains(&t) {
                        continue;
                    }
                    let f = self.tris[t as usize];
                    let p = f.map(|x| self.pts[x as usize]);
                    let nrm = cross(sub(p[1], p[0]), sub(p[2], p[0]));
                    let ln = norm(nrm);
                    if ln == 0.0 || (dot3(sub(pw, p[0]), nrm) / ln).abs() > tol {
                        ok = false;
                        break;
                    }
                    let q = f.map(|x| if x == v { pw } else { self.pts[x as usize] });
                    let nn = cross(sub(q[1], q[0]), sub(q[2], q[0]));
                    // keeps orientation, not too thin, no long edges
                    if dot3(nn, nrm) <= 0.0 || norm(nn) < 0.05 * ln.min(hloc * hloc) {
                        ok = false;
                        break;
                    }
                    for k in 0..3 {
                        if dist(q[k], q[(k + 1) % 3]) > 1.25 * hloc {
                            ok = false;
                        }
                    }
                    if !ok {
                        break;
                    }
                }
                if !ok {
                    continue;
                }
                for &t in &shared {
                    dead_t[t as usize] = true;
                }
                for &t in &tv {
                    if dead_t[t as usize] {
                        continue;
                    }
                    for x in self.tris[t as usize].iter_mut() {
                        if *x == v {
                            *x = w;
                        }
                    }
                    vt[w as usize].push(t);
                }
                if let Some(u) = beyond {
                    kept.remove(&v);
                    for (at, now) in [(u, w), (w, u)] {
                        if let Some(x) = kept.get_mut(&at).and_then(|e| e.iter_mut().find(|x| **x == v)) {
                            *x = now;
                        }
                    }
                }
                dead_v[v as usize] = true;
                break;
            }
        }
        // compact
        let mut newid = vec![u32::MAX; n];
        let mut pts = Vec::new();
        let mut tris = Vec::new();
        for (t, f) in self.tris.iter().enumerate() {
            if dead_t[t] {
                continue;
            }
            tris.push(f.map(|x| {
                if newid[x as usize] == u32::MAX {
                    newid[x as usize] = pts.len() as u32;
                    pts.push(self.pts[x as usize]);
                }
                newid[x as usize]
            }));
        }
        // keep input vertices first so `n_input` stays meaningful
        let mut order: Vec<u32> = (0..n as u32).filter(|&i| newid[i as usize] != u32::MAX).collect();
        order.sort_by_key(|&i| (i as usize >= n_input, i));
        let mut remap = vec![u32::MAX; n];
        let mut pts2 = Vec::with_capacity(order.len());
        for (k, &i) in order.iter().enumerate() {
            remap[i as usize] = k as u32;
            pts2.push(self.pts[i as usize]);
        }
        let back: Vec<u32> = {
            let mut b = vec![0u32; pts.len()];
            for i in 0..n {
                if newid[i] != u32::MAX {
                    b[newid[i] as usize] = remap[i];
                }
            }
            b
        };
        let tris = tris.into_iter().map(|f| f.map(|x| back[x as usize])).collect();
        *self = SurfMesh::new(pts2, tris);
        self.deadline = deadline;
        self.kept = kept.iter().flat_map(|(&a, e)| e.iter().map(move |&b| (a, b))).map(|(a, b)| (ekey(remap[a as usize], remap[b as usize]), ())).collect();
    }

    /// Move each vertex made by refinement a little within its facet (or along its crease),
    /// deterministically. Refinement splits at midpoints, so parallel faces get mirror-image
    /// vertex patterns; four such vertices are cospherical and Delaunay would join them into
    /// a flat element through the interior. A shift of 4% of the shortest incident edge
    /// breaks the symmetry without changing the surface.
    fn jitter(&mut self, n_input: usize) {
        let all: Vec<(u32, u32)> = self.edges.keys().copied().collect();
        self.touch(&all);
        self.blocked.clear();
        let mut vt: Vec<Vec<u32>> = vec![Vec::new(); self.pts.len()];
        for (t, f) in self.tris.iter().enumerate() {
            for &x in f {
                vt[x as usize].push(t as u32);
            }
        }
        let kept = self.along_kept();
        for x in n_input..self.pts.len() {
            let inc = &vt[x];
            if inc.is_empty() {
                continue;
            }
            let normals: Vec<P3> = inc.iter().map(|&t| unit(self.normal(t))).collect();
            let mut distinct: Vec<P3> = Vec::new();
            for n in &normals {
                if !distinct.iter().any(|m| dot3(*m, *n) > 1.0 - 1e-12) {
                    distinct.push(*n);
                }
            }
            let mut emin = f64::INFINITY;
            for &t in inc {
                for &y in &self.tris[t as usize] {
                    if y as usize != x {
                        emin = emin.min(dist(self.pts[y as usize], self.pts[x]));
                    }
                }
            }
            // a deterministic pseudo-random direction per vertex
            let mut s = (x as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15) ^ 0xd1b5_4a32_d192_ed03;
            let mut r = [0.0; 3];
            for k in 0..3 {
                s ^= s >> 31;
                s = s.wrapping_mul(0xbf58_476d_1ce4_e5b9);
                s ^= s >> 27;
                r[k] = (s >> 11) as f64 / (1u64 << 53) as f64 - 0.5;
            }
            let dir = match distinct.len() {
                _ if kept.contains_key(&(x as u32)) => {
                    let ends = &kept[&(x as u32)];
                    let e = unit(sub(self.pts[ends[ends.len() - 1] as usize], self.pts[ends[0] as usize]));
                    scale(e, if dot3(r, e) >= 0.0 { 1.0 } else { -1.0 })
                }
                1 => {
                    let n = distinct[0];
                    sub(r, scale(n, dot3(r, n)))
                }
                2 => {
                    let e = unit(cross(distinct[0], distinct[1]));
                    scale(e, if dot3(r, e) >= 0.0 { 1.0 } else { -1.0 })
                }
                _ => continue,
            };
            let l = norm(dir);
            if l == 0.0 || !emin.is_finite() {
                continue;
            }
            let p0 = self.pts[x];
            self.pts[x] = add(p0, scale(dir, 0.04 * emin / l));
            // keep every incident triangle facing the same way and not much thinner
            let ok = inc.iter().zip(&normals).all(|(&t, n0)| {
                let n = self.normal(t);
                dot3(unit(n), *n0) > 0.999
            });
            if !ok {
                self.pts[x] = p0;
            }
        }
    }

    /// Split crease edges (between faces that are not coplanar) whose opposite angle in
    /// either face is 90 degrees or more. Such an edge is not Gabriel: no empty sphere passes
    /// through it, so the volume mesh could not contain it.
    /// Each such edge is split at the foot of the perpendicular from the obtuse apex, which
    /// leaves two right triangles there and makes the opposite angles across the crease only
    /// smaller, so the process ends.
    ///
    /// A shallow crease (under 25 degrees: between facets of a curved surface) is split only
    /// when it is not locally Delaunay (its two opposite angles add up to more than 180
    /// degrees). Facets of a curved surface meet at right angles all along a fillet strip,
    /// and splitting each of those cascaded into ever smaller triangles (a fine FEA mesh of
    /// a 0.8 mm fillet ran for minutes). Edges shorter than 1e-5 of the model are never split.
    fn protect_creases(&mut self, cap: usize, scale_len: f64) {
        let cap = cap.min(4 * self.pts.len() + 1000);
        let min_l2 = (1e-5 * scale_len).powi(2);
        let shallow = 25f64.to_radians().dcos();
        for _ in 0..30 {
            if self.late() {
                return;
            }
            let mut todo = Vec::new();
            self.to_protect.sort_unstable();
            self.to_protect.dedup();
            for (a, b) in std::mem::take(&mut self.to_protect) {
                let Some(&[t0, t1]) = self.edges.get(&(a, b)) else { continue };
                if t1 == u32::MAX {
                    continue;
                }
                let (n1, n2) = (self.normal(t0), self.normal(t1));
                let (l1, l2) = (norm(n1), norm(n2));
                if l1 == 0.0 || l2 == 0.0 || dot3(n1, n2) >= (1.0 - 1e-12) * l1 * l2 && !self.kept.contains_key(&(a, b)) {
                    continue;
                }
                let pa = self.pts[a as usize];
                let pb = self.pts[b as usize];
                let ab = sub(pb, pa);
                let l2ab = dot3(ab, ab);
                if l2ab < min_l2 {
                    continue;
                }
                // the most obtuse apex decides where to cut
                let apex: Vec<P3> = [t0, t1].iter().map(|&t| self.pts[*self.tris[t as usize].iter().find(|&&x| x != a && x != b).unwrap() as usize]).collect();
                if dot3(n1, n2) > shallow * l1 * l2 {
                    let ang = |pc: P3| {
                        let (u, v) = (sub(pa, pc), sub(pb, pc));
                        norm(cross(u, v)).datan2(dot3(u, v))
                    };
                    if ang(apex[0]) + ang(apex[1]) <= std::f64::consts::PI + 1e-9 {
                        continue;
                    }
                }
                let mut best: Option<(f64, f64)> = None;
                for &pc in &apex {
                    let (ca, cb) = (sub(pa, pc), sub(pb, pc));
                    let cosc = dot3(ca, cb) / (norm(ca) * norm(cb)).max(1e-300);
                    if cosc < -1e-6 && best.map_or(true, |(bc, _)| cosc < bc) {
                        let s = dot3(sub(pc, pa), ab) / l2ab;
                        best = Some((cosc, s));
                    }
                }
                if let Some((_, s)) = best {
                    // the new point must stay clear of both apexes and both ends
                    let clear = |s: f64| (0.1..=0.9).contains(&s) && apex.iter().all(|&q| {
                        let d = dist(add(pa, scale(ab, s)), q);
                        d * d >= 0.01 * l2ab
                    });
                    let s = if clear(s) { Some(s) } else if clear(0.5) { Some(0.5) } else { None };
                    if let Some(s) = s {
                        todo.push((l2ab, a, b, s));
                    }
                }
            }
            // (Those not split below are to be looked at again.)
            self.to_protect.extend(todo.iter().map(|t| (t.1, t.2)));
            if todo.is_empty() || self.pts.len() > cap {
                break;
            }
            todo.sort_by(|x, y| y.0.partial_cmp(&x.0).unwrap().then((x.1, x.2).cmp(&(y.1, y.2))));
            // one split per triangle per pass: a split changes the apexes the others were
            // computed with
            let mut touched = vec![false; self.tris.len()];
            for (_, a, b, s) in todo {
                let Some(&[t0, t1]) = self.edges.get(&ekey(a, b)) else { continue };
                // A triangle made by a split earlier in this pass (past the end of `touched`)
                // counts as touched: its apexes are new too.
                let seen = |t: u32| touched.get(t as usize).copied().unwrap_or(true);
                if seen(t0) || seen(t1) {
                    continue;
                }
                touched[t0 as usize] = true;
                touched[t1 as usize] = true;
                // orientation of s is relative to (a, b) as stored in the key
                self.split_at(a, b, s);
            }
            self.flip_all();
        }
    }

    /// Split the rims and creases longer than the size field allows, and nothing else: in a long
    /// strip between two of them the edges across are longer still, and splitting those first
    /// leaves ever thinner triangles.
    pub(crate) fn refine_creases(&mut self, size: &SizeGrid, cap: usize) {
        let mut todo: Vec<(u32, u32)> = self.edges.iter().filter(|(e, t)| t[1] == u32::MAX || self.kept.contains_key(e) || {
            let (n1, n2) = (self.normal(t[0]), self.normal(t[1]));
            dot3(n1, n2) < self.level * norm(n1) * norm(n2)
        }).map(|e| *e.0).collect();
        todo.sort_unstable();
        while let Some((a, b)) = todo.pop() {
            let (pa, pb) = (self.pts[a as usize], self.pts[b as usize]);
            if dist(pa, pb) <= size.at(mid(pa, pb)) * 1.25 || self.pts.len() > cap {
                continue;
            }
            if let Some(m) = self.split(a, b) {
                todo.push(ekey(a, m));
                todo.push(ekey(m, b));
            }
        }
        self.flip_all();
    }

    /// Split every edge longer than the size field allows, longest first.
    pub(crate) fn refine(&mut self, size: &SizeGrid, cap: usize) {
        loop {
            if self.late() {
                return;
            }
            self.to_refine.sort_unstable();
            self.to_refine.dedup();
            let mut long: Vec<(f64, u32, u32)> = std::mem::take(&mut self.to_refine)
                .iter()
                .filter(|e| self.edges.contains_key(e))
                .filter_map(|&(a, b)| {
                    let (pa, pb) = (self.pts[a as usize], self.pts[b as usize]);
                    let l = dist(pa, pb);
                    let h = size.at(mid(pa, pb));
                    (l > h * 1.25).then_some((l, a, b))
                })
                .collect();
            self.to_refine.extend(long.iter().map(|l| (l.1, l.2)));
            if long.is_empty() || self.pts.len() > cap {
                break;
            }
            long.sort_unstable_by(|x, y| by_length(&(y.0, x.1, x.2), &(x.0, y.1, y.2)));
            // split only the longer part of the list each round, then restore the Delaunay
            // property, so later splits act on well-shaped triangles (splitting edges of
            // skinny triangles cascades into tiny edges)
            let lmax = long[0].0;
            for (l, a, b) in long {
                if self.pts.len() > cap || l < 0.6 * lmax {
                    break;
                }
                if self.edges.contains_key(&ekey(a, b)) {
                    self.split(a, b);
                }
            }
            self.flip_all();
        }
    }
}

// ---------------------------------------------------------------------------------------
// Delaunay tetrahedralisation (Bowyer-Watson)

const NONE: u32 = u32::MAX;

#[derive(Clone)]
struct Delaunay {
    pts: Vec<P3>,
    tets: Vec<[u32; 4]>,
    nbr: Vec<[u32; 4]>,
    dead: Vec<bool>,
    free: Vec<u32>,
    stamp: Vec<u32>,
    cur: u32,
    last: u32,
    n_super_start: u32,
    // scratch
    cavity: Vec<u32>,
    stack: Vec<u32>,
    faces: Vec<(u32, [u32; 4], usize, u32)>,
    /// Edge links: (min, max) -> (tet, local face index).
    links: Vec<((u32, u32), u32, usize)>,
    /// A table of them by edge: whose turn a seat was taken in, the link there, its edge.
    seats: Vec<(u32, u32, u64)>,
    sitting: u32,
}

/// What a round's tetrahedra are after the surface's points, before the inside's: the next
/// round's surface has the same points and a few more after them.
struct Started {
    dt: Delaunay,
    pts: Vec<P3>,
    id_of: Vec<u32>,
    failed: usize,
}

impl Delaunay {
    fn new(lo: P3, hi: P3) -> Delaunay {
        let c = mid(lo, hi);
        let r = norm(sub(hi, lo)).max(1e-9) * 0.5;
        let s = 30.0 * r;
        // regular tetrahedron around c
        let sv = [
            add(c, scale([1.0, 1.0, 1.0], s)),
            add(c, scale([1.0, -1.0, -1.0], s)),
            add(c, scale([-1.0, 1.0, -1.0], s)),
            add(c, scale([-1.0, -1.0, 1.0], s)),
        ];
        let mut d = Delaunay {
            pts: sv.to_vec(),
            tets: vec![],
            nbr: vec![],
            dead: vec![],
            free: vec![],
            stamp: vec![],
            cur: 0,
            last: 0,
            n_super_start: 0,
            cavity: vec![],
            stack: vec![],
            faces: vec![],
            links: vec![],
            seats: vec![],
            sitting: 0,
        };
        let mut t = [0u32, 1, 2, 3];
        if orient(sv[0], sv[1], sv[2], sv[3]) < 0.0 {
            t.swap(2, 3);
        }
        d.tets.push(t);
        d.nbr.push([NONE; 4]);
        d.dead.push(false);
        d.stamp.push(0);
        d
    }

    #[inline]
    fn p(&self, i: u32) -> P3 {
        self.pts[i as usize]
    }

    /// Signed volume of tet t with vertex i replaced by q.
    #[inline]
    fn orient_rep(&self, t: u32, i: usize, q: P3) -> f64 {
        let v = self.tets[t as usize];
        let mut pp = [self.p(v[0]), self.p(v[1]), self.p(v[2]), self.p(v[3])];
        pp[i] = q;
        orient_robust(pp[0], pp[1], pp[2], pp[3])
    }

    fn locate(&self, q: P3) -> u32 {
        let mut t = self.last;
        if self.dead[t as usize] {
            t = (0..self.tets.len() as u32).find(|&i| !self.dead[i as usize]).unwrap();
        }
        let limit = 4 * (self.tets.len() as f64).sqrt() as usize + 2000;
        let mut seed = (q[0].to_bits() ^ q[1].to_bits().rotate_left(21) ^ q[2].to_bits().rotate_left(42)) as usize;
        for _ in 0..limit {
            let mut moved = false;
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            let off = (seed >> 33) % 4;
            for kk in 0..4 {
                let i = (kk + off) % 4;
                if self.orient_rep(t, i, q) < 0.0 {
                    let n = self.nbr[t as usize][i];
                    if n != NONE {
                        t = n;
                        moved = true;
                        break;
                    }
                }
            }
            if !moved {
                return t;
            }
        }
        // fall back to a scan
        let mut best = (t, f64::NEG_INFINITY);
        for i in 0..self.tets.len() as u32 {
            if self.dead[i as usize] {
                continue;
            }
            let m = (0..4).map(|k| self.orient_rep(i, k, q)).fold(f64::INFINITY, f64::min);
            if m >= 0.0 {
                return i;
            }
            if m > best.1 {
                best = (i, m);
            }
        }
        best.0
    }

    #[inline]
    fn visible(&self, t: u32, i: usize, q: P3) -> bool {
        self.orient_rep(t, i, q) > 0.0
    }

    fn conflict(&self, t: u32, q: P3) -> bool {
        let v = self.tets[t as usize];
        insphere_robust(self.p(v[0]), self.p(v[1]), self.p(v[2]), self.p(v[3]), q) > 0.0
    }

    fn alloc(&mut self, v: [u32; 4]) -> u32 {
        if let Some(t) = self.free.pop() {
            self.tets[t as usize] = v;
            self.nbr[t as usize] = [NONE; 4];
            self.dead[t as usize] = false;
            t
        } else {
            self.tets.push(v);
            self.nbr.push([NONE; 4]);
            self.dead.push(false);
            self.stamp.push(0);
            (self.tets.len() - 1) as u32
        }
    }

    /// Makes the new tetrahedra that share a face each other's neighbours: two with the same link.
    /// False when more than two have the same (or there are too many).
    fn join(&mut self, links: &[((u32, u32), u32, usize)]) -> bool {
        const ROOM: usize = 1024;
        const TWICE: u32 = u32::MAX;
        if links.len() > ROOM / 2 {
            return false;
        }
        self.seats.resize(ROOM, (0, 0, 0));
        self.sitting = self.sitting.wrapping_add(1);
        if self.sitting == 0 {
            self.seats.fill((0, 0, 0));
            self.sitting = 1;
        }
        for (l, &((a, b), t, k)) in links.iter().enumerate() {
            let edge = (a as u64) << 32 | b as u64;
            let mut at = (edge.wrapping_mul(0x9e37_79b9_7f4a_7c15) >> 54) as usize;
            loop {
                let seat = &mut self.seats[at];
                if seat.0 != self.sitting {
                    *seat = (self.sitting, l as u32, edge);
                    break;
                }
                if seat.2 == edge {
                    if seat.1 == TWICE {
                        return false;
                    }
                    let (_, t2, k2) = links[seat.1 as usize];
                    seat.1 = TWICE;
                    self.nbr[t as usize][k] = t2;
                    self.nbr[t2 as usize][k2] = t;
                    break;
                }
                at = (at + 1) % ROOM;
            }
        }
        true
    }

    /// Insert a point. Returns its index, or the index of an existing point it duplicates,
    /// or None if the cavity could not be made valid.
    fn insert(&mut self, q: P3, dup_tol: f64) -> Option<u32> {
        let t0 = self.locate(q);
        let v0 = self.tets[t0 as usize];
        for &vi in &v0 {
            if dist(self.p(vi), q) <= dup_tol {
                return Some(vi);
            }
        }
        // First try the usual repair (shrink the cavity until q sees every boundary face);
        // if that fails, for instance because q landed in a flat tetrahedron, grow it across
        // the faces q does not see instead.
        if let Some(k) = self.insert_from(t0, q, false) {
            return Some(k);
        }
        self.insert_from(t0, q, true)
    }

    fn insert_from(&mut self, t0: u32, q: P3, expand: bool) -> Option<u32> {
        // grow cavity
        self.cur = self.cur.wrapping_add(2);
        if self.cur < 2 {
            self.stamp.iter_mut().for_each(|s| *s = 0);
            self.cur = 2;
        }
        let incav = self.cur;
        self.cavity.clear();
        self.stack.clear();
        self.stamp[t0 as usize] = incav;
        self.cavity.push(t0);
        self.stack.push(t0);
        while let Some(t) = self.stack.pop() {
            for i in 0..4 {
                let n = self.nbr[t as usize][i];
                if n == NONE || self.stamp[n as usize] == incav || self.stamp[n as usize] == incav + 1 {
                    continue;
                }
                if self.conflict(n, q) {
                    self.stamp[n as usize] = incav;
                    self.cavity.push(n);
                    self.stack.push(n);
                } else {
                    self.stamp[n as usize] = incav + 1; // tested, not in cavity
                }
            }
        }
        // repair: every boundary face must see q
        // each round moves one tet in or out; allow enough for a big cavity
        let max_rounds = 50 + 3 * self.cavity.len();
        for _round in 0..max_rounds {
            let mut bad: Option<(u32, usize)> = None;
            'outer: for &t in &self.cavity {
                if self.stamp[t as usize] != incav {
                    continue;
                }
                for i in 0..4 {
                    let n = self.nbr[t as usize][i];
                    let inside = n != NONE && self.stamp[n as usize] == incav;
                    if !inside && !self.visible(t, i, q) {
                        bad = Some((t, i));
                        break 'outer;
                    }
                }
            }
            let Some((t, i)) = bad else { break };
            if t == t0 || expand {
                // q on/over a face of its own tet: take the neighbour in
                let n = self.nbr[t as usize][i];
                if n == NONE {
                    return None;
                }
                self.stamp[n as usize] = incav;
                self.cavity.push(n);
            } else {
                self.stamp[t as usize] = incav + 1;
                // keep the cavity connected to t0
                let mut keep = vec![t0];
                let mut reach = std::collections::HashSet::new();
                reach.insert(t0);
                while let Some(x) = keep.pop() {
                    for k in 0..4 {
                        let n = self.nbr[x as usize][k];
                        if n != NONE && self.stamp[n as usize] == incav && reach.insert(n) {
                            keep.push(n);
                        }
                    }
                }
                for &c in &self.cavity {
                    if self.stamp[c as usize] == incav && !reach.contains(&c) {
                        self.stamp[c as usize] = incav + 1;
                    }
                }
            }
            self.cavity.retain(|&c| self.stamp[c as usize] == incav);
            if _round + 1 == max_rounds {
                return None;
            }
        }
        self.cavity.retain(|&c| self.stamp[c as usize] == incav);
        if self.cavity.is_empty() {
            return None;
        }
        let qi = self.pts.len() as u32;
        self.pts.push(q);
        // create new tets on boundary faces
        let cav = std::mem::take(&mut self.cavity);
        let mut faces = std::mem::take(&mut self.faces); // (old tet, its corners, face idx, outer nbr)
        faces.clear();
        for &t in &cav {
            for i in 0..4 {
                let n = self.nbr[t as usize][i];
                let inside = n != NONE && self.stamp[n as usize] == incav;
                if !inside {
                    faces.push((t, self.tets[t as usize], i, n));
                }
            }
        }
        for &t in &cav {
            self.dead[t as usize] = true;
        }
        let mut first = NONE;
        // edge links: (min, max) -> (tet, local face index)
        let mut links = std::mem::take(&mut self.links);
        links.clear();
        for &(old, mut v, i, n) in &faces {
            v[i] = qi;
            let nt = self.alloc(v);
            self.stamp[nt as usize] = 0;
            self.nbr[nt as usize][i] = n;
            if n != NONE {
                // point n's back-reference at nt: the face of n shared with the old tet
                let nb = &mut self.nbr[n as usize];
                for k in 0..4 {
                    if nb[k] == old {
                        nb[k] = nt;
                        break;
                    }
                }
            }
            for k in 0..4 {
                if k == i {
                    continue;
                }
                // face opposite k contains q and the two vertices other than k and q
                let m = (0..4).find(|&m| m != k && m != i).unwrap();
                let (a, b) = (v[m], v[6 - k - i - m]);
                links.push((ekey(a, b), nt, k));
            }
            if first == NONE {
                first = nt;
            }
        }
        if !self.join(&links) {
            // An edge of more than two faces: joined two by two, in order.
            links.iter().for_each(|&(_, t, k)| self.nbr[t as usize][k] = NONE);
            links.sort_unstable_by_key(|l| l.0);
            let mut j = 0;
            while j + 1 < links.len() {
                if links[j].0 == links[j + 1].0 {
                    let (a, ka) = (links[j].1, links[j].2);
                    let (b, kb) = (links[j + 1].1, links[j + 1].2);
                    self.nbr[a as usize][ka] = b;
                    self.nbr[b as usize][kb] = a;
                    j += 2;
                } else {
                    j += 1;
                }
            }
        }
        // free the old tets only now, so no new tet reuses a slot still named by a neighbour
        self.free.extend_from_slice(&cav);
        self.cavity = cav;
        self.last = first;
        (self.faces, self.links) = (faces, links);
        Some(qi)
    }

    fn alive(&self) -> impl Iterator<Item = u32> + '_ {
        (0..self.tets.len() as u32).filter(|&t| !self.dead[t as usize])
    }
}

fn morton_sort(pts: &mut [(P3, u32)], lo: P3, hi: P3) {
    let ext = sub(hi, lo);
    let s = ext[0].max(ext[1]).max(ext[2]).max(1e-12);
    let spread = |mut x: u64| {
        x &= 0x1fffff;
        x = (x | x << 32) & 0x1f00000000ffff;
        x = (x | x << 16) & 0x1f0000ff0000ff;
        x = (x | x << 8) & 0x100f00f00f00f00f;
        x = (x | x << 4) & 0x10c30c30c30c30c3;
        x = (x | x << 2) & 0x1249249249249249;
        x
    };
    let code = |p: P3| {
        let q = |k: usize| (((p[k] - lo[k]) / s).clamp(0.0, 1.0) * 2097151.0) as u64;
        spread(q(0)) | spread(q(1)) << 1 | spread(q(2)) << 2
    };
    pts.sort_by_cached_key(|(p, _)| code(*p));
}

// ---------------------------------------------------------------------------------------
// Interior points

fn interior_points(index: &TriIndex, lo: P3, hi: P3, size: &SizeGrid, cap: usize) -> Vec<P3> {
    let ext = sub(hi, lo);
    // Shift the lattice off the box corner by an irrational fraction of the size, so lattice
    // points never line up with the (often regular) surface samples: aligned points make
    // flat tetrahedra.
    // The root cell is a power-of-two multiple of the coarsest size, so a uniform field gives
    // leaves of exactly that size (BCC spacing = h).
    let hmax = size.vals.iter().copied().fold(0.0f64, f64::max).max(1e-12);
    let lo = sub(lo, [0.3819660 * hmax, 0.2360680 * hmax, 0.4142136 * hmax]);
    let need = ext[0].max(ext[1]).max(ext[2]) + 1.5 * hmax;
    let levels = (need / hmax).dlog2().ceil().max(0.0) as i32;
    let root = hmax * 2f64.powi(levels);
    let hmin = size.min_value().max(root * 1e-5);
    let maxdepth = ((root / hmin).dlog2().ceil() as i32 + 1).clamp(1, 24) as u32;
    let unit = root / (1u64 << (maxdepth + 1)) as f64;
    let mut seen: HashMap<(i64, i64, i64), ()> = HashMap::default();
    let mut out = Vec::new();
    // A cell's points to look at, each with the room it needs; `None` ends a cell.
    let mut asked: Vec<Option<(P3, f64)>> = Vec::new();
    let cand = |p: P3, h: f64, asked: &mut Vec<Option<(P3, f64)>>, seen: &mut HashMap<(i64, i64, i64), ()>| {
        let key = (((p[0] - lo[0]) / unit).round() as i64, ((p[1] - lo[1]) / unit).round() as i64, ((p[2] - lo[2]) / unit).round() as i64);
        if seen.insert(key, ()).is_some() {
            return;
        }
        let hl = size.at(p).min(h);
        // small deterministic jitter breaks the remaining regularity
        let mut hsh = (key.0 as u64).wrapping_mul(0x9E3779B97F4A7C15) ^ (key.1 as u64).wrapping_mul(0xC2B2AE3D27D4EB4F) ^ (key.2 as u64).wrapping_mul(0x165667B19E3779F9);
        let mut jit = [0.0; 3];
        for j in jit.iter_mut() {
            hsh ^= hsh >> 29;
            hsh = hsh.wrapping_mul(0xBF58476D1CE4E5B9);
            *j = ((hsh >> 11) as f64 / (1u64 << 53) as f64 - 0.5) * 0.08 * hl;
        }
        asked.push(Some((add(p, jit), 0.6 * hl)));
    };
    // Takes in those with room, cell by cell until there are more than `cap`: whether there are.
    let take = |asked: &mut Vec<Option<(P3, f64)>>, out: &mut Vec<P3>| {
        let good = crate::pool::runs(asked.len(), 128, |k| asked[k].is_some_and(|(p, room)| !index.nearer(p, room, false) && index.inside(p)));
        for (ask, good) in asked.drain(..).zip(good) {
            match ask {
                Some((p, _)) if good => out.push(p),
                None if out.len() > cap => return true,
                _ => {}
            }
        }
        false
    };
    // iterative octree
    let mut stack = vec![(lo, root, 0u32)];
    while let Some((c0, s, depth)) = stack.pop() {
        if asked.len() > 8192 && take(&mut asked, &mut out) {
            return out;
        }
        let center = add(c0, [s * 0.5; 3]);
        let h = size.at(center);
        let half_diag = s * 0.8660254;
        if !index.nearer(center, half_diag, true) && !index.inside(center) {
            continue; // wholly outside
        }
        if s > 1.41 * h && depth < maxdepth {
            let hs = s * 0.5;
            for k in 0..8 {
                let o = [c0[0] + hs * (k & 1) as f64, c0[1] + hs * ((k >> 1) & 1) as f64, c0[2] + hs * ((k >> 2) & 1) as f64];
                stack.push((o, hs, depth + 1));
            }
            continue;
        }
        cand(center, s, &mut asked, &mut seen);
        for k in 0..8 {
            let p = [c0[0] + s * (k & 1) as f64, c0[1] + s * ((k >> 1) & 1) as f64, c0[2] + s * ((k >> 2) & 1) as f64];
            cand(p, s, &mut asked, &mut seen);
        }
        asked.push(None);
    }
    take(&mut asked, &mut out);
    out
}

// ---------------------------------------------------------------------------------------
// The mesher

/// Estimated tetrahedron count for a volume and a uniform size (BCC-like fill).
pub fn estimate_tets(volume: f64, h: f64) -> usize {
    (volume / (h * h * h) * 12.5).max(1.0) as usize
}

/// Build a tetrahedral mesh of the solid bounded by the closed, outward-facing triangle mesh
/// (`vertices`, `triangles`), with element sizes following `size`.
pub fn tetrahedralize(vertices: &[P3], triangles: &[[u32; 3]], size: &SizeGrid, opts: &TetMeshOptions) -> Result<TetMesh, MeshError> {
    let closed = without_steps(vertices, triangles);
    let given = (closed.as_deref().unwrap_or(vertices), triangles);
    // merge exactly duplicated vertices
    let (vertices, triangles, whose) = weld_of(given.0, given.1);
    check_closed(&vertices, &triangles)?;
    let svol = enclosed_volume(&vertices, &triangles);
    if svol.abs() < 1e-300 {
        return Err(MeshError::Empty);
    }
    if svol < 0.0 {
        return Err(MeshError::InsideOut);
    }
    // element-count guard (with the smallest size as a worst case on a fraction of the volume)
    let hmean = {
        let n = size.vals.len() as f64;
        (size.vals.iter().map(|h| 1.0 / (h * h * h)).sum::<f64>() / n).dpowf(-1.0 / 3.0)
    };
    let est = estimate_tets(svol, hmean);
    // (Where the points are counted below, only what is hopeless is refused by this: it spreads the solid
    // evenly over its box, and an L with fine elements at its root was taken for ten times what it was.)
    let roughly = if opts.strict_cap { opts.max_tets.saturating_mul(20) } else { opts.max_tets };
    if est > roughly {
        let suggested = hmean * (est as f64 / opts.max_tets as f64).dcbrt();
        return Err(MeshError::TooManyElements { estimated: est, cap: opts.max_tets, suggested_size: suggested });
    }
    let index = TriIndex::new(&vertices, &triangles);
    let mut lo = [f64::INFINITY; 3];
    let mut hi = [f64::NEG_INFINITY; 3];
    for p in &vertices {
        for k in 0..3 {
            lo[k] = lo[k].min(p[k]);
            hi[k] = hi[k].max(p[k]);
        }
    }
    let scale_len = norm(sub(hi, lo));
    let size = &surface_adapted(size, &vertices, &triangles, lo, hi, &index, opts.walls, opts.grade);
    let hmean2 = {
        let n = size.vals.len() as f64;
        (size.vals.iter().map(|h| 1.0 / (h * h * h)).sum::<f64>() / n).dpowf(-1.0 / 3.0)
    };
    let est = estimate_tets(svol, hmean2);
    if std::env::var_os("PLOCEUS_SIM_DEBUG").is_some() {
        eprintln!("  estimated {est} tets (cap {}), walls {}", opts.max_tets, opts.walls);
    }
    // (That spreads the solid's volume evenly over its box: far too many for a thin shell, too
    // few for one with fine rounds. Counted from the points themselves below, where asked to.)
    if est > roughly {
        let suggested = hmean * (est as f64 / opts.max_tets as f64).dcbrt();
        return Err(MeshError::TooManyElements { estimated: est, cap: opts.max_tets, suggested_size: suggested });
    }
    let mut surf = SurfMesh::new(vertices.clone(), triangles.clone());
    surf.deadline = opts.deadline;
    if !opts.areas.is_empty() {
        surf.keep(given.0, given.1, &opts.areas);
    }
    let late = |stage: &'static str| -> Result<(), MeshError> {
        match opts.deadline {
            Some(d) if std::time::Instant::now() > d => Err(MeshError::Budget { stage, missing: 0, at: None }),
            _ => Ok(()),
        }
    };
    let dbg = std::env::var_os("PLOCEUS_SIM_DEBUG").is_some();
    let t_start = std::time::Instant::now();
    let cap = opts.max_tets;
    let n_input = vertices.len();
    surf.refine(size, cap);
    for _ in 0..3 {
        surf.coarsen(size, n_input, scale_len);
        surf.flip_all();
        surf.refine(size, cap);
    }
    late("refining the surface")?;
    surf.protect_creases(cap, scale_len);
    late("protecting the surface's creases")?;
    surf.jitter(n_input);
    let mut interior = interior_points(&index, lo, hi, size, cap);
    if dbg {
        eprintln!("  surface {} points, interior {} points, {:?}", surf.pts.len(), interior.len(), t_start.elapsed());
    }
    late("placing the inside points")?;
    if opts.strict_cap {
        let est = tets_for_points(surf.pts.len(), interior.len());
        if dbg {
            eprintln!("  {} points: about {est} tets (cap {})", surf.pts.len() + interior.len(), opts.max_tets);
        }
        if est > opts.max_tets {
            let suggested = hmean2 * (est as f64 / opts.max_tets as f64).dcbrt();
            return Err(MeshError::TooManyElements { estimated: est, cap: opts.max_tets, suggested_size: suggested });
        }
    }
    let volume = |mesh: &TetMesh| -> f64 { mesh.tets.iter().map(|t| tet_volume(mesh.points[t[0] as usize], mesh.points[t[1] as usize], mesh.points[t[2] as usize], mesh.points[t[3] as usize])).sum() };
    let finish = |mut mesh: TetMesh, off_faces: Vec<P3>, missing: usize, rounds: usize, done: bool| -> Result<TetMesh, MeshError> {
        let vol = volume(&mesh);
        let verr = (vol - svol).abs() / svol;
        mesh.stats.volume = vol;
        mesh.stats.surface_volume = svol;
        mesh.stats.rounds = rounds;
        mesh.stats.conforming = done;
        mesh.stats.surface_gap = off_faces.iter().map(|&c| index.distance(c)).fold(0.0, f64::max);
        if !done && verr > 2e-3 {
            return Err(MeshError::NotConforming { volume_error: verr, missing });
        }
        improve(&mut mesh);
        // (By the triangles given: those that came to nothing are left out of what was meshed.)
        mesh.boundary.iter_mut().for_each(|f| f.source_tri = whose[f.source_tri as usize]);
        Ok(mesh)
    };
    let mut rounds = 0;
    let mut missing_before = usize::MAX;
    let mut grown = 0;
    let mut started = None;
    let mut judged = Judged::default();
    loop {
        let round_start = std::time::Instant::now();
        let Some((mesh, uncovered, off_faces)) = build_once(&mut started, &mut judged, &surf, &interior, &index, lo, hi, scale_len, opts.deadline) else {
            return Err(MeshError::Budget { stage: "building the volume mesh", missing: 0, at: None });
        };
        let done = uncovered.is_empty() && off_faces.is_empty();
        if dbg {
            let vol: f64 = mesh.tets.iter().map(|t| tet_volume(mesh.points[t[0] as usize], mesh.points[t[1] as usize], mesh.points[t[2] as usize], mesh.points[t[3] as usize])).sum();
            let gap = off_faces.iter().map(|&c| index.distance(c)).fold(0.0, f64::max);
            eprintln!(
                "  mesh round {rounds}: {} uncovered surface triangles, {} off-surface faces (up to {gap:.2e} off), volume off {:.1e}, {} tets, {:?}",
                uncovered.len(),
                off_faces.len(),
                (vol - svol).abs() / svol,
                mesh.tets.len(),
                t_start.elapsed()
            );
            for c in off_faces.iter().take(3) {
                eprintln!("    off face at {c:?}, surface distance {:.3e}", index.distance(*c));
            }
        }
        // Out of time for another round (the next costs about what this one did): refused.
        // (Taking this round's mesh when it is close enough would make the mesh, and every
        // answer on it, depend on how busy the machine is.)
        let no_time = !done && opts.deadline.is_some_and(|d| std::time::Instant::now() + round_start.elapsed() > d);
        if no_time {
            let at = uncovered.first().map(|&t| {
                let f = surf.tris[t as usize];
                scale(add(add(surf.pts[f[0] as usize], surf.pts[f[1] as usize]), surf.pts[f[2] as usize]), 1.0 / 3.0)
            });
            return Err(MeshError::Budget { stage: "recovering the surface in the volume mesh", missing: uncovered.len().max(off_faces.len()), at: at.or(off_faces.first().copied()) });
        }
        // More of the surface missing than a round ago, with what is there on it to within a
        // hundred-thousandth of the part: each split in a sliver of the surface makes two more
        // like it, and no round will end that. The mesh is the part's as it stands.
        let runaway = rounds >= 4 && uncovered.len() > missing_before && {
            let gap = off_faces.iter().map(|&c| index.distance(c)).fold(0.0, f64::max);
            gap <= 1e-5 * scale_len && (volume(&mesh) - svol).abs() <= 1e-7 * svol
        };
        grown = if uncovered.len() > missing_before { grown + 1 } else { 0 };
        missing_before = uncovered.len();
        // (Not where it is a hair of the part's own: elements as flat as that gave a bar of 1.2 GPa anything from 3 to 9.
        // Two rounds tell, where thousands are missing: each takes three times as long as the one before.)
        if (runaway || grown >= 2 && uncovered.len() > 1000) && let Some((wide, at)) = hair(&vertices, &triangles, uncovered.iter().map(|&t| surf.tris[t as usize].map(|i| surf.pts[i as usize]))) {
            return Err(MeshError::Hair { wide, at });
        }
        if done || runaway || rounds >= opts.max_rounds {
            return finish(mesh, off_faces, uncovered.len(), rounds, done);
        }
        rounds += 1;
        // repair: split the longest edge of each uncovered surface triangle, drop interior
        // points near trouble
        let before = (surf.pts.len(), surf.tris.clone(), interior.len());
        let mut trouble: Vec<P3> = Vec::new();
        for &t in &uncovered {
            let f = surf.tris[t as usize];
            let p = [surf.pts[f[0] as usize], surf.pts[f[1] as usize], surf.pts[f[2] as usize]];
            trouble.push(scale(add(add(p[0], p[1]), p[2]), 1.0 / 3.0));
            let mut best = (0, -1.0);
            for k in 0..3 {
                let l = dist(p[k], p[(k + 1) % 3]);
                if l > best.1 {
                    best = (k, l);
                }
            }
            let (a, b) = (f[best.0], f[(best.0 + 1) % 3]);
            if surf.edges.contains_key(&ekey(a, b)) {
                surf.split(a, b);
            }
        }
        trouble.extend(off_faces.iter().copied());
        surf.flip_all();
        surf.protect_creases(cap, scale_len);
        late("recovering the surface in the volume mesh")?;
        if !trouble.is_empty() {
            interior.retain(|&q| {
                let h = size.at(q);
                !trouble.iter().any(|&c| dist(c, q) < 1.5 * h)
            });
        }
        // Nothing left to change: every round from here on would make this mesh again.
        if (before.0, &before.1, before.2) == (surf.pts.len(), &surf.tris, interior.len()) {
            return finish(mesh, off_faces, uncovered.len(), opts.max_rounds, false);
        }
    }
}

/// The caller's size field, lowered near finely tessellated parts of the surface so surface
/// triangles can be made near-equilateral (a 0.2 mm wide facet next to 2 mm elements would
/// force flat tetrahedra), then graded smoothly.
pub(crate) fn surface_adapted(size: &SizeGrid, v: &[P3], t: &[[u32; 3]], lo: P3, hi: P3, index: &TriIndex, walls: f64, grade: f64) -> SizeGrid {
    let hmax = size.vals.iter().copied().fold(0.0f64, f64::max);
    let mut g = if size.vals.len() == 1 {
        let ext = sub(hi, lo);
        let longest = ext[0].max(ext[1]).max(ext[2]);
        SizeGrid::uniform(lo, hi, size.vals[0], ((longest / (size.vals[0] * 0.5)).ceil() as usize).clamp(4, 128))
    } else {
        size.clone()
    };
    let mut emin = vec![f64::INFINITY; v.len()];
    for f in t {
        for k in 0..3 {
            let (a, b) = (f[k] as usize, f[(k + 1) % 3] as usize);
            let l = dist(v[a], v[b]);
            emin[a] = emin[a].min(l);
            emin[b] = emin[b].min(l);
        }
    }
    let floor = hmax / 16.0;
    // A target set at a grid node reaches a cell around it (trilinear): with cells coarser
    // than the small facets (a fine first mesh's grid has cells half its element size), a
    // small round's size would fill a layer a cell thick all along it, and then grade up
    // from there, filling a thin part with small elements. Resample the grid to cells about
    // half the smaller targets (at most about a million cells). Only for a graded field (FEA's
    // grids); a constant size keeps its grid.
    if size.vals.len() > 1 {
        let mut small: Vec<f64> = v.iter().enumerate().map(|(i, _)| (1.5 * emin[i]).max(floor)).zip(v.iter()).filter(|(t, p)| *t < g.at(**p)).map(|(t, _)| t).collect();
        if !small.is_empty() {
            small.sort_by(f64::total_cmp);
            let want = 0.5 * small[small.len() / 4];
            let ext = sub(hi, lo);
            let cell_mem = ((ext[0] + 2.0 * g.cell) * (ext[1] + 2.0 * g.cell) * (ext[2] + 2.0 * g.cell) / 1.0e6).dcbrt();
            let cell = want.max(cell_mem);
            if cell < 0.75 * g.cell {
                let longest = ext[0].max(ext[1]).max(ext[2]);
                let mut fine = SizeGrid::uniform(lo, hi, hmax, (longest / cell).ceil() as usize);
                let along = [0, 1, 2].map(|a| (0..fine.dims[a]).map(|i| g.cell_of(a, fine.origin[a] + i as f64 * fine.cell)).collect::<Vec<_>>());
                let layers = crate::pool::map(fine.dims[2], |k| {
                    let mut out = Vec::with_capacity(fine.dims[0] * fine.dims[1]);
                    for y in &along[1] {
                        out.extend(along[0].iter().map(|x| g.between([x.0, y.0, along[2][k].0], [x.1, y.1, along[2][k].1])));
                    }
                    out
                });
                fine.vals = layers.concat();
                g = fine;
            }
        }
    }
    let mut changed = false;
    for (i, p) in v.iter().enumerate() {
        let target = (1.5 * emin[i]).max(floor);
        if target < g.at(*p) {
            g.refine_ball(*p, 0.0, target);
            changed = true;
        }
    }
    // walls thinner than the size: at least about one element through the wall
    let stride = (t.len() / 6000).max(1);
    for f in t.iter().step_by(stride) {
        let (a, b, c) = (v[f[0] as usize], v[f[1] as usize], v[f[2] as usize]);
        let nrm = unit(cross(sub(b, a), sub(c, a)));
        let cen = scale(add(add(a, b), c), 1.0 / 3.0);
        let h = g.at(cen);
        if let Some(th) = wall_thickness(index, cen, nrm, 1.5 * h) {
            let target = (walls * th).max(floor);
            if target < h {
                g.refine_ball(cen, 0.5 * dist(a, b).max(dist(b, c)).max(dist(c, a)), target);
                changed = true;
            }
        }
    }
    if changed {
        g.limit_gradation(grade);
    }
    g
}

/// Distance from surface point `p` (outward normal `n`) through the solid to the other side,
/// if it is less than `limit`.
fn wall_thickness(index: &TriIndex, p: P3, n: P3, limit: f64) -> Option<f64> {
    let at = |s: f64| index.inside(sub(p, scale(n, s)));
    let mut lo = limit * 1e-3;
    if !at(lo) {
        return None; // grazing a sharp edge: no reading
    }
    let mut hi = None;
    for f in [0.125, 0.25, 0.5, 0.75, 1.0] {
        let s = f * limit;
        if !at(s) {
            hi = Some(s);
            break;
        }
        lo = s;
    }
    let mut hi = hi?;
    for _ in 0..5 {
        let m = 0.5 * (lo + hi);
        if at(m) {
            lo = m;
        } else {
            hi = m;
        }
    }
    Some(0.5 * (lo + hi))
}

/// A step in a surface lower than this, mm, is none: two faces meant to be one, their places rounded.
const STEP: f64 = 1e-3;

/// How low a step in a surface with these corners is none: [`STEP`], and a hundred-thousandth of the part at most.
fn lowest(v: &[P3]) -> f64 {
    let (lo, hi) = crate::fea::bbox(v);
    STEP.min(1e-5 * dist(lo, hi))
}

/// The narrowest triangle of a surface that is no wider than its lowest steps and that one of `missing` lies on: how wide it is, and where.
fn hair(v: &[P3], t: &[[u32; 3]], missing: impl Iterator<Item = [P3; 3]>) -> Option<(f64, P3)> {
    let step = lowest(v);
    let thin: Vec<(f64, [P3; 3])> = t
        .iter()
        .map(|f| f.map(|i| v[i as usize]))
        .map(|f| (norm(cross(sub(f[1], f[0]), sub(f[2], f[0]))) / dist(f[0], f[1]).max(dist(f[1], f[2])).max(dist(f[2], f[0])), f))
        .filter(|f| f.0 < step)
        .collect();
    let mid = |f: [P3; 3]| scale(add(add(f[0], f[1]), f[2]), 1.0 / 3.0);
    let near = |p: P3, f: &[P3; 3]| (0..3).all(|k| (f.iter().map(|q| q[k]).fold(f64::INFINITY, f64::min) - step..=f.iter().map(|q| q[k]).fold(f64::NEG_INFINITY, f64::max) + step).contains(&p[k]));
    let on = if thin.is_empty() { Vec::new() } else { missing.map(mid).collect::<Vec<_>>() };
    thin.into_iter().filter(|f| on.iter().any(|&p| near(p, &f.1))).min_by(|a, b| a.0.total_cmp(&b.0)).map(|(wide, f)| (wide, mid(f)))
}

/// The corners `v` of a closed surface with its lowest steps closed ([`lowest`]): where an edge is that short, one end of it is put on the other. None where there are none. (Elements
/// beside a step are as thin as it is high, thousands of times stiffer than those round them, and with a few of them
/// the solver gets nowhere.)
pub(crate) fn without_steps(v: &[P3], t: &[[u32; 3]]) -> Option<Vec<P3>> {
    let (at, tris, _) = weld_of(v, t);
    let step = lowest(v);
    let mut short: Vec<(f64, u32, u32)> = Vec::new();
    for f in &tris {
        for (a, b) in [(f[0], f[1]), (f[1], f[2]), (f[2], f[0])] {
            let l = dist(at[a as usize], at[b as usize]);
            if a < b && l < step {
                short.push((l, a, b));
            }
        }
    }
    if short.is_empty() {
        return None;
    }
    short.sort_by(by_length);
    // Where each corner is now, by the one it was put on; the triangles at each.
    let mut on: Vec<u32> = (0..at.len() as u32).collect();
    let mut round: Vec<Vec<u32>> = vec![Vec::new(); at.len()];
    tris.iter().enumerate().for_each(|(i, f)| f.iter().for_each(|&c| round[c as usize].push(i as u32)));
    let mut now = tris.clone();
    let whole = |f: &[u32; 3]| f[0] != f[1] && f[1] != f[2] && f[0] != f[2];
    let square = |f: &[u32; 3]| { let [a, b, c] = f.map(|i| at[i as usize]); unit(cross(sub(b, a), sub(c, a))) };
    for (_, a, b) in short {
        let find = |mut i: u32| { while on[i as usize] != i { i = on[i as usize]; } i };
        let (a, b) = (find(a), find(b));
        if a == b || dist(at[a as usize], at[b as usize]) >= step {
            continue;
        }
        let beside = |c: u32| -> std::collections::BTreeSet<u32> { round[c as usize].iter().map(|&i| now[i as usize]).filter(whole).flatten().filter(|&o| o != c).collect() };
        // (With more than two corners beside both, the surface would be pinched there.)
        if beside(a).intersection(&beside(b)).count() != 2 {
            continue;
        }
        // None of the others may turn over.
        let fits = |to: u32, from: u32| round[from as usize].iter().map(|&i| now[i as usize]).filter(whole).all(|f| {
            let moved = f.map(|c| if c == from { to } else { c });
            !whole(&moved) || dot3(square(&f), square(&moved)) > 0.9
        });
        let Some((to, from)) = [(a, b), (b, a)].into_iter().find(|&(to, from)| fits(to, from)) else { continue };
        on[from as usize] = to;
        for i in std::mem::take(&mut round[from as usize]) {
            now[i as usize].iter_mut().for_each(|c| if *c == from { *c = to });
            round[to as usize].push(i);
        }
    }
    let find = |mut i: u32| { while on[i as usize] != i { i = on[i as usize]; } i };
    let of: HashMap<[u64; 3], u32> = at.iter().enumerate().map(|(i, p)| (p.map(|x| (x + 0.0).to_bits()), i as u32)).collect();
    Some(v.iter().map(|p| at[find(of[&p.map(|x| (x + 0.0).to_bits())]) as usize]).collect())
}

/// Merge vertices that are exactly equal, and drop degenerate triangles that result.
pub(crate) fn weld(v: &[P3], t: &[[u32; 3]]) -> (Vec<P3>, Vec<[u32; 3]>) {
    let (v, t, _) = weld_of(v, t);
    (v, t)
}

/// [`weld`], and which of the triangles given each one left is.
fn weld_of(v: &[P3], t: &[[u32; 3]]) -> (Vec<P3>, Vec<[u32; 3]>, Vec<u32>) {
    let mut map: HashMap<[u64; 3], u32> = HashMap::with_capacity_and_hasher(v.len(), Default::default());
    let mut remap = Vec::with_capacity(v.len());
    let mut out = Vec::with_capacity(v.len());
    for p in v {
        let key = p.map(|x| (x + 0.0).to_bits());
        let id = *map.entry(key).or_insert_with(|| {
            out.push(*p);
            (out.len() - 1) as u32
        });
        remap.push(id);
    }
    let (tris, whose) = t
        .iter()
        .map(|f| f.map(|i| remap[i as usize]))
        .zip(0..)
        .filter(|(f, _)| f[0] != f[1] && f[1] != f[2] && f[0] != f[2])
        .unzip();
    (out, tris, whose)
}

/// `(0..n).map(f).collect()`, some at a time on each thread there is.
fn each<R: Send>(n: usize, f: impl Fn(usize) -> R + Sync) -> Vec<R> {
    const RUN: usize = 256;
    if n <= 2 * RUN {
        return (0..n).map(f).collect();
    }
    let runs = crate::pool::map(n.div_ceil(RUN), |r| (r * RUN..n.min((r + 1) * RUN)).map(&f).collect::<Vec<R>>());
    let mut out = Vec::with_capacity(n);
    runs.into_iter().for_each(|r| out.extend(r));
    out
}

/// The smallest angle between faces of any of the tetrahedra, and how many have one under 5
/// degrees.
pub(crate) fn shapes(tets: &[[u32; 4]], points: &[P3]) -> (f64, usize) {
    each(tets.len(), |t| min_dihedral_deg(tets[t].map(|x| points[x as usize]))).into_iter().fold((180.0f64, 0), |(least, poor), d| (least.min(d), poor + (d < 5.0) as usize))
}

/// Whether a face between surface points lies on the surface, and on which triangle: hardly any are
/// new from one round to the next.
type Judged = HashMap<[u32; 3], (bool, u32)>;

/// One Delaunay build + classification. Returns the mesh, surface triangles not covered by
/// the boundary, and centroids of boundary faces that do not lie on the surface.
fn build_once(started: &mut Option<Started>, judged: &mut Judged, surf: &SurfMesh, interior: &[P3], index: &TriIndex, lo: P3, hi: P3, scale_len: f64, deadline: Option<std::time::Instant>) -> Option<(TetMesh, Vec<u32>, Vec<P3>)> {
    let ns = surf.pts.len();
    // Surface points go in creation order: every split point comes after the two ends of the
    // edge it split, so no tetrahedron can join three points of one straight edge (which
    // floating point would otherwise allow as a flat element). Interior points follow in
    // Morton order.
    let mut all: Vec<(P3, u32)> = surf.pts.iter().copied().enumerate().map(|(i, p)| (p, i as u32)).collect();
    let mut inner: Vec<(P3, u32)> = interior.iter().enumerate().map(|(i, &p)| (p, (ns + i) as u32)).collect();
    morton_sort(&mut inner, lo, hi);
    all.extend(inner);
    let mut dt = Delaunay::new(lo, hi);
    dt.n_super_start = 0;
    let mut id_of = vec![NONE; ns + interior.len()];
    let dup = scale_len * 1e-10;
    let mut failed = 0;
    let mut from = 0;
    if let Some(s) = started.take().filter(|s| surf.pts.starts_with(&s.pts)) {
        from = s.pts.len();
        id_of[..from].copy_from_slice(&s.id_of);
        (dt, failed) = (s.dt, s.failed);
    } else {
        judged.clear();
    }
    for (n, &(p, i)) in all.iter().enumerate().skip(from) {
        if n == ns {
            *started = Some(Started { dt: dt.clone(), pts: surf.pts.clone(), id_of: id_of[..ns].to_vec(), failed });
        }
        if n % 4096 == 4095 && deadline.is_some_and(|d| std::time::Instant::now() > d) {
            return None;
        }
        if let Some(k) = dt.insert(p, dup) {
            id_of[i as usize] = k;
        } else if (i as usize) < ns {
            // A surface point whose cavity could not be made valid in floating point (it sits
            // exactly on a plane of cospherical or coplanar points). Move it off the
            // degeneracy by far less than the conformity tolerance and try again.
            let mut seed = 0x9e37_79b9_7f4a_7c15u64 ^ i as u64;
            for attempt in 1..=8 {
                let d = [0, 1, 2].map(|_| {
                    seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
                    (seed >> 11) as f64 / (1u64 << 53) as f64 - 0.5
                });
                let q = add(p, scale(d, scale_len * 1e-10 * attempt as f64));
                if let Some(k) = dt.insert(q, dup * 1e-3) {
                    id_of[i as usize] = k;
                    break;
                }
            }
            if id_of[i as usize] == NONE {
                failed += 1;
            }
        }
    }
    if failed > 0 && std::env::var_os("PLOCEUS_SIM_DEBUG").is_some() {
        eprintln!("    {failed} surface points could not be inserted");
    }
    let mut dt_is_surf = vec![false; dt.pts.len()];
    for &k in &id_of[..ns] {
        if k != NONE {
            dt_is_surf[k as usize] = true;
        }
    }
    // classify
    let is_super = |v: u32| v < 4;
    let alive: Vec<u32> = dt.alive().collect();
    let mut keep = vec![false; dt.tets.len()];
    let inside = each(alive.len(), |k| {
        let v = dt.tets[alive[k] as usize];
        !v.iter().any(|&x| is_super(x)) && index.inside(scale(add(add(dt.p(v[0]), dt.p(v[1])), add(dt.p(v[2]), dt.p(v[3]))), 0.25))
    });
    for (&t, inside) in alive.iter().zip(inside) {
        keep[t as usize] = inside;
    }
    let lies_on = repair_classification(&dt, &mut keep, &dt_is_surf, index, scale_len, judged);
    // compact
    let mut newid = vec![NONE; dt.pts.len()];
    let mut points = Vec::new();
    let mut tets = Vec::new();
    let mut tet_of = vec![NONE; dt.tets.len()];
    for &t in &alive {
        if !keep[t as usize] {
            continue;
        }
        let v = dt.tets[t as usize];
        let nv = v.map(|x| {
            if newid[x as usize] == NONE {
                newid[x as usize] = points.len() as u32;
                points.push(dt.p(x));
            }
            newid[x as usize]
        });
        tet_of[t as usize] = tets.len() as u32;
        tets.push(nv);
    }
    // boundary faces (outward): face opposite i, oriented so its normal points away from v[i]
    const FACE: [[usize; 3]; 4] = [[1, 2, 3], [0, 3, 2], [0, 1, 3], [0, 2, 1]];
    let mut boundary = Vec::new();
    let mut off_faces = Vec::new();
    let mut bset: HashMap<[u32; 3], ()> = HashMap::default();
    let tol = scale_len * 1e-7;
    let mut faces: Vec<(u32, usize)> = Vec::new();
    for &t in alive.iter().filter(|&&t| keep[t as usize]) {
        faces.extend((0..4).filter(|&i| !matches!(dt.nbr[t as usize][i], n if n != NONE && keep[n as usize])).map(|i| (t, i)));
    }
    // Each one's middle, the triangle it lies nearest, and whether on it.
    let lies = each(faces.len(), |k| {
        let (t, i) = faces[k];
        let v = dt.tets[t as usize];
        let f = FACE[i].map(|k| v[k]);
        let (a, b, c) = (dt.p(f[0]), dt.p(f[1]), dt.p(f[2]));
        let cr = cross(sub(b, a), sub(c, a));
        let cen = scale(add(add(a, b), c), 1.0 / 3.0);
        if norm(cr) <= 1e-9 * dot3(sub(b, a), sub(b, a)).max(dot3(sub(c, a), sub(c, a))) && index.distance(cen) <= tol {
            return None; // zero-area face on the surface: carries no load, maps to nothing
        }
        let nrm = unit(cr);
        let pen = |ti: u32| (1.0 - dot3(index.normals[ti as usize], nrm)).max(0.0) * scale_len * 1e-3;
        let known = lies_on[t as usize][i];
        let (src, d, _) = if known != NONE { (known, 0.0, 0.0) } else { index.nearest_by(cen, pen) };
        Some((cen, src, d <= tol && dot3(index.normals[src as usize], nrm) > 0.0 && f.iter().all(|&x| dt_is_surf[x as usize])))
    });
    for ((t, i), lies) in faces.into_iter().zip(lies) {
        let Some((cen, src, on)) = lies else { continue };
        if !on {
            off_faces.push(cen);
        }
        let f = FACE[i].map(|k| dt.tets[t as usize][k]);
        let mut key = f;
        key.sort_unstable();
        bset.insert(key, ());
        boundary.push(BoundaryFace { v: f.map(|x| newid[x as usize]), tet: tet_of[t as usize], source_tri: src });
    }
    // coverage of surface triangles
    let bgrid = FaceGrid::new(&boundary, &points, scale_len);
    let sides: HashMap<(u32, u32), ()> = if surf.kept.is_empty() { HashMap::default() } else { bset.keys().flat_map(|f| [(f[0], f[1]), (f[1], f[2]), (f[0], f[2])]).map(|e| (e, ())).collect() };
    let covered = each(surf.tris.len(), |ti| {
        let f = surf.tris[ti];
        let ids = f.map(|x| id_of[x as usize]);
        if ids.iter().all(|&x| x != NONE) {
            let mut key = ids;
            key.sort_unstable();
            if bset.contains_key(&key) {
                return true;
            }
        }
        // (A kept edge must be there itself.)
        if (0..3).any(|k| surf.kept.contains_key(&ekey(f[k], f[(k + 1) % 3])) && !sides.contains_key(&ekey(ids[k], ids[(k + 1) % 3]))) {
            return false;
        }
        let (a, b, c) = (surf.pts[f[0] as usize], surf.pts[f[1] as usize], surf.pts[f[2] as usize]);
        let cen = scale(add(add(a, b), c), 1.0 / 3.0);
        let nrm = unit(cross(sub(b, a), sub(c, a)));
        // the triangle is not a face itself: it must be tiled by coplanar faces, so its
        // centre and edge midpoints must all be covered
        let samples = [cen, mid(a, b), mid(b, c), mid(c, a)];
        samples.iter().all(|&q| bgrid.covers(q, nrm, &boundary, &points, tol))
    });
    let uncovered: Vec<u32> = (0..surf.tris.len()).filter(|&t| !covered[t]).map(|t| t as u32).collect();
    let surface_points = (0..ns).filter(|&i| id_of[i] != NONE && newid[id_of[i] as usize] != NONE).count();
    let stats = MeshStats { tets: tets.len(), points: points.len(), surface_points, ..Default::default() };
    Some((TetMesh { points, tets, boundary, stats, through: Vec::new() }, uncovered, off_faces))
}

/// Local fixes to the inside/outside split: a tetrahedron is moved to the other side when
/// every face that would then be on the boundary lies on the input surface facing outward.
/// This settles tetrahedra across concave facet creases (whose centroid sits a sagitta away
/// from the surface) and flat tetrahedra lying on a facet. Each move strictly lowers the
/// number of boundary faces off the surface, so it ends.
///
/// Gives, per tetrahedron and face, the surface triangle a face lies on where it was found
/// (`NONE` elsewhere): it lies on the surface, facing the same way.
///
/// `before`: what the round before found, of the same surface points by the same numbers.
fn repair_classification(dt: &Delaunay, keep: &mut [bool], is_surf: &[bool], index: &TriIndex, scale_len: f64, before: &mut Judged) -> Vec<[u32; 4]> {
    const FACE: [[usize; 3]; 4] = [[1, 2, 3], [0, 3, 2], [0, 1, 3], [0, 2, 1]];
    let tol = scale_len * 1e-7;
    let is_super = |t: u32| dt.tets[t as usize].iter().any(|&x| x < 4);
    // face i of tet t, oriented outward from t
    let face = |t: u32, i: usize| FACE[i].map(|k| dt.tets[t as usize][k]);
    // (With the triangle it lies on, where there is one.)
    let judge = |f: [u32; 3]| -> (bool, u32) {
        if !f.iter().all(|&x| is_surf[x as usize]) {
            return (false, NONE);
        }
        let (a, b, c) = (dt.p(f[0]), dt.p(f[1]), dt.p(f[2]));
        let cr = cross(sub(b, a), sub(c, a));
        let l2 = dot3(sub(b, a), sub(b, a)).max(dot3(sub(c, a), sub(c, a)));
        let cen = scale(add(add(a, b), c), 1.0 / 3.0);
        if norm(cr) <= 1e-9 * l2 {
            // a zero-area face (three points on a line): harmless if it lies on the surface
            return (index.nearer(cen, tol, true), NONE);
        }
        // (Most faces asked about are nowhere near the surface.)
        if !index.nearer(cen, tol, true) {
            return (false, NONE);
        }
        let nrm = unit(cr);
        let pen = |ti: u32| (1.0 - dot3(index.normals[ti as usize], nrm)).max(0.0) * scale_len * 1e-3;
        let (src, d, _) = index.nearest_by(cen, pen);
        let good = d <= tol && dot3(index.normals[src as usize], nrm) > 0.0;
        (good, if good { src } else { NONE })
    };
    // A face is asked about again and again: judged once. (0: not yet, 1: not good, 2: good.)
    let (mut judged, mut on) = (vec![[0u8; 4]; dt.tets.len()], vec![[NONE; 4]; dt.tets.len()]);
    let alive: Vec<u32> = dt.alive().collect();
    let flat = each(alive.len(), |k| {
        let v = dt.tets[alive[k] as usize];
        v.iter().all(|&x| is_surf[x as usize]) && !is_super(alive[k]) && tet_quality(dt.p(v[0]), dt.p(v[1]), dt.p(v[2]), dt.p(v[3])) < 1e-3
    });
    // Those on the boundary now first, on every thread (but what an earlier round has judged).
    let now: Vec<(u32, usize)> = alive.iter().filter(|&&t| keep[t as usize]).flat_map(|&t| (0..4).map(move |i| (t, i))).filter(|&(t, i)| !matches!(dt.nbr[t as usize][i], n if n != NONE && keep[n as usize])).collect();
    let old = &*before;
    for (&(t, i), (good, src)) in now.iter().zip(each(now.len(), |k| { let f = face(now[k].0, now[k].1); old.get(&f).copied().unwrap_or_else(|| judge(f)) })) {
        (judged[t as usize][i], on[t as usize][i]) = (1 + good as u8, src);
    }
    let known = std::cell::RefCell::new((judged, on));
    let good = |t: u32, i: usize| -> bool {
        let (judged, on) = &mut *known.borrow_mut();
        let j = &mut judged[t as usize][i];
        if *j == 0 {
            let f = face(t, i);
            let (good, src) = old.get(&f).copied().unwrap_or_else(|| judge(f));
            (*j, on[t as usize][i]) = (1 + good as u8, src);
        }
        *j == 2
    };
    let kept = |keep: &[bool], n: u32| n != NONE && keep[n as usize];
    // Can tet t switch side, possibly together with a few same-side neighbours that block
    // it? Every face that becomes boundary must be good from its new inside (the set itself
    // for a fill, the kept neighbour for a peel). Returns the set to switch.
    let toggle_set = |keep: &[bool], t: u32| -> Option<Vec<u32>> {
        let filling = !keep[t as usize];
        let mut set = vec![t];
        'grow: loop {
            if set.iter().any(|&s| dt.dead[s as usize] || is_super(s)) {
                return None;
            }
            for si in 0..set.len() {
                let s = set[si];
                for i in 0..4 {
                    let n = dt.nbr[s as usize][i];
                    if n != NONE && set.contains(&n) {
                        continue;
                    }
                    let ok = if filling {
                        // n stays outside: the face of s toward n becomes boundary
                        kept(keep, n) || good(s, i)
                    } else if kept(keep, n) {
                        let k = (0..4).find(|&k| dt.nbr[n as usize][k] == s).unwrap();
                        good(n, k)
                    } else {
                        true
                    };
                    if !ok {
                        // try taking the blocking neighbour along (same side as s)
                        if n == NONE || set.len() >= 4 || kept(keep, n) == filling {
                            return None;
                        }
                        set.push(n);
                        continue 'grow;
                    }
                }
            }
            return Some(set);
        }
    };
    for _round in 0..8 {
        let mut changed = false;
        for (&t, &flat) in alive.iter().zip(&flat) {
            if is_super(t) {
                continue;
            }
            // only look at tets touching a bad boundary face, or flat kept boundary tets
            let mut bad_face = false;
            for i in 0..4 {
                let n = dt.nbr[t as usize][i];
                let boundary = keep[t as usize] != kept(keep, n);
                if !boundary {
                    continue;
                }
                let ok = if keep[t as usize] { good(t, i) } else {
                    if n == NONE { continue; }
                    let k = (0..4).find(|&k| dt.nbr[n as usize][k] == t).unwrap();
                    good(n, k)
                };
                if !ok {
                    bad_face = true;
                    break;
                }
            }
            if bad_face || flat && keep[t as usize] {
                if let Some(set) = toggle_set(keep, t) {
                    for s in set {
                        keep[s as usize] = !keep[s as usize];
                    }
                    changed = true;
                }
            }
        }
        if !changed {
            break;
        }
    }
    let (judged, on) = known.into_inner();
    before.clear();
    for &t in &alive {
        for i in (0..4).filter(|&i| judged[t as usize][i] != 0) {
            let f = face(t, i);
            if f.iter().all(|&x| is_surf[x as usize]) {
                before.insert(f, (judged[t as usize][i] == 2, on[t as usize][i]));
            }
        }
    }
    on
}

/// Hash grid over boundary faces for coverage tests.
struct FaceGrid {
    cell: f64,
    map: HashMap<(i64, i64, i64), Vec<u32>>,
}

impl FaceGrid {
    fn new(faces: &[BoundaryFace], pts: &[P3], scale_len: f64) -> FaceGrid {
        let n = faces.len().max(1) as f64;
        let mut area = 0.0;
        for f in faces {
            let (a, b, c) = (pts[f.v[0] as usize], pts[f.v[1] as usize], pts[f.v[2] as usize]);
            area += 0.5 * norm(cross(sub(b, a), sub(c, a)));
        }
        let cell = ((area / n).sqrt() * 2.0).max(scale_len * 1e-4);
        let mut map: HashMap<(i64, i64, i64), Vec<u32>> = HashMap::default();
        for (i, f) in faces.iter().enumerate() {
            let p = f.v.map(|x| pts[x as usize]);
            let mut lo = [i64::MAX; 3];
            let mut hi = [i64::MIN; 3];
            for q in p {
                for k in 0..3 {
                    let c = (q[k] / cell).floor() as i64;
                    lo[k] = lo[k].min(c);
                    hi[k] = hi[k].max(c);
                }
            }
            for x in lo[0]..=hi[0] {
                for y in lo[1]..=hi[1] {
                    for z in lo[2]..=hi[2] {
                        map.entry((x, y, z)).or_default().push(i as u32);
                    }
                }
            }
        }
        FaceGrid { cell, map }
    }

    fn covers(&self, p: P3, n: P3, faces: &[BoundaryFace], pts: &[P3], tol: f64) -> bool {
        let key = ((p[0] / self.cell).floor() as i64, (p[1] / self.cell).floor() as i64, (p[2] / self.cell).floor() as i64);
        let Some(list) = self.map.get(&key) else { return false };
        for &fi in list {
            let f = faces[fi as usize];
            let (a, b, c) = (pts[f.v[0] as usize], pts[f.v[1] as usize], pts[f.v[2] as usize]);
            let fnrm = cross(sub(b, a), sub(c, a));
            let l = norm(fnrm);
            if l == 0.0 || dot3(fnrm, n) <= 0.9 * l {
                continue;
            }
            if dist(closest_on_tri(p, a, b, c), p) <= tol {
                return true;
            }
        }
        false
    }
}

// ---------------------------------------------------------------------------------------
// Quality improvement: edge removal, 2-3 flips and smoothing of interior vertices

/// Shape quality in (0, 1]: 6 sqrt(2) V / l_rms^3 (1 for a regular tetrahedron, 0 when flat,
/// negative when inverted).
pub fn tet_quality(a: P3, b: P3, c: P3, d: P3) -> f64 {
    let v = tet_volume(a, b, c, d);
    let l2 = [dist(a, b), dist(a, c), dist(a, d), dist(b, c), dist(b, d), dist(c, d)].iter().map(|x| x * x).sum::<f64>() / 6.0;
    6.0 * std::f64::consts::SQRT_2 * v / (l2 * l2.sqrt()).max(1e-300)
}

struct Improver<'a> {
    pts: &'a mut Vec<P3>,
    tets: Vec<[u32; 4]>,
    alive: Vec<bool>,
    vt: Vec<Vec<u32>>,
    fixed: Vec<bool>,
    /// Counts the changes made; and per vertex, the last one to a tetrahedron at it (a corner of
    /// one moved, or it came or went). What failed around a vertex before nothing changed there
    /// fails again.
    now: u32,
    touched: Vec<u32>,
    /// When every flip at a tetrahedron failed last; when moving a vertex did.
    stuck: Vec<u32>,
    settled: Vec<u32>,
}

/// How a flip would go: made, no good, or no good for what lies beyond the tetrahedra at the
/// vertices asked about.
#[derive(PartialEq)]
enum Flip {
    To(Vec<[u32; 4]>, Vec<u32>),
    No,
    Beyond,
}

impl Improver<'_> {
    fn q(&self, v: [u32; 4]) -> f64 {
        let p = |i: u32| self.pts[i as usize];
        tet_quality(p(v[0]), p(v[1]), p(v[2]), p(v[3]))
    }
    fn touch(&mut self, x: u32) {
        self.now += 1;
        self.touched[x as usize] = self.now;
    }
    fn make(&mut self, flip: Flip) -> bool {
        let Flip::To(new, old) = flip else { return false };
        for t in old {
            self.remove(t);
        }
        for v in new {
            self.add(v);
        }
        true
    }
    /// The first flip at tetrahedron `t` that helps. `No`: none does until something changes at
    /// one of its corners.
    fn flip(&self, t: u32) -> Flip {
        let v = self.tets[t as usize];
        let mut none = Flip::No;
        for (i, j) in [(0, 1), (0, 2), (0, 3), (1, 2), (1, 3), (2, 3)] {
            match self.edge_removal(v[i], v[j]) {
                Flip::No => {}
                Flip::Beyond => none = Flip::Beyond,
                to => return to,
            }
        }
        for i in 0..4 {
            if let to @ Flip::To(..) = self.flip23(t, i) {
                return to;
            }
        }
        none
    }
    /// Whether nothing changed at the corners of `t` since `then`.
    fn same_since(&self, t: u32, then: u32) -> bool {
        self.tets[t as usize].iter().all(|&x| self.touched[x as usize] <= then)
    }
    fn add(&mut self, v: [u32; 4]) {
        let t = self.tets.len() as u32;
        self.tets.push(v);
        self.alive.push(true);
        self.stuck.push(0);
        for &x in &v {
            self.vt[x as usize].push(t);
            self.touch(x);
        }
    }
    fn remove(&mut self, t: u32) {
        self.alive[t as usize] = false;
        for x in self.tets[t as usize] {
            self.vt[x as usize].retain(|&y| y != t);
            self.touch(x);
        }
    }
    fn with_edge(&self, a: u32, b: u32) -> Vec<u32> {
        self.vt[a as usize].iter().copied().filter(|&t| self.tets[t as usize].contains(&b)).collect()
    }

    /// Remove edge (a, b) by re-triangulating its ring when that raises the worst quality.
    fn edge_removal(&self, a: u32, b: u32) -> Flip {
        let ring_tets = self.with_edge(a, b);
        let n = ring_tets.len();
        if !(3..=7).contains(&n) {
            return Flip::No;
        }
        let pairs: Vec<(u32, u32)> = ring_tets
            .iter()
            .map(|&t| {
                let o: Vec<u32> = self.tets[t as usize].iter().copied().filter(|&x| x != a && x != b).collect();
                (o[0], o[1])
            })
            .collect();
        // chain the ring
        let mut ring = vec![pairs[0].0, pairs[0].1];
        let mut used = vec![false; n];
        used[0] = true;
        for _ in 1..n {
            let last = *ring.last().unwrap();
            let prev = ring[ring.len() - 2];
            let mut found = None;
            for (k, &(x, y)) in pairs.iter().enumerate() {
                if used[k] {
                    continue;
                }
                if x == last && y != prev {
                    found = Some((k, y));
                    break;
                }
                if y == last && x != prev {
                    found = Some((k, x));
                    break;
                }
            }
            let Some((k, nxt)) = found else { return Flip::No };
            used[k] = true;
            ring.push(nxt);
        }
        if ring.len() != n + 1 || ring[n] != ring[0] {
            return Flip::No; // open ring: boundary edge
        }
        ring.pop();
        let p = |i: u32| self.pts[i as usize];
        if orient(p(ring[0]), p(ring[1]), p(a), p(b)) < 0.0 {
            ring.reverse();
        }
        let old = ring_tets.iter().map(|&t| self.q(self.tets[t as usize])).fold(f64::INFINITY, f64::min);
        // dp over polygon triangulations; what is not above `least` is no good anyway
        let least = (old * 1.02 + 1e-12).max(0.0);
        let mut best = [[f64::INFINITY; 7]; 7];
        let mut choice = [[usize::MAX; 7]; 7];
        for len in 2..n {
            for i in 0..n - len {
                let j = i + len;
                let mut bv = f64::NEG_INFINITY;
                for k in i + 1..j {
                    let (x, y, z, over) = (ring[i], ring[k], ring[j], bv.max(least));
                    let mut v = best[i][k].min(best[k][j]);
                    for t in [[x, y, z, b], [x, z, y, a]] {
                        if v > over {
                            v = self.q(t).min(v);
                        }
                    }
                    if v > over {
                        bv = v;
                        choice[i][j] = k;
                    }
                }
                best[i][j] = bv;
            }
        }
        if !(best[0][n - 1] > least) {
            return Flip::No;
        }
        let mut tris = Vec::new();
        let mut stack = vec![(0usize, n - 1)];
        while let Some((i, j)) = stack.pop() {
            if j < i + 2 {
                continue;
            }
            let k = choice[i][j];
            tris.push((ring[i], ring[k], ring[j]));
            stack.push((i, k));
            stack.push((k, j));
        }
        // new interior edges must not exist already
        for i in 0..n {
            for j in i + 2..n {
                if i == 0 && j == n - 1 {
                    continue;
                }
                let used_edge = tris.iter().any(|&(x, y, z)| {
                    let e = [(x, y), (y, z), (x, z)];
                    e.iter().any(|&(u, w)| (u == ring[i] && w == ring[j]) || (u == ring[j] && w == ring[i]))
                });
                if used_edge && !self.with_edge(ring[i], ring[j]).is_empty() {
                    return Flip::Beyond;
                }
            }
        }
        Flip::To(tris.into_iter().flat_map(|(x, y, z)| [[x, y, z, b], [x, z, y, a]]).collect(), ring_tets)
    }

    /// 2-3 flip across the face of tet t opposite vertex i.
    fn flip23(&self, t: u32, i: usize) -> Flip {
        let v = self.tets[t as usize];
        let d = v[i];
        let f: Vec<u32> = (0..4).filter(|&k| k != i).map(|k| v[k]).collect();
        let others: Vec<u32> = self.vt[f[0] as usize]
            .iter()
            .copied()
            .filter(|&u| u != t && self.tets[u as usize].contains(&f[1]) && self.tets[u as usize].contains(&f[2]))
            .collect();
        if others.len() != 1 {
            return Flip::No; // boundary face
        }
        let u = others[0];
        let e = *self.tets[u as usize].iter().find(|x| !f.contains(x)).unwrap();
        if !self.with_edge(d, e).is_empty() {
            return Flip::No;
        }
        // replace each face vertex of t by e
        let mut news = Vec::new();
        for k in 0..4 {
            if k == i {
                continue;
            }
            let mut nv = v;
            nv[k] = e;
            news.push(nv);
        }
        let old = self.q(v).min(self.q(self.tets[u as usize]));
        let newq = news.iter().map(|&nv| self.q(nv)).fold(f64::INFINITY, f64::min);
        if !(newq > old * 1.02 + 1e-12) || newq <= 0.0 {
            return Flip::No;
        }
        Flip::To(news, vec![t, u])
    }

    /// Where to move a free vertex, toward the centroid of its neighbours, if that improves the
    /// worst incident element.
    fn smooth(&self, x: u32) -> Option<P3> {
        let inc = &self.vt[x as usize];
        if self.fixed[x as usize] || inc.is_empty() {
            return None;
        }
        let old = inc.iter().map(|&t| self.q(self.tets[t as usize])).fold(f64::INFINITY, f64::min);
        let mut c = [0.0; 3];
        let mut cnt = 0.0;
        for &t in inc {
            for &y in &self.tets[t as usize] {
                if y != x {
                    c = add(c, self.pts[y as usize]);
                    cnt += 1.0;
                }
            }
        }
        c = scale(c, 1.0 / cnt);
        let p0 = self.pts[x as usize];
        [1.0, 0.5, 0.25].into_iter().map(|alpha| add(p0, scale(sub(c, p0), alpha))).find(|&np| {
            let q = |&t: &u32| {
                let [a, b, c, d] = self.tets[t as usize].map(|i| if i == x { np } else { self.pts[i as usize] });
                tet_quality(a, b, c, d)
            };
            !inc.iter().any(|t| q(t) <= old * 1.01 + 1e-12)
        })
    }
    fn move_to(&mut self, x: u32, p: P3) {
        self.pts[x as usize] = p;
        self.touch(x);
        for k in 0..self.vt[x as usize].len() {
            for y in self.tets[self.vt[x as usize][k] as usize] {
                self.touched[y as usize] = self.now;
            }
        }
    }
}

/// Improve element shapes without touching the boundary: edge removal and 2-3 flips around
/// poor elements, and smoothing of vertices not on the surface.
pub fn improve(mesh: &mut TetMesh) {
    let n = mesh.points.len();
    let mut fixed = vec![false; n];
    for f in &mesh.boundary {
        for &v in &f.v {
            fixed[v as usize] = true;
        }
    }
    let mut vt = vec![Vec::new(); n];
    for (t, tet) in mesh.tets.iter().enumerate() {
        for &x in tet {
            vt[x as usize].push(t as u32);
        }
    }
    let tets = std::mem::take(&mut mesh.tets);
    let alive = vec![true; tets.len()];
    let stuck = vec![0; tets.len()];
    let mut im = Improver { pts: &mut mesh.points, tets, alive, vt, fixed, now: 1, touched: vec![1; n], stuck, settled: vec![0; n] };
    const BAD: f64 = 0.25;
    // One after the other, each sees what those before it changed. But most change nothing: so a
    // number of them are tried at once, and those that failed are passed over when their turn
    // comes, if nothing changed there since.
    const AHEAD: usize = 1024;
    const FEW: usize = 32;
    let poor = |im: &Improver| -> Vec<u32> {
        let is = crate::pool::runs(im.tets.len(), 4096, |t| im.alive[t] && im.q(im.tets[t]) < BAD);
        (0..is.len() as u32).filter(|&t| is[t as usize]).collect()
    };
    for _pass in 0..6 {
        let mut changed = 0;
        let bad = poor(&im);
        if bad.is_empty() {
            break;
        }
        for bad in bad.chunks(AHEAD) {
            let then = im.now;
            let ask = |t: u32| im.alive[t as usize] && !im.same_since(t, im.stuck[t as usize]) && im.flip(t) == Flip::No;
            let failed = crate::pool::runs(bad.len(), FEW, |k| ask(bad[k]));
            for (&t, failed) in bad.iter().zip(failed) {
                if failed {
                    im.stuck[t as usize] = then;
                }
                if !im.alive[t as usize] || im.same_since(t, im.stuck[t as usize]) {
                    continue;
                }
                let flip = im.flip(t);
                if flip == Flip::No {
                    im.stuck[t as usize] = im.now;
                }
                if im.make(flip) {
                    changed += 1;
                }
            }
        }
        // smoothing around what is still poor
        let bad = poor(&im);
        for bad in bad.chunks(AHEAD) {
            let then = im.now;
            let mut at: Vec<u32> = bad.iter().flat_map(|&t| im.tets[t as usize]).filter(|&x| im.touched[x as usize] > im.settled[x as usize]).collect();
            at.sort_unstable();
            at.dedup();
            let failed = crate::pool::runs(at.len(), FEW, |k| im.smooth(at[k]).is_none());
            for (&x, _) in at.iter().zip(failed).filter(|f| f.1) {
                im.settled[x as usize] = then;
            }
            for &t in bad {
                for x in im.tets[t as usize] {
                    if im.touched[x as usize] <= im.settled[x as usize] {
                        continue;
                    }
                    match im.smooth(x) {
                        Some(p) => {
                            im.move_to(x, p);
                            changed += 1;
                        }
                        None => im.settled[x as usize] = im.now,
                    }
                }
            }
        }
        if changed == 0 {
            break;
        }
    }
    let Improver { tets, alive, .. } = im;
    mesh.tets = tets.into_iter().zip(alive).filter(|(_, a)| *a).map(|(t, _)| t).collect();
    // refresh boundary tet ids and stats
    let mut face_tet: HashMap<[u32; 3], u32> = HashMap::with_capacity_and_hasher(mesh.boundary.len(), Default::default());
    for f in &mesh.boundary {
        let mut k = f.v;
        k.sort_unstable();
        face_tet.insert(k, u32::MAX);
    }
    const FACE: [[usize; 3]; 4] = [[1, 2, 3], [0, 3, 2], [0, 1, 3], [0, 2, 1]];
    for (t, tet) in mesh.tets.iter().enumerate() {
        for f in FACE {
            let mut k = f.map(|i| tet[i]);
            k.sort_unstable();
            if let Some(slot) = face_tet.get_mut(&k) {
                *slot = t as u32;
            }
        }
    }
    for f in &mut mesh.boundary {
        let mut k = f.v;
        k.sort_unstable();
        f.tet = face_tet[&k];
    }
    let (min_dih, poor) = shapes(&mesh.tets, &mesh.points);
    mesh.stats.tets = mesh.tets.len();
    mesh.stats.min_dihedral_deg = min_dih;
    mesh.stats.poor_tets = poor;
}

// ---------------------------------------------------------------------------------------
// Test surfaces (also used by fea/buckling tests and benches)

/// Closed outward triangle mesh of an axis-aligned box.
pub fn box_surface(lo: P3, hi: P3) -> (Vec<P3>, Vec<[u32; 3]>) {
    let v: Vec<P3> = (0..8).map(|i| [if i & 1 == 0 { lo[0] } else { hi[0] }, if i & 2 == 0 { lo[1] } else { hi[1] }, if i & 4 == 0 { lo[2] } else { hi[2] }]).collect();
    let quads = [[0, 2, 3, 1], [4, 5, 7, 6], [0, 1, 5, 4], [2, 6, 7, 3], [0, 4, 6, 2], [1, 3, 7, 5]];
    let mut t = Vec::new();
    for q in quads {
        t.push([q[0], q[1], q[2]]);
        t.push([q[0], q[2], q[3]]);
    }
    (v, t)
}

/// Closed outward triangle mesh of a prism: a simple polygon (counter-clockwise in xy)
/// extruded from z0 to z1. The caps are fan/ear triangulated.
pub fn prism_surface(poly: &[[f64; 2]], z0: f64, z1: f64) -> (Vec<P3>, Vec<[u32; 3]>) {
    let n = poly.len();
    let mut v: Vec<P3> = poly.iter().map(|p| [p[0], p[1], z0]).collect();
    v.extend(poly.iter().map(|p| [p[0], p[1], z1]));
    let mut t = Vec::new();
    for i in 0..n {
        let j = (i + 1) % n;
        let (a, b, c, d) = (i as u32, j as u32, (j + n) as u32, (i + n) as u32);
        t.push([a, b, c]);
        t.push([a, c, d]);
    }
    for tri in ear_clip(poly) {
        t.push([tri[0], tri[2], tri[1]]); // bottom faces down
        t.push([tri[0] + n as u32, tri[1] + n as u32, tri[2] + n as u32]);
    }
    (v, t)
}

/// Polygon with holes is not needed here; simple ear clipping of a CCW polygon.
pub fn ear_clip(poly: &[[f64; 2]]) -> Vec<[u32; 3]> {
    let mut idx: Vec<usize> = (0..poly.len()).collect();
    let mut out = Vec::new();
    let cross2 = |o: [f64; 2], a: [f64; 2], b: [f64; 2]| (a[0] - o[0]) * (b[1] - o[1]) - (a[1] - o[1]) * (b[0] - o[0]);
    let mut guard = 0;
    while idx.len() > 3 && guard < 100000 {
        guard += 1;
        let m = idx.len();
        let mut clipped = false;
        for k in 0..m {
            let (i0, i1, i2) = (idx[(k + m - 1) % m], idx[k], idx[(k + 1) % m]);
            let (a, b, c) = (poly[i0], poly[i1], poly[i2]);
            if cross2(a, b, c) <= 0.0 {
                continue;
            }
            let inside = idx.iter().any(|&j| {
                if j == i0 || j == i1 || j == i2 {
                    return false;
                }
                let p = poly[j];
                cross2(a, b, p) >= 0.0 && cross2(b, c, p) >= 0.0 && cross2(c, a, p) >= 0.0
            });
            if inside {
                continue;
            }
            out.push([i0 as u32, i1 as u32, i2 as u32]);
            idx.remove(k);
            clipped = true;
            break;
        }
        if !clipped {
            break;
        }
    }
    if idx.len() == 3 {
        out.push([idx[0] as u32, idx[1] as u32, idx[2] as u32]);
    }
    out
}

/// Closed outward mesh of an annular sector (a slice of a thick-walled tube): radii a < b,
/// angles th0..th1 (radians), z0..z1, `seg` facets along the arc. A full ring when the
/// angle span is 2 pi.
pub fn ring_sector_surface(a: f64, b: f64, th0: f64, th1: f64, z0: f64, z1: f64, seg: usize) -> (Vec<P3>, Vec<[u32; 3]>) {
    let full = (th1 - th0 - std::f64::consts::TAU).abs() < 1e-12;
    let ncol = if full { seg } else { seg + 1 };
    let mut v = Vec::new();
    // index: ring r (0 inner,1 outer), level l (0 z0, 1 z1), column i
    let id = |r: usize, l: usize, i: usize| ((r * 2 + l) * ncol + (i % ncol)) as u32;
    for r in 0..2 {
        for l in 0..2 {
            for i in 0..ncol {
                let th = th0 + (th1 - th0) * i as f64 / seg as f64;
                let rad = if r == 0 { a } else { b };
                v.push([rad * th.dcos(), rad * th.dsin(), if l == 0 { z0 } else { z1 }]);
            }
        }
    }
    let mut t = Vec::new();
    for i in 0..seg {
        let j = i + 1;
        // outer wall (normal outward +r)
        t.push([id(1, 0, i), id(1, 0, j), id(1, 1, j)]);
        t.push([id(1, 0, i), id(1, 1, j), id(1, 1, i)]);
        // inner wall (normal toward axis)
        t.push([id(0, 0, i), id(0, 1, j), id(0, 0, j)]);
        t.push([id(0, 0, i), id(0, 1, i), id(0, 1, j)]);
        // bottom (normal -z)
        t.push([id(0, 0, i), id(0, 0, j), id(1, 0, j)]);
        t.push([id(0, 0, i), id(1, 0, j), id(1, 0, i)]);
        // top (+z)
        t.push([id(0, 1, i), id(1, 1, j), id(0, 1, j)]);
        t.push([id(0, 1, i), id(1, 1, i), id(1, 1, j)]);
    }
    if !full {
        // end at th0 (normal -theta), end at th1 (+theta)
        let (s, e) = (0, seg);
        t.push([id(0, 0, s), id(1, 0, s), id(1, 1, s)]);
        t.push([id(0, 0, s), id(1, 1, s), id(0, 1, s)]);
        t.push([id(0, 0, e), id(1, 1, e), id(1, 0, e)]);
        t.push([id(0, 0, e), id(0, 1, e), id(1, 1, e)]);
    }
    (v, t)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The nearest triangle is the nearest of all, from on the surface, from beside it and from far off. (From far off all the empty
    /// cells on the way were looked at, and a walk round a tube's end took 40 s.)
    #[test]
    fn the_nearest_is_found_from_far_off_too() {
        // A long strip that waves, one cell of the grid high or so.
        let mut v = Vec::new();
        let mut t = Vec::new();
        for i in 0..600u32 {
            let x = i as f64 * 1.5;
            v.extend([[x, 0.0, (x * 0.1).dsin()], [x, 9.0, (x * 0.13).dcos()]]);
            if i > 0 {
                let a = 2 * i;
                t.extend([[a - 2, a, a + 1], [a - 2, a + 1, a - 1]]);
            }
        }
        let index = TriIndex::new(&v, &t);
        let began = std::time::Instant::now();
        for (k, off) in [0.01, 1.0, 20.0, 300.0, 800.0, 5000.0].into_iter().enumerate() {
            for way in [[1.0, 0.0, 0.0], [-1.0, 0.1, 0.0], [0.0, 1.0, 0.2], [0.3, -1.0, 0.0], [0.0, 0.1, 1.0], [0.5, 0.5, -1.0]] {
                let p = add([137.0 * k as f64 + 20.0, 4.0, 0.3], scale(unit(way), off));
                let of = |i: u32| { let (a, b, c) = index.tri(i); dist(p, closest_on_tri(p, a, b, c)) };
                let best = (0..t.len() as u32).map(of).fold(f64::INFINITY, f64::min);
                let (i, d, _) = index.nearest_by(p, |_| 0.0);
                assert!((d - best).abs() <= 1e-9 * (1.0 + best) && of(i) == d, "{p:?}: {d} for {best}");
            }
        }
        assert!(began.elapsed() < std::time::Duration::from_secs(5), "{:?}", began.elapsed());
    }

    /// The two-double stage of the exact signs must agree with the expansions wherever it
    /// answers, and leave true ties to them.
    #[test]
    fn exact_signs_agree() {
        let mut seed = 7u64;
        let mut next = || {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            (seed >> 11) as f64 / (1u64 << 53) as f64
        };
        let mut seen = [[0; 3]; 2];
        for k in 0..60_000 {
            // Points about a sphere and about a plane (off by rounding, a hair, or not at all),
            // on a grid, and anywhere.
            let hair = [0.0, 1e-16, 1e-14, 1e-9][k / 4 % 4];
            let mut p: [P3; 5] = std::array::from_fn(|_| [next() * 40.0 - 20.0, next() * 40.0 - 20.0, next() * 40.0 - 20.0]);
            for p in &mut p {
                match k % 4 {
                    0 => *p = add(scale(unit(*p), 13.7 + hair * (next() - 0.5)), [3.1, -2.7, 0.9]),
                    1 => p[2] = 0.3 * p[0] - 0.7 * p[1] + 0.1 + hair * (next() - 0.5),
                    2 => *p = p.map(|v| (v / 8.0).round() * 8.0),
                    _ => {}
                }
            }
            let [a, b, c, d, e] = p;
            let signs = [(exact::orient_sign(a, b, c, d), exact::orient_sign_long(a, b, c, d)), (exact::insphere_sign(a, b, c, d, e), exact::insphere_sign_long(a, b, c, d, e))];
            for (seen, (short, long)) in seen.iter_mut().zip(signs) {
                assert_eq!(short, long, "{p:?}");
                seen[(long + 1.0) as usize] += 1;
            }
        }
        assert!(seen.iter().flatten().all(|&n| n > 500), "{seen:?}");
    }

    /// Trying ahead and passing over what failed before must leave the mesh that trying every
    /// flip and every move in turn leaves.
    #[test]
    fn improving_ahead_is_as_one_by_one() {
        fn one_by_one(mesh: &TetMesh) -> (Vec<P3>, Vec<[u32; 4]>) {
            let n = mesh.points.len();
            let (mut points, tets) = (mesh.points.clone(), mesh.tets.clone());
            let mut fixed = vec![false; n];
            mesh.boundary.iter().flat_map(|f| f.v).for_each(|v| fixed[v as usize] = true);
            let mut vt = vec![Vec::new(); n];
            for (t, tet) in tets.iter().enumerate() {
                tet.iter().for_each(|&x| vt[x as usize].push(t as u32));
            }
            let (alive, stuck) = (vec![true; tets.len()], vec![0; tets.len()]);
            let mut im = Improver { pts: &mut points, tets, alive, vt, fixed, now: 1, touched: vec![1; n], stuck, settled: vec![0; n] };
            let poor = |im: &Improver| (0..im.tets.len() as u32).filter(|&t| im.alive[t as usize] && im.q(im.tets[t as usize]) < 0.25).collect::<Vec<u32>>();
            for _ in 0..6 {
                let mut changed = false;
                let bad = poor(&im);
                if bad.is_empty() {
                    break;
                }
                for t in bad {
                    if im.alive[t as usize] {
                        let flip = im.flip(t);
                        changed |= im.make(flip);
                    }
                }
                for t in poor(&im) {
                    for x in im.tets[t as usize] {
                        if let Some(p) = im.smooth(x) {
                            im.move_to(x, p);
                            changed = true;
                        }
                    }
                }
                if !changed {
                    break;
                }
            }
            let Improver { tets, alive, .. } = im;
            (points, tets.into_iter().zip(alive).filter(|t| t.1).map(|t| t.0).collect())
        }
        let mut poor = 0;
        for (k, size) in [(0, 1.1), (1, 1.7), (2, 0.8)] {
            // Points anywhere in a box: a mesh with many flat elements.
            let (lo, hi) = ([0.0; 3], [12.0, 9.0, 7.0]);
            let (v, t) = box_surface(lo, hi);
            let mut mesh = tetrahedralize(&v, &t, &SizeGrid::uniform(lo, hi, size, 12), &TetMeshOptions::default()).unwrap();
            let mut on = vec![false; mesh.points.len()];
            mesh.boundary.iter().flat_map(|f| f.v).for_each(|v| on[v as usize] = true);
            let mut seed = k as u64 + 3;
            for i in 0..mesh.points.len() {
                let p = mesh.points[i];
                let by: P3 = std::array::from_fn(|_| {
                    seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
                    ((seed >> 11) as f64 / (1u64 << 53) as f64 - 0.5) * 0.9 * size
                });
                if on[i] {
                    continue;
                }
                mesh.points[i] = add(p, by);
                if mesh.tets.iter().filter(|t| t.contains(&(i as u32))).any(|t| tet_volume(mesh.points[t[0] as usize], mesh.points[t[1] as usize], mesh.points[t[2] as usize], mesh.points[t[3] as usize]) <= 0.0) {
                    mesh.points[i] = p;
                }
            }
            poor += mesh.tets.iter().filter(|t| { let [a, b, c, d] = t.map(|i| mesh.points[i as usize]); tet_quality(a, b, c, d) < 0.25 }).count();
            let (points, tets) = one_by_one(&mesh);
            let before = mesh.tets.clone();
            improve(&mut mesh);
            assert!(mesh.tets != before, "something to do");
            assert!(mesh.points == points && mesh.tets == tets, "size {size}");
        }
        assert!(poor > 300, "{poor}");
    }

    /// Every tetrahedron's neighbour across a face has that face too, and it as its neighbour.
    #[test]
    fn neighbours_share_their_face() {
        let mut dt = Delaunay::new([0.0; 3], [9.0; 3]);
        for k in 0..900u32 {
            // A regular grid (ties everywhere), then points between.
            let q = if k < 729 { [k % 9, k / 9 % 9, k / 81].map(|v| v as f64) } else { [k * 37 % 89, k * 53 % 83, k * 71 % 79].map(|v| v as f64 * 0.1) };
            assert!(dt.insert(q, 1e-9).is_some(), "{q:?}");
        }
        let mut seen = 0;
        for t in dt.alive() {
            for i in 0..4 {
                let n = dt.nbr[t as usize][i];
                if n == NONE {
                    continue;
                }
                seen += 1;
                let k = (0..4).find(|&k| dt.nbr[n as usize][k] == t).expect("goes both ways");
                let face = |t: u32, i: usize| { let mut f: Vec<u32> = (0..4).filter(|&k| k != i).map(|k| dt.tets[t as usize][k]).collect(); f.sort(); f };
                assert!(!dt.dead[n as usize] && face(t, i) == face(n, k));
            }
        }
        assert!(seen > 10_000, "{seen}");
    }

    #[test]
    fn predicates_have_expected_signs() {
        let a = [0.0, 0.0, 0.0];
        let b = [1.0, 0.0, 0.0];
        let c = [0.0, 1.0, 0.0];
        let d = [0.0, 0.0, 1.0];
        assert!(orient(a, b, c, d) > 0.0);
        assert!(insphere(a, b, c, d, [0.3, 0.3, 0.3]) > 0.0);
        assert!(insphere(a, b, c, d, [3.0, 3.0, 3.0]) < 0.0);
        // exact signs on degenerate and nearly degenerate input
        assert_eq!(orient_robust(a, b, c, [0.3, 0.7, 0.0]), 0.0);
        assert!(orient_robust(a, b, c, [0.3, 0.7, 1e-300]) > 0.0);
        assert!(orient_robust(a, b, c, [0.3, 0.7, -1e-300]) < 0.0);
        // (1, 1, 0) lies exactly on the circumsphere of the unit corner tet (centre z = 0.5)
        assert_eq!(insphere_robust(a, b, c, d, [1.0, 1.0, 0.0]), 0.0);
        assert!(insphere_robust(a, b, c, d, [1.0, 1.0, 1e-200]) > 0.0);
        assert!(insphere_robust(a, b, c, d, [1.0, 1.0, -1e-200]) < 0.0);
        let x = 1.0 + 1e-15;
        assert!(insphere_robust(a, b, c, d, [x, 0.0, 0.0]) < 0.0);
        assert!(insphere_robust(a, b, c, d, [1.0 - 1e-16, 0.0, 0.0]) > 0.0);
    }

    fn mesh_box(h: f64) -> TetMesh {
        let (v, t) = box_surface([0.0; 3], [10.0, 4.0, 3.0]);
        tetrahedralize(&v, &t, &SizeGrid::constant(h), &TetMeshOptions::default()).unwrap()
    }

    #[test]
    fn box_mesh_conforms_and_has_exact_volume() {
        for h in [3.0, 1.0, 0.6] {
            let m = mesh_box(h);
            assert!(m.stats.conforming, "h {h}: {:?}", m.stats);
            assert!((m.stats.volume - 120.0).abs() < 1e-9 * 120.0, "h {h} vol {}", m.stats.volume);
            assert!(m.tets.iter().all(|t| tet_volume(m.points[t[0] as usize], m.points[t[1] as usize], m.points[t[2] as usize], m.points[t[3] as usize]) > 0.0));
            let area: f64 = m.boundary.iter().map(|f| {
                let p = f.v.map(|x| m.points[x as usize]);
                0.5 * norm(cross(sub(p[1], p[0]), sub(p[2], p[0])))
            }).sum();
            assert!((area - 2.0 * (40.0 + 30.0 + 12.0)).abs() < 1e-9 * area, "area {area}");
            eprintln!("h {h}: {:?}", m.stats);
        }
    }

    /// What is held of a flat face ends where it was said to, however large the elements beside it.
    #[test]
    fn elements_end_where_an_area_does() {
        // A block with a strip across its lower face, half a mm wide.
        let (x, strip) = ([0.0, 6.0, 6.5, 20.0], 0.5 * 10.0);
        let v: Vec<P3> = (0..16).map(|i| [x[i % 4], 10.0 * (i / 4 % 2) as f64, 5.0 * (i / 8) as f64]).collect();
        let n = |i: usize, j: usize, k: usize| (8 * k + 4 * j + i) as u32;
        let mut t: Vec<[u32; 3]> = Vec::new();
        let mut quad = |a: u32, b: u32, c: u32, d: u32| t.extend([[a, b, c], [a, c, d]]);
        for i in 0..3 {
            quad(n(i, 0, 0), n(i, 1, 0), n(i + 1, 1, 0), n(i + 1, 0, 0));
            quad(n(i, 0, 1), n(i + 1, 0, 1), n(i + 1, 1, 1), n(i, 1, 1));
            quad(n(i, 0, 0), n(i + 1, 0, 0), n(i + 1, 0, 1), n(i, 0, 1));
            quad(n(i + 1, 1, 0), n(i, 1, 0), n(i, 1, 1), n(i + 1, 1, 1));
        }
        quad(n(0, 1, 0), n(0, 0, 0), n(0, 0, 1), n(0, 1, 1));
        quad(n(3, 0, 0), n(3, 1, 0), n(3, 1, 1), n(3, 0, 1));
        let low = |f: &[u32; 3]| f.iter().all(|&i| { let p = v[i as usize]; p[2] == 0.0 && (6.0..=6.5).contains(&p[0]) });
        let areas: Vec<u32> = t.iter().map(|f| low(f) as u32).collect();
        for h in [1.0, 2.0, 4.0] {
            let m = tetrahedralize(&v, &t, &SizeGrid::constant(h), &TetMeshOptions { areas: areas.clone(), ..Default::default() }).unwrap();
            let of = |f: &BoundaryFace| { let p = f.v.map(|i| m.points[i as usize]); 0.5 * norm(cross(sub(p[1], p[0]), sub(p[2], p[0]))) };
            let held: f64 = m.boundary.iter().filter(|f| areas[f.source_tri as usize] == 1).map(of).sum();
            assert!((held - strip).abs() < 1e-9 && m.stats.conforming, "{held} of {strip} at {h}");
        }
    }

    #[test]
    fn boundary_faces_map_to_their_source_triangles() {
        let m = mesh_box(1.0);
        let (v, t) = box_surface([0.0; 3], [10.0, 4.0, 3.0]);
        for f in &m.boundary {
            let src = t[f.source_tri as usize];
            let n = unit(cross(sub(v[src[1] as usize], v[src[0] as usize]), sub(v[src[2] as usize], v[src[0] as usize])));
            let p = f.v.map(|x| m.points[x as usize]);
            let fnrm = unit(cross(sub(p[1], p[0]), sub(p[2], p[0])));
            assert!(dot3(n, fnrm) > 0.999);
        }
    }

    /// Two faces a ten-thousandth of a mm out of line are one, and what each element's face is of is still known.
    #[test]
    fn a_step_too_low_to_be_one_is_closed() {
        for (out, steps) in [(1e-4, false), (-2e-4, false), (0.2, true)] {
            let x = 30.0;
            let l = [[0.0, 0.0], [x + out, 0.0], [x + out, 2.0], [x, 2.0], [x, 20.0], [x - 2.0, 20.0], [x - 2.0, 2.0], [0.0, 2.0]];
            let (v, t) = prism_surface(&l, 0.0, 8.0);
            assert_eq!(without_steps(&v, &t).is_none(), steps);
            let m = tetrahedralize(&v, &t, &SizeGrid::constant(1.2), &TetMeshOptions::default()).unwrap();
            assert!(m.stats.conforming, "{:?}", m.stats);
            let exact = enclosed_volume(&v, &t);
            assert!((m.stats.volume - exact).abs() < 1e-4 * exact, "{:?}", m.stats);
            let least = m.tets.iter().map(|t| { let p = t.map(|i| m.points[i as usize]); crate::fea::TET10_EDGES.iter().map(|&(a, b)| dist(p[a], p[b])).fold(f64::INFINITY, f64::min) }).fold(f64::INFINITY, f64::min);
            assert!(steps || (least > 0.1 && m.stats.min_dihedral_deg > 5.0), "an edge of {least} mm, {:?}", m.stats);
            for f in &m.boundary {
                let way = |p: [P3; 3]| unit(cross(sub(p[1], p[0]), sub(p[2], p[0])));
                let (own, of) = (f.v.map(|i| m.points[i as usize]), t[f.source_tri as usize].map(|i| v[i as usize]));
                assert!(dot3(way(own), way(of)) > 0.99 && dot3(sub(own[0], of[0]), way(of)).abs() < 1e-3, "{own:?} is not of {of:?}");
            }
        }
        let (v, t) = box_surface([0.0; 3], [10.0, 4.0, 3.0]);
        assert!(without_steps(&v, &t).is_none());
    }

    #[test]
    fn ring_and_l_shape_mesh_conform() {
        let (v, t) = ring_sector_surface(10.0, 20.0, 0.0, std::f64::consts::FRAC_PI_2, 0.0, 3.0, 48);
        let m = tetrahedralize(&v, &t, &SizeGrid::constant(1.5), &TetMeshOptions::default()).unwrap();
        let exact = enclosed_volume(&v, &t);
        assert!((m.stats.volume - exact).abs() < 1e-6 * exact, "{:?}", m.stats);
        eprintln!("ring: {:?}", m.stats);
        let l = [[0.0, 0.0], [30.0, 0.0], [30.0, 5.0], [5.0, 5.0], [5.0, 25.0], [0.0, 25.0]];
        let (v, t) = prism_surface(&l, 0.0, 8.0);
        let m = tetrahedralize(&v, &t, &SizeGrid::constant(1.2), &TetMeshOptions::default()).unwrap();
        let exact = enclosed_volume(&v, &t);
        assert!((m.stats.volume - exact).abs() < 1e-6 * exact, "{:?}", m.stats);
        eprintln!("L: {:?}", m.stats);
    }

    #[test]
    fn graded_size_field_refines_locally() {
        let (v, t) = box_surface([0.0; 3], [20.0, 20.0, 5.0]);
        let mut g = SizeGrid::uniform([0.0; 3], [20.0, 20.0, 5.0], 3.0, 40);
        g.refine_ball([0.0, 0.0, 0.0], 3.0, 0.5);
        g.limit_gradation(0.3);
        let m = tetrahedralize(&v, &t, &g, &TetMeshOptions::default()).unwrap();
        assert!(m.stats.conforming);
        // more points near the refined corner than in the far corner
        let near = m.points.iter().filter(|p| norm(**p) < 5.0).count();
        let far = m.points.iter().filter(|p| dist(**p, [20.0, 20.0, 0.0]) < 5.0).count();
        assert!(near > 3 * far, "near {near} far {far}");
    }

    #[test]
    fn thin_walled_hollow_box_gets_elements_through_the_wall() {
        // 30 mm cube with 1.5 mm walls: outer shell plus an inward-facing inner shell
        let (mut v, mut t) = box_surface([0.0; 3], [30.0; 3]);
        let (vi, ti) = box_surface([1.5; 3], [28.5; 3]);
        let off = v.len() as u32;
        v.extend(vi);
        t.extend(ti.iter().map(|f| [f[0] + off, f[2] + off, f[1] + off]));
        let m = tetrahedralize(&v, &t, &SizeGrid::constant(6.0), &TetMeshOptions::default()).unwrap();
        let exact = 30f64.powi(3) - 27f64.powi(3);
        assert!(m.stats.conforming && (m.stats.volume - exact).abs() < 1e-6 * exact, "{:?}", m.stats);
        // elements are about the wall thickness, not the 6 mm asked for
        let edges: Vec<f64> = m.tets.iter().flat_map(|tt| {
            let p = tt.map(|x| m.points[x as usize]);
            (0..4).flat_map(|i| (i + 1..4).map(move |j| (i, j))).map(move |(i, j)| dist(p[i], p[j]))
        }).collect();
        let mean = edges.iter().sum::<f64>() / edges.len() as f64;
        eprintln!("hollow box: {:?}, mean edge {mean:.2}", m.stats);
        assert!(mean < 2.2, "{mean}");
        assert!(m.stats.min_dihedral_deg > 3.0, "{:?}", m.stats);
    }

    #[test]
    fn same_input_gives_the_same_mesh() {
        let l = [[0.0, 0.0], [30.0, 0.0], [30.0, 5.0], [5.0, 5.0], [5.0, 25.0], [0.0, 25.0]];
        let (v, t) = prism_surface(&l, 0.0, 8.0);
        let a = tetrahedralize(&v, &t, &SizeGrid::constant(1.7), &TetMeshOptions::default()).unwrap();
        let b = tetrahedralize(&v, &t, &SizeGrid::constant(1.7), &TetMeshOptions::default()).unwrap();
        assert_eq!(a.points, b.points);
        assert_eq!(a.tets, b.tets);
    }

    /// A round that goes on from the one before makes the mesh it would have made from nothing.
    #[test]
    fn a_later_round_is_as_from_the_start() {
        // A box with a slot nearly through it: thin, with corners that point inwards.
        let outline = [[0.0, 0.0], [20.0, 0.0], [20.0, 9.0], [10.4, 9.0], [10.1, 0.6], [9.7, 9.0], [0.0, 9.0]];
        let n = outline.len() as u32;
        let v: Vec<P3> = [0.0, 6.0].iter().flat_map(|&z| outline.iter().map(move |p| [p[0], p[1], z])).collect();
        let mut t: Vec<[u32; 3]> = [[0, 1, 4], [1, 2, 3], [1, 3, 4], [0, 4, 5], [0, 5, 6]].iter().flat_map(|&[a, b, c]| [[a, c, b], [a + n, b + n, c + n]]).collect();
        t.extend((0..n).flat_map(|i| { let j = (i + 1) % n; [[i, j, j + n], [i, j + n, i + n]] }));
        check_closed(&v, &t).unwrap();
        let (lo, hi, scale_len) = ([0.0; 3], [20.0, 9.0, 6.0], norm([20.0, 9.0, 6.0]));
        let (index, size) = (TriIndex::new(&v, &t), SizeGrid::uniform(lo, hi, 1.5, 12));
        let mut surf = SurfMesh::new(v.clone(), t.clone());
        surf.refine(&size, 100_000);
        surf.flip_all();
        surf.jitter(v.len());
        let interior = interior_points(&index, lo, hi, &size, 100_000);
        assert!(!interior.is_empty());
        let (mut started, mut judged) = (None, Judged::default());
        for round in 0..5 {
            let on = build_once(&mut started, &mut judged, &surf, &interior, &index, lo, hi, scale_len, None).unwrap();
            let new = build_once(&mut None, &mut Judged::default(), &surf, &interior, &index, lo, hi, scale_len, None).unwrap();
            let bits = |p: &[P3]| p.iter().flatten().map(|x| x.to_bits()).collect::<Vec<u64>>();
            let faces = |m: &TetMesh| m.boundary.iter().map(|b| (b.v, b.tet, b.source_tri)).collect::<Vec<_>>();
            assert!(on.0.tets == new.0.tets && bits(&on.0.points) == bits(&new.0.points) && faces(&on.0) == faces(&new.0), "round {round}");
            assert!(on.1 == new.1 && bits(&on.2) == bits(&new.2), "round {round}");
            assert!(started.is_some() && !judged.is_empty());
            for k in 0..6 {
                let f = surf.tris[(k * 97 + 31 * round) % surf.tris.len()];
                surf.split(f[0], f[1]);
            }
        }
    }

    #[test]
    fn open_surface_is_refused_with_the_edge() {
        let (v, mut t) = box_surface([0.0; 3], [1.0; 3]);
        t.pop();
        let e = tetrahedralize(&v, &t, &SizeGrid::constant(0.5), &TetMeshOptions::default()).unwrap_err();
        assert!(matches!(e, MeshError::NotClosed { .. }), "{e}");
        let (v, t) = box_surface([0.0; 3], [1.0; 3]);
        let flipped: Vec<[u32; 3]> = t.iter().map(|f| [f[0], f[2], f[1]]).collect();
        assert_eq!(tetrahedralize(&v, &flipped, &SizeGrid::constant(0.5), &TetMeshOptions::default()).unwrap_err(), MeshError::InsideOut);
        let e = tetrahedralize(&v, &t, &SizeGrid::constant(0.001), &TetMeshOptions::default()).unwrap_err();
        assert!(matches!(e, MeshError::TooManyElements { .. }), "{e}");
        assert!(e.to_string().contains("mm would fit"));
    }
}

#[cfg(test)]
mod quality {
    use super::*;

    fn worst(v: &[P3], t: &[[u32; 3]], h: f64) -> (f64, usize, usize) {
        let m = tetrahedralize(v, t, &SizeGrid::constant(h), &TetMeshOptions::default()).unwrap();
        assert!(m.stats.conforming);
        let flat = m.tets.iter().filter(|tt| min_dihedral_deg(tt.map(|x| m.points[x as usize])) < 1.0).count();
        (m.stats.min_dihedral_deg, flat, m.tets.len())
    }

    /// Guards against the regressions met while building the mesher: flat tetrahedra from
    /// lattice points aligned with surface samples, and slivers from skinny surface facets.
    #[test]
    fn no_flat_elements_on_boxes_and_thin_rings() {
        let (v, t) = box_surface([0.0; 3], [100.0, 10.0, 10.0]);
        let (d, flat, n) = worst(&v, &t, 2.2);
        eprintln!("beam: min dihedral {d:.2}, {flat} under 1 deg of {n}");
        assert!(d > 5.0, "{d}");
        assert!(n < 16000, "{n} tets: point density regressed");
        let (v, t) = ring_sector_surface(10.0, 20.0, 0.0, std::f64::consts::FRAC_PI_2, 0.0, 2.0, 64);
        let (d, flat, n) = worst(&v, &t, 1.5);
        eprintln!("ring: min dihedral {d:.2}, {flat} under 1 deg of {n}");
        assert!(d > 0.2 && flat * 100 < n, "{d} {flat}/{n}");
    }
}
