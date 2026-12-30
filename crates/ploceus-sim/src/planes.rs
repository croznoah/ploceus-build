//! The planes of a grid of boxes: even ones, or ones that follow what lies in them, so that a
//! 2 mm sheet in a 400 mm box has cells of its own.
//!
//! ```text
//! let g = Planes::fitted(&meshes, lo, hi, 8.0);   // planes at the flat faces, 8 mm apart at most
//! g.width(2, k)       // how thick the layer `k` is along z
//! ```

use crate::solidmesh::SolidMesh;
use ploceus_geom::{Vec3, v3};

#[derive(Clone, Debug, PartialEq)]
pub struct Planes {
    /// By axis, in order, mm: one more than there are cells.
    pub at: [Vec<f64>; 3],
}

fn comp(v: Vec3, axis: usize) -> f64 {
    [v.x, v.y, v.z][axis]
}

/// Two planes of a fitted grid are no nearer than this share of its widest cell.
const NEAREST: f64 = 0.08;

impl Planes {
    /// `n` cells of `cell` mm each way from `lo`.
    pub fn even(lo: Vec3, cell: f64, n: [usize; 3]) -> Planes {
        Planes { at: std::array::from_fn(|a| (0..=n[a]).map(|k| comp(lo, a) + k as f64 * cell).collect()) }
    }

    /// Planes at the flat faces of what lies between `lo` and `hi`, the largest first, and others
    /// between them so that none are further apart than `cell`; one empty cell all round.
    pub fn fitted(faces: &[Vec<(f64, f64)>; 3], lo: Vec3, hi: Vec3, cell: f64) -> Planes {
        Planes {
            at: std::array::from_fn(|a| {
                let (lo, hi) = (comp(lo, a), comp(hi, a));
                let mut hard = vec![lo, hi];
                for &(x, _) in &faces[a] {
                    let k = hard.partition_point(|h| *h < x);
                    let near = |h: Option<&f64>| h.is_some_and(|h| (h - x).abs() < NEAREST * cell);
                    if !near(hard.get(k)) && !(k > 0 && near(hard.get(k - 1))) && x > lo && x < hi {
                        hard.insert(k, x);
                    }
                }
                let mut all = vec![lo - cell];
                for w in hard.windows(2) {
                    let m = ((w[1] - w[0]) / cell - 0.02).ceil().max(1.0) as usize;
                    all.extend((0..m).map(|k| w[0] + (w[1] - w[0]) * k as f64 / m as f64));
                }
                all.extend([hi, hi + cell]);
                all
            }),
        }
    }

    /// A plane at `x` too, unless there is one as good as there.
    pub fn split_at(&mut self, axis: usize, x: f64) {
        let all = &mut self.at[axis];
        let k = all.partition_point(|p| *p < x);
        if k > 0 && k < all.len() && (x - all[k - 1]).min(all[k] - x) >= NEAREST * (all[k] - all[k - 1]) {
            all.insert(k, x);
        }
    }

    pub fn n(&self) -> [usize; 3] {
        std::array::from_fn(|a| self.at[a].len() - 1)
    }
    pub fn count(&self) -> f64 {
        self.n().iter().map(|n| *n as f64).product()
    }
    pub fn width(&self, axis: usize, k: usize) -> f64 {
        self.at[axis][k + 1] - self.at[axis][k]
    }
    pub fn mid(&self, axis: usize, k: usize) -> f64 {
        0.5 * (self.at[axis][k] + self.at[axis][k + 1])
    }
    pub fn mids(&self, axis: usize) -> Vec<f64> {
        (0..self.at[axis].len() - 1).map(|k| self.mid(axis, k)).collect()
    }
    /// The cell along `axis` that `x` lies in.
    pub fn find(&self, axis: usize, x: f64) -> Option<usize> {
        let k = self.at[axis].partition_point(|p| *p <= x);
        (k > 0 && k < self.at[axis].len()).then(|| k - 1)
    }
    /// Where a cell is along each axis.
    pub fn split(&self, c: usize) -> [usize; 3] {
        let [nx, ny, _] = self.n();
        [c % nx, (c / nx) % ny, c / (nx * ny)]
    }
    pub fn centre(&self, c: usize) -> Vec3 {
        let [i, j, k] = self.split(c);
        v3(self.mid(0, i), self.mid(1, j), self.mid(2, k))
    }
    pub fn size(&self, c: usize) -> [f64; 3] {
        let at = self.split(c);
        std::array::from_fn(|a| self.width(a, at[a]))
    }
    /// How large a cell's side square to `axis` is, mm².
    pub fn side(&self, c: usize, axis: usize) -> f64 {
        let s = self.size(c);
        s[(axis + 1) % 3] * s[(axis + 2) % 3]
    }

    /// From a point, along `way` (any length; 0 along no more than two axes): each cell that is
    /// come to, by the axis of the plane that is crossed, and how far that is in lengths of `way`,
    /// until `see` says to stop (`false`) or the grid ends. Planes come to at once count as one.
    pub fn walk(&self, at: [usize; 3], from: [f64; 3], way: [f64; 3], mut see: impl FnMut([usize; 3], usize, f64) -> bool) {
        let mut at = at;
        let next = |a: usize, k: usize| -> f64 {
            if way[a] == 0.0 {
                f64::INFINITY
            } else {
                (self.at[a][if way[a] > 0.0 { k + 1 } else { k }] - from[a]) / way[a]
            }
        };
        let mut far: [f64; 3] = std::array::from_fn(|a| next(a, at[a]));
        loop {
            let k = if far[0] <= far[1] && far[0] <= far[2] { 0 } else if far[1] <= far[2] { 1 } else { 2 };
            let t = far[k];
            if t.is_infinite() {
                return;
            }
            for a in 0..3 {
                if a == k || far[a] - t <= 1e-9 * t.abs().max(1.0) {
                    match (way[a] > 0.0, at[a]) {
                        (false, 0) => return,
                        (true, i) if i + 2 >= self.at[a].len() => return,
                        (up, i) => at[a] = if up { i + 1 } else { i - 1 },
                    }
                    far[a] = next(a, at[a]);
                }
            }
            if !see(at, k, t) {
                return;
            }
        }
    }
}

/// By axis, where the parts have flat faces square to it and how large they are, the largest
/// first. (What is small beside its own part is a boss or a rim, and no layer.)
pub fn flat_faces<'a>(meshes: impl Iterator<Item = &'a SolidMesh>) -> [Vec<(f64, f64)>; 3] {
    let mut all: [Vec<(f64, f64)>; 3] = Default::default();
    for m in meshes {
        let Some((lo, hi)) = m.bounds() else { continue };
        let e = hi - lo;
        for (a, all) in all.iter_mut().enumerate() {
            let whole = [e.y * e.z, e.z * e.x, e.x * e.y][a];
            let mut flat: Vec<(f64, f64)> = Vec::new();
            for t in &m.triangles {
                let [p, q, r] = t.map(|i| m.positions[i as usize]);
                let (x, y, z) = (comp(p, a), comp(q, a), comp(r, a));
                if (x - y).abs() < 1e-4 && (x - z).abs() < 1e-4 {
                    flat.push((x, 0.5 * (q - p).cross(r - p).length()));
                }
            }
            flat.sort_by(|p, q| p.0.total_cmp(&q.0));
            for of in flat.chunk_by(|p, q| q.0 - p.0 < 1e-3) {
                let area: f64 = of.iter().map(|f| f.1).sum();
                if area > 0.1 * whole {
                    all.push((of[0].0, area));
                }
            }
        }
    }
    for a in &mut all {
        a.sort_by(|p, q| q.1.total_cmp(&p.1).then(p.0.total_cmp(&q.0)));
    }
    all
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_sheet_has_a_layer_of_its_own() {
        let faces = [vec![], vec![], vec![(2.0, 900.0), (3.5, 900.0), (3.6, 10.0)]];
        let g = Planes::fitted(&faces, v3(0.0, 0.0, 0.0), v3(100.0, 80.0, 50.0), 10.0);
        assert_eq!(g.at[2][..5], [-10.0, 0.0, 2.0, 3.5, 3.5 + 46.5 / 5.0]);
        assert_eq!(g.n(), [12, 10, 9]);
        assert_eq!((g.find(2, 2.7), g.find(2, -11.0), g.find(2, 61.0)), (Some(2), None, None));
        assert!((g.width(2, 2) - 1.5).abs() < 1e-12 && (g.mid(2, 2) - 2.75).abs() < 1e-12);
    }

    #[test]
    fn a_plane_goes_where_it_is_asked_for() {
        let mut g = Planes::even(v3(0.0, 0.0, 0.0), 10.0, [3, 1, 1]);
        [14.0, 20.3, -5.0, 44.0].map(|x| g.split_at(0, x));
        assert_eq!(g.at[0], [0.0, 10.0, 14.0, 20.0, 30.0]);
    }

    #[test]
    fn a_walk_goes_by_every_cell() {
        let g = Planes { at: [vec![0.0, 10.0, 12.0, 20.0], vec![0.0, 10.0, 20.0], vec![0.0, 1.0, 20.0]] };
        let mut seen = Vec::new();
        g.walk([0, 0, 0], [5.0, 0.0, 0.5], [1.0, 0.5, 0.0], |at, axis, t| {
            seen.push((at, axis, t));
            true
        });
        assert_eq!(seen, [([1, 0, 0], 0, 5.0), ([2, 0, 0], 0, 7.0)]);
    }
}
