//! The outline of what a part does without, seen along the way it is cut: how deep each place is
//! inside of that, and the openings a cut to some depth makes, as points and as lines of a design.
use glam::{Vec2, Vec3};
use std::collections::HashMap;

/// How far an opening goes past the side it opens on, mm. (So that no skin of it is left there.)
const PAST: f32 = 1.5;
/// The most points an outline is given.
const POINTS: usize = 24;

/// The part seen along the way it is cut, square by square.
pub(super) struct Plan {
    along: Vec3,
    /// What is right and up in it: the way a design lays an outline `along` that.
    right: Vec3,
    up: Vec3,
    lo: Vec2,
    step: f32,
    w: usize,
    h: usize,
    /// How far inside of what goes, mm (less than nothing: outside).
    deep: Vec<f32>,
    /// Where the part is, and what of it has to stay.
    inside: Vec<bool>,
    must: Vec<bool>,
    /// From where to where it is along the cut.
    ends: (f32, f32),
}

impl Plan {
    /// Of the corners `at`, each needed so much and with so much of the part round it. Out of
    /// `tets`, `fixed` ones have to stay; `can` of the part goes.
    pub fn of(at: &[Vec3], tets: &[[u32; 4]], fixed: &[bool], needed: &[f32], size: &[f64], can: f64, thick: f32, along: Vec3) -> Option<Plan> {
        let (along, right, up) = match along.abs() {
            a if a.x > 0.999 => (Vec3::X, Vec3::Y, Vec3::Z),
            a if a.y > 0.999 => (Vec3::Y, Vec3::X, Vec3::Z),
            a if a.z > 0.999 => (Vec3::Z, Vec3::X, Vec3::Y),
            _ => { let (s, t) = along.any_orthonormal_pair(); (along, s, t) }
        };
        let flat: Vec<Vec2> = at.iter().map(|p| Vec2::new(p.dot(right), p.dot(up))).collect();
        let used = || (0..at.len()).filter(|&i| size[i] > 0.);
        let (lo, hi) = used().fold((Vec2::MAX, Vec2::MIN), |(l, h), i| (l.min(flat[i]), h.max(flat[i])));
        let ends = used().map(|i| at[i].dot(along)).fold((f32::MAX, f32::MIN), |(l, h), d| (l.min(d), h.max(d)));
        if lo.x > hi.x {
            return None;
        }
        let step = (thick / 4.).max((hi - lo).max_element() / 240.).max(0.1);
        let edge = PAST + 3. * step;
        let lo = lo - Vec2::splat(edge);
        let [w, h] = ((hi + Vec2::splat(edge) - lo) / step).ceil().to_array().map(|n| n as usize + 1);
        let mut p = Plan { along, right, up, lo, step, w, h, deep: vec![], inside: vec![false; w * h], must: vec![false; w * h], ends };
        for (e, fixed) in tets.iter().zip(fixed) {
            let t = e.map(|i| flat[i as usize]);
            p.fill(t, true);
            if *fixed && e.iter().all(|&i| needed[i as usize] > 0.999) {
                p.fill(t, false);
            }
        }
        // How much each place is needed: of all there is of the part through it, and round it.
        let far = 1.5 * thick;
        let mut sum = vec![(0f64, 0f64); w * h];
        for i in used() {
            let q = flat[i];
            p.round(q, far, |k, d| {
                let g = size[i] * (-4. * (d / far).powi(2)).exp() as f64;
                sum[k].0 += g * needed[i] as f64;
                sum[k].1 += g;
            });
        }
        let mut need: Vec<f32> = sum.iter().map(|s| if s.1 > 0. { (s.0 / s.1) as f32 } else { f32::NAN }).collect();
        p.spread(&mut need);
        // It ends where as much is inside of that as the solve found.
        let mut by: Vec<(f32, f64)> = used().map(|i| (p.read(&need, flat[i]), size[i])).collect();
        by.sort_by(|a, b| a.0.total_cmp(&b.0));
        let all: f64 = by.iter().map(|x| x.1).sum();
        let mut so_far = 0.;
        let level = by.iter().find(|x| { so_far += x.1; so_far >= can * all })?.0.clamp(0.05, 0.95);
        let rim = p.crossings(&need, level);
        if rim.is_empty() {
            return None;
        }
        let mut deep = p.away(&rim);
        deep.iter_mut().zip(&need).for_each(|(d, n)| if *n >= level { *d = -*d });
        // (Round where two sides of it are as near.)
        for _ in 0..3 {
            deep = p.blurred(&deep);
        }
        // What has to stay does, whatever is round it.
        let kept: Vec<Vec2> = (0..w * h).filter(|&k| p.must[k]).map(|k| p.place(k)).collect();
        if !kept.is_empty() {
            deep.iter_mut().zip(p.away(&kept)).for_each(|(d, m)| *d = d.min(m - step));
        }
        p.deep = deep;
        Some(p)
    }

    fn place(&self, k: usize) -> Vec2 {
        self.lo + self.step * Vec2::new((k % self.w) as f32, (k / self.w) as f32)
    }

    /// The squares a triangle or a tetrahedron covers.
    fn fill(&mut self, t: [Vec2; 4], part: bool) {
        let g = t.map(|p| (p - self.lo) / self.step);
        let (lo, hi) = g.iter().fold((Vec2::MAX, Vec2::MIN), |(l, h), p| (l.min(*p), h.max(*p)));
        let faces = [[0, 1, 2], [0, 1, 3], [0, 2, 3], [1, 2, 3]];
        for y in lo.y.ceil().max(0.) as usize..=(hi.y.floor() as usize).min(self.h - 1) {
            for x in lo.x.ceil().max(0.) as usize..=(hi.x.floor() as usize).min(self.w - 1) {
                let q = Vec2::new(x as f32, y as f32);
                let within = faces.iter().any(|f| {
                    let [a, b, c] = f.map(|i| g[i]);
                    let s = [(b - a).perp_dot(q - a), (c - b).perp_dot(q - b), (a - c).perp_dot(q - c)];
                    s.iter().all(|s| *s >= -1e-4) || s.iter().all(|s| *s <= 1e-4)
                });
                if within {
                    let to = if part { &mut self.inside } else { &mut self.must };
                    to[y * self.w + x] = true;
                }
            }
        }
    }

    /// Each square within `far` of a place, and how far it is.
    fn round(&self, q: Vec2, far: f32, mut f: impl FnMut(usize, f32)) {
        let (lo, hi) = ((q - far - self.lo) / self.step, (q + far - self.lo) / self.step);
        for y in lo.y.ceil().max(0.) as usize..=(hi.y.floor().max(0.) as usize).min(self.h - 1) {
            for x in lo.x.ceil().max(0.) as usize..=(hi.x.floor().max(0.) as usize).min(self.w - 1) {
                let k = y * self.w + x;
                let d = self.place(k).distance(q);
                if d < far {
                    f(k, d);
                }
            }
        }
    }

    fn beside(&self, k: usize) -> impl Iterator<Item = usize> + use<> {
        let (x, y, w, h) = (k % self.w, k / self.w, self.w, self.h);
        [(x > 0).then(|| k - 1), (x + 1 < w).then_some(k + 1), (y > 0).then(|| k - w), (y + 1 < h).then_some(k + w)].into_iter().flatten()
    }

    /// Where nothing is known it is as at the nearest place where something is.
    fn spread(&self, of: &mut [f32]) {
        let mut edge: Vec<usize> = (0..of.len()).filter(|&k| !of[k].is_nan()).collect();
        while !edge.is_empty() {
            let mut next = vec![];
            for k in edge {
                for j in self.beside(k) {
                    if of[j].is_nan() {
                        of[j] = of[k];
                        next.push(j);
                    }
                }
            }
            edge = next;
        }
    }

    fn blurred(&self, of: &[f32]) -> Vec<f32> {
        (0..of.len()).map(|k| {
            let (s, n) = self.beside(k).fold((of[k], 1.), |(s, n), j| (s + of[j], n + 1.));
            s / n
        }).collect()
    }

    /// Where `of` is at `level` between two squares.
    fn crossings(&self, of: &[f32], level: f32) -> Vec<Vec2> {
        let mut out = vec![];
        for k in 0..of.len() {
            for j in [(k % self.w + 1 < self.w).then_some(k + 1), (k + self.w < of.len()).then_some(k + self.w)].into_iter().flatten() {
                if (of[k] < level) != (of[j] < level) {
                    out.push(self.place(k).lerp(self.place(j), (level - of[k]) / (of[j] - of[k])));
                }
            }
        }
        out
    }

    /// How far each square is from the nearest of `points`.
    fn away(&self, points: &[Vec2]) -> Vec<f32> {
        // (By the squares they are in: the near ones first.)
        let cell = 8. * self.step;
        let key = |p: Vec2| ((p - self.lo) / cell).floor().as_ivec2();
        let mut by: HashMap<glam::IVec2, Vec<Vec2>> = HashMap::new();
        points.iter().for_each(|p| by.entry(key(*p)).or_default().push(*p));
        let most = (self.w.max(self.h) / 8 + 2) as i32;
        (0..self.w * self.h).map(|k| {
            let (q, mut best) = (self.place(k), f32::INFINITY);
            let c = key(q);
            for r in 0..=most {
                if best.sqrt() <= (r - 1) as f32 * cell {
                    break;
                }
                for y in -r..=r {
                    let whole = y.abs() == r;
                    for x in (-r..=r).step_by(if whole || r == 0 { 1 } else { 2 * r as usize }) {
                        by.get(&(c + glam::IVec2::new(x, y))).into_iter().flatten().for_each(|p| best = best.min(p.distance_squared(q)));
                    }
                }
            }
            best.sqrt()
        }).collect()
    }

    fn read(&self, of: &[f32], p: Vec2) -> f32 {
        let g = ((p - self.lo) / self.step).clamp(Vec2::ZERO, Vec2::new(self.w as f32 - 1.001, self.h as f32 - 1.001));
        let (x, y) = (g.x as usize, g.y as usize);
        let (u, v, k) = (g.x.fract(), g.y.fract(), y * self.w + x);
        let row = |k: usize| of[k] + u * (of[k + 1] - of[k]);
        row(k) + v * (row(k + self.w) - row(k))
    }

    /// How deep a place of the part is inside of what goes, mm.
    pub fn deep(&self, p: Vec3) -> f32 {
        self.read(&self.deep, Vec2::new(p.dot(self.right), p.dot(self.up)))
    }

    /// What is cut to leave what is no deeper than `to`: each opening's outline.
    fn openings(&self, to: f32) -> Vec<Vec<Vec2>> {
        // (Not far out of the part; and what would hang on nothing goes too.)
        let near = {
            let mut near = self.inside.clone();
            for _ in 0..(PAST / self.step).ceil() as usize {
                let was = near.clone();
                (0..near.len()).filter(|&k| !was[k] && self.beside(k).any(|j| was[j])).for_each(|k| near[k] = true);
            }
            near
        };
        let mut over: Vec<f32> = self.deep.iter().zip(&near).map(|(d, near)| if *near { d - to } else { -self.step }).collect();
        if self.must.iter().any(|m| *m) {
            let stays = |k: usize| self.inside[k] && over[k] <= 0.;
            let mut held = vec![false; over.len()];
            let mut next: Vec<usize> = (0..over.len()).filter(|&k| self.must[k] && stays(k)).collect();
            next.iter().for_each(|&k| held[k] = true);
            while let Some(k) = next.pop() {
                for j in self.beside(k) {
                    if stays(j) && !std::mem::replace(&mut held[j], true) {
                        next.push(j);
                    }
                }
            }
            (0..held.len()).filter(|&k| self.inside[k] && !held[k]).for_each(|k| over[k] = over[k].max(0.5 * self.step));
        }
        // Round each square, what goes on the left.
        let gone = |k: usize| over[k] > 0.;
        let mut after: HashMap<(usize, usize), (usize, usize)> = HashMap::new();
        for y in 0..self.h - 1 {
            for x in 0..self.w - 1 {
                let k = y * self.w + x;
                let c = [k, k + 1, k + self.w + 1, k + self.w];
                let side = |i: usize| (c[i].min(c[(i + 1) % 4]), c[i].max(c[(i + 1) % 4]));
                // (Where the outline comes in: going round, from what goes to what stays.)
                for i in (0..4).filter(|&i| gone(c[i]) && !gone(c[(i + 1) % 4])) {
                    let out = (1..4).map(|n| (i + 4 - n) % 4).find(|&j| !gone(c[j]) && gone(c[(j + 1) % 4])).unwrap_or(i);
                    after.insert(side(i), side(out));
                }
            }
        }
        let at = |(a, b): (usize, usize)| self.place(a).lerp(self.place(b), (over[a] / (over[a] - over[b])).clamp(0., 1.));
        let mut out = vec![];
        while let Some(&start) = after.keys().min() {
            let (mut line, mut k) = (vec![], start);
            while let Some(n) = after.remove(&k) {
                line.push(at(k));
                k = n;
            }
            // (Those round what stays are the other way about.)
            if area(&line) > 0. {
                out.push(line);
            }
        }
        // (A sliver along a side is nothing to cut.)
        out.retain(|l| (0..over.len()).filter(|&k| self.inside[k] && gone(k) && holds(l, self.place(k))).count() as f32 * self.step * self.step > 3.);
        out.sort_by(|a, b| area(b).total_cmp(&area(a)));
        out
    }

    /// The same as few points, to a tenth of a millimetre.
    pub fn outlines(&self, to: f32) -> Vec<Vec<Vec2>> {
        self.openings(to).iter().map(|l| {
            let mut off = 0.2;
            loop {
                let few = simpler(l, off);
                if few.len() <= POINTS {
                    return few;
                }
                off *= 1.3;
            }
        }).filter(|l| l.len() > 2).collect()
    }

    /// The lines that cut that in a design whose text is `src`, to go last in the part. (None:
    /// it is cut a way an outline cannot be laid along by name.)
    pub fn lines(&self, outlines: &[Vec<Vec2>], src: &str) -> Option<Vec<String>> {
        let way = [(Vec3::X, "+x"), (Vec3::Y, "+y"), (Vec3::Z, "+z")].iter().find(|w| w.0 == self.along)?.1;
        let from = self.along * (self.ends.0 - 1.).floor();
        let deep = (self.ends.1 + 1. - from.dot(self.along)).ceil();
        let mut names = (1..).map(|k| if k == 1 { "opening".to_string() } else { format!("opening{k}") }).filter(|n| !src.contains(n.as_str()));
        Some(outlines.iter().map(|l| {
            let points: Vec<String> = l.iter().map(|p| format!("[{}, {}]", tenth(p.x), tenth(p.y))).collect();
            format!("{} = cut polygon({}, h: {}) at {{x: {}, y: {}, z: {}}} along {way}", names.next().unwrap_or_default(), points.join(", "), tenth(deep), tenth(from.x), tenth(from.y), tenth(from.z))
        }).collect())
    }

    /// The outlines as places in the part, and the way they are cut along.
    pub fn places(&self, outlines: &[Vec<Vec2>]) -> String {
        let v = |p: Vec3| format!("[{}, {}, {}]", tenth(p.x), tenth(p.y), tenth(p.z));
        let mid = self.along * 0.5 * (self.ends.0 + self.ends.1);
        let each: Vec<String> = outlines.iter().map(|l| l.iter().map(|p| v(self.right * p.x + self.up * p.y + mid)).collect::<Vec<_>>().join(", ")).collect();
        let dir = |x: f32| (x as f64 * 1000.).round() / 1000.;
        format!("{}\nalong the direction [{}, {}, {}]", each.join("\n"), dir(self.along.x), dir(self.along.y), dir(self.along.z))
    }
}

/// To a tenth, and no more digits than that takes.
fn tenth(x: f32) -> String {
    let x = (x as f64 * 10.).round() / 10.;
    format!("{}", if x == 0. { 0. } else { x })
}

/// Of what is round it left about; less than nothing the other way.
fn area(l: &[Vec2]) -> f32 {
    (0..l.len()).map(|i| l[i].perp_dot(l[(i + 1) % l.len()])).sum::<f32>() / 2.
}

fn holds(l: &[Vec2], p: Vec2) -> bool {
    (0..l.len()).filter(|&i| {
        let (a, b) = (l[i], l[(i + 1) % l.len()]);
        (a.y > p.y) != (b.y > p.y) && p.x < a.x + (p.y - a.y) / (b.y - a.y) * (b.x - a.x)
    }).count() % 2 == 1
}

/// A closed outline by fewer of its points, no further off than `off`.
fn simpler(l: &[Vec2], off: f32) -> Vec<Vec2> {
    let far = |a: Vec2| (0..l.len()).max_by(|&i, &j| l[i].distance_squared(a).total_cmp(&l[j].distance_squared(a))).unwrap_or(0);
    // (From one of its corners to the one across.)
    let a = far(l[0]);
    let b = far(l[a]);
    let mut keep = vec![false; l.len()];
    (keep[a], keep[b]) = (true, true);
    let n = l.len();
    let mut runs = vec![(a, (b + n - a) % n), (b, (a + n - b) % n)];
    while let Some((from, long)) = runs.pop() {
        let (p, q) = (l[from], l[(from + long) % n]);
        let to = |k: usize| {
            let x = l[(from + k) % n];
            let s = ((x - p).dot(q - p) / (q - p).length_squared().max(1e-9)).clamp(0., 1.);
            x.distance(p.lerp(q, s))
        };
        if let Some(k) = (1..long).max_by(|&i, &j| to(i).total_cmp(&to(j))).filter(|&k| to(k) > off) {
            keep[(from + k) % n] = true;
            runs.extend([(from, k), ((from + k) % n, long - k)]);
        }
    }
    let mut out: Vec<Vec2> = l.iter().zip(&keep).filter(|x| *x.1).map(|(p, _)| (*p * 10.).round() / 10.).collect();
    out.dedup();
    if out.first() == out.last() {
        out.pop();
    }
    out
}
