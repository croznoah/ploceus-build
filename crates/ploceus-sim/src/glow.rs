//! What the surfaces of different parts radiate at each other: a hot barrel near a sheet of steel
//! warms the sheet, though nothing touches it.
//!
//! ```text
//! let g = Glow::between(&cells, &faces, 6);
//! g.pairs     // [(a, b, mm²)]: as much of face `a` as sees nothing but `b`, and the other way
//! g.others[a] // what of it lands on other parts at all
//! ```
//!
//! Rays from the middle of each face, as many to each part of the sky as it radiates there
//! (Lambert), are followed through the grid. What `a` gives `b` is as much as `b` gives `a` at the
//! same warmth: each pair is the middle of the two counts, by how large the faces are.

use crate::planes::Planes;
use crate::still::Cells;
use ploceus_geom::math::Math;

/// Rings of rays, each an equal share of what a face radiates, and rays in each (from two faces
/// side by side, together).
const RINGS: usize = 5;
const ROUND: usize = 12;

pub(crate) struct Glow {
    /// Two faces of different parts, and how much of either (mm²) as good as faces only the other.
    pub pairs: Vec<(u32, u32, f64)>,
    /// For each face, the share of its rays that end on another part, and that end on its own.
    pub others: Vec<f64>,
}

impl Glow {
    /// `faces`: each face's air cell and where it looks (0 to 5: −x, x, −y, y, −z, z).
    /// `face_at(solid cell, dir)`: the face of that cell looking that way, if it is one.
    pub fn between(cells: &Cells, faces: &[(usize, usize)], face_at: &(dyn Fn(usize, usize) -> Option<u32> + Sync)) -> Glow {
        let share = 2.0 / (RINGS * ROUND) as f64;
        let grid = cells.planes;
        let [nx, ny, nz] = grid.n();
        let stride = [1, nx, nx * ny];
        let at = |c: usize| [c % nx, (c / nx) % ny, c / (nx * ny)];
        // The rays of a face that looks each way: an equal share lies between equal steps of sin².
        let rays: Vec<Vec<[f64; 3]>> = (0..6)
            .map(|dir| {
                (0..RINGS)
                    .flat_map(|k| {
                        let across = ((k as f64 + 0.5) / RINGS as f64).sqrt();
                        let out = (1.0 - across * across).sqrt();
                        (0..ROUND).map(move |j| {
                            let turn = std::f64::consts::TAU * (j as f64 + 0.25 + 0.5 * (k % 2) as f64) / ROUND as f64;
                            towards(dir, [out, across * turn.dcos(), across * turn.dsin()])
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
            let mut hits: Vec<(u32, u32, f64)> = Vec::new();
            let mut mine: Vec<u32> = Vec::new();
            for (i, &(air, dir)) in faces.iter().enumerate().skip(c * CHUNK).take(CHUNK) {
                // (The solid cell it is a face of.)
                let own = whose[if dir % 2 == 0 { air + stride[dir / 2] } else { air - stride[dir / 2] }];
                let Some((lo, hi)) = rest.get(own as usize).copied().flatten() else { continue };
                // From the middle of the face to the sides of that box.
                let a = at(air);
                let from: [f64; 3] = std::array::from_fn(|k| if k != dir / 2 { grid.mid(k, a[k]) } else { grid.at[k][a[k] + usize::from(dir % 2 == 0)] });
                let sides: [[f64; 2]; 3] = std::array::from_fn(|k| [grid.at[k][lo[k]] - from[k], grid.at[k][hi[k] + 1] - from[k]]);
                mine.clear();
                // (Every other face sends every other ray: two that lie side by side see the same.)
                mine.extend(rays[dir].iter().skip((a[0] + a[1] + a[2]) % 2).step_by(2).filter_map(|r| follow(grid, *r, a, from, &sides, own, &whose)).filter_map(|(cell, side)| face_at(cell, side)));
                mine.sort_unstable();
                for of in mine.chunk_by(|a, b| a == b) {
                    hits.push((i as u32, of[0], of.len() as f64 * grid.side(air, dir / 2)));
                }
            }
            hits
        });
        let mut all: Vec<(u32, u32, f64)> = found.into_iter().flatten().map(|(a, b, n)| (a.min(b), a.max(b), n)).collect();
        all.sort_unstable_by(|p, q| (p.0, p.1).cmp(&(q.0, q.1)).then(p.2.total_cmp(&q.2)));
        let pairs: Vec<(u32, u32, f64)> = all.chunk_by(|p, q| (p.0, p.1) == (q.0, q.1)).map(|of| (of[0].0, of[0].1, 0.5 * share * of.iter().map(|h| h.2).sum::<f64>())).collect();
        let mut others = vec![0.0; faces.len()];
        for &(a, b, s) in &pairs {
            for i in [a as usize, b as usize] {
                others[i] += s / grid.side(faces[i].0, faces[i].1 / 2);
            }
        }
        Glow { pairs, others }
    }
}

/// A ray of a face that looks `dir`: how far it goes out, and across each way.
fn towards(dir: usize, ray: [f64; 3]) -> [f64; 3] {
    let axis = dir / 2;
    let mut way = [0.0; 3];
    way[axis] = if dir % 2 == 1 { ray[0] } else { -ray[0] };
    way[(axis + 1) % 3] = ray[1];
    way[(axis + 2) % 3] = ray[2];
    way
}

/// From air cell `at`, whose way back is a cell of `own`: the solid cell a ray ends on, and which
/// side of it, when that is another part's. `sides`: how far off the box that holds the others
/// begins and ends, by axis.
fn follow(grid: &Planes, way: [f64; 3], at: [usize; 3], from: [f64; 3], sides: &[[f64; 2]; 3], own: u16, whose: &[u16]) -> Option<(usize, usize)> {
    // In and out of that box, along the ray.
    let (mut enters, mut leaves) = (0.0f64, f64::INFINITY);
    for k in 0..3 {
        if way[k] == 0.0 {
            if sides[k][0] > 0.0 || sides[k][1] < 0.0 {
                return None;
            }
            continue;
        }
        let (a, b) = (sides[k][0] / way[k], sides[k][1] / way[k]);
        (enters, leaves) = (enters.max(a.min(b)), leaves.min(a.max(b)));
    }
    if enters > leaves + 1e-9 {
        return None;
    }
    let [nx, ny, _] = grid.n();
    let mut end = None;
    grid.walk(at, from, way, |p, k, t| {
        if t > leaves + 1e-9 {
            return false;
        }
        let c = (p[2] * ny + p[1]) * nx + p[0];
        match whose[c] {
            0 => true,
            w => {
                // (It comes to the side that looks back at it.)
                end = (w != own).then_some((c, 2 * k + usize::from(way[k] < 0.0)));
                false
            }
        }
    });
    end
}
