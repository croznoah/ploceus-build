//! `fillet outside` keeps to its time budget and leaves modelled threads as modelled: what it
//! does not get to is listed (W0524, "not tried in the time budget") with a fix that says why,
//! and a thread's flanks, crest and run-outs are never rounded.
//! (Own test binary: it sets PLOCEUS_ROUND_BUDGET_S.)

use ploceus_eval::evaluate;

const KNOB: &str = "part knob material PLA {\n  body  = cylinder(d: 30, h: 15)\n  grip  = cut cylinder(d: 5, depth: 15) on body.top at circle(12, d: 31)\n  stem  = add thread(M10, l: 15, real: true) on body.bottom\n  round = fillet outside 1\n}\n";

#[test]
fn thread_edges_are_left_as_modelled_and_the_budget_is_kept() {
    // Each build below is made afresh, not taken from the build cache.
    unsafe { std::env::set_var("PLOCEUS_NO_CACHE", "1") };
    // Within its budget: everything but the thread is rounded, and the summary says so.
    // A generous budget: this half of the test is about what is rounded, not about time (a
    // loaded machine must not send it down the fallback below).
    unsafe { std::env::set_var("PLOCEUS_ROUND_BUDGET_S", "50") };
    let m = evaluate(KNOB);
    let r = ploceus_eval::digest(&m, KNOB, "knob.weave");
    assert_eq!(m.errors(), 0, "{r}");
    assert!(r.contains("fillet 1 on outside: 82 edges, 9 thread edges left as modelled"), "{r}");
    // (The print note names the thread's flanks for the support they need: not the fillet's.)
    let fillet_said: String = r.lines().filter(|l| !l.starts_with("note[N0604] print:")).collect();
    assert!(!fillet_said.contains("stem.flank") && !fillet_said.contains("stem.runout"), "a thread edge was tried: {r}");
    assert!(!r.contains("W0524"), "{r}");
    let whole = m.parts[0].body.clone().unwrap();
    // Nothing sharp is left outside but the thread's own edges.
    let sharp = |b: &ploceus_kernel::Body| -> Vec<String> {
        (0..b.edges.len() as u32)
            .map(ploceus_kernel::EdgeId)
            .filter(|&e| ploceus_kernel::edge_is_sharp_outside(b, e))
            .map(|e| b.edge_faces(e).iter().map(|f| b.faces[f.ix()].tag.to_string()).collect::<Vec<_>>().join("/"))
            .filter(|t| !t.contains("stem.") && !t.contains("round.face/round."))
            .collect()
    };
    assert!(sharp(&whole).is_empty(), "{:?}", sharp(&whole));

    // The first try (all at once) given no time: the edges are rounded in groups instead, and
    // the groups meet: the same solid as all at once, nothing left sharp where they meet.
    unsafe { std::env::set_var("PLOCEUS_ROUND_FIRST_SHARE", "0") };
    let m = evaluate(KNOB);
    unsafe { std::env::remove_var("PLOCEUS_ROUND_FIRST_SHARE") };
    unsafe { std::env::remove_var("PLOCEUS_ROUND_BUDGET_S") };
    let r = ploceus_eval::digest(&m, KNOB, "knob.weave");
    assert_eq!(m.errors(), 0, "{r}");
    assert!(r.contains("fillet 1 on outside: 82 edges, 9 thread edges left as modelled"), "{r}");
    assert!(!r.contains("W0524"), "{r}");
    let grouped = m.parts[0].body.clone().unwrap();
    assert!(sharp(&grouped).is_empty(), "left sharp where the groups meet: {:?}", sharp(&grouped));
    let (vw, vg) = (ploceus_kernel::mass_props(&whole).volume, ploceus_kernel::mass_props(&grouped).volume);
    assert!((vw - vg).abs() < 0.5, "all at once {vw} mm3, in groups {vg} mm3");

    // No time at all: nothing is tried, and the error says why and what to do instead.
    unsafe { std::env::set_var("PLOCEUS_ROUND_BUDGET_S", "0.000001") };
    let m = evaluate(KNOB);
    unsafe { std::env::remove_var("PLOCEUS_ROUND_BUDGET_S") };
    let r = ploceus_eval::digest(&m, KNOB, "knob.weave");
    assert!(r.contains("W0524") && r.contains("not tried in the time budget"), "{r}");
    assert!(r.contains("E0520") && r.contains("in a line of their own"), "{r}");
    assert!(!r.contains("the kernel cannot round these edges yet"), "{r}");
}
