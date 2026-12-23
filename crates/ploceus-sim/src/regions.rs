//! The connected regions of the open cells of a voxel grid, found by runs of cells along x
//! instead of cell by cell.

/// Runs of open cells, each with the region it is in.
pub struct Regions {
    /// First cell and the one past the last, in the grid's order (x fastest, then y, then z).
    pub runs: Vec<(u32, u32)>,
    /// The region of each run: [`Regions::ROOM`], or counted from 0 in the order of their first
    /// cells.
    pub of: Vec<u32>,
    pub count: usize,
}

impl Regions {
    /// What reaches the grid's edge.
    pub const ROOM: u32 = u32::MAX - 1;
    /// Not an open cell.
    pub const NONE: u32 = u32::MAX;

    pub fn new(n: [usize; 3], open: impl Fn(usize) -> bool) -> Regions {
        let [nx, ny, nz] = n;
        let mut runs: Vec<(u32, u32)> = Vec::new();
        // Where each row's runs start.
        let mut rows = Vec::with_capacity(ny * nz + 1);
        for row in 0..ny * nz {
            rows.push(runs.len());
            let (mut c, end) = (row * nx, (row + 1) * nx);
            while c < end {
                if !open(c) {
                    c += 1;
                    continue;
                }
                let from = c;
                while c < end && open(c) {
                    c += 1;
                }
                runs.push((from as u32, c as u32));
            }
        }
        rows.push(runs.len());
        // Joined with the runs they meet in the row before and the layer before; the first run of
        // a region stands for it.
        let mut up: Vec<u32> = (0..runs.len() as u32).collect();
        fn root(up: &mut [u32], mut i: u32) -> u32 {
            while up[i as usize] != i {
                up[i as usize] = up[up[i as usize] as usize];
                i = up[i as usize];
            }
            i
        }
        for row in 0..ny * nz {
            let (j, k) = (row % ny, row / ny);
            for (there, back) in [(j > 0, 1), (k > 0, ny)] {
                if !there {
                    continue;
                }
                let (mut a, mut b) = (rows[row], rows[row - back]);
                let shift = (back * nx) as u32;
                while a < rows[row + 1] && b < rows[row - back + 1] {
                    let (x, y) = (runs[a], (runs[b].0 + shift, runs[b].1 + shift));
                    if x.0 < y.1 && y.0 < x.1 {
                        let (p, q) = (root(&mut up, a as u32), root(&mut up, b as u32));
                        up[p.max(q) as usize] = p.min(q);
                    }
                    if x.1 < y.1 { a += 1 } else { b += 1 }
                }
            }
        }
        let mut of = vec![Self::NONE; runs.len()];
        for row in 0..ny * nz {
            let (j, k) = (row % ny, row / ny);
            let edge = j == 0 || k == 0 || j + 1 == ny || k + 1 == nz;
            for r in rows[row]..rows[row + 1] {
                if edge || runs[r].0 as usize == row * nx || runs[r].1 as usize == (row + 1) * nx {
                    of[root(&mut up, r as u32) as usize] = Self::ROOM;
                }
            }
        }
        let mut count = 0;
        for r in 0..runs.len() {
            let s = root(&mut up, r as u32) as usize;
            if s == r && of[r] == Self::NONE {
                of[r] = count;
                count += 1;
            }
            of[r] = of[s];
        }
        Regions { runs, of, count: count as usize }
    }

    /// The region of every cell ([`Regions::NONE`] where it is not open).
    pub fn cells(&self, len: usize) -> Vec<u32> {
        let mut out = vec![Self::NONE; len];
        for (r, &of) in self.runs.iter().zip(&self.of) {
            out[r.0 as usize..r.1 as usize].fill(of);
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn runs_give_what_flooding_cell_by_cell_gives() {
        let mut seed = 0x2545f4914f6cdd1du64;
        let mut rnd = || {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            seed >> 32
        };
        for (n, open_of_ten) in [([1, 1, 1], 5), ([9, 1, 4], 6), ([7, 8, 9], 3), ([12, 10, 11], 4), ([12, 10, 11], 6), ([20, 9, 14], 5), ([3, 15, 6], 9)] {
            let [nx, ny, nz] = n;
            let open: Vec<bool> = (0..nx * ny * nz).map(|_| rnd() % 10 < open_of_ten).collect();
            let next = |c: usize| {
                let (i, j, k) = (c % nx, (c / nx) % ny, c / (nx * ny));
                [(i > 0).then(|| c - 1), (i + 1 < nx).then(|| c + 1), (j > 0).then(|| c - nx), (j + 1 < ny).then(|| c + nx), (k > 0).then(|| c - nx * ny), (k + 1 < nz).then(|| c + nx * ny)]
            };
            let mut of = vec![Regions::NONE; open.len()];
            let flood = |from: usize, id: u32, of: &mut Vec<u32>| {
                let mut stack = vec![from];
                of[from] = id;
                while let Some(c) = stack.pop() {
                    for d in next(c).into_iter().flatten() {
                        if open[d] && of[d] == Regions::NONE {
                            of[d] = id;
                            stack.push(d);
                        }
                    }
                }
            };
            for c in 0..open.len() {
                if open[c] && of[c] == Regions::NONE && next(c).iter().any(|d| d.is_none()) {
                    flood(c, Regions::ROOM, &mut of);
                }
            }
            let mut count = 0;
            for c in 0..open.len() {
                if open[c] && of[c] == Regions::NONE {
                    flood(c, count, &mut of);
                    count += 1;
                }
            }
            let found = Regions::new(n, |c| open[c]);
            assert_eq!((found.cells(open.len()), found.count), (of, count as usize), "{n:?}");
        }
    }
}
