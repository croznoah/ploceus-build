//! Parts laid out on the printer's bed: each in its print pose, on as few plates as they fit on,
//! with room between them.
//!
//! A part is its outline seen from above (the convex hull of its points), and lies square to the
//! bed unless only a slant gets it on: a rod longer than the bed goes corner to corner, and what is
//! left over goes beside it at a slant before it takes a plate of its own. Places are looked for
//! on a grid over the bed, in a few orders, and the best of them is taken. A part larger than the
//! bed every way gets a plate of its own (the build has already warned, W0620).

/// Space between parts, mm, and from the bed's edge unless a part needs that too.
pub const GAP: f64 = 5.0;

use ploceus_geom::math::Math;

type P = [f64; 2];

#[derive(Clone, Debug, PartialEq)]
pub struct Spot {
    /// Index into the outlines given.
    pub item: usize,
    pub plate: usize,
    /// How far it is turned about z on the plate, degrees anticlockwise.
    pub turn: f64,
    /// The lower-left corner of its box on the bed, once turned, mm.
    pub x: f64,
    pub y: f64,
    /// Whether it fits on the bed at all.
    pub fits: bool,
}

/// The convex outline of `points`, anticlockwise.
pub fn outline(points: impl IntoIterator<Item = P>) -> Vec<P> {
    let mut v: Vec<P> = points.into_iter().filter(|p| p[0].is_finite() && p[1].is_finite()).collect();
    v.sort_by(|a, b| a[0].total_cmp(&b[0]).then(a[1].total_cmp(&b[1])));
    v.dedup();
    if v.len() < 3 {
        return v;
    }
    let half = |v: &mut dyn Iterator<Item = &P>| {
        let mut h: Vec<P> = Vec::new();
        for p in v {
            while let [.., a, b] = h[..]
                && (b[0] - a[0]) * (p[1] - a[1]) - (b[1] - a[1]) * (p[0] - a[0]) <= 1e-12
            {
                h.pop();
            }
            h.push(*p);
        }
        h.pop();
        h
    };
    let mut h = half(&mut v.iter());
    h.extend(half(&mut v.iter().rev()));
    h
}

fn turned(o: &[P], deg: f64) -> Vec<P> {
    let r = super::pose::Rot::IDENTITY.spun(deg).0;
    let mut v: Vec<P> = o.iter().map(|p| [r[0][0] * p[0] + r[0][1] * p[1], r[1][0] * p[0] + r[1][1] * p[1]]).collect();
    let (lo, _) = bounds(&v);
    for p in &mut v {
        *p = [p[0] - lo[0], p[1] - lo[1]];
    }
    v
}

fn bounds(v: &[P]) -> (P, P) {
    if v.is_empty() {
        return ([0.0; 2], [0.0; 2]);
    }
    v.iter().fold(([f64::MAX; 2], [f64::MIN; 2]), |(a, b), p| ([a[0].min(p[0]), a[1].min(p[1])], [b[0].max(p[0]), b[1].max(p[1])]))
}

fn size(v: &[P]) -> P {
    let (a, b) = bounds(v);
    [b[0] - a[0], b[1] - a[1]]
}

fn within(s: P, room: P) -> bool {
    s[0] <= room[0] + 1e-6 && s[1] <= room[1] + 1e-6
}

/// The least turn that lies `o` square to the bed, when it takes clearly less room so.
fn square(o: &[P]) -> f64 {
    let area = |s: P| s[0] * s[1];
    let as_is = area(size(o));
    let mut best = (0.98 * as_is, 0.0);
    for (i, a) in o.iter().enumerate() {
        let b = o[(i + 1) % o.len()];
        let deg = (b[1] - a[1]).datan2(b[0] - a[0]).to_degrees();
        // (Within an eighth of a turn, either way.)
        let deg = -(deg - 90.0 * (deg / 90.0).round());
        let s = area(size(&turned(o, deg)));
        if s < best.0 - 1e-6 * as_is || (s < best.0 + 1e-6 * as_is && deg.abs() < f64::abs(best.1) - 1e-6) {
            best = (s, deg);
        }
    }
    best.1
}

/// A part as the packing sees it: the ways it can lie, square ones first.
struct Shape {
    square: Vec<(f64, Vec<P>)>,
    slant: Vec<(f64, Vec<P>)>,
    size: P,
    fits: bool,
}

fn shape(o: &[P], bed: P) -> Shape {
    let base = square(o);
    let at = |d: f64| (d, turned(o, d));
    let room = [bed[0] - 2.0 * GAP, bed[1] - 2.0 * GAP];
    let quarters = [at(base), at(base + 90.0)];
    let own = size(&quarters[0].1);
    // Square before at a slant, and within the edge before right up to it.
    for room in [room, bed] {
        let mut square: Vec<_> = quarters.iter().filter(|q| within(size(&q.1), room)).cloned().collect();
        if !square.is_empty() {
            // The longer side across first.
            square.sort_by(|a, b| size(&b.1)[0].total_cmp(&size(&a.1)[0]));
            // (Turning a small part gains nothing.)
            let slant = if own[0].max(own[1]) > bed[0].min(bed[1]) / 3.0 {
                [45.0, 135.0, 30.0, 60.0, 120.0, 150.0, 15.0, 75.0, 105.0, 165.0].map(|d| at(base + d)).into_iter().filter(|q| within(size(&q.1), room)).collect()
            } else {
                vec![]
            };
            return Shape { square, slant, size: own, fits: true };
        }
    }
    for room in [room, bed] {
        let mut slant: Vec<(f64, (f64, Vec<P>))> = (1..180).map(|d| at(base + d as f64)).filter(|q| within(size(&q.1), room)).map(|q| (fill(size(&q.1), room), q)).collect();
        if !slant.is_empty() {
            slant.sort_by(|a, b| a.0.total_cmp(&b.0));
            // The best, and a few more well apart from those before.
            let mut some: Vec<(f64, Vec<P>)> = vec![];
            for (_, q) in slant {
                if some.len() < 8 && some.iter().all(|s| (s.0 - q.0).abs() >= 7.0) {
                    some.push(q);
                }
            }
            return Shape { square: vec![], slant: some, size: own, fits: true };
        }
    }
    let [a, b] = quarters;
    Shape { square: vec![if size(&a.1)[0] >= size(&a.1)[1] { a } else { b }], slant: vec![], size: own, fits: false }
}

/// How much of the room a box of `s` takes, by its worse side.
fn fill(s: P, room: P) -> f64 {
    (s[0] / room[0]).max(s[1] / room[1])
}

/// What is taken of a plate, a bit for each cell of a grid over the room inside its edge.
struct Grid {
    step: f64,
    cols: usize,
    rows: Vec<Vec<u64>>,
}

/// The cells a convex outline covers: the first row, and from which column to which in each.
fn cells(v: &[P], step: f64) -> (i64, Vec<(i64, i64)>) {
    let (lo, hi) = bounds(v);
    let first = (lo[1] / step + 1e-6).floor() as i64;
    let last = ((hi[1] / step - 1e-6).ceil() as i64).max(first + 1);
    let rows = (first..last)
        .map(|r| {
            let (a, b) = (r as f64 * step, (r + 1) as f64 * step);
            let (mut l, mut h) = (f64::MAX, f64::MIN);
            let mut see = |x: f64| (l, h) = (l.min(x), h.max(x));
            for (i, p) in v.iter().enumerate() {
                let q = v[(i + 1) % v.len()];
                if p[1] >= a - 1e-9 && p[1] <= b + 1e-9 {
                    see(p[0]);
                }
                for y in [a, b] {
                    if (p[1] - y) * (q[1] - y) < 0.0 {
                        see(p[0] + (q[0] - p[0]) * (y - p[1]) / (q[1] - p[1]));
                    }
                }
            }
            if l > h {
                return (0, 0);
            }
            let from = (l / step + 1e-6).floor() as i64;
            (from, ((h / step - 1e-6).ceil() as i64).max(from + 1))
        })
        .collect();
    (first, rows)
}

impl Grid {
    fn new(room: P) -> Grid {
        let step = (room[0].max(room[1]) / 512.0).ceil().max(1.0);
        let n = |x: f64| (x / step + 1e-6).floor().max(0.0) as usize;
        let cols = n(room[0]);
        Grid { step, cols, rows: vec![vec![0; cols.div_ceil(64)]; n(room[1])] }
    }

    /// Take the room of `v` (where it lies) and the gap around it.
    fn take(&mut self, v: &[P]) {
        let around = GAP / (std::f64::consts::PI / 16.0).dcos();
        let wide = outline(v.iter().flat_map(|p| {
            (0..16).map(move |k| {
                let (s, c) = (k as f64 * std::f64::consts::PI / 8.0 + std::f64::consts::PI / 16.0).dsin_cos();
                [p[0] + around * c, p[1] + around * s]
            })
        }));
        let (first, runs) = cells(&wide, self.step);
        for (k, (a, b)) in runs.into_iter().enumerate() {
            let r = first + k as i64;
            if r < 0 || r >= self.rows.len() as i64 {
                continue;
            }
            for x in a.max(0)..b.min(self.cols as i64) {
                self.rows[r as usize][x as usize / 64] |= 1 << (x % 64);
            }
        }
    }

    /// The free places for `v` (from the origin), the first in each row, as the corner of its box.
    fn free<'a>(&'a self, v: &[P]) -> impl Iterator<Item = P> + 'a {
        let (_, runs) = cells(v, self.step);
        let wide = runs.iter().map(|r| r.1).max().unwrap_or(0).max(0) as usize;
        let words = self.cols.div_ceil(64);
        // Rows of the outline that cover the same columns are looked at together.
        let mut alike: Vec<(usize, usize, usize, usize)> = vec![];
        for (k, (a, b)) in runs.iter().enumerate() {
            let (a, b) = (*a as usize, *b as usize);
            match alike.last_mut() {
                Some(l) if (l.2, l.3) == (a, b) => l.1 = k + 1,
                _ => alike.push((k, k + 1, a, b)),
            }
        }
        let ys = if wide > self.cols { 0 } else { (self.rows.len() + 1).saturating_sub(runs.len()) };
        (0..ys).filter_map(move |y| {
            let mut bad = vec![0u64; words];
            let mut some = vec![0u64; words];
            for &(from, to, a, b) in &alike {
                some.fill(0);
                for r in &self.rows[y + from..y + to] {
                    some.iter_mut().zip(r).for_each(|(s, r)| *s |= r);
                }
                if b == a || some.iter().all(|w| *w == 0) {
                    continue;
                }
                // Any cell of the run taken: smeared back over the run's length, then moved to
                // where the box starts.
                let len = b - a;
                let mut w = 1;
                while w < len {
                    let by = w.min(len - w);
                    down(&mut some, by);
                    w += by;
                }
                for (k, b) in bad.iter_mut().enumerate() {
                    *b |= shifted(&some, k, a);
                }
            }
            let x = bad.iter().enumerate().find_map(|(k, w)| (*w != u64::MAX).then(|| k * 64 + (!*w).trailing_zeros() as usize))?;
            (x + wide <= self.cols).then_some([x as f64 * self.step, y as f64 * self.step])
        })
    }
}

/// Word `k` of `v` moved down by `by` bits.
fn shifted(v: &[u64], k: usize, by: usize) -> u64 {
    let (w, b) = (by / 64, by % 64);
    let at = |i: usize| v.get(i).copied().unwrap_or(0);
    if b == 0 { at(k + w) } else { at(k + w) >> b | at(k + w + 1) << (64 - b) }
}

/// `v` with itself moved down by `by` bits put over it.
fn down(v: &mut [u64], by: usize) {
    for k in 0..v.len() {
        // (Only words from `k` on are read, and those are still as they were.)
        v[k] |= shifted(v, k, by);
    }
}

struct Plate {
    grid: Grid,
    /// The corner of what lies on it furthest from the origin.
    used: P,
    /// Nothing else goes with a part that hangs over.
    full: bool,
}

/// Which place on a plate is best.
#[derive(Clone, Copy)]
enum Aim {
    /// The one that keeps all on it closest together.
    Close,
    /// The lowest.
    Low,
}

/// One packing, the parts taken in `order`.
fn run(shapes: &[Shape], order: &[usize], bed: P, aim: Aim) -> Vec<Spot> {
    let room = [bed[0] - 2.0 * GAP, bed[1] - 2.0 * GAP];
    let mut plates: Vec<Plate> = vec![];
    let mut out: Vec<Option<Spot>> = vec![None; shapes.len()];
    // Up to which plate there was no room for the last part, to pass over for another like it.
    let mut none: Option<(usize, usize)> = None;
    for &i in order {
        let s = &shapes[i];
        let like = none.filter(|(j, _)| same(&shapes[*j], s)).map_or(0, |n| n.1);
        let mut best: Option<(usize, f64, Vec<P>, P)> = None;
        // Square on any plate there is, before at a slant on one, before a new one.
        'ways: for ways in [&s.square, &s.slant] {
            for (k, p) in plates.iter().enumerate() {
                if p.full || !s.fits || k < like {
                    continue;
                }
                let mut score = [f64::MAX; 2];
                for (deg, v) in ways {
                    let z = size(v);
                    if !within(z, room) {
                        continue;
                    }
                    for at in p.grid.free(v) {
                        let far = [at[0] + z[0], at[1] + z[1]];
                        let own = match aim {
                            Aim::Close => [fill([p.used[0].max(far[0]), p.used[1].max(far[1])], room), far[0] + far[1]],
                            Aim::Low => [far[1], far[0]],
                        };
                        if own[0] < score[0] - 1e-9 || own[0] < score[0] + 1e-9 && own[1] < score[1] - 1e-9 {
                            score = own;
                            best = Some((k, *deg, v.clone(), at));
                        }
                    }
                }
                if best.is_some() {
                    break 'ways;
                }
            }
        }
        none = Some((i, best.as_ref().map_or(plates.len(), |b| b.0)));
        let (plate, turn, v, at) = best.unwrap_or_else(|| {
            let (deg, v) = s.square.first().or(s.slant.first()).expect("a way to lie").clone();
            plates.push(Plate { grid: Grid::new(room), used: [0.0; 2], full: !s.fits });
            // (Into the edge no further than it has to.)
            let z = size(&v);
            let at = [0, 1].map(|a| ((room[a] - z[a]) / 2.0).min(0.0));
            (plates.len() - 1, deg, v, at)
        });
        let p = &mut plates[plate];
        let there: Vec<P> = v.iter().map(|q| [q[0] + at[0], q[1] + at[1]]).collect();
        let (_, far) = bounds(&there);
        p.used = [p.used[0].max(far[0]), p.used[1].max(far[1])];
        if !p.full {
            p.grid.take(&there);
        }
        out[i] = Some(Spot { item: i, plate, turn, x: at[0] + GAP, y: at[1] + GAP, fits: s.fits });
    }
    out.into_iter().map(|s| s.expect("every part has a spot")).collect()
}

fn same(a: &Shape, b: &Shape) -> bool {
    let near = |a: &[(f64, Vec<P>)], b: &[(f64, Vec<P>)]| {
        a.len() == b.len() && a.iter().zip(b).all(|(a, b)| a.1.len() == b.1.len() && a.1.iter().zip(&b.1).all(|(p, q)| (p[0] - q[0]).abs() < 1e-6 && (p[1] - q[1]).abs() < 1e-6))
    };
    a.fits == b.fits && near(&a.square, &b.square) && near(&a.slant, &b.slant)
}

/// Places parts, each its `outline` from above, on a bed of `bed` (`[x, y]`): one spot for each,
/// in the order given, and what is on a plate in the middle of it.
pub fn pack(outlines: &[Vec<P>], bed: P) -> Vec<Spot> {
    let shapes: Vec<Shape> = outlines.iter().map(|o| shape(o, bed)).collect();
    let by = |key: &dyn Fn(&Shape) -> f64| {
        let mut v: Vec<usize> = (0..shapes.len()).collect();
        // (Alike ones together: a hair's difference is none.)
        let key: Vec<i64> = shapes.iter().map(|s| (key(s) * 10.0).round() as i64).collect();
        v.sort_by(|a, b| key[*b].cmp(&key[*a]).then(a.cmp(b)));
        v
    };
    let area = by(&|s| s.size[0] * s.size[1]);
    let long = by(&|s| s.size[0].max(s.size[1]));
    let room = (bed[0] - 2.0 * GAP) * (bed[1] - 2.0 * GAP);
    let least = (shapes.iter().map(|s| hull_area(&s.square.first().or(s.slant.first()).expect("a way to lie").1)).sum::<f64>() / room).ceil().max(1.0) as usize;
    let cost = |v: &[Spot]| {
        let plates = v.iter().map(|s| s.plate + 1).max().unwrap_or(0);
        // At a slant when it could lie square.
        let slants = v.iter().filter(|s| !shapes[s.item].square.is_empty() && !shapes[s.item].square.iter().any(|q| q.0 == s.turn)).count();
        let mut used = vec![[0.0f64; 2]; plates];
        for s in v {
            let z = size(&turned(&outlines[s.item], s.turn));
            let u = &mut used[s.plate];
            *u = [u[0].max(s.x + z[0]), u[1].max(s.y + z[1])];
        }
        (plates, slants, used.iter().map(|u| fill(*u, bed)).sum::<f64>())
    };
    let mut best: Option<((usize, usize, f64), Vec<Spot>)> = None;
    for (order, aim) in [(&area, Aim::Close), (&long, Aim::Close), (&area, Aim::Low), (&long, Aim::Low)] {
        let v = run(&shapes, order, bed, aim);
        let c = cost(&v);
        if best.as_ref().is_none_or(|b| c.partial_cmp(&b.0).is_some_and(|o| o.is_lt())) {
            best = Some((c, v));
        }
        if best.as_ref().is_some_and(|b| b.0.0 <= least && b.0.1 == 0) {
            break;
        }
    }
    let mut out = best.map_or(vec![], |b| b.1);
    // What is on a plate, in the middle of it.
    for k in 0..out.iter().map(|s| s.plate + 1).max().unwrap_or(0) {
        let all: Vec<P> = out.iter().filter(|s| s.plate == k).flat_map(|s| {
            let z = size(&turned(&outlines[s.item], s.turn));
            [[s.x, s.y], [s.x + z[0], s.y + z[1]]]
        }).collect();
        let (lo, hi) = bounds(&all);
        for s in out.iter_mut().filter(|s| s.plate == k) {
            s.x += (bed[0] - lo[0] - hi[0]) / 2.0;
            s.y += (bed[1] - lo[1] - hi[1]) / 2.0;
        }
    }
    out
}

fn hull_area(v: &[P]) -> f64 {
    v.iter().enumerate().map(|(i, p)| { let q = v[(i + 1) % v.len()]; p[0] * q[1] - q[0] * p[1] }).sum::<f64>().abs() / 2.0
}

#[cfg(test)]
mod tests {
    use super::*;

    fn boxed(w: f64, h: f64) -> Vec<P> {
        vec![[0.0, 0.0], [w, 0.0], [w, h], [0.0, h]]
    }

    fn there(o: &[P], s: &Spot) -> Vec<P> {
        turned(o, s.turn).iter().map(|p| [p[0] + s.x, p[1] + s.y]).collect()
    }

    /// How far apart two convex outlines are: 0 when they meet.
    fn apart(a: &[P], b: &[P]) -> f64 {
        let side = |v: &[P], x: &P| v.iter().enumerate().map(|(i, p)| (v[(i + 1) % v.len()][0] - p[0]) * (x[1] - p[1]) - (v[(i + 1) % v.len()][1] - p[1]) * (x[0] - p[0])).fold(f64::MAX, f64::min);
        let mut least = f64::MAX;
        for (v, w) in [(a, b), (b, a)] {
            for x in w {
                if side(v, x) > 0.0 {
                    return 0.0;
                }
                for (i, p) in v.iter().enumerate() {
                    let q = v[(i + 1) % v.len()];
                    let d = [q[0] - p[0], q[1] - p[1]];
                    let k = (((x[0] - p[0]) * d[0] + (x[1] - p[1]) * d[1]) / (d[0] * d[0] + d[1] * d[1])).clamp(0.0, 1.0);
                    least = least.min((x[0] - p[0] - k * d[0]).dhypot(x[1] - p[1] - k * d[1]));
                }
            }
        }
        // (Two that cross with no corner of either inside the other.)
        let split = [(a, b), (b, a)].iter().any(|(v, w)| (0..v.len()).any(|i| {
            let (p, q) = (v[i], v[(i + 1) % v.len()]);
            w.iter().all(|x| (q[0] - p[0]) * (x[1] - p[1]) - (q[1] - p[1]) * (x[0] - p[0]) <= 0.0)
        }));
        if split { least } else { 0.0 }
    }

    fn check(outlines: &[Vec<P>], spots: &[Spot], bed: P, what: &str) {
        assert_eq!(spots.len(), outlines.len());
        for (i, s) in spots.iter().enumerate() {
            assert_eq!(s.item, i);
            let v = there(&outlines[i], s);
            if s.fits {
                let (lo, hi) = bounds(&v);
                assert!(lo[0] >= -1e-6 && lo[1] >= -1e-6 && hi[0] <= bed[0] + 1e-6 && hi[1] <= bed[1] + 1e-6, "{what}: {s:?} {lo:?} {hi:?} on {bed:?}");
            }
            for t in &spots[i + 1..] {
                assert!(s.plate != t.plate || s.fits && t.fits && apart(&v, &there(&outlines[t.item], t)) > GAP - 1e-6, "{what}: {s:?} and {t:?}");
            }
        }
    }

    fn stream(mut seed: u64) -> impl FnMut() -> f64 {
        move || {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            ((seed >> 33) as f64) / ((1u64 << 31) as f64)
        }
    }

    #[test]
    fn packs_without_overlap_inside_the_bed() {
        let mut rnd = stream(12345);
        for round in 0..150 {
            let n = 1 + (rnd() * 14.0) as usize;
            let bed = [120.0 + rnd() * 200.0, 120.0 + rnd() * 200.0];
            // Boxes at any angle, and blobs.
            let outlines: Vec<Vec<P>> = (0..n)
                .map(|_| {
                    let (w, h, a) = (5.0 + rnd() * 150.0, 5.0 + rnd() * 90.0, if rnd() < 0.5 { 0.0 } else { rnd() * 180.0 });
                    if rnd() < 0.6 { turned(&boxed(w, h), a) } else { outline((0..9).map(|_| [rnd() * w, rnd() * h]).collect::<Vec<_>>()) }
                })
                .collect();
            check(&outlines, &pack(&outlines, bed), bed, &format!("round {round}"));
        }
    }

    #[test]
    fn small_parts_share_a_plate_and_big_ones_spill_over() {
        let spots = pack(&vec![boxed(50.0, 50.0); 3], [220.0, 220.0]);
        assert!(spots.iter().all(|s| s.plate == 0 && s.turn % 90.0 == 0.0));
        let spots = pack(&vec![boxed(200.0, 200.0); 2], [220.0, 220.0]);
        assert_eq!(spots.iter().map(|s| s.plate).collect::<Vec<_>>(), vec![0, 1]);
        // Too long one way but fits turned.
        let spots = pack(&[boxed(100.0, 240.0)], [256.0, 200.0]);
        assert!(spots[0].turn == 90.0 && spots[0].fits);
        // As large as the bed: right up to its edge.
        let spots = pack(&[boxed(180.0, 150.0)], [180.0, 180.0]);
        assert!(spots[0].fits && spots[0].x.abs() < 1e-6 && (spots[0].y - 15.0).abs() < 1e-6);
        // Larger every way: by itself, in the middle.
        let spots = pack(&[boxed(400.0, 400.0), boxed(20.0, 20.0)], [220.0, 220.0]);
        assert!(!spots[0].fits && spots[0].x == -90.0 && spots[1].fits && spots[0].plate != spots[1].plate);
    }

    /// The parts of the AS1 test assembly: the rod only fits corner to corner, with the brackets
    /// along it, and the small ones go beside the plate.
    #[test]
    fn a_long_rod_goes_corner_to_corner() {
        let bed = [180.0, 180.0];
        let spots = pack(&[boxed(200.0, 10.0)], bed);
        assert!(spots[0].fits && (spots[0].turn - 45.0).abs() < 1.0, "{spots:?}");
        let mut all = vec![boxed(200.0, 10.0), boxed(180.0, 150.0), boxed(50.0, 100.0), boxed(50.0, 100.0)];
        all.extend(vec![boxed(20.0, 15.0); 8]);
        all.extend(vec![boxed(15.0, 15.0); 6]);
        let spots = pack(&all, bed);
        check(&all, &spots, bed, "as1");
        assert!(spots.iter().all(|s| s.fits));
        assert_eq!(spots.iter().map(|s| s.plate).max(), Some(1), "{spots:?}");
        // On a larger bed everything lies square.
        assert!(pack(&all, [256.0, 256.0]).iter().all(|s| s.turn % 90.0 == 0.0 && s.fits));
    }

    #[test]
    fn a_part_at_a_slant_is_laid_square() {
        for a in [30.0, -20.0, 45.0, 100.0] {
            let o = turned(&boxed(20.0, 15.0), a);
            let s = &pack(std::slice::from_ref(&o), [180.0, 180.0])[0];
            let z = size(&turned(&o, s.turn));
            assert!((z[0] * z[1] - 300.0).abs() < 1e-6, "{a}: {s:?} {z:?}");
        }
        // A round one is left as it is.
        let round: Vec<P> = (0..40).map(|k| (k as f64 * 9.0).to_radians().dsin_cos()).map(|(s, c)| [30.0 * c, 30.0 * s]).collect();
        assert_eq!(pack(&[outline(round)], [180.0, 180.0])[0].turn, 0.0);
    }

    #[test]
    fn many_parts_are_quick() {
        let mut rnd = stream(7);
        let all: Vec<Vec<P>> = (0..200).map(|_| boxed(8.0 + rnd() * 60.0, 8.0 + rnd() * 60.0)).collect();
        let at = std::time::Instant::now();
        let spots = pack(&all, [256.0, 256.0]);
        eprintln!("200 parts on {} plates in {:?}", spots.iter().map(|s| s.plate + 1).max().unwrap(), at.elapsed());
        check(&all, &spots, [256.0, 256.0], "many");
        assert!(at.elapsed().as_secs() < 20);
    }
}
