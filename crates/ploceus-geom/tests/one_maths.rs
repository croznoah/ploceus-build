//! Nothing a design's result depends on asks the system's own maths library, whose last bits
//! differ from one system to the next (see `ploceus_geom::math`).

use std::path::Path;

#[test]
fn results_do_not_depend_on_the_systems_maths_library() {
    const NAMES: &[&str] = &["sin", "cos", "tan", "sin_cos", "asin", "acos", "atan", "atan2", "sinh", "cosh", "tanh", "asinh", "acosh", "atanh", "exp", "exp2", "exp_m1", "ln", "ln_1p", "log", "log2", "log10", "powf", "hypot", "cbrt"];
    // The benchmark's own workload, which must stay what it was when its budgets were recorded.
    const ALLOWED: &[(&str, &str)] = &[("ploceus-cli/src/bench.rs", "(a * 6.0).sin()")];
    fn walk(dir: &Path, found: &mut Vec<String>) {
        for e in std::fs::read_dir(dir).unwrap().map(|e| e.unwrap().path()) {
            if e.is_dir() {
                walk(&e, found);
            } else if e.extension().is_some_and(|x| x == "rs") {
                let name = e.to_string_lossy().replace('\\', "/");
                for (i, line) in std::fs::read_to_string(&e).unwrap().lines().enumerate() {
                    let code = line.split("//").next().unwrap();
                    if NAMES.iter().any(|n| code.contains(&format!(".{n}("))) && !ALLOWED.iter().any(|(f, c)| name.ends_with(f) && code.contains(c)) {
                        found.push(format!("{name}:{}: {}", i + 1, line.trim()));
                    }
                }
            }
        }
    }
    let crates = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let mut found = Vec::new();
    for c in ["geom", "kernel", "eval", "sim", "cli"] {
        walk(&crates.join(format!("ploceus-{c}/src")), &mut found);
    }
    assert!(found.is_empty(), "use `.dsin()` and its kin from ploceus_geom::math:\n{}", found.join("\n"));
}
