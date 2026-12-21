//! The standing kernel fuzz: random booleans, blends and shells across every fuzz family,
//! reporting crashes (panics), hangs (a case past its time cap) and invalid solids, with
//! refusals counted, and metamorphic relations checked on every case.
//!
//!     cargo run --release -p ploceus-kernel --example fuzz_nightly -- [--ops 100000]
//!         [--seed 0x1234] [--families pairs,round,loft,near,splines,loftloft,fillet,junction,seqblend,interrupted,shell]
//!         [--relations swap,rigid,scale,self,nurbs,threads,cache,order | all | none]
//!         [--threads N] [--timeout 30] [--out records.tsv] [--history corpus/history.tsv]
//!         [--investigate corpus/fuzz_investigations.tsv]
//!     cargo run --release -p ploceus-kernel --example fuzz_nightly -- --seed 0x1234 --case loft:17
//!     cargo run --release -p ploceus-kernel --example fuzz_nightly -- --occ DIR [--ops N] [--seed S] [--families ...]
//!
//! `--occ DIR` runs no checks: for every boolean case it writes both operands as STEP
//! (`DIR/<family>-<seed>-<index>-a.step`, `-b.step`) and Ploceus's union, intersection and
//! difference (volume and area, `empty`, `refused: ...` or `failed: ...`) to `DIR/cases.tsv`,
//! for `tools/occ_diff.py` to compare with OpenCascade (spline cases also their analytic twins,
//! `-ta.step`, `-tb.step`).
//!
//! A boolean case runs union, intersect and subtract on one pair of shapes (3 operations); a
//! blend or shell case (`tests/support/blendgen.rs`) one blend or shell, counted as 3
//! operations too, so the operations are shared evenly over the families. The relations
//! (`tests/support/metamorph.rs`, default all) run each case again in equivalent forms:
//! operands swapped, moved rigidly, scaled, combined with themselves, as NURBS, on one
//! thread, with caches cold, and a blend's edges in another order. A relation whose two forms
//! give different valid solids, or whose variant fails, is a failure; one form building and
//! the other refusing (`asymmetric`), a volume drift within the kernel's resolution, or other
//! topology counts are investigation cases: listed by signature, and appended with
//! `--investigate` to a TSV (date, tag, signature, case, detail; a signature seen for the
//! first time is printed as NEW). Feasibility (fillet and shell families) is tallied by size
//! over the material the body has for it. A case is made from (family, seed,
//! index) alone: `--seed <seed> --case <family>:<index>` replays one (for near, splines and
//! loftloft also `PLOCEUS_FUZZ_SEED=<seed> PLOCEUS_FUZZ_CASE=<index>` through their test in
//! `fuzz_families.rs`), and the shapes printed for a failure paste straight into
//! `tests/fuzz_regressions.rs`, where every case that once failed is kept. `--history` appends
//! the run's counts (refused% beside failed%) to the refusal history the corpus runner and
//! the parameter sweep also write (`corpus/history.tsv`, runner `fuzz`, scope `nightly:` and the
//! families), first comparing it with the last line for the same families: exit status 1 when
//! refused% or failed% rose more than 2 points over it.
//!
//! Every operation's outcome is kept, not only the case's: `--out` adds a failure record
//! (`ploceus_cli` `validation::signature`: seed, family, index, operation, stage, surface kinds,
//! message, the command that replays it) for every refused and failed operation, every failed
//! relation, every crash and every hang to the file, merged with what it already holds:
//! refusals deduplicated by signature (with a count), failures kept case by case. So long runs
//! build a corpus of refusals; `ploceus cluster <file>` groups it into families. The run seed
//! defaults to the date (a new set of cases each night). Exit status 1 when anything
//! failed, crashed or hung.

#[path = "../tests/support/blendgen.rs"]
mod blendgen;
#[path = "../tests/support/fuzzgen.rs"]
mod fuzzgen;
#[path = "../../ploceus-cli/src/validation/history.rs"]
mod history;
#[path = "../tests/support/metamorph.rs"]
mod metamorph;
#[path = "../../ploceus-cli/src/validation/signature.rs"]
mod signature;

use blendgen::*;
use fuzzgen::*;
use metamorph::{Finding, Relation};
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

/// A family of either kind.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Fam {
    Pair(Family),
    Blend(BlendFamily),
}

impl Fam {
    fn name(self) -> &'static str {
        match self {
            Fam::Pair(f) => f.name(),
            Fam::Blend(f) => f.name(),
        }
    }
    fn parse(s: &str) -> Option<Fam> {
        Family::parse(s).map(Fam::Pair).or_else(|| BlendFamily::parse(s).map(Fam::Blend))
    }
    fn all() -> Vec<Fam> {
        Family::ALL.into_iter().map(Fam::Pair).chain(BlendFamily::ALL.into_iter().map(Fam::Blend)).collect()
    }
}

/// What one case came to: its outcome, each operation's outcome (a boolean case's three; a
/// blend or shell case's one), the volume identities that failed, what it was, the kinds of
/// surface of its operands (`cyl+plane|spline`), its relation findings, and its tally class
/// (feasibility bucket, junction degree, ...; empty for boolean pairs).
struct Ran {
    outcome: Outcome,
    ops: Vec<(String, OpOutcome)>,
    identities: Vec<String>,
    what: String,
    surfaces: String,
    findings: Vec<Finding>,
    class: String,
}

/// A failure record for one case of this run.
fn record(family: Fam, seed: u64, index: u64, status: &str, op: &str, surfaces: &str, message: &str) -> signature::Record {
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

fn run_case(fam: Fam, seed: u64, index: u64, relations: &[Relation]) -> Option<Ran> {
    match fam {
        Fam::Pair(f) => {
            let c = make_case(f, seed, index)?;
            let report = check_ops(&c);
            let outcome = report.outcome();
            // A failed case is reported as such; its relations would only repeat it.
            let findings = if matches!(outcome, Outcome::Failed(_)) { Vec::new() } else { metamorph::check_relations(&c, relations) };
            let surfaces = format!("{}|{}", surface_kinds(&c.a), surface_kinds(&c.b));
            let ops = report.ops.into_iter().map(|(op, o)| (format!("{op:?}"), o)).collect();
            Some(Ran { outcome, ops, identities: report.identities, what: c.what, surfaces, findings, class: String::new() })
        }
        Fam::Blend(f) => {
            let c = make_blend_case(f, seed, index)?;
            let o = check_blend_case(&c, relations);
            let mut what = c.what.clone();
            // A failing blend of several edges: the fewest of them that still fail.
            if matches!(o.outcome, Outcome::Failed(_))
                && let Op::Blend { edges, .. } = &c.op
                && edges.len() > 1
                && let Some((few, why)) = shrink(&c)
            {
                what = format!("{what}; shrunk to {} of {} edges {:?}: {why}", few.len(), edges.len(), few.iter().map(|e| e.0).collect::<Vec<_>>());
            }
            let op = match &c.op {
                Op::Blend { .. } => "blend",
                Op::Shell { .. } => "shell",
            };
            let one = match &o.outcome {
                Outcome::Ok => OpOutcome::Ok(0.0),
                Outcome::Refused(m) => OpOutcome::Refused(m.clone()),
                Outcome::Failed(e) => OpOutcome::Failed(e.clone()),
            };
            let surfaces = surface_kinds(&c.base);
            Some(Ran { outcome: o.outcome, ops: vec![(op.to_string(), one)], identities: Vec::new(), what, surfaces, findings: o.findings, class: c.class })
        }
    }
}

enum Report {
    Started { worker: usize, family: Fam, index: u64 },
    Done { worker: usize, family: Fam, index: u64, result: Result<Option<Ran>, String> },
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
    let families: Vec<Fam> = match args.iter().position(|a| a == "--families").and_then(|i| args.get(i + 1)) {
        Some(list) => list.split(',').map(|f| Fam::parse(f.trim()).unwrap_or_else(|| panic!("unknown family {f}"))).collect(),
        None => Fam::all(),
    };
    let relations: Vec<Relation> = match args.iter().position(|a| a == "--relations").and_then(|i| args.get(i + 1)).map(String::as_str) {
        None | Some("all") => Relation::ALL.to_vec(),
        Some("none") => Vec::new(),
        Some(list) => list.split(',').map(|r| Relation::parse(r.trim()).unwrap_or_else(|| panic!("unknown relation {r}"))).collect(),
    };
    // The relations run each case several times over: its cap grows with them.
    let timeout = Duration::from_secs_f64(arg(&args, "--timeout").unwrap_or(if relations.is_empty() { 30.0 } else { 120.0 }));
    let investigate: Option<String> = args.iter().position(|a| a == "--investigate").and_then(|i| args.get(i + 1)).cloned();
    let threads: usize = arg(&args, "--threads").unwrap_or_else(|| std::thread::available_parallelism().map_or(4, |n| n.get()));

    let out: Option<String> = args.iter().position(|a| a == "--out").and_then(|i| args.get(i + 1)).cloned();
    let per_family = (ops / 3 / families.len() as u64).max(1);

    // One case, replayed: its shapes and what each operation gave.
    if let Some(spec) = args.iter().position(|a| a == "--case").and_then(|i| args.get(i + 1)) {
        let (f, i) = spec.split_once(':').expect("--case <family>:<index>");
        let family = Fam::parse(f).unwrap_or_else(|| panic!("unknown family {f}"));
        let index: u64 = i.parse().expect("case index");
        let Some(r) = run_case(family, seed, index, &relations) else {
            println!("{f} {seed:#x} {index}: an operand does not build (skipped)");
            return;
        };
        println!("{f} {seed:#x} {index}: {}", r.what);
        for (op, o) in &r.ops {
            println!("  {op}: {o:?}");
        }
        for i in &r.identities {
            println!("  identity: {i}");
        }
        println!("{:?}", r.outcome);
        for x in &r.findings {
            println!("  {} {} [{}] {}: {}", x.class.name(), x.tag(), x.signature, x.op, x.detail);
        }
        let failed = matches!(r.outcome, Outcome::Failed(_)) || r.findings.iter().any(|x| x.class.is_failure());
        std::process::exit(if failed { 1 } else { 0 });
    }

    if let Some(dir) = args.iter().position(|a| a == "--occ").and_then(|i| args.get(i + 1)) {
        occ_export(dir, seed, per_family, &families);
        return;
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

    eprintln!(
        "fuzz_nightly: {} cases ({} operations) per family over {}, seed {seed:#x}, {threads} threads, {:?} cap per case, relations {}",
        per_family,
        per_family * 3,
        families.iter().map(|f| f.name()).collect::<Vec<_>>().join(","),
        timeout,
        if relations.is_empty() { "none".to_string() } else { relations.iter().map(|r| r.name()).collect::<Vec<_>>().join(",") }
    );

    let jobs: Arc<Vec<(Fam, u64)>> = Arc::new((0..per_family).flat_map(|i| families.iter().map(move |&f| (f, i))).collect());
    let next = Arc::new(AtomicUsize::new(0));
    let (tx, rx) = mpsc::channel::<Report>();
    let spawn = |worker: usize| {
        let (jobs, next, tx, pm, relations) = (jobs.clone(), next.clone(), tx.clone(), panic_msg.clone(), relations.clone());
        std::thread::Builder::new()
            .stack_size(64 << 20)
            .spawn(move || {
                loop {
                    let k = next.fetch_add(1, Ordering::Relaxed);
                    let Some(&(family, index)) = jobs.get(k) else { break };
                    if tx.send(Report::Started { worker, family, index }).is_err() {
                        break;
                    }
                    let r = std::panic::catch_unwind(|| run_case(family, seed, index, &relations));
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
    let mut running: BTreeMap<usize, (Fam, u64, Instant)> = BTreeMap::new();
    let mut records: Vec<signature::Record> = Vec::new();
    // Operations (three a boolean case, one a blend or shell case): refused and failed,
    // beside the cases' counts.
    let (mut ops_ran, mut ops_refused, mut ops_failed) = (0usize, 0usize, 0usize);
    // Relation findings: (relation, class) -> count; signature -> (count, first case, detail).
    let mut by_class: BTreeMap<(String, &'static str), usize> = BTreeMap::new();
    let mut by_sig: BTreeMap<String, (usize, String, String, bool)> = BTreeMap::new();
    let mut found: Vec<(String, Finding, String)> = Vec::new();
    // Tally classes (feasibility buckets, junction degrees, ...): family + class -> counts.
    let mut classes: BTreeMap<String, Tally> = BTreeMap::new();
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
                    Ok(Some(ran)) => {
                        for (op, o) in &ran.ops {
                            ops_ran += 1;
                            match o {
                                OpOutcome::Ok(_) => {}
                                OpOutcome::Refused(m) => {
                                    ops_refused += 1;
                                    *refusals.entry(format!("{}: {op}: {}", family.name(), signature::kind(m))).or_default() += 1;
                                    records.push(record(family, seed, index, "refused", op, &ran.surfaces, m));
                                }
                                OpOutcome::Failed(e) => {
                                    ops_failed += 1;
                                    records.push(record(family, seed, index, "failed", op, &ran.surfaces, e));
                                }
                            }
                        }
                        for i in &ran.identities {
                            records.push(record(family, seed, index, "failed", "identity", &ran.surfaces, i));
                        }
                        let ct = (!ran.class.is_empty()).then(|| classes.entry(format!("{} {}", family.name(), ran.class)).or_default());
                        match &ran.outcome {
                            Outcome::Ok => {
                                t.ok += 1;
                                if let Some(ct) = ct {
                                    ct.ok += 1;
                                }
                            }
                            Outcome::Refused(why) => {
                                t.refused += 1;
                                if let Some(ct) = ct {
                                    ct.refused += 1;
                                }
                                if std::env::var_os("PLOCEUS_FUZZ_WHY").is_some() {
                                    eprintln!("  refused {id}: {why}\n    ({})", ran.what);
                                }
                            }
                            Outcome::Failed(e) => {
                                t.failed += 1;
                                if let Some(ct) = ct {
                                    ct.failed += 1;
                                }
                                failures.push(format!("FAIL {id}: {e}\n    ({})", ran.what));
                            }
                        }
                        for f in ran.findings {
                            *by_class.entry((f.relation.name().to_string(), f.class.name())).or_default() += 1;
                            let e = by_sig.entry(format!("{}: {}", family.name(), f.signature)).or_insert_with(|| (0, id.clone(), f.detail.clone(), f.class.is_failure()));
                            e.0 += 1;
                            if f.class.is_failure() {
                                records.push(record(family, seed, index, "failed", &format!("{} {}", f.relation.name(), f.op), &ran.surfaces, &format!("{} [{}]: {}", f.class.name(), f.signature, f.detail)));
                                failures.push(format!("RELATION {id}: {} {} [{}] {}: {}\n    ({})", f.class.name(), f.tag(), f.signature, f.op, f.detail, ran.what));
                            }
                            found.push((id.clone(), f, ran.what.clone()));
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
    if !classes.is_empty() {
        println!("by case class (feasibility = size over the material available):");
        for (c, t) in &classes {
            let ran = t.ok + t.refused + t.failed;
            println!("  {c:34} {:>6} ok {:>6} refused {:>4} failed  ({:.1}% refused)", t.ok, t.refused, t.failed, pct(t.refused, ran));
        }
    }
    if !relations.is_empty() {
        println!("relations: {} findings", found.len());
        for ((r, c), n) in &by_class {
            println!("  {r:8} {c:11} {n:6}");
        }
        let mut sigs: Vec<_> = by_sig.iter().collect();
        sigs.sort_by(|a, b| (b.1.3, b.1.0).cmp(&(a.1.3, a.1.0)));
        for (sig, (n, first, detail, fail)) in sigs.iter().take(40) {
            println!("  {}{n:5}  {sig}\n         e.g. {first}: {detail}", if *fail { "FAIL " } else { "" });
        }
    }
    if let Some(path) = &investigate {
        // Persist every finding, tagged by signature; say which signatures are new.
        let before = std::fs::read_to_string(path).unwrap_or_default();
        let known: std::collections::HashSet<&str> = before.lines().filter_map(|l| l.split('\t').nth(2)).collect();
        let mut text = String::new();
        if before.is_empty() {
            text.push_str("date\ttag\tsignature\tcase\tclass\tdetail\twhat\n");
        }
        let mut new = std::collections::BTreeSet::new();
        for (id, f, what) in &found {
            let sig = format!("{}: {}", id.split(' ').next().unwrap_or(""), f.signature);
            if !known.contains(sig.as_str()) {
                new.insert(sig.clone());
            }
            text.push_str(&format!("{}\t{}\t{sig}\t{id}\t{}\t{}: {}\t{what}\n", history::today(), f.tag(), f.class.name(), f.op, f.detail));
        }
        for s in &new {
            println!("NEW investigation signature: {s}");
        }
        if let Some(dir) = std::path::Path::new(path).parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        use std::io::Write as _;
        match std::fs::OpenOptions::new().create(true).append(true).open(path).and_then(|mut f| f.write_all(text.as_bytes())) {
            Ok(()) => println!("investigations: {} findings appended to {path} ({} new signatures)", found.len(), new.len()),
            Err(e) => eprintln!("could not write {path}: {e}"),
        }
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
    // Sub-faces whose class disagreed with their patch's (`Fuse::settle`): not a failure
    // by itself (the result is still checked), but each is a kernel bug upstream of
    // classification (a face split that lost a section). Counted for every boolean with
    // PLOCEUS_CLASSIFY_CHECK=1, else only for those with a sliver; `fuzz_debug` with it set
    // prints them per case.
    println!("classification disagreements: {}", ploceus_kernel::boolean::classify_disagreements());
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
            Ok((all, fresh)) => println!("records: {n} from this run, {fresh} new signatures or failures; {path} now holds {all} (ploceus cluster {path})"),
            Err(e) => eprintln!("could not write {path}: {e}"),
        }
    }
    // Hung threads may still be running: leave without waiting for them.
    std::process::exit(if failures.is_empty() && !refusals_rose { 0 } else { 1 });
}

/// `--occ DIR`: the operands as STEP and Ploceus's results, for the OpenCascade differential
/// test (`tools/occ_diff.py`).
fn occ_export(dir: &str, seed: u64, per_family: u64, families: &[Fam]) {
    use metamorph::Res;
    std::fs::create_dir_all(dir).unwrap_or_else(|e| panic!("cannot make {dir}: {e}"));
    let pairs: Vec<Family> = families.iter().filter_map(|f| if let Fam::Pair(p) = f { Some(*p) } else { None }).collect();
    let jobs: Vec<(Family, u64)> = (0..per_family).flat_map(|i| pairs.iter().map(move |&f| (f, i))).collect();
    let rows = ploceus_kernel::par::map(&jobs, |&(family, index)| {
        let c = std::panic::catch_unwind(|| make_case(family, seed, index)).ok().flatten()?;
        let name = format!("{}-{seed:x}-{index}", family.name());
        // The spline family's analytic twins too: what OCCT makes of them tells a spline-path
        // disagreement on either side from a real one.
        let twins: Vec<(&ploceus_kernel::Body, &str)> = c.twin.as_ref().map(|(ta, tb)| vec![(ta, "ta"), (tb, "tb")]).unwrap_or_default();
        for (body, side) in [(&c.a, "a"), (&c.b, "b")].into_iter().chain(twins) {
            let text = ploceus_kernel::step::step_string(&name, &[ploceus_kernel::step::StepPart { name: side, body, colour: None }]);
            std::fs::write(format!("{dir}/{name}-{side}.step"), text).ok()?;
        }
        let cell = |r: Res| match r {
            Res::Solid { vol, area, .. } => format!("{vol:.9} {area:.9}"),
            Res::Empty => "empty".into(),
            Res::Refused(m) => format!("refused: {}", m.replace(['\t', '\n'], " ")),
            Res::Failed(m) => format!("failed: {}", m.replace(['\t', '\n'], " ")),
        };
        let ops = [ploceus_kernel::BoolOp::Union, ploceus_kernel::BoolOp::Intersect, ploceus_kernel::BoolOp::Subtract];
        let cells: Vec<String> = ops.iter().map(|&op| cell(std::panic::catch_unwind(|| metamorph::bool_res(&c.a, &c.b, op)).unwrap_or(Res::Failed("panicked".into())))).collect();
        let (va, vb) = (ploceus_kernel::mass_props(&c.a).volume, ploceus_kernel::mass_props(&c.b).volume);
        Some(format!("{} {seed:#x} {index}\t{name}\t{va:.9}\t{vb:.9}\t{}\t{}", family.name(), cells.join("\t"), c.what.replace(['\t', '\n'], " ")))
    });
    let mut text = String::from("case\tfiles\tvol_a\tvol_b\tunion\tintersect\tsubtract\twhat\n");
    let mut n = 0;
    for r in rows.into_iter().flatten() {
        text.push_str(&r);
        text.push('\n');
        n += 1;
    }
    std::fs::write(format!("{dir}/cases.tsv"), text).unwrap_or_else(|e| panic!("cannot write {dir}/cases.tsv: {e}"));
    println!("wrote {n} cases to {dir}/cases.tsv: compare with `tools/occ_diff.py {dir}`");
}
