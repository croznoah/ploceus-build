//! Export for printing: 3MF and STL in each part's print pose, laid out on the printer's bed,
//! one 3MF per plate, material and colour per part, and a part that is not one solid refused.

use std::process::Command;

fn run(dir: &std::path::Path, file: &str, extra: &[&str]) -> (i32, String, String) {
    let out = Command::new(env!("CARGO_BIN_EXE_ploceus")).current_dir(dir).arg("build").arg(file).args(extra).env("PLOCEUS_NO_CACHE", "1").output().unwrap();
    (out.status.code().unwrap_or(-1), String::from_utf8_lossy(&out.stdout).into_owned(), String::from_utf8_lossy(&out.stderr).into_owned())
}

fn tmp(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("ploceus-print-export-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// The 3D model part of a 3MF: its zip entry, inflated.
fn model_of(path: &std::path::Path) -> String {
    let b = std::fs::read(path).unwrap();
    let mut i = 0;
    while i + 30 <= b.len() && b[i..i + 4] == [0x50, 0x4b, 0x03, 0x04] {
        let u16_at = |k: usize| u16::from_le_bytes([b[k], b[k + 1]]) as usize;
        let u32_at = |k: usize| u32::from_le_bytes([b[k], b[k + 1], b[k + 2], b[k + 3]]) as usize;
        let (size, name_len, extra) = (u32_at(i + 18), u16_at(i + 26), u16_at(i + 28));
        let name = std::str::from_utf8(&b[i + 30..i + 30 + name_len]).unwrap();
        let data = &b[i + 30 + name_len + extra..i + 30 + name_len + extra + size];
        if name == "3D/3dmodel.model" {
            return String::from_utf8(miniz_oxide::inflate::decompress_to_vec(data).unwrap()).unwrap();
        }
        i += 30 + name_len + extra + size;
    }
    panic!("no model in {}", path.display());
}

/// Each object's name and the box of its vertices.
fn objects(xml: &str) -> Vec<(String, [f64; 3], [f64; 3])> {
    let mut out = Vec::new();
    for chunk in xml.split("<object ").skip(1) {
        let name = chunk.split("name=\"").nth(1).unwrap().split('"').next().unwrap().to_string();
        let (mut lo, mut hi) = ([f64::MAX; 3], [f64::MIN; 3]);
        for v in chunk.split("<vertex ").skip(1) {
            for (k, axis) in ["x=\"", "y=\"", "z=\""].iter().enumerate() {
                let x: f64 = v.split(axis).nth(1).unwrap().split('"').next().unwrap().parse().unwrap();
                lo[k] = lo[k].min(x);
                hi[k] = hi[k].max(x);
            }
        }
        out.push((name, lo, hi));
    }
    out
}

const DESIGN: &str = "printer { bed: size(120, 120, 100), material: PETG }
part tee print: auto color \"galaxy black\" {
  stem = box(10, 10, h: 30)
  arm = add box(40, 10, h: 5) on stem.top
}
part block material PLA {
  body = box(30, 20, h: 15) at {x: 60, y: 0, z: 0}
}
";

#[test]
fn a_3mf_is_laid_out_on_the_bed_in_print_pose_with_materials() {
    let dir = tmp("pose");
    std::fs::write(dir.join("d.weave"), DESIGN).unwrap();
    let (code, out, err) = run(&dir, "d.weave", &["--3mf", "out.3mf", "--stl", "stl"]);
    assert_eq!(code, 0, "{out}\n{err}");
    assert!(out.contains("wrote out.3mf (3MF, laid out on the 120 x 120 x 100 mm bed in print pose: "), "{out}");
    let xml = model_of(&dir.join("out.3mf"));
    let objs = objects(&xml);
    assert_eq!(objs.len(), 2);
    for (name, lo, hi) in &objs {
        // On the bed, inside it, clear of its edge.
        assert!(lo[2].abs() < 1e-9, "{name}: {lo:?}");
        assert!(lo[0] >= 5.0 - 1e-9 && lo[1] >= 5.0 - 1e-9 && hi[0] <= 115.0 + 1e-9 && hi[1] <= 115.0 + 1e-9, "{name}: {lo:?} {hi:?}");
    }
    // The tee lies on its side (picked by `print: auto`): 10 mm tall, not 35.
    let tee = objs.iter().find(|o| o.0 == "tee").unwrap();
    assert!((tee.2[2] - 10.0).abs() < 1e-6, "{tee:?}");
    let block = objs.iter().find(|o| o.0 == "block").unwrap();
    assert!((block.2[2] - 15.0).abs() < 1e-6, "{block:?}");
    // Seen from above they are 5 mm apart: some way across, one is all past the other by that.
    let flat: Vec<Vec<[f64; 2]>> = xml.split("<object ").skip(1).map(|o| o.split("<vertex ").skip(1).map(|v| ["x=\"", "y=\""].map(|a| v.split(a).nth(1).unwrap().split('"').next().unwrap().parse().unwrap())).collect()).collect();
    let past = |d: f64| {
        let (s, c) = d.to_radians().sin_cos();
        let along = |v: &[[f64; 2]], f: fn(f64, f64) -> f64, from: f64| v.iter().map(|p| p[0] * c + p[1] * s).fold(from, f);
        along(&flat[1], f64::min, f64::MAX) - along(&flat[0], f64::max, f64::MIN)
    };
    let apart = (0..720).map(|k| past(k as f64 / 2.0)).fold(f64::MIN, f64::max);
    assert!(apart >= 4.95, "{apart}: {objs:?}");
    // Material and colour per part.
    assert!(xml.contains("<base name=\"PETG tee\" displaycolor=\"#26262BFF\"/>"), "{xml}");
    assert!(xml.contains("<base name=\"PLA block\""), "{xml}");
    assert!(xml.contains("<metadata name=\"ploceus:material\">PETG</metadata>") && xml.contains("xmlns:ploceus="), "{xml}");
    // The STL is in print pose too, standing on z = 0.
    let stl = std::fs::read(dir.join("stl/tee.stl")).unwrap();
    let n = u32::from_le_bytes(stl[80..84].try_into().unwrap()) as usize;
    let (mut zlo, mut zhi) = (f32::MAX, f32::MIN);
    for t in 0..n {
        for v in 0..3 {
            let k = 84 + t * 50 + 12 + v * 12 + 8;
            let z = f32::from_le_bytes(stl[k..k + 4].try_into().unwrap());
            zlo = zlo.min(z);
            zhi = zhi.max(z);
        }
    }
    assert!(zlo.abs() < 1e-4 && (zhi - 10.0).abs() < 1e-4, "{zlo}..{zhi}");
    // As modelled: where the parts are in the assembly.
    let (code, _, err) = run(&dir, "d.weave", &["--3mf", "asm.3mf", "--as-modelled"]);
    assert_eq!(code, 0, "{err}");
    let tee = objects(&model_of(&dir.join("asm.3mf"))).into_iter().find(|o| o.0 == "tee").unwrap();
    assert!((tee.2[2] - 35.0).abs() < 1e-6, "{tee:?}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn parts_that_do_not_fit_one_plate_go_on_more() {
    let dir = tmp("plates");
    std::fs::write(dir.join("d.weave"), "printer { bed: size(120, 120, 100) }\npart a material PLA {\n  b = box(100, 80, h: 5)\n}\npart c material PLA {\n  b = box(100, 80, h: 5) at {x: 0, y: 0, z: 20}\n}\n").unwrap();
    let (code, out, err) = run(&dir, "d.weave", &["--3mf", "out.3mf"]);
    assert_eq!(code, 0, "{out}\n{err}");
    assert!(out.contains("wrote out.3mf (3MF, plate 1 of 2") && out.contains("wrote out-plate2.3mf (3MF, plate 2 of 2"), "{out}");
    assert!(out.contains("note[N0603] plates: the parts take 2 plates"), "{out}");
    assert_eq!(objects(&model_of(&dir.join("out.3mf"))).len(), 1);
    assert_eq!(objects(&model_of(&dir.join("out-plate2.3mf"))).len(), 1);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_part_of_two_solids_is_not_exported() {
    let dir = tmp("solids");
    std::fs::write(dir.join("d.weave"), "part two material PLA {\n  a = box(10, 10, h: 10)\n  b = add box(10, 10, h: 10) on a.top at {x: 30}\n}\npart one material PLA {\n  a = box(10, 10, h: 10) at {x: 0, y: 40, z: 0}\n}\n").unwrap();
    let m = std::fs::read_to_string(dir.join("d.weave")).unwrap();
    let model = ploceus_eval::evaluate(&m);
    let solids = model.parts[0].topology().map(|t| t.solids).unwrap_or(1);
    assert_eq!(solids, 2);
    let (code, _, err) = run(&dir, "d.weave", &["--3mf", "out.3mf", "--stl", "stl"]);
    assert_ne!(code, 0, "{err}");
    assert_eq!(err.matches("not exported: `two`: it is 2 separate solids (single_solid fails)").count(), 2, "{err}");
    assert!(dir.join("out.3mf").exists() && dir.join("stl/one.stl").exists() && !dir.join("stl/two.stl").exists());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_bent_part_is_exported_and_drawn_laid_flat() {
    let dir = tmp("flat");
    std::fs::write(dir.join("a.weave"), "part tray material al5052 made: sheet {\n  b = box(60, 40, h: 2)\n  bore = cut hole(d: 6) on b.top at {x: -15, y: 0} through\n  up = bend(90 deg, toward: +z, r: 3, at: 10)\n}\npart knob material PLA {\n  k = cylinder(d: 10, h: 10) at {x: 0, y: 0, z: 40}\n}\n").unwrap();
    let (code, out, err) = run(&dir, "a.weave", &["--dxf", "flat"]);
    assert_eq!(code, 0, "{out}{err}");
    let files: Vec<_> = std::fs::read_dir(dir.join("flat")).unwrap().map(|f| f.unwrap().file_name().into_string().unwrap()).collect();
    assert_eq!(files, ["tray.dxf"], "{out}{err}");
    let dxf = std::fs::read_to_string(dir.join("flat/tray.dxf")).unwrap();
    assert!(dxf.contains("BEND_UP") && dxf.contains("CIRCLE") && dxf.trim_end().ends_with("EOF"), "{dxf}");
    // With a picture of it in the same build too, and a part by the name its file gives it.
    let (code, out, err) = run(&dir, "a.weave", &["--look", "l.png", "--dxf", "both"]);
    assert!(code == 0 && dir.join("both/tray.dxf").exists() && dir.join("l.png").exists() && out.contains("tray.dxf"), "{out}{err}");
    // (It says what it wrote, through the helper that keeps builds warm too.)
    let drawn = Command::new(env!("CARGO_BIN_EXE_ploceus")).current_dir(&dir).args(["drawing", "a.weave", "a.svg", "--part", "tray"]).env("PLOCEUS_WARM_DIR", dir.join("run")).output().unwrap();
    let said = String::from_utf8_lossy(&drawn.stdout).into_owned() + &String::from_utf8_lossy(&drawn.stderr);
    let _ = Command::new(env!("CARGO_BIN_EXE_ploceus")).args(["warm", "stop"]).env("PLOCEUS_WARM_DIR", dir.join("run")).output();
    assert!(drawn.status.success() && said.contains("flat"), "{said}");
    assert!(std::fs::read_dir(&dir).unwrap().any(|f| f.unwrap().file_name().to_string_lossy().contains("-flat")), "{said}");
    let _ = std::fs::remove_dir_all(&dir);
}
