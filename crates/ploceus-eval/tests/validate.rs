//! Every build validates its parts (E0598 broken solids, W0598 slivers, at the line that made
//! them), and every feature line has a time budget (E0597).

use ploceus_eval::{Status, evaluate};
use std::time::{Duration, Instant};
use ploceus_eval_testmods::timing;

fn rendered(m: &ploceus_eval::Model, src: &str) -> String {
    m.diags.iter().map(|d| d.render(src, "t.weave")).collect()
}

#[test]
fn coils_running_through_each_other_are_an_error_at_the_sweep() {
    // A pitch of 4 under a wire 8 thick: each turn runs through the next.
    let src = "part p material PLA {\n  coil = sweep(circle(d: 8), along: helix(d: 20, pitch: 4, turns: 3))\n}\n";
    let m = evaluate(src);
    let r = rendered(&m, src);
    let d = m.diags.iter().find(|d| d.code == "E0598").unwrap_or_else(|| panic!("{r}"));
    assert_eq!(d.path.as_deref(), Some("p.coil"));
    assert!(d.message.contains("faces pass through each other") && d.message.contains("coil.side"), "{r}");
    assert!(d.fix.as_ref().unwrap().contains("helix's pitch"), "{r}");
    assert!(r.contains("t.weave:2:3"), "{r}");
    // A pitch wider than the wire is fine.
    let ok = evaluate("part p material PLA {\n  coil = sweep(circle(d: 3), along: helix(d: 20, pitch: 5, turns: 3))\n}\n");
    assert!(!ok.diags.iter().any(|d| d.code.ends_with("0598")), "{:?}", ok.diags);
}

#[test]
fn near_coincident_cuts_warn_of_a_sliver_at_the_second_cut() {
    let src = "part p material PLA {\n  body = box(40, 20, h: 10)\n  a = cut box(10, 30, h: 20) on body.top at {x: 5} through\n  b = cut box(10, 30, h: 20) on body.top at {x: 15.0004} through\n}\n";
    let m = evaluate(src);
    let r = rendered(&m, src);
    let d = m.diags.iter().find(|d| d.code == "W0598").unwrap_or_else(|| panic!("{r}"));
    assert_eq!(d.path.as_deref(), Some("p.b"), "{r}");
    assert!(d.message.contains("sliver only 4.0e-4 mm wide"), "{r}");
    assert!(r.contains("t.weave:4:3"), "{r}");
    assert_eq!(m.errors(), 0, "a sliver is a warning: {r}");
    // The checked note does not contradict the warning.
    let digest = ploceus_eval::digest(&m, src, "t.weave");
    assert!(!digest.contains("no slivers)") && digest.contains("slivers found, see W0598"), "{digest}");
    // Flush cuts make no sliver.
    let flush = evaluate(&src.replace("15.0004", "15"));
    assert!(!flush.diags.iter().any(|d| d.code == "W0598"));
}

#[test]
fn every_example_validates_clean() {
    let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../../examples");
    let mut files: Vec<std::path::PathBuf> = Vec::new();
    for dir in [root.to_string(), format!("{root}/designs")] {
        for e in std::fs::read_dir(&dir).unwrap().flatten() {
            if e.path().extension().is_some_and(|x| x == "weave") {
                files.push(e.path());
            }
        }
    }
    files.push(format!("{root}/gear_pair/design.weave").into());
    files.push(format!("{root}/pcb_enclosure/design.weave").into());
    assert!(files.len() >= 20);
    for f in files {
        let src = std::fs::read_to_string(&f).unwrap();
        let m = ploceus_eval::evaluate_in(&src, f.parent());
        let bad: Vec<String> = m.diags.iter().filter(|d| matches!(d.code, "E0597" | "E0598" | "W0598")).map(|d| d.render(&src, "x")).collect();
        assert!(bad.is_empty(), "{}: {}", f.display(), bad.join("\n"));
        let digest = ploceus_eval::digest(&m, &src, "x");
        assert!(digest.contains("the solids are valid (closed, manifold, outward, no faces crossing, no slivers)"), "{}", f.display());
    }
}

#[test]
fn a_line_out_of_time_is_refused_and_the_part_kept_as_it_was() {
    // With no time at all, the first line (an extrusion, which never needs to stop) builds;
    // the cut after it is a boolean, which checks its budget, and is refused.
    let src = "part p material PLA {\n  body = box(60, 60, h: 10)\n  holes = cut hole(d: 3) on body.top at grid(8, 8, 6) through\n  mark = cut hole(d: 2, depth: 1) on body.top at {x: 25, y: 25}\n}\n";
    let slow = timing::starved();
    let t = Instant::now();
    let m = ploceus_kernel::budget::with_feature_limit(Duration::ZERO, || evaluate(src));
    assert!(t.elapsed() < timing::limit(Duration::from_secs(5), slow), "{:?}", t.elapsed());
    let r = rendered(&m, src);
    let p = &m.parts[0];
    assert_eq!(p.features[0].status, Status::Ok, "{r}");
    assert_eq!(p.features[1].status, Status::Failed, "{r}");
    let d = m.diags.iter().find(|d| d.code == "E0597").unwrap_or_else(|| panic!("{r}"));
    assert_eq!(d.path.as_deref(), Some("p.holes"));
    assert!(d.message.starts_with("`holes` stopped after") && d.message.contains("time budget") && d.message.contains("boolean"), "{r}");
    assert!(d.fix.as_ref().unwrap().contains("PLOCEUS_FEATURE_BUDGET_S"), "{r}");
    // The part is the box as it was before the refused line.
    let v = p.mass_props().unwrap().volume;
    assert!((v - 36_000.0).abs() < 1e-6, "{v}");
    // With the normal budget it all builds.
    let m = evaluate(src);
    assert!(m.diags.iter().all(|d| d.code != "E0597"), "{}", rendered(&m, src));
}

#[test]
fn a_sweep_whose_path_crosses_itself_is_an_error_saying_so() {
    // The path doubles back across its own first leg: the tube runs through itself at (20, 0).
    let src = "part p material PLA {\n  w = sweep(circle(d: 4), along: path([0,0,0],[40,0,0],[40,20,0],[20,20,0],[20,-20,0], r: 5))\n}\n";
    let m = evaluate(src);
    let r = rendered(&m, src);
    let d = m.diags.iter().find(|d| d.code == "E0598").unwrap_or_else(|| panic!("{r}"));
    assert_eq!(d.path.as_deref(), Some("p.w"), "{r}");
    assert!(d.message.contains("passes through itself") || d.message.contains("pass through each other"), "{r}");
    let fix = d.fix.as_ref().unwrap();
    assert!(fix.contains("path must not cross itself"), "{fix}");
    assert!(r.contains("t.weave:2:3"), "{r}");
    // Lifted so the last leg passes over the first, it is a valid solid.
    let ok = evaluate("part p material PLA {\n  w = sweep(circle(d: 4), along: path([0,0,0],[40,0,0],[40,20,0],[20,20,6],[20,-20,6], r: 5))\n}\n");
    assert!(!ok.diags.iter().any(|d| d.code == "E0598"), "{:?}", ok.diags);
}

#[test]
fn a_short_budget_reads_in_milliseconds() {
    let src = "part p material PLA {\n  body = box(30, 30, h: 10)\n  h = cut hole(d: 3) on body.top at grid(4, 4, 5) through\n}\n";
    let m = ploceus_kernel::budget::with_feature_limit(Duration::from_millis(1), || evaluate(src));
    let d = m.diags.iter().find(|d| d.code == "E0597").unwrap_or_else(|| panic!("{}", rendered(&m, src)));
    assert!(d.message.contains("its time budget (1 ms)"), "{}", d.message);
    assert!(!d.message.contains("0.0 s"), "{}", d.message);
}
