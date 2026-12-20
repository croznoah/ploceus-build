//! Validation at scale: the corpus runner (`panda corpus`), the parameter sweep over every
//! corpus design (`panda sweep-all`), refusal-rate history (`corpus/history.tsv`) and the
//! physical test coupons (`panda physical`). Each build runs in its own `panda classify`
//! process (see [`outcome`]).

pub mod corpus;
pub mod history;
pub mod manifest;
pub mod outcome;
pub mod physical;
pub mod pool;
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

/// `panda corpus | sweep-all | physical | classify …`, or `None` for another command.
pub fn dispatch(args: &[String]) -> Option<std::process::ExitCode> {
    let rest = args.get(1..).unwrap_or(&[]);
    Some(match args.first()?.as_str() {
        "corpus" => corpus::run(rest),
        "sweep-all" => sweep::run(rest),
        "physical" => physical::run(rest),
        "classify" => outcome::run(rest),
        _ => return None,
    })
}
