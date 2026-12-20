//! `fillet outside` keeps to its time budget and leaves modelled threads as modelled: what it
//! does not get to is listed (W0524, "not tried in the time budget") with a fix that says why,
//! and a thread's flanks, crest and run-outs are never rounded.
//! (Own test binary: it sets PANDA_ROUND_BUDGET_S.)

use panda_eval::evaluate;

const KNOB: &str = "part knob {\n  body  = cylinder(d: 30, h: 15)\n  grip  = cut cylinder(d: 5, depth: 15) on body.top at circle(12, d: 31)\n  stem  = add thread(M10, l: 15, real: true) on body.bottom\n  round = fillet outside 1\n}\n";

#[test]
fn thread_edges_are_left_as_modelled_and_the_budget_is_kept() {
    // Each build below is made afresh, not taken from the build cache.
    unsafe { std::env::set_var("PANDA_NO_CACHE", "1") };
    // Within its budget: everything but the thread is rounded, and the summary says so.
    let m = evaluate(KNOB);
    let r = panda_eval::digest(&m, KNOB, "knob.panda");
    assert_eq!(m.errors(), 0, "{r}");
    assert!(r.contains("fillet 1 on outside: 82 edges, 9 thread edges left as modelled"), "{r}");
    assert!(!r.contains("stem.flank") && !r.contains("stem.runout"), "a thread edge was tried: {r}");

    // The first try (all at once) given no time: the edges are rounded in groups instead.
    unsafe { std::env::set_var("PANDA_ROUND_FIRST_SHARE", "0") };
    let m = evaluate(KNOB);
    unsafe { std::env::remove_var("PANDA_ROUND_FIRST_SHARE") };
    let r = panda_eval::digest(&m, KNOB, "knob.panda");
    assert_eq!(m.errors(), 0, "{r}");
    assert!(r.contains("fillet 1 on outside: 82 edges, 9 thread edges left as modelled"), "{r}");

    // No time at all: nothing is tried, and the error says why and what to do instead.
    unsafe { std::env::set_var("PANDA_ROUND_BUDGET_S", "0.000001") };
    let m = evaluate(KNOB);
    unsafe { std::env::remove_var("PANDA_ROUND_BUDGET_S") };
    let r = panda_eval::digest(&m, KNOB, "knob.panda");
    assert!(r.contains("W0524") && r.contains("not tried in the time budget"), "{r}");
    assert!(r.contains("E0520") && r.contains("in a line of their own"), "{r}");
    assert!(!r.contains("the kernel cannot round these edges yet"), "{r}");
}
