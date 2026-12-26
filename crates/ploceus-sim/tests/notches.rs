//! What a part with a notch is judged by, against bars that were broken.
//!
//! Printed PLA (Ahmed and Susmel 2018) and ABS (Ng and Susmel 2020), 25 mm wide and 4 mm thick, with
//! notches of 0.05 to 3 mm radius cut into them, pulled from both ends or bent over 50 mm. The numbers
//! are the mean of all they broke of a kind. See docs/material-sources.md.
//!
//! Pulled, a bar breaks where its judged stress comes to the plastic's strength. Bent, it holds more:
//! these plastics take 1.5 to 2 times their strength in bending, notched or not, which no check counts on.

use ploceus_sim::fea::*;
use ploceus_sim::tetmesh::{P3, prism_surface};

const PLA: (f64, f64) = (42.9, 9.2);
const ABS: (f64, f64) = (23.0, 8.2);

/// A bar along x, `wide` by `thick`, with a notch down to `left` in the middle: from both sides, or
/// from below alone. Of radius `r`, or a V of 60 degrees.
fn bar(wide: f64, left: f64, r: f64, thick: f64, both: bool) -> (Vec<P3>, Vec<[u32; 3]>) {
    let (half, deep) = (30.0, if both { (wide - left) / 2.0 } else { wide - left });
    let notch: Vec<[f64; 2]> = if r == 0.0 {
        let w = deep * 30f64.to_radians().tan();
        vec![[-w, 0.0], [0.0, deep], [w, 0.0]]
    } else {
        let n = 24;
        let round = (0..=n).map(|k| std::f64::consts::PI * (1.0 - k as f64 / n as f64)).map(|a| [r * a.cos(), deep - r + r * a.sin()]);
        [[-r, 0.0]].into_iter().chain(round).chain([[r, 0.0]]).collect()
    };
    let mut poly = vec![[-half, 0.0]];
    poly.extend(notch.iter().copied());
    poly.extend([[half, 0.0], [half, wide]]);
    if both {
        poly.extend(notch.iter().rev().map(|p| [p[0], wide - p[1]]));
    }
    poly.push([-half, wide]);
    poly.dedup();
    prism_surface(&poly, 0.0, thick)
}

fn judged(what: &str, (v, t): (Vec<P3>, Vec<[u32; 3]>), depth: f64, push: P3) -> f64 {
    let end = |x: f64| (0..t.len()).filter(|&i| t[i].iter().all(|&k| v[k as usize][0] == x)).map(|i| i as u32).collect::<Vec<_>>();
    let (held, pushed) = (end(-30.0), end(30.0));
    let p = FeaProblem {
        material: Elastic::isotropic(3000.0, 0.35, 0.0),
        supports: vec![Support::fixed("end", held)],
        loads: vec![Load::force("other end", pushed, push)],
        options: FeaOptions { adaptive: true, carries: Some(depth), ..Default::default() },
        vertices: v,
        triangles: t,
    };
    let r = solve(&p).unwrap();
    assert!(r.converged, "{what}: {:?}", r.notes);
    r.max_von_mises_away_from_sharp_edges.unwrap_or(r.max_von_mises).value.max(r.max_principal.value)
}

/// What each bar was judged to break at, over what it broke at.
fn over(pulled: bool, bars: &[((f64, f64), f64, f64, f64)]) -> Vec<f64> {
    bars.iter()
        .map(|&((strength, depth), r, left, broke)| {
            let what = format!("{} radius {r}", if pulled { "pulled" } else { "bent" });
            // (Bent over 50 mm: half the push, 25 mm from the notch, and so 30 mm here.)
            let push = if pulled { [1000.0, 0.0, 0.0] } else { [0.0, 500.0 * 25.0 / 30.0, 0.0] };
            let s = judged(&what, bar(24.9, left, r, 4.0 + 0.2 * (strength > 30.0) as u8 as f64, pulled), depth, push);
            let share = 1000.0 * strength / s / broke;
            eprintln!("{what}, {strength} MPa: judged {s:.1}, breaks at {:.0} N and broke at {broke}: {share:.2}", 1000.0 * strength / s);
            share
        })
        .collect()
}

#[test]
fn a_pulled_bar_breaks_where_it_is_judged_to() {
    let got = over(true, &[(PLA, 0.0, 16.5, 2724.0), (PLA, 0.5, 15.35, 2946.0), (PLA, 1.0, 15.25, 3261.0), (PLA, 3.0, 15.15, 3144.0), (ABS, 0.5, 15.2, 1213.0), (ABS, 3.0, 15.1, 1422.0)]);
    assert!(got.iter().all(|s| (0.65..1.15).contains(s)), "{got:.2?}");
}

#[test]
fn a_bent_bar_is_judged_on_the_safe_side_the_same_for_every_notch() {
    let got = over(false, &[(PLA, 0.0, 15.3, 914.0), (PLA, 1.0, 15.0, 928.0), (PLA, 3.0, 15.05, 979.0), (ABS, 0.0, 15.17, 449.0), (ABS, 1.0, 15.03, 498.0)]);
    assert!(got.iter().all(|s| (0.5..0.75).contains(s)), "{got:.2?}");
}

/// What breaks by a tenth of a millimetre, as acrylic, breaks at a sharp notch when the notch is as bad
/// as a crack: K = 1.136 s √(π a) for two of a third of the width (Tada), and K / √(π L) over 2 L of depth.
#[test]
fn a_sharp_notch_in_what_is_brittle_is_judged_as_a_crack() {
    let (wide, left, thick) = (24.9, 16.6, 4.2);
    let k = 1.136 * 1000.0 / (wide * thick) * (std::f64::consts::PI * (wide - left) / 2.0).sqrt();
    for depth in [0.2, 1.0] {
        let want = k / (std::f64::consts::PI * depth / 2.0).sqrt();
        let got = judged("brittle", bar(wide, left, 0.0, thick, true), depth, [1000.0, 0.0, 0.0]);
        eprintln!("{depth} mm: {got:.1} MPa, a crack {want:.1}");
        assert!((0.9..1.3).contains(&(got / want)), "{got} vs {want}");
    }
}
