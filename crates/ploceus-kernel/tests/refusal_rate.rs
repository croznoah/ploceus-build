//! Refusal rate beside failure rate for the kernel fuzz: a fixed sample of cases over every
//! family (seed and count below, the same every run), counted as the nightly fuzz counts them,
//! must not refuse (or fail) more than 2 points over the line recorded for it in
//! `corpus/history.tsv` (runner `fuzz`, scope `sample`). Robustness must never come from
//! refusing more. Re-record after a change meant to move the rates:
//! `PLOCEUS_RECORD=1 cargo test --release -p ploceus-kernel refusal_rate::`.
//!
//! Separately from that statistical allowance, the sample is deterministic: every operation
//! of it that succeeded when it was recorded is previously supported, and any of them that
//! now refuses fails `no_previously_supported_operation_refuses` outright. The operations
//! that refuse today are listed in `REFUSING` (empty: the whole sample builds).

#[path = "support/fuzzgen.rs"]
#[allow(dead_code)]
mod fuzzgen;
#[path = "../../ploceus-cli/src/validation/history.rs"]
mod history;

use fuzzgen::*;

const SEED: u64 = 0x5eed_0105;
const PER_FAMILY: u64 = 16;

/// The sample's operations that refuse ("family index Op"), each recorded as must-refuse or
/// known-unsupported. Every other operation of the sample must succeed.
const REFUSING: &[&str] = &[];

fn root() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

thread_local! {
    static QUIET: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Panics on this thread print nothing while it lives (a case that panics is counted, not
/// shown). Only this thread: the other tests in the binary still print theirs.
struct QuietPanics;

impl QuietPanics {
    fn on() -> QuietPanics {
        static HOOK: std::sync::Once = std::sync::Once::new();
        HOOK.call_once(|| {
            let shown = std::panic::take_hook();
            std::panic::set_hook(Box::new(move |info| {
                if !QUIET.with(|q| q.get()) {
                    shown(info);
                }
            }));
        });
        QUIET.with(|q| q.set(true));
        QuietPanics
    }
}

impl Drop for QuietPanics {
    fn drop(&mut self) {
        QUIET.with(|q| q.set(false));
    }
}

/// Every case of the sample, run once for both tests: (family, index, its report; `Ok(None)`
/// when an operand does not build, `Err` when it panicked).
fn reports() -> &'static [(Family, u64, Result<Option<CaseReport>, ()>)] {
    static R: std::sync::OnceLock<Vec<(Family, u64, Result<Option<CaseReport>, ()>)>> = std::sync::OnceLock::new();
    R.get_or_init(|| {
        let _quiet = QuietPanics::on();
        let mut out = Vec::new();
        for f in Family::ALL {
            for index in 0..PER_FAMILY {
                let r = std::panic::catch_unwind(|| make_case(f, SEED, index).map(|c| check_ops(&c))).map_err(|_| ());
                out.push((f, index, r));
            }
        }
        out
    })
}

/// The sample's counts: (ok, refused, failed or crashed), with the failures' names.
fn sample() -> (history::Tally, Vec<String>) {
    let mut t = history::Tally::default();
    let mut failures = Vec::new();
    for (f, index, r) in reports() {
        match r.as_ref().map(|r| r.as_ref().map(CaseReport::outcome)) {
            // An operand that does not build: skipped, as the nightly run skips it.
            Ok(None) => continue,
            Ok(Some(Outcome::Ok)) => t.valid += 1,
            Ok(Some(Outcome::Refused(_))) => t.refused += 1,
            Ok(Some(Outcome::Failed(e))) => {
                t.failed += 1;
                failures.push(format!("{} {SEED:#x} {index}: {e}", f.name()));
            }
            Err(()) => {
                t.failed += 1;
                failures.push(format!("{} {SEED:#x} {index}: panicked", f.name()));
            }
        }
        t.total += 1;
    }
    (t, failures)
}

#[test]
fn fuzz_refusals_do_not_rise_over_the_recorded_baseline() {
    let (now, failures) = sample();
    println!("fuzz sample: {}", now.summary());
    for f in &failures {
        println!("  {f}");
    }
    let file = root().join(history::FILE);
    if std::env::var_os("PLOCEUS_RECORD").is_some() {
        let r = history::Record { date: history::today(), commit: history::commit(&root()), runner: "fuzz".into(), scope: "sample".into(), tally: now };
        history::append(&file, &r).expect("records the sample");
        return;
    }
    let records = history::parse(&std::fs::read_to_string(&file).unwrap_or_default());
    let base = history::baseline(&records, "fuzz", "sample").expect("a `fuzz sample` line in corpus/history.tsv (PLOCEUS_RECORD=1 records one)");
    match history::judge(&base.tally, &now) {
        Ok(line) => println!("{line}"),
        Err(e) => panic!("{e}\n(baseline recorded {} at {})", base.date, base.commit),
    }
}

/// Every operation of the sample that is not in `REFUSING` was supported when it was recorded:
/// one that refuses now fails this test, whatever the refusal rate does (a 2-point rise is
/// allowed only to the statistical baseline above, never to a case that used to build).
#[test]
fn no_previously_supported_operation_refuses() {
    let mut now_refusing = Vec::new();
    let mut refusing_now = Vec::new();
    for (f, index, r) in reports() {
        let Ok(Some(r)) = r else { continue };
        for (op, o) in &r.ops {
            if let OpOutcome::Refused(m) = o {
                let id = format!("{} {index} {op:?}", f.name());
                if !REFUSING.contains(&id.as_str()) {
                    now_refusing.push(format!("{id}: {m}"));
                }
                refusing_now.push(id);
            }
        }
    }
    // A listed operation that builds now is a stale record: take it off the list.
    let stale: Vec<&&str> = REFUSING.iter().filter(|id| !refusing_now.iter().any(|n| n == *id)).collect();
    assert!(stale.is_empty(), "REFUSING lists operations that no longer refuse (take them off): {stale:?}");
    assert!(now_refusing.is_empty(), "previously supported operations now refuse (seed {SEED:#x}):\n{}", now_refusing.join("\n"));
}
