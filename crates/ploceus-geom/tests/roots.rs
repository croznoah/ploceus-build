//! `real_roots` finds every real root of polynomials built from known roots (including
//! close pairs, roots at zero and wide brackets), to round-off, and fast.

use ploceus_geom::real_roots;

/// Coefficients (lowest power first) of k * prod (x - r).
fn from_roots(rs: &[f64], k: f64) -> Vec<f64> {
    let mut c = vec![k];
    for &r in rs {
        let mut n = vec![0.0; c.len() + 1];
        for (i, &a) in c.iter().enumerate() {
            n[i + 1] += a;
            n[i] -= a * r;
        }
        c = n;
    }
    c
}

#[test]
fn roots_of_known_polynomials() {
    let mut seed = 0x2545_f491_4f6c_dd1du64;
    let mut rnd = || {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed >> 11) as f64 / (1u64 << 53) as f64
    };
    let mut cases: Vec<Vec<f64>> = vec![vec![-1.0, 0.0, 1.0], vec![1e-3, 2e-3, 5.0], vec![-30.0, -29.99, 0.0, 12.0], vec![0.25], vec![-2.0, 3.0, 7.0, 7.5]];
    for _ in 0..400 {
        let n = 1 + (rnd() * 4.0) as usize;
        let mut rs: Vec<f64> = (0..n).map(|_| (rnd() - 0.5) * 40.0).collect();
        rs.sort_by(f64::total_cmp);
        rs.dedup_by(|a, b| (*a - *b).abs() < 1e-3);
        cases.push(rs);
    }
    let t = std::time::Instant::now();
    for rs in &cases {
        for k in [1.0, -3.5, 1e-4] {
            let c = from_roots(rs, k);
            let got = real_roots(&c, -100.0, 100.0);
            assert_eq!(got.len(), rs.len(), "roots {rs:?} k {k}: got {got:?}");
            for (g, r) in got.iter().zip(rs) {
                assert!((g - r).abs() < 1e-9 * (1.0 + r.abs()), "roots {rs:?}: got {got:?}");
            }
        }
    }
    eprintln!("{} polynomials in {:?}", cases.len() * 3, t.elapsed());
}

#[test]
fn quartic_with_no_real_roots_and_a_double_root() {
    // (x^2 + 1)(x^2 + 4): none.
    assert!(real_roots(&[4.0, 0.0, 5.0, 0.0, 1.0], -10.0, 10.0).is_empty());
    // (x - 2)^2 (x + 1): the double root sits at a turning point; found once or twice, at 2.
    let r = real_roots(&from_roots(&[2.0, 2.0, -1.0], 1.0), -10.0, 10.0);
    assert!((r[0] + 1.0).abs() < 1e-12);
    assert!(r[1..].iter().all(|x| (x - 2.0).abs() < 1e-6), "{r:?}");
}

/// Where a cylinder of 44 mm grazes the round of a mug's handle two crossings meet in one, and
/// round-off decides whether there are two roots or none: whatever it says, the root found
/// is there, not a step of any length from it (it was 0.8 mm off).
#[test]
fn a_root_where_two_meet_stays_where_they_meet() {
    let c = [1971738.036115182, -235903.23086239176, 9864.371795980855, -168.0, 1.0];
    let near = [23.031_233_513_758, 60.968_766_486_242];
    for k in -40..=40 {
        let mut c = c;
        c[0] += k as f64 * 2.4e-10;
        for r in real_roots(&c, -2e6, 2e6) {
            assert!(near.iter().any(|n| (r - n).abs() < 1e-5), "{r} is no root (c0 {:+} steps)", k);
        }
    }
}
