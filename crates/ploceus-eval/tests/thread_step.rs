//! Modelled threads that screw together: turned in step by `mates`, told how to be when they
//! are not, swept in a sensible time when they jam, and close fits that slide apart.

use ploceus_eval::{Model, evaluate};

/// A nut and a bolt on one axis; `extra` goes inside the bolt's `thread(…)`, `at` is where the
/// bolt's head starts.
fn pair(at: f64, extra: &str, after: &str) -> String {
    format!(
        "part nut material PLA {{\n  body = box(20, 20, h: 8)\n  thread = cut thread(d: 10.4, pitch: 1.5, depth: 10, real: true) on body.top\n}}\npart bolt material PLA {{\n  head = cylinder(d: 16, h: 4) at {{x: 0, y: 0, z: {at}}}\n  thread = add thread(d: 10, pitch: 1.5, l: 18, real: true{extra}) on head.top\n}}\n{after}"
    )
}
fn has(m: &Model, code: &str) -> bool {
    m.diags.iter().any(|d| d.code == code)
}
fn fix(m: &Model, code: &str) -> String {
    m.diags.iter().find(|d| d.code == code).and_then(|d| d.fix.clone()).unwrap_or_else(|| panic!("no {code} with a fix in {:?}", m.diags))
}

#[test]
fn mates_turns_a_thread_into_step_wherever_it_stands() {
    // A pitch of 1.5: these start at four different places along the turn.
    for at in [-6.0, -6.3, -6.75, -7.2] {
        let m = evaluate(&pair(at, ", mates: nut.thread", "check gap(bolt, nut) >= 0.05\n"));
        assert_eq!(m.errors(), 0, "{:?}", m.diags);
        assert!(!has(&m, "W0520"), "at {at}: {:?}", m.diags);
        assert_eq!(m.checks[0].pass, Some(true), "at {at}: {:?}", m.checks[0]);
    }
}

#[test]
fn threads_out_of_step_are_told_how_to_mesh() {
    // One of two places half a pitch apart is out of step whatever the other is.
    let told = [-6.0, -6.75].iter().filter(|&&at| {
        let m = evaluate(&pair(at, "", ""));
        has(&m, "W0520") && fix(&m, "W0520").contains("add `mates: nut.thread` inside the `thread(…)` of `bolt.thread`")
    });
    assert!(told.count() >= 1);
}

#[test]
fn mates_says_what_is_wrong() {
    let err = |src: &str| evaluate(src).diags.iter().find(|d| d.code == "E0576").map(|d| d.message.clone()).unwrap_or_else(|| panic!("no E0576 for {src}"));
    let ok = pair(-6.0, ", mates: nut.thread", "");
    assert!(err(&ok.replace("mates: nut.thread", "mates: nut.body")).contains("not a modelled thread"));
    assert!(err(&ok.replace("mates: nut.thread", "mates: 3")).contains("names the thread on another part"));
    assert!(err(&ok.replace("d: 10, pitch: 1.5", "d: 10, pitch: 1.25")).contains("pitch"));
    assert!(err(&ok.replace("real: true, mates", "mates")).contains("no helix"));
    assert!(err(&ok.replace("{x: 0, y: 0, z: -6}", "{x: 3, y: 0, z: -6}")).contains("not on one axis"));
}

#[test]
fn jammed_threads_are_swept_once_not_step_by_step() {
    // The exact solid jammed threads share is slow to work out: once is enough.
    let at = if has(&evaluate(&pair(-6.0, "", "")), "W0520") { -6.0 } else { -6.75 };
    let m = evaluate(&pair(at, "", "assembly {\n  bolt screw +z at {x: 0, y: 0, z: 0} lead 1.5 range [0, 720]\n}\n"));
    let d = m.diags.iter().find(|d| d.code == "W0570").unwrap_or_else(|| panic!("{:?}", m.diags));
    assert!(d.message.contains("`bolt` runs into `nut`") && d.message.contains("bolt.thread"), "{}", d.message);
}

#[test]
fn a_joint_can_name_a_part_called_screw() {
    let src = "part base material PLA {\n  b = box(20, 20, h: 2)\n}\npart screw material PLA {\n  b = box(4, 4, h: 4) at {x: 0, y: 0, z: 5}\n}\npart belt material PLA {\n  b = box(4, 4, h: 4) at {x: 0, y: 0, z: 10}\n}\npart cap material PLA {\n  b = box(4, 4, h: 4) at {x: 0, y: 0, z: 15}\n}\nassembly {\n  screw slide +y range [0, 5]\n  belt with screw\n  cap slide +y follows screw ratio 0.00486\n}\n";
    let m = evaluate(src);
    assert_eq!(m.errors(), 0, "{:?}", m.diags);
    assert_eq!(m.joints[0].carries, ["belt"]);
    assert!(m.notes.iter().any(|n| n.text.contains("`cap` following at 0.00486x")), "{:?}", m.notes);
}

#[test]
fn a_close_fit_slides_apart() {
    // A ring 0.01 mm loose on a stepped shaft comes off the thin end.
    let src = "part shaft material PLA {\n  thin = cylinder(d: 7.98, h: 60)\n  core = add cylinder(d: 45, h: 20) at {x: 0, y: 0, z: 0}\n  back = add cylinder(d: 45, h: 5) at {x: 0, y: 0, z: 0}\n}\npart ring reference {\n  body = cylinder(d: 22, h: 7) at {x: 0, y: 0, z: 25}\n  bore = cut hole(d: 8) on body.top through\n}\n";
    let m = evaluate(src);
    assert!(!has(&m, "W0577"), "{:?}", m.diags);
    // Held at both ends it does not.
    let held = src.replace("  back = add cylinder(d: 45, h: 5) at {x: 0, y: 0, z: 0}\n", "  back = add cylinder(d: 45, h: 5) at {x: 0, y: 0, z: 40}\n");
    assert!(has(&evaluate(&held), "W0577"));
}
