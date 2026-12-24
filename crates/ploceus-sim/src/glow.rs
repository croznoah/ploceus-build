//! What the surfaces of different parts radiate at each other: a hot barrel near a sheet of steel
//! warms the sheet, though nothing touches it.
//!
//! ```text
//! let g = Glow::between(&cells, &faces, 6);
//! g.pairs     // [(a, b, share)]: this much of what face `a` radiates lands on `b`, and the other way
//! g.others[a] // what of it lands on other parts at all
//! ```
//!
//! Rays from the middle of each face, as many to each part of the sky as it radiates there
//! (Lambert), are followed through the grid. All faces are as large as each other, so what `a`
//! gives `b` is as much as `b` gives `a` at the same warmth: each pair is the middle of the two counts.

use crate::still::Cells;
use ploceus_geom::math::Math;

/// Rings of rays, each an equal share of what a face radiates, and rays in each (from two faces
/// side by side, together).
const RINGS: usize = 5;
const ROUND: usize = 12;

pub struct Glow {
    /// Two faces of different parts and the share of either's radiation that goes between them.
    pub pairs: Vec<(u32, u32, f64)>,
    /// For each face, the share of its rays that end on another part, and that end on its own.
    pub others: Vec<f64>,
}

impl Glow {
    /// `faces`: each face's air cell and where it looks (0 to 5: −x, x, −y, y, −z, z).
    /// `face_at(solid cell, dir)`: the face of that cell looking that way, if it is one.
    pub fn between(cells: &Cells, faces: &[(usize, usize)], face_at: &(dyn Fn(usize, usize) -> Option<u32> + Sync)) -> Glow {
        let share = 2.0 / (RINGS * ROUND) as f64;
        let [nx, ny, nz] = cells.n;
        let stride = [1, nx, nx * ny];
        let at = |c: usize| [c % nx, (c / nx) % ny, c / (nx * ny)];
        // The rays of a face that looks each way: an equal share lies between equal steps of sin².
        let rays: Vec<Vec<Ray>> = (0..6)
            .map(|dir| {
                (0..RINGS)
                    .flat_map(|k| {
                        let across = ((k as f64 + 0.5) / RINGS as f64).sqrt();
                        let out = (1.0 - across * across).sqrt();
                        (0..ROUND).map(move |j| {
                            let turn = std::f64::consts::TAU * (j as f64 + 0.25 + 0.5 * (k % 2) as f64) / ROUND as f64;
                            Ray::new(dir, [out, across * turn.dcos(), across * turn.dsin()], stride)
                        })
                    })
                    .collect()
            })
            .collect();
        // Whose each cell is (0: air), and the box the parts other than each are in, past which no
        // ray need go.
        let whose: Vec<u16> = (0..nx * ny * nz).map(|c| (cells.whose)(c).map_or(0, |w| w + 1)).collect();
        type Around = ([usize; 3], [usize; 3]);
        let mut boxes: Vec<Option<Around>> = Vec::new();
        for (c, &w) in whose.iter().enumerate().filter(|x| *x.1 > 0) {
            let (at, w) = (at(c), w as usize);
            if boxes.len() <= w {
                boxes.resize(w + 1, None);
            }
            let b = boxes[w].get_or_insert((at, at));
            (0..3).for_each(|k| (b.0[k], b.1[k]) = (b.0[k].min(at[k]), b.1[k].max(at[k])));
        }
        let join = |a: Around, b: Around| -> Around { (std::array::from_fn(|k| a.0[k].min(b.0[k])), std::array::from_fn(|k| a.1[k].max(b.1[k]))) };
        let rest: Vec<Option<Around>> = (0..boxes.len()).map(|w| boxes.iter().enumerate().filter(|(i, _)| *i != w).filter_map(|(_, b)| *b).reduce(join)).collect();
        const CHUNK: usize = 2048;
        let found = crate::pool::map(faces.len().div_ceil(CHUNK), |c| {
            let mut hits: Vec<(u32, u32, u32)> = Vec::new();
            let mut mine: Vec<u32> = Vec::new();
            for (i, &(air, dir)) in faces.iter().enumerate().skip(c * CHUNK).take(CHUNK) {
                // (The solid cell it is a face of.)
                let own = whose[if dir % 2 == 0 { air + stride[dir / 2] } else { air - stride[dir / 2] }];
                let Some((lo, hi)) = rest.get(own as usize).copied().flatten() else { continue };
                // From the middle of the face to the sides of that box.
                let a = at(air);
                let from: [f64; 3] = std::array::from_fn(|k| a[k] as f64 + if k != dir / 2 { 0.5 } else if dir % 2 == 1 { 0.0 } else { 1.0 });
                let sides: [[f64; 2]; 3] = std::array::from_fn(|k| [lo[k] as f64 - from[k], (hi[k] + 1) as f64 - from[k]]);
                mine.clear();
                // (Every other face sends every other ray: two that lie side by side see the same.)
                mine.extend(rays[dir].iter().skip((a[0] + a[1] + a[2]) % 2).step_by(2).filter_map(|r| r.follow(air, &sides, own, &whose)).filter_map(|(cell, side)| face_at(cell, side)));
                mine.sort_unstable();
                for of in mine.chunk_by(|a, b| a == b) {
                    hits.push((i as u32, of[0], of.len() as u32));
                }
            }
            hits
        });
        let mut all: Vec<(u32, u32, u32)> = found.into_iter().flatten().map(|(a, b, n)| (a.min(b), a.max(b), n)).collect();
        all.sort_unstable();
        let pairs: Vec<(u32, u32, f64)> = all.chunk_by(|p, q| (p.0, p.1) == (q.0, q.1)).map(|of| (of[0].0, of[0].1, 0.5 * share * of.iter().map(|h| h.2 as f64).sum::<f64>())).collect();
        let mut others = vec![0.0; faces.len()];
        for &(a, b, s) in &pairs {
            others[a as usize] += s;
            others[b as usize] += s;
        }
        Glow { pairs, others }
    }
}

/// A way out from the middle of a face, through the grid.
struct Ray {
    /// How far along it from one cell to the next, by axis, with the sign of the way it goes.
    every: [f64; 3],
    /// How far until each axis' next cell from where it starts.
    first: [f64; 3],
    /// The next cell along each axis.
    step: [isize; 3],
}

impl Ray {
    /// From a face that looks `dir`: how far it goes out, and across each way.
    fn new(dir: usize, ray: [f64; 3], stride: [usize; 3]) -> Ray {
        let axis = dir / 2;
        let mut way = [0.0; 3];
        way[axis] = if dir % 2 == 1 { ray[0] } else { -ray[0] };
        way[(axis + 1) % 3] = ray[1];
        way[(axis + 2) % 3] = ray[2];
        let every = way.map(|w| if w == 0.0 { f64::INFINITY } else { 1.0 / w });
        Ray {
            every,
            first: std::array::from_fn(|k| every[k].abs() * if k == axis { 1.0 } else { 0.5 }),
            step: std::array::from_fn(|k| if way[k] > 0.0 { stride[k] as isize } else { -(stride[k] as isize) }),
        }
    }
    /// From air cell `at`, whose way back is a cell of `own`: the solid cell it ends on, and which
    /// side of it, when that is another part's. `sides`: how far off the box that holds the others
    /// begins and ends, by axis.
    fn follow(&self, at: usize, sides: &[[f64; 2]; 3], own: u16, whose: &[u16]) -> Option<(usize, usize)> {
        // In and out of that box, along the ray.
        let (mut enters, mut leaves) = (0.0f64, f64::INFINITY);
        for k in 0..3 {
            if self.every[k].is_infinite() {
                if sides[k][0] > 0.0 || sides[k][1] < 0.0 {
                    return None;
                }
                continue;
            }
            let (a, b) = (sides[k][0] * self.every[k], sides[k][1] * self.every[k]);
            (enters, leaves) = (enters.max(a.min(b)), leaves.min(a.max(b)));
        }
        if enters > leaves + 1e-9 {
            return None;
        }
        let (mut at, mut next) = (at as isize, self.first);
        loop {
            let k = if next[0] <= next[1] && next[0] <= next[2] { 0 } else if next[1] <= next[2] { 1 } else { 2 };
            if next[k] > leaves + 1e-9 {
                return None;
            }
            at += self.step[k];
            next[k] += self.every[k].abs();
            match *whose.get(at as usize)? {
                0 => {}
                w if w == own => return None,
                // (It comes to the side that looks back at it.)
                _ => return Some((at as usize, 2 * k + usize::from(self.step[k] < 0))),
            }
        }
    }
}
