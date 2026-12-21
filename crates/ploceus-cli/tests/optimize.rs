//! `ploceus optimize` and `ploceus sweep` on simulation results: the lightest arm that meets a
//! deflection limit (closed form: F L³ / 3 E I), constraints given on the command line, the
//! active constraints named, and the time budget kept.

use std::process::Command;

fn ploceus(args: &[&str]) -> (i32, String, String) {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let out = Command::new(env!("CARGO_BIN_EXE_ploceus")).current_dir(&root).args(args).output().unwrap();
    (out.status.code().unwrap_or(-1), String::from_utf8_lossy(&out.stdout).into_owned(), String::from_utf8_lossy(&out.stderr).into_owned())
}

fn best(out: &str, name: &str) -> f64 {
    let line = out.lines().find(|l| l.starts_with("best:")).unwrap_or_else(|| panic!("no best line:\n{out}"));
    let at = line.find(&format!("{name}=")).unwrap() + name.len() + 1;
    line[at..].split_whitespace().next().unwrap().parse().unwrap()
}

#[test]
fn the_lightest_arm_meets_its_deflection_limit_and_names_it_active() {
    let (code, out, err) = ploceus(&["optimize", "examples/optimize_hook.weave", "--vary", "arm_t=4:9:1", "--minimize", "mass", "--require", "checks"]);
    assert_eq!(code, 0, "{out}\n{err}");
    // Closed form for the 10 mm wide arm, 60 mm from the plate to the load, PLA E 3000 MPa:
    // 10 N · 60³ / (3 · 3000 · 10 t³ / 12) = 1 mm at t = 6.6 mm (the FEA that confirms it
    // counts the plate's give too, so a little thicker).
    let t = best(&out, "arm_t");
    assert!((6.4..7.6).contains(&t), "arm_t {t}\n{out}");
    let defl = out.lines().find(|l| l.contains("deflection(hook") && (l.trim_start().starts_with("ACTIVE") || l.trim_start().starts_with("slack"))).unwrap_or_else(|| panic!("{out}"));
    assert!(defl.trim_start().starts_with("ACTIVE"), "{out}");
    assert!(defl.contains("% from the limit") && defl.contains('['), "the value, margin and tier are given: {defl}");
    let sf = out.lines().find(|l| l.contains("safety_factor(hook) >= 2:")).unwrap();
    assert!(sf.trim_start().starts_with("slack"), "{out}");
    assert!(out.contains("set it: `param arm_t ="), "{out}");
    assert!(out.contains("confirmed with the full tiered simulations"), "{out}");
}

#[test]
fn a_constraint_from_the_command_line_can_be_the_one_that_holds_it() {
    // Without the design's own checks, only what is required here limits it.
    let (code, out, err) = ploceus(&["optimize", "examples/optimize_hook.weave", "--vary", "arm_t=3:9:1.5", "--minimize", "volume", "--require", "safety_factor(hook) >= 4"]);
    assert_eq!(code, 0, "{out}\n{err}");
    let sf = out.lines().find(|l| l.contains("safety_factor(hook) >= 4:")).unwrap_or_else(|| panic!("{out}"));
    assert!(sf.trim_start().starts_with("ACTIVE"), "{out}");
    assert!(!out.lines().any(|l| l.contains("deflection(hook") && (l.contains("ACTIVE") || l.contains("slack"))), "the design's own checks were not asked for: {out}");
    // Safety factor = yield / (6 M / w t²) with M = 10 N · 60 mm: 4 at t = 4.9 mm on a 10 mm arm.
    let t = best(&out, "arm_t");
    assert!((4.5..6.1).contains(&t), "arm_t {t}\n{out}");
}

#[test]
fn sweeps_report_each_constraint_and_the_budget_is_kept() {
    let (code, out, _) = ploceus(&["sweep", "examples/optimize_hook.weave", "--param", "arm_t=4:8:2", "--require", "deflection(hook, at: hook.arm.top) <= 1 mm"]);
    assert_eq!(code, 0, "{out}");
    let rows: Vec<&str> = out.lines().filter(|l| l.starts_with("pass ") || l.starts_with("reject ")).collect();
    assert_eq!(rows.len(), 3, "{out}");
    assert!(rows[0].starts_with("reject arm_t=4") && rows[0].contains("FAIL"), "{out}");
    assert!(rows[2].starts_with("pass arm_t=8"), "{out}");
    // A budget too short for the grid says what it did not build.
    let (_, out, _) = ploceus(&["optimize", "examples/optimize_hook.weave", "--vary", "arm_t=3:9:0.1,arm_w=6:14:4", "--minimize", "mass", "--require", "checks", "--time", "0.5s"]);
    assert!(out.contains("grid samples not built"), "{out}");
    // A constraint that does not read is refused before anything is built.
    let (code, _, err) = ploceus(&["optimize", "examples/optimize_hook.weave", "--vary", "arm_t", "--require", "deflection(hook <= 1 mm"]);
    assert_ne!(code, 0);
    assert!(err.contains("does not read as a check"), "{err}");
}

#[test]
fn a_part_no_reduced_model_fits_is_still_optimized_through_fea() {
    // Two prongs share the load: no beam formula fits, so the screen cannot answer and only
    // FEA can. Such samples are left open by the screen (not rejected), and the lightest that
    // passes is found by confirming them with full builds. With the FEA cache off, nothing is
    // answered in advance; the deflection probe is on a prong (the arm's top face's middle is
    // over the gap between them).
    let dir = std::env::temp_dir().join(format!("ploceus-opt-fork-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("fork.weave");
    std::fs::write(&file, "printer { nozzle: 0.4 mm, layer: 0.2 mm, material: PLA }\n\nparam arm_t = 9 in 3..10\n\npart hook print: -y {\n  plate = box(4, 40, h: 30)\n  arm = add box(18, arm_t, h: 60) on plate.side(+x) at {z: 15}\n  fork = cut box(6, arm_t, h: 50) on arm.top\n}\n\nfixed hook.plate.side(-x)\nload 10 N at hook.arm.top toward -z\n\ncheck deflection(hook, at: {x: 62, y: 6, z: 15}) <= 0.2 mm\n").unwrap();
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let out = Command::new(env!("CARGO_BIN_EXE_ploceus"))
        .current_dir(&root)
        .env("PLOCEUS_SIM_CACHE", "off")
        .args(["optimize", file.to_str().unwrap(), "--vary", "arm_t=3:9:1.5", "--minimize", "mass", "--require", "checks", "--time", "90s"])
        .output()
        .unwrap();
    let (code, out, err) = (out.status.code().unwrap_or(-1), String::from_utf8_lossy(&out.stdout).into_owned(), String::from_utf8_lossy(&out.stderr).into_owned());
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(code, 0, "{out}\n{err}");
    assert!(out.contains("screen open arm_t=4.5") && out.contains("? FEA at confirm"), "the screen leaves FEA-only samples open: {out}");
    // Deflection falls steeply with arm_t (0.44 mm at 4, 0.23 at 5, 0.13 at 6 by FEA): the
    // 0.2 mm limit is met a little over 5, well below the design's own 9.
    let t = best(&out, "arm_t");
    assert!((5.0..6.0).contains(&t), "arm_t {t}\n{out}");
    let defl = out.lines().find(|l| l.contains("deflection(hook") && l.contains("% from the limit")).unwrap_or_else(|| panic!("{out}"));
    assert!(defl.trim_start().starts_with("ACTIVE") && defl.contains("[FEA"), "answered by FEA and holding it: {defl}");
}
