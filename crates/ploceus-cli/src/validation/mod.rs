//! Validation at scale: the corpus runner (`ploceus corpus`), the parameter sweep over every
//! corpus design (`ploceus sweep-all`), refusal-rate history (`corpus/history.tsv`) and the
//! physical test coupons (`ploceus physical`). Each build runs in its own `ploceus classify`
//! process (see [`outcome`]).

pub mod attempts;
pub mod cluster;
pub mod corpus;
pub mod dashboard;
pub mod history;
pub mod limits;
pub mod manifest;
pub mod outcome;
pub mod physical;
pub mod pool;
pub mod results;
pub mod signature;
pub mod seqfuzz;
pub mod sweep;

/// The value after `name` in `args`.
pub fn flag<'a>(args: &'a [String], name: &str) -> Option<&'a str> {
    args.iter().position(|a| a == name).and_then(|i| args.get(i + 1)).map(String::as_str)
}

/// The CI sample (`corpus/ci_sample.txt`): every name, or (`sweep`) those marked `sweep`.
pub fn sample_names(root: &std::path::Path, sweep: bool) -> Vec<String> {
    std::fs::read_to_string(root.join("corpus/ci_sample.txt"))
        .unwrap_or_default()
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .filter(|l| !sweep || l.split_whitespace().nth(1) == Some("sweep"))
        .filter_map(|l| l.split_whitespace().next().map(str::to_string))
        .collect()
}

/// `--baseline`: this run's counts against the latest line in `corpus/history.tsv` for the
/// same runner and scope. Prints the verdict; `false` when refused% or failed% rose more than
/// the margin, or there is no baseline to compare with.
pub fn against_baseline(root: &std::path::Path, runner: &str, scope: &str, now: &history::Tally) -> bool {
    let records = history::parse(&std::fs::read_to_string(root.join(history::FILE)).unwrap_or_default());
    match history::baseline(&records, runner, scope) {
        None => {
            println!("baseline: none recorded for {runner} ({scope}) in {}: run with --record first", history::FILE);
            false
        }
        Some(b) => match history::judge(&b.tally, &now) {
            Ok(line) => {
                println!("baseline ({} {}): within {} points: {line}", b.date, b.commit, history::MARGIN_PCT);
                true
            }
            Err(e) => {
                println!("baseline ({} {}): REFUSALS OR FAILURES ROSE: {e}", b.date, b.commit);
                false
            }
        },
    }
}

/// `--baseline` and `--record` for one run, in that order: the run is judged against the line
/// recorded before it (never against itself), and a run whose refused% or failed% rose more
/// than the margin is not recorded as the new baseline unless `--accept-rise` says the rise is
/// meant (so the baseline cannot creep up 2 points at a time). `false` when the baseline check
/// failed or the record was refused.
pub fn baseline_and_record(root: &std::path::Path, args: &[String], runner: &str, scope: &str, now: &history::Tally) -> bool {
    let has = |a: &str| args.iter().any(|x| x == a);
    let mut ok = true;
    if has("--baseline") {
        ok = against_baseline(root, runner, scope, now);
    }
    if has("--record") {
        let records = history::parse(&std::fs::read_to_string(root.join(history::FILE)).unwrap_or_default());
        let rose = history::baseline(&records, runner, scope).and_then(|b| history::judge(&b.tally, now).err());
        if let (Some(why), false) = (&rose, has("--accept-rise")) {
            println!("not recorded in {}: {why}; fix what refuses or fails more, or record it with --record --accept-rise if the rise is meant", history::FILE);
            return false;
        }
        let r = history::Record { date: history::today(), commit: history::commit(root), runner: runner.into(), scope: scope.into(), tally: *now };
        match history::append(&root.join(history::FILE), &r) {
            Ok(()) => println!("recorded in {}", history::FILE),
            Err(e) => {
                eprintln!("cannot record in {}: {e}", history::FILE);
                ok = false;
            }
        }
    }
    ok
}

/// `ploceus corpus | sweep-all | physical | classify | seqfuzz | limits …`, or `None` for another command.
pub fn dispatch(args: &[String]) -> Option<std::process::ExitCode> {
    let rest = args.get(1..).unwrap_or(&[]);
    Some(match args.first()?.as_str() {
        "corpus" => corpus::run(rest),
        "sweep-all" => sweep::run(rest),
        "physical" => physical::run(rest),
        "classify" => outcome::run(rest),
        "cluster" => cluster::run(rest),
        "dashboard" => dashboard::run(rest),
        "seqfuzz" => seqfuzz::run(rest),
        "limits" => limits::run(rest),
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::history::{self, Tally};
    use super::*;

    #[test]
    fn a_run_is_judged_before_it_is_recorded_and_a_rise_is_not_recorded_unasked() {
        let root = std::env::temp_dir().join(format!("ploceus-baseline-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let args = |a: &[&str]| a.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let lines = || history::parse(&std::fs::read_to_string(root.join(history::FILE)).unwrap_or_default()).len();
        let good = Tally { total: 100, valid: 98, refused: 2, failed: 0, timeout: 0 };
        let worse = Tally { total: 100, valid: 90, refused: 10, failed: 0, timeout: 0 };
        // No baseline yet: --baseline fails, --record starts one.
        assert!(!baseline_and_record(&root, &args(&["--baseline"]), "corpus", "sample", &good));
        assert!(baseline_and_record(&root, &args(&["--record"]), "corpus", "sample", &good));
        assert_eq!(lines(), 1);
        // A worse run with both flags fails against the line before it, not against itself, and
        // is not recorded as the new baseline.
        assert!(!baseline_and_record(&root, &args(&["--record", "--baseline"]), "corpus", "sample", &worse));
        assert_eq!(lines(), 1);
        // Unless the rise is meant.
        assert!(baseline_and_record(&root, &args(&["--record", "--accept-rise"]), "corpus", "sample", &worse));
        assert_eq!(lines(), 2);
        // Another scope has its own baseline.
        assert!(baseline_and_record(&root, &args(&["--record", "--baseline"]), "corpus", "sample", &worse));
        assert!(!baseline_and_record(&root, &args(&["--baseline"]), "sweep", "sample", &good));
        let _ = std::fs::remove_dir_all(&root);
    }
}
