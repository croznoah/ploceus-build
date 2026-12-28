//! STEP import: Ploceus's own STEP files read back give the same solids (volume and face
//! count), part by part and as an assembly.
//!
//! `corpus_round_trip` runs over every design in examples/ and agent-eval/runs/ (skipping
//! `*.files/` libraries); it takes a few minutes, so it is ignored by default:
//!     cargo test --release -p ploceus-eval step_import:: -- --ignored --nocapture

use ploceus_kernel::step::{StepPart, step_string};
use ploceus_kernel::step_read::read_step;
use ploceus_kernel::{mass_props, Body};
use std::path::{Path, PathBuf};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn designs(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    let mut es: Vec<PathBuf> = rd.flatten().map(|e| e.path()).collect();
    es.sort();
    for p in es {
        if p.is_dir() {
            if !p.to_string_lossy().ends_with(".files") {
                designs(&p, out);
            }
        } else if p.extension().is_some_and(|x| x == "weave") {
            out.push(p);
        }
    }
}

/// One part out and back: None when it matches (volume, surface area and face count, and
/// nothing needed healing), else what differs.
fn round_trip(name: &str, body: &Body) -> Option<String> {
    let text = step_string(name, &[StepPart { name, body, colour: None }]);
    let imp = match read_step(&text) {
        Ok(b) => b,
        Err(e) => return Some(format!("{name}: {e}")),
    };
    let back = imp.body;
    let (m0, m1) = (mass_props(body), mass_props(&back));
    let (v0, v1) = (m0.volume, m1.volume);
    let (f0, f1) = (body.faces.len(), back.faces.len());
    let rel = (v1 - v0).abs() / v0.abs().max(1e-9);
    let rel_a = (m1.area - m0.area).abs() / m0.area.abs().max(1e-9);
    if rel > 1e-6 || rel_a > 1e-6 || f0 != f1 {
        return Some(format!("{name}: volume {v0:.4} -> {v1:.4} ({rel:.1e}), area {:.4} -> {:.4} ({rel_a:.1e}), faces {f0} -> {f1}", m0.area, m1.area));
    }
    if !imp.healed.is_empty() {
        return Some(format!("{name}: Ploceus's own file needed healing: {:?}", imp.healed));
    }
    None
}

fn check_design(path: &Path) -> (usize, Vec<String>) {
    let src = std::fs::read_to_string(path).unwrap();
    // (Built, not simulated: only the shapes go through STEP.)
    let m = ploceus_eval::asked::with(ploceus_eval::asked::Run::known(), || ploceus_eval::evaluate_in(&src, path.parent()));
    let mut n = 0;
    let mut bad = Vec::new();
    for p in &m.parts {
        if let Some(b) = &p.body {
            n += 1;
            if let Some(e) = round_trip(&p.name, b) {
                bad.push(e);
            }
        }
    }
    (n, bad)
}

#[test]
fn examples_round_trip() {
    let mut fs = Vec::new();
    designs(&root().join("examples"), &mut fs);
    assert!(!fs.is_empty());
    for f in fs {
        // A file of shared params (an assembly's `params.weave`) has no parts.
        let text = std::fs::read_to_string(&f).unwrap();
        if !text.lines().any(|l| l.starts_with("part ") || l.starts_with("include ")) {
            continue;
        }
        let (n, bad) = check_design(&f);
        assert!(n > 0, "{}", f.display());
        assert!(bad.is_empty(), "{}: {bad:?}", f.display());
    }
}

#[test]
fn assembly_keeps_its_parts_in_place() {
    let src = "part a material PLA { body = box(20, 10, h: 5) }\npart b material PLA { body = cylinder(d: 8, h: 12) at {x: 30, y: 5, z: 2} }\n";
    let m = ploceus_eval::evaluate(src);
    let parts: Vec<StepPart> = m.parts.iter().map(|p| StepPart { name: &p.name, body: p.body.as_ref().unwrap(), colour: None }).collect();
    let back = read_step(&step_string("asm", &parts)).unwrap();
    assert_eq!(back.solids, 2);
    let want: f64 = m.parts.iter().map(|p| mass_props(p.body.as_ref().unwrap()).volume).sum();
    assert!((mass_props(&back.body).volume - want).abs() < 1e-6 * want);
    let (lo, hi) = back.body.bounds().unwrap();
    assert!((lo.x + 10.0).abs() < 1e-9 && (hi.x - 34.0).abs() < 1e-9 && (hi.z - 14.0).abs() < 1e-9, "{lo:?} {hi:?}");
}

/// Only every nth design, from the kth: `PLOCEUS_SHARE=k/n` (k from 1), to go through them all on many
/// machines at once.
fn share(files: &mut Vec<PathBuf>) {
    let Ok(s) = std::env::var("PLOCEUS_SHARE") else { return };
    let (k, n) = s.split_once('/').and_then(|(k, n)| Some((k.parse::<usize>().ok()?, n.parse::<usize>().ok()?))).filter(|(k, n)| (1..=*n).contains(k)).expect("PLOCEUS_SHARE is k/n");
    let mut i = 0;
    files.retain(|_| {
        i += 1;
        (i - 1) % n == k - 1
    });
}

#[test]
#[ignore]
fn corpus_round_trip() {
    let mut fs = Vec::new();
    designs(&root().join("examples"), &mut fs);
    designs(&root().join("agent-eval/runs"), &mut fs);
    if let Ok(only) = std::env::var("PLOCEUS_ONLY") {
        fs.retain(|f| f.to_string_lossy().contains(&only));
    }
    fs.sort();
    share(&mut fs);
    let threads = std::thread::available_parallelism().map_or(4, |n| n.get());
    let next = std::sync::atomic::AtomicUsize::new(0);
    let results = std::sync::Mutex::new(Vec::new());
    std::thread::scope(|s| {
        for _ in 0..threads {
            s.spawn(|| loop {
                let i = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                let Some(f) = fs.get(i) else { break };
                let t = std::time::Instant::now();
                let r = std::panic::catch_unwind(|| check_design(f)).unwrap_or_else(|_| (0, vec!["panicked".into()]));
                results.lock().unwrap().push((f.clone(), r, t.elapsed().as_secs_f64()));
            });
        }
    });
    let mut rs = results.into_inner().unwrap();
    rs.sort_by(|a, b| a.0.cmp(&b.0));
    let (mut parts, mut bad_parts) = (0, 0);
    for (f, (n, bad), _) in &rs {
        parts += n;
        bad_parts += bad.len();
        for b in bad {
            println!("FAIL {}: {b}", f.strip_prefix(root()).unwrap_or(f).display());
        }
    }
    println!("{} designs, {parts} parts, {bad_parts} differ", rs.len());
    assert_eq!(bad_parts, 0);
}

/// Ploceus's own files spoiled the ways sloppy exporters spoil theirs, read back healed to the
/// same solid: random faces written turned inward (their flag and boundaries both reversed),
/// random faces with a wrong flag only, and whole solids inside out. Each repair is reported.
#[test]
fn spoiled_files_heal_back() {
    let src = "part a material PLA {\n  body = box(30, 20, h: 10)\n  hole = cut cylinder(d: 6, h: 10) at {x: 5}\n  round = fillet body.top.edges 2\n}\npart b material PLA {\n  body = cylinder(d: 20, h: 15)\n  cap = add sphere(d: 20) at {z: 15}\n}\npart c material PLA {\n  body = cone(d1: 20, d2: 8, h: 12)\n  dent = cut sphere(d: 10) at {z: 12}\n}\n";
    let m = ploceus_eval::evaluate(src);
    assert_eq!(m.errors(), 0, "{:?}", m.diags.iter().map(|d| &d.message).collect::<Vec<_>>());
    let mut seed: u64 = 0x5eed_1234;
    let mut rnd = move |n: usize| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed % n as u64) as usize
    };
    for p in &m.parts {
        let body = p.body.as_ref().unwrap();
        let want = mass_props(body).volume;
        let text = step_string(&p.name, &[StepPart { name: &p.name, body, colour: None }]);
        // Instances by number, and the faces.
        let lines: Vec<String> = text.lines().map(str::to_string).collect();
        let at: std::collections::HashMap<String, usize> = lines.iter().enumerate().filter_map(|(i, l)| l.split_once(" = ").map(|(id, _)| (id.trim().to_string(), i))).collect();
        let faces: Vec<usize> = lines.iter().enumerate().filter(|(_, l)| l.contains("= ADVANCED_FACE(")).map(|(i, _)| i).collect();
        let flip_last = |l: &str| {
            let k = l.rfind(".T.").max(l.rfind(".F.")).unwrap();
            let v = if &l[k..k + 3] == ".T." { ".F." } else { ".T." };
            format!("{}{}{}", &l[..k], v, &l[k + 3..])
        };
        for round in 0..6 {
            let mut ls = lines.clone();
            let (inward, flag_only, all) = match round % 3 {
                0 => (vec![faces[rnd(faces.len())]], vec![], false),
                1 => (vec![], vec![faces[rnd(faces.len())]], false),
                _ => (vec![], vec![], true),
            };
            let chosen: Vec<usize> = if all { faces.clone() } else { inward.iter().chain(&flag_only).copied().collect() };
            for &fi in &chosen {
                ls[fi] = flip_last(&ls[fi]);
                if flag_only.contains(&fi) {
                    continue;
                }
                // Its boundaries reversed too.
                let list = ls[fi].split_once("(#").unwrap().1.split_once(')').unwrap().0.to_string();
                for b in list.split(",#") {
                    let bi = at[&format!("#{b}")];
                    ls[bi] = flip_last(&ls[bi]);
                }
            }
            let spoiled = ls.join("\n");
            let imp = read_step(&spoiled).unwrap_or_else(|e| panic!("{} round {round}: {e}", p.name));
            let v = mass_props(&imp.body).volume;
            assert!((v - want).abs() < 1e-6 * want, "{} round {round}: volume {v}, want {want}", p.name);
            assert!(ploceus_kernel::check(&imp.body).is_valid(), "{} round {round}", p.name);
            let said = imp.healed.join("; ");
            let expect = match round % 3 {
                0 => "turned over",
                1 => "wound against",
                _ => "inside out",
            };
            assert!(said.contains(expect), "{} round {round}: {said}", p.name);
        }
    }
}

/// A folder holding `asm.step`, two pins, a plate and an odd-named block, two of them coloured.
fn assembly_folder(test: &str) -> PathBuf {
    let m = ploceus_eval::evaluate("part a material PLA {\n  body = box(40, 30, h: 5)\n  holes = cut cylinder(d: 6, h: 5) at [{x: -10}, {x: 10}]\n}\npart b material PLA {\n  body = cylinder(d: 5.6, h: 20) at {x: -10}\n}\npart c material PLA {\n  body = cylinder(d: 5.6, h: 20) at {x: 10}\n}\npart d material PLA {\n  body = box(4, 4, h: 4) at {x: 60}\n}\n");
    assert_eq!(m.errors(), 0, "{:?}", m.diags.iter().map(|d| &d.message).collect::<Vec<_>>());
    let body = |k: usize| m.parts[k].body.as_ref().unwrap();
    let red = Some([1.0, 0.0, 0.0]);
    let text = step_string("asm", &[
        StepPart { name: "Base Plate", body: body(0), colour: red },
        StepPart { name: "Pin", body: body(1), colour: None },
        StepPart { name: "Pin", body: body(2), colour: None },
        StepPart { name: "608-2RS (block)", body: body(3), colour: None },
    ]);
    let dir = std::env::temp_dir().join(format!("ploceus_step_{test}_{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("asm.step"), text).unwrap();
    dir
}

fn built(dir: &std::path::Path, src: &str) -> ploceus_eval::Model {
    ploceus_eval::evaluate_in(src, Some(dir))
}

/// `include "asm.step"` brings in one named part for each solid, where the file has it; `as`
/// and `at` name and place them as they do a design file's parts, and joints move them.
#[test]
fn include_brings_in_a_part_for_each_solid() {
    let dir = assembly_folder("include");
    let names = |m: &ploceus_eval::Model| m.parts.iter().map(|p| p.name.clone()).collect::<Vec<_>>();
    let errors = |m: &ploceus_eval::Model| m.diags.iter().filter(|d| d.severity == ploceus_lang::Severity::Error).map(|d| format!("{} {}", d.code, d.message)).collect::<Vec<_>>();
    let m = built(&dir, "include \"asm.step\" material al6061\n");
    assert!(errors(&m).is_empty(), "{:?}", errors(&m));
    assert_eq!(names(&m), ["base_plate", "pin_1", "pin_2", "part_608_2rs_block"]);
    let v = |m: &ploceus_eval::Model, k: usize| mass_props(m.parts[k].body.as_ref().unwrap());
    assert!((v(&m, 1).centroid.x + 10.0).abs() < 1e-6 && (v(&m, 2).centroid.x - 10.0).abs() < 1e-6);
    assert!((v(&m, 3).volume - 64.0).abs() < 1e-6);
    // Fits inside the file are the file's: said, not warned of.
    assert!(m.notes.iter().any(|n| n.text.contains("imported together")), "{:?}", m.notes.iter().map(|n| &n.text).collect::<Vec<_>>());
    // Named, placed and moved by the design that includes it.
    let m = built(&dir, "include \"asm.step\" as jig material al6061 at {x: 100}\nassembly {\n  jig_pin_1 slide +z at {x: 90, y: 0, z: 0} range [0, 8]\n}\n");
    assert!(errors(&m).is_empty(), "{:?}", errors(&m));
    assert_eq!(names(&m), ["jig_base_plate", "jig_pin_1", "jig_pin_2", "jig_part_608_2rs_block"]);
    assert!((v(&m, 1).centroid.x - 90.0).abs() < 1e-6);
    assert_eq!(m.joints.len(), 1);
    assert!(m.collisions.is_empty());
    let _ = std::fs::remove_dir_all(&dir);
}

/// `import("asm.step", solid: 2)` is one solid, and is worked on like any shape.
#[test]
fn one_solid_of_a_file_is_a_shape_to_work_on() {
    let dir = assembly_folder("solid");
    let m = built(&dir, "part plate material PLA {\n  body = import(\"asm.step\", solid: 1)\n  slot = cut box(4, 10, h: 20) at {z: -5}\n}\npart bad material PLA {\n  body = import(\"asm.step\", solid: 9)\n}\n");
    let whole = 40.0 * 30.0 * 5.0 - 2.0 * std::f64::consts::PI * 9.0 * 5.0;
    let got = mass_props(m.parts[0].body.as_ref().unwrap()).volume;
    assert!((got - (whole - 4.0 * 10.0 * 5.0)).abs() < 1e-6 * whole, "{got}");
    let e: Vec<_> = m.diags.iter().filter(|d| d.severity == ploceus_lang::Severity::Error).collect();
    assert_eq!(e.iter().map(|d| d.code).collect::<Vec<_>>(), ["E0614"], "{:?}", e.iter().map(|d| &d.message).collect::<Vec<_>>());
    assert!(e[0].message.contains("no solid 9") && e[0].message.contains("1 to 4"), "{}", e[0].message);
    let _ = std::fs::remove_dir_all(&dir);
}

/// A file changed on disk is read again, and one that cannot be read says why at the line.
#[test]
fn an_included_file_is_read_as_it_is_now() {
    let dir = assembly_folder("reread");
    let src = "include \"asm.step\" material al6061\n";
    assert_eq!(built(&dir, src).parts.len(), 4);
    let one = ploceus_eval::evaluate("part solo material PLA {\n  body = box(1, 2, h: 3)\n}\n");
    std::fs::write(dir.join("asm.step"), step_string("solo", &[StepPart { name: "solo", body: one.parts[0].body.as_ref().unwrap(), colour: None }])).unwrap();
    let m = built(&dir, "include \"asm.step\" as lid material al6061\n");
    assert_eq!(m.parts.iter().map(|p| p.name.as_str()).collect::<Vec<_>>(), ["lid"]);
    std::fs::write(dir.join("asm.step"), "nothing").unwrap();
    let m = built(&dir, src);
    assert_eq!(m.diags.iter().filter(|d| d.severity == ploceus_lang::Severity::Error).map(|d| d.code).collect::<Vec<_>>(), ["E0610"]);
    let _ = std::fs::remove_dir_all(&dir);
}

/// Two rings through each other are in one file; two copies of the file are where the design
/// puts them, and there it is for the build to say whether they come apart.
#[test]
fn only_parts_of_one_include_are_taken_as_the_file_has_them() {
    let dir = std::env::temp_dir().join(format!("ploceus-step-pairs-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let rings = ploceus_eval::evaluate("part a { r = box(40, 40, h: 5) \n gap = cut box(26, 26) on r.top through }\npart b { r = box(x: 40, y: 5, z: 40) at {x: 20, y: 0, z: -17.5}\n gap = cut box(x: 26, y: 5, z: 26) at {x: 20, y: 0, z: -10.5} }\n");
    let parts: Vec<StepPart> = rings.parts.iter().map(|p| StepPart { name: &p.name, body: p.body.as_ref().unwrap(), colour: None }).collect();
    std::fs::write(dir.join("rings.step"), step_string("rings", &parts)).unwrap();
    std::fs::write(dir.join("ring.step"), step_string("ring", &parts[..1])).unwrap();
    let said = |src: &str| {
        let m = ploceus_eval::evaluate_in(src, Some(&dir));
        assert_eq!(m.parts.len(), 2, "{:?}", m.diags.iter().map(|d| &d.message).collect::<Vec<_>>());
        (m.notes.iter().any(|n| n.code == "N0309"), m.diags.iter().map(|d| d.code).chain(m.notes.iter().map(|n| n.code)).collect::<Vec<_>>())
    };
    let one = said("include \"rings.step\" as x\n");
    let two = said("include \"ring.step\" as x\ninclude \"ring.step\" as y at {x: 20, z: 2.5} spin {x: 90}\n");
    std::fs::remove_dir_all(&dir).unwrap();
    assert!(one.0, "{:?}", one.1);
    assert!(!two.0, "{:?}", two.1);
}

fn codes(m: &ploceus_eval::Model) -> Vec<&'static str> {
    m.diags.iter().map(|d| d.code).filter(|c| c.starts_with("E") || *c == "W0615").collect()
}

/// A folder of its own for a test, taken away after it.
struct Dir(PathBuf);

impl Dir {
    fn new(name: &str) -> Dir {
        let d = std::env::temp_dir().join(format!("ploceus-import-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        Dir(d)
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn cad(name: &str) -> PathBuf {
    root().join("crates/ploceus-kernel/tests/cad").join(name)
}

/// What the file tells of its parts is written in the design it makes: a screw is bought, and of
/// steel; the material a line gives is the one that counts.
#[test]
fn screws_are_bought_and_materials_are_the_files_own() {
    let d = Dir::new("told");
    let m = ploceus_eval::evaluate("part a { b = box(40, 30, h: 5) }\npart b { b = cylinder(d: 3, h: 10) }\npart c { b = cylinder(d: 3, h: 10) at {x: 9} }\n");
    let body = |k: usize| m.parts[k].body.as_ref().unwrap();
    let text = step_string("asm", &[
        StepPart { name: "Kormány ház", body: body(0), colour: None },
        StepPart { name: "ISO 4762 M3x10", body: body(1), colour: None },
        StepPart { name: "ISO 4762 M3x10", body: body(2), colour: None },
    ]);
    std::fs::write(d.0.join("asm.step"), text).unwrap();
    let m = built(&d.0, "include \"asm.step\"\n");
    assert_eq!(m.parts.iter().map(|p| p.name.as_str()).collect::<Vec<_>>(), ["kormany_haz", "iso_4762_m3x10_1", "iso_4762_m3x10_2"]);
    // Only the made part has no material.
    let e: Vec<_> = m.diags.iter().filter(|d| d.code == "E0622").collect();
    assert!(e.len() == 1 && e[0].message.contains("kormany_haz") && !e[0].message.contains("iso"), "{:?}", e.iter().map(|d| &d.message).collect::<Vec<_>>());
    assert_eq!(m.parts[1].material.as_deref(), Some("s235"));
    let m = built(&d.0, "include \"asm.step\" material al6061\n");
    assert!(codes(&m).is_empty(), "{:?}", codes(&m));
}

#[test]
fn every_kind_of_file_is_a_shape() {
    let d = Dir::new("kinds");
    for f in ["plate.brep", "tilted.faces.igs", "plate.stl"] {
        std::fs::copy(cad(f), d.0.join(f)).unwrap();
    }
    std::fs::write(d.0.join("sq.dxf"), "0\nSECTION\n2\nENTITIES\n0\nLWPOLYLINE\n90\n4\n70\n1\n10\n0\n20\n0\n10\n10\n20\n0\n10\n10\n20\n10\n10\n0\n20\n10\n0\nENDSEC\n0\nEOF\n").unwrap();
    let m = built(&d.0, "part a material PLA { b = import(\"plate.brep\")\n c = cut box(5, 5, h: 30) at {x: 30, y: 5, z: -1} }\npart b material PLA { b = import(\"tilted.faces.igs\") }\npart c material PLA { b = import(\"plate.stl\", scale: 25.4) }\npart d material PLA { b = import(\"sq.dxf\", h: 3) }\n");
    assert!(codes(&m).is_empty(), "{:?}", m.diags.iter().map(|d| &d.message).collect::<Vec<_>>());
    let v = |k: usize| mass_props(m.parts[k].body.as_ref().unwrap()).volume;
    let plate = 17625.473031928967;
    assert!((v(0) - (plate - 5.0 * 5.0 * 8.0)).abs() < 1e-3, "{}", v(0));
    assert!((v(1) - 5717.2566611769225).abs() < 1e-2);
    assert!((v(2) - plate * 25.4f64.powi(3)).abs() < 1.0, "{}", v(2));
    assert!((v(3) - 300.0).abs() < 1e-9);
    // What a file does not say is asked for, what it does say is not taken twice.
    let said = |src: &str| { let m = built(&d.0, src); let e = m.diags.iter().find(|d| d.severity == ploceus_lang::Severity::Error).unwrap(); format!("{} {} {:?}", e.code, e.message, e.fix) };
    assert!(said("part a material PLA { b = import(\"sq.dxf\") }").contains("h: 3"));
    assert!(said("part a material PLA { b = import(\"plate.brep\", scale: 2) }").contains("own unit"));
    let own = said("part a material PLA { b = import(\"arm.SLDPRT\") }");
    assert!(own.contains("SolidWorks") && own.contains("STEP"), "{own}");
}

/// A solid that cannot be read is said to be missing, and never taken for all there is.
#[test]
fn a_solid_left_out_is_said() {
    let d = Dir::new("left");
    let m = ploceus_eval::evaluate("part a material PLA { b = box(4, 3, h: 5) }\npart b material PLA { b = box(4, 3, h: 5) at {x: 20} }\npart c material PLA { b = box(4, 3, h: 5) at {x: 40} }\n");
    let parts: Vec<StepPart> = m.parts.iter().map(|p| StepPart { name: &p.name, body: p.body.as_ref().unwrap(), colour: None }).collect();
    let text = step_string("asm", &parts);
    // The second solid loses a face.
    let shells: Vec<usize> = text.match_indices("CLOSED_SHELL('',(").map(|x| x.0 + 17).collect();
    let comma = shells[1] + text[shells[1]..].find(',').unwrap() + 1;
    std::fs::write(d.0.join("asm.step"), format!("{}{}", &text[..shells[1]], &text[comma..])).unwrap();
    let m = built(&d.0, "include \"asm.step\" material PLA\n");
    assert_eq!(codes(&m), ["W0615"]);
    assert_eq!(m.parts.iter().map(|p| p.name.as_str()).collect::<Vec<_>>(), ["a", "c"]);
    assert!((mass_props(m.parts[1].body.as_ref().unwrap()).centroid.x - 40.0).abs() < 1e-6, "the third solid is the third still");
    for src in ["part x material PLA { b = import(\"asm.step\") }", "part x material PLA { b = import(\"asm.step\", solid: 2) }"] {
        assert_eq!(codes(&built(&d.0, src)), ["E0613"], "{src}");
    }
    assert!(codes(&built(&d.0, "part x material PLA { b = import(\"asm.step\", solid: 3) }")).is_empty());
}

/// Files as a design of their own, folder and all: what is missing is found, answered and built.
#[test]
fn files_make_a_design_and_say_what_they_leave_out() {
    use ploceus_eval::incoming::{Incoming, side_by_side};
    let d = Dir::new("design");
    let m = ploceus_eval::evaluate("part post { b = cylinder(d: 8, h: 30) }\npart arm { b = box(40, 20, h: 6) at {z: 10}\n hole = cut cylinder(d: 8.2, h: 6) at {z: 10} }\n");
    let parts: Vec<StepPart> = m.parts.iter().map(|p| StepPart { name: &p.name, body: p.body.as_ref().unwrap(), colour: None }).collect();
    std::fs::create_dir_all(d.0.join("other")).unwrap();
    let files = vec![d.0.join("crane.step"), d.0.join("other/crane.step")];
    files.iter().for_each(|f| std::fs::write(f, step_string("crane", &parts)).unwrap());
    let names = side_by_side(&files);
    assert_eq!(names, ["crane.step", "crane_2.step"]);
    let mut all = Incoming::default();
    files.iter().zip(&names).for_each(|(f, n)| all.add(f, n, Default::default()).unwrap());
    assert_eq!(all.parts.iter().map(|p| p.name.as_str()).collect::<Vec<_>>(), ["post", "arm", "post_2", "arm_2"]);
    // Copies are asked about once.
    let open = all.no_material();
    assert_eq!(open.iter().map(|u| (u.label.as_str(), u.parts.clone())).collect::<Vec<_>>(), [("post", vec![0, 2]), ("arm", vec![1, 3])]);
    // The post in the arm's hole is what may turn.
    let f = all.fits();
    let one = f.iter().find(|f| (f.shaft, f.hole) == (0, 1)).unwrap();
    assert!((one.d - 8.0).abs() < 1e-9 && (one.play - 0.2).abs() < 1e-9 && one.along.z.abs() > 0.999 && (one.at.z - 13.0).abs() < 1e-6, "{one:?}");
    assert!(all.brief().contains("`post` (face 1), 8 mm, in `arm` (face 7) with 0.2 mm of play"), "{}", all.brief());
    all.parts.iter_mut().for_each(|p| p.material = Some("PETG".into()));
    let to = all.save(&d.0.join("Crane"), &files, "My crane").unwrap();
    let m = built(to.parent().unwrap(), &std::fs::read_to_string(&to).unwrap());
    assert!(codes(&m).is_empty(), "{:?}", m.diags.iter().map(|d| &d.message).collect::<Vec<_>>());
    assert_eq!(m.parts.len(), 4);
    assert!(all.save(&d.0.join("Crane"), &files, "My crane").is_err(), "a design is never written over");
}

/// Bolts and bearings drawn into their seats in one file are how CAD programs draw them; a bolt
/// where there is no hole is not.
#[test]
fn a_screw_in_its_thread_there_is_no_overlap() {
    let d = Dir::new("seats");
    let m = ploceus_eval::evaluate("part block { b = box(40, 20, h: 12)\n tapped = cut cylinder(d: 4.7, h: 20) at {x: -12, y: 0, z: -1} }\npart one { b = cylinder(d: 6, h: 20) at {x: -12, y: 0, z: 4} }\npart two { b = cylinder(d: 6, h: 20) at {x: 12, y: 0, z: 4} }\n");
    let names = ["Block", "ISO 4762 M6x20", "ISO 4762 M6x20"];
    let parts: Vec<StepPart> = m.parts.iter().zip(names).map(|(p, name)| StepPart { name, body: p.body.as_ref().unwrap(), colour: None }).collect();
    std::fs::write(d.0.join("asm.step"), step_string("asm", &parts)).unwrap();
    let of = |src: &str| built(&d.0, src).diags.iter().filter(|d| d.code == "W0520").map(|d| d.message.clone()).collect::<Vec<_>>();
    let said = of("include \"asm.step\" material al6061\n");
    assert!(said.len() == 1 && said[0].contains("m6x20_2"), "{said:?}");
    // Put there by the design, it is the design's to answer for.
    let moved = of("part block material al6061 { b = import(\"asm.step\", solid: 1) }\npart pin bought \"pin\" { b = cylinder(d: 6.6, h: 20) at {x: -12, y: 0, z: 4} }\n");
    assert_eq!(moved.len(), 1, "{moved:?}");
}

/// A hole of an imported part is held or loaded by its number, the one `ploceus import` gives.
#[test]
fn an_imported_hole_is_picked_by_its_number() {
    let d = Dir::new("face");
    let m = ploceus_eval::evaluate("part arm { b = box(40, 20, h: 6)\n hole = cut cylinder(d: 8, h: 6) at {x: 0, y: 0, z: 0} }\n");
    let body = m.parts[0].body.as_ref().unwrap();
    std::fs::write(d.0.join("arm.step"), step_string("arm", &[StepPart { name: "arm", body, colour: None }])).unwrap();
    let with = |line: &str| built(&d.0, &format!("part arm material al6061 {{ body = import(\"arm.step\") }}\n{line}\nload 20 N on arm.body.facing(+x) toward -z\ncheck safety_factor(arm) >= 2\n"));
    let imp = ploceus_eval::import::read(&d.0.join("arm.step")).unwrap();
    let bore = 1 + imp.body.faces.iter().position(|f| matches!(imp.body.surfaces[f.surface.ix()], ploceus_geom::Surface::Cylinder { .. })).unwrap();
    assert!(codes(&with(&format!("fixed arm.body.face({bore})"))).is_empty());
    assert_eq!(codes(&with("fixed arm.body.face(99)")), ["E0312"]);
    // A drawn shape's faces have names.
    let m = ploceus_eval::evaluate("part arm material al6061 { b = box(40, 20, h: 6) }\nfixed arm.b.face(1)\n");
    assert_eq!(codes(&m), ["E0311"]);
}

/// A pad that is a little tilted faces no axis: what is said of it names that pad first.
#[test]
fn the_face_that_is_nearest_to_what_was_asked_is_named_first() {
    let m = ploceus_eval::evaluate("part wedge material al6061 { b = polygon([0, 0], [40, 0], [38, 20], [0, 20], h: 5) }\nfixed wedge.b.facing(+x)\n");
    let e = m.diags.iter().find(|d| d.code == "E0312").unwrap();
    let fix = e.fix.clone().unwrap_or_default();
    assert!(fix.split_once("nearest first: ").and_then(|f| f.1.split(", ").next()).is_some_and(|f| f.contains("faces +x tilted")), "{fix}");
}
