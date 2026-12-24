//! `ploceus dashboard`: what the latest runs say, in one report.
//!
//!     ploceus dashboard [--root dir] [--corpus results.tsv] [--sweep results.tsv]
//!                     [--eval agent-eval/runs/<label>/results.json ...] [--attempts dir]
//!
//! - first-attempt build success: of the eval's tasks that built at all, how many built with
//!   no error the first time (`build_errors[0] == 0` in `results.json`), beside the final pass;
//! - successes by feature family: per kind of feature line (fillet, shell, loft, a cut box,
//!   ...), how many corpus and sweep builds using it came out valid;
//! - correct refusals (recorded must-refuse, or a refusal whose code is not a kernel limit),
//!   unsupported valid geometry (recorded known-unsupported, or a kernel-limit code), internal
//!   failures (unexplained, invalid, empty, crashed), timeouts;
//! - partial results: valid builds that left something out (W0524: edges left sharp);
//! - verified workarounds: of the refusals whose fix line was tried (`--fixes` on the run),
//!   how many fixes build;
//! - captured attempts (`corpus/attempts`): agents' intermediate refusals by kind;
//! - previously supported designs and sweep points that now refuse or fail. Deterministic: any
//!   one makes the exit status 1, whatever the rates do (the 2-point allowance in
//!   `corpus/history.tsv` is for rates only).
//!
//! The results files default to the newest `target/validation/corpus-*.tsv` and
//! `sweep-*.tsv` (`ploceus corpus`, `ploceus sweep-all` write them), the eval to the newest
//! `agent-eval/runs/*/results.json`.

use super::corpus::Expected;
use super::outcome::Status;
use super::results::{self, Row};
use super::{attempts, flag};
use crate::mcp::Json;
use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

/// Warnings that mark a valid build as partial: something asked for was left out.
pub const PARTIAL: &[&str] = &["W0524"];

/// The newest file in `dir` whose name starts with `prefix` and ends with `suffix`; never a
/// run cut down with `--only` (`*-only.tsv`), which does not stand for a whole run.
fn newest(dir: &Path, prefix: &str, suffix: &str) -> Option<PathBuf> {
    std::fs::read_dir(dir)
        .ok()?
        .flatten()
        .filter(|e| {
            let n = e.file_name().to_string_lossy().into_owned();
            n.starts_with(prefix) && n.ends_with(suffix) && !n.ends_with("-only.tsv")
        })
        .max_by_key(|e| e.metadata().and_then(|m| m.modified()).ok())
        .map(|e| e.path())
}

/// The kinds of feature line in a design: `fillet`, `chamfer`, the shape a line makes or cuts
/// (`box`, `loft`, `cut hole`, ...), from its source.
pub fn feature_kinds(src: &str) -> Vec<String> {
    use ploceus_lang::ast::{ExprKind, FeatureOp, Item, Mode};
    let (file, _) = ploceus_lang::parser::parse(src);
    let mut out = Vec::new();
    for item in &file.items {
        let Item::Part(p) = item else { continue };
        for f in &p.features {
            let k = match &f.op {
                FeatureOp::Dress { kind, .. } => kind.name.clone(),
                FeatureOp::Shape { mode, shape, .. } => {
                    let name = match &shape.kind {
                        ExprKind::Call { callee, .. } => match &callee.kind {
                            ExprKind::Name(n) => n.clone(),
                            ExprKind::Field { field, .. } => field.name.clone(),
                            _ => "shape".into(),
                        },
                        ExprKind::Name(n) => n.clone(),
                        _ => "shape".into(),
                    };
                    match mode {
                        Mode::Cut => format!("cut {name}"),
                        Mode::Intersect => format!("intersect {name}"),
                        _ => name,
                    }
                }
            };
            out.push(k);
        }
    }
    out.sort();
    out.dedup();
    out
}

#[derive(Default)]
struct Counts {
    builds: usize,
    valid: usize,
    correct_refusals: usize,
    correct_by_code: usize,
    unsupported: usize,
    unsupported_by_code: usize,
    internal: usize,
    timeouts: usize,
    partial: usize,
    fixes_tried: usize,
    fixes_build: usize,
}

/// The rows' kind of refusal: whether the record says so or only the code does.
fn count(rows: &[Row], c: &mut Counts, regressions: &mut Vec<String>, examples: &mut BTreeMap<&'static str, Vec<String>>) {
    for r in rows {
        let o = &r.outcome;
        c.builds += 1;
        let x = Expected::parse(&r.expect);
        let id = if r.sample == "-" { r.name.clone() } else { format!("{} [{}]", r.name, r.sample) };
        match o.status {
            Status::Valid => {
                c.valid += 1;
                if o.warnings.iter().any(|w| PARTIAL.contains(&w.as_str())) {
                    c.partial += 1;
                    examples.entry("partial").or_default().push(id.clone());
                }
            }
            Status::Refused => {
                // A recorded kind is the manifest's (a sweep point records only what it came to).
                let kind = if r.runner == "corpus" { x.clone() } else { Expected::New };
                match kind {
                    Expected::Refuse(_) => c.correct_refusals += 1,
                    Expected::Unsupported(_) => c.unsupported += 1,
                    _ if o.codes.iter().any(|k| ploceus_eval::codes::kernel_limit(k)) => {
                        c.unsupported += 1;
                        c.unsupported_by_code += 1;
                        examples.entry("unsupported").or_default().push(format!("{id}: {}", o.detail));
                    }
                    _ => {
                        c.correct_refusals += 1;
                        c.correct_by_code += 1;
                    }
                }
                match o.fix.as_str() {
                    "builds" => {
                        c.fixes_tried += 1;
                        c.fixes_build += 1;
                    }
                    "no" | "untried" => c.fixes_tried += 1,
                    _ => {}
                }
            }
            Status::Timeout => c.timeouts += 1,
            _ => {
                c.internal += 1;
                examples.entry("internal").or_default().push(format!("{id}: {} {}", o.status.word(), o.detail));
            }
        }
        // Built valid when recorded (a manifest line `valid`, a sweep point of a recorded design
        // not listed as failing; a point never recorded is `new`), and does not now.
        if x == Expected::Succeed && o.status != Status::Valid && o.status != Status::Timeout {
            regressions.push(format!("{} {id}: {}", r.runner, super::corpus::expect_of(o)));
        }
    }
}

fn pct(k: usize, n: usize) -> String {
    if n == 0 { "-".into() } else { format!("{:.1}%", 100.0 * k as f64 / n as f64) }
}

/// The eval's first-attempt and final success, from its `results.json`.
pub fn eval_summary(text: &str) -> Option<(usize, usize, usize, usize)> {
    let Json::Arr(rows) = Json::parse(text)? else { return None };
    let (mut tasks, mut built, mut first_ok, mut passed) = (0, 0, 0, 0);
    for r in &rows {
        tasks += 1;
        if r.get("pass").is_some_and(|p| matches!(p, Json::Bool(true))) {
            passed += 1;
        }
        // A first build whose digest could not be read (null) says nothing either way.
        if let Some(Json::Arr(errs)) = r.get("build_errors")
            && let Some(first) = errs.first().filter(|f| !matches!(f, Json::Null))
        {
            built += 1;
            if matches!(first, Json::Num(n) if n.parse::<f64>().ok() == Some(0.0)) {
                first_ok += 1;
            }
        }
    }
    Some((tasks, built, first_ok, passed))
}

pub fn run(args: &[String]) -> ExitCode {
    let root = PathBuf::from(flag(args, "--root").unwrap_or("."));
    let vdir = root.join("target/validation");
    let corpus = flag(args, "--corpus").map(PathBuf::from).or_else(|| newest(&vdir, "corpus-", ".tsv"));
    let sweep = flag(args, "--sweep").map(PathBuf::from).or_else(|| newest(&vdir, "sweep-", ".tsv"));
    let evals: Vec<PathBuf> = {
        let given: Vec<PathBuf> = args.windows(2).filter(|w| w[0] == "--eval").map(|w| PathBuf::from(&w[1])).collect();
        if given.is_empty() {
            let runs = root.join("agent-eval/runs");
            std::fs::read_dir(&runs).ok().and_then(|rd| rd.flatten().map(|e| e.path().join("results.json")).filter(|p| p.exists()).max_by_key(|p| p.metadata().and_then(|m| m.modified()).ok())).into_iter().collect()
        } else {
            given
        }
    };
    let attempts_dir = flag(args, "--attempts").map(PathBuf::from).unwrap_or_else(|| root.join(attempts::DEFAULT_DIR));
    let mut o = String::from("ploceus dashboard\n");
    let mut regressions = Vec::new();
    let mut examples: BTreeMap<&'static str, Vec<String>> = BTreeMap::new();

    // Agents: first-attempt build success.
    let _ = writeln!(o, "\nagents (eval results)");
    if evals.is_empty() {
        let _ = writeln!(o, "  no results.json found (agent-eval/run.py writes one per run; --eval <file>)");
    }
    for e in &evals {
        match std::fs::read_to_string(e).ok().as_deref().and_then(eval_summary) {
            Some((tasks, built, first_ok, passed)) => {
                let _ = writeln!(o, "  {}: first-attempt build success {first_ok}/{built} ({}) of tasks that built; final pass {passed}/{tasks} ({})", e.display(), pct(first_ok, built), pct(passed, tasks));
            }
            None => {
                let _ = writeln!(o, "  {}: not an eval results.json", e.display());
            }
        }
    }

    // Corpus and sweep builds.
    let mut rows: Vec<Row> = Vec::new();
    for (what, p) in [("corpus", &corpus), ("sweep", &sweep)] {
        match p {
            Some(p) => match std::fs::read_to_string(p) {
                Ok(t) => {
                    let rs = results::parse_all(&t);
                    let _ = writeln!(o, "  {what}: {} builds from {}", rs.len(), p.display());
                    rows.extend(rs);
                }
                Err(e) => {
                    eprintln!("ploceus dashboard: cannot read {}: {e}", p.display());
                    return ExitCode::from(2);
                }
            },
            None => {
                let _ = writeln!(o, "  {what}: no results (run `ploceus {}` first, or --{what} <file>)", if what == "corpus" { "corpus" } else { "sweep-all" });
            }
        }
    }
    let mut c = Counts::default();
    count(&rows, &mut c, &mut regressions, &mut examples);
    let refused = c.correct_refusals + c.unsupported;
    let _ = writeln!(o, "\nbuilds (corpus and sweep): {}", c.builds);
    let _ = writeln!(o, "  valid                        {:6}  {}", c.valid, pct(c.valid, c.builds));
    let _ = writeln!(o, "  correct refusals             {:6}  {}  ({} recorded must-refuse, {} by code: not a kernel limit)", c.correct_refusals, pct(c.correct_refusals, c.builds), c.correct_refusals - c.correct_by_code, c.correct_by_code);
    let _ = writeln!(o, "  unsupported valid geometry   {:6}  {}  ({} recorded known-unsupported, {} by code: a kernel limit)", c.unsupported, pct(c.unsupported, c.builds), c.unsupported - c.unsupported_by_code, c.unsupported_by_code);
    let _ = writeln!(o, "  internal failures            {:6}  {}  (unexplained, invalid, empty, crashed)", c.internal, pct(c.internal, c.builds));
    let _ = writeln!(o, "  timeouts                     {:6}  {}", c.timeouts, pct(c.timeouts, c.builds));
    let _ = writeln!(o, "  partial results              {:6}  {}  of valid builds ({})", c.partial, pct(c.partial, c.valid), PARTIAL.join(", "));
    if c.fixes_tried > 0 {
        let _ = writeln!(o, "  verified workarounds         {:6}  {}  of {} refusals whose fix was tried build with it", c.fixes_build, pct(c.fixes_build, c.fixes_tried), c.fixes_tried);
    } else {
        let _ = writeln!(o, "  verified workarounds              -  ({refused} refusals; no fix was tried: run with --fixes)");
    }

    // Successes by feature family.
    let mut kinds_of: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut by_kind: BTreeMap<String, (usize, usize)> = BTreeMap::new();
    for r in &rows {
        let kinds = kinds_of.entry(r.path.clone()).or_insert_with(|| std::fs::read_to_string(root.join(&r.path)).map(|s| feature_kinds(&s)).unwrap_or_default());
        for k in kinds.iter() {
            let e = by_kind.entry(k.clone()).or_default();
            e.0 += 1;
            if r.outcome.status == Status::Valid {
                e.1 += 1;
            }
        }
    }
    if !by_kind.is_empty() {
        let mut v: Vec<_> = by_kind.into_iter().collect();
        // Worst success first, then the most used.
        v.sort_by(|a, b| (a.1.1 as f64 / a.1.0 as f64).total_cmp(&(b.1.1 as f64 / b.1.0 as f64)).then(b.1.0.cmp(&a.1.0)));
        let _ = writeln!(o, "\nsuccesses by feature family (builds using it, valid), worst first:");
        for (k, (n, v)) in v.iter().take(20) {
            let _ = writeln!(o, "  {k:20} {v:6}/{n:<6} {}", pct(*v, *n));
        }
    }

    // Captured attempts.
    if attempts_dir.is_dir() {
        let recs = attempts::records(&attempts_dir);
        let refusals = recs.iter().filter(|r| r.is_refusal()).count();
        let limits = recs.iter().filter(|r| r.is_refusal() && ploceus_eval::codes::kernel_limit(&r.class)).count();
        let _ = writeln!(o, "\ncaptured attempts ({}): {} distinct designs that built with an error: {refusals} refused ({limits} at a kernel limit), {} failed (ploceus cluster {} groups them)", attempts_dir.display(), recs.len(), recs.len() - refusals, attempts_dir.display());
    }

    for (k, v) in &examples {
        let _ = writeln!(o, "\n{k} (first {}):", v.len().min(5));
        for e in v.iter().take(5) {
            let _ = writeln!(o, "  {}", e.chars().take(240).collect::<String>());
        }
    }

    let _ = writeln!(o, "\npreviously supported, now refusing or failing (deterministic): {}", regressions.len());
    for r in &regressions {
        let _ = writeln!(o, "  REGRESSED {r}");
    }
    print!("{o}");
    if regressions.is_empty() { ExitCode::SUCCESS } else { ExitCode::FAILURE }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn feature_kinds_name_each_kind_of_line_once() {
        let src = "design t\npart a material PLA {\n  b = box(10, 10, h: 5)\n  h = cut hole(d: 3) on b.top\n  h2 = cut hole(d: 2) on b.top\n  r = fillet b.top.edges 1\n}\n";
        assert_eq!(feature_kinds(src), vec!["box", "cut hole", "fillet"]);
    }

    #[test]
    fn first_attempt_success_reads_the_eval() {
        let j = r#"[{"task":"a","pass":true,"build_errors":[0,0]},{"task":"b","pass":false,"build_errors":[2,0]},{"task":"c","pass":false,"build_errors":[]},{"task":"d","pass":false,"build_errors":[null,1]}]"#;
        assert_eq!(eval_summary(j), Some((4, 2, 1, 1)));
    }
}
