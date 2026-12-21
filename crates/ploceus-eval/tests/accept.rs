//! `accept W0752 flipped.track "why"`: a warning weighed and kept stays listed as a note with its
//! reason, out of the warning count; an accept that matches nothing warns; errors are never
//! accepted. (From the u21 scissor lift: its requested slot bridged too far, and the only way to
//! 0 warnings was to drop the slot.)

use ploceus_eval::{Model, digest, evaluate, fixes, json};
use std::time::Duration;

/// A slot cut along a wall that prints upside down: its roof bridges 39 mm (W0752).
const SLOT: &str = "design s \"slot bridge\"
part flipped print: flipped {
  plate  = box(78, 20, h: 3) at {x: 0, y: 40, z: 14.5}
  cheek  = add box(67, 3, h: 8.5) at {x: 0, y: 45, z: 6}
  track  = cut slot(42.6, 3.4) on cheek.side(+y) at {x: 7, z: 10} through
}
";

fn codes(m: &Model) -> Vec<&str> {
    m.diags.iter().map(|d| d.code).collect()
}

#[test]
fn the_slot_warns_without_an_accept() {
    let m = evaluate(SLOT);
    assert_eq!(codes(&m), ["W0752"], "{}", digest(&m, SLOT, "s.weave"));
}

#[test]
fn an_accepted_warning_is_a_note_with_its_reason_and_not_counted() {
    for line in ["accept W0752 flipped.track \"the slot was asked for; print with supports\"", "accept W0752 flipped \"the slot was asked for; print with supports\"", "accept W0752 \"the slot was asked for; print with supports\""] {
        let src = format!("{SLOT}{line}\n");
        let m = evaluate(&src);
        let d = digest(&m, &src, "s.weave");
        assert!(m.diags.is_empty(), "{line}\n{d}");
        assert!(d.contains("0 errors, 0 warnings (1 accepted)"), "{d}");
        let note = d.lines().find(|l| l.starts_with("note[N0590]")).unwrap_or_else(|| panic!("{d}"));
        assert!(note.starts_with("note[N0590] accepted W0752 `flipped` (\"the slot was asked for; print with supports\"): `flipped` lying on its +z side bridges too far"), "{note}");
        let j = json(&m);
        assert!(j.contains("\"warnings\":0"), "{j}");
        assert!(j.contains("\"accepted\":[{\"code\":\"W0752\",\"path\":\"flipped\""), "{j}");
        assert!(j.contains("\"reason\":\"the slot was asked for; print with supports\""), "{j}");
    }
}

#[test]
fn an_accept_that_matches_nothing_warns_and_suggests() {
    // A code the build does not report: near one it does.
    let src = format!("{SLOT}accept W0753 flipped \"why\"\n");
    let m = evaluate(&src);
    let d = digest(&m, &src, "s.weave");
    assert_eq!(codes(&m), ["W0752", "W0591"], "{d}");
    assert!(d.contains("warning[W0591] `accept W0753 flipped` matches no warning this build reports, so it accepts nothing (the warnings this build reports: W0752 flipped)"), "{d}");
    assert!(d.contains("= fix: did you mean `W0752`?"), "{d}");
    // A feature the warning is not about.
    let src = format!("{SLOT}accept W0752 flipped.plate \"why\"\n");
    let m = evaluate(&src);
    assert_eq!(codes(&m), ["W0752", "W0591"], "{}", digest(&m, &src, "s.weave"));
    // A warning since cured: the accept is stale.
    let cured = SLOT.replace("print: flipped", "");
    let src = format!("{cured}accept W0752 flipped \"why\"\n");
    let m = evaluate(&src);
    let d = digest(&m, &src, "s.weave");
    assert_eq!(codes(&m), ["W0591"], "{d}");
    assert!(d.contains("this build reports no warnings") && d.contains("remove this line"), "{d}");
}

#[test]
fn the_did_you_mean_fix_is_tried_and_builds() {
    let src = format!("{SLOT}accept W0753 flipped \"why\"\n");
    let mut m = evaluate(&src);
    fixes::verify(&mut m, &src, None, Duration::from_secs(5));
    let w = m.diags.iter().find(|d| d.code == "W0591").expect("W0591");
    assert_eq!(fixes::offered(w.fix.as_deref().unwrap_or("")), ["W0752"], "{:?}", w.fix);
}

#[test]
fn errors_notes_and_checks_cannot_be_accepted() {
    for (code, says) in [("E0520", "an error means the feature was not built"), ("N0604", "nothing to accept"), ("C0100", "nothing to accept")] {
        let src = format!("{SLOT}accept {code} flipped \"why\"\n");
        let m = evaluate(&src);
        let d = digest(&m, &src, "s.weave");
        assert_eq!(codes(&m), ["W0752", "W0592"], "{d}");
        assert!(d.contains(says) && d.contains("= fix: remove this `accept` line"), "{d}");
    }
    // An error stays an error whatever an accept says.
    let broken = format!("{SLOT}part bad {{\n  b = box(10, 10, h: -1)\n}}\naccept E0324 bad \"why\"\n");
    let m = evaluate(&broken);
    assert!(m.errors() > 0 && m.accepted.is_empty(), "{}", digest(&m, &broken, "s.weave"));
}

#[test]
fn an_accept_needs_a_reason() {
    let src = format!("{SLOT}accept W0752 flipped\n");
    let m = evaluate(&src);
    let d = digest(&m, &src, "s.weave");
    assert_eq!(codes(&m), ["E0101"], "{d}");
    assert!(d.contains("expected the reason the warning is kept, in quotes"), "{d}");
    assert!(d.contains("accept W0752 flipped \"why this warning is right for the design\""), "{d}");
}

/// An agent writes the accept the way the digest shows the warning: the code as `warning[W0752]`
/// or in lower case, the feature with the face the message names, a word before the place.
#[test]
fn an_accept_reads_the_forms_copied_from_the_digest() {
    for line in [
        "accept W0752 flipped.track.side(-z) \"the slot was asked for\"",
        "accept warning[W0752] flipped \"the slot was asked for\"",
        "accept w0752 flipped.track \"the slot was asked for\"",
        "accept W0752 at flipped.track \"the slot was asked for\"",
    ] {
        let src = format!("{SLOT}{line}\n");
        let m = evaluate(&src);
        let d = digest(&m, &src, "s.weave");
        assert!(m.diags.is_empty() && m.accepted.len() == 1, "{line}\n{d}");
    }
    // A face the warning is not about matches nothing.
    let src = format!("{SLOT}accept W0752 flipped.plate.side(+x) \"why\"\n");
    let m = evaluate(&src);
    assert_eq!(codes(&m), ["W0752", "W0591"], "{}", digest(&m, &src, "s.weave"));
    // A quoted code: the fix shows it bare.
    let src = format!("{SLOT}accept \"W0752\" flipped \"why\"\n");
    let m = evaluate(&src);
    let d = digest(&m, &src, "s.weave");
    assert_eq!(codes(&m), ["E0101"], "{d}");
    assert!(d.contains("without quotes") && d.contains("`accept W0752 … \"why\"`"), "{d}");
}

/// Written inside the part, an accept is refused with the line to write below it, naming the part.
#[test]
fn an_accept_inside_a_part_says_where_it_goes() {
    let src = SLOT.replace("  track  =", "  accept W0752 track \"the slot was asked for\"\n  track  =");
    let m = evaluate(&src);
    let d = digest(&m, &src, "s.weave");
    assert_eq!(codes(&m), ["E0101"], "{d}");
    assert!(d.contains("an `accept` line goes outside the part"), "{d}");
    let fixed = format!("{SLOT}accept W0752 flipped.track \"the slot was asked for\"\n");
    assert!(d.contains("`accept W0752 flipped.track \"the slot was asked for\"`"), "{d}");
    let m = evaluate(&fixed);
    assert!(m.diags.is_empty() && m.accepted.len() == 1, "{}", digest(&m, &fixed, "s.weave"));
}

/// A variant where the accepted warning does not arise does not call the accept stale: whether
/// it matches is judged on the design.
#[test]
fn a_variant_without_the_warning_does_not_call_the_accept_stale() {
    let src = SLOT.replace("slot(42.6, 3.4)", "slot(len, 3.4)").replace("part flipped", "param len = 42.6 in 5..50\npart flipped")
        + "variant short { len: 10 }\naccept W0752 flipped.track \"the slot was asked for\"\n";
    let m = evaluate(&src);
    let d = digest(&m, &src, "s.weave");
    assert!(m.diags.is_empty() && m.accepted.len() == 1, "{d}");
    assert!(!d.contains("W0591"), "{d}");
}
