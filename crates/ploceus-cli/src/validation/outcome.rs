//! What one build of one design came to, in the few words the corpus runner, the parameter
//! sweep and the history file count: valid, refused (with a registered code and a fix),
//! failed (an unexplained refusal, an invalid solid or mesh, nothing built, a crash) or out of
//! time.
//!
//! The build itself runs in a child process (`ploceus classify <file> [--set name=value]…`), so
//! a crash or a hang is caught and counted instead of taking the runner down. The child
//! prints one line starting with [`TAG`]; [`Outcome::parse`] reads it back.

use ploceus_eval::Model;
use ploceus_lang::Severity;
use std::fmt::Write as _;

/// The first field of the child's one line.
pub const TAG: &str = "PLOCEUS-CLASSIFY";

/// The lines `ploceus classify --digest` prints for each kernel refusal: code, path, signature.
pub const SIGNATURE_TAG: &str = "PLOCEUS-SIGNATURE";

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Status {
    /// Built, every part a valid solid with a valid mesh, no errors.
    Valid,
    /// Refused precisely: every error has a registered code and a fix line.
    Refused,
    /// An error with no fix line, or with a code the registry does not know.
    Unexplained,
    /// A part that is not a valid solid (E0598) or whose mesh is broken: a kernel bug.
    Invalid,
    /// No error, and yet no made part has a body.
    Empty,
    /// The build process died (a panic or a signal).
    Crashed,
    /// A feature ran out of its time budget (E0597) or the process was stopped at the cap.
    Timeout,
}

impl Status {
    pub const ALL: [Status; 7] = [Status::Valid, Status::Refused, Status::Unexplained, Status::Invalid, Status::Empty, Status::Crashed, Status::Timeout];

    pub fn word(self) -> &'static str {
        match self {
            Status::Valid => "valid",
            Status::Refused => "refused",
            Status::Unexplained => "unexplained",
            Status::Invalid => "invalid",
            Status::Empty => "empty",
            Status::Crashed => "crashed",
            Status::Timeout => "timeout",
        }
    }

    pub fn parse(s: &str) -> Option<Status> {
        Status::ALL.into_iter().find(|x| x.word() == s)
    }

    /// Counted as a failure (as opposed to valid, a precise refusal, or out of time).
    pub fn is_failure(self) -> bool {
        matches!(self, Status::Unexplained | Status::Invalid | Status::Empty | Status::Crashed)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Outcome {
    pub status: Status,
    /// Build time (ms): the CPU time of the build inside its process (without starting the
    /// process or checking meshes), or its wall time where CPU time cannot be read.
    pub ms: f64,
    /// The error codes, sorted and unique.
    pub codes: Vec<String>,
    /// `check` lines that did not pass (the design builds, but misses a stated need).
    pub unmet: usize,
    /// The first refusal (`code path: message; fix: …`) or what failed, on one line.
    pub detail: String,
    /// The warning codes, sorted and unique (`W0524`: edges left sharp, a partial result).
    pub warnings: Vec<String>,
    /// With `--verify-fixes`, whether the first refusal's fix line was tried and builds:
    /// `builds`, `no` (tried, and it does not build or does not clear it), `untried` (out of
    /// time), `-` (no fix with code to try, or not asked).
    pub fix: String,
}

impl Outcome {
    pub fn new(status: Status, detail: impl Into<String>) -> Outcome {
        Outcome { status, ms: 0.0, codes: Vec::new(), unmet: 0, detail: detail.into(), warnings: Vec::new(), fix: "-".into() }
    }

    /// The child's line.
    pub fn line(&self) -> String {
        format!("{TAG}\t{}\t{:.1}\t{}\t{}\t{}\t{}\t{}", self.status.word(), self.ms, self.codes.join(","), self.unmet, one_line(&self.detail), self.warnings.join(","), self.fix)
    }

    /// Reads [`Outcome::line`] back from the child's output (the last such line).
    pub fn parse(out: &str) -> Option<Outcome> {
        let l = out.lines().rev().find(|l| l.starts_with(TAG))?;
        // Warnings and the fix came later: a line without them still reads.
        let f: Vec<&str> = l.splitn(8, '\t').collect();
        if f.len() < 6 {
            return None;
        }
        Some(Outcome {
            status: Status::parse(f[1])?,
            ms: f[2].parse().ok()?,
            codes: f[3].split(',').filter(|c| !c.is_empty()).map(str::to_string).collect(),
            unmet: f[4].parse().ok()?,
            detail: f[5].to_string(),
            warnings: f.get(6).map_or(Vec::new(), |w| w.split(',').filter(|c| !c.is_empty()).map(str::to_string).collect()),
            fix: f.get(7).map_or("-", |x| x.trim()).to_string(),
        })
    }
}

/// Text on one line with no tabs, at most 400 characters.
pub fn one_line(s: &str) -> String {
    let t: String = s.chars().map(|c| if c == '\t' || c == '\n' || c == '\r' { ' ' } else { c }).collect();
    if t.chars().count() > 400 { t.chars().take(397).collect::<String>() + "..." } else { t }
}

/// What a built model came to. `meshes`: also mesh every made part and validate the mesh, as
/// export does (a broken mesh is never exported, so it counts as invalid here).
pub fn classify(m: &Model, meshes: bool) -> Outcome {
    let mut errs: Vec<&ploceus_lang::Diag> = m.diags.iter().filter(|d| d.severity == Severity::Error).collect();
    // A variant that does not build is part of the design not building.
    for v in &m.variants {
        errs.extend(v.diags.iter().filter(|d| d.severity == Severity::Error));
    }
    let mut codes: Vec<String> = errs.iter().map(|d| d.code.to_string()).collect();
    codes.sort();
    codes.dedup();
    let unmet = m.checks.iter().filter(|c| c.look.is_none() && c.pass == Some(false)).count();
    let mut warnings: Vec<String> = m.diags.iter().filter(|d| d.severity == Severity::Warning).map(|d| d.code.to_string()).collect();
    warnings.sort();
    warnings.dedup();
    let fix = match errs.first().and_then(|d| d.fix.as_deref()) {
        Some(f) if f.contains(ploceus_eval::fixes::BUILDS) => "builds",
        Some(f) if f.contains(ploceus_eval::fixes::NOT_TRIED) => "untried",
        Some(f) if f.contains("(tried: ") => "no",
        _ => "-",
    };
    let out = |status, detail: String| Outcome { status, ms: m.elapsed_ms, codes: codes.clone(), unmet, detail, warnings: warnings.clone(), fix: fix.into() };
    let describe = |d: &ploceus_lang::Diag| {
        let mut s = format!("{}", d.code);
        if let Some(p) = &d.path {
            let _ = write!(s, " {p}");
        }
        let _ = write!(s, ": {}", d.message);
        if let Some(f) = &d.fix {
            let _ = write!(s, "; fix: {f}");
        }
        s
    };
    if let Some(d) = errs.iter().find(|d| d.code == "E0597") {
        return out(Status::Timeout, describe(d));
    }
    if let Some(d) = errs.iter().find(|d| d.code == "E0598") {
        return out(Status::Invalid, describe(d));
    }
    if let Some(d) = errs.iter().find(|d| ploceus_eval::codes::meaning(d.code).is_none()) {
        return out(Status::Unexplained, format!("unregistered code: {}", describe(d)));
    }
    if let Some(d) = errs.iter().find(|d| d.fix.as_deref().is_none_or(|f| f.trim().is_empty())) {
        return out(Status::Unexplained, format!("no fix line: {}", describe(d)));
    }
    if let Some(d) = errs.first() {
        return out(Status::Refused, describe(d));
    }
    let made: Vec<&ploceus_eval::PartModel> = m.parts.iter().filter(|p| !p.reference && p.body.is_some()).collect();
    if made.is_empty() {
        return out(Status::Empty, "no error, and no made part has a body".into());
    }
    if meshes {
        for p in made {
            let b = p.body.as_ref().unwrap();
            let mesh = ploceus_kernel::tessellate_clean(b, &ploceus_kernel::MeshParams::default());
            if let Err(e) = crate::gate::mesh_ok(&p.name, b, &mesh, false) {
                return out(Status::Invalid, e);
            }
        }
    }
    out(Status::Valid, String::new())
}

/// The first field of the `--parts` line.
pub const PARTS_TAG: &str = "PLOCEUS-CLASSIFY-PARTS";

/// Each made part's exact volume, area and face, edge and vertex counts, as one line
/// (`--parts`): what the sequence fuzz compares between equivalent builds.
pub fn parts_line(m: &Model) -> String {
    let mut s = String::from(PARTS_TAG);
    for p in m.parts.iter().filter(|p| !p.reference) {
        let Some(b) = &p.body else { continue };
        let mp = ploceus_kernel::mass_props(b);
        let (v, e, f, _, _) = b.counts();
        let _ = write!(s, "\t{} {:.9} {:.9} {f} {e} {v}", p.name, mp.volume, mp.area);
    }
    s
}

/// One part's numbers from a `--parts` line: (name, volume, area, faces, edges, vertices).
pub type PartNumbers = (String, f64, f64, usize, usize, usize);

/// Reads [`parts_line`] back (the last such line).
pub fn parse_parts(out: &str) -> Option<Vec<PartNumbers>> {
    let l = out.lines().rev().find(|l| l.starts_with(PARTS_TAG))?;
    l.split('\t')
        .skip(1)
        .map(|f| {
            let w: Vec<&str> = f.split(' ').collect();
            Some((w.first()?.to_string(), w.get(1)?.parse().ok()?, w.get(2)?.parse().ok()?, w.get(3)?.parse().ok()?, w.get(4)?.parse().ok()?, w.get(5)?.parse().ok()?))
        })
        .collect()
}

/// `ploceus classify <file> [--set name=value]… [--no-mesh] [--digest] [--verify-fixes] [--parts]
/// [--after <file>]`: build and print one line (what the runners read), after the digest with
/// `--digest`. Exit 0 whatever the outcome; a crash is a crash. With `--verify-fixes`, a refused
/// build's fix lines are tried (`ploceus_eval::fixes::verify`) and the line says whether the first
/// one builds. `--parts` adds a line with each part's volume, area and counts; `--after <file>`
/// builds that design first in the same process, so this build runs with the rebuild cache warm
/// from it (the sequence fuzz compares it with a cold build).
pub fn run(args: &[String]) -> std::process::ExitCode {
    stop_after_cap();
    let Some(path) = args.first() else {
        eprintln!("usage: ploceus classify <file.weave> [--set name=value]... [--no-mesh]");
        return std::process::ExitCode::from(2);
    };
    let src = match std::fs::read_to_string(path) {
        Ok(s) => s,
        Err(e) => {
            println!("{}", Outcome::new(Status::Crashed, format!("cannot read {path}: {e}")).line());
            return std::process::ExitCode::SUCCESS;
        }
    };
    let mut rest: Vec<String> = args[1..].to_vec();
    if let Some(i) = rest.iter().position(|a| a == "--after") {
        rest.remove(i);
        if i < rest.len() {
            let before = rest.remove(i);
            if let Ok(s) = std::fs::read_to_string(&before) {
                let _ = ploceus_eval::evaluate_in(&s, std::path::Path::new(&before).parent());
            }
        }
    }
    let parts = rest.iter().any(|a| a == "--parts");
    // (`--build-only`: no simulations, as `ploceus build`. Whether shapes are valid does not hang on them.)
    let run = if rest.iter().any(|a| a == "--build-only") { ploceus_eval::asked::Run::known() } else { ploceus_eval::asked::Run::all() };
    rest.retain(|a| a != "--parts" && a != "--build-only");
    let args = &std::iter::once(path.clone()).chain(rest).collect::<Vec<_>>()[..];
    let mut over = vec!["classify".to_string(), path.clone()];
    over.extend(args[1..].iter().cloned());
    let src = match crate::explore::overrides(&src, &over) {
        Ok(s) => s,
        Err(e) => {
            println!("{}", Outcome::new(Status::Crashed, format!("cannot set the parameters: {e}")).line());
            return std::process::ExitCode::SUCCESS;
        }
    };
    let c0 = process_cpu_ms();
    let mut model = ploceus_eval::asked::with(run, || ploceus_eval::evaluate_in(&src, std::path::Path::new(path).parent()));
    let c1 = process_cpu_ms();
    let meshes = !args.iter().any(|a| a == "--no-mesh");
    let mut o = classify(&model, meshes);
    if o.status == Status::Refused && args.iter().any(|a| a == "--verify-fixes") {
        let budget = ploceus_eval::fixes::default_budget();
        ploceus_eval::fixes::verify(&mut model, &src, std::path::Path::new(path).parent(), budget);
        o = classify(&model, meshes);
    }
    // `--digest`: the digest first (what `ploceus reduce` matches a pattern against).
    if args.iter().any(|a| a == "--digest") {
        println!("{}", ploceus_eval::digest(&model, &src, path));
        // Each kernel refusal's signature (what `ploceus reduce` keeps the same).
        for d in &model.diags {
            if let Some(sig) = &d.signature {
                println!("{SIGNATURE_TAG}\t{}\t{}\t{sig}", d.code, d.path.as_deref().unwrap_or("-"));
            }
        }
    }
    // The build's CPU time, which other programs sharing the machine hardly change (the
    // budgets compare it); the wall clock where it cannot be read.
    if let (Some(a), Some(b)) = (c0, c1) {
        o.ms = b - a;
    }
    if parts {
        println!("{}", parts_line(&model));
    }
    println!("{}", o.line());
    std::process::ExitCode::SUCCESS
}

/// `PLOCEUS_CLASSIFY_CAP_S=<s>`: the process ends itself (exit 124, like `timeout`) after that
/// long. The runners kill a child at their cap themselves; this is for when the runner is
/// killed first (a shell call that timed out), so a hung build does not run on forever.
pub const CAP_ENV: &str = "PLOCEUS_CLASSIFY_CAP_S";

fn stop_after_cap() {
    let Some(s) = std::env::var(CAP_ENV).ok().and_then(|v| v.parse::<f64>().ok()).filter(|s| *s > 0.0 && s.is_finite()) else { return };
    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_secs_f64(s));
        eprintln!("ploceus classify: still building after {s} s ({CAP_ENV}): stopped");
        std::process::exit(124);
    });
}

/// CPU time (user + system) this process has used so far, in ms, on every thread.
#[cfg(unix)]
pub fn process_cpu_ms() -> Option<f64> {
    #[repr(C)]
    struct Timeval {
        sec: i64,
        usec: i64,
    }
    #[repr(C)]
    struct Rusage {
        utime: Timeval,
        stime: Timeval,
        rest: [i64; 32],
    }
    unsafe extern "C" {
        fn getrusage(who: i32, usage: *mut Rusage) -> i32;
    }
    let mut r = Rusage { utime: Timeval { sec: 0, usec: 0 }, stime: Timeval { sec: 0, usec: 0 }, rest: [0; 32] };
    // RUSAGE_SELF = 0. SAFETY: getrusage writes one `struct rusage` (smaller than `Rusage`)
    // into memory we own.
    let ok = unsafe { getrusage(0, &mut r) } == 0;
    let ms = |t: &Timeval| t.sec as f64 * 1e3 + t.usec as f64 * 1e-3;
    ok.then(|| ms(&r.utime) + ms(&r.stime))
}

#[cfg(windows)]
pub fn process_cpu_ms() -> Option<f64> {
    use windows_sys::Win32::{Foundation::FILETIME, System::Threading::{GetCurrentProcess, GetProcessTimes}};
    let mut t = [FILETIME { dwLowDateTime: 0, dwHighDateTime: 0 }; 4];
    let [born, ended, system, user] = &mut t;
    // SAFETY: writes four times into memory we own.
    let ok = unsafe { GetProcessTimes(GetCurrentProcess(), born, ended, system, user) } != 0;
    // In units of 100 ns.
    let ms = |t: &FILETIME| ((t.dwHighDateTime as u64) << 32 | t.dwLowDateTime as u64) as f64 * 1e-4;
    ok.then(|| ms(&t[2]) + ms(&t[3]))
}

#[cfg(not(any(unix, windows)))]
pub fn process_cpu_ms() -> Option<f64> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn of(src: &str) -> Outcome {
        classify(&ploceus_eval::evaluate(src), true)
    }

    #[test]
    fn a_plain_block_is_valid() {
        let o = of("design t\npart a material PLA {\n  b = box(10, 10, h: 5)\n}\n");
        assert_eq!(o.status, Status::Valid, "{o:?}");
        assert!(o.codes.is_empty());
    }

    #[test]
    fn a_fillet_too_large_is_a_precise_refusal() {
        let o = of("design t\npart a material PLA {\n  b = box(10, 10, h: 5)\n  c = fillet b.top.edges 30\n}\n");
        assert_eq!(o.status, Status::Refused, "{o:?}");
        assert_eq!(o.codes, vec!["E0520".to_string()]);
        assert!(o.detail.contains("fix:"), "{o:?}");
    }

    #[test]
    fn a_failed_check_is_still_valid_geometry_with_an_unmet_need() {
        let o = of("design t\npart a material PLA {\n  b = box(10, 10, h: 5)\n}\ncheck width(a) >= 20\n");
        assert_eq!(o.status, Status::Valid, "{o:?}");
        assert_eq!(o.unmet, 1);
    }

    #[test]
    fn the_line_reads_back() {
        let o = Outcome { status: Status::Refused, ms: 12.5, codes: vec!["E0520".into(), "E0904".into()], unmet: 2, detail: "E0520 a.c: too big\tthere; fix: smaller".into(), warnings: vec!["W0524".into()], fix: "builds".into() };
        let back = Outcome::parse(&format!("noise\n{}\n", o.line())).unwrap();
        assert_eq!((back.warnings.clone(), back.fix.as_str()), (vec!["W0524".to_string()], "builds"));
        // A line from before warnings and fixes were kept still reads.
        let old = Outcome::parse("PLOCEUS-CLASSIFY\tvalid\t3.0\t\t0\t").unwrap();
        assert!(old.warnings.is_empty() && old.fix == "-");
        assert_eq!(back.status, Status::Refused);
        assert_eq!(back.codes, o.codes);
        assert_eq!(back.unmet, 2);
        assert_eq!(back.detail, "E0520 a.c: too big there; fix: smaller");
        assert!(Outcome::parse("nothing here").is_none());
    }
}
