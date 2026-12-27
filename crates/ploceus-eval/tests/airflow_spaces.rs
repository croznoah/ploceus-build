//! Airflow beyond one box with small vents: spaces joined by inner openings (an air node each),
//! uncovered openings over 16 mm taken as vents, and the coarse CFD on request against the
//! network.

use ploceus_eval::{Model, evaluate};

fn check<'a>(m: &'a Model, start: &str) -> &'a ploceus_eval::CheckReport {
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
    assert!(ploceus_eval::estimates::kept(c), "{}", c.detail);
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
    assert!(c.pass.is_none() && c.detail.contains("only an estimate, so no pass: it keeps the limit"), "{}", c.detail);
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
    assert!(c.pass.is_none() && c.detail.contains("only an estimate, so no pass: it keeps the limit"), "{}", c.detail);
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

/// The wide pass fills round openings up to 48 mm, not more (a square closing reaches 40%
/// further along its diagonals: a 60 mm cut-out was taken as a vent), and a heated box whose
/// only opening is a big one has no flow through it (it used to report millions of kelvin).
#[test]
fn the_wide_pass_stops_at_48_mm_and_one_big_opening_alone_is_stagnant() {
    let lid = |d: f64, inlet: bool| {
        format!(
            "part shell material PLA {{\n  body = box(90, 90, h: 35)\n  void = shell 2\n  vent = cut hole(d: {d}) on body.top through wall\n{}}}\npart pcb reference {{\n  b = box(60, 60, h: 1.6) at {{z: 5}}\n}}\nheat 3 W in pcb\ncheck air_rise(shell) <= 200 K\n",
            if inlet { "  inlet = cut slot(25, 5) on body.side(-x) at {z: 6} through wall\n" } else { "" }
        )
    };
    let d46 = evaluate(&lid(46.0, true));
    let c = check(&d46, "air_rise(shell)");
    let i = c.detail.find("uncovered opening").unwrap_or_else(|| panic!("{}", c.detail));
    let area = num_after(&c.detail[i..], "uncovered opening");
    let want = std::f64::consts::PI / 4.0 * 46.0 * 46.0;
    assert!((area - want).abs() < 0.08 * want, "{area} vs {want}: {}", c.detail);
    for d in [52.0, 60.0] {
        let m = evaluate(&lid(d, true));
        let c = check(&m, "air_rise(shell)");
        assert!(c.pass.is_none() && c.detail.contains("holds no enclosed air"), "{d} mm: {}", c.detail);
    }
    let one = evaluate(&lid(40.0, false));
    let c = check(&one, "air_rise(shell)");
    // (Its heat has the walls to leave by: an answer, as for a shut box, and it says so.)
    assert!(c.pass.is_none() && c.detail.contains("only an estimate, so no pass: it keeps the limit") && c.detail.contains("no way for air to flow through") && c.detail.contains("taken as shut"), "{}", c.detail);
}

/// A heated bay whose only openings lead into the next bay (which has the vents to the room)
/// is not sealed: the network solves it with its neighbour, the air loops in through the low
/// inner opening and out through the high one.
#[test]
fn a_bay_open_only_to_its_neighbour_is_solved_with_it_not_as_sealed() {
    let src = "part case material PETG {\n  body = box(140, 70, h: 50)\n  void = shell 2.5\n  wall = add box(2.5, 68, h: 48) at {x: 20, y: 0, z: 1}\n  lowpass = cut slot(24, 5) on wall.side(+x) at {z: 8} through wall\n  highpass = cut slot(24, 5) on wall.side(+x) at {z: 40} through wall\n  inlet = cut slot(30, 5) on body.side(+x) at {z: 8} through wall\n  outlet = cut slot(30, 5) on body.side(+x) at {z: 42} through wall\n}\npart board reference {\n  pcb = box(50, 50, h: 2) at {x: -30, y: 0, z: 12}\n}\nambient 25 degC\nheat 3 W in board\ncheck air_rise(case) <= 400 K\ncheck airflow(case) >= 0.001 m3/h\n";
    let m = evaluate(src);
    let r = check(&m, "air_rise(case)");
    assert!(r.pass.is_none() && r.detail.contains("only an estimate, so no pass: it keeps the limit"), "{}", r.detail);
    assert!(r.detail.contains("one of 2 air spaces") && !r.detail.contains("sealed"), "{}", r.detail);
    let f = check(&m, "airflow(case)");
    assert!(f.detail.contains("0 opening(s) to the room and 2 into other spaces"), "{}", f.detail);
    // In low, out high: the low inner opening carries air into the heated (-x) bay.
    let segs: Vec<&str> = f.detail.split("; ").filter(|x| x.starts_with("inner opening")).collect();
    assert_eq!(segs.len(), 2, "{}", f.detail);
    let z = |s: &str| num_after(s.split(") carries").next().unwrap().rsplit(", ").next().unwrap(), "");
    let (low, high) = if z(segs[0]) < z(segs[1]) { (segs[0], segs[1]) } else { (segs[1], segs[0]) };
    assert!(low.contains("to the `case` space at (-") && high.contains("from the `case` space at (-"), "low: {low}\nhigh: {high}");
    let q = num_after(&f.detail, "airflow is");
    let inner = num_after(&f.detail, "carries");
    assert!(q > 0.0 && (inner - q).abs() <= 0.011 + 0.1 * q, "{inner} vs {q}");
}
