//! Refusals that name their real cause: a blend with no room because an earlier blend narrowed
//! the face at the corner, and a profile side used up by the rounds at its two ends.

use panda_eval::fixes::{self, BUILDS};
use panda_eval::{Model, evaluate_in};
use std::time::Duration;

fn built(src: &str) -> Model {
    let mut m = evaluate_in(src, None);
    fixes::verify(&mut m, src, None, Duration::from_secs(120));
    m
}

/// A second chamfer at a corner an earlier one already cut into: the earlier one is named, and
/// the fix makes both in one line (tried), not just a smaller size.
#[test]
fn a_blend_narrowed_by_an_earlier_blend_says_so_and_offers_one_line() {
    let src = "part shelf {\n  seat  = box(60, 31.1, h: 4) at {x: 0, y: 12.75, z: 0}\n  lip   = add polygon([-2.8, 0], [-0.3, 0], [-0.3, -9], [-1.8, -9], [-2.8, -8], h: 60) at {x: -30, y: 0, z: 0} along +x\n  foot  = chamfer edges(seat.side(-x), seat) 0.4\n  foot2 = chamfer edges(seat.side(-x), lip) 0.4\n}\n";
    let m = built(src);
    let d = m.diags.iter().find(|d| d.code == "E0520").unwrap_or_else(|| panic!("{:?}", m.diags.iter().map(|d| &d.message).collect::<Vec<_>>()));
    assert!(d.message.contains("`foot` already cut into seat.side(-x) at this corner"), "{}", d.message);
    let fix = d.fix.clone().unwrap();
    let line = "foot = chamfer edges(seat.side(-x), [seat, lip]) 0.4";
    assert!(fix.contains(&format!("`{line}`{BUILDS}")), "{fix}");
    // Applied, both lines become that one, and it builds.
    let applied = fixes::apply_offered(&m, d, src, line).expect("applies");
    assert!(!applied.contains("foot2"), "{applied}");
    assert_eq!(evaluate_in(&applied, None).errors(), 0, "{applied}");
}
