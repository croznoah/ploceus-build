//! `check one_way(pawl, wheel)`.
use ploceus_eval::{CheckReport, evaluate};

const SAW: &str = "[24, 30][j] * cos(i * 30), [24, 30][j] * sin(i * 30)";
const NOSE: &str = "[0.3, 25.4], [0.3, 30.4], [30, 43], [36, 33]";

fn design(teeth: &str, per: usize, pivot: (f64, f64), arm: &str, line: &str, more: &str) -> String {
    let (x, z) = pivot;
    format!(
        "design t\npart wheel material PETG print: -y {{\n  body = polygon([for i in 0..11, j in 1..{per}: [{teeth}]], h: 8) at {{x: 0, y: 0, z: 0}} along -y\n}}\npart pawl material PETG print: -y {{\n  boss = cylinder(d: 12, h: 8) at {{x: {x}, y: 0, z: {z}}} along -y\n  arm = add polygon({arm}, h: 8) at {{x: 0, y: 0, z: 0}} along -y\n}}\nassembly {{\n  wheel hinge -y at {{x: 0, z: 0}} continuous\n  pawl hinge -y at {{x: {x}, z: {z}}} {line}\n}}\ncheck one_way(pawl, wheel{more})\n"
    )
}

fn check(src: &str) -> CheckReport {
    let m = evaluate(src);
    assert!(m.diags.iter().all(|d| d.severity != ploceus_lang::Severity::Error), "{:?}", m.diags);
    m.checks[0].clone()
}

#[test]
fn a_ratchet_runs_free_one_way_and_holds_the_other() {
    let c = check(&design(SAW, 2, (34.0, 38.0), NOSE, "range [-12, 0]", ""));
    assert_eq!(c.pass, Some(true), "{}", c.detail);
    for t in ["runs free turning about -y", "held turning about +y by 12 teeth", "slipping back 30° at most", "the load pulls `pawl` in", "its own weight drops it in"] {
        assert!(c.detail.contains(t), "no `{t}` in {}", c.detail);
    }
    // Asked for by the way it should turn.
    assert_eq!(check(&design(SAW, 2, (34.0, 38.0), NOSE, "range [-12, 0]", ", free: -y")).pass, Some(true));
    let c = check(&design(SAW, 2, (34.0, 38.0), NOSE, "range [-12, 0]", ", free: +y"));
    assert!(c.pass == Some(false) && c.detail.contains("the wrong way round"), "{}", c.detail);
}

/// The line it writes for the pawl, put in the design, runs clear of the wheel.
#[test]
fn the_steps_it_writes_lift_the_pawl_over_every_tooth() {
    let c = check(&design(SAW, 2, (34.0, 38.0), NOSE, "range [-12, 0]", ""));
    let at = c.detail.find("follows wheel steps").expect("a line for the pawl");
    let line = &c.detail[at..at + c.detail[at..].find('`').expect("its end")];
    let m = evaluate(&design(SAW, 2, (34.0, 38.0), NOSE, line, ""));
    assert!(m.diags.iter().all(|d| d.severity != ploceus_lang::Severity::Error && d.code != "W0570"), "{line}: {:?}", m.diags);
    assert!(m.notes.iter().any(|n| n.text.contains("following in steps") && n.text.contains("hits nothing")), "{:?}", m.notes);
}

#[test]
fn what_is_no_ratchet_is_said_to_be_none() {
    // Teeth that slope both ways.
    let c = check(&design("[24, 30][j] * cos(i * 30 + j * 15), [24, 30][j] * sin(i * 30 + j * 15)", 2, (34.0, 38.0), "[4, 25.6], [4, 30.4], [30, 43], [36, 33]", "range [-12, 0]", ""));
    assert!(c.pass == Some(false) && c.detail.contains("turns both ways"), "{}", c.detail);
    // A pivot under the line of the push: the tooth throws the pawl out, or only rubbing keeps it.
    let c = check(&design(SAW, 2, (42.0, 14.0), "[0.1, 25.2], [0.1, 34], [36, 34], [47, 16], [38, 12], [26, 28], [5, 31], [3, 25.4]", "range [-12, 12]", ""));
    assert!(c.pass == Some(false) && c.detail.contains("pushes `pawl` out"), "{}", c.detail);
    let c = check(&design(SAW, 2, (42.0, 24.0), "[0.1, 25.2], [0.1, 34], [36, 34], [47, 26], [38, 20], [26, 28], [5, 31], [3, 25.4]", "range [-12, 12]", ""));
    assert!(c.pass == Some(false) && c.detail.contains("only friction"), "{}", c.detail);
    // Out of reach.
    let c = check(&design(SAW, 2, (34.0, 60.0), "[0.1, 45], [0.1, 50], [30, 65], [36, 55]", "range [-12, 12]", ""));
    assert!(c.pass.is_none() && c.detail.contains("does not reach the teeth"), "{}", c.detail);
}

/// One tooth short: it slips back twice as far there.
#[test]
fn a_missing_tooth_is_found() {
    let r = "[24, if i == 7 then 24.1 else 30][j]";
    let c = check(&design(&format!("{r} * cos(i * 30), {r} * sin(i * 30)"), 2, (34.0, 38.0), NOSE, "range [-12, 0]", ""));
    assert!(c.detail.contains("11 teeth") && c.detail.contains("slipping back 60° at most") && c.detail.contains("uneven") && !c.detail.contains("follows wheel"), "{}", c.detail);
}

/// The pawl carried round inside a ring that stands still: said of the hub that turns.
#[test]
fn a_pawl_carried_round_in_a_ring() {
    let c = check("design t\npart ring material PETG fixed {\n  body = cylinder(d: 90, h: 8) at {x: 0, y: 0, z: 0}\n  teeth = cut polygon([for i in 0..14, j in 1..2: [[34, 40][j] * cos(i * 24), [34, 40][j] * sin(i * 24)]], h: 8) at {x: 0, y: 0, z: 0}\n}\npart hub material PETG { body = cylinder(d: 20, h: 6) at {x: 0, y: 0, z: 0} }\npart pawl material PETG {\n  boss = cylinder(d: 8, h: 8) at {x: -22, y: 16, z: 0}\n  arm = add polygon([[-4.4, 34.6], [-4.8, 38.2], [-7.5, 36.4], [-24, 19.5], [-20, 13]], h: 8) at {x: 0, y: 0, z: 0}\n}\nassembly {\n  hub hinge +z at {x: 0, y: 0} continuous\n  pawl hinge +z at {x: -22, y: 16} on hub range [-10, 0]\n}\ncheck one_way(pawl, ring, free: +z)\n");
    assert_eq!(c.pass, Some(true), "{}", c.detail);
    assert!(c.detail.contains("`hub` runs free turning about +z") && c.detail.contains("only a spring"), "{}", c.detail);
}

#[test]
fn it_says_what_it_needs() {
    let part = "part a material PLA { b = box(9, 9, h: 5) }\npart w material PLA { b = cylinder(d: 20, h: 5) at {x: 30, y: 0, z: 0} }\n";
    let c = check(&format!("design t\n{part}check one_way(a, w)\n"));
    assert!(c.pass.is_none() && c.detail.contains("`a` has no hinge"), "{}", c.detail);
    let c = check(&format!("design t\n{part}assembly {{\n  a hinge +y at {{x: 0, z: 0}} range [0, 20]\n  w hinge +z at {{x: 30, y: 0}} continuous\n}}\ncheck one_way(a, w)\n"));
    assert!(c.pass.is_none() && c.detail.contains("not parallel"), "{}", c.detail);
}
