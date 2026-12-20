//! A design whose requirements ask for a look must state it as a `check looks(…)` (W0599), and
//! a stated look stays a warning until what the views show is written down (W0553).

fn codes(m: &panda_eval::Model) -> Vec<&str> {
    m.diags.iter().map(|d| d.code).collect()
}

const BODY: &str = "part body color \"galaxy black\" {\n  b = rounded_box(size(40, 30), h: 20, r: 6)\n}\n";

#[test]
fn a_look_asked_for_and_not_stated_warns_at_the_line_that_asked() {
    let src = format!("design buddy \"A desk buddy\"\n// holds two pens\n// it should look like a little whale\n{BODY}");
    let m = panda_eval::evaluate(&src);
    assert_eq!(codes(&m), ["W0599"]);
    let d = &m.diags[0];
    assert_eq!(&src[d.span.start as usize..d.span.end as usize], "// it should look like a little whale");
    assert!(d.message.contains("look like"), "{}", d.message);
    let fix = d.fix.as_deref().unwrap_or_default();
    assert!(fix.contains("check looks(") && fix.contains("seen:"), "{fix}");
    // The title counts too.
    let m = panda_eval::evaluate(&format!("design buddy \"A cute desk buddy\"\n{BODY}"));
    assert_eq!(codes(&m), ["W0599"]);
}

#[test]
fn a_stated_look_moves_on_to_being_judged() {
    let asked = "design buddy \"A cute desk buddy\"\n";
    let m = panda_eval::evaluate(&format!("{asked}{BODY}check looks(\"front: a rounded block, soft corners\")\n"));
    assert_eq!(codes(&m), ["W0553"], "stated but not judged yet");
    let m = panda_eval::evaluate(&format!("{asked}{BODY}check looks(\"front: a rounded block, soft corners\", seen: \"front: a dark rounded rectangle with soft corners all round\")\n"));
    assert!(codes(&m).is_empty(), "{:?}", codes(&m));
}

#[test]
fn requirements_without_a_look_do_not_warn() {
    let src = format!("design tray \"A tray for M3 screws\"\n// holds 20 screws, fits a drawer 30 mm deep\n// the lid should look down onto the slots\n{BODY}");
    let m = panda_eval::evaluate(&src);
    assert!(codes(&m).is_empty(), "{:?}", codes(&m));
}
