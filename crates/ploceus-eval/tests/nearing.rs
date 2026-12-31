//! What gives way by leaning rather than by breaking: every answer about strength counts it, whether
//! or not `buckling` is asked for. And what a pass may not leave out: loads that reach nothing, cases
//! that are somebody else's.

use ploceus_eval::{CheckReport, Model, evaluate};

fn built(src: &str) -> Model {
    let _turn = ploceus_eval::sim::fea::test_turn();
    let m = evaluate(src);
    assert_eq!(m.errors(), 0, "{}", m.diags.iter().map(|d| d.render(src, "t.weave")).collect::<String>());
    m
}

fn value(c: &CheckReport) -> f64 {
    let after = c.detail.split(" is ").nth(1).unwrap_or_else(|| panic!("no value in {}", c.detail));
    let num: String = after.chars().take_while(|ch| ch.is_ascii_digit() || matches!(ch, '.' | '-' | 'e')).collect();
    num.parse().unwrap_or_else(|_| panic!("no number in {}", c.detail))
}

fn near(c: &CheckReport, want: f64, rel: f64) {
    let got = value(c);
    assert!((got - want).abs() <= rel * want, "got {got}, wanted {want} (within {}%): {}", rel * 100.0, c.detail);
}

/// A thin blade on edge, pushed down at its end: it tips over sideways at 4.013 √(EI·GJ) / L², while
/// its stress alone would allow over fifty times that.
#[test]
fn a_blade_on_edge_tips_over_long_before_it_yields() {
    let m = built(
        "part p material al6061 { b = box(x: 600, y: 1, z: 60) at {x: 300, y: 0, z: 0} }
fixed p.b.side(-x)
load 40 N on p.b.side(+x) toward -z
check safety_factor(p) >= 1
",
    );
    let (e, g) = (68_900.0f64, 26_000.0f64);
    let (i, j) = (60.0 / 12.0, 60.0 / 3.0 * (1.0 - 0.63 / 60.0));
    near(&m.checks[0], 4.013 * (e * i * g * j).sqrt() / (600.0 * 600.0) / 40.0, 0.08);
    assert!(m.checks[0].pass == Some(false) && m.checks[0].detail.contains("it buckles at"), "{}", m.checks[0].detail);
}

/// A post pressed at 0.72 of what buckles it, and pushed a little sideways: it bends 1 / (1 − 0.72)
/// times as far as the push alone bends it, and its root is stressed by that much more.
#[test]
fn a_post_near_buckling_bends_and_is_stressed_more() {
    let m = built(
        "printer { infill: 100 }
part post material PLA print: -y { c = box(6, 6, h: 120) }
fixed post.c.bottom
load 40 N at post.c.top toward -z
load 0.3 N at post.c.top toward +x
check buckling(post) >= 1
check deflection(post) <= 3 mm
check stress(post) <= 20 MPa
check safety_factor(post) >= 1
check creep(post, for: 1 year) <= 9 mm
",
    );
    let c = &m.checks;
    let times = value(&c[0]);
    let alone: f64 = {
        let m = built(
            "printer { infill: 100 }
part post material PLA print: -y { c = box(6, 6, h: 120) }
fixed post.c.bottom
load 0.3 N at post.c.top toward +x
check deflection(post) <= 3 mm
",
        );
        value(&m.checks[0])
    };
    let grown = 1.0 / (1.0 - 1.0 / times);
    near(&c[1], alone * grown, 0.05);
    // (The push's moment at the root, grown by tan(kL)/kL of a column fixed at one end, on 36 mm³.)
    let kl = std::f64::consts::FRAC_PI_2 * (1.0 / times).sqrt();
    near(&c[2], 40.0 / 36.0 + 0.3 * 120.0 / 36.0 * kl.tan() / kl, 0.12);
    // It gives way a little before it would straight and unpushed, and never after.
    assert!(value(&c[3]) <= times + 1e-9 && value(&c[3]) > 0.9 * times, "{}", c[3].detail);
    // In a year PLA is 1.8 times less stiff: by then it has folded.
    assert!(c[4].pass == Some(false) && c[4].detail.contains("it buckles by then"), "{}", c[4].detail);
}

/// A slim rod glued between two plates: each part alone is strong enough, together they fold.
#[test]
fn parts_together_buckle_where_none_would_break() {
    let m = built(
        "part frame material al6061 { b = box(60, 40, h: 10) }
part rod material steel { r = cylinder(d: 4, h: 260) at {x: 0, y: 0, z: 10} }
part arm material al6061 { b = box(60, 40, h: 12) at {x: 0, y: 0, z: 270} }
fixed frame.b.bottom
load 900 N on arm.b.top toward -z
check assembly_safety(rod, glued: true) >= 2
check assembly_safety(arm, glued: true) >= 2
",
    );
    // Its top may move and turn, with a stiff plate on it that is pushed on 12 mm higher: somewhat less than
    // the rod by itself would take, and more than one that much longer.
    let i = std::f64::consts::PI * 4.0f64.powi(4) / 64.0;
    let free = |l: f64| std::f64::consts::PI.powi(2) * 210_000.0 * i / (4.0 * l * l) / 900.0;
    for c in &m.checks {
        assert!(c.pass == Some(false) && value(c) < free(260.0) && value(c) > 0.97 * free(272.0), "{} {} {}", free(260.0), free(272.0), c.detail);
        assert!(c.detail.contains("buckle") && c.detail.contains("`rod` bends the most") && c.detail.contains("shorter"), "{}", c.detail);
    }
}

/// What pushes on a part that nothing holds reaches none of the others: they do not pass for that.
#[test]
fn a_load_on_what_comes_loose_fails_what_it_was_to_push_on() {
    let m = built(
        "part post material steel { bar = box(20, 20, 60) }
part arm material steel { bar = box(80, 20, 10) at {x: 30, y: 0, z: 60} }
fixed post.bar.bottom
load 400 N at arm.bar.side(+x) toward -z
check assembly_safety(arm) >= 2
check assembly_safety(post) >= 2
",
    );
    let (arm, post) = (&m.checks[0], &m.checks[1]);
    assert!(arm.pass == Some(false) && value(arm) == 0.0 && arm.detail.contains("`arm` comes loose") && !arm.detail.contains("peak"), "{}", arm.detail);
    assert!(post.pass.is_none() && post.detail.contains("`arm` comes off") && post.detail.contains("never reaches `post`"), "{}", post.detail);
}

/// The worst case is not known where another case pushes on the part and holds only others.
#[test]
fn a_case_that_holds_the_part_by_others_is_not_left_out_unsaid() {
    let src = "part post material steel { bar = box(20, 20, 60) }
part arm material steel { bar = box(80, 20, 10) at {x: 30, y: 0, z: 60} }
loadcase down { fixed post.bar.bottom
  fixed arm.bar.side(-x)
  load 50 N at arm.bar.side(+x) toward -z }
loadcase pull { fixed post.bar.bottom
  load 400 N at arm.bar.side(+x) toward -z }
check safety_factor(arm) >= 2
check safety_factor(arm, case: down) >= 2
";
    let m = built(src);
    assert!(m.checks[0].pass.is_none() && m.checks[0].detail.contains("case pull loads `arm` too"), "{}", m.checks[0].detail);
    assert_eq!(m.checks[1].pass, Some(true), "{}", m.checks[1].detail);
}

/// Posts that buckle at a little over twenty times their loads, and would break at half that by the
/// stress they have now: far from buckling as they stand, and not at the load that breaks them.
/// Solved with and without the room for a factor, alone and glued to a foot, they hold the same.
#[test]
fn what_is_far_from_buckling_now_is_not_where_it_breaks() {
    let post = |rest: &str| {
        built(&format!(
            "printer {{ infill: 100 }}
part post material PLA {{ body = box(20, 20, h: 150) }}
{rest}load 175 N on post.body.top toward -z
load 25 N on post.body.top toward +x
"
        ))
    };
    let alone = post("fixed post.body.bottom\ncheck safety_factor(post) >= 2\ncheck buckling(post) >= 2\n");
    let (holds, buckles) = (value(&alone.checks[0]), value(&alone.checks[1]));
    // (Its root at `s` times the loads, on 400 mm² and 1333 mm³: 30.3 MPa is what upright PLA takes.)
    let root = |s: f64| {
        let kl = std::f64::consts::FRAC_PI_2 * (s / buckles).sqrt();
        s * (175.0 / 400.0 + 25.0 * 150.0 / (8000.0 / 6.0) * kl.tan() / kl)
    };
    assert!(buckles > 20.0 && (root(holds) / 30.3 - 1.0).abs() < 0.08, "{holds} {buckles} {}", alone.checks[0].detail);
    let glued = post("part foot material al6061 { b = box(60, 60, h: 12) at {x: 0, y: 0, z: -12} }\nfixed foot.b.bottom\nglue post to foot 25 MPa\ncheck assembly_safety(post, glued: true) >= 2\n");
    let c = &glued.checks[0];
    assert!((value(c) / holds - 1.0).abs() < 0.12 && c.detail.contains("buckle"), "{holds} {}", c.detail);
}

/// A thin arch of rubber snaps through at 10.9 to 11.0 N, by how it pushes back when its top is moved down step by step: 1.82 times its
/// 6 N. (The linear sum says 3.3. Followed in steps by how strong it is, not by the load, it was 1.65 for the one and 1.84 for the other.)
#[test]
fn a_flat_arch_of_rubber_snaps_through_as_soon_however_strong_it_is() {
    for strong in [1.93, 2.15] {
        let m = built(&format!(
            "material gum from nbr {{ yield: {strong} MPa }}
part a material gum {{
  b = polygon([0, 0], [40, 11], [80, 0], [80, 6], [40, 17], [0, 6], h: 30) at {{x: 0, y: 15, z: 0}} along -y
}}
fixed a.b.side(3), a.b.side(6)
load 6 N on a.b.side(4), a.b.side(5) toward -z within x 34..46
check buckling(a) >= 1.5
"
        ));
        near(&m.checks[0], 1.82, 0.05);
    }
}

/// A block of rubber less high than it is wide is a third shorter, and as much wider, before it goes aside: CalculiX,
/// pushing it a little sideways meanwhile, finds nothing left against that at 3.0 to 3.2 kN. As it was made, by the linear sum,
/// it would at 1.85.
#[test]
fn a_squat_block_of_rubber_stands_more_than_the_linear_sum_says() {
    let m = built(
        "part stop material nbr { b = box(45, 45, h: 30) }
fixed stop.b.bottom
load 400 N on stop.b.top toward -z
check buckling(stop) >= 6
check safety_factor(stop) >= 1
",
    );
    let c = &m.checks;
    assert!(c[0].pass == Some(true) && c[0].detail.contains("followed as it is squeezed"), "{}", c[0].detail);
    near(&c[0], 7.9, 0.06);
    assert!(c[1].pass == Some(true) && value(&c[1]) > 5.5, "{}", c[1].detail);
}
