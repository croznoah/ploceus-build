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
    std::fs::write(dir.join("coil.weave"), "part spring material PLA {\n  coil = sweep(circle(d: 3), along: helix(d: 20, pitch: 2.5, turns: 3))\n}\n").unwrap();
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

/// A spiral passage cut beside a chamber: their faces graze along a whole curve, where many
/// triangles pass through each other by a few microns. The export refined one place a round
/// and gave up with the rest, so a sound casing was refused.
#[test]
fn faces_that_graze_along_a_curve_are_meshed_finer_everywhere_and_exported() {
    let dir = std::env::temp_dir().join(format!("ploceus-export-graze-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("casing.weave"), CASING).unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_ploceus")).current_dir(&dir).args(["build", "casing.weave", "--stl", "stl"]).env("PLOCEUS_NO_CACHE", "1").output().unwrap();
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(!err.contains("not exported") && dir.join("stl/casing.stl").exists(), "{err}");
    let _ = std::fs::remove_dir_all(&dir);
}

const CASING: &str = r#"param wall = 3.5
param bore_out = 22
part casing material PLA {
  body = cylinder(d: 74 + 2 * wall, h: 31) at {x: 0, y: 0, z: -11}
  ring = add cylinder(d: 100, h: 10.6) at {x: 0, y: 0, z: -11}
  scroll = add loft(circle(d: 8 + 2 * wall), circle(d: 9.75 + 2 * wall), circle(d: 11.5 + 2 * wall), circle(d: 13.25 + 2 * wall), circle(d: 15 + 2 * wall), circle(d: 16.75 + 2 * wall), circle(d: 18.5 + 2 * wall), circle(d: 20.25 + 2 * wall), circle(d: 21.844 + 2 * wall), along: path([0, 0, 0], [-2.565, 15.092, 0], [-10.804, 28.196, 0], [-23.573, 37.244, 0], [-39, 40.75, 0], [-54.762, 38.052, 0], [-68.433, 29.433, 0], [-77.861, 16.097, 0], [-81.5, 0, 0], [-78.669, -16.431, 0], [-69.671, -30.671, 0], [-55.766, -40.477, 0], [-39, -44.25, 0], [-21.899, -41.286, 0], [-7.092, -31.908, 0], [3.094, -17.436, 0], [6.81, -3.203, 0], smooth: true), at: [0, 30.978, 62.643, 94.995, 128.033, 161.758, 196.17, 231.269, 263.846]) at {x: 39, y: 0, z: 10}
  spiral = cut loft(circle(d: 8), circle(d: 9.75), circle(d: 11.5), circle(d: 13.25), circle(d: 15), circle(d: 16.75), circle(d: 18.5), circle(d: 20.25), circle(d: 21.844), along: path([0, 0, 0], [-2.565, 15.092, 0], [-10.804, 28.196, 0], [-23.573, 37.244, 0], [-39, 40.75, 0], [-54.762, 38.052, 0], [-68.433, 29.433, 0], [-77.861, 16.097, 0], [-81.5, 0, 0], [-78.669, -16.431, 0], [-69.671, -30.671, 0], [-55.766, -40.477, 0], [-39, -44.25, 0], [-21.899, -41.286, 0], [-7.092, -31.908, 0], [3.094, -17.436, 0], [6.81, -3.203, 0], smooth: true), at: [0, 30.978, 62.643, 94.995, 128.033, 161.758, 196.17, 231.269, 263.846]) at {x: 39, y: 0, z: 10}
  chamber = cut revolve(polygon([0, -11], [37, -11], [37, 13.5], [13, 16.5], [0, 16.5])) at {x: 0, y: 0, z: 0}
}
"#;
