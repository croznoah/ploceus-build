//! FEA answers are a function of the part and its loads only. Under heavy machine load the
//! fine FEA of the u19 shelf once gave a safety factor of 9.62 or 33.5 (654 on a quiet machine):
//! refinement and the solver stopped at the wall-clock budget, so how far they got set the
//! answer. Now the budget only decides whether a check answers: starved of time, each FEA check
//! gives the same figure or a skip that says it did not finish within its budget, or (a
//! refinement out of time) the first mesh's figures, labelled as such and the same at every
//! budget that gets that far.

use ploceus_eval::evaluate;
use ploceus_eval_testmods::timing;

/// Not a clean beam (the web makes two load paths), so both the build's FEA and fine FEA run.
const HOOK: &str = r#"design hook_side "wall hook: an arm out of a plate, a strap pulls sideways near the tip"
part hook material PETG {
  plate = box(40, 4, h: 50) at {x: 0, y: 2, z: 0}
  arm   = add box(10, 40, h: 8) at {x: 0, y: 24, z: 0}
  web   = add box(4, 20, h: 20) at {x: 0, y: 14, z: 10}
}
fixed hook.plate.side(-y)
load 15 N at {x: 5, y: 40, z: 0} toward +x
check safety_factor(hook) >= 3
check deflection(hook, at: {x: 5, y: 40, z: 0}) <= 1 mm
check safety_factor(hook, fine: true) >= 3
"#;

/// Each FEA check's pass and detail up to its tier note (the figures; the bracket after them
/// holds the run's time), built with the simulation budgets scaled by `scale`.
/// Whether check `text` answered from FEA's first mesh only (its refinement out of time).
fn c_first(got: &[(String, Option<bool>, String, bool)], text: &str) -> bool {
    got.iter().any(|g| g.0 == text && g.3)
}

fn run(scale: f64) -> Vec<(String, Option<bool>, String, bool)> {
    ploceus_eval::sim::fea::set_cache_dir(None);
    ploceus_eval::sim::fea::clear_memo();
    ploceus_eval::sim::set_test_budget_scale(scale);
    // (a different text each time: the evaluator keeps whole builds by their text)
    let m = evaluate(&format!("{HOOK}// budgets x{scale}\n"));
    m.checks
        .iter()
        .map(|c| {
            let figures = c.detail.split(" [").next().unwrap_or("").to_string();
            (c.text.clone(), c.pass, if c.pass.is_some() { figures } else { c.detail.clone() }, c.detail.contains("first mesh only, estimated error"))
        })
        .collect()
}

#[test]
fn starved_fea_gives_the_same_figures_or_says_it_ran_out_of_time() {
    let slow = timing::starved();
    let _turn = ploceus_eval::sim::fea::test_turn(slow);
    // ample time (the budgets times 10, and this thread's share of a busy machine)
    let full = run(10.0 * slow);
    assert_eq!(full.len(), 3);
    for (text, pass, detail, _) in &full {
        assert_eq!(*pass, Some(true), "{text}: {detail}");
        assert!(detail.contains(" is "), "{text}: {detail}");
    }
    let mut refused = 0;
    // A refinement out of time answers with the first mesh, labelled so: those figures are the
    // first mesh's, the same at every budget that gets that far.
    let mut first: std::collections::HashMap<String, (Option<bool>, String)> = std::collections::HashMap::new();
    // a 2 ms to 6 s fine budget, 0.2 ms to 600 ms for the build's FEA
    for scale in [0.0001, 0.003, 0.02, 0.1, 0.3] {
        let got = run(scale);
        for ((text, pass, detail, _), (_, pass0, detail0, _)) in got.iter().zip(&full) {
            eprintln!("x{scale}: {text}: {pass:?} {detail}");
            if pass.is_some() && c_first(&got, text) {
                let seen = first.entry(text.clone()).or_insert_with(|| (*pass, detail.clone()));
                assert_eq!((pass, detail), (&seen.0, &seen.1), "x{scale}: {text}: the first mesh's figures changed with the budget");
            } else if detail.contains("by hand formulas") {
                // Far inside the limit, the section alone passes it, and says why FEA did not answer.
                assert_eq!(pass, pass0, "x{scale}: {text}: {detail}");
                refused += 1;
            } else if pass.is_some() {
                assert_eq!((pass, detail), (pass0, detail0), "x{scale}: {text}");
            } else {
                assert!(detail.contains("budget"), "x{scale}: {text}: {detail}");
                refused += 1;
            }
        }
    }
    ploceus_eval::sim::set_test_budget_scale(slow);
    // the shortest budgets cannot be met
    assert!(refused >= 3, "{refused} refusals");
}
