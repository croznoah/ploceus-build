//! A broken solid is never exported silently: each file format is checked on its own, a
//! broken part is left out with a line naming the problem and the feature, and the exit code
//! says so. `--allow-invalid` writes it anyway, with a warning.

use std::process::Command;

fn run(dir: &std::path::Path, extra: &[&str]) -> (i32, String) {
    let out = Command::new(env!("CARGO_BIN_EXE_ploceus"))
        .current_dir(dir)
        .args(["build", "coil.weave", "--allow-partial", "--stl", "stl", "--step", "c.step", "--3mf", "c.3mf"])
        .args(extra)
        .env("PLOCEUS_NO_CACHE", "1")
        .output()
        .unwrap();
    (out.status.code().unwrap_or(-1), String::from_utf8_lossy(&out.stderr).into_owned())
}

#[test]
fn a_self_crossing_part_is_left_out_of_every_file_unless_allowed() {
    let dir = std::env::temp_dir().join(format!("ploceus-export-gate-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    // Coils 3 mm thick on a 2.5 mm pitch: each turn runs through the next.
    std::fs::write(dir.join("coil.weave"), "part spring {\n  coil = sweep(circle(d: 3), along: helix(d: 20, pitch: 2.5, turns: 3))\n}\n").unwrap();
    let (code, err) = run(&dir, &[]);
    assert_ne!(code, 0, "{err}");
    // STL (mesh), STEP (solid) and 3MF (mesh) each refuse it, naming the feature.
    assert_eq!(err.matches("not exported: `spring` has a broken").count(), 3, "{err}");
    assert!(err.contains("faces pass through each other") && err.contains("`coil`"), "{err}");
    // The STEP being empty does not stop the 3MF from being checked and reported.
    assert!(err.contains("c.step not written") && err.contains("c.3mf not written"), "{err}");
    assert!(!dir.join("stl/spring.stl").exists() && !dir.join("c.step").exists() && !dir.join("c.3mf").exists());
    // Allowed: written, with a warning per file.
    let (_, err) = run(&dir, &["--allow-invalid"]);
    assert_eq!(err.matches("written with a broken").count(), 3, "{err}");
    assert!(dir.join("stl/spring.stl").exists() && dir.join("c.step").exists() && dir.join("c.3mf").exists());
    let _ = std::fs::remove_dir_all(&dir);
}
