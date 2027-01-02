//! What goes sideways through a flat spot a part is held, pressed or glued at, as a whole.
//!
//! Beside the edge of such a spot the stress has no end, and as far in as the spot is wide it says nothing. Of a small one that
//! left nothing of what goes through it: a block held on 10 by 10 mm of its top and of its bottom was pushed sideways with
//! 40 kN and passed at 1.14, with 1.5 times what shears its steel off all over those spots.
//!
//! What lies right under the spot can carry no more than it takes in shear on each mm2, however that is shared out. Were it to
//! turn about any one place, or to go straight on, that is the most that holds it back (the upper bound of a limit load: Chen,
//! Limit Analysis and Soil Plasticity, for a footing pushed sideways and twisted). So what is asked of it, about the
//! worst such place, over what the shear of all of it gives about that, is the least the mean shear there counts for.
//!
//! Of one that is not flat (a boss held at its end and its sides, a place on a round bar) it is the same of the flat cut through
//! the part from rim to rim: all that is held goes through that. Its area is what the spot's faces come to as vectors, whatever
//! their shape is between.
//!
//! What presses or pulls straight on does not limit metal so: shut in from all sides, it takes more than it does at yield. What
//! breaks, or comes apart between its layers or along its grain, does so at the mean of what pulls it there, or sooner.

type P3 = [f64; 3];

/// A place on such a spot.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Spot {
    /// Which of them it is on.
    pub of: usize,
    pub at: P3,
    /// Out of the face.
    pub n: P3,
    /// How much of the face it stands for, mm2, and what goes through there, N.
    pub area: f64,
    pub push: P3,
}

/// What goes through one, at the most.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Sheared {
    /// As von Mises stress, MPa.
    pub value: f64,
    /// The middle of it.
    pub at: P3,
    pub stress: [f64; 6],
    /// With what pulls straight on, as a mean.
    pub torn: [f64; 6],
}

/// Which of `n` things hang together by the nodes they have in common: for each the first of those it hangs together with.
pub(crate) fn together<'a>(n: usize, nodes: impl Fn(usize) -> &'a [u32]) -> Vec<usize> {
    let mut to: Vec<usize> = (0..n).collect();
    fn first(to: &mut [usize], mut i: usize) -> usize {
        while to[i] != i {
            to[i] = to[to[i]];
            i = to[i];
        }
        i
    }
    let mut at: std::collections::HashMap<u32, usize> = Default::default();
    for i in 0..n {
        for &v in nodes(i) {
            let o = *at.entry(v).or_insert(i);
            let (a, b) = (first(&mut to, i), first(&mut to, o));
            to[a.max(b)] = a.min(b);
        }
    }
    (0..n).map(|i| first(&mut to, i)).collect()
}

/// What goes through each of these spots as a whole. `rims`: of those that are not flat, where they end, a stretch each. (None of one
/// that goes round: round a pin what goes sideways at one place presses at another. Nor of a pocket: what is in it stands against its walls.)
pub(crate) fn sheared(spots: &[Spot], rims: &[(usize, [P3; 2])]) -> Vec<Sheared> {
    let mut of: std::collections::BTreeMap<usize, (Vec<&Spot>, Vec<[P3; 2]>)> = Default::default();
    spots.iter().for_each(|s| of.entry(s.of).or_default().0.push(s));
    rims.iter().for_each(|r| of.entry(r.0).or_default().1.push(r.1));
    of.values().filter(|s| !s.0.is_empty()).filter_map(|s| one(&s.0, &s.1)).collect()
}

/// How far spots of a flat one may face apart.
const FLAT: f64 = 0.9999;
/// A cut that is less of the spot than this goes round something.
const ROUND: f64 = 0.02;
/// What the walls up from a cut to a rim that is not flat take, over their shear: those ahead of it are pushed against, at
/// (2 + pi) k as a flat punch is, those behind it let go.
const WALLS: f64 = 2.6;

/// Which way the cut through a spot from rim to rim faces, how large it is, and how far along that its rim is at the least.
/// None where there is none.
pub(crate) fn cut(spots: &[&Spot], rim: &[[P3; 2]]) -> Option<(P3, f64, f64)> {
    let all: f64 = spots.iter().map(|s| s.area).sum();
    let sum: P3 = std::array::from_fn(|k| spots.iter().map(|s| s.area * s.n[k]).sum());
    let area = norm(sum);
    if area <= ROUND * all || all <= 0.0 {
        return None;
    }
    let first = spots[0].n;
    if spots.iter().all(|s| dot(s.n, first) >= FLAT) {
        return Some((first, all, dot(spots[0].at, first)));
    }
    let n = sum.map(|x| x / area);
    let low = rim.iter().flatten().map(|p| dot(*p, n)).fold(f64::INFINITY, f64::min);
    // (Facets of a round face are a hair off it.)
    let deep = spots.iter().filter(|s| s.area > 0.0).map(|s| dot(s.at, n)).fold(f64::INFINITY, f64::min);
    (low.is_finite() && deep >= low - 0.01 * area.sqrt()).then_some((n, area, low))
}

fn one(spots: &[&Spot], rim: &[[P3; 2]]) -> Option<Sheared> {
    let (n, area, low) = cut(spots, rim)?;
    let flat = spots.iter().all(|s| dot(s.n, spots[0].n) >= FLAT);
    // (Each place on the spot over the cut, by how much of that it covers.)
    let mut covers: Vec<(P3, f64)> = spots.iter().filter(|s| s.area > 0.0).map(|s| (s.at, if flat { s.area } else { s.area * dot(s.n, n) })).collect();
    let at: P3 = std::array::from_fn(|k| covers.iter().map(|c| c.1 * c.0[k]).sum::<f64>() / area);
    let at = if flat { at } else { let up = dot(at, n) - low; std::array::from_fn(|k| at[k] - up * n[k]) };
    let sum: P3 = std::array::from_fn(|k| spots.iter().map(|s| s.push[k]).sum());
    if !flat {
        covers.extend(rim.iter().map(|[a, b]| {
            let (mid, along) = (std::array::from_fn(|k| 0.5 * (a[k] + b[k])), sub(*b, *a));
            let up = dot(along, n);
            (mid, WALLS * (dot(mid, n) - low) * (dot(along, along) - up * up).max(0.0).sqrt())
        }));
    }
    let area: f64 = covers.iter().map(|c| c.1).sum();
    let side: P3 = std::array::from_fn(|k| sum[k] - dot(sum, n) * n[k]);
    let (pushed, some) = (norm(side), cross(n, if n[0].abs() < 0.6 { [1.0, 0.0, 0.0] } else { [0.0, 1.0, 0.0] }));
    let way = if pushed > 0.0 { side.map(|x| x / pushed) } else { some.map(|x| x / norm(some)) };
    let off = cross(n, way);
    // (The worst place to turn about lies square to where it is pushed.)
    let over: Vec<([f64; 2], f64)> = covers.iter().map(|(p, a)| { let d = sub(*p, at); ([dot(d, way), dot(d, off)], *a) }).collect();
    let round = (over.iter().map(|(p, a)| a * (p[0] * p[0] + p[1] * p[1])).sum::<f64>() / area).max(0.0).sqrt();
    let turn: f64 = spots.iter().map(|s| dot(n, cross(sub(s.at, at), s.push))).sum();
    let about = |t: f64| (turn + t * pushed).abs() / over.iter().map(|(p, a)| a * (p[0] * p[0] + (p[1] - t) * (p[1] - t)).sqrt()).sum::<f64>().max(1e-12);
    const PLACES: [f64; 10] = [0.1, 0.25, 0.4, 0.6, 0.8, 1.0, 1.4, 2.0, 3.0, 6.0];
    let shear = PLACES.iter().flat_map(|t| [*t, -*t]).chain([0.0]).map(|t| about(t * round)).fold(pushed / area, f64::max);
    let pull = dot(sum, n).max(0.0) / area;
    let of = |pull: f64| {
        let t = |i: usize, j: usize| shear * (way[i] * n[j] + way[j] * n[i]) + pull * n[i] * n[j];
        [t(0, 0), t(1, 1), t(2, 2), t(1, 2), t(0, 2), t(0, 1)]
    };
    Some(Sheared { value: 3f64.sqrt() * shear, at, stress: of(0.0), torn: of(pull) })
}

fn dot(a: P3, b: P3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn sub(a: P3, b: P3) -> P3 {
    std::array::from_fn(|k| a[k] - b[k])
}

fn norm(a: P3) -> f64 {
    dot(a, a).sqrt()
}

fn cross(a: P3, b: P3) -> P3 {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A spot `a` by `b` in small squares, with `push` shared out over it and as much more the one way as the other at its two ends that it twists by `turn`.
    fn spot(a: f64, b: f64, push: P3, turn: f64) -> Vec<Spot> {
        const N: usize = 40;
        let n = (N * N) as f64;
        let at = |i: usize| -> P3 { [a * ((i % N) as f64 + 0.5) / N as f64 - 0.5 * a, b * ((i / N) as f64 + 0.5) / N as f64 - 0.5 * b, 7.0] };
        let round: f64 = (0..N * N).map(|i| at(i)[0].powi(2) + at(i)[1].powi(2)).sum();
        (0..N * N).map(|i| {
            let p = at(i);
            let t = turn / round;
            Spot { of: 0, at: p, n: [0.0, 0.0, 1.0], area: a * b / n, push: [push[0] / n - t * p[1], push[1] / n + t * p[0], push[2] / n] }
        }).collect()
    }

    /// Against what is known of them by hand: a square gives at 0.3826 a^3 k turned, and all of it at once pushed.
    #[test]
    fn a_small_spot_carries_what_its_area_shears() {
        let of = |s: &[Spot]| sheared(s, &[])[0].value / 3f64.sqrt();
        assert!((of(&spot(5.0, 4.0, [0.0, 2000.0, 0.0], 0.0)) - 100.0).abs() < 1e-6);
        assert!((of(&spot(10.0, 10.0, [0.0; 3], 38_260.0)) - 100.0).abs() < 0.2);
        // (What pulls straight off it is no shear.)
        assert!(of(&spot(5.0, 4.0, [0.0, 0.0, 9000.0], 0.0)) < 1e-9);
        assert!((sheared(&spot(5.0, 4.0, [0.0, 0.0, 9000.0], 0.0), &[])[0].torn[2] - 450.0).abs() < 1e-6);
        // (A strip pushed across at a quarter of its length from the middle turns about a place on its other half: of a line that is worth
        // (sqrt(2) - 1) of its whole length at the very end of it, and less far in more.)
        let strip = |off: f64| of(&spot(100.0, 1.0, [0.0, 1000.0, 0.0], 1000.0 * off)) / 10.0;
        assert!((strip(50.0) * (2f64.sqrt() - 1.0) - 1.0).abs() < 0.03, "{}", strip(50.0));
        assert!((strip(25.0) - 1.0 / (1.25f64.sqrt() - 0.5)).abs() < 0.05, "{}", strip(25.0));
    }

    /// A boss `a` by `a` and `h` high, held all over but at its foot; `pushed` at its top, and `deep`: a pocket of the same size.
    fn boss(a: f64, h: f64, pushed: P3, deep: bool) -> (Vec<Spot>, Vec<(usize, [P3; 2])>) {
        const N: usize = 20;
        let up = if deep { -1.0 } else { 1.0 };
        let mut spots = spot(a, a, pushed, 0.0);
        spots.iter_mut().for_each(|s| s.at[2] = up * h);
        let corner = |k: usize| -> P3 { let (x, y) = [(-0.5, -0.5), (0.5, -0.5), (0.5, 0.5), (-0.5, 0.5)][k % 4]; [a * x, a * y, 0.0] };
        for k in 0..4 {
            let (p, q) = (corner(k), corner(k + 1));
            for i in 0..N * N {
                let (u, v) = (((i % N) as f64 + 0.5) / N as f64, ((i / N) as f64 + 0.5) / N as f64);
                let at = [p[0] + u * (q[0] - p[0]), p[1] + u * (q[1] - p[1]), up * v * h];
                let out = [(p[0] + q[0]) / a, (p[1] + q[1]) / a, 0.0].map(|x| up * x);
                spots.push(Spot { of: 0, at, n: out, area: a * h / (N * N) as f64, push: [0.0; 3] });
            }
        }
        (spots, (0..4).map(|k| (0, [corner(k), corner(k + 1)])).collect())
    }

    /// A boss held at its end and its sides passes all of that on through its foot, whatever its faces are; what is in a pocket does not.
    #[test]
    fn a_boss_carries_what_its_foot_shears() {
        let (spots, rim) = boss(20.0, 5.0, [0.0, 80_000.0, 0.0], false);
        let got = sheared(&spots, &rim);
        assert!(got.len() == 1 && (got[0].value / 3f64.sqrt() - 200.0).abs() < 1e-6 && got[0].at[2].abs() < 1e-9, "{got:?}");
        let (spots, rim) = boss(20.0, 5.0, [0.0, 80_000.0, 0.0], true);
        assert!(sheared(&spots, &rim).is_empty());
        // (Nor what goes all round: with no end of its own it has no cut.)
        let (spots, _) = boss(20.0, 5.0, [0.0, 80_000.0, 0.0], false);
        let sides: Vec<Spot> = spots.into_iter().filter(|s| s.n[2] == 0.0).collect();
        assert!(sheared(&sides, &rim).is_empty());
        // A place of 10 by 10 on a bar of 80, pushed along that: its cut, and a little for how round it is.
        let (r, n) = (40.0f64, 40);
        let on = |x: f64, z: f64| -> P3 { [x, -(r * r - x * x).sqrt(), z] };
        let mut spots = Vec::new();
        for i in 0..n * n {
            let (x, z) = (10.0 * ((i % n) as f64 + 0.5) / n as f64 - 5.0, 10.0 * ((i / n) as f64 + 0.5) / n as f64);
            let out = on(x, 0.0).map(|v| v / r);
            spots.push(Spot { of: 0, at: on(x, z), n: out, area: 100.0 / (n * n) as f64 / -out[1], push: [0.0, 0.0, 20_000.0 / (n * n) as f64] });
        }
        let x = |i: usize| 10.0 * i as f64 / n as f64 - 5.0;
        let rim: Vec<(usize, [P3; 2])> = (0..n).flat_map(|i| [0.0, 10.0].map(|z| (0, [on(x(i), z), on(x(i + 1), z)]))).chain([-5.0, 5.0].map(|x| (0, [on(x, 0.0), on(x, 10.0)]))).collect();
        let got = sheared(&spots, &rim);
        assert!(got.len() == 1 && (170.0..200.0).contains(&(got[0].value / 3f64.sqrt())), "{got:?}");
    }

    /// Two that do not touch are each of their own, and a round one is none of these.
    #[test]
    fn each_spot_is_judged_by_itself() {
        let mut two = spot(5.0, 4.0, [0.0, 2000.0, 0.0], 0.0);
        two.extend(spot(50.0, 40.0, [0.0, 2000.0, 0.0], 0.0).into_iter().map(|s| Spot { of: 1, ..s }));
        let most = |s: &[Spot]| sheared(s, &[]).iter().map(|s| s.value).fold(0.0, f64::max) / 3f64.sqrt();
        assert!((most(&two) - 100.0).abs() < 1e-6);
        two.iter_mut().filter(|s| s.of == 0 && s.at[0] > 0.0).for_each(|s| s.n = [0.6, 0.0, 0.8]);
        assert!((most(&two) - 1.0).abs() < 1e-6);
        let nodes = [[1u32, 2], [5, 6], [2, 3], [3, 9], [6, 7]];
        assert_eq!(together(5, |i| &nodes[i]), [0, 1, 0, 0, 1]);
    }
}
