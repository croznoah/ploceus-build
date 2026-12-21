//! Reference parts that are the ground or a fixture (a wall, a monitor a shelf clamps onto) or
//! hardware held by something not modelled (a screw into a wall) are not drop-tested; ones that
//! really rest on something (a marble on a ramp) still are.

use ploceus_eval::evaluate;

fn drops(src: &str) -> Vec<String> {
    let m = evaluate(src);
    assert!(m.diags.iter().all(|d| d.severity != ploceus_lang::Severity::Error), "{:?}", m.diags.iter().map(|d| &d.message).collect::<Vec<_>>());
    m.notes.iter().map(|n| n.to_string()).filter(|n| n.starts_with("drops:")).collect()
}

#[test]
fn a_wall_a_clip_presses_on_is_not_dropped() {
    let src = r#"
part wall reference {
  w = box(40, 10, h: 30) at {x: 0, y: 5, z: 0}
}
part clip material PLA print: -x {
  c = box(40, 5, h: 30) at {x: 0, y: -2.5 - 0.3, z: 0}
}
"#;
    let d = drops(src);
    assert!(d.is_empty(), "{d:?}");
}

#[test]
fn a_monitor_a_shelf_clamps_onto_is_not_dropped() {
    // The monitor's back slopes away; nothing is under it, and the shelf hangs on it.
    let src = r#"
part monitor reference {
  bez = polygon([0, 0], [28, 0], [56, -60], [0, -60], h: 300) at {x: -150, y: 0, z: 0} along +x
}
part shelf material PLA {
  seat = box(160, 34, h: 4) at {x: 0, y: 14, z: 0}
  lip  = add box(160, 3, h: 9) at {x: 0, y: -1.8, z: -9}
}
"#;
    let d = drops(src);
    assert!(d.is_empty(), "{d:?}");
}

/// A wall plate with a keyhole slot; screws standing for the ones in the wall go through it
/// out the back, into a wall that is not modelled.
const KEYHOLE: &str = r#"
part screws reference {
  head  = cylinder(d: 8, h: 2.6) at {x: 0, y: -2.8, z: 25} along -y
  shank = add cylinder(d: 4, h: 32) at {x: 0, y: -2.8, z: 25} along +y
}
part plate material PLA print: +y {
  body  = box(x: 60, y: 10, z: 60) at {x: 0, y: -5, z: 0}
  entry = cut cylinder(d: 9.5, h: 6) at {x: 0, y: 0, z: 16} along -y
  slot  = cut box(x: 4.5, y: 2.6, z: 9) at {x: 0, y: -1.3, z: 16}
  neck  = cut cylinder(d: 4.5, h: 2.6) at {x: 0, y: 0, z: 25} along -y
  under = cut box(x: 9.5, y: 3.4, z: 9) at {x: 0, y: -4.3, z: 16}
  head  = cut cylinder(d: 9.5, h: 3.4) at {x: 0, y: -2.6, z: 25} along -y
}
"#;

#[test]
fn screws_into_a_wall_that_is_not_modelled_are_not_dropped() {
    let d = drops(KEYHOLE);
    assert!(d.is_empty(), "{d:?}");
}

#[test]
fn hardware_set_at_its_site_is_not_dropped() {
    // A short screw, thinner than the slot, all inside the plate's box: let go, it drops onto
    // the slot's floor. Stated as hardware at the slot, it is held there.
    let short = KEYHOLE.replace("d: 8, h: 2.6) at {x: 0, y: -2.8", "d: 7, h: 1.4) at {x: 0, y: -3.6").replace("d: 4, h: 32) at {x: 0, y: -2.8", "d: 2.5, h: 2.6) at {x: 0, y: -3.6");
    let loose = evaluate(&short);
    let said = |m: &ploceus_eval::Model| m.notes.iter().any(|n| n.starts_with("drops: `screws`")) || m.diags.iter().any(|d| d.code == "W0548" || d.code == "W0540");
    assert!(said(&loose), "{:?}", loose.notes.iter().map(|n| n.to_string()).collect::<Vec<_>>());
    let held = evaluate(&(short + "hardware wood_screw_4x30 x1 at plate.neck\n"));
    assert!(!said(&held), "{:?} {:?}", held.notes.iter().map(|n| n.to_string()).collect::<Vec<_>>(), held.diags.iter().map(|d| &d.message).collect::<Vec<_>>());
}

#[test]
fn a_marble_resting_on_a_ramp_is_still_dropped() {
    let src = r#"
part ramp material PLA {
  base  = box(120, 30, h: 4)
  slope = add polygon([-60, 4], [60, 4], [-60, 24], h: 30) at {x: 0, y: -15, z: 0} along +y
  stop  = add box(4, 30, h: 20) at {x: 58, y: 0, z: 4}
}
part marble reference {
  m = sphere(d: 16) at {x: -40, y: 0, z: 29}
}
"#;
    let d = drops(src);
    assert!(d.iter().any(|n| n.contains("`marble`") && n.contains("does not stay")), "{d:?}");
}

/// A comb on a vertical bundle slides down: the fix says a press fit gives no grip in the
/// model and only shape under it holds it. A hook that levers off a board does not get that.
#[test]
fn a_part_sliding_down_a_vertical_bundle_is_told_only_shape_holds_it() {
    let src = r#"
part comb material PETG {
  base  = box(40, 20, h: 6)
  slots = cut cylinder(d: 6.5, h: 8) at {x: -9, y: 0, z: -1}, {x: 0, y: 0, z: -1}, {x: 9, y: 0, z: -1}
}
part cables reference {
  runs = cylinder(d: 6, h: 80) at {x: -9, y: 0, z: -40}, {x: 0, y: 0, z: -40}, {x: 9, y: 0, z: -40}
}
"#;
    let m = evaluate(src);
    let d = m.diags.iter().find(|d| d.code == "W0541").unwrap_or_else(|| panic!("{:?}", m.diags.iter().map(|d| &d.message).collect::<Vec<_>>()));
    let fix = d.fix.clone().unwrap();
    assert!(fix.contains("a press or crush fit gives no grip force") && fix.contains("only shape holds it: a lip, hook or shoulder"), "{fix}");
    let hook = evaluate(include_str!("../../../examples/pegboard_hook.weave"));
    let d = hook.diags.iter().find(|d| d.code == "W0541").expect("the stub hook comes loose");
    assert!(!d.fix.as_deref().unwrap_or("").contains("press or crush"), "{:?}", d.fix);
}

/// A screwdriver hanging through a wall rack's hole, its shaft far below the wall: a rod out
/// past everything, but hanging, not a screw into a wall. Its handle thinner than the hole, it
/// falls through, and that is said; one with a handle wider than the hole stays.
#[test]
fn a_rod_hanging_through_a_hole_is_still_dropped() {
    let src = |handle: f64| {
        format!(
            r#"
part wall reference {{
  w = box(200, 10, h: 60) at {{x: 0, y: 30, z: -30}}
}}
part rack material PLA print: +y {{
  shelf = box(80, 40, h: 6) at {{x: 0, y: 0, z: 0}}
  back  = add box(80, 5, h: 30) at {{x: 0, y: 22.5, z: -24}}
  holes = cut cylinder(d: 9, h: 10) at {{x: -20, y: -2, z: -2}}
}}
part driver reference {{
  handle = cylinder(d: {handle}, h: 40) at {{x: -20, y: -2, z: 6}}
  shaft  = add cylinder(d: 6, h: 200) at {{x: -20, y: -2, z: -194}}
}}
"#
        )
    };
    let d = drops(&src(8.0));
    assert!(d.iter().any(|n| n.contains("`driver`") && n.contains("does not stay")), "{d:?}");
    let d = drops(&src(26.0));
    assert!(!d.iter().any(|n| n.contains("`driver`") && n.contains("does not stay")), "{d:?}");
}

/// A made part touching a reference low on its side (a marker standing on the ramp against
/// the marble) does not sit on it: the marble still rolls off and that is said.
#[test]
fn a_made_part_beside_a_reference_does_not_make_it_a_fixture() {
    let src = r#"
part ramp material PLA {
  base  = box(120, 30, h: 4)
  slope = add polygon([-60, 4], [60, 4], [-60, 24], h: 30) at {x: 0, y: -15, z: 0} along +y
  stop  = add box(4, 30, h: 20) at {x: 58, y: 0, z: 4}
}
part marker material PLA {
  m = box(4, 10, h: 20) at {x: -50, y: 0, z: 22.7}
}
part marble reference {
  m = sphere(d: 16) at {x: -40, y: 0, z: 29}
}
"#;
    let m = evaluate(src);
    let d: Vec<String> = m.notes.iter().map(|n| n.to_string()).filter(|n| n.starts_with("drops:")).collect();
    assert!(d.iter().any(|n| n.contains("`marble`") && n.contains("does not stay")), "{d:?}");
}

/// Headphones on a wall hook too short for them: nothing is below them, but the hook they
/// hang from is held by the wall, so they are let go, and they fall off.
#[test]
fn headphones_hanging_off_a_wall_hook_are_still_dropped() {
    let src = r#"
part wall reference {
  w = box(300, 10, h: 300) at {x: 0, y: 5, z: 0}
}
part hook material PLA print: +y {
  plate = box(40, 5, h: 60) at {x: 0, y: -2.5, z: 200}
  arm   = add box(16, 12, h: 10) at {x: 0, y: -11, z: 218}
}
part headphones reference {
  band = box(80, 60, h: 6) at {x: 0, y: -46, z: 228}
  cupl = add box(20, 40, h: 90) at {x: -30, y: -56, z: 140}
  cupr = add box(20, 40, h: 90) at {x: 30, y: -56, z: 140}
}
"#;
    let d = drops(src);
    assert!(d.iter().any(|n| n.contains("`headphones`") && n.contains("does not stay")), "{d:?}");
}

/// A ball against a shelf's back plate, near the hole the shelf is screwed on by: beside the
/// screw site, not in it, so it is still let go (and rolls off the sloping ledge). The wall the
/// shelf is screwed into is the anchor, and is not.
#[test]
fn a_reference_beside_a_screw_hole_is_still_dropped_and_the_wall_it_goes_into_is_not() {
    let src = r#"
part wall reference {
  w = box(300, 10, h: 300) at {x: 0, y: 5, z: 0}
}
part shelf material PLA print: +y {
  back  = box(80, 3, h: 100) at {x: 0, y: -1.5, z: 60}
  ledge = add polygon([-3, 100], [-60, 92], [-60, 88], [-3, 96], h: 80) at {x: -40, y: 0, z: 0} along +x
  screw = cut hole(M3 clearance) at {x: 0, y: 0, z: 120} along +y through
}
part ball reference {
  b = sphere(d: 40) at {x: 0, y: -23.1, z: 120.3}
}
"#;
    let d = drops(src);
    assert!(d.iter().any(|n| n.contains("`ball`") && n.contains("does not stay")), "{d:?}");
    assert!(!d.iter().any(|n| n.contains("`wall`")), "{d:?}");
}
