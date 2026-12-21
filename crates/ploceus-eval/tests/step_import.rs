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
    let m = ploceus_eval::evaluate_in(&src, path.parent());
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
    let src = "part a { body = box(20, 10, h: 5) }\npart b { body = cylinder(d: 8, h: 12) at {x: 30, y: 5, z: 2} }\n";
    let m = ploceus_eval::evaluate(src);
    let parts: Vec<StepPart> = m.parts.iter().map(|p| StepPart { name: &p.name, body: p.body.as_ref().unwrap(), colour: None }).collect();
    let back = read_step(&step_string("asm", &parts)).unwrap();
    assert_eq!(back.solids, 2);
    let want: f64 = m.parts.iter().map(|p| mass_props(p.body.as_ref().unwrap()).volume).sum();
    assert!((mass_props(&back.body).volume - want).abs() < 1e-6 * want);
    let (lo, hi) = back.body.bounds().unwrap();
    assert!((lo.x + 10.0).abs() < 1e-9 && (hi.x - 34.0).abs() < 1e-9 && (hi.z - 14.0).abs() < 1e-9, "{lo:?} {hi:?}");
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
    let src = "part a {\n  body = box(30, 20, h: 10)\n  hole = cut cylinder(d: 6, h: 10) at {x: 5}\n  round = fillet body.top.edges 2\n}\npart b {\n  body = cylinder(d: 20, h: 15)\n  cap = add sphere(d: 20) at {z: 15}\n}\npart c {\n  body = cone(d1: 20, d2: 8, h: 12)\n  dent = cut sphere(d: 10) at {z: 12}\n}\n";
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
