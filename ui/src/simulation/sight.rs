//! Where to look at a place on the model from: with nothing between it and the eye, as much of what
//! is round it in sight as can be, and no more of a turn than that takes.
use glam::Vec3;

use super::intersection;

/// Triangles, for asking what a ray meets: boxes in boxes, each split in half along its length.
#[derive(Debug)]
pub(crate) struct Solid {
    tris: Vec<[Vec3; 3]>,
    /// Each box, and the triangles in it (`many` of them from `at`) or, of `many` 0, its second
    /// half's box (the first is the next one).
    boxes: Vec<Node>,
    /// What is past this plane is cut away.
    clip: Option<(Vec3, f32)>,
}

#[derive(Debug)]
struct Node {
    lo: Vec3,
    hi: Vec3,
    at: u32,
    many: u32,
}

/// Where to look from. `cut`: nothing but cutting away what is before the place shows it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Way {
    pub dir: Vec3,
    pub cut: Option<(Vec3, f32)>,
}

impl Solid {
    pub fn new(mut tris: Vec<[Vec3; 3]>, clip: Option<(Vec3, f32)>) -> Self {
        let mut boxes = Vec::with_capacity(tris.len() / 2);
        if !tris.is_empty() {
            split(&mut tris, 0, &mut boxes);
        }
        Self { tris, boxes, clip }
    }

    /// How far along a ray it meets the nearest triangle, between `from` and `to`. (`any`: or just
    /// some triangle.)
    fn hit(&self, o: Vec3, d: Vec3, from: f32, to: f32, any: bool) -> Option<(f32, usize)> {
        self.hit_cut(o, d, from, to, any, self.clip)
    }
    fn hit_cut(&self, o: Vec3, d: Vec3, from: f32, to: f32, any: bool, clip: Option<(Vec3, f32)>) -> Option<(f32, usize)> {
        let inv = d.recip();
        let (mut best, mut to) = (None, to);
        let mut left = [0u32; 64];
        let mut n = !self.boxes.is_empty() as usize;
        while n > 0 {
            n -= 1;
            let i = left[n] as usize;
            let b = &self.boxes[i];
            let (s, t) = ((b.lo - o) * inv, (b.hi - o) * inv);
            // (`min` and `max` pass over the NaN of a ray along a side of the box.)
            if s.min(t).max_element().max(from) > s.max(t).min_element().min(to) {
                continue;
            }
            if b.many == 0 {
                (left[n], left[n + 1]) = (b.at, i as u32 + 1);
                n += 2;
                continue;
            }
            for k in b.at..b.at + b.many {
                if let Some((dist, ..)) = intersection(self.tris[k as usize], o, d, clip)
                    && dist > from
                    && dist < to
                {
                    (best, to) = (Some((dist, k as usize)), dist);
                    if any {
                        return best;
                    }
                }
            }
        }
        best
    }

    /// Whether it is between a place and the eye. (Not by the place's own surface: what is nearer
    /// than `skin`.)
    pub fn covers(&self, at: Vec3, eye: Vec3, skin: f32) -> bool {
        let way = eye - at;
        let far = way.length();
        far > skin && self.hit(at, way / far, skin, far, true).is_some()
    }

    /// The same, cut away past another plane than its own.
    pub fn covers_cut(&self, at: Vec3, eye: Vec3, skin: f32, clip: Option<(Vec3, f32)>) -> bool {
        let way = eye - at;
        let far = way.length();
        far > skin && self.hit_cut(at, way / far, skin, far, true, clip).is_some()
    }

    /// The surface round a place as it is seen from just above it, `near` around: points a little
    /// off it, with the way each one looks. (So not what is behind it, through a thin wall.)
    fn round(&self, at: Vec3, up: Vec3, near: f32, skin: f32) -> Vec<(Vec3, Vec3)> {
        let free = self.hit(at + up * skin, up, 0., near, false).map_or(near, |h| h.0);
        let from = at + up * (free * 0.5).max(skin);
        let one = |d: Vec3| {
            let (far, k) = self.hit(from, d, 0., 2. * near, false)?;
            let [a, b, c] = self.tris[k];
            let n = (b - a).cross(c - a).normalize_or_zero();
            let n = if n.dot(d) > 0. { -n } else { n };
            let p = from + d * far;
            (p.distance(at) < near).then_some((p + n * skin, n))
        };
        ways(64).filter_map(one).collect()
    }

    /// Where to see a place from, whose surface looks `normal` (zero: any way), for an eye that is
    /// at `eye(way)`. It is seen from `now`, and `near` is how much round it matters.
    pub(super) fn best(&self, at: Vec3, normal: Vec3, now: Vec3, near: f32, eye: impl Fn(Vec3) -> Vec3) -> Way {
        let skin = near * 0.01;
        // (A place that looks no way in particular is seen from where most of it is open.)
        let up = Some(normal).filter(|n| n.length_squared() > 0.25).unwrap_or_else(|| {
            let open = ways(64).filter(|d| self.hit(at, *d, skin, 4. * near, true).is_none());
            open.sum::<Vec3>().normalize_or(now)
        });
        let from = at + up * skin;
        let round = self.round(at, up, near, skin);
        let clear = |to: Vec3| {
            let way = to - from;
            let far = way.length();
            self.hit(from, way / far, 0., far, true).is_none()
        };
        // Rays a few degrees off the one to the place: free, nothing is close to getting in its way.
        let off = |to: Vec3, wide: f32| {
            let way = to - from;
            let (s, t) = way.normalize().any_orthonormal_pair();
            (0..6).filter(|i| {
                let (y, x) = (*i as f32 * std::f32::consts::TAU / 6.).sin_cos();
                clear(to + way.length() * wide * (x * s + y * t))
            }).count() as f32 / 6.
        };
        // How it is to look from there, whatever is in between.
        let turn = |d: Vec3| {
            let upside = if d.z < -0.1 { 0.25 } else { 0. } + if d.z.abs() > 0.94 { 0.12 } else { 0. };
            0.4 * (d.dot(up) / 0.6).min(1.) - 0.35 * d.angle_between(now) / std::f32::consts::PI - upside
        };
        let seen = |d: Vec3| {
            let to = eye(d);
            if (to - from).dot(up) <= 0. || !clear(to) {
                return None;
            }
            let close = off(to, 0.06);
            if close < 0.6 {
                return None;
            }
            let shown = round.iter().map(|(p, n)| {
                let way = to - *p;
                let far = way.length();
                let k = (n.dot(way / far) / 0.35).clamp(0., 1.);
                if k > 0. && self.hit(*p, way / far, 0., far, true).is_none() { k } else { 0. }
            });
            let shown = shown.sum::<f32>() / round.len().max(1) as f32;
            Some(1.2 * shown + 0.3 * close + 0.3 * off(to, 0.2) + turn(d))
        };
        let all = || std::iter::once(now).chain(ways(700).filter(|d| d.z.abs() < 0.985));
        let top = |score: &dyn Fn(Vec3) -> Option<f32>| all().filter_map(|d| Some((d, score(d)?))).max_by(|a, b| a.1.total_cmp(&b.1)).map(|x| x.0);
        if let Some(dir) = top(&seen) {
            return Way { dir, cut: None };
        }
        // Shut in: from the side it looks to, cut half way to what is before it.
        let free = |d: Vec3| self.hit(from, d, 0., 4. * near, false).map_or(4. * near, |h| h.0);
        let dir = top(&|d| (d.dot(up) > 0.2).then(|| (free(d) / near).min(2.) * 0.2 + turn(d) + 0.3 * (d.z / 0.4).clamp(0., 1.))).unwrap_or(up);
        let first = (0..6).fold(free(dir), |least, i| {
            let (s, t) = dir.any_orthonormal_pair();
            let (y, x) = (i as f32 * std::f32::consts::TAU / 6.).sin_cos();
            least.min(free((dir + 0.3 * (x * s + y * t)).normalize()))
        });
        Way { dir, cut: Some((dir, from.dot(dir) + first * 0.5)) }
    }
}

/// `Solid::covers`, for once: of triangles as they come.
pub(super) fn between(tris: impl Iterator<Item = [Vec3; 3]>, at: Vec3, eye: Vec3, skin: f32, clip: Option<(Vec3, f32)>) -> bool {
    let way = eye - at;
    let far = way.length().max(1e-6);
    tris.into_iter().any(|t| intersection(t, at, way / far, clip).is_some_and(|(d, ..)| d > skin && d < far))
}

/// So many directions, evenly all round.
fn ways(n: usize) -> impl Iterator<Item = Vec3> {
    (0..n).map(move |i| {
        let z = 1. - (2 * i + 1) as f32 / n as f32;
        let (y, x) = (i as f32 * 2.399_963_2).sin_cos();
        let r = (1. - z * z).sqrt();
        Vec3::new(r * x, r * y, z)
    })
}

fn split(tris: &mut [[Vec3; 3]], at: u32, boxes: &mut Vec<Node>) {
    let around = |t: &[[Vec3; 3]]| t.iter().flatten().fold((Vec3::MAX, Vec3::MIN), |(lo, hi), p| (lo.min(*p), hi.max(*p)));
    let (lo, hi) = around(tris);
    let me = boxes.len();
    boxes.push(Node { lo, hi, at, many: tris.len() as u32 });
    if tris.len() <= 6 {
        return;
    }
    let size = hi - lo;
    let axis = (0..3).max_by(|&i, &j| size[i].total_cmp(&size[j])).unwrap_or(0);
    let half = tris.len() / 2;
    let mid = |t: &[Vec3; 3]| t[0][axis] + t[1][axis] + t[2][axis];
    tris.select_nth_unstable_by(half, |a, b| mid(a).total_cmp(&mid(b)));
    let (a, b) = tris.split_at_mut(half);
    split(a, at, boxes);
    boxes[me].at = boxes.len() as u32;
    boxes[me].many = 0;
    split(b, at + half as u32, boxes);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A box's twelve triangles.
    fn block(lo: [f32; 3], hi: [f32; 3]) -> Vec<[Vec3; 3]> {
        let c = |i: usize| Vec3::new(if i & 1 == 0 { lo[0] } else { hi[0] }, if i & 2 == 0 { lo[1] } else { hi[1] }, if i & 4 == 0 { lo[2] } else { hi[2] });
        [[0, 2, 3, 1], [4, 5, 7, 6], [0, 1, 5, 4], [2, 6, 7, 3], [0, 4, 6, 2], [1, 3, 7, 5]].iter().flat_map(|q| [[c(q[0]), c(q[1]), c(q[2])], [c(q[0]), c(q[2]), c(q[3])]]).collect()
    }
    fn iso() -> Vec3 {
        crate::viewer::Camera::iso().dir()
    }
    fn look(s: &Solid, at: [f32; 3], normal: [f32; 3]) -> (Way, bool) {
        let at = Vec3::from(at);
        let eye = |d: Vec3| at + d * 150.;
        let way = s.best(at, Vec3::from(normal), iso(), 12., eye);
        (way, s.covers(at, eye(way.dir), 0.2))
    }

    #[test]
    fn a_ray_meets_what_going_through_all_of_them_finds() {
        let tris: Vec<_> = ways(400).map(|d| d * 40.).flat_map(|p| block((p - 1.5).into(), (p + 1.5).into())).collect();
        let s = Solid::new(tris.clone(), None);
        let mut met = 0;
        for (i, d) in ways(300).enumerate() {
            let o = Vec3::new((i % 7) as f32, (i % 5) as f32, (i % 3) as f32);
            let nearest = tris.iter().filter_map(|t| intersection(*t, o, d, None)).map(|x| x.0).fold(f32::INFINITY, f32::min);
            let hit = s.hit(o, d, 0., f32::INFINITY, false).map_or(f32::INFINITY, |h| h.0);
            assert!(nearest == hit || (nearest - hit).abs() < 1e-3, "{nearest} {hit}");
            met += hit.is_finite() as usize;
        }
        assert!(met > 30 && met < 300, "{met}");
    }

    #[test]
    fn a_place_is_seen_past_the_walls_round_it() {
        // A tray with walls on three sides, and a shelf over part of its floor.
        let mut tris = block([-30., -40., 0.], [30., 40., 4.]);
        for (lo, hi) in [([-30., -40., 4.], [-26., 40., 40.]), ([26., -40., 4.], [30., 40., 40.]), ([-30., -40., 4.], [30., -36., 40.]), ([-26., -36., 24.], [26., 0., 28.])] {
            tris.extend(block(lo, hi));
        }
        let s = Solid::new(tris, None);
        // From where the view starts, a wall is before each of these.
        for (at, normal) in [([25.9, 10., 12.], [-1., 0., 0.]), ([0., -35.9, 12.], [0., 1., 0.]), ([0., -20., 23.9], [0., 0., -1.]), ([-25.9, -35.9, 10.], [0.7, 0.7, 0.]), ([0., -10., 4.1], [0., 0., 1.])] {
            let (way, covered) = look(&s, at, normal);
            assert!(way.cut.is_none() && !covered, "{at:?} {way:?}");
            assert!(way.dir.dot(Vec3::from(normal)) > 0.1, "{at:?} {way:?}");
        }
    }

    #[test]
    fn a_place_in_plain_sight_is_seen_from_about_where_the_view_is() {
        let s = Solid::new(block([-20.; 3], [20.; 3]), None);
        for (at, normal) in [([20., 0., 0.], [1., 0., 0.]), ([0., -20., 0.], [0., -1., 0.]), ([0., 0., 20.], [0., 0., 1.])] {
            let (way, covered) = look(&s, at, normal);
            assert!(!covered && way.dir.dot(iso()) > 0.85, "{at:?} {way:?}");
        }
        // And one on the far side, from that side.
        let (way, covered) = look(&s, [-20., 0., 0.], [-1., 0., 0.]);
        assert!(!covered && way.dir.x < -0.3 && way.dir.z > 0., "{way:?}");
    }

    #[test]
    fn a_place_shut_in_is_cut_open() {
        // A post in a closed box.
        let mut tris = block([-30.; 3], [30.; 3]);
        tris.extend(block([-26.; 3], [26.; 3]).into_iter().map(|[a, b, c]| [a, c, b]));
        tris.extend(block([-4., -4., -26.], [4., 4., 26.]));
        let s = Solid::new(tris.clone(), None);
        let (way, covered) = look(&s, [4., 0., -10.], [1., 0., 0.]);
        assert!(covered, "{way:?}");
        let (n, d) = way.cut.unwrap();
        let at = Vec3::new(4., 0., -10.);
        assert!(n.dot(at) < d && way.dir.x > 0.2, "{way:?}");
        assert!(!Solid::new(tris, way.cut).covers(at, at + way.dir * 150., 0.2), "{way:?}");
    }
}
