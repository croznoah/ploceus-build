//! `ploceus explain <file.weave> [--feature part.feature] [--out dir] [--radius mm] [--no-render]`:
//! everything needed to debug a refused or failed feature in the kernel, without the language.
//!
//! The design is built with the kernel keeping each failed operation and its operands
//! (`ploceus_kernel::capture`). For the feature asked for (default: the first error), it prints
//! the error and its fix, the feature's inputs (its line, the params it uses, what the digest
//! says of it), the kernel operation that failed with its arguments, each operand's size and
//! validity, the faces, edges and vertices near the failure point (surface types and
//! parameters), then writes:
//!   - each operand as a B-rep dump (`ploceus_kernel::dump`), checked by running the operation
//!     again on the dumps read back;
//!   - `overview.png` (the operands, the faces involved in orange) and `close.png` (zoomed at
//!     the failure point);
//!   - `repro_test.rs`: a kernel test that loads the dumps and calls the operation;
//!   - `fixture/`: the failure snapshot (`ploceus_kernel::snapshot`: operands, `call.txt`,
//!     `failure.json` with the kernel's structured record, `uv.svg` of the loops of a face a
//!     boolean could not rebuild), which the kernel's `replay` example reruns in milliseconds
//!     and turns into a regression test (`--promote <name>`).

use ploceus_geom::{Curve, Surface, Vec3, v3};
use ploceus_kernel::capture::{Call, Failure, RunAgain};
use ploceus_kernel::{Body, EdgeId, FaceId};
use ploceus_lang::{Diag, Severity};
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

static BUILT: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

const USAGE: &str = "usage: ploceus explain <file.weave> [--feature part.feature] [--out dir] [--radius mm] [--no-render] [--time 120s]";

pub fn run(args: &[String]) -> ExitCode {
    let a = match crate::reduce::Args::parse(args, &["--feature", "--out", "--radius", "--time"], &["--no-render"]) {
        Ok(a) => a,
        Err(e) => {
            eprintln!("{e}\n{USAGE}");
            return ExitCode::from(2);
        }
    };
    let flag = |n: &str| a.get(n).map(str::to_string);
    let path = a.file.clone();
    let src = match std::fs::read_to_string(&path) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("cannot read {path}: {e}");
            return ExitCode::from(2);
        }
    };
    let radius: Option<f64> = match flag("--radius").map(|r| r.trim_end_matches("mm").trim().parse::<f64>()) {
        None => None,
        Some(Ok(r)) if r > 0.0 => Some(r),
        Some(_) => {
            eprintln!("--radius takes a distance in mm, e.g. --radius 3");
            return ExitCode::from(2);
        }
    };
    let time = match flag("--time").map(|t| crate::reduce::parse_secs(&t)) {
        None => 120.0,
        Some(Some(t)) if t > 0.0 => t,
        Some(_) => {
            eprintln!("--time takes seconds or minutes: 120s, 5m");
            return ExitCode::from(2);
        }
    };
    let name = Path::new(&path).file_name().map_or(path.clone(), |n| n.to_string_lossy().into_owned());
    let dir = Path::new(&path).parent();
    let wanted = flag("--feature");
    // The build never runs on forever (it is the thing being debugged): past `--time` it is
    // stopped with the kernel failures kept so far.
    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_secs_f64(time));
        if BUILT.load(std::sync::atomic::Ordering::SeqCst) {
            println!("explain did not finish in {time} s: the build did, the search or the pictures after it did not (try --no-render, a smaller --radius): stopped (exit 1)");
            let _ = std::io::Write::flush(&mut std::io::stdout());
            std::process::exit(1);
        }
        let fails = ploceus_kernel::capture::stop();
        println!("the build did not finish in {time} s: stopped (exit 1). `ploceus reduce <file> --keep timeout` finds the smallest design that hangs{}", kept_so_far(&fails));
        let _ = std::io::Write::flush(&mut std::io::stdout());
        std::process::exit(1);
    });
    ploceus_kernel::capture::start();
    let built = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| ploceus_eval::evaluate_in(&src, dir)));
    let fails = ploceus_kernel::capture::stop();
    BUILT.store(true, std::sync::atomic::Ordering::SeqCst);
    let model = match built {
        Ok(m) => m,
        Err(p) => {
            let msg = p.downcast_ref::<String>().cloned().or_else(|| p.downcast_ref::<&str>().map(|s| s.to_string())).unwrap_or_default();
            println!("the build panicked: {msg} (where: the `panicked at` line above). `ploceus reduce <file> --keep panic` finds the smallest design that panics there{}", kept_so_far(&fails));
            return ExitCode::FAILURE;
        }
    };
    let errors: Vec<&Diag> = model.diags.iter().filter(|d| d.severity == Severity::Error).collect();
    let picked = match &wanted {
        Some(w) => errors.iter().find(|d| d.path.as_deref() == Some(w.as_str())).or_else(|| errors.iter().find(|d| d.path.as_deref().is_some_and(|p| p.ends_with(&format!(".{w}"))))),
        None => errors.iter().find(|d| d.path.is_some()).or(errors.first()),
    };
    // No error, but a part whose mesh is broken (what `ploceus corpus` counts as invalid): that.
    let broken: Option<Diag> = if errors.is_empty() {
        model.parts.iter().filter(|p| !p.given).find_map(|p| {
            let b = p.body.as_ref()?;
            let mesh = ploceus_kernel::tessellate(b, &ploceus_kernel::MeshParams::default());
            crate::gate::mesh_ok(&p.name, b, &mesh, false).err().map(|e| Diag::error("E0598", e, ploceus_lang::diag::Span::default()).path(p.name.clone()))
        })
    } else {
        None
    };
    let Some(diag) = picked.copied().or(broken.as_ref()) else {
        let what = if errors.is_empty() { "the design builds with no errors".to_string() } else { format!("no error at {}: the errors are at {}", wanted.unwrap_or_default(), errors.iter().filter_map(|d| d.path.clone()).collect::<Vec<_>>().join(", ")) };
        println!("nothing to explain: {what}");
        return if errors.is_empty() { ExitCode::SUCCESS } else { ExitCode::from(2) };
    };
    let feat_path = diag.path.clone().unwrap_or_else(|| "design".into());
    let (part_name, feat_name) = feat_path.split_once('.').map_or((feat_path.as_str(), ""), |(a, b)| (a, b));
    let mut o = String::new();
    let _ = writeln!(o, "explain {feat_path} in {path}: error[{}] ({} error{} in the build, {} kernel failure{} kept)", diag.code, errors.len(), s(errors.len()), fails.len(), s(fails.len()));
    if broken.is_some() {
        let _ = writeln!(o, "invalid: {}", diag.message);
    } else {
        o.push_str(&model.render(diag, &src, &name));
    }
    if errors.len() > 1 {
        let others: Vec<String> = errors.iter().filter(|d| !std::ptr::eq(**d, diag)).take(6).map(|d| format!("{} {}", d.code, d.path.as_deref().unwrap_or("-"))).collect();
        let _ = writeln!(o, "other errors: {} (--feature <part.feature> to explain one)", others.join(", "));
    }
    // The feature's inputs.
    let part = model.parts.iter().find(|p| p.name == part_name);
    let _ = writeln!(o, "\n== inputs");
    if let Some(p) = part {
        for f in &p.features {
            let mark = if f.name == feat_name { ">>" } else { "  " };
            let ext = f.extent.map(|(lo, hi)| format!("  [{} .. {}]", pt(lo), pt(hi))).unwrap_or_default();
            let _ = writeln!(o, "{mark} {:10} {:?} {}{ext}", f.name, f.status, f.summary.trim());
        }
    }
    let line = if broken.is_some() { "" } else { line_at(&src, diag.span.start as usize) };
    let used: Vec<String> = model.params.iter().filter(|p| words(line).any(|w| w == p.name)).map(|p| format!("{} = {}", p.name, p.value)).collect();
    if !used.is_empty() {
        let _ = writeln!(o, "params on its line: {}", used.join(", "));
    }
    // The kernel failure behind it.
    let chosen = choose(&fails, diag, feat_name);
    let out_dir = PathBuf::from(flag("--out").unwrap_or_else(|| format!(".ploceus-explain/{}.{}", Path::new(&path).file_stem().map_or("design".into(), |s| s.to_string_lossy()), feat_path)));
    if let Err(e) = std::fs::create_dir_all(&out_dir) {
        eprintln!("cannot create {}: {e}", out_dir.display());
        return ExitCode::FAILURE;
    }
    let message = format!("{} {}", diag.message, diag.fix.as_deref().unwrap_or(""));
    let (bodies, names, call): (Vec<Body>, Vec<String>, Option<&Call>) = match chosen {
        Some((f, how)) => {
            let _ = writeln!(o, "\n== kernel: {} failed ({how})", f.call.name());
            let _ = writeln!(o, "call: {}", f.call.rust());
            let _ = writeln!(o, "error: {}", f.error.message);
            if let Some(h) = &f.error.hint {
                let _ = writeln!(o, "hint: {h}");
            }
            let _ = writeln!(o, "record: {}", f.error.fault.summary());
            let _ = writeln!(o, "signature: {}", f.error.fault.signature());
            for sp in f.error.spots.iter().skip(1).take(5) {
                let _ = writeln!(o, "also at: face #{} ({}) between e{} and e{}: {}", sp.face.0, sp.tag, sp.edges[0].0, sp.edges[1].0, sp.message);
            }
            let others = fails.iter().filter(|g| !std::ptr::eq(*g, f)).count();
            if others > 0 {
                let mut by: Vec<String> = fails.iter().filter(|g| !std::ptr::eq(*g, f)).map(|g| format!("{} ({})", g.call.name(), g.error.message.chars().take(70).collect::<String>())).collect();
                by.dedup();
                let _ = writeln!(o, "other kernel failures in the build ({others}, retries and fallbacks included): {}", by.into_iter().take(4).collect::<Vec<_>>().join("; "));
            }
            (f.operands.clone(), f.call.operand_names().iter().map(|s| s.to_string()).collect(), Some(&f.call))
        }
        None => {
            let _ = writeln!(o, "\n== kernel: no kernel operation failed for it{}", if fails.is_empty() { "" } else { " (failures kept were for other features)" });
            if broken.is_some() {
                let _ = writeln!(o, "every operation succeeded, yet the finished part's mesh is broken (a kernel bug: a face or edge it made is wrong). Below: the finished part; the feature names on the faces near the point say which line made them");
            } else {
                let _ = writeln!(o, "the evaluator refused it before (or without) calling the kernel: its message and fix come from ploceus-eval. Below: the part as built before it");
            }
            match part.and_then(|p| p.body.clone()) {
                Some(b) => (vec![b], vec!["part".to_string()], None),
                None => (Vec::new(), Vec::new(), None),
            }
        }
    };
    // Where it failed.
    let point = chosen
        .and_then(|(f, _)| f.error.fault.at)
        .or_else(|| point_in(&message))
        .or_else(|| chosen.and_then(|(f, _)| f.error.spots.first().map(|sp| edge_mid(&f.operands[0], sp.edges[0]).lerp(edge_mid(&f.operands[0], sp.edges[1]), 0.5))))
        .or_else(|| call.and_then(|c| c.edges().first().map(|&e| edge_mid(&bodies[0], e))))
        .or_else(|| part.and_then(|p| p.features.iter().find(|f| f.name == feat_name)).and_then(|f| f.extent).map(|(lo, hi)| lo.lerp(hi, 0.5)));
    let size_hint = match call {
        Some(Call::Blend { size, .. }) => size.start.max(size.end),
        Some(Call::RestOfOutline { size, .. }) => *size,
        Some(Call::Shell { thickness, .. }) => *thickness,
        _ => 0.0,
    };
    let r = radius.unwrap_or((3.0 * size_hint).clamp(3.0, 20.0));
    if let Some(p) = point {
        let from = if chosen.is_some_and(|(f, _)| f.error.fault.at.is_some()) {
            "the kernel's record"
        } else if point_in(&message).is_some() {
            "the message"
        } else {
            "the operands"
        };
        let _ = writeln!(o, "failure point: {} (from {from}), looking within {} mm", pt(p), num(r));
    }
    // Faces the problem names or touches.
    let mut hot: Vec<(usize, FaceId)> = Vec::new();
    if let Some((f, _)) = chosen {
        for sp in f.error.spots.iter().take(3) {
            hot.push((0, sp.face));
        }
        // The faces the kernel's record names.
        for x in &f.error.fault.entities {
            if let Some(face) = x.face {
                let k = x.body.map_or(0, |b| b as usize);
                if k < f.operands.len() && face.ix() < f.operands[k].faces.len() && f.operands[k].faces[face.ix()].tag.feature == x.tag.as_ref().map_or(String::new(), |t| t.feature.clone()) {
                    hot.push((k, face));
                }
            }
        }
    }
    for (k, b) in bodies.iter().enumerate() {
        for (i, f) in b.faces.iter().enumerate() {
            let t = f.tag.to_string();
            if t.len() > 3 && (message.contains(&format!("`{t}`")) || chosen.is_some_and(|(c, _)| c.error.message.contains(&t))) {
                hot.push((k, FaceId(i as u32)));
            }
        }
    }
    // Each operand.
    for (k, b) in bodies.iter().enumerate() {
        let _ = writeln!(o, "\n== operand {}: {}", names[k], body_line(b));
        if let Some(p) = point {
            near(&mut o, b, p, r, call.filter(|_| k == 0).map_or(&[][..], |c| c.edges()), &mut hot, k);
        }
    }
    hot.sort();
    hot.dedup();
    // The dumps, read back and run again.
    let stem = feat_path.replace('.', "_");
    let mut files = Vec::new();
    for (k, b) in bodies.iter().enumerate() {
        let f = out_dir.join(format!("{stem}-{}.brep", names[k]));
        if let Err(e) = std::fs::write(&f, ploceus_kernel::dump::save(b)) {
            eprintln!("cannot write {}: {e}", f.display());
            return ExitCode::FAILURE;
        }
        files.push(std::fs::canonicalize(&f).unwrap_or(f));
    }
    let _ = writeln!(o, "\n== reproduce");
    if !files.is_empty() {
        let _ = writeln!(o, "dumps: {}", files.iter().map(|f| f.display().to_string()).collect::<Vec<_>>().join(" "));
    }
    if let Some((f, _)) = chosen {
        let back: Result<Vec<Body>, String> = files.iter().map(|p| std::fs::read_to_string(p).map_err(|e| e.to_string()).and_then(|t| ploceus_kernel::dump::load(&t))).collect();
        match back {
            Err(e) => {
                let _ = writeln!(o, "replay: the dumps do not read back: {e}");
            }
            Ok(back) => {
                let t0 = std::time::Instant::now();
                let again = f.call.replay(&back);
                let ms = t0.elapsed().as_secs_f64() * 1e3;
                let _ = match again {
                    Some(e) if e.message == f.error.message && e.fault.signature() == f.error.fault.signature() => writeln!(o, "replay from the dumps: fails the same way in {ms:.0} ms (the test below reproduces it)"),
                    Some(e) if e.fault.signature() == f.error.fault.signature() => writeln!(o, "replay from the dumps: the same failure ({}) in {ms:.0} ms, in other words: {}", e.fault.signature(), e.message),
                    Some(e) => writeln!(o, "replay from the dumps: fails differently in {ms:.0} ms: {} [{}]", e.message, e.fault.signature()),
                    None => writeln!(o, "replay from the dumps: SUCCEEDS in {ms:.0} ms; the failure needs state the dump does not carry (a time budget, a cache, an earlier call)"),
                };
            }
        }
        // The failure snapshot: replayable and promotable to a regression test.
        let fx = out_dir.join("fixture");
        match ploceus_kernel::snapshot::write(&fx, f) {
            Ok(()) => {
                let fx = std::fs::canonicalize(&fx).unwrap_or(fx);
                let extra = if f.error.fault.detail.is_some() { ", uv.svg, curves.txt" } else { "" };
                let _ = writeln!(o, "fixture: {} (operands, call.txt, failure.json{extra})", fx.display());
                let _ = writeln!(o, "  replay: cargo run --profile iter -p ploceus-kernel --example replay -- {}", fx.display());
                let _ = writeln!(o, "  as a regression test: cargo run --profile iter -p ploceus-kernel --example replay -- {} --promote {}", fx.display(), stem.to_ascii_lowercase());
            }
            Err(e) => {
                let _ = writeln!(o, "fixture: could not write {}: {e}", fx.display());
            }
        }
        let test = rust_test(&feat_path, &path, diag.code, f, &files);
        let tf = out_dir.join("repro_test.rs");
        let _ = std::fs::write(&tf, &test);
        let _ = writeln!(o, "kernel test ({}; paste it into an existing test file in crates/ploceus-kernel/tests/, which builds faster than a new one, and move the dumps under tests/data/ to commit it):", tf.display());
        o.push_str(&test);
    } else if !files.is_empty() {
        let fname: String = feat_path.chars().map(|c| if c.is_alphanumeric() { c.to_ascii_lowercase() } else { '_' }).collect();
        let load = format!("ploceus_kernel::dump::load(&std::fs::read_to_string({:?}).unwrap()).unwrap()", files[0].display().to_string());
        let test = if broken.is_some() {
            format!("// `ploceus explain`: {feat_path} in {path}: the finished part's mesh is broken.\n#[test]\nfn repro_{fname}_mesh() {{\n    let b = {load};\n    let m = ploceus_kernel::tessellate(&b, &ploceus_kernel::MeshParams::default());\n    let v = ploceus_kernel::validate_mesh(&m, Some(&b));\n    assert!(v.is_valid(), \"{{:?}}\", v.problems);\n}}\n")
        } else {
            format!("// `ploceus explain`: {feat_path} in {path}: the part before the refused line.\n#[test]\nfn part_before_{fname}() {{\n    let b = {load};\n    assert!(ploceus_kernel::check(&b).is_valid());\n}}\n")
        };
        let tf = out_dir.join("repro_test.rs");
        let _ = std::fs::write(&tf, &test);
        let _ = writeln!(o, "kernel test ({}):", tf.display());
        o.push_str(&test);
    }
    // Pictures.
    if !a.has("--no-render") && !bodies.is_empty() {
        let mut parts: Vec<crate::view::Part> = bodies.iter().zip(&names).map(|(b, n)| crate::view::Part { name: n.as_str(), body: b, reference: false, color: None, bought: false }).collect();
        // The failure point: a small cube centred on it (drawn grey like the faces not
        // involved, so it shows against the orange ones).
        let marker = point.and_then(|p| {
            let s = (r / 2.5).clamp(0.5, 5.0);
            ploceus_kernel::extrude(&ploceus_geom::Frame::WORLD.offset(p - v3(0.0, 0.0, s / 2.0)), &ploceus_kernel::Profile::rect(s, s), s, &ploceus_kernel::ExtrudeNames::new("failure_point")).ok()
        });
        if let Some(m) = &marker {
            parts.push(crate::view::Part { name: "failure point", body: m, reference: false, color: None, bought: false });
        }
        let highlight: Vec<String> = hot.iter().map(|(k, f)| format!("{}#{}", names[*k], f.0)).collect();
        let header = format!("EXPLAIN {} {}: {}   ORANGE: FACES INVOLVED, GREY CUBE: THE FAILURE POINT", feat_path.to_uppercase(), diag.code, call.map_or("EVALUATOR REFUSAL, THE PART BEFORE IT".to_string(), |c| format!("{} OPERANDS {}", c.name().to_uppercase(), names.join(", ").to_uppercase())));
        let opts = |focus: Option<Vec3>, zoom: Option<f64>| crate::view::Options { style: crate::view::Style::Engineering, section: None, highlight: highlight.clone(), header: header.clone(), looks: Vec::new(), apart: false, focus, zoom };
        ploceus_render::warm_up();
        let views = [crate::view::View::Iso, crate::view::View::Front, crate::view::View::Right, crate::view::View::Top];
        let over = out_dir.join("overview.png");
        let _ = std::fs::write(&over, crate::view::render(&parts, &views, &opts(None, None)).to_png());
        let mut wrote = vec![over.display().to_string()];
        if let Some(p) = point {
            let span = bodies.iter().filter_map(|b| b.bounds()).map(|(lo, hi)| (hi - lo).length()).fold(0.0, f64::max);
            let zoom = (span / (8.0 * r)).clamp(1.5, 30.0);
            let close = out_dir.join("close.png");
            let mut o2 = opts(Some(p), Some(zoom));
            o2.header = format!("{} {}, AT THE CENTRE", o2.header, pt(p));
            let _ = std::fs::write(&close, crate::view::render(&parts, &[crate::view::View::Iso, crate::view::View::IsoBack], &o2).to_png());
            wrote.push(close.display().to_string());
        }
        let _ = writeln!(o, "pictures: {}", wrote.join(" "));
    }
    print!("{o}");
    ExitCode::SUCCESS
}

/// The kernel failures kept before a build was cut short, one line each.
fn kept_so_far(fails: &[Failure]) -> String {
    let mut o = String::new();
    if !fails.is_empty() {
        let _ = write!(o, "\nkernel failures before that ({}):", fails.len());
        for f in fails.iter().rev().take(5) {
            let _ = write!(o, "\n  {}: {}", f.call.name(), f.error.message.chars().take(160).collect::<String>());
        }
    }
    o
}

fn s(n: usize) -> &'static str {
    if n == 1 { "" } else { "s" }
}

fn num(x: f64) -> String {
    ploceus_lang::units::trim((x * 1000.0).round() / 1000.0)
}

fn pt(p: Vec3) -> String {
    format!("({}, {}, {})", num(p.x), num(p.y), num(p.z))
}

fn words(line: &str) -> impl Iterator<Item = &str> {
    line.split(|c: char| !(c.is_alphanumeric() || c == '_')).filter(|w| !w.is_empty())
}

fn line_at(src: &str, at: usize) -> &str {
    let at = at.min(src.len());
    let a = src[..at].rfind('\n').map_or(0, |k| k + 1);
    let b = src[at..].find('\n').map_or(src.len(), |k| at + k);
    &src[a..b]
}

/// The kernel failure behind an error: the one whose message the error repeats, else one
/// given the feature's name; the last such when there are several (retries come first).
fn choose<'a>(fails: &'a [Failure], d: &Diag, feature: &str) -> Option<(&'a Failure, &'static str)> {
    // The failure whose record the error carries.
    if let Some(sig) = &d.signature
        && let Some(f) = fails.iter().rev().find(|f| f.error.fault.signature() == *sig && f.call.feature().is_none_or(|n| n == feature))
    {
        return Some((f, "its record is the error's"));
    }
    let text = format!("{} {} {}", d.message, d.fix.as_deref().unwrap_or(""), d.label.as_deref().unwrap_or(""));
    let said = |f: &Failure| {
        let m = f.error.message.as_str();
        let head: String = m.chars().take(40).collect();
        !m.is_empty() && (text.contains(m) || (head.len() >= 20 && text.contains(&head)))
    };
    if let Some(f) = fails.iter().rev().find(|f| said(f) && f.call.feature().is_none_or(|n| n == feature)) {
        return Some((f, "its message is the error's"));
    }
    if let Some(f) = fails.iter().rev().find(|f| said(f)) {
        return Some((f, "its message is the error's"));
    }
    fails.iter().rev().find(|f| f.call.feature() == Some(feature)).map(|f| (f, "the last failure given this feature's name"))
}

/// The first `(x, y, z)` in a text.
fn point_in(text: &str) -> Option<Vec3> {
    let re = regex::Regex::new(r"\((-?[0-9]+(?:\.[0-9]+)?(?:e-?[0-9]+)?),\s*(-?[0-9]+(?:\.[0-9]+)?(?:e-?[0-9]+)?),\s*(-?[0-9]+(?:\.[0-9]+)?(?:e-?[0-9]+)?)\)").ok()?;
    let c = re.captures(text)?;
    Some(v3(c[1].parse().ok()?, c[2].parse().ok()?, c[3].parse().ok()?))
}

fn edge_mid(b: &Body, e: EdgeId) -> Vec3 {
    b.edges.get(e.ix()).map_or(Vec3::ZERO, |ed| ed.curve.eval(0.5 * (ed.t0 + ed.t1)))
}

fn body_line(b: &Body) -> String {
    let (lo, hi) = b.bounds().unwrap_or_default();
    let size = hi - lo;
    let check = ploceus_kernel::check(b);
    let valid = if check.is_valid() { "valid".to_string() } else { format!("NOT VALID: {}", check.problems.iter().take(3).cloned().collect::<Vec<_>>().join("; ")) };
    format!("{} x {} x {} mm at {} .. {}, {} faces, {} edges, {} vertices, {} shells; {valid}", num(size.x), num(size.y), num(size.z), pt(lo), pt(hi), b.faces.len(), b.edges.len(), b.vertices.len(), b.shells.len())
}

pub fn surface_text(s: &Surface) -> String {
    match s {
        Surface::Plane { frame } => format!("plane at {} normal {}", pt(frame.origin), pt(frame.z)),
        Surface::Cylinder { frame, radius } => format!("cylinder r {} axis {} through {}", num(*radius), pt(frame.z), pt(frame.origin)),
        Surface::Cone { frame, radius, half_angle } => format!("cone r {} at its origin, half angle {} deg, axis {} through {}", num(*radius), num(half_angle.to_degrees()), pt(frame.z), pt(frame.origin)),
        Surface::Sphere { frame, radius } => format!("sphere r {} at {}", num(*radius), pt(frame.origin)),
        Surface::Torus { frame, major, minor } => format!("torus R {} r {} axis {} at {}", num(*major), num(*minor), pt(frame.z), pt(frame.origin)),
        Surface::Spline(sp) => format!("spline surface degree {}x{}, {}x{} control points{}{}{}", sp.du, sp.dv, sp.nu, sp.nv, if sp.weights.is_empty() { "" } else { ", rational" }, if sp.tol > 0.0 { format!(", fitted within {:.1e} mm", sp.tol) } else { String::new() }, if sp.base.is_some() { ", extended" } else { "" }),
    }
}

pub fn curve_text(c: &Curve) -> String {
    match c {
        Curve::Line { dir, .. } => format!("line along {}", pt(*dir)),
        Curve::Circle { frame, radius } => format!("circle r {} at {} axis {}", num(*radius), pt(frame.origin), pt(frame.z)),
        Curve::Section(s) => {
            let base = if s.tube > 0.0 { "torus" } else if s.slope != 0.0 { "cone" } else { "cylinder" };
            let other = surface_text(&s.other);
            format!("section of a {base} r {} with a {} (branch {})", num(s.radius), other.split(" r ").next().unwrap_or(&other).split(" at ").next().unwrap_or(""), s.branch)
        }
        Curve::Spline(sp) => format!("spline curve degree {}, {} control points{}", sp.degree, sp.ctrl.len(), if sp.tol > 0.0 { format!(", fitted within {:.1e} mm", sp.tol) } else { String::new() }),
    }
}

fn seg_dist(p: Vec3, a: Vec3, b: Vec3) -> f64 {
    let ab = b - a;
    let t = if ab.length_sq() > 0.0 { ((p - a).dot(ab) / ab.length_sq()).clamp(0.0, 1.0) } else { 0.0 };
    (a + ab * t - p).length()
}

fn tri_dist(p: Vec3, a: Vec3, b: Vec3, c: Vec3) -> f64 {
    let n = (b - a).cross(c - a);
    if n.length_sq() > 1e-24 {
        let n = n.normalized();
        let d = (p - a).dot(n);
        let q = p - n * d;
        let inside = [(a, b), (b, c), (c, a)].iter().all(|&(u, v)| (v - u).cross(q - u).dot(n) >= -1e-12);
        if inside {
            return d.abs();
        }
    }
    seg_dist(p, a, b).min(seg_dist(p, b, c)).min(seg_dist(p, c, a))
}

/// Points along an edge.
fn edge_points(b: &Body, e: usize) -> Vec<Vec3> {
    let ed = &b.edges[e];
    (0..=24).map(|k| ed.curve.eval(ed.t0 + (ed.t1 - ed.t0) * k as f64 / 24.0)).collect()
}

/// The faces, edges and vertices of `b` within `r` of `p`, nearest first.
fn near(o: &mut String, b: &Body, p: Vec3, r: f64, picked: &[EdgeId], hot: &mut Vec<(usize, FaceId)>, k: usize) {
    let mut face_d = vec![f64::INFINITY; b.faces.len()];
    // The mesh can fail on a broken body: then the edges alone say how near a face is.
    if let Ok(mesh) = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| ploceus_kernel::tessellate(b, &ploceus_kernel::MeshParams { chord_tol: 0.05, max_angle: 0.3 }))) {
        for (t, f) in mesh.triangles.iter().zip(&mesh.tri_face) {
            let [a, bb, c] = t.map(|i| mesh.positions[i as usize]);
            let d = tri_dist(p, a, bb, c);
            if d < face_d[f.ix()] {
                face_d[f.ix()] = d;
            }
        }
    }
    let edge_d: Vec<f64> = (0..b.edges.len()).map(|e| edge_points(b, e).windows(2).map(|w| seg_dist(p, w[0], w[1])).fold(f64::INFINITY, f64::min)).collect();
    for (e, &d) in edge_d.iter().enumerate() {
        for f in b.edge_faces(EdgeId(e as u32)) {
            face_d[f.ix()] = face_d[f.ix()].min(d);
        }
    }
    let mut faces: Vec<(f64, usize)> = face_d.iter().enumerate().filter(|(_, d)| **d <= r).map(|(i, d)| (*d, i)).collect();
    faces.sort_by(|a, b| a.0.total_cmp(&b.0));
    let _ = writeln!(o, "faces within {} mm: {}", num(r), faces.len());
    for &(d, i) in faces.iter().take(12) {
        let f = &b.faces[i];
        let merged = if f.merged.is_empty() { String::new() } else { format!(" (merged {})", f.merged.iter().map(|t| t.to_string()).collect::<Vec<_>>().join(", ")) };
        let _ = writeln!(o, "  #{i:<3} {:24} {:>6} mm  {}{}{merged}", f.tag.to_string(), num(d), surface_text(&b.surfaces[f.surface.ix()]), if f.sense { "" } else { ", normal reversed" });
    }
    if faces.len() > 12 {
        let _ = writeln!(o, "  (+{} more)", faces.len() - 12);
    }
    hot.extend(faces.iter().take(3).map(|&(_, i)| (k, FaceId(i as u32))));
    let mut edges: Vec<(f64, usize)> = edge_d.iter().enumerate().filter(|(_, d)| **d <= r).map(|(e, d)| (*d, e)).collect();
    edges.sort_by(|a, b| a.0.total_cmp(&b.0));
    let given_near = edges.iter().filter(|(_, e)| picked.contains(&EdgeId(*e as u32))).count();
    let given = if picked.is_empty() { String::new() } else { format!(" (* = given to the operation: {given_near} here, {} further away)", picked.len() - given_near) };
    let _ = writeln!(o, "edges within {} mm: {}{given}", num(r), edges.len());
    for &(_, e) in &edges {
        if picked.contains(&EdgeId(e as u32)) {
            hot.extend(b.edge_faces(EdgeId(e as u32)).into_iter().map(|f| (k, f)));
        }
    }
    for &(d, e) in edges.iter().take(16) {
        let ed = &b.edges[e];
        let len: f64 = edge_points(b, e).windows(2).map(|w| (w[1] - w[0]).length()).sum();
        let fs: Vec<String> = b.edge_faces(EdgeId(e as u32)).iter().map(|f| format!("#{}", f.0)).collect();
        let star = if picked.contains(&EdgeId(e as u32)) { "*" } else { " " };
        let _ = writeln!(o, " {star}e{e:<4} {:>6} mm  {}, length {}, v{} {} -> v{} {}, faces {}{}", num(d), curve_text(&ed.curve), num(len), ed.start.0, pt(b.vertices[ed.start.ix()].point), ed.end.0, pt(b.vertices[ed.end.ix()].point), fs.join(" "), if ed.tol > 1.5e-6 { format!(", tol {:.1e}", ed.tol) } else { String::new() });
    }
    if edges.len() > 16 {
        let _ = writeln!(o, "  (+{} more)", edges.len() - 16);
    }
    let mut verts: Vec<(f64, usize)> = b.vertices.iter().enumerate().map(|(i, v)| ((v.point - p).length(), i)).filter(|(d, _)| *d <= r).collect();
    verts.sort_by(|a, b| a.0.total_cmp(&b.0));
    let _ = writeln!(o, "vertices within {} mm: {}{}", num(r), verts.len(), verts.iter().take(10).map(|(d, i)| format!("  v{i} {} ({} mm{})", pt(b.vertices[*i].point), num(*d), if b.vertices[*i].tol > 1.5e-6 { format!(", tol {:.1e}", b.vertices[*i].tol) } else { String::new() })).collect::<String>());
}

/// A kernel test that loads the dumps and calls the operation.
fn rust_test(feature: &str, design: &str, code: &str, f: &Failure, files: &[PathBuf]) -> String {
    let fname: String = feature.chars().map(|c| if c.is_alphanumeric() { c.to_ascii_lowercase() } else { '_' }).collect();
    let mut t = String::new();
    let _ = writeln!(t, "// `ploceus explain`: {feature} ({code}) in {design}, by {}.", f.call.name());
    let _ = writeln!(t, "#[test]");
    let _ = writeln!(t, "fn repro_{fname}() {{");
    let _ = writeln!(t, "    #[allow(unused_imports)]");
    let _ = writeln!(t, "    use ploceus_kernel::*;");
    let _ = writeln!(t, "    #[allow(unused_imports)]");
    let _ = writeln!(t, "    use ploceus_geom::v3;");
    let _ = writeln!(t, "    let load = |p: &str| dump::load(&std::fs::read_to_string(p).unwrap()).unwrap();");
    for (n, file) in f.call.operand_names().iter().zip(files) {
        let _ = writeln!(t, "    let {n} = load({:?});", file.display().to_string());
    }
    let _ = writeln!(t, "    let r = {};", f.call.rust());
    let _ = writeln!(t, "    // Today it fails: {:?}", f.error.message.chars().take(200).collect::<String>());
    if matches!(f.call, Call::RestOfOutline { .. }) {
        let _ = writeln!(t, "    assert!(r.is_none(), \"{{r:?}}\");");
    } else {
        let _ = writeln!(t, "    let b = r.unwrap_or_else(|e| panic!(\"{{e}}\"));");
        let _ = writeln!(t, "    assert!(check(&b).is_valid(), \"{{:?}}\", check(&b).problems);");
    }
    let _ = writeln!(t, "}}");
    t
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn points_and_lines() {
        assert_eq!(point_in("zero thickness near (0.000, -22.000, 90.000); fix"), Some(v3(0.0, -22.0, 90.0)));
        assert_eq!(point_in("near (-4, 0.01, 53.5) (by 0 mm)"), Some(v3(-4.0, 0.01, 53.5)));
        assert_eq!(point_in("no point (a, b, c)"), None);
        assert_eq!(line_at("a\nbc d\ne", 3), "bc d");
    }
}
