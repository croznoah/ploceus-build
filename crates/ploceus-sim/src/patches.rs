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
//! What presses or pulls straight on is not limited so: shut in from all sides, metal takes more than it does at yield.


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

/// The most that goes sideways through one.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Sheared {
    /// As von Mises stress, MPa.
    pub value: f64,
    /// The middle of it.
    pub at: P3,
    pub stress: [f64; 6],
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

/// The most that goes sideways through any of the flat ones of these spots. None where there is no flat one: round a pin what
/// goes sideways at one place presses at another.
pub(crate) fn sheared(spots: &[Spot]) -> Option<Sheared> {
    let mut of: std::collections::BTreeMap<usize, Vec<&Spot>> = Default::default();
    spots.iter().for_each(|s| of.entry(s.of).or_default().push(s));
    of.values().filter_map(|s| one(s)).reduce(|a, b| if b.value > a.value { b } else { a })
}

fn one(spots: &[&Spot]) -> Option<Sheared> {
    let n = spots[0].n;
    let area: f64 = spots.iter().map(|s| s.area).sum();
    if area <= 0.0 || spots.iter().any(|s| dot(s.n, n) < 0.9999) {
        return None;
    }
    let at: P3 = std::array::from_fn(|k| spots.iter().map(|s| s.area * s.at[k]).sum::<f64>() / area);
    let sum: P3 = std::array::from_fn(|k| spots.iter().map(|s| s.push[k]).sum());
    let side: P3 = std::array::from_fn(|k| sum[k] - dot(sum, n) * n[k]);
    let (pushed, some) = (norm(side), cross(n, if n[0].abs() < 0.6 { [1.0, 0.0, 0.0] } else { [0.0, 1.0, 0.0] }));
    let way = if pushed > 0.0 { side.map(|x| x / pushed) } else { some.map(|x| x / norm(some)) };
    let off = cross(n, way);
    // (The worst place to turn about lies square to where it is pushed.)
    let flat: Vec<([f64; 2], f64)> = spots.iter().filter(|s| s.area > 0.0).map(|s| { let d = sub(s.at, at); ([dot(d, way), dot(d, off)], s.area) }).collect();
    let round = (flat.iter().map(|(p, a)| a * (p[0] * p[0] + p[1] * p[1])).sum::<f64>() / area).sqrt();
    let turn: f64 = spots.iter().map(|s| dot(n, cross(sub(s.at, at), s.push))).sum();
    let about = |t: f64| (turn + t * pushed).abs() / flat.iter().map(|(p, a)| a * (p[0] * p[0] + (p[1] - t) * (p[1] - t)).sqrt()).sum::<f64>().max(1e-12);
    const PLACES: [f64; 10] = [0.1, 0.25, 0.4, 0.6, 0.8, 1.0, 1.4, 2.0, 3.0, 6.0];
    let shear = PLACES.iter().flat_map(|t| [*t, -*t]).chain([0.0]).map(|t| about(t * round)).fold(pushed / area, f64::max);
    let stress = |i: usize, j: usize| shear * (way[i] * n[j] + way[j] * n[i]);
    Some(Sheared { value: 3f64.sqrt() * shear, at, stress: [stress(0, 0), stress(1, 1), stress(2, 2), stress(1, 2), stress(0, 2), stress(0, 1)] })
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
        let of = |s: &[Spot]| sheared(s).unwrap().value / 3f64.sqrt();
        assert!((of(&spot(5.0, 4.0, [0.0, 2000.0, 0.0], 0.0)) - 100.0).abs() < 1e-6);
        assert!((of(&spot(10.0, 10.0, [0.0; 3], 38_260.0)) - 100.0).abs() < 0.2);
        // (What pulls straight off it is no shear.)
        assert!(of(&spot(5.0, 4.0, [0.0, 0.0, 9000.0], 0.0)) < 1e-9);
        // (A strip pushed across at a quarter of its length from the middle turns about a place on its other half: of a line that is worth
        // (sqrt(2) - 1) of its whole length at the very end of it, and less far in more.)
        let strip = |off: f64| of(&spot(100.0, 1.0, [0.0, 1000.0, 0.0], 1000.0 * off)) / 10.0;
        assert!((strip(50.0) * (2f64.sqrt() - 1.0) - 1.0).abs() < 0.03, "{}", strip(50.0));
        assert!((strip(25.0) - 1.0 / (1.25f64.sqrt() - 0.5)).abs() < 0.05, "{}", strip(25.0));
    }

    /// Two that do not touch are each of their own, and a round one is none of these.
    #[test]
    fn each_spot_is_judged_by_itself() {
        let mut two = spot(5.0, 4.0, [0.0, 2000.0, 0.0], 0.0);
        two.extend(spot(50.0, 40.0, [0.0, 2000.0, 0.0], 0.0).into_iter().map(|s| Spot { of: 1, ..s }));
        assert!((sheared(&two).unwrap().value / 3f64.sqrt() - 100.0).abs() < 1e-6);
        two.iter_mut().filter(|s| s.of == 0 && s.at[0] > 0.0).for_each(|s| s.n = [0.6, 0.0, 0.8]);
        assert!((sheared(&two).unwrap().value / 3f64.sqrt() - 1.0).abs() < 1e-6);
        let nodes = [[1u32, 2], [5, 6], [2, 3], [3, 9], [6, 7]];
        assert_eq!(together(5, |i| &nodes[i]), [0, 1, 0, 0, 1]);
    }
}
