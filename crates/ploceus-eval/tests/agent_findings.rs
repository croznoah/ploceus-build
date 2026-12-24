//! What agents ran into in the unseen rounds, kept from coming back.

use ploceus_eval::{Model, evaluate};

fn codes(m: &Model) -> Vec<&str> {
    m.diags.iter().map(|d| d.code).collect()
}

#[test]
fn statements_may_share_a_line_and_start_on_the_brace_line() {
    let m = evaluate("part a material PLA { body = box(20, 20, 5); hole = cut hole(d: 3) on body.top through }\n");
    assert!(codes(&m).is_empty(), "{:?}", m.diags);
    assert_eq!(m.parts[0].features.len(), 2);
    // The first feature on the part's own line, the rest indented below it.
    let m = evaluate("part a material PLA { body = box(20, 20, 5)\n    boss = add cylinder(d: 6, h: 4) on body.top\n    hole = cut hole(d: 3) on boss.top\n      through\n}\n");
    assert!(codes(&m).is_empty(), "{:?}", m.diags);
    assert_eq!(m.parts[0].features.len(), 3);
}

#[test]
fn copies_turn_about_an_axis() {
    let one = "part a material PLA {\n  body = cylinder(d: 30, h: 10)\n  tooth = add box(4, 8, h: 10) at {x: 0, y: 16, z: 0}\n}\n";
    let v1 = evaluate(one).parts[0].body.as_ref().map(|b| ploceus_kernel::mass_props(b).volume).unwrap();
    let base = std::f64::consts::PI * 225.0 * 10.0;
    for axis in ["z", "body.side"] {
        let m = evaluate(&one.replace("z: 0}", &format!("z: 0}} repeat 6 around {axis}")));
        assert!(codes(&m).is_empty(), "{:?}", m.diags);
        let v = ploceus_kernel::mass_props(m.parts[0].body.as_ref().unwrap()).volume;
        assert!((v - base - 6.0 * (v1 - base)).abs() < 1e-3, "{axis}: {v} {v1}");
    }
    let m = evaluate(&one.replace("z: 0}", "z: 0} repeat 6"));
    assert_eq!(codes(&m), ["E0541"]);
    let m = evaluate(&one.replace("z: 0}", "z: 0} around z count 6"));
    assert!(m.diags[0].fix.as_deref().unwrap().contains("repeat 6 around z"), "{:?}", m.diags);
}

#[test]
fn accept_inside_a_part_names_that_part() {
    let src = "part a material PLA {\n  body = box(20, 20, 5)\n  far = add box(5, 5, 5) at {x: 0, y: 0, z: 20}\n  accept W0511 far \"joined by the other half\"\n}\n";
    let m = evaluate(src);
    assert!(!codes(&m).contains(&"W0511") && !codes(&m).contains(&"W0591"), "{:?}", m.diags);
    assert_eq!(m.accepted.len(), 1);
    // The part's own name in front reads the same.
    let m = evaluate(&src.replace("W0511 far", "W0511 a.far"));
    assert_eq!(m.accepted.len(), 1, "{:?}", m.diags);
}

#[test]
fn an_overlap_is_accepted_by_either_part() {
    let src = "part arm material PLA {\n  a = box(40, 10, 5)\n}\npart post material PLA {\n  p = box(10, 10, 20) at {x: 10, y: 0, z: 0}\n}\n";
    assert_eq!(codes(&evaluate(src)), ["W0520"]);
    for part in ["arm", "post"] {
        let m = evaluate(&format!("{src}accept W0520 {part} \"pressed in\"\n"));
        assert!(codes(&m).is_empty(), "{:?}", m.diags);
    }
}

#[test]
fn a_measure_at_its_limit_passes() {
    let m = evaluate("part a material PLA {\n  body = box(20, 20, 5)\n}\ncheck height(a) >= 5.00000004\ncheck height(a) >= 5.01\ncheck visible(a.body.top)\n");
    assert_eq!(m.checks.iter().map(|c| c.pass).collect::<Vec<_>>(), [Some(true), Some(false), Some(true)]);
}

#[test]
fn what_stood_on_a_failed_feature_is_no_finding() {
    let m = evaluate("part a material PLA {\n  body = box(20, 20, 5)\n  post = add box(5, 5, h: 5, q: 1) on body.top\n  cap = add box(5, 5, 5) at {x: 0, y: 0, z: 10}\n}\n");
    assert_eq!(codes(&m), ["E0321"], "{:?}", m.diags);
}

#[test]
fn raised_letters_on_an_upright_wall_print() {
    let src = "printer { nozzle: 0.4 mm }\npart a material PLA {\n  body = box(60, 6, 20)\n  name = add text(\"SOCKET\", h: 0.6, size: 8) on body.side(-y)\n}\n";
    let m = evaluate(src);
    assert!(codes(&m).is_empty(), "{:?}", m.diags);
    // Standing out further than two lines, their undersides do sag.
    let m = evaluate(&src.replace("h: 0.6", "h: 3"));
    assert!(codes(&m).contains(&"W0751"), "{:?}", m.diags);
}

fn volume(m: &Model, part: usize) -> f64 {
    ploceus_kernel::mass_props(m.parts[part].body.as_ref().unwrap_or_else(|| panic!("{:?}", m.diags))).volume
}

const INSERTS: &str = r#"part body material PLA {
  b = box(60, 40, h: 20)
  posts = cut hole(d: 4, depth: 6) on b.top at [{x: -20, y: 0}, {x: 20, y: 0}]
}
part lid material PLA {
  b = box(60, 40, h: 4) at {x: 0, y: 0, z: 20}
  screws = cut hole(M3 clearance) on b.top at [{x: -20, y: 0}, {x: 20, y: 0}] through
}
hardware M3x5.7 heat-set insert x2 at body.posts
hardware M3x10 socket x2 at lid.screws
"#;

#[test]
fn heat_set_inserts_take_the_screws_on_their_axis() {
    let m = evaluate(INSERTS);
    assert!(!codes(&m).iter().any(|c| ["E0107", "W0521", "W0582", "W0584"].contains(c)), "{:?}", m.diags);
    assert!(m.notes.iter().any(|n| n.text.contains("thread into them")), "{:?}", m.notes.iter().map(|n| &n.text).collect::<Vec<_>>());
    // The lid's holes 7 mm along from the inserts.
    let m = evaluate(&INSERTS.replace("on b.top at [{x: -20, y: 0}, {x: 20, y: 0}] through", "on b.top at [{x: -13, y: 0}, {x: 27, y: 0}] through"));
    let d = m.diags.iter().find(|d| d.code == "W0584").unwrap_or_else(|| panic!("{:?}", m.diags));
    assert!(d.message.contains("7 mm apart"), "{}", d.message);
    // Too short to reach into them.
    let m = evaluate(&INSERTS.replace("M3x10 socket", "M3x5 socket"));
    assert!(m.diags.iter().any(|d| d.code == "W0582" && d.message.contains("inserts")), "{:?}", m.diags);
}

#[test]
fn a_hardware_line_names_the_word_it_stopped_at() {
    let m = evaluate("part a material PLA {\n  b = box(20, 20, 5)\n  s = cut hole(M3 clearance) on b.top through\n}\nhardware M3x12 socket at a.s\n");
    let d = m.diags.iter().find(|d| d.code == "E0107").unwrap();
    assert!(d.message.contains("before `at`"), "{}", d.message);
}

#[test]
fn a_free_cut_turns_the_way_an_added_shape_does() {
    // Filling the cut with the same shape, turned the same, gives the plain box back.
    let m = evaluate("part a material PLA {\n  b = box(40, 40, h: 10)\n  c = cut box(20, 4, h: 5) at {x: 0, y: 0, z: 5} along +z spin 30\n  d = add box(20, 4, h: 5) at {x: 0, y: 0, z: 5} along +z spin 30\n}\n");
    assert!((volume(&m, 0) - 16000.0).abs() < 1e-6, "{} {:?}", volume(&m, 0), m.diags);
}

#[test]
fn a_countersink_along_a_direction_is_cut() {
    let src = "part a material PLA {\n  b = box(40, 40, h: 10)\n  c = cut hole(M3 countersunk) at {x: 0, y: 0, z: 10} along -z through\n}\n";
    let free = evaluate(src);
    let on_face = evaluate(&src.replace("at {x: 0, y: 0, z: 10} along -z", "on b.top"));
    assert!((volume(&free, 0) - volume(&on_face, 0)).abs() < 1e-6, "{} {}", volume(&free, 0), volume(&on_face, 0));
    let plain = evaluate(&src.replace("M3 countersunk", "M3 clearance"));
    assert!(volume(&free, 0) < volume(&plain, 0) - 10.0);
}

#[test]
fn a_mirror_of_a_shape_off_its_origin_is_no_duplicate() {
    let src = "part a material PLA {\n  b = box(60, 20, h: 5)\n  c = add polygon([10, 0], [20, 0], [20, 8], h: 4) on b.top mirror x\n}\n";
    let m = evaluate(src);
    assert!(!codes(&m).contains(&"W0515"), "{:?}", m.diags);
    assert!((volume(&m, 0) - 6000.0 - 2.0 * 160.0).abs() < 1e-6, "{}", volume(&m, 0));
}

#[test]
fn a_port_takes_its_height_and_its_depth() {
    let m = evaluate("part a material PLA {\n  b = box(40, 40, h: 10)\n  p = cut port(9, 3.2, depth: 5) on b.side(+x)\n}\n");
    assert!(!codes(&m).iter().any(|c| c.starts_with('E')), "{:?}", m.diags);
    let gone = 16000.0 - volume(&m, 0);
    assert!(gone > 100.0 && gone < 144.0, "{gone}");
}

#[test]
fn a_true_flat_is_told_what_flat_measures() {
    let m = evaluate("part a material PLA {\n  b = box(40, 40, h: 10)\n  p = cut hole(d: 6, depth: 5, flat: true) on b.top\n}\n");
    assert!(m.diags.iter().any(|d| d.code == "E0323" && d.message.contains("across-flat")), "{:?}", m.diags);
}

#[test]
fn a_cut_reaching_up_from_its_point_is_told_to_go_down() {
    let m = evaluate("part a material PLA {\n  b = box(40, 40, h: 10)\n  p = cut hole(d: 4, depth: 6) at {x: 0, y: 0, z: 10}\n}\n");
    let d = m.diags.iter().find(|d| d.code == "W0510").unwrap_or_else(|| panic!("{:?}", m.diags));
    assert!(d.fix.as_deref().unwrap().contains("along -z"), "{:?}", d.fix);
}

#[test]
fn loft_places_may_be_shares_of_the_path() {
    let src = "part a material PLA {\n  b = loft(circle(d: 20), circle(d: 12), circle(d: 16), along: path([0, 0, 0], [0, 0, 40], [40, 0, 40], r: 20), at: [0, 0.4, 1])\n}\n";
    let len = 40.0 + 40.0 - 2.0 * 20.0 + std::f64::consts::PI * 10.0;
    let (a, b) = (evaluate(src), evaluate(&src.replace("[0, 0.4, 1]", &format!("[0, {}, {}]", 0.4 * len, len))));
    assert!((volume(&a, 0) - volume(&b, 0)).abs() < 1e-3 * volume(&b, 0), "{} {}", volume(&a, 0), volume(&b, 0));
}

const PLANETARY: &str = r#"design plan "planetary"
param m = 1.5
param n_sun = 18
param n_planet = 18
let n_ring = n_sun + 2*n_planet
let orbit = m*(n_sun + n_planet)/2
part housing material PETG {
  floor = cylinder(d: 102, h: 3)
  ring = add ring_gear(teeth: n_ring, module: m, h: 12, rim: 4) at {x: 0, y: 0, z: 3} spin 180/n_ring
}
part sun material PETG {
  teeth = gear(teeth: n_sun, module: m, h: 11) at {x: 0, y: 0, z: 3.5}
}
part planet_1 material PETG {
  teeth = gear(teeth: n_planet, module: m, h: 11) at {x: orbit, y: 0, z: 3.5} spin 180/n_planet
  bore = cut cylinder(d: 5.4, h: 20) at {x: orbit, y: 0, z: 0}
}
part carrier material PETG {
  plate = cylinder(d: 74, h: 5) at {x: 0, y: 0, z: 15.5}
  pin = add cylinder(d: 5, h: 12) at {x: orbit, y: 0, z: 4}
}
assembly {
  carrier hinge +z at {x: 0, y: 0, z: 0} range [0, 360] "turn the crank"
  planet_1 hinge +z at {x: orbit, y: 0, z: 0} on carrier follows carrier ratio -n_ring/n_planet
  sun hinge +z at {x: 0, y: 0, z: 0} follows carrier ratio 1 + n_ring/n_sun
}
check meshes(sun.teeth, planet_1.teeth)
check meshes(planet_1.teeth, housing.ring)
"#;

#[test]
fn a_planet_turns_on_its_carrier_without_hitting_the_ring() {
    let m = evaluate(PLANETARY);
    let d = m.diags.iter().find(|d| d.code == "W0570").unwrap_or_else(|| panic!("{:?}", m.diags));
    assert!(d.fix.as_deref().unwrap().contains("backlash: 0.15"), "{:?}", d.fix);
    // Play in the planet's teeth: both its meshes run free.
    let free = evaluate(&PLANETARY.replace("gear(teeth: n_planet, module: m, h: 11)", "gear(teeth: n_planet, module: m, h: 11, backlash: 0.15)"));
    assert!(!codes(&free).contains(&"W0570"), "{:?}", free.diags);
    // Turning the wrong way, it does not.
    let wrong = evaluate(&PLANETARY.replace("ratio -n_ring/n_planet", "ratio n_ring/n_planet").replace("module: m, h: 11)", "module: m, h: 11, backlash: 0.15)"));
    assert!(codes(&wrong).contains(&"W0570"), "{:?}", wrong.diags);
}

#[test]
fn backlash_thins_teeth_and_has_a_limit() {
    let src = "part a material PLA {\n  g = gear(teeth: 20, module: 2, h: 5, backlash: 0.2)\n}\n";
    let (thin, full) = (evaluate(src), evaluate(&src.replace(", backlash: 0.2", "")));
    assert!(codes(&thin).is_empty(), "{:?}", thin.diags);
    let less = volume(&full, 0) - volume(&thin, 0);
    // About 0.2 mm off each tooth over its 4.5 mm height and the gear's 5 mm.
    assert!((less / (20.0 * 0.2 * 4.5 * 5.0) - 1.0).abs() < 0.25, "{less}");
    assert!(codes(&evaluate(&src.replace("0.2", "0.9"))).contains(&"E0680"));
}

#[test]
fn an_error_in_a_let_hides_what_only_waits_on_it() {
    let m = evaluate("let len = 13 * nosuch\nlet x0 = len / 2\npart a material PLA {\n  leaf = box(len, 10, h: 5) at {x: x0}\n}\npart c material PLA {\n  leaf = box(len, 10, h: 5) at {y: 30}\n}\n");
    let errors: Vec<_> = m.diags.iter().filter(|d| d.code.starts_with('E')).collect();
    assert_eq!(errors.len(), 1, "{errors:#?}");
    assert!(errors[0].message.contains("nosuch") && errors[0].message.contains("wait"), "{errors:#?}");
}

#[test]
fn pi_is_a_number_in_capitals_too() {
    let m = evaluate("part a material PLA {\n  b = box(10 * PI, 10 * pi, h: 5)\n}\ncheck width(a) >= 31.41\ncheck width(a) <= 31.42\ncheck depth(a) >= 31.41\n");
    assert!(codes(&m).is_empty(), "{:?}", m.diags);
    assert!(m.checks.iter().all(|c| c.pass == Some(true)), "{:?}", m.checks);
}

#[test]
fn a_range_is_in_its_values_unit() {
    let src = |v: &str| format!("param lean = {v} in 60..90\npart a material PLA {{\n  b = box(10, 10, h: 5)\n  c = add box(4, 4, h: 9) at {{z: 0}} spin lean\n}}\n");
    assert!(codes(&evaluate(&src("80 deg"))).is_empty(), "{:?}", evaluate(&src("80 deg")).diags);
    assert!(!codes(&evaluate(&src("95 deg"))).is_empty());
}

#[test]
fn a_load_at_a_point_names_the_part_it_is_on() {
    let src = "part a material PLA {\n  b = box(40, 10, h: 5)\n}\npart c material PLA {\n  b = box(40, 10, h: 5) at {z: 5}\n}\nfixed a.b.side(-x)\nfixed c.b.side(-x)\nload 5 N at {x: 19, y: 0, z: 5} on c toward -z\ncheck safety_factor(c) >= 1\n";
    let m = evaluate(src);
    assert!(!m.diags.iter().any(|d| d.code.starts_with('E')), "{:?}", m.diags);
    assert_eq!(m.checks[0].pass, Some(true), "{:?}", m.checks);
}

#[test]
fn a_gap_between_two_faces_moved() {
    let m = evaluate("part a material PLA {\n  b = box(10, 10, h: 10)\n}\npart c material PLA {\n  b = box(10, 10, h: 10) at {x: 30}\n}\nassembly {\n  c slide -x range [0, 15]\n}\ncheck gap(a.b.side(+x), c.b.side(-x), pose: \"c=15\") <= 5.001\ncheck gap(a.b.side(+x), c.b.side(-x), pose: \"c=15\") >= 4.999\n");
    assert!(m.checks.iter().all(|c| c.pass == Some(true)), "{:?} {:?}", m.checks, m.diags);
}

#[test]
fn a_pilot_hole_is_no_face() {
    // `nose` and `eye` name parts of machines too: a screw eye with a pilot hole is no figure.
    let m = evaluate("part a material PLA {\n  b = box(30, 30, h: 5)\n  eye_boss = add cylinder(d: 10, h: 8) on b.top\n  eye_pilot = cut hole(d: 3) on eye_boss.top through\n}\n");
    assert!(!codes(&m).contains(&"W0599"), "{:?}", m.diags);
}

#[test]
fn many_tight_feet_are_one_warning() {
    let mut s = String::from("part plate material PLA print: -z {\n  b = box(120, 30, h: 6)\n  holes = cut cylinder(d: 10.3, h: 8) at [{x: -40, z: -1}, {x: 0, z: -1}, {x: 40, z: -1}]\n}\n");
    for (i, x) in [-40, 0, 40].iter().enumerate() {
        s += &format!("part pin{i} material PLA print: -z {{\n  b = cylinder(d: 10, h: 12) at {{x: {x}}}\n}}\n");
    }
    let m = evaluate(&s);
    let n = m.diags.iter().filter(|d| d.code == "W0755").count();
    assert_eq!(n, 1, "{:#?}", m.diags);
}

#[test]
fn a_cone_or_dome_cut_at_a_point_reaches_up_like_any_cutter() {
    // It went down from its point, and all it took off was the 0.25 mm it sticks out by.
    let cut = |line: &str| {
        let m = evaluate(&format!("part a material PLA {{\n  b = box(60, 60, h: 20)\n  c = {line}\n}}\n"));
        assert!(!codes(&m).iter().any(|c| c.starts_with('E')), "{line}: {:?}", m.diags);
        72000.0 - ploceus_kernel::mass_props(m.parts[0].body.as_ref().unwrap()).volume
    };
    let cone = |d1: f64, d2: f64, h: f64| std::f64::consts::PI * h / 12.0 * (d1 * d1 + d1 * d2 + d2 * d2);
    for (line, want) in [
        ("cut cone(25, 14, h: 5) at {x: 0, y: 0, z: 0}", cone(25.0, 14.0, 5.0)),
        ("cut cone(14, 25, h: 5) at {x: 0, y: 0, z: 10}", cone(14.0, 25.0, 5.0)),
        ("cut cone(0, 25, h: 5) at {x: 0, y: 0, z: 10}", cone(0.0, 25.0, 5.0)),
        ("cut cone(25, 14, h: 5) on b.top", cone(25.0, 14.0, 5.0)),
        ("cut cone(25, 14, h: 5) at {x: 0, y: 0, z: 0} along +z", cone(25.0, 14.0, 5.0)),
        ("cut dome(d: 20, h: 6) at {x: 0, y: 0, z: 0}", std::f64::consts::PI * 6.0 * (3.0 * 100.0 + 36.0) / 6.0),
        ("intersect cone(50, 30, h: 20) at {x: 0, y: 0, z: 0}", 72000.0 - cone(50.0, 30.0, 20.0)),
    ] {
        let got = cut(line);
        assert!((got - want).abs() < 0.5, "{line}: {got} is not {want}");
    }
}
