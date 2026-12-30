//! Thin sheet, flat and bent, gets its strength in the build: a round-12 riser of 3 mm aluminium,
//! 500 x 220 x 100 mm, had no answer at all (as a solid it needs 290,000 elements).

use ploceus_eval::{Model, evaluate};

fn value<'a>(m: &'a Model, start: &str) -> (f64, &'a str) {
    let c = m.checks.iter().find(|c| c.text.starts_with(start)).unwrap_or_else(|| panic!("no check {start}"));
    assert!(c.pass.is_some() && c.detail.contains("FEA: "), "{}", c.detail);
    let after = c.detail.split(" is ").nth(1).unwrap();
    (after.chars().take_while(|ch| ch.is_ascii_digit() || *ch == '.').collect::<String>().parse().unwrap(), &c.detail)
}

/// Peterson's stress concentration for a hole of 15 in a strip of 60 pulled along: 2.42 on what
/// the metal beside it carries, 3000 N / (45 x 1.5).
#[test]
fn a_hole_gathers_the_stress_it_does_by_the_book() {
    let m = evaluate(
        "design d \"strip\"\npart p material steel made: cut {\n  body = box(240, 60, 1.5)\n  hole = cut cylinder(d: 15, h: 10) at {z: -2}\n}\nfixed p.body.side(-x)\nload 3 kN on p.body.side(+x) toward +x\ncheck stress(p) <= 1 MPa\ncheck deflection(p) <= 1 mm\n",
    );
    let (s, d) = value(&m, "stress(p");
    assert!((s / 107.6 - 1.0).abs() < 0.08, "{d}");
}

/// A bracket bent from 2 mm: its upright bends evenly under the shelf's end load, 100 N x 178 mm
/// over a 300 x 2 section (89 MPa), more in the middle of its width, where it cannot curl.
#[test]
fn a_bent_bracket_of_sheet_is_answered_in_the_build() {
    let m = evaluate(
        "design e \"shelf bracket\"\npart b material steel made: sheet {\n  body = stroke([0, 200], [0, 0], [180, 0], w: 2, r: 5, h: 300)\n}\nfixed b.body.side(start)\nload 100 N on b.body.side(end) toward -y\ncheck deflection(b) <= 1 mm\ncheck stress(b) <= 1 MPa\n",
    );
    let (s, d) = value(&m, "stress(b");
    // (Most at the inside of its bend: a curved beam of inner radius 4 has 103 MPa there where nothing holds its width, and
    // a wide one that cannot curl 0.89 of that by von Mises in its middle. Two finer meshes give 99.7 and 99.8.)
    assert!((95.0..108.0).contains(&s), "{d}");
    // Upright and shelf in turn, as beams: M l2 / 2EI across at the corner's turn, and P l3 / 3EI.
    let i = 300.0 * 8.0 / 12.0;
    let hand = 100.0 * 178.0 * 178.0 * 198.0 / (200_000.0 * i) + 100.0 * 178.0f64.powi(3) / (3.0 * 200_000.0 * i);
    let (s, d) = value(&m, "deflection(b");
    // (Along both ways it moves, and stiffer for being wide.)
    assert!((0.9..1.15).contains(&(s / hand)), "{hand}: {d}");
}
