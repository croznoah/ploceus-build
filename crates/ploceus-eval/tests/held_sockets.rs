//! W0549 from a held device's own sockets, not from the wording of the requirements: run on
//! the agent-eval designs it was tuned against (agent-eval/runs), which keep their false
//! positives and negatives from regressing, and on library devices, which carry their socket.

use std::path::Path;

fn fires(rel: &str) -> bool {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../agent-eval/runs").join(rel);
    let src = std::fs::read_to_string(&path).unwrap();
    let m = ploceus_eval::evaluate_in(&src, path.parent());
    m.diags.iter().any(|d| d.code == "W0549")
}

#[test]
fn held_devices_without_their_socket_in_the_agent_eval_designs() {
    // A phone or earbuds case held with no socket modelled, where the judge failed the design
    // on charging or the plug: the comment keywords caught the first six; the last four said
    // nothing about charging in their requirements and were missed (nb5 and nb20 failed on it).
    for rel in [
        "nb14/n-vibe-cat-stand.weave",
        "nb17/n-vibe-cat-stand.weave",
        "nb19/n-vibe-cat-stand.weave",
        "nb25/n-vibe-cat-stand.weave",
        "nb18/n-charge-dock.weave",
        "nb20/n-charge-dock.weave",
        "nb5/n-vent-mount.weave",
        "nb20/n-junk-phone-edit.weave",
        "hb2-opus/h-phonestand.weave",
        "hb6-sonnet/h-phonestand.weave",
    ] {
        assert!(fires(rel), "{rel}: a held phone with no socket, not flagged");
    }
}

#[test]
fn no_warning_where_nothing_held_has_a_socket() {
    // The keyword match fired on these: a Pi case and a router mention USB-C, cable clips
    // mention USB cables. Nothing they hold is a device that charges through a socket. The
    // headphone stand's `phones` are headphones. The docks that model their ports are checked
    // by W0545/W0554 instead.
    for rel in [
        "b1/h-rpi.weave",
        "hb1-opus/h-rpi.weave",
        "hb6-sonnet/h-rpi.weave",
        "hb3-opus/h-cableclip.weave",
        "hb6-opus/h-cableclip.weave",
        "ho-opus/o-router.weave",
        "nb26/n-vibe-headphone.weave",
        "nb21/n-charge-dock.weave",
        "nb27/n-charge-dock.weave",
    ] {
        assert!(!fires(rel), "{rel}: W0549 with no held device lacking a socket");
    }
}

#[test]
fn a_library_device_carries_its_socket_and_it_is_checked() {
    let stand = "part stand material PLA {\n  base = box(90, 60, h: 10)\n  back = add box(90, 8, h: 60) on base.top at {y: 20}\n}\n";
    // Modelled by hand: W0549, whose fix names the library part with these sizes.
    let m = ploceus_eval::evaluate(&format!("{stand}part phone reference {{\n  p = box(75, 9, h: 150) at {{x: 0, y: 10, z: 10}}\n}}\n"));
    let d = m.diags.iter().find(|d| d.code == "W0549").expect("hand-made phone flagged");
    assert!(d.fix.as_deref().unwrap_or("").contains("std.phone(w: 75, h: 150, t: 9)"), "{:?}", d.fix);
    // From the library: no W0549, and its socket is checked at once (the base is in the way).
    let m = ploceus_eval::evaluate(&format!("{stand}part phone reference {{\n  p = std.phone(w: 75, h: 150, t: 9) at {{x: 0, y: 10, z: 10}}\n}}\n"));
    assert!(!m.diags.iter().any(|d| d.code == "W0549"));
    assert!(m.diags.iter().any(|d| d.code == "W0545" && d.message.contains("`phone.usb`") && d.message.contains("`stand`")), "{:?}", m.diags.iter().map(|d| &d.message).collect::<Vec<_>>());
    // Raised on a post that leaves the socket open (a plug-sized gap under it): no warning.
    let m = ploceus_eval::evaluate("part stand material PLA {\n  base = box(90, 60, h: 10)\n  back = add box(90, 8, h: 60) on base.top at {y: 20}\n  shelf = add box(90, 14, h: 40) on base.top at {y: 10}\n  gap = cut box(30, 14, h: 40) on base.top at {y: 10}\n}\npart phone reference {\n  p = std.phone(w: 75, h: 150, t: 9) at {x: 0, y: 10, z: 50}\n}\n");
    assert!(!m.diags.iter().any(|d| d.code == "W0549"), "{:?}", m.diags.iter().map(|d| &d.message).collect::<Vec<_>>());
    // Leaning in the stand, the fix still gives the phone's own sizes, not its tilted box.
    let m = ploceus_eval::evaluate(&format!("{stand}part phone reference {{\n  p = box(75, 9, h: 150) at {{x: 0, y: 10, z: 10}} tilt 20 toward +y\n}}\n"));
    let d = m.diags.iter().find(|d| d.code == "W0549").expect("leaning phone flagged");
    // (A box tilted at a point leans as a slanted prism, its sides 150 / cos-ish long: 151.6.)
    let fix = d.fix.as_deref().unwrap_or("");
    assert!(fix.contains("std.phone(w: 75, h: 151.6, t: 9)"), "{fix}");
    // A phone off on its own, for scale, is not held.
    let m = ploceus_eval::evaluate(&format!("{stand}part phone reference {{\n  p = box(75, 9, h: 150) at {{x: 200, y: 0, z: 0}}\n}}\n"));
    assert!(!m.diags.iter().any(|d| d.code == "W0549"));
}

#[test]
fn the_fix_keeps_the_way_the_device_is_held() {
    // A tablet held landscape (250 wide, 175 tall), leaning back: the fix keeps it landscape
    // (a portrait `std.tablet(w: 175, h: 250, …)` would change the design it replaces).
    let src = "part stand material PLA {\n  base = box(200, 120, h: 8)\n  back = add box(200, 10, h: 110) on base.top at {y: 10} tilt 20 toward +y\n}\npart ipad reference {\n  slab = box(250, 7, h: 175) at {x: 0, y: -30, z: 8} tilt 20 toward +y\n}\n";
    let m = ploceus_eval::evaluate(src);
    let fix = m.diags.iter().find(|d| d.code == "W0549").and_then(|d| d.fix.clone()).expect("held tablet flagged");
    assert!(fix.contains("std.tablet(w: 250, h: 17"), "{fix}");
    // The fix applied builds, and the socket is then checked (the stand's lip is right there).
    let fixed = src.replace("box(250, 7, h: 175)", "std.tablet(w: 250, h: 175, t: 7)");
    let m = ploceus_eval::evaluate(&fixed);
    assert!(m.diags.iter().all(|d| d.code != "W0549" && !d.code.starts_with('E')), "{:?}", m.diags.iter().map(|d| &d.message).collect::<Vec<_>>());
    // A phone lying flat on a charging pad: thickness upright, so `h` is its long side.
    let src = "part pad material PLA {\n  disc = cylinder(d: 90, h: 10)\n}\npart phone reference {\n  p = box(75, 160, h: 8) at {x: 0, y: 0, z: 10}\n}\n";
    let m = ploceus_eval::evaluate(src);
    let fix = m.diags.iter().find(|d| d.code == "W0549").and_then(|d| d.fix.clone()).expect("phone on a pad flagged");
    assert!(fix.contains("std.phone(w: 75, h: 160, t: 8)") && fix.contains("at {x: 0, y: -80, z: 14} along +y"), "{fix}");
    // Applied, it builds lying where the hand-made one lay, and its socket is checked.
    let fixed = src.replace("box(75, 160, h: 8) at {x: 0, y: 0, z: 10}", "std.phone(w: 75, h: 160, t: 8) at {x: 0, y: -80, z: 14} along +y");
    let m = ploceus_eval::evaluate(&fixed);
    assert!(m.diags.iter().all(|d| d.code != "W0549" && !d.code.starts_with('E')), "{:?}", m.diags.iter().map(|d| &d.message).collect::<Vec<_>>());
    let ph = m.parts.iter().find(|p| p.name == "phone").and_then(|p| p.body.as_ref()).and_then(|b| b.bounds()).unwrap();
    assert!((ph.0.y + 80.0).abs() < 1e-6 && (ph.1.y - 80.0).abs() < 1e-6 && (ph.0.z - 10.0).abs() < 1e-6, "{ph:?}");
}
