//! A design whose requirements ask for a look must state it as a `check looks(…)` (W0599), and
//! a stated look is counted as left to judge until what the views show is written down.

fn codes(m: &ploceus_eval::Model) -> Vec<&str> {
    m.diags.iter().map(|d| d.code).collect()
}

const BODY: &str = "part body material PLA color \"galaxy black\" {\n  b = rounded_box(size(40, 30), h: 20, r: 6)\n}\n";

#[test]
fn a_look_asked_for_and_not_stated_warns_at_the_line_that_asked() {
    let src = format!("design buddy \"A desk buddy\"\n// holds two pens\n// it should look like a little whale\n{BODY}");
    let m = ploceus_eval::evaluate(&src);
    assert_eq!(codes(&m), ["W0599"]);
    let d = &m.diags[0];
    assert_eq!(&src[d.span.start as usize..d.span.end as usize], "// it should look like a little whale");
    assert!(d.message.contains("look like"), "{}", d.message);
    let fix = d.fix.as_deref().unwrap_or_default();
    assert!(fix.contains("check looks(") && fix.contains("seen:"), "{fix}");
    // The title counts too.
    let m = ploceus_eval::evaluate(&format!("design buddy \"A cute desk buddy\"\n{BODY}"));
    assert_eq!(codes(&m), ["W0599"]);
}

#[test]
fn a_stated_look_moves_on_to_being_judged() {
    let asked = "design buddy \"A cute desk buddy\"\n";
    let m = ploceus_eval::evaluate(&format!("{asked}{BODY}check looks(\"front: a rounded block, soft corners\")\n"));
    assert!(codes(&m).is_empty() && m.checks[0].detail.contains("`seen:`"), "stated but not judged yet");
    let m = ploceus_eval::evaluate(&format!("{asked}{BODY}check looks(\"front: a rounded block, soft corners\", seen: \"front: a dark rounded rectangle with soft corners all round\")\n"));
    assert!(codes(&m).is_empty(), "{:?}", codes(&m));
}

#[test]
fn requirements_without_a_look_do_not_warn() {
    let src = format!("design tray \"A tray for M3 screws\"\n// holds 20 screws, fits a drawer 30 mm deep\n// the lid should look down onto the slots\n{BODY}");
    let m = ploceus_eval::evaluate(&src);
    assert!(codes(&m).is_empty(), "{:?}", codes(&m));
}

#[test]
fn notes_inside_the_parts_are_not_requirements() {
    // The list is at the top; a working note further down that happens to say "looks like" is
    // not a look asked for.
    let src = "design tray \"A tray for M3 screws\"\n// holds 20 screws\npart body material PLA {\n  // looks like the floor needs to be thicker here\n  b = rounded_box(size(40, 30), h: 20, r: 6)\n}\n";
    let m = ploceus_eval::evaluate(src);
    assert!(codes(&m).is_empty(), "{:?}", codes(&m));
    // "pretty" meaning "quite" is not a look either; "a present" is.
    let m = ploceus_eval::evaluate(&format!("design t \"A kettle stand\"\n// pretty strong, it holds a full kettle\n{BODY}"));
    assert!(codes(&m).is_empty(), "{:?}", codes(&m));
    let src = format!("design t \"A pen pot\"\n// holds 6 pens\n// a present for my sister\n{BODY}");
    let m = ploceus_eval::evaluate(&src);
    assert_eq!(codes(&m), ["W0599"]);
    assert_eq!(&src[m.diags[0].span.start as usize..m.diags[0].span.end as usize], "// a present for my sister");
}

/// A shaft's `tail` and a crank's `nose` are not a figure's.
#[test]
fn a_shaft_with_a_tail_is_no_figure() {
    let m = ploceus_eval::evaluate("part screw material PLA {\n  shaft = cylinder(d: 10, h: 40)\n  tail = add cylinder(d: 8, h: 10) at {z: 40}\n  nose = add cylinder(d: 8, h: 10) at {z: -10}\n}\n");
    assert!(!codes(&m).contains(&"W0599"), "{:?}", m.diags);
}
