//! Heat put on faces, and faces held at a temperature, are where the design says and nowhere else: against
//! exact answers for a slab and a tube, that read up to 44 °C too cool while they went by the box round the faces.

use ploceus_eval::{CheckReport, evaluate};

fn checks(src: &str) -> Vec<CheckReport> {
    let m = evaluate(src);
    assert_eq!(m.errors(), 0, "{:?}", m.diags.iter().map(|d| &d.message).collect::<Vec<_>>());
    m.checks.clone()
}

/// The temperature a check found, and how far off it says that may be, °C.
fn found(c: &CheckReport) -> (f64, f64) {
    let number = |after: &str| c.detail.split(after).nth(1).unwrap_or_else(|| panic!("no `{after}` in {}", c.detail)).chars().take_while(|x| x.is_ascii_digit() || *x == '.').collect::<String>().parse::<f64>().unwrap();
    (number("temperature is "), number("(good to "))
}

fn is(c: &CheckReport, exact: f64) {
    let (t, off) = found(c);
    assert!((t - exact).abs() <= off && off < 0.06 * (exact - 20.0) + 0.4, "{t} for {exact}, said to be good to {off}: {}", c.detail);
}

/// A tube of 40 mm outside and 10 inside, 30 long, of 20 W/m/K, with 150 W put in `on` and 20 °C held `held`.
fn tube(on: &str, held: &str) -> CheckReport {
    let src = format!("material warm from al6061 {{ conductivity: 20 W/m/K, emissivity: 0.02 }}\npart p material warm {{\n  t = tube(od: 40, id: 10, h: 30)\n}}\nambient 20 degC\nheat 150 W {on}\nheat 20 degC on {held}\ncheck temperature(p) <= 500 degC\n");
    checks(&src).remove(0)
}

#[test]
fn watts_on_a_flat_face_go_in_at_the_face() {
    // (q L / k: 1.25 W/mm² through 10 mm of 0.167 W/mm/K.)
    let c = checks("part p material al6061 {\n  s = box(40, 40, h: 10)\n}\nambient 20 degC\nheat 20 degC on p.s.bottom\nheat 2000 W on p.s.top\ncheck temperature(p) <= 93 degC\n").remove(0);
    is(&c, 94.85);
    assert_eq!(c.pass, Some(false), "{}", c.detail);
}

#[test]
fn watts_on_a_round_face_go_in_at_that_face() {
    // (P ln(ro / ri) / (2 π k L), less up to a degree that the air takes.)
    let exact = 20.0 + 150.0 * 4f64.ln() / (2.0 * std::f64::consts::PI * 0.02 * 30.0);
    is(&tube("on p.t.outside", "p.t.bore"), exact - 0.5);
    is(&tube("on p.t.bore", "p.t.outside"), exact - 0.5);
}

#[test]
fn a_round_face_held_holds_nothing_within_it() {
    // (Heat made all through it: hottest at the bore, which was held as well.)
    let (ro, ri) = (20.0f64, 5.0f64);
    let g = 150.0 / (std::f64::consts::PI * (ro * ro - ri * ri) * 30.0);
    let exact = 20.0 + g * (ro * ro - ri * ri) / 0.08 - g * ri * ri * (ro / ri).ln() / 0.04;
    is(&tube("in p", "p.t.outside"), exact);
}

#[test]
fn a_thin_round_wall_is_not_said_to_be_known_better_than_it_is() {
    // Half a ring of 1.5 mm between two blocks: 64.5 °C where it meets the cool one, by triangles on its true outline.
    let c = checks("material hot from al6061 { conductivity: 20000 W/m/K }\nmaterial warm from al6061 { conductivity: 1000 W/m/K }\npart a material hot {\n  ring = tube(od: 27, id: 24, h: 10)\n  gap = cut box(40, 20, h: 10) at {x: 0, y: -10, z: 0}\n  heater = add box(25, 25, h: 10) at {x: 17.5, y: -12.5, z: 0}\n}\npart b material warm {\n  blk = box(25, 25, h: 10) at {x: -17.5, y: -12.5, z: 0}\n}\nambient 20 degC\ncontact 0.001 K/W between a, b\nheat 100 degC on a.heater.side(-y)\nheat 20 degC on b.blk.side(-y)\ncheck temperature(b) <= 62 degC\n").remove(0);
    let (t, off) = found(&c);
    assert!(c.pass.is_none() && (t - 64.5).abs() < off, "{t}, said to be good to {off}: {}", c.detail);
}

#[test]
fn a_case_that_fails_for_sure_is_not_hidden_by_one_that_is_open() {
    let _one = ploceus_eval::sim::fea::test_turn();
    // (Friction gives 400 N: 1.33 of 300 N, 1.45 of 275.)
    let src = |cases: [(&str, f64); 2]| {
        let of = |(n, f): (&str, f64)| format!("loadcase {n} {{\n  load 1000 N on block.a.top toward -z\n  load {f} N on block.a.side(-x) toward +x\n}}\n");
        format!("part base material al6061 {{\n  b = box(60, 40, h: 15)\n}}\npart block material al6061 {{\n  a = box(30, 20, h: 6) at {{x: 0, y: 0, z: 15}}\n}}\nfixed base.b.bottom\n{}{}check assembly_safety(block) >= 1.5\n", of(cases[0]), of(cases[1]))
    };
    let c = checks(&src([("near", 275.0), ("slides", 300.0)])).remove(0);
    assert!(c.pass == Some(false) && c.detail.contains("in case slides"), "{}", c.detail);
}

#[test]
fn a_thin_box_with_round_edges_is_still_answered() {
    // (Eight cells to its round walls are more than there is room for: it was "not proven" at 14 °C to spare.)
    let c = checks(include_str!("../../../examples/vented_enclosure.weave"));
    let of = |what: &str| c.iter().find(|c| c.text.starts_with(what)).unwrap_or_else(|| panic!("no {what}")).pass;
    assert_eq!((of("temperature(board"), of("keeps_shape(case")), (Some(true), Some(false)));
}

/// Heat on a stretch of a face: as warm as an own calculation in the plane says (a grid of 0.25 mm: 37.1 °C with 50 W on the
/// middle 10 mm of a bar of 60 held at 20 °C by its ends; 63.2 with it on one end and 13 mm of the bottom held at 20).
#[test]
fn heat_goes_into_a_stretch_of_a_face_alone() {
    let of = |lines: &str| {
        let m = ploceus_eval::evaluate(&format!("part p material al6061 {{\n  b = box(60, 20, h: 20) at {{x: 0, y: 0, z: 0}}\n}}\nambient 20 degC\n{lines}\ncheck temperature(p) <= 100 degC\n"));
        assert_eq!(m.errors(), 0, "{:?}", m.diags.iter().map(|d| &d.message).collect::<Vec<_>>());
        let d = m.checks[0].detail.clone();
        (d.split("temperature is ").nth(1).and_then(|t| t.split(' ').next()).and_then(|t| t.parse::<f64>().ok()).unwrap_or_else(|| panic!("{d}")), d)
    };
    let ends = "heat 20 degC on p.b.side(-x)\nheat 20 degC on p.b.side(+x)\n";
    let (middle, said) = of(&format!("{ends}heat 50 W on p.b.top within x -5..5"));
    assert!((middle - 37.1).abs() < 0.7 && said.contains("within x -5..5"), "{said}");
    let (whole, _) = of(&format!("{ends}heat 50 W on p.b.top"));
    assert!(whole < middle - 5.0, "{whole} {middle}");
    let (held, said) = of("heat 50 W on p.b.side(+x)\nheat 20 degC on p.b.bottom within x -30..-17");
    assert!((held - 63.2).abs() < 1.3, "{said}");
}

#[test]
fn a_stretch_with_nothing_of_the_face_is_said() {
    let said = |line: &str| {
        let m = ploceus_eval::evaluate(&format!("part p material al6061 {{\n  b = box(60, 20, h: 20) at {{x: 0, y: 0, z: 0}}\n}}\n{line}\n"));
        m.diags.iter().find(|d| d.code == "E0670").map(|d| d.message.clone()).unwrap_or_else(|| panic!("{line}: {:?}", m.diags.iter().map(|d| &d.message).collect::<Vec<_>>()))
    };
    assert!(said("heat 5 W on p.b.top within x 50..60").contains("nothing of `p.b.top` is within x 50..60"));
    assert!(said("heat 5 W in p within x 0..10").contains("goes `on`"));
}

/// A side of an outline is named by its number, and by the way it faces: loads took both, heat only the number.
#[test]
fn heat_goes_into_the_side_of_an_outline_that_faces_a_way() {
    let of = |on: &str, held: &str| {
        let m = ploceus_eval::evaluate(&format!("part sink material al6061 {{\n  body = polygon([0,0], [60,0], [60,20], [0,20], h: 40)\n}}\nheat 100 W on sink.body.{on}\nheat 25 degC on sink.body.{held}\ncheck temperature(sink) <= 200 degC\n"));
        assert_eq!(m.errors(), 0, "{:?}", m.diags.iter().map(|d| &d.message).collect::<Vec<_>>());
        m.checks[0].detail.clone()
    };
    assert_eq!(of("side(-x)", "side(+x)").replace("side(-x)", "side(4)").replace("side(+x)", "side(2)"), of("side(4)", "side(2)"));
}

/// Of two pads one is level with a block beside it, and one face with that. Heat went into the other alone, and a beam held at 90 °C
/// by both was 11 °C too cool. With the block a millimetre lower each pad has a face of its own, and it is as warm.
#[test]
fn heat_goes_into_what_is_level_with_a_neighbour_too() {
    let mean = |stop: &str, heat: &str| {
        let c = checks(&format!("part p material al6061 {{\n  beam = box(200, 20, h: 14) at {{x: 100, y: 0, z: 0}}\n  stop = add box(10, 20, h: {stop}) at {{x: 180, y: 0, z: 14}}\n  pads = add box(10, 20, h: 10) on beam.top at row(2, 140)\n}}\nambient 20 degC\nheat 60 degC on p.beam.side(-x)\nheat {heat}\ncheck temperature(p) <= 80 degC\n")).remove(0);
        assert_eq!(c.detail.matches("p.pads.top").count(), 1, "{}", c.detail);
        c.detail.split("(mean ").nth(1).and_then(|t| t.split(' ').next()).and_then(|t| t.parse::<f64>().ok()).unwrap_or_else(|| panic!("{}", c.detail))
    };
    for heat in ["90 degC on p.pads.top", "30 W on p.pads.top", "90 degC on p.pads.top within x 160..190"] {
        let (level, lower) = (mean("10", heat), mean("9", heat));
        assert!((level - lower).abs() < 1.0, "{heat}: {level} for {lower}");
    }
}
