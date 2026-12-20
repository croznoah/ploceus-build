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
