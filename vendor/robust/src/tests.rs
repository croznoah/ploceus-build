//! (Ploceus fork: the in-circle tests of upstream, and the integer path against upstream's stages.)
//! Test fixtures are from the Staged Geometric Predicates (2001) paper by Aleksandar Nanevski et al
// Fixtures copied from https://github.com/mourner/robust-predicates/tree/main/test/fixtures
// Original location: https://www.cs.cmu.edu/afs/cs/project/pscico/pscico/src/arithmetic/compiler1/test/

use super::{incircle, incircle_upstream, Coord};

#[cfg(not(feature = "no_std"))]
use std::fs::File;
#[cfg(not(feature = "no_std"))]
use std::io::{self, Read};

#[cfg(not(feature = "no_std"))]
fn filename_to_string(s: &str) -> io::Result<String> {
    let mut file = File::open(s)?;
    let mut s = String::new();
    file.read_to_string(&mut s)?;
    Ok(s)
}

#[cfg(not(feature = "no_std"))]
fn results_by_line(s: &str) -> Vec<Vec<f64>> {
    s.lines()
        .map(|line| {
            line.split_whitespace()
                .skip(1)
                .map(|foo| foo.parse::<f64>().unwrap())
                .collect()
        })
        .collect()
}

#[cfg(not(feature = "no_std"))]
#[test]
fn test_incircle_fixtures() {
    let f = filename_to_string("fixtures/incircle.txt").unwrap();
    let fixtures = results_by_line(&f);
    fixtures.iter().enumerate().for_each(|(idx, fixture)| {
        let ax = fixture[0];
        let ay = fixture[1];
        let bx = fixture[2];
        let by = fixture[3];
        let cx = fixture[4];
        let cy = fixture[5];
        let dx = fixture[6];
        let dy = fixture[7];
        let sign = fixture[8];
        let c1 = Coord { x: ax, y: ay };
        let c2 = Coord { x: bx, y: by };
        let c3 = Coord { x: cx, y: cy };
        let c4 = Coord { x: dx, y: dy };
        let res = incircle(c1, c2, c3, c4);
        assert!(
            res.signum() == sign.signum(),
            "Line {line}: Result sign ({result}) and fixture sign ({sign}) should match
            \nCoord 1: {c1:?}\nCoord 2: {c2:?}\nCoord 3: {c3:?}\nCoord 4: {c4:?}",
            line = idx + 1,
            result = res,
            sign = sign,
            c1 = c1,
            c2 = c2,
            c3 = c3,
            c4 = c4
        );
    })
}

#[test]
fn test_incircle() {
    let from = Coord { x: -1f64, y: -1.0 };
    let to = Coord { x: 1f64, y: 1.0 };
    let p_left = Coord {
        x: -f64::MIN_POSITIVE,
        y: f64::MIN_POSITIVE,
    };
    let p_right = Coord {
        x: f64::MIN_POSITIVE,
        y: -f64::MIN_POSITIVE,
    };
    let p_query = Coord { x: 2.0, y: 2.0 };

    assert!(incircle(from, p_left, to, p_query) > 0.0);
    assert!(incircle(from, to, p_right, p_query) > 0.0);
}

#[test]
fn test_issue48_a() {
    let pa = Coord {
        x: 2.1045541600524288e-15,
        y: -1.0000000000000016,
    };
    let pb = Coord {
        x: 1.000000000000005,
        y: -3.350874324301223e-16,
    };
    let pc = Coord {
        x: 7.553997323229233e-15,
        y: 0.9999999999999958,
    };
    let pd = Coord {
        x: -0.9999999999999922,
        y: -7.073397829693697e-15,
    };
    // the (incorrect) result from the previous version of exactpred.rs
    assert!(incircle(pa, pb, pc, pd) != 1.9217716744382023e-16f64);
    // the result predicates.c gives (upstream's stages), and its sign from the integer path
    assert!(incircle_upstream(pa, pb, pc, pd) == -8.0140565430358e-30f64);
    assert!(incircle(pa, pb, pc, pd) == -1.0);
}

#[test]
fn test_issue48_b() {
    let pa = Coord {
        x: 9.128561612013288e-15,
        y: -1.0000000000000029,
    };
    let pb = Coord {
        x: 1.0000000000000044,
        y: -5.451395142523081e-15,
    };
    let pc = Coord {
        x: 3.851214418148064e-15,
        y: 0.9999999999999961,
    };
    let pd = Coord {
        x: -0.9999999999999946,
        y: -6.6797960341085084e-15,
    };
    // the (incorrect) result from the previous version of exactpred.rs
    assert!(incircle(pa, pb, pc, pd) != -1.1074731814540733e-16);
    // the result predicates.c gives (upstream's stages), and its sign from the integer path
    assert!(incircle_upstream(pa, pb, pc, pd) == 7.226864249343135e-30);
    assert!(incircle(pa, pb, pc, pd) == 1.0);
}

// ---- The integer path (`exact.rs`) against upstream's adaptive stages ----

/// A small generator, the same on every run.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    /// In [0, 1).
    fn unit(&mut self) -> f64 {
        (self.next() >> 11) as f64 / (1u64 << 53) as f64
    }
    fn range(&mut self, lo: f64, hi: f64) -> f64 {
        lo + (hi - lo) * self.unit()
    }
    fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }
}

fn sign(x: f64) -> i32 {
    if x > 0.0 {
        1
    } else if x < 0.0 {
        -1
    } else {
        0
    }
}

/// Both answers agree in sign on these four points, in all 24 orders. Returns the sign in
/// the order given, and whether the integer path answered.
fn agree(p: [(f64, f64); 4]) -> (i32, bool) {
    let c = |k: usize| Coord { x: p[k].0, y: p[k].1 };
    let mut first = None;
    let mut by_integers = false;
    for a in 0..4 {
        for b in 0..4 {
            for cc in 0..4 {
                for d in 0..4 {
                    if a == b || a == cc || a == d || b == cc || b == d || cc == d {
                        continue;
                    }
                    let (new, old) = (incircle(c(a), c(b), c(cc), c(d)), incircle_upstream(c(a), c(b), c(cc), c(d)));
                    assert_eq!(sign(new), sign(old), "points {:?} in order {a}{b}{cc}{d}: {new} against upstream's {old}", p);
                    by_integers |= super::exact::incircle_sign(&[p[a].0, p[a].1, p[b].0, p[b].1, p[cc].0, p[cc].1, p[d].0, p[d].1]).is_some();
                    first.get_or_insert(sign(new));
                }
            }
        }
    }
    (first.unwrap(), by_integers)
}

#[test]
fn grid_cells_are_cocircular() {
    let mut r = Rng(0x9e3779b97f4a7c15);
    for _ in 0..20_000 {
        // Rows and columns as a mesher lays them: an origin plus steps, scaled.
        let (lo, step, scale) = (r.range(-50.0, 50.0), r.range(1e-3, 3.0), r.range(0.05, 40.0));
        let (lo2, step2, scale2) = (r.range(-50.0, 50.0), r.range(1e-3, 3.0), r.range(0.05, 40.0));
        let (i, j) = (r.below(200) as f64, r.below(200) as f64);
        let (x0, x1) = ((lo + step * i) * scale, (lo + step * (i + 1.0)) * scale);
        let (y0, y1) = ((lo2 + step2 * j) * scale2, (lo2 + step2 * (j + 1.0)) * scale2);
        let (s, ints) = agree([(x0, y0), (x1, y0), (x1, y1), (x0, y1)]);
        assert_eq!(s, 0);
        assert!(ints);
    }
}

#[test]
fn points_sampled_on_one_circle() {
    let mut r = Rng(0x2545f4914f6cdd1d);
    let (mut zero, mut other, mut ints) = (0, 0, 0);
    for _ in 0..20_000 {
        let (cx, cy, rad) = (r.range(-80.0, 80.0), r.range(-80.0, 80.0), r.range(0.2, 60.0));
        let n = 8 + r.below(120);
        let at = |k: u64| {
            let t = std::f64::consts::TAU * k as f64 / n as f64;
            (cx + rad * t.cos(), cy + rad * t.sin())
        };
        let mut ks = [r.below(n), r.below(n), r.below(n), r.below(n)];
        ks.sort_unstable();
        if ks[0] == ks[1] || ks[1] == ks[2] || ks[2] == ks[3] {
            continue;
        }
        let (s, i) = agree([at(ks[0]), at(ks[1]), at(ks[2]), at(ks[3])]);
        if s == 0 { zero += 1 } else { other += 1 }
        ints += i as usize;
    }
    // Rounded onto the circle they are almost never exactly on it: the hard case.
    assert!(other > 1000 && ints > 1000, "{zero} zero, {other} not, {ints} by integers");
}

#[test]
fn exactly_cocircular_and_a_unit_off() {
    let mut r = Rng(0xda942042e4dd58b5);
    // Integer points on a circle about the origin: (±a, ±b) and (±b, ±a).
    for _ in 0..5_000 {
        let (a, b) = (1.0 + r.below(1 << 20) as f64, 1.0 + r.below(1 << 20) as f64);
        let all = [(a, b), (-a, b), (-a, -b), (a, -b), (b, a), (-b, a), (-b, -a), (b, -a)];
        let mut ks = [r.below(8) as usize, r.below(8) as usize, r.below(8) as usize, r.below(8) as usize];
        ks.sort_unstable();
        if ks[0] == ks[1] || ks[1] == ks[2] || ks[2] == ks[3] || a == b {
            continue;
        }
        // Scaled by a power of two and moved by whole numbers: still exactly on one circle.
        let scale = (2.0f64).powi(r.below(40) as i32 - 30);
        let (ox, oy) = (r.below(1 << 10) as f64, r.below(1 << 10) as f64);
        let p = |k: usize| ((all[ks[k]].0 + ox) * scale, (all[ks[k]].1 + oy) * scale);
        let pts = [p(0), p(1), p(2), p(3)];
        assert_eq!(agree(pts).0, 0, "{pts:?}");
        // One coordinate moved by its last binary digit: no longer on it.
        let mut off = pts;
        let k = r.below(4) as usize;
        off[k].0 = f64::from_bits(off[k].0.to_bits() + 1);
        assert_ne!(agree(off).0, 0, "{off:?}");
    }
}

#[test]
fn random_points_and_wide_ranges() {
    let mut r = Rng(0xbf58476d1ce4e5b9);
    let (mut ints, mut fell_back) = (0, 0);
    for round in 0..40_000 {
        // Magnitudes from far apart (the 512-bit path, and past it the fallback) to alike.
        let spread = [0, 6, 20, 45, 90][round % 5];
        let coord = |r: &mut Rng| {
            let e = r.below(spread + 1) as i32 - spread as i32 / 2;
            let x = r.range(-1.0, 1.0) * (2.0f64).powi(e);
            // Now and then a short number, or zero.
            match r.below(10) {
                0 => 0.0,
                1 => (x * 64.0).round() / 64.0,
                _ => x,
            }
        };
        let mut p = [(0.0, 0.0); 4];
        for q in p.iter_mut() {
            *q = (coord(&mut r), coord(&mut r));
        }
        // Half of them nearly degenerate: the fourth point put on the circle of the others, to rounding.
        if round % 2 == 0 {
            let (a, b, c) = (p[0], p[1], p[2]);
            let d = 2.0 * (a.0 * (b.1 - c.1) + b.0 * (c.1 - a.1) + c.0 * (a.1 - b.1));
            if d != 0.0 {
                let ux = ((a.0 * a.0 + a.1 * a.1) * (b.1 - c.1) + (b.0 * b.0 + b.1 * b.1) * (c.1 - a.1) + (c.0 * c.0 + c.1 * c.1) * (a.1 - b.1)) / d;
                let uy = ((a.0 * a.0 + a.1 * a.1) * (c.0 - b.0) + (b.0 * b.0 + b.1 * b.1) * (a.0 - c.0) + (c.0 * c.0 + c.1 * c.1) * (b.0 - a.0)) / d;
                let rad = (a.0 - ux).hypot(a.1 - uy);
                let t = r.range(0.0, std::f64::consts::TAU);
                let q = (ux + rad * t.cos(), uy + rad * t.sin());
                if q.0.is_finite() && q.1.is_finite() {
                    p[3] = q;
                }
            }
        }
        let (_, i) = agree(p);
        if i { ints += 1 } else { fell_back += 1 }
    }
    assert!(ints > 10_000 && fell_back > 1_000, "{ints} by integers, {fell_back} left to the adaptive stages");
}

#[test]
fn both_integer_widths_are_used() {
    // Differences below 2^62 units: the 256-bit sum. A coordinate near zero beside large ones: 512 bits.
    let near = [1.5, 2.25, 3.75, 2.25, 3.75, 4.5, 1.5, 4.5];
    assert_eq!(super::exact::incircle_sign(&near), Some(0.0));
    let wide = [1e-9, 7.0, 3.0, 1e-11, 5.0, 9.0, 2.0, 2.0];
    let s = super::exact::incircle_sign(&wide).expect("within 125 binary digits");
    let c = |k: usize| Coord { x: wide[2 * k], y: wide[2 * k + 1] };
    assert_eq!(sign(s), sign(incircle_upstream(c(0), c(1), c(2), c(3))));
    // Too far apart for either: left to upstream's stages.
    assert_eq!(super::exact::incircle_sign(&[1e-30, 1.0, 2.0, 3.0, 1e12, 5.0, 6.0, 7.0]), None);
    assert_eq!(super::exact::incircle_sign(&[f64::NAN, 1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0]), None);
    assert_eq!(super::exact::incircle_sign(&[0.0; 8]), Some(0.0));
}
