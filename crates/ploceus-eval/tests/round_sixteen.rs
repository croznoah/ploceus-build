//! What round 16's designs ran into: answers that were wrong without saying so.

use ploceus_eval::{Model, digest, evaluate};

fn told(src: &str) -> (Model, String) {
    let m = evaluate(src);
    let said = digest(&m, src, "t.weave") + &m.notes.iter().map(|n| format!("{n}\n")).collect::<String>() + &m.diags.iter().map(|d| format!("{} {} {:?}\n", d.code, d.message, d.fix)).collect::<String>();
    (m, said)
}

fn built(src: &str) -> (Model, String) {
    let (m, said) = told(src);
    assert_eq!(m.errors(), 0, "{said}");
    (m, said)
}

fn detail(src: &str, what: &str) -> String {
    let (m, said) = built(src);
    m.checks.iter().find(|c| c.text.contains(what)).unwrap_or_else(|| panic!("{said}")).detail.clone()
}

#[test]
fn a_sun_shield_warms_the_room_and_not_the_box_it_stands_round() {
    let design = |heat: &str| {
        format!(
            "part case material ASA {{\n  b = box(100, 60, h: 80)\n  room = cut box(94, 54, h: 74) at {{x: 0, y: 0, z: 3}}\n  low = cut box(40, 8, h: 4) at {{x: 0, y: 28, z: 10}}\n  high = cut box(40, 8, h: 4) at {{x: 0, y: 28, z: 65}}\n}}\npart board reference {{\n  b = box(60, 20, h: 2) at {{x: 0, y: 0, z: 30}}\n}}\npart shield material ASA {{\n  b = box(190, 150, h: 125)\n  room = cut box(184, 144, h: 135) at {{x: 0, y: 0, z: -13}}\n}}\nambient 25 degC\nheat 5 W in board\n{heat}\ncheck air_rise(case) <= 200\n"
        )
    };
    let inside = |s: &str| detail(&design(s), "air_rise");
    let (alone, shone, both) = (inside(""), inside("heat 20 W in shield"), inside("heat 3 W in case"));
    assert!(alone.contains("(5 W inside"), "{alone}");
    assert!(shone.contains("(5 W inside"), "{shone}");
    // Of the box's own heat the inner half of its walls' counts.
    assert!(both.contains("(6.5 W inside"), "{both}");
}

const CLAMPED: &str = "part base material MAT made: machined {\n  b = box(60, 30, h: 20)\n  taps = cut hole(M6 tap, depth: 15) on b.top at [{x: -20, y: 0}, {x: 20, y: 0}]\n}\npart lid material MAT made: machined {\n  b = box(60, 30, h: 8) at {x: 0, y: 0, z: 20}\n  holes = cut hole(M6 clearance) on b.top at [{x: -20, y: 0}, {x: 20, y: 0}] through\n}\nhardware M6x20 socket head screw x2 at lid.holes\nfixed base.b.bottom\nload 200 N on lid.b.top toward +z\n";

fn tension(material: &str, more: &str) -> (f64, String) {
    let d = detail(&format!("{}check assembly_safety(lid{more}) >= 1\n", CLAMPED.replace("MAT", material)), "assembly_safety");
    let at = d.find("tightened to ").unwrap_or_else(|| panic!("{d}")) + 13;
    (d[at..].split(' ').next().unwrap().replace(',', "").parse::<f64>().unwrap(), d)
}

#[test]
fn a_screw_in_plastic_is_tightened_gently() {
    let (plastic, said) = tension("PETG", "");
    assert!(plastic < 1000.0, "{said}");
}

#[test]
fn how_tight_a_screw_is_said_to_be_is_not_guessed() {
    let (_, given) = tension("al6082", ", tight: 3000 N");
    assert!(!given.contains("taken as tightened"), "{given}");
}

#[test]
fn a_screw_in_metal_is_not_taken_for_one_in_plastic() {
    let (metal, said) = tension("al6082", "");
    // An M6 screw between aluminium parts holds with some 4 kN by hand.
    assert!((3000.0..6000.0).contains(&metal), "{metal}");
    // What was not said is before the bracket, where the check's own line shows it.
    let line = said.split(" [").next().unwrap();
    assert!(line.contains("each screw taken as tightened to") && line.contains("tight:"), "{said}");
}

#[test]
fn a_force_can_act_off_the_face() {
    let safe = |load: &str| {
        let d = detail(&format!("part post material al6082 {{\n  foot = box(20, 20, h: 60)\n}}\nfixed post.foot.bottom\nload {load}\ncheck safety_factor(post) >= 1\n"), "safety_factor");
        let at = d.find(" is ").unwrap() + 4;
        d[at..].split(' ').next().unwrap().replace(',', "").parse::<f64>().unwrap_or_else(|_| panic!("{d}"))
    };
    let (near, far) = (safe("300 N on post.foot.top toward +x"), safe("300 N on post.foot.top height 60 mm toward +x"));
    // Twice as far from the foot, twice the bending there.
    assert!((1.7..2.3).contains(&(near / far)), "{near} {far}");
    let (m, said) = told("part post material al6082 {\n  foot = box(20, 20, h: 60)\n}\nfixed post.foot.bottom\ntorque 3 N*m on post.foot.top around +z height 60 mm\n");
    assert!(m.errors() == 1 && said.contains("does not take `height`"), "{said}");
}

#[test]
fn a_load_along_a_bore_says_it_pulls_on_the_wall() {
    let said = |on: &str| built(&format!("part seat material al6082 {{\n  b = box(40, 40, h: 20)\n  bore = cut cylinder(d: 20, h: 12) at {{x: 0, y: 0, z: 8}}\n}}\nfixed seat.b.bottom\nload 200 N on seat.bore.{on} toward -z\n")).1;
    assert!(said("side").contains("as a thread or glue pulls"), "{}", said("side"));
    assert!(!said("floor").contains("as a thread or glue pulls"));
}

#[test]
fn a_unit_after_a_sum_says_where_the_brackets_go() {
    let (m, said) = told("part post material al6082 {\n  foot = cylinder(d: 20, h: 60)\n}\nfixed post.foot.bottom\ntorque 6 / 4 N*m on post.foot.top around +z\n");
    assert!(m.errors() == 1 && said.contains("torque (a / b) N*m"), "{said}");
}

#[test]
fn a_tilt_can_be_none_or_the_other_way() {
    let top = |tilt: &str| {
        let (m, _) = built(&format!("param lean = {tilt} deg\npart a material PLA {{\n  b = box(60, 60, h: 5)\n  p = add cylinder(d: 6, h: 30) on b.top at {{x: 0, y: 0}} tilt lean toward +x\n}}\n"));
        let c = m.parts[0].mass_props().unwrap().centroid;
        c.x
    };
    let (none, one, other) = (top("0"), top("20"), top("-20"));
    assert!(none.abs() < 1e-9 && one > 0.05 && (one + other).abs() < 1e-6, "{none} {one} {other}");
    // A cone that stands free leans as anything does; one on a face says what to write.
    built("part a material PLA {\n  c = cone(d1: 30, d2: 10, h: 20) at {x: 0, y: 0, z: 0} tilt 20 toward +x\n}\n");
    let (_, said) = told("part a material PLA {\n  b = box(60, 60, h: 5)\n  c = add cone(d1: 30, d2: 10, h: 20) on b.top tilt 20 toward +x\n}\n");
    assert!(said.contains("E0906") && said.contains("along [0.5, 0, 1]"), "{said}");
}

#[test]
fn room_for_a_screws_own_head_is_no_thin_web() {
    let said = |x: f64| built(&format!("part a material PLA {{\n  b = box(40, 40, h: 20)\n  head = cut cylinder(d: 10, h: 12) at {{x: {x}, y: 0, z: 8}}\n  s = cut hole(M4 countersunk) on b.bottom at {{x: 0, y: 0}} through\n}}\n")).1;
    assert!(!said(0.0).contains("W0527"), "{}", said(0.0));
}

#[test]
fn a_designs_own_loads_stay_behind_when_another_uses_it() {
    let dir = std::env::temp_dir().join(format!("ploceus-r16-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("stool.weave"), "param seat = 30\npart top material PLA {\n  b = box(seat, seat, h: 5)\n}\nfixed top.b.bottom\nload 20 N on top.b.top toward -z\ncheck safety_factor(top) >= 2\naccept W0525 top \"no wall\"\n").unwrap();
    let src = "use \"stool.weave\"\npart jig material PLA {\n  b = box(seat, 10, h: 5)\n}\n";
    let m = ploceus_eval::evaluate_in(src, Some(&dir));
    std::fs::remove_dir_all(&dir).unwrap();
    assert_eq!(m.errors(), 0, "{:?}", m.diags.iter().map(|d| &d.message).collect::<Vec<_>>());
}

#[test]
fn a_nut_clause_on_an_eye_bolt_is_said_to_be_unread() {
    let (_, said) = built("part a material al6082 {\n  b = box(60, 60, h: 10)\n  h = cut hole(d: 12.5) on b.top through\n}\nhardware M12 eye bolt x1 at a.h nut: lock\n");
    assert!(said.contains("W0584") && said.contains("is not read on"), "{said}");
}

#[test]
fn a_slider_crank_has_its_angle_to_the_slide() {
    let (_, said) = built(
        "part base material PLA {\n  b = box(200, 40, h: 5) at {x: 60, y: 0, z: -5}\n}\npart crank material PLA {\n  b = slot(20, 8, h: 4) at {x: 10, y: 0, z: 1}\n}\npart rod material PLA {\n  b = slot(80, 8, h: 4) at {x: 60, y: 0, z: 6}\n}\npart ram material PLA {\n  b = box(20, 20, h: 4) at {x: 100, y: 0, z: 11}\n}\nassembly {\n  crank hinge +z at {x: 0, y: 0, z: 0} range [0, 360]\n  rod hinge +z at {x: 20, y: 0, z: 0} on crank\n  ram slide +x\n  rod hinge +z at {x: 100, y: 0, z: 0} on ram\n}\n",
    );
    // The rod leans at most asin(20 / 80) = 14.5 degrees off the slide: 75.5 at its worst.
    let at = said.find("worst transmission angle").unwrap_or_else(|| panic!("{said}"));
    assert!(said[at..].contains("75.5°") && !said[at..at + 200].contains("binds"), "{}", &said[at..at + 200]);
}

#[test]
fn heads_sunk_into_the_face_against_the_wall_are_said() {
    let said = |face: &str| built(&format!("mounted on wall\npart plate material PLA {{\n  b = box(60, 8, h: 40) at {{x: 0, y: -4, z: 0}}\n  s = cut hole(M4 countersunk) on b.side({face}) at [{{x: -20, z: 20}}, {{x: 20, z: 20}}] through\n}}\nrests plate.b.side(+y)\nfixed plate.s\nload 20 N on plate.b.top toward -z\n")).1;
    assert!(said("+y").contains("no screwdriver reaches them"), "{}", said("+y"));
    assert!(!said("-y").contains("no screwdriver reaches them"));
}

#[test]
fn a_seat_on_legs_is_not_asked_alone_whether_it_tips() {
    let src = "part leg material PLA {\n  b = box(20, 20, h: 100)\n}\npart seat material PLA {\n  b = box(80, 80, h: 5) at {x: 0, y: 0, z: 100}\n}\n";
    let alone = detail(&format!("{src}check tip_angle(seat) >= 1 deg\n"), "tip_angle");
    assert!(alone.contains("by itself") && alone.contains("tip_angle(leg, with: [seat])"), "{alone}");
    let whole = detail(&format!("{src}check tip_angle(leg, with: [seat]) >= 1 deg\n"), "tip_angle");
    assert!(!whole.contains("by itself"), "{whole}");
}

#[test]
fn a_gland_closes_its_hole_to_air() {
    let vents = |more: &str| {
        let d = detail(&format!("part case material ASA {{\n  b = box(100, 60, h: 80)\n  room = cut box(94, 54, h: 74) at {{x: 0, y: 0, z: 3}}\n  low = cut hole(PG9 pg cable gland) on b.bottom through wall\n  mid = cut box(8, 40, h: 4) at {{x: 48, y: 0, z: 15}}\n  high = cut box(8, 40, h: 4) at {{x: 48, y: 0, z: 65}}\n}}\npart board reference {{\n  b = box(60, 20, h: 2) at {{x: 0, y: 0, z: 30}}\n}}\n{more}\nambient 25 degC\nheat 5 W in board\ncheck air_rise(case) <= 200\n"), "air_rise");
        d.matches("mm²").count()
    };
    assert_eq!(vents("") - vents("hardware PG9 pg cable gland x1 at case.low"), 1);
}

#[test]
fn a_bending_check_can_leave_out_what_is_too_fine() {
    let src = "part clip material PETG print: -y {\n  arm = box(60, 10, h: 3)\n  grip = cut box(1, 12, h: 0.6) at [for i in 0..5: {x: 15 + 2*i, y: 0, z: 2.6}]\n}\nfixed clip.arm.side(-x)\nload 3 N on clip.arm.side(+x) toward -z\n";
    let d = detail(&format!("{src}check flex_strain(clip, ignore: [grip]) <= 0.05\n"), "flex_strain");
    assert!(d.contains("solved without `grip`"), "{d}");
}

#[test]
fn a_smooth_run_is_not_judged_as_a_loop_of_its_own() {
    // Waves along the top of a board: closed up by themselves they would cross, in the board they do not.
    let (m, _) = built("part a material PLA {\n  w = polygon([-52, 0], [68, 0], [68, 14], spline([61, 9], [51, 8], [41, 14], [34, 17], [27, 14], [17, 8], [7, 14], [0, 17], [-7, 14], [-17, 8], [-27, 14], [-34, 17], [-41, 14], [-47, 9]), [-52, 8], h: 3)\n}\n");
    let v = m.parts[0].mass_props().unwrap().volume;
    assert!((3.0 * 120.0 * 10.0..3.0 * 120.0 * 14.0).contains(&v), "{v}");
    // A shape of its own still may not cross itself.
    let (_, said) = told("part a material PLA {\n  w = spline([0, 0], [20, 20], [20, 0], [0, 20], h: 3)\n}\n");
    assert!(said.contains("E0573") && said.contains("crosses itself"), "{said}");
}
