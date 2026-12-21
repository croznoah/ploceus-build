//! Replays a failure snapshot (a fixture written by `PLOCEUS_DUMP_FAIL=<dir>` or `ploceus explain`,
//! see `ploceus_kernel::snapshot`): reruns just that kernel operation on its operands and prints
//! what it comes to, with the failure's record and the tolerances of every entity it names.
//!
//!     cargo run --profile iter -p ploceus-kernel --example replay -- <fixture-dir> [--quiet]
//!     cargo run --profile iter -p ploceus-kernel --example replay -- <fixture-dir> --promote <name>
//!     cargo run --profile iter -p ploceus-kernel --example replay -- --all <dir>
//!
//! `--promote <name>` copies the fixture to `crates/ploceus-kernel/tests/fixtures/<name>/` with
//! an `expect.txt` (what it does now: `refuses <signature>`, or `valid`); `tests/fixtures.rs`
//! replays every fixture there. `--all <dir>` replays every fixture under `dir`, one line each.
//!
//! Exit status: 0 when the replay matches the fixture (the same failure signature, or what
//! `expect.txt` asks for), 1 when it differs, 2 on a usage error or an unreadable fixture.

use ploceus_kernel::snapshot::{self, Replay};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let usage = "usage: replay <fixture-dir> [--quiet] [--promote <name>] | replay --all <dir>";
    if args.first().map(String::as_str) == Some("--all") {
        let Some(root) = args.get(1) else {
            eprintln!("{usage}");
            return ExitCode::from(2);
        };
        return all(Path::new(root));
    }
    let Some(dir) = args.first().filter(|a| !a.starts_with("--")) else {
        eprintln!("{usage}");
        return ExitCode::from(2);
    };
    let quiet = args.iter().any(|a| a == "--quiet");
    let promote = args.iter().position(|a| a == "--promote").map(|i| args.get(i + 1).cloned());
    if let Some(None) = promote {
        eprintln!("--promote takes a name\n{usage}");
        return ExitCode::from(2);
    }
    let fx = match snapshot::load(Path::new(dir)) {
        Ok(f) => f,
        Err(e) => {
            eprintln!("cannot read the fixture: {e}");
            return ExitCode::from(2);
        }
    };
    if let Some(Some(name)) = promote {
        let tests = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
        return match snapshot::promote(Path::new(dir), &tests, &name) {
            Ok(expect) => {
                println!("kept as {} (expect: {expect}); `cargo test --profile iter -p ploceus-kernel fixtures::` replays it", tests.join(&name).display());
                ExitCode::SUCCESS
            }
            Err(e) => {
                eprintln!("not kept: {e}");
                ExitCode::FAILURE
            }
        };
    }
    println!("replay {}: {}", fx.dir.display(), fx.call.rust());
    let t = std::time::Instant::now();
    let r = fx.replay();
    let ms = t.elapsed().as_secs_f64() * 1e3;
    let same = match &r {
        Replay::Failed(e) => {
            let sig = e.fault.signature();
            let verdict = match &fx.signature {
                Some(s) if *s == sig => "fails the same way",
                Some(_) => "fails DIFFERENTLY",
                None => "fails",
            };
            println!("{verdict} in {ms:.1} ms");
            if !quiet {
                print!("{}", fx.trace(e));
            }
            if let Some(s) = fx.signature.as_ref().filter(|s| **s != sig) {
                println!("was: {s}");
            }
            fx.signature.as_ref().is_none_or(|s| *s == sig)
        }
        Replay::Built(b, ok) => {
            println!("BUILDS in {ms:.1} ms ({}; {} faces)", if *ok { "valid" } else { "INVALID" }, b.faces.len());
            if let Some(s) = &fx.signature {
                println!("was: {s}");
            }
            fx.signature.is_none()
        }
    };
    match fx.meets(&r) {
        Ok(()) if fx.expect.is_some() => {
            println!("expect.txt: met");
            ExitCode::SUCCESS
        }
        Ok(()) if same => ExitCode::SUCCESS,
        Ok(()) => ExitCode::FAILURE,
        Err(e) => {
            println!("expect.txt: {e}");
            ExitCode::FAILURE
        }
    }
}

fn all(root: &Path) -> ExitCode {
    let mut dirs: Vec<PathBuf> = std::fs::read_dir(root).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.join("call.txt").exists()).collect();
    dirs.sort();
    let mut bad = 0;
    for d in &dirs {
        let name = d.file_name().map_or(String::new(), |n| n.to_string_lossy().into_owned());
        let fx = match snapshot::load(d) {
            Ok(f) => f,
            Err(e) => {
                println!("{name}: unreadable: {e}");
                bad += 1;
                continue;
            }
        };
        let t = std::time::Instant::now();
        let r = fx.replay();
        let ms = t.elapsed().as_secs_f64() * 1e3;
        let got = match &r {
            Replay::Failed(e) => e.fault.signature(),
            Replay::Built(_, true) => "valid".into(),
            Replay::Built(_, false) => "invalid".into(),
        };
        let ok = match (&fx.expect, &fx.signature) {
            (Some(_), _) => fx.meets(&r).is_ok(),
            (None, Some(s)) => *s == got,
            (None, None) => true,
        };
        if !ok {
            bad += 1;
        }
        println!("{name}: {} {got} ({ms:.1} ms)", if ok { "ok" } else { "DIFFERS" });
    }
    println!("{} fixtures, {bad} differ", dirs.len());
    if bad == 0 { ExitCode::SUCCESS } else { ExitCode::FAILURE }
}
