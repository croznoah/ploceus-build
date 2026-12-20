//! Refusal rate beside failure rate for the kernel fuzz: a fixed sample of cases over every
//! family (seed and count below, the same every run), counted as the nightly fuzz counts them,
//! must not refuse (or fail) more than 2 points over the line recorded for it in
//! `corpus/history.tsv` (runner `fuzz`, scope `sample`). Robustness must never come from
//! refusing more. Re-record after a change meant to move the rates:
//! `PANDA_RECORD=1 cargo test --release -p panda-kernel --test refusal_rate`.

#[path = "support/fuzzgen.rs"]
#[allow(dead_code)]
mod fuzzgen;
#[path = "../../panda-cli/src/validation/history.rs"]
mod history;

use fuzzgen::*;

const SEED: u64 = 0x5eed_0105;
const PER_FAMILY: u64 = 16;

fn root() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// The sample's counts: (ok, refused, failed or crashed), with the failures' names.
fn sample() -> (history::Tally, Vec<String>) {
    let mut t = history::Tally::default();
    let mut failures = Vec::new();
    let quiet = std::panic::take_hook();
    std::panic::set_hook(Box::new(|_| {}));
    for f in Family::ALL {
        for index in 0..PER_FAMILY {
            let r = std::panic::catch_unwind(|| make_case(f, SEED, index).map(|c| check_case(&c)));
            match r {
                // An operand that does not build: skipped, as the nightly run skips it.
                Ok(None) => continue,
                Ok(Some(Outcome::Ok)) => t.valid += 1,
                Ok(Some(Outcome::Refused(_))) => t.refused += 1,
                Ok(Some(Outcome::Failed(e))) => {
                    t.failed += 1;
                    failures.push(format!("{} {SEED:#x} {index}: {e}", f.name()));
                }
                Err(_) => {
                    t.failed += 1;
                    failures.push(format!("{} {SEED:#x} {index}: panicked", f.name()));
                }
            }
            t.total += 1;
        }
    }
    std::panic::set_hook(quiet);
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
    if std::env::var_os("PANDA_RECORD").is_some() {
        let r = history::Record { date: history::today(), commit: history::commit(&root()), runner: "fuzz".into(), scope: "sample".into(), tally: now };
        history::append(&file, &r).expect("records the sample");
        return;
    }
    let records = history::parse(&std::fs::read_to_string(&file).unwrap_or_default());
    let base = history::baseline(&records, "fuzz", "sample").expect("a `fuzz sample` line in corpus/history.tsv (PANDA_RECORD=1 records one)");
    match history::judge(&base.tally, &now) {
        Ok(line) => println!("{line}"),
        Err(e) => panic!("{e}\n(baseline recorded {} at {})", base.date, base.commit),
    }
}
