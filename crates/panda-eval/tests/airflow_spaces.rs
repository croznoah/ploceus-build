//! Airflow beyond one box with small vents: spaces joined by inner openings (an air node each),
//! uncovered openings over 16 mm taken as vents, and the coarse CFD on request against the
//! network.

use panda_eval::{Model, evaluate};

fn check<'a>(m: &'a Model, start: &str) -> &'a panda_eval::CheckReport {
    m.checks.iter().find(|c| c.text.starts_with(start)).unwrap_or_else(|| panic!("no check `{start}` in {:?}", m.checks.iter().map(|c| &c.text).collect::<Vec<_>>()))
}
fn num_after(s: &str, key: &str) -> f64 {
    let i = s.find(key).unwrap_or_else(|| panic!("no `{key}` in {s}")) + key.len();
    let w: String = s[i..].trim_start().chars().take_while(|c| c.is_ascii_digit() || matches!(c, '.' | '-' | 'e')).collect();
    w.parse().unwrap_or_else(|_| panic!("no number after `{key}` in {s}"))
}

const BAYS: &str = "part case material PETG {\n  body = box(120, 60, h: 40)\n  void = shell 2.5\n  wall = add box(2.5, 58, h: 38) at {x: 0, y: 0, z: 1}\n  pass = cut slot(20, 6) on wall.side(+x) at {z: 20} through wall\n  low = cut slot(20, 4) on body.side(-x) at {z: 8} through wall\n  high = cut slot(20, 4) on body.side(+x) at {z: 32} through wall\n}\npart board reference {\n  pcb = box(30, 40, h: 2) at {x: -30, y: 0, z: 10}\n}\nambient 25 degC\nheat 2 W in board\ncheck air_rise(case) <= 80 K\ncheck airflow(case) >= 0.001 m3/h\n";

#[test]
fn two_bays_through_an_inner_wall_are_two_air_nodes() {
    let m = evaluate(BAYS);
    assert_eq!(m.errors(), 0, "{:#?}", m.diags);
    let c = check(&m, "air_rise(case)");
    assert!(c.pass.is_some(), "{}", c.detail);
    // The heated bay is the one answered; the air goes in low on the left, through the inner
    // wall's opening, out high on the right.
    assert!(c.detail.contains("2 W inside") && c.detail.contains("one of 2 air spaces"), "{}", c.detail);
    let inner = num_after(&c.detail, "carries");
    let q = num_after(&check(&m, "airflow(case)").detail, "airflow is");
    assert!(inner > 0.0 && (inner - q).abs() <= 0.011 + 0.1 * q, "inner {inner} vs through {q}: {}", c.detail);
    assert!(c.detail.contains("inner opening 1") && c.detail.contains("from the `case` space at (-"), "{}", c.detail);
    // Shut the inner opening: the right bay no longer exchanges with the left, the left's one
    // low vent alone cannot carry the heat out (stagnant or far warmer).
    let shut = evaluate(&BAYS.replace("  pass = cut slot(20, 6) on wall.side(+x) at {z: 20} through wall\n", ""));
    let d = &check(&shut, "air_rise(case)").detail;
    assert!(!d.contains("one of 2 air spaces"), "{d}");
}

const TRAY: &str = "part tray material PETG {\n  body = box(80, 60, h: 40)\n  void = shell 2.5\n  top = cut hole(d: 30) on body.top at {x: 20} through wall\n  low = cut slot(20, 4) on body.side(-x) at {z: 8} through wall\n}\npart board reference {\n  pcb = box(30, 30, h: 2) at {x: 0, y: 0, z: 10}\n}\nambient 25 degC\nheat 2 W in board\ncheck air_rise(tray) <= 60 K\ncheck airflow(tray) >= 0.001 m3/h\n";

#[test]
fn an_uncovered_opening_over_16_mm_is_a_vent() {
    let m = evaluate(TRAY);
    let c = check(&m, "airflow(tray)");
    assert_eq!(c.pass, Some(true), "{}", c.detail);
    assert!(c.detail.contains("uncovered opening") && c.detail.contains("over 16 mm across"), "{}", c.detail);
    // Its area is the 30 mm hole's, within the grid.
    let i = c.detail.find("uncovered opening").unwrap();
    let area = num_after(&c.detail[i..], "uncovered opening");
    assert!((area - 706.9).abs() < 0.12 * 706.9, "{area}: {}", c.detail);
    // The small slot is still an ordinary opening.
    assert!(c.detail.contains("opening 6") || c.detail.contains("opening 7") || c.detail.contains("opening 8"), "{}", c.detail);
    // A wide-open tray (no lid at all) is still open, not an enclosure.
    let open = evaluate(&TRAY.replace("void = shell 2.5", "void = shell body.top 2.5").replace("  top = cut hole(d: 30) on body.top at {x: 20} through wall\n", ""));
    assert!(check(&open, "airflow(tray)").detail.contains("holds no enclosed air"), "{}", check(&open, "airflow(tray)").detail);
}

#[test]
fn the_coarse_cfd_agrees_with_the_network_on_a_box_and_finds_dead_air() {
    let src = "part case material PETG {\n  body = box(80, 60, h: 40)\n  void = shell 2.5\n  low = cut slot(20, 4) on body.side(-x) at {z: 8} through wall\n  high = cut slot(20, 4) on body.side(+x) at {z: 32} through wall\n}\npart board reference {\n  pcb = box(50, 40, h: 2) at {x: 0, y: 0, z: 10}\n}\nambient 25 degC\nheat 2 W in board\ncheck airflow(case) >= 0.001 m3/h\ncheck airflow(case, cfd: true) >= 0.001 m3/h\n";
    let m = evaluate(src);
    let net = num_after(&check(&m, "airflow(case) >=").detail, "airflow is");
    let c = check(&m, "airflow(case, cfd");
    assert_eq!(c.pass, Some(true), "{}", c.detail);
    let q = num_after(&c.detail, "airflow is");
    assert!((q - net).abs() < 0.15 * net, "CFD {q} vs network {net}: {}", c.detail);
    assert!(c.detail.contains("coarse CFD on request") && c.detail.contains("one-node network") && c.detail.contains("dead air"), "{}", c.detail);
    // Both openings at one end: the far end of the box is dead air.
    let short = evaluate(&src.replace("high = cut slot(20, 4) on body.side(+x) at {z: 32}", "high = cut slot(20, 4) on body.side(-x) at {z: 32}"));
    let d = &check(&short, "airflow(case, cfd").detail;
    assert!(d.contains("the biggest pocket"), "{d}");
    let at = num_after(d, "ml around (");
    assert!(at > 0.0, "the dead pocket is at the far (+x) end: {d}");
}
