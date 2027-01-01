//! What is near a place, of many spots that each reach some way: by boxes within boxes, so that it does not take
//! longer by as many spots as there are. Each answer is the one that looking at every spot gives.

use crate::tetmesh::{dist, P3};

/// Spots, each with how far it reaches.
pub(crate) struct Near {
    spots: Vec<(P3, f64)>,
    boxes: Vec<Boxes>,
}

struct Boxes {
    lo: P3,
    hi: P3,
    /// The furthest that one in it reaches.
    most: f64,
    of: (u32, u32),
    /// The first of the two it is split into (the other follows it); 0 where it is not.
    within: u32,
}

impl Boxes {
    fn round(of: &[(P3, f64)], from: usize, to: usize) -> Boxes {
        let mut b = Boxes { lo: [f64::INFINITY; 3], hi: [f64::NEG_INFINITY; 3], most: f64::NEG_INFINITY, of: (from as u32, to as u32), within: 0 };
        for (p, r) in &of[from..to] {
            (0..3).for_each(|k| (b.lo[k], b.hi[k]) = (b.lo[k].min(p[k]), b.hi[k].max(p[k])));
            b.most = b.most.max(*r);
        }
        b
    }
    /// How far off all in it are at least. (A hair less, for what is rounded.)
    fn off(&self, p: P3) -> f64 {
        let d: P3 = std::array::from_fn(|k| (self.lo[k] - p[k]).max(p[k] - self.hi[k]).max(0.0));
        dist(d, [0.0; 3]) * (1.0 - 1e-12)
    }
}

impl Near {
    pub(crate) fn new(mut spots: Vec<(P3, f64)>) -> Near {
        let mut boxes = vec![Boxes::round(&spots, 0, spots.len())];
        let mut next = 0;
        while next < boxes.len() {
            let (from, to) = (boxes[next].of.0 as usize, boxes[next].of.1 as usize);
            if to - from > 8 {
                let size: P3 = std::array::from_fn(|k| boxes[next].hi[k] - boxes[next].lo[k]);
                let k = (1..3).fold(0, |k, x| if size[x] > size[k] { x } else { k });
                let half = from + (to - from) / 2;
                spots[from..to].select_nth_unstable_by(half - from, |a, b| a.0[k].total_cmp(&b.0[k]));
                boxes[next].within = boxes.len() as u32;
                let two = [Boxes::round(&spots, from, half), Boxes::round(&spots, half, to)];
                boxes.extend(two);
            }
            next += 1;
        }
        Near { spots, boxes }
    }

    /// Whether `p` is within reach of any.
    pub(crate) fn covers(&self, p: P3) -> bool {
        let mut open = vec![0u32];
        while let Some(i) = open.pop() {
            let b = &self.boxes[i as usize];
            if b.off(p) > b.most {
                continue;
            }
            if b.within > 0 {
                open.extend([b.within, b.within + 1]);
            } else if self.of(b).iter().any(|s| dist(s.0, p) <= s.1) {
                return true;
            }
        }
        false
    }

    /// The furthest that one of those reaches that `p` is within `times` the reach of; 0 of none.
    pub(crate) fn furthest(&self, p: P3, times: f64) -> f64 {
        let (mut most, mut open) = (0.0f64, vec![0u32]);
        while let Some(i) = open.pop() {
            let b = &self.boxes[i as usize];
            if b.most <= most || b.off(p) > times * b.most {
                continue;
            }
            if b.within > 0 {
                // (The one that reaches further last, to be looked at first.)
                let two = [b.within, b.within + 1];
                let [x, y] = two.map(|i| self.boxes[i as usize].most);
                open.extend(if x > y { [two[1], two[0]] } else { two });
            } else {
                most = self.of(b).iter().filter(|s| dist(s.0, p) <= times * s.1).fold(most, |m, s| m.max(s.1));
            }
        }
        most
    }

    /// How far off the nearest is; infinitely far of none.
    pub(crate) fn nearest(&self, p: P3) -> f64 {
        let (mut least, mut open) = (f64::INFINITY, vec![(0u32, 0.0)]);
        while let Some((i, off)) = open.pop() {
            if off > least {
                continue;
            }
            let b = &self.boxes[i as usize];
            if b.within > 0 {
                let two = [b.within, b.within + 1].map(|i| (i, self.boxes[i as usize].off(p)));
                open.extend(if two[0].1 < two[1].1 { [two[1], two[0]] } else { two });
            } else {
                least = self.of(b).iter().fold(least, |m, s| m.min(dist(s.0, p)));
            }
        }
        least
    }

    fn of(&self, b: &Boxes) -> &[(P3, f64)] {
        &self.spots[b.of.0 as usize..b.of.1 as usize]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every answer is the one that each spot by itself gives: of none, of one, of many in a heap and many at the same place.
    #[test]
    fn what_is_near_is_what_every_spot_says() {
        let mut seed = 11u64;
        let mut any = || { seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407); (seed >> 33) as f64 / (1u64 << 31) as f64 };
        for many in [0usize, 1, 9, 300, 4000] {
            // (Some on a grid: as far from a box as from what is in it, and many at one place.)
            let spots: Vec<(P3, f64)> = (0..many).map(|i| (if i % 3 == 0 { [(i % 7) as f64, (i % 5) as f64, 2.0] } else { [10.0 * any(), 10.0 * any(), 3.0 * any()] }, if i % 4 == 0 { 1.0 } else { 0.7 * any() })).collect();
            let near = Near::new(spots.clone());
            for i in 0..3000 {
                let p = if i % 2 == 0 { [(i % 9) as f64, (i % 11) as f64, 2.0] } else { [14.0 * any() - 2.0, 14.0 * any() - 2.0, 7.0 * any() - 2.0] };
                assert_eq!(near.covers(p), spots.iter().any(|s| dist(s.0, p) <= s.1), "{many} {p:?}");
                assert_eq!(near.nearest(p), spots.iter().map(|s| dist(s.0, p)).fold(f64::INFINITY, f64::min), "{many} {p:?}");
                assert_eq!(near.furthest(p, 2.0), spots.iter().filter(|s| dist(s.0, p) <= 2.0 * s.1).map(|s| s.1).fold(0.0, f64::max), "{many} {p:?}");
            }
        }
    }
}
