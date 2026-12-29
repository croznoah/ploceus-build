//! A closed triangle mesh of one part in place, as the thermal and water solvers read it
//! (millimetres). Kept here so those solvers need nothing from the kernel: the evaluator
//! hands over the tessellation it already has. Also small builders (boxes, cylinders,
//! voxel solids) for tests and examples, and the column crossings both solvers voxelise with.

use ploceus_geom::math::Math;
use ploceus_geom::{Vec3, v3};

#[derive(Clone, Debug, Default)]
pub struct SolidMesh {
    pub positions: Vec<Vec3>,
    pub triangles: Vec<[u32; 3]>,
}

impl SolidMesh {
    pub fn new(positions: Vec<Vec3>, triangles: Vec<[u32; 3]>) -> Self {
        SolidMesh { positions, triangles }
    }

    /// An axis-aligned box from corner `lo` to corner `hi`, outward-facing triangles.
    pub fn cuboid(lo: Vec3, hi: Vec3) -> Self {
        let p = |i: usize| v3(if i & 1 == 0 { lo.x } else { hi.x }, if i & 2 == 0 { lo.y } else { hi.y }, if i & 4 == 0 { lo.z } else { hi.z });
        let positions = (0..8).map(p).collect();
        // Quads as (a, b, c, d) counter-clockwise seen from outside.
        let quads = [[0, 2, 3, 1], [4, 5, 7, 6], [0, 1, 5, 4], [2, 6, 7, 3], [0, 4, 6, 2], [1, 3, 7, 5]];
        let mut triangles = Vec::new();
        for q in quads {
            triangles.push([q[0], q[1], q[2]]);
            triangles.push([q[0], q[2], q[3]]);
        }
        SolidMesh { positions, triangles }
    }

    /// A cylinder standing on `base` (centre of its bottom disc), radius `r`, height `h` along
    /// +z, with `n` sides.
    pub fn cylinder(base: Vec3, r: f64, h: f64, n: usize) -> Self {
        let n = n.max(3);
        let mut positions = Vec::with_capacity(2 * n + 2);
        for k in 0..n {
            let a = std::f64::consts::TAU * k as f64 / n as f64;
            positions.push(base + v3(r * a.dcos(), r * a.dsin(), 0.0));
            positions.push(base + v3(r * a.dcos(), r * a.dsin(), h));
        }
        let (bc, tc) = (positions.len() as u32, positions.len() as u32 + 1);
        positions.push(base);
        positions.push(base + v3(0.0, 0.0, h));
        let mut triangles = Vec::new();
        for k in 0..n {
            let (b0, t0) = (2 * k as u32, 2 * k as u32 + 1);
            let (b1, t1) = (2 * ((k + 1) % n) as u32, 2 * ((k + 1) % n) as u32 + 1);
            triangles.push([b0, b1, t1]);
            triangles.push([b0, t1, t0]);
            triangles.push([bc, b1, b0]);
            triangles.push([tc, t0, t1]);
        }
        SolidMesh { positions, triangles }
    }

    /// The boundary of a voxel solid: cell `(i, j, k)` spans `lo + (i, j, k) * cell` to one
    /// cell further, and is solid where `inside` says so. Faces between solid and empty cells
    /// become two triangles each. Closed and outward-facing; for tests and quick solids.
    pub fn from_voxels(lo: Vec3, cell: f64, dims: [usize; 3], inside: impl Fn(usize, usize, usize) -> bool) -> Self {
        let [nx, ny, nz] = dims;
        let solid = |i: i64, j: i64, k: i64| i >= 0 && j >= 0 && k >= 0 && (i as usize) < nx && (j as usize) < ny && (k as usize) < nz && inside(i as usize, j as usize, k as usize);
        let mut index = std::collections::HashMap::new();
        let mut positions = Vec::new();
        let mut vert = |i: i64, j: i64, k: i64, positions: &mut Vec<Vec3>| -> u32 {
            *index.entry((i, j, k)).or_insert_with(|| {
                positions.push(lo + v3(i as f64, j as f64, k as f64) * cell);
                positions.len() as u32 - 1
            })
        };
        let mut triangles = Vec::new();
        for k in 0..nz as i64 {
            for j in 0..ny as i64 {
                for i in 0..nx as i64 {
                    if !solid(i, j, k) {
                        continue;
                    }
                    // For each of the six sides: the neighbour, and the face corners
                    // counter-clockwise seen from outside.
                    let sides: [((i64, i64, i64), [(i64, i64, i64); 4]); 6] = [
                        ((-1, 0, 0), [(0, 0, 0), (0, 0, 1), (0, 1, 1), (0, 1, 0)]),
                        ((1, 0, 0), [(1, 0, 0), (1, 1, 0), (1, 1, 1), (1, 0, 1)]),
                        ((0, -1, 0), [(0, 0, 0), (1, 0, 0), (1, 0, 1), (0, 0, 1)]),
                        ((0, 1, 0), [(0, 1, 0), (0, 1, 1), (1, 1, 1), (1, 1, 0)]),
                        ((0, 0, -1), [(0, 0, 0), (0, 1, 0), (1, 1, 0), (1, 0, 0)]),
                        ((0, 0, 1), [(0, 0, 1), (1, 0, 1), (1, 1, 1), (0, 1, 1)]),
                    ];
                    for ((di, dj, dk), c) in sides {
                        if solid(i + di, j + dj, k + dk) {
                            continue;
                        }
                        let q: Vec<u32> = c.iter().map(|&(a, b, d)| vert(i + a, j + b, k + d, &mut positions)).collect();
                        triangles.push([q[0], q[1], q[2]]);
                        triangles.push([q[0], q[2], q[3]]);
                    }
                }
            }
        }
        SolidMesh { positions, triangles }
    }

    pub fn translated(mut self, d: Vec3) -> Self {
        for p in &mut self.positions {
            *p += d;
        }
        self
    }

    /// Appends another closed mesh (a part made of separate shells).
    pub fn merged(mut self, other: &SolidMesh) -> Self {
        let off = self.positions.len() as u32;
        self.positions.extend_from_slice(&other.positions);
        self.triangles.extend(other.triangles.iter().map(|t| t.map(|i| i + off)));
        self
    }

    /// The mesh turned so that `down` (any length) points along -z. Returns the turned mesh
    /// and the rotation (as three rows) for mapping results back.
    pub fn with_down(&self, down: Vec3) -> (SolidMesh, [Vec3; 3]) {
        let d = down.try_normalized().unwrap_or(-Vec3::Z);
        let z = -d;
        let x = z.any_perpendicular();
        let y = z.cross(x);
        let rows = if (z - Vec3::Z).length() < 1e-12 { [Vec3::X, Vec3::Y, Vec3::Z] } else { [x, y, z] };
        let positions = self.positions.iter().map(|p| v3(rows[0].dot(*p), rows[1].dot(*p), rows[2].dot(*p))).collect();
        (SolidMesh { positions, triangles: self.triangles.clone() }, rows)
    }

    pub fn bounds(&self) -> Option<(Vec3, Vec3)> {
        let mut it = self.positions.iter();
        let first = *it.next()?;
        Some(it.fold((first, first), |(lo, hi), p| (lo.min(*p), hi.max(*p))))
    }

    /// Enclosed volume (mm³), by the divergence theorem. Positive for outward triangles.
    pub fn volume(&self) -> f64 {
        self.triangles.iter().map(|t| {
            let [a, b, c] = t.map(|i| self.positions[i as usize]);
            a.dot(b.cross(c)) / 6.0
        }).sum()
    }

    /// Surface area (mm²).
    pub fn area(&self) -> f64 {
        self.triangles.iter().map(|t| {
            let [a, b, c] = t.map(|i| self.positions[i as usize]);
            (b - a).cross(c - a).length() / 2.0
        }).sum()
    }

    /// Where vertical lines cross the surface, on a grid of columns: column `(i, j)` stands at
    /// `(x0 + i * cell, y0 + j * cell)`. Each column gets its sorted, de-duplicated crossing
    /// heights. A column through an edge or vertex can get an odd count; callers decide.
    pub fn column_crossings(&self, x0: f64, y0: f64, cell: f64, nx: usize, ny: usize) -> Vec<Vec<f64>> {
        let (start, z) = self.crossings(x0, y0, cell, nx, ny);
        start.windows(2).map(|w| z[w[0]..w[1]].to_vec()).collect()
    }

    /// [`Self::column_crossings`], all in one list: where each column's start (and the end), and
    /// the heights.
    pub fn crossings(&self, x0: f64, y0: f64, cell: f64, nx: usize, ny: usize) -> (Vec<usize>, Vec<f64>) {
        // (From the first line not before to the last not past.)
        let span = |x0: f64, n: usize, lo: f64, hi: f64| {
            let (a, b) = (((lo - x0) / cell).ceil().max(0.0) as usize, ((hi - x0) / cell).floor());
            if b < 0.0 { 1..=0 } else { a..=(b as usize).min(n - 1) }
        };
        let (start, z) = self.crossed([nx, ny], |i, j| (x0 + i as f64 * cell, y0 + j as f64 * cell), |lo, hi| span(x0, nx, lo, hi), |lo, hi| span(y0, ny, lo, hi));
        (start, z.into_iter().map(|z| z.0).collect())
    }

    /// [`Self::column_crossings`] over the points of a grid that need not be even.
    pub fn crossings_at(&self, xs: &[f64], ys: &[f64]) -> Vec<Vec<f64>> {
        self.crossings_faced(xs, ys).into_iter().map(|c| c.into_iter().map(|z| z.0).collect()).collect()
    }

    /// [`Self::crossings_at`], each with how squarely the surface faces the line there (1 across it, 0 along it) and the triangle.
    pub fn crossings_faced(&self, xs: &[f64], ys: &[f64]) -> Vec<Vec<(f64, f64, u32)>> {
        let span = |of: &[f64], lo: f64, hi: f64| {
            let (a, b) = (of.partition_point(|x| *x < lo), of.partition_point(|x| *x <= hi));
            if b <= a { 1..=0 } else { a..=b - 1 }
        };
        let (start, z) = self.crossed([xs.len(), ys.len()], |i, j| (xs[i], ys[j]), |lo, hi| span(xs, lo, hi), |lo, hi| span(ys, lo, hi));
        start.windows(2).map(|w| z[w[0]..w[1]].to_vec()).collect()
    }

    fn crossed(
        &self,
        [nx, ny]: [usize; 2],
        point: impl Fn(usize, usize) -> (f64, f64),
        across: impl Fn(f64, f64) -> std::ops::RangeInclusive<usize>,
        along: impl Fn(f64, f64) -> std::ops::RangeInclusive<usize>,
    ) -> (Vec<usize>, Vec<(f64, f64, u32)>) {
        let mut start = vec![0; nx * ny + 1];
        if nx == 0 || ny == 0 {
            return (start, Vec::new());
        }
        let mut hits: Vec<(u32, (f64, f64, u32))> = Vec::with_capacity(2 * nx * ny);
        for (which, t) in self.triangles.iter().enumerate() {
            let [a, b, c] = t.map(|i| self.positions[i as usize]);
            let det = (b.x - a.x) * (c.y - a.y) - (c.x - a.x) * (b.y - a.y);
            if det.abs() < 1e-12 {
                continue;
            }
            let faces = det.abs() / (b - a).cross(c - a).length();
            let is = across(a.x.min(b.x).min(c.x), a.x.max(b.x).max(c.x));
            let js = along(a.y.min(b.y).min(c.y), a.y.max(b.y).max(c.y));
            for j in js {
                for i in is.clone() {
                    let (x, y) = point(i, j);
                    let u = ((x - a.x) * (c.y - a.y) - (c.x - a.x) * (y - a.y)) / det;
                    let v = ((b.x - a.x) * (y - a.y) - (x - a.x) * (b.y - a.y)) / det;
                    if u < -1e-9 || v < -1e-9 || u + v > 1.0 + 1e-9 {
                        continue;
                    }
                    hits.push(((j * nx + i) as u32, (a.z + u * (b.z - a.z) + v * (c.z - a.z), faces, which as u32)));
                }
            }
        }
        hits.iter().for_each(|h| start[h.0 as usize + 1] += 1);
        (0..nx * ny).for_each(|k| start[k + 1] += start[k]);
        let (mut next, mut z) = (start.clone(), vec![(0.0, 0.0, 0); hits.len()]);
        for (k, h) in hits {
            z[next[k as usize]] = h;
            next[k as usize] += 1;
        }
        // Each column's in order, once each.
        let (mut to, mut from) = (0, 0);
        for k in 0..nx * ny {
            let end = start[k + 1];
            z[from..end].sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1)).then(a.2.cmp(&b.2)));
            let first = to;
            for i in from..end {
                if to == first || (z[i].0 - z[to - 1].0).abs() >= 1e-7 {
                    z[to] = z[i];
                    to += 1;
                }
            }
            from = end;
            start[k + 1] = to;
        }
        z.truncate(to);
        (start, z)
    }
}

/// Inside intervals `(z_in, z_out)` of a column from its crossings. An odd count (a line
/// through an edge) keeps only the lowest and highest crossing, as solid between.
pub fn solid_intervals(h: &[f64]) -> Vec<(f64, f64)> {
    if h.len() < 2 {
        return Vec::new();
    }
    if h.len() % 2 == 1 {
        return vec![(h[0], h[h.len() - 1])];
    }
    h.chunks(2).map(|p| (p[0], p[1])).collect()
}

/// A point formatted for the digest, in mm, one decimal.
pub fn fmt_point(p: Vec3) -> String {
    format!("({:.1}, {:.1}, {:.1})", p.x, p.y, p.z)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builders_are_closed_with_right_volume() {
        let b = SolidMesh::cuboid(v3(0.0, 0.0, 0.0), v3(10.0, 20.0, 30.0));
        assert!((b.volume() - 6000.0).abs() < 1e-9);
        assert!((b.area() - 2.0 * (200.0 + 300.0 + 600.0)).abs() < 1e-9);
        let c = SolidMesh::cylinder(Vec3::ZERO, 5.0, 10.0, 256);
        assert!((c.volume() - std::f64::consts::PI * 25.0 * 10.0).abs() / c.volume() < 1e-3);
        // A cube with a hole through it.
        let v = SolidMesh::from_voxels(Vec3::ZERO, 1.0, [3, 3, 3], |i, j, _| !(i == 1 && j == 1));
        assert!((v.volume() - 24.0).abs() < 1e-9);
    }

    #[test]
    fn columns_cross_a_box_twice() {
        let b = SolidMesh::cuboid(v3(0.0, 0.0, 1.0), v3(10.0, 10.0, 4.0));
        let h = b.column_crossings(0.25, 0.25, 0.5, 20, 20);
        assert!(h.iter().all(|c| c.len() == 2 && (c[0] - 1.0).abs() < 1e-9 && (c[1] - 4.0).abs() < 1e-9));
    }
}
