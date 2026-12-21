//! The standing kernel fuzz: random booleans across every fuzz family, reporting crashes
//! (panics), hangs (a case past its time cap) and invalid solids, with refusals counted.
//!
//!     cargo run --release -p panda-kernel --example fuzz_nightly -- [--ops 100000]
//!         [--seed 0x1234] [--families pairs,round,loft,near,splines,loftloft]
//!         [--threads N] [--timeout 30] [--out records.tsv] [--history corpus/history.tsv]
//!     cargo run --release -p panda-kernel --example fuzz_nightly -- --seed 0x1234 --case loft:17
//!
//! Each case runs union, intersect and subtract on one pair of shapes (3 operations); the
//! operations are shared evenly over the families. A case is made from (family, seed,
//! index) alone: `--seed <seed> --case <family>:<index>` replays one (for near, splines and
//! loftloft also `PANDA_FUZZ_SEED=<seed> PANDA_FUZZ_CASE=<index>` through their test in
//! `fuzz_families.rs`), and the shapes printed for a failure paste straight into
//! `tests/fuzz_regressions.rs`, where every case that once failed is kept. `--history` appends
//! the run's counts (refused% beside failed%) to the refusal history the corpus runner and
//! the parameter sweep also write (`corpus/history.tsv`, runner `fuzz`, scope `nightly:` and the
//! families), first comparing it with the last line for the same families: exit status 1 when
//! refused% or failed% rose more than 2 points over it.
//!
//! Every operation's outcome is kept, not only the case's: `--out` adds a failure record
//! (`panda_cli` `validation::signature`: seed, family, index, operation, stage, surface kinds,
//! message, the command that replays it) for every refused and failed operation, every crash
//! and every hang to the file, merged with what it already holds: refusals deduplicated by
//! signature (with a count), failures kept case by case. So long runs build a corpus of
//! refusals; `panda cluster <file>` groups it into families. The run seed
//! defaults to the date (a new set of cases each night). Exit status 1 when anything
//! failed, crashed or hung.

#[path = "../tests/support/fuzzgen.rs"]
mod fuzzgen;
#[path = "../../panda-cli/src/validation/history.rs"]
mod history;
#[path = "../../panda-cli/src/validation/signature.rs"]
mod signature;

use fuzzgen::*;
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::time::{Duration, Instant};

#[derive(Default, Clone)]
struct Tally {
    ok: usize,
    refused: usize,
    skipped: usize,
    failed: usize,
    crashed: usize,
    hung: usize,
}

enum Report {
    Started { worker: usize, family: Family, index: u64 },
    Done { worker: usize, family: Family, index: u64, result: Result<Option<Ran>, String> },
}

/// One case that ran: each operation's outcome, the shapes, and the kinds of surface of each
/// operand (`cyl+plane|spline`).
struct Ran {
    report: CaseReport,
    what: String,
    surfaces: String,
}

fn ran(c: &Case) -> Ran {
    Ran { report: check_ops(c), what: c.what.clone(), surfaces: format!("{}|{}", surface_kinds(&c.a), surface_kinds(&c.b)) }
}

/// A failure record for one case of this run.
fn record(family: Family, seed: u64, index: u64, status: &str, op: &str, surfaces: &str, message: &str) -> signature::Record {
    signature::Record {
        source: "fuzz".into(),
        id: format!("{} {seed:#x} {index}", family.name()),
        status: status.into(),
        op: op.into(),
        stage: signature::stage(message).into(),
        surfaces: surfaces.into(),
        class: family.name().into(),
        count: 1,
        message: message.into(),
        repro: format!("fuzz_nightly --seed {seed:#x} --case {}:{index}", family.name()),
    }
}

fn arg<T: std::str::FromStr>(args: &[String], name: &str) -> Option<T> {
    args.iter().position(|a| a == name).and_then(|i| args.get(i + 1)).and_then(|s| s.parse().ok())
}

fn parse_seed(s: &str) -> Option<u64> {
    match s.strip_prefix("0x") {
        Some(h) => u64::from_str_radix(h, 16).ok(),
        None => s.parse().ok(),
    }
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let ops: u64 = arg(&args, "--ops").unwrap_or(100_000);
    let days = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() / 86_400);
    let seed = args.iter().position(|a| a == "--seed").and_then(|i| args.get(i + 1)).and_then(|s| parse_seed(s)).unwrap_or(0x9e37_0000 + days);
    let families: Vec<Family> = match args.iter().position(|a| a == "--families").and_then(|i| args.get(i + 1)) {
        Some(list) => list.split(',').map(|f| Family::parse(f.trim()).unwrap_or_else(|| panic!("unknown family {f}"))).collect(),
        None => Family::ALL.to_vec(),
    };
    let threads: usize = arg(&args, "--threads").unwrap_or_else(|| std::thread::available_parallelism().map_or(4, |n| n.get()));
    let timeout = Duration::from_secs_f64(arg(&args, "--timeout").unwrap_or(30.0));
    let out: Option<String> = args.iter().position(|a| a == "--out").and_then(|i| args.get(i + 1)).cloned();
    let per_family = (ops / 3 / families.len() as u64).max(1);

    // One case, replayed: its shapes and what each operation gave.
    if let Some(spec) = args.iter().position(|a| a == "--case").and_then(|i| args.get(i + 1)) {
        let (f, i) = spec.split_once(':').expect("--case <family>:<index>");
        let family = Family::parse(f).unwrap_or_else(|| panic!("unknown family {f}"));
        let index: u64 = i.parse().expect("case index");
        let Some(c) = make_case(family, seed, index) else {
            println!("{f} {seed:#x} {index}: an operand does not build (skipped)");
            return;
        };
        println!("{f} {seed:#x} {index}: {}", c.what);
        let report = check_ops(&c);
        for (op, o) in &report.ops {
            println!("  {op:?}: {o:?}");
        }
        for i in &report.identities {
            println!("  identity: {i}");
        }
        let outcome = report.outcome();
        println!("{outcome:?}");
        std::process::exit(if matches!(outcome, Outcome::Failed(_)) { 1 } else { 0 });
    }

    // Panics are reported per case, not printed as they happen.
    let panic_msg: Arc<Mutex<std::collections::HashMap<std::thread::ThreadId, String>>> = Arc::default();
    {
        let pm = panic_msg.clone();
        std::panic::set_hook(Box::new(move |info| {
            let loc = info.location().map(|l| format!(" at {}:{}", l.file(), l.line())).unwrap_or_default();
            let msg = info.payload().downcast_ref::<&str>().map(|s| s.to_string()).or_else(|| info.payload().downcast_ref::<String>().cloned()).unwrap_or_default();
            pm.lock().unwrap().insert(std::thread::current().id(), format!("{msg}{loc}"));
        }));
    }

    eprintln!("fuzz_nightly: {} cases ({} operations) per family over {}, seed {seed:#x}, {threads} threads, {:?} cap per case", per_family, per_family * 3, families.iter().map(|f| f.name()).collect::<Vec<_>>().join(","), timeout);

    let jobs: Arc<Vec<(Family, u64)>> = Arc::new((0..per_family).flat_map(|i| families.iter().map(move |&f| (f, i))).collect());
    let next = Arc::new(AtomicUsize::new(0));
    let (tx, rx) = mpsc::channel::<Report>();
    let spawn = |worker: usize| {
        let (jobs, next, tx, pm) = (jobs.clone(), next.clone(), tx.clone(), panic_msg.clone());
        std::thread::Builder::new()
            .stack_size(64 << 20)
            .spawn(move || {
                loop {
                    let k = next.fetch_add(1, Ordering::Relaxed);
                    let Some(&(family, index)) = jobs.get(k) else { break };
                    if tx.send(Report::Started { worker, family, index }).is_err() {
                        break;
                    }
                    let r = std::panic::catch_unwind(|| make_case(family, seed, index).map(|c| ran(&c)));
                    let result = r.map_err(|_| pm.lock().unwrap().remove(&std::thread::current().id()).unwrap_or_default());
                    if tx.send(Report::Done { worker, family, index, result }).is_err() {
                        break;
                    }
                }
            })
            .expect("spawn worker");
    };
    for w in 0..threads {
        spawn(w);
    }
    let mut next_worker = threads;
    let t0 = Instant::now();
    let mut tally: BTreeMap<&'static str, Tally> = BTreeMap::new();
    let mut refusals: BTreeMap<String, usize> = BTreeMap::new();
    let mut failures: Vec<String> = Vec::new();
    let mut records: Vec<signature::Record> = Vec::new();
    // Operations (three a case): refused and failed, beside the cases' counts.
    let (mut ops_ran, mut ops_refused, mut ops_failed) = (0usize, 0usize, 0usize);
    let mut running: BTreeMap<usize, (Family, u64, Instant)> = BTreeMap::new();
    let mut hung_workers = 0usize;
    let mut done = 0usize;
    let total = jobs.len();
    let mut last_note = Instant::now();
    let mut noted = 0usize;
    while done < total {
        match rx.recv_timeout(Duration::from_millis(200)) {
            Ok(Report::Started { worker, family, index }) => {
                running.insert(worker, (family, index, Instant::now()));
            }
            Ok(Report::Done { worker, family, index, result }) => {
                if running.remove(&worker).is_none() {
                    // A worker given up as hung finished after all: already counted.
                    continue;
                }
                done += 1;
                let t = tally.entry(family.name()).or_default();
                let id = format!("{} {seed:#x} {index}", family.name());
                match result {
                    Err(msg) => {
                        t.crashed += 1;
                        failures.push(format!("CRASH {id}: panicked: {msg}"));
                        records.push(record(family, seed, index, "crashed", "-", "-", &format!("panicked: {msg}")));
                    }
                    Ok(None) => t.skipped += 1,
                    Ok(Some(r)) => {
                        for (op, o) in &r.report.ops {
                            ops_ran += 1;
                            match o {
                                OpOutcome::Ok(_) => {}
                                OpOutcome::Refused(m) => {
                                    ops_refused += 1;
                                    *refusals.entry(format!("{}: {op:?}: {}", family.name(), signature::kind(m))).or_default() += 1;
                                    records.push(record(family, seed, index, "refused", &format!("{op:?}"), &r.surfaces, m));
                                }
                                OpOutcome::Failed(e) => {
                                    ops_failed += 1;
                                    records.push(record(family, seed, index, "failed", &format!("{op:?}"), &r.surfaces, e));
                                }
                            }
                        }
                        for i in &r.report.identities {
                            records.push(record(family, seed, index, "failed", "identity", &r.surfaces, i));
                        }
                        match r.report.outcome() {
                            Outcome::Ok => t.ok += 1,
                            Outcome::Refused(why) => {
                                t.refused += 1;
                                if std::env::var_os("PANDA_FUZZ_WHY").is_some() {
                                    eprintln!("  refused {id}: {why}\n    ({})", r.what);
                                }
                            }
                            Outcome::Failed(e) => {
                                t.failed += 1;
                                failures.push(format!("FAIL {id}: {e}\n    ({})", r.what));
                            }
                        }
                    }
                }
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
        }
        // Hangs: a case past its cap. Its thread cannot be stopped; it is left behind and a
        // new worker takes its place.
        let late: Vec<usize> = running.iter().filter(|(_, (_, _, at))| at.elapsed() > timeout).map(|(&w, _)| w).collect();
        for w in late {
            let (family, index, at) = running.remove(&w).unwrap();
            done += 1;
            tally.entry(family.name()).or_default().hung += 1;
            failures.push(format!("HANG {} {seed:#x} {index}: still running after {:.0?}", family.name(), at.elapsed()));
            records.push(record(family, seed, index, "hung", "-", "-", &format!("still running after {:.0?}", at.elapsed())));
            hung_workers += 1;
            if hung_workers <= 4 * threads {
                spawn(next_worker);
                next_worker += 1;
            }
        }
        // Each failure on stderr as it comes, so a run stopped early still says what it found.
        while noted < failures.len() {
            eprintln!("  {}", failures[noted].lines().next().unwrap_or(""));
            noted += 1;
        }
        if last_note.elapsed() > Duration::from_secs(60) {
            last_note = Instant::now();
            eprintln!("  {done}/{total} cases, {} failures so far, {:.0?}", failures.len(), t0.elapsed());
        }
        if hung_workers > 4 * threads && running.is_empty() {
            eprintln!("too many hangs: stopping");
            break;
        }
    }

    let elapsed = t0.elapsed();
    println!("fuzz_nightly seed {seed:#x}: {done} cases, {} operations in {elapsed:.1?}", done * 3);
    // Refusals are tracked alongside failures: each as a share of the cases that ran.
    println!("{:10} {:>8} {:>8} {:>8} {:>8} {:>8} {:>8} {:>9} {:>9}", "family", "ok", "refused", "skipped", "failed", "crashed", "hung", "refused%", "failed%");
    let pct = |k: usize, n: usize| if n == 0 { 0.0 } else { 100.0 * k as f64 / n as f64 };
    for (f, t) in &tally {
        let ran = t.ok + t.refused + t.failed + t.crashed + t.hung;
        println!("{f:10} {:>8} {:>8} {:>8} {:>8} {:>8} {:>8} {:>8.2}% {:>8.3}%", t.ok, t.refused, t.skipped, t.failed, t.crashed, t.hung, pct(t.refused, ran), pct(t.failed + t.crashed + t.hung, ran));
    }
    let opct = |k: usize| if ops_ran == 0 { 0.0 } else { 100.0 * k as f64 / ops_ran as f64 };
    println!("operations: {ops_ran} ran, {ops_refused} refused ({:.2}%), {ops_failed} failed ({:.3}%), each counted on its own", opct(ops_refused), opct(ops_failed));
    if !refusals.is_empty() {
        println!("refused operations by reason:");
        let mut r: Vec<_> = refusals.into_iter().collect();
        r.sort_by(|a, b| b.1.cmp(&a.1));
        for (k, c) in r.iter().take(20) {
            println!("  {c:6}  {k}");
        }
    }
    for f in &failures {
        println!("{f}");
    }
    let mut refusals_rose = false;
    if let Some(path) = args.iter().position(|a| a == "--history").and_then(|i| args.get(i + 1)) {
        let mut all = history::Tally::default();
        for t in tally.values() {
            all.total += t.ok + t.refused + t.failed + t.crashed + t.hung;
            all.valid += t.ok;
            all.refused += t.refused;
            all.failed += t.failed + t.crashed;
            all.timeout += t.hung;
        }
        let root = std::path::Path::new(path).parent().and_then(|p| p.parent()).filter(|p| !p.as_os_str().is_empty()).unwrap_or(std::path::Path::new("."));
        // One scope per family set, whatever the night's seed: each night's run is compared
        // with the last one over the same families (thousands of cases, so the rates are
        // stable from seed to seed).
        let scope = format!("nightly:{}", families.iter().map(|f| f.name()).collect::<Vec<_>>().join("+"));
        let records = history::parse(&std::fs::read_to_string(path).unwrap_or_default());
        match history::baseline(&records, "fuzz", &scope) {
            Some(b) => match history::judge(&b.tally, &all) {
                Ok(line) => println!("baseline ({} {}): within {} points: {line}", b.date, b.commit, history::MARGIN_PCT),
                Err(e) => {
                    println!("baseline ({} {}): REFUSALS OR FAILURES ROSE: {e}", b.date, b.commit);
                    refusals_rose = true;
                }
            },
            None => println!("baseline: none recorded yet for fuzz ({scope}); this run becomes it"),
        }
        let r = history::Record { date: history::today(), commit: history::commit(root), runner: "fuzz".into(), scope, tally: all };
        match history::append(std::path::Path::new(path), &r) {
            Ok(()) => println!("recorded in {path}: {}", all.summary()),
            Err(e) => eprintln!("could not record in {path}: {e}"),
        }
    }
    if let Some(path) = out {
        let n = records.len();
        match signature::merge_into(std::path::Path::new(&path), records) {
            Ok((all, fresh)) => println!("records: {n} from this run, {fresh} new signatures or failures; {path} now holds {all} (panda cluster {path})"),
            Err(e) => eprintln!("could not write {path}: {e}"),
        }
    }
    // Hung threads may still be running: leave without waiting for them.
    std::process::exit(if failures.is_empty() && !refusals_rose { 0 } else { 1 });
}
