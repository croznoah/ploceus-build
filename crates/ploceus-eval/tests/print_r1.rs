//! Printing warnings from the unseen-prompt round (u5): elephant foot (W0755) warns only where
//! the gap left is too small, names every binding edge of a bed face with one fix that clears
//! them all (tried on a copy, the part's side picked again for `print: auto`); a design that
//! says it is printed judges every made part (N0610 names the ones with no `print:`); and a
//! bridge over a slot a part slides along is not told to narrow or rib the slot.

use ploceus_eval::fixes::{self, BUILDS};
use ploceus_eval::{Model, digest, evaluate};
use std::time::Duration;

fn codes(m: &Model) -> Vec<&'static str> {
    m.diags.iter().map(|d| d.code).collect()
}

/// Built, with every fix tried (plenty of time, so the outcome does not depend on the machine).
fn verified(src: &str) -> Model {
    let mut m = evaluate(src);
    fixes::verify(&mut m, src, None, Duration::from_secs(60));
    m
}

/// The one fix line of `code` offered as tried and building, applied: no errors, no `code`.
fn offered_clears(m: &Model, src: &str, code: &str) -> Model {
    let w = m.diags.iter().find(|d| d.code == code).unwrap_or_else(|| panic!("no {code}: {}", digest(m, src, "t.weave")));
    let fix = w.fix.clone().unwrap();
    let lines = fixes::offered(&fix);
    assert_eq!(lines.len(), 1, "{fix}");
    let fixed = fixes::apply_offered(m, w, src, &lines[0]).unwrap_or_else(|| panic!("cannot apply {fix}"));
    let m = evaluate(&fixed);
    assert_eq!(m.errors(), 0, "{}", digest(&m, &fixed, "t.weave"));
    assert!(!codes(&m).contains(&code), "{}", digest(&m, &fixed, "t.weave"));
    m
}

fn clip(gap: f64) -> String {
    format!("part wall reference {{\n  w = box(40, 10, h: 30) at {{x: 0, y: 5, z: 0}}\n}}\npart clip material PLA print: -x {{\n  c = box(40, 5, h: 30) at {{x: 0, y: -2.5 - {gap}, z: 0}}\n}}\n")
}

#[test]
fn elephant_foot_warns_only_where_the_flare_closes_the_gap() {
    // The first layer flares about 0.2 mm: a 0.5 mm gap still leaves 0.3 mm, a working fit.
    for gap in [0.25, 0.3, 0.5] {
        let src = clip(gap);
        let m = evaluate(&src);
        assert!(!codes(&m).contains(&"W0755"), "{gap}: {}", digest(&m, &src, "t.weave"));
    }
    let src = clip(0.15);
    let m = evaluate(&src);
    let w = m.diags.iter().find(|d| d.code == "W0755").unwrap_or_else(|| panic!("{}", digest(&m, &src, "t.weave")));
    assert!(w.message.contains("`wall` is 0.15 mm beside it") && w.message.contains("the flare closes the gap"), "{}", w.message);
}

const SHELF: &str = "param bezel = 28\nparam slope = 25\nparam t = 4\nparam clr = 0.15\nlet lip_t = 2.5\nlet lclr = clr\nlet y_front = -lclr - lip_t\nlet y_back = y_front + 70\nlet s = tan(slope)\nlet leg_h = 38\nlet leg_t = 5\nlet lip_h = 9\nlet fence_h = 6\nlet y0 = bezel + clr\nlet foot_y = y0 + leg_h * s\npart monitor reference {\n  bez = polygon([0, 0], [bezel, 0], [bezel + 60 * s, -60], [0, -60], h: 300) at {x: -150, y: 0, z: 0} along +x\n}\npart shelf material PLA print: -x {\n  seat  = box(160, y0 - y_front, h: t) at {x: 0, y: (y_front + y0) / 2, z: 0}\n  deck  = add box(160, y_back - y0, h: t) at {x: 0, y: (y0 + y_back) / 2, z: 0}\n  lip   = add polygon([y_front, 0], [-lclr, 0], [-lclr, -lip_h], [y_front + 1, -lip_h], [y_front, -lip_h + 1], h: 160) at {x: -80, y: 0, z: 0} along +x\n  leg   = add polygon([y0, 0], [foot_y, -leg_h], [foot_y + leg_t, -leg_h], [y0 + leg_t + 2, 0], h: 160) at {x: -80, y: 0, z: 0} along +x\n  brace = add polygon([foot_y + 1, -leg_h + 4], [foot_y + leg_t, -leg_h], [y_back - 4, 0], [y_back - 10, 0], h: 160) at {x: -80, y: 0, z: 0} along +x\n  fence = add polygon([y_front, t], [y_front, t + fence_h], [y_front + 2, t + fence_h], [y_front + 4, t], h: 160) at {x: -80, y: 0, z: 0} along +x\n  soft  = chamfer fence.top.edges 0.6\n}\n";

#[test]
fn every_binding_edge_of_a_bed_face_is_named_and_one_chamfer_clears_them() {
    let m = verified(SHELF);
    let w: Vec<_> = m.diags.iter().filter(|d| d.code == "W0755").collect();
    assert_eq!(w.len(), 1, "{}", digest(&m, SHELF, "t.weave"));
    assert!(w[0].message.contains("`seat` edge") && w[0].message.contains("`leg` edge"), "{}", w[0].message);
    let fix = w[0].fix.clone().unwrap();
    assert!(fix.contains(&format!("`foot = chamfer edges(seat.side(-x), [seat, lip, leg]) 0.4`{BUILDS}")), "{fix}");
    offered_clears(&m, SHELF, "W0755");
}

#[test]
fn a_chamfer_meeting_an_earlier_one_is_offered_as_that_one_taking_more_edges() {
    // `foot2` chamfers the lip's bed edge: a second chamfer on the same face would meet it at
    // the corners, so the fix widens `foot2` instead.
    let k = SHELF.rfind("}\n").unwrap();
    let src = format!("{}  foot2 = chamfer edges(seat.side(-x), lip) 0.4\n{}", &SHELF[..k], &SHELF[k..]);
    let m = verified(&src);
    let w = m.diags.iter().find(|d| d.code == "W0755").unwrap_or_else(|| panic!("{}", digest(&m, &src, "t.weave")));
    let fix = w.fix.clone().unwrap();
    assert!(fix.contains(&format!("`foot2 = chamfer edges(seat.side(-x), [lip, seat, leg]) 0.4`{BUILDS}")), "{fix}");
    offered_clears(&m, &src, "W0755");
}

#[test]
fn an_auto_side_part_is_chamfered_on_the_side_it_turns_to_as_well() {
    // Chamfering the holes on the bed face alone turns `print: auto` over onto the other
    // face, where the pin binds again: the fix takes both faces' hole edges.
    let src = "part bar material PLA print: auto {\n  b = box(60, 4, h: 12)\n  holes = cut hole(d: 3.2) at [{x: -20, y: 0, z: 6}, {x: 20, y: 0, z: 6}] along +y through\n}\npart pin reference {\n  p = cylinder(d: 3, h: 10) at {x: -20, y: -5, z: 6} along +y\n}\n";
    let m = verified(src);
    let w = m.diags.iter().find(|d| d.code == "W0755").unwrap_or_else(|| panic!("{}", digest(&m, src, "t.weave")));
    assert!(w.fix.as_deref().unwrap().contains(BUILDS), "{:?}", w.fix);
    offered_clears(&m, src, "W0755");
}

#[test]
fn a_gap_no_chamfer_clears_gets_numbers_to_widen_it() {
    // A 0.6 mm fin takes no 0.4 mm chamfer on both its bottom edges: the fix says how far to
    // move the neighbour instead, and offers no line it could not check.
    let src = "part wall reference {\n  w = box(40, 10, h: 30) at {x: 0, y: 5.4, z: 0}\n}\npart fin material PLA print: -z {\n  c = box(40, 0.6, h: 20)\n}\n";
    let m = evaluate(src);
    let w = m.diags.iter().find(|d| d.code == "W0755").unwrap_or_else(|| panic!("{}", digest(&m, src, "t.weave")));
    assert!(w.message.contains("`wall` is 0.1 mm beside it"), "{}", w.message);
    let fix = w.fix.clone().unwrap();
    assert!(fix.contains("widen the gap to 0.3 mm or more: move `wall` about 0.2 mm further off"), "{fix}");
    assert!(!fix.contains(" = chamfer"), "{fix}");
}

#[test]
fn a_design_that_prints_judges_every_made_part() {
    // `tee` has no `print:`, but `block` does: the design is printed, so `tee`'s overhang is
    // a warning, and N0610 says it is judged as modelled.
    let tee = "part tee material PLA {\n  stem = box(10, 10, h: 30)\n  arm = add box(40, 10, h: 5) at {x: 0, y: 0, z: 30}\n}\n";
    let m = evaluate(tee);
    assert!(!codes(&m).contains(&"W0751"), "{}", digest(&m, tee, "t.weave"));
    let n = m.notes.iter().find(|n| n.code == "N0610").unwrap_or_else(|| panic!("{}", digest(&m, tee, "t.weave")));
    assert!(n.text.contains("`tee`") && n.text.contains("notes, not warnings"), "{}", n.text);
    let src = format!("{tee}part block material PLA print: -z {{\n  b = box(10, 10, h: 10) at {{x: 50, y: 0, z: 0}}\n}}\n");
    let m = evaluate(&src);
    let w = m.diags.iter().find(|d| d.code == "W0751").unwrap_or_else(|| panic!("{}", digest(&m, &src, "t.weave")));
    assert_eq!(w.path.as_deref(), Some("tee"));
    let n = m.notes.iter().find(|n| n.code == "N0610").unwrap_or_else(|| panic!("{}", digest(&m, &src, "t.weave")));
    assert!(n.text.contains("`tee`") && n.text.contains("no `print:`") && !n.text.contains("`block`"), "{}", n.text);
}

#[test]
fn a_bridge_over_a_slot_a_pin_slides_in_is_not_told_to_narrow_it() {
    let src = "part base material PLA {\n  plate = box(78, 20, h: 3)\n  cheek = add box(67, 3, h: 8.5) at {x: 0, y: 5, z: 3}\n  track = cut slot(42.6, 3.4) on cheek.side(+y) at {x: 7, z: 7} through\n}\npart pin material PLA print: -y {\n  p = cylinder(d: 3, h: 10) at {x: -10, y: 0, z: 7} along +y\n}\nassembly {\n  pin slide +x range [0, 30]\n}\n";
    let m = evaluate(src);
    let w = m.diags.iter().find(|d| d.code == "W0752").unwrap_or_else(|| panic!("{}", digest(&m, src, "t.weave")));
    let fix = w.fix.clone().unwrap();
    assert!(!fix.contains("narrow the opening") && !fix.contains("add a rib") && !fix.contains("ribs under it"), "{fix}");
    assert!(fix.contains("`track` is the slot `pin` slides along") && fix.contains("vertical through-cut"), "{fix}");
    // With no joint through it, the same bridge gets the ribs.
    let still = src.replace("assembly {\n  pin slide +x range [0, 30]\n}\n", "");
    let m = evaluate(&still);
    let w = m.diags.iter().find(|d| d.code == "W0752").unwrap_or_else(|| panic!("{}", digest(&m, &still, "t.weave")));
    assert!(w.fix.as_deref().unwrap().contains("ribs under it"), "{:?}", w.fix);
}

#[test]
fn a_chamfer_too_small_for_the_gap_still_warns_and_is_made_bigger() {
    // A 0.1 mm chamfer moves the bed edge 0.15 mm off the wall: the first layer still flares
    // into it, so W0755 stays, and the fix makes that chamfer bigger in its own line.
    let src = "part wall reference {\n  w = box(40, 10, h: 30) at {x: 0, y: 5, z: 0}\n}\npart clip material PLA print: -z {\n  c = box(40, 5, h: 10) at {x: 0, y: -2.55, z: 0}\n  f1 = chamfer edges(c.bottom, c) 0.1\n}\n";
    let m = verified(src);
    let w = m.diags.iter().find(|d| d.code == "W0755").unwrap_or_else(|| panic!("{}", digest(&m, src, "t.weave")));
    assert!(w.message.contains("`wall` is 0.15 mm beside it"), "{}", w.message);
    let fix = w.fix.clone().unwrap();
    assert!(fix.contains(&format!("`f1 = chamfer edges(c.bottom, c) 0.4`{BUILDS}")) && fix.contains("in place of `f1`'s line"), "{fix}");
    offered_clears(&m, src, "W0755");
}

#[test]
fn a_slot_carried_along_a_fixed_rail_is_not_told_to_narrow_it() {
    // The slot is in the part that moves: the fixed rail runs through its channel, so a rib
    // across the channel would stop it just the same.
    let src = "part rail material PLA print: -z {\n  r = box(120, 24, h: 6)\n}\npart carriage material PLA print: -z {\n  block = box(30, 32, h: 14) at {x: 0, y: 0, z: -1}\n  channel = cut box(30, 24.8, h: 7) at {x: 0, y: 0, z: -1}\n}\nassembly {\n  carriage slide +x range [-30, 40]\n}\n";
    let m = evaluate(src);
    let w = m.diags.iter().find(|d| d.code == "W0752").unwrap_or_else(|| panic!("{}", digest(&m, src, "t.weave")));
    let fix = w.fix.clone().unwrap();
    assert!(!fix.contains("narrow the opening") && !fix.contains("add a rib") && !fix.contains("ribs under it"), "{fix}");
    assert!(fix.contains("`channel` is the slot `rail` runs along as `carriage` slides"), "{fix}");
    // The part itself is the wall: no split of it into a part of its own.
    assert!(!fix.contains("split `block`"), "{fix}");
}

#[test]
fn binding_edges_on_two_bed_faces_are_one_warning_with_one_chamfer() {
    // Two feet each beside the frame: one report per part and code is kept, so both faces'
    // edges go in the one warning, and one line chamfers them all (tried: it clears it).
    let src = "part frame reference {\n  w = box(100, 10, h: 30) at {x: 0, y: 10.1, z: 0}\n}\npart bracket material PLA print: -z {\n  a = box(20, 10, h: 10) at {x: -30, y: 0, z: 0}\n  b = add box(20, 10, h: 10) at {x: 30, y: 0, z: 0}\n  top = add box(80, 10, h: 3) at {x: 0, y: 0, z: 10}\n}\n".to_string();
    let m = verified(&src);
    let w: Vec<_> = m.diags.iter().filter(|d| d.code == "W0755").collect();
    assert_eq!(w.len(), 1, "{}", digest(&m, &src, "t.weave"));
    assert!(w[0].message.contains("`a.bottom`, `b.bottom`") && w[0].message.contains("`b` edge on `b.bottom`"), "{}", w[0].message);
    let fix = w[0].fix.clone().unwrap();
    assert!(fix.contains(&format!("`foot = chamfer edges([a.bottom, b.bottom], [a, b]) 0.4`{BUILDS}")), "{fix}");
    offered_clears(&m, &src, "W0755");
}
